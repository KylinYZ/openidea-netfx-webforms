using System.Diagnostics;
using System.Text.Json;
using NetFxDbg.Core;

namespace NetFxDbg.Cli;

public static class DapDispatcher
{
    private static object Capabilities => new {
        supportsConfigurationDoneRequest = true, supportsTerminateRequest = true,
        supportsConditionalBreakpoints = true, supportsHitConditionalBreakpoints = true, supportsEvaluateForHovers = true, supportsExceptionInfoRequest = true,
        supportsExceptionFilterOptions = true,
        exceptionBreakpointFilters = new[] { new { filter = "all", label = "All Exceptions (First-Chance)", @default = false, supportsCondition = true, conditionDescription = "Comma-separated exception type names (optional)" }, new { filter = "user-unhandled", label = "User-Unhandled Exceptions", @default = true, supportsCondition = true, conditionDescription = "Comma-separated exception type names (optional)" } }
    };
    public static async Task<int> RunAsync()
    {
        var client = new DapTransport(Console.OpenStandardInput(), Console.OpenStandardOutput());
        JsonElement? initialize = null;
        JsonElement? launch = null;
        var buffered = new List<JsonElement>();
        while (await client.ReadAsync() is { } request)
        {
            if (request.Text("command") == "initialize")
            {
                initialize = request;
                await client.WriteAsync(new { type = "response", request_seq = request.Number("seq"), command = "initialize", success = true, body = Capabilities });
            }
            else if (request.Text("command") is "launch" or "attach") { launch = request; break; }
            else if (request.Text("command") is "disconnect" or "terminate") {
                await client.WriteAsync(new { type = "response", request_seq = request.Number("seq"), command = request.Text("command"), success = true });
                if (request.Text("command") == "disconnect") return 0;
            }
            else buffered.Add(request);
        }
        if (launch == null) return 0;
        try
        {
            if (initialize == null) throw new ArgumentException("initialize must precede launch/attach.");
            var bitness = LaunchOptions.DetermineBitness(launch.Value.GetProperty("arguments"), launch.Value.Text("command") == "attach");
            var executable = Path.Combine(AppContext.BaseDirectory, "engines", bitness == TargetBitness.X86 ? "x86" : "x64", "NetFxDbg.Engine.exe");
            if (!File.Exists(executable)) throw new FileNotFoundException("Engine missing; rebuild netfxdbg.", executable);
            using var job = new JobObjectProcessHost();
            using var process = new Process { StartInfo = new ProcessStartInfo(executable) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true } };
            var runtimeRoot = bitness == TargetBitness.X86
                ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "dotnet")
                : Path.Combine(Environment.GetEnvironmentVariable("ProgramW6432") ?? Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles), "dotnet");
            if (Directory.Exists(Path.Combine(runtimeRoot, "host", "fxr")))
                process.StartInfo.Environment[bitness == TargetBitness.X86 ? "DOTNET_ROOT_X86" : "DOTNET_ROOT_X64"] = runtimeRoot;
            process.Start();
            try { job.AssignProcess(process); } catch { process.Kill(true); throw; }
            var engine = new DapTransport(process.StandardOutput.BaseStream, process.StandardInput.BaseStream);
            await engine.WriteAsync(initialize.Value);
            const int engineInitializeSeq = 1;
            var responseMap = new System.Collections.Concurrent.ConcurrentDictionary<int, int>();
            var engineSeq = engineInitializeSeq;
            responseMap[++engineSeq] = launch.Value.Number("seq");
            await engine.WriteAsync(launch.Value);
            foreach (var pending in buffered) { responseMap[++engineSeq] = pending.Number("seq"); await engine.WriteAsync(pending); }
            var stderr = Task.Run(async () => {
                var chars = new char[2048]; int count;
                while ((count = await process.StandardError.ReadAsync(chars)) > 0)
                    await client.WriteAsync(new { type = "event", @event = "output", body = new { category = "stderr", output = new string(chars, 0, count) } });
            });
            var fromEngine = Task.Run(async () => {
                while (await engine.ReadAsync() is { } message)
                {
                    if (message.Text("type") == "response")
                    {
                        var seq = message.Number("request_seq");
                        if (seq == engineInitializeSeq && message.Text("command") == "initialize") continue;
                        if (responseMap.TryRemove(seq, out var original)) {
                            var node = JsonSerializer.SerializeToNode(message)!.AsObject(); node["request_seq"] = original;
                            await client.WriteAsync(node); continue;
                        }
                    }
                    await client.WriteAsync(message);
                }
            });
            var fromClient = Task.Run(async () => {
                while (await client.ReadAsync() is { } message)
                {
                    responseMap[++engineSeq] = message.Number("seq");
                    await engine.WriteAsync(message);
                    if (message.Text("command") == "disconnect") return;
                }
                process.StandardInput.Close();
            });
            var exit = process.WaitForExitAsync();
            await Task.WhenAny(fromEngine, exit, fromClient);
            if (fromClient.IsCompleted) { await fromClient; await Task.WhenAny(exit, Task.Delay(TimeSpan.FromSeconds(10))); }
            if (!process.HasExited) job.Kill();
            await process.WaitForExitAsync(); await fromEngine; await stderr;
            return process.ExitCode;
        }
        catch (Exception error)
        {
            await client.WriteAsync(new { type = "response", request_seq = launch.Value.Number("seq"), command = launch.Value.Text("command"), success = false, message = error.Message });
            await client.WriteAsync(new { type = "event", @event = "terminated" }); return 1;
        }
    }
}
