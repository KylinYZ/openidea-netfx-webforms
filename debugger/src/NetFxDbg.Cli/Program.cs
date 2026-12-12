using System.Diagnostics;
using System.Reflection;
using System.Text;
using System.Text.Json;
using NetFxDbg.Core;
using NetFxDbg.Cli;

try
{
    if (args.SequenceEqual(new[] { "--interpreter=vscode" })) return await DapDispatcher.RunAsync();
    if (args.Length == 0 || args.SequenceEqual(new[] { "--help" }))
    {
        Console.WriteLine("""
            netfxdbg --interpreter=vscode
            netfxdbg env --json
            netfxdbg build --project <path> [--mode safe|full|clean|rebuild] [--config Debug|Release] [--msbuild <path>]
            netfxdbg run --bitness <x86|x64> (--config <path> --site <name> | --path <dir> --port <port>) [--clr v4.0] [--browser-url <http(s) URL>] [--output-encoding gbk|utf-8]
            netfxdbg ps --json
            netfxdbg inspect-app-host --project-root <dir>
            netfxdbg --version | --help
            """); return 0;
    }
    if (args.SequenceEqual(new[] { "--version" })) { Console.WriteLine($"netfxdbg {typeof(Program).Assembly.GetCustomAttribute<AssemblyInformationalVersionAttribute>()!.InformationalVersion.Split('+')[0]}"); return 0; }
    if (args[0] == "attach") { Console.Error.WriteLine("attach is intended for DAP launch via netfxdbg --interpreter=vscode; use program=netfxdbg and args=[attach, --pid, <PID>]."); return 1; }
    if (args.SequenceEqual(new[] { "env", "--json" })) { Console.WriteLine(JsonSerializer.Serialize(new EnvironmentDiscovery().Discover())); return 0; }
    if (args.SequenceEqual(new[] { "ps", "--json" })) { Console.WriteLine(JsonSerializer.Serialize(new ProcessDiscovery().List())); return 0; }
    var options = LaunchOptions.Parse(args[1..]);
    switch (args[0])
    {
        case "inspect-app-host":
            Check(options, ["project-root"]);
            Console.WriteLine(JsonSerializer.Serialize(new AppHostInspector().Inspect(Required(options, "project-root")))); return 0;
        case "build":
            Check(options, ["project", "mode", "config", "msbuild"]);
            var mode = options.GetValueOrDefault("mode", "safe") switch { "safe" => BuildMode.Safe, "full" => BuildMode.Full, "clean" => BuildMode.Clean, "rebuild" => BuildMode.Rebuild, _ => throw new ArgumentException("--mode must be safe, full, clean or rebuild.") };
            var msbuild = options.GetValueOrDefault("msbuild") ?? new EnvironmentDiscovery().SelectBestMsBuild().Path;
            var result = await new MsBuildRunner().BuildAsync(msbuild, Required(options, "project"), mode, options.GetValueOrDefault("config", "Debug"), Console.WriteLine, Console.Error.WriteLine);
            return result.ExitCode;
        case "run":
            var launch = LaunchOptions.ResolveRun(options);
            if (launch.OutputEncoding != null) Console.OutputEncoding = Encoding.UTF8;
            var browser = launch.BrowserUrl is { } url ? new IisExpressBrowser(url, Console.Error.WriteLine) : null;
            using (var job = new JobObjectProcessHost())
            using (var process = new Process { StartInfo = new ProcessStartInfo(launch.Program) {
                UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true,
                StandardOutputEncoding = launch.OutputEncoding, StandardErrorEncoding = launch.OutputEncoding } })
            {
                foreach (var argument in launch.Arguments) process.StartInfo.ArgumentList.Add(argument);
                ConsoleCancelEventHandler cancel = (_, e) => { e.Cancel = true; browser?.Finish(stopped: true); job.Kill(); };
                EventHandler exit = (_, _) => job.Dispose();
                Console.CancelKeyPress += cancel; AppDomain.CurrentDomain.ProcessExit += exit;
                try {
                    process.Start();
                    try { job.AssignProcess(process); } catch { process.Kill(true); throw; }
                    browser?.ConfigurationDone();
                    var output = browser != null
                        ? browser.RelayOutputAsync(process.StandardOutput, Console.Write)
                        : RelayAsync(process.StandardOutput, Console.Out, Console.OpenStandardOutput(), launch.OutputEncoding);
                    var error = RelayAsync(process.StandardError, Console.Error, Console.OpenStandardError(), launch.OutputEncoding);
                    await process.WaitForExitAsync();
                    await Task.WhenAll(output, error);
                    browser?.Finish(stopped: false);
                    return process.ExitCode;
                }
                finally { Console.CancelKeyPress -= cancel; AppDomain.CurrentDomain.ProcessExit -= exit; }
            }
        default: throw new ArgumentException("Unknown command; use --help.");
    }
}
catch (Exception error) { Console.Error.WriteLine(error.Message); return 1; }

static string Required(Dictionary<string, string> options, string name) => options.GetValueOrDefault(name) ?? throw new ArgumentException($"--{name} required.");
static void Check(Dictionary<string, string> options, string[] allowed) { if (options.Keys.Except(allowed).Any()) throw new ArgumentException("Unknown option."); }

static async Task RelayAsync(StreamReader reader, TextWriter writer, Stream rawOutput, Encoding? encoding)
{
    if (encoding == null)
    {
        await reader.BaseStream.CopyToAsync(rawOutput);
        return;
    }

    var buffer = new char[2048];
    int count;
    while ((count = await reader.ReadAsync(buffer.AsMemory())) > 0)
        await writer.WriteAsync(buffer.AsMemory(0, count));
}
