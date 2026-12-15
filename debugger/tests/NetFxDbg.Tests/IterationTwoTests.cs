using System.Collections.Concurrent;
using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using System.Threading.Channels;
using NetFxDbg.Core;
using Xunit;

namespace NetFxDbg.Tests;

internal sealed class DapClient : IAsyncDisposable
{
    private readonly JobObjectProcessHost _job = new();
    private readonly Process _process;
    private readonly DapTransport _transport;
    private readonly ConcurrentDictionary<int, TaskCompletionSource<JsonElement>> _pending = new();
    private readonly Channel<JsonElement> _events = Channel.CreateUnbounded<JsonElement>();
    private readonly ConcurrentQueue<string> _log = new();
    private readonly Task _reader, _stderr;
    private int _sequence;
    public static string Cli => Environment.GetEnvironmentVariable("NETFXDBG_TEST_CLI") is { Length: > 0 } installed
        ? Path.GetFullPath(installed)
        : Path.Combine(BuiltFixtures.Root, "src", "NetFxDbg.Cli", "bin", "Debug", "net8.0", "netfxdbg.exe");
    public string Log => string.Join("\n", _log);
    public DapClient()
    {
        _process = new Process { StartInfo = new ProcessStartInfo(Cli, "--interpreter=vscode") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardInput = true, RedirectStandardOutput = true, RedirectStandardError = true } };
        _process.Start(); _job.AssignProcess(_process);
        _transport = new DapTransport(_process.StandardOutput.BaseStream, _process.StandardInput.BaseStream);
        _stderr = Task.Run(async () => { while (await _process.StandardError.ReadLineAsync() is { } line) _log.Enqueue(line); });
        _reader = Task.Run(async () => {
            try {
                while (await _transport.ReadAsync() is { } message) {
                    _log.Enqueue(message.GetRawText());
                    if (message.Text("type") == "response" && _pending.TryRemove(message.Number("request_seq"), out var promise)) promise.TrySetResult(message);
                    else await _events.Writer.WriteAsync(message);
                }
            }
            catch (Exception error) { _log.Enqueue(error.ToString()); }
            finally { _events.Writer.TryComplete(); foreach (var pending in _pending.Values) pending.TrySetException(new IOException("DAP exited. " + Log)); }
        });
    }
    public async Task<JsonElement> Request(string command, object? arguments = null)
    {
        var response = await RequestRaw(command, arguments);
        Assert.True(response.Flag("success"), response.GetRawText() + "\n" + Log);
        return response.TryGetProperty("body", out var body) ? body : default;
    }
    public async Task<JsonElement> RequestRaw(string command, object? arguments = null)
    {
        var seq = ++_sequence;
        var promise = new TaskCompletionSource<JsonElement>(TaskCreationOptions.RunContinuationsAsynchronously);
        _pending[seq] = promise;
        await _transport.WriteAsync(new { seq, type = "request", command, arguments = arguments ?? new { } });
        JsonElement response;
        try { response = await promise.Task.WaitAsync(TimeSpan.FromSeconds(60)); }
        catch (TimeoutException) { throw new TimeoutException($"DAP timeout on {command}: {Log}"); }
        return response;
    }
    public async Task<JsonElement> Event(string name)
    {
        using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(60));
        try {
            await foreach (var message in _events.Reader.ReadAllAsync(timeout.Token))
                if (message.Text("event") == name) return message.GetProperty("body");
        }
        catch (OperationCanceledException) { throw new TimeoutException($"Missing event {name}: {Log}"); }
        throw new IOException($"DAP exited waiting for {name}: {Log}");
    }
    public async Task WaitForExit() { await _process.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(15)); await _reader; await _stderr; Assert.Equal(0, _process.ExitCode); }
    public void KillAdapter() => _process.Kill();
    public async ValueTask DisposeAsync()
    {
        _job.Dispose();
        await _process.WaitForExitAsync(); await _reader; await _stderr; _process.Dispose();
    }
}

public sealed class IterationTwoTests : IClassFixture<BuiltFixtures>
{
    public IterationTwoTests(BuiltFixtures fixtures) { }
    private static int FreePort() { var listener = new TcpListener(IPAddress.Loopback, 0); listener.Start(); var port = ((IPEndPoint)listener.LocalEndpoint).Port; listener.Stop(); return port; }
    private static int Marker(string version, string marker) => Array.FindIndex(File.ReadAllLines(Path.Combine(BuiltFixtures.Fixture(version), "Default.aspx.cs")), line => line.Contains(marker)) + 1;
    private static HashSet<int> IisExpressProcesses() => Process.GetProcessesByName("iisexpress").Select(process => { using (process) return process.Id; }).ToHashSet();
    private static async Task AssertNoNewIisExpress(HashSet<int> before)
    {
        var timer = Stopwatch.StartNew();
        while (IisExpressProcesses().Except(before).Any() && timer.Elapsed < TimeSpan.FromSeconds(10)) await Task.Delay(50);
        Assert.Empty(IisExpressProcesses().Except(before));
    }
    private static async Task<string> RunCli(params string[] arguments)
    {
        using var process = new Process { StartInfo = new ProcessStartInfo(DapClient.Cli) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true } };
        foreach (var argument in arguments) process.StartInfo.ArgumentList.Add(argument);
        process.Start(); var output = process.StandardOutput.ReadToEndAsync(); var error = process.StandardError.ReadToEndAsync();
        await process.WaitForExitAsync(); Assert.True(process.ExitCode == 0, await error + await output); return await output;
    }
    private static async Task<HttpResponseMessage> HttpGet(HttpClient client, int port)
    {
        for (var attempt = 0; attempt < 100; attempt++) {
            try { return await client.GetAsync($"http://localhost:{port}/Default.aspx"); }
            catch (HttpRequestException) { await Task.Delay(100); }
        }
        throw new TimeoutException("IIS Express did not listen.");
    }

    private static async Task<string?> ProbeConfiguredSiteStartup(HttpClient client, int port, Process process)
    {
        using var deadline = new CancellationTokenSource(TimeSpan.FromSeconds(15));
        var lastFailure = "No response received.";
        try
        {
            while (!process.HasExited)
            {
                try
                {
                    using var response = await client.GetAsync($"http://localhost:{port}/Default.aspx", deadline.Token);
                    if (response.StatusCode == HttpStatusCode.OK) return null;
                    var body = await response.Content.ReadAsStringAsync(deadline.Token);
                    lastFailure = $"HTTP {(int)response.StatusCode} {response.ReasonPhrase}: {body[..Math.Min(body.Length, 2048)]}";
                    if (response.StatusCode != HttpStatusCode.ServiceUnavailable) return lastFailure;
                }
                catch (HttpRequestException error) when (error.HttpRequestError == HttpRequestError.ConnectionError)
                {
                    lastFailure = error.Message;
                }
                // HTTP.sys can accept requests while the configured IIS Express site is still starting.
                await Task.Delay(100, deadline.Token);
            }
            return $"netfxdbg exited with code {process.ExitCode}. Last probe: {lastFailure}";
        }
        catch (OperationCanceledException) when (deadline.IsCancellationRequested)
        {
            return $"IIS Express did not return HTTP 200 within 15 seconds. Last probe: {lastFailure}";
        }
    }
    [Theory]
    [InlineData("45", "x86")]
    [InlineData("45", "x64")]
    [InlineData("48", "x86")]
    [InlineData("48", "x64")]
    public async Task LiveDapLaunchBreakInspectStepContinueAndCleanExit(string version, string bitness)
    {
        var before = IisExpressProcesses();
        var port = FreePort(); var source = Path.Combine(BuiltFixtures.Fixture(version), "Default.aspx.cs");
        var line = Marker(version, "BP_PAGE_LOAD");
        await using var dap = new DapClient();
        await dap.Request("initialize", new { adapterID = "netfxdbg" });
        await dap.Request("launch", new { program = Path.ChangeExtension(DapClient.Cli, null), args = new[] { "run", "--bitness", bitness, "--path", BuiltFixtures.Fixture(version), "--port", port.ToString(), "--clr", "v4.0" }, cwd = " " });
        var initial = await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line, condition = "count == 42", hitCondition = "1" } } });
        Assert.False(initial.GetProperty("breakpoints")[0].Flag("verified"));
        await dap.Request("configurationDone");
        using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(90) };
        var http = HttpGet(client, port);
        var stopped = await dap.Event("stopped");
        Assert.Equal("breakpoint", stopped.Text("reason"));
        var thread = stopped.Number("threadId");
        var stack = await dap.Request("stackTrace", new { threadId = thread });
        var frame = stack.GetProperty("stackFrames")[0];
        Assert.Equal("FixtureWebForms.DefaultPage.Page_Load", frame.Text("name")); Assert.Equal(line, frame.Number("line"));
        var frameId = frame.Number("id");
        var scopes = await dap.Request("scopes", new { frameId });
        var locals = (await dap.Request("variables", new { variablesReference = scopes.GetProperty("scopes")[0].Number("variablesReference") })).GetProperty("variables").EnumerateArray().ToArray();
        Assert.Contains(locals, item => item.Text("name") == "greeting" && item.Text("value") == "\"Hello\"");
        Assert.Contains(locals, item => item.Text("name") == "count" && item.Text("value") == "42");
        Assert.Contains(locals, item => item.Text("name") == "this" && item.Number("variablesReference") > 0);
        var obj = locals.Single(item => item.Text("name") == "item");
        var fields = (await dap.Request("variables", new { variablesReference = obj.Number("variablesReference") })).GetProperty("variables").EnumerateArray().ToArray();
        Assert.Contains(fields, item => item.Text("name") == "Name" && item.Text("value") == "\"WebForms\"");
        Assert.Contains(fields, item => item.Text("name") == "Value" && item.Text("value") == "42");
        Assert.Contains(fields, item => item.Text("name") == "BaseValue" && item.Text("value") == "7");
        Assert.Contains(fields, item => item.Text("name") == "Label" && item.Text("value") == "\"Example\"");
        var arr = locals.Single(item => item.Text("name") == "arr");
        Assert.Equal(2, (await dap.Request("variables", new { variablesReference = arr.Number("variablesReference") })).GetProperty("variables").GetArrayLength());
        Assert.Equal("42", (await dap.Request("evaluate", new { frameId, expression = "arr[0]" })).Text("result"));
        Assert.Equal("true", (await dap.Request("evaluate", new { frameId, expression = "item.Value >= 42" })).Text("result"));
        Assert.Equal("\"WebForms\"", (await dap.Request("evaluate", new { frameId, expression = "item.Name" })).Text("result"));
        await dap.Request("next", new { threadId = thread });
        var step = await dap.Event("stopped"); Assert.Equal("step", step.Text("reason"));
        var after = (await dap.Request("stackTrace", new { threadId = thread })).GetProperty("stackFrames")[0];
        Assert.Equal(Marker(version, "BP_AFTER_STEP"), after.Number("line"));
        Assert.Equal("84", (await dap.Request("evaluate", new { frameId = after.Number("id"), expression = "doubled" })).Text("result"));
        await dap.Request("continue", new { threadId = thread });
        using var response = await http; Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        Assert.Contains("84", await response.Content.ReadAsStringAsync());
        var changed = await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line, hitCondition = "2" } } });
        Assert.True(changed.GetProperty("breakpoints")[0].Flag("verified"));
        using (var ignoredHit = await HttpGet(client, port)) Assert.Equal(HttpStatusCode.OK, ignoredHit.StatusCode);
        var secondHttp = HttpGet(client, port);
        thread = (await dap.Event("stopped")).Number("threadId");
        await dap.Request("stepIn", new { threadId = thread });
        Assert.Equal("step", (await dap.Event("stopped")).Text("reason"));
        var inside = (await dap.Request("stackTrace", new { threadId = thread })).GetProperty("stackFrames")[0];
        Assert.Equal("FixtureWebForms.CalcService.DoubleValue", inside.Text("name"));
        await dap.Request("stepOut", new { threadId = thread });
        await dap.Event("stopped");
        var outside = (await dap.Request("stackTrace", new { threadId = thread })).GetProperty("stackFrames")[0];
        Assert.Equal("FixtureWebForms.DefaultPage.Page_Load", outside.Text("name"));
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = Array.Empty<object>() });
        await dap.Request("continue", new { threadId = thread });
        using (var secondResponse = await secondHttp) Assert.Equal(HttpStatusCode.OK, secondResponse.StatusCode);
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line, condition = "count < 0" } } });
        using (var ignoredCondition = await HttpGet(client, port)) Assert.Equal(HttpStatusCode.OK, ignoredCondition.StatusCode);
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = Array.Empty<object>() });
        await dap.Request("disconnect", new { terminateDebuggee = true }); await dap.WaitForExit();
        await AssertNoNewIisExpress(before);
    }
    [Fact]
    public async Task FramingUsesUtf8ByteLengthAndRejectsTruncation()
    {
        using var stream = new MemoryStream();
        var transport = new DapTransport(stream, stream);
        await transport.WriteAsync(new { type = "event", @event = "output", body = new { output = "你好 🌍" } });
        stream.Position = 0;
        var message = await transport.ReadAsync(); Assert.Equal("你好 🌍", message!.Value.GetProperty("body").Text("output"));
        using var truncated = new MemoryStream(Encoding.ASCII.GetBytes("Content-Length: 20\r\n\r\n{}"));
        await Assert.ThrowsAsync<EndOfStreamException>(() => new DapTransport(truncated, Stream.Null).ReadAsync());
    }
    [Theory]
    [InlineData("45", TargetBitness.X86)]
    [InlineData("48", TargetBitness.X64)]
    public async Task AttachLoadedWebFormsBindsAndDisconnectLeavesTargetAlive(string version, TargetBitness bitness)
    {
        var environment = new EnvironmentDiscovery().Discover();
        var port = FreePort();
        using var host = new JobObjectProcessHost();
        using var process = host.Launch((bitness == TargetBitness.X86 ? environment.IisExpress.X86 : environment.IisExpress.X64)!, bitness, directory: BuiltFixtures.Fixture(version), port: port);
        using var httpClient = new HttpClient { Timeout = TimeSpan.FromSeconds(90) };
        using (var warmup = await HttpGet(httpClient, port)) Assert.Equal(HttpStatusCode.OK, warmup.StatusCode);
        await using var dap = new DapClient();
        await dap.Request("initialize");
        await dap.Request("attach", new { processId = process.Id, cwd = BuiltFixtures.Fixture(version), symbolSearchPaths = new[] { Path.Combine(BuiltFixtures.Fixture(version), "bin") } });
        var source = Path.Combine(BuiltFixtures.Fixture(version), "Default.aspx.cs");
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line = Marker(version, "BP_PAGE_LOAD") } } });
        await dap.Request("configurationDone");
        var request = HttpGet(httpClient, port);
        var stopped = await dap.Event("stopped");
        Assert.Equal("breakpoint", stopped.Text("reason"));
        var stack = (await dap.Request("stackTrace", new { threadId = stopped.Number("threadId") })).GetProperty("stackFrames")[0];
        Assert.Equal("42", (await dap.Request("evaluate", new { frameId = stack.Number("id"), expression = "count" })).Text("result"));
        await dap.Request("disconnect", new { terminateDebuggee = false }); await dap.WaitForExit();
        Assert.False(process.HasExited);
        using var response = await request; Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        using var again = await HttpGet(httpClient, port); Assert.Equal(HttpStatusCode.OK, again.StatusCode);
        host.Dispose(); Assert.True(process.WaitForExit(10000));
    }
    [Fact]
    public void EnginesHaveCorrectNativeArchitectureAndSymbolsHaveRanges()
    {
        var root = Path.GetDirectoryName(DapClient.Cli)!;
        Assert.Equal(TargetBitness.X86, PeBitnessInspector.InspectExecutable(Path.Combine(root, "engines", "x86", "NetFxDbg.Engine.exe")).Bitness);
        Assert.Equal(TargetBitness.X64, PeBitnessInspector.InspectExecutable(Path.Combine(root, "engines", "x64", "NetFxDbg.Engine.exe")).Bitness);
        using var symbols = new SymbolProvider(BuiltFixtures.Assembly("48"));
        var source = Path.Combine(BuiltFixtures.Fixture("48"), "Default.aspx.cs");
        var point = Assert.Single(symbols.FindNearest(source, Marker("48", "BP_PAGE_LOAD")));
        Assert.Contains(symbols.GetStepRanges(point.MethodToken, point.IlOffset), r => r.Start <= point.IlOffset && r.End > point.IlOffset);
        Assert.Equal("FixtureWebForms.DefaultPage.Page_Load", symbols.GetMethodDisplayName(point.MethodToken));
    }
    [Fact]
    public async Task CliCommandsAndSecuritySmoke()
    {
        using var env = JsonDocument.Parse(await RunCli("env", "--json")); Assert.True(env.RootElement.TryGetProperty("iisExpress", out _));
        using var processes = JsonDocument.Parse(await RunCli("ps", "--json")); Assert.Equal(JsonValueKind.Array, processes.RootElement.ValueKind);
        using var apphost = JsonDocument.Parse(await RunCli("inspect-app-host", "--project-root", BuiltFixtures.Fixture("45")));
        Assert.Equal(BuiltFixtures.Fixture("45"), apphost.RootElement.Text("projectRoot"));
        Assert.Equal(JsonValueKind.Null, apphost.RootElement.GetProperty("configPath").ValueKind);
        Assert.Empty(apphost.RootElement.GetProperty("sites").EnumerateArray());
        Assert.Empty(apphost.RootElement.GetProperty("configs").EnumerateArray());
        Assert.NotEmpty(await RunCli("build", "--project", Path.Combine(BuiltFixtures.Fixture("45"), "FixtureWebForms45.csproj"), "--mode", "safe"));
        Assert.Equal("netfxdbg 0.4.2", (await RunCli("--version")).Trim()); Assert.Contains("--interpreter=vscode", await RunCli("--help"));
        foreach (var shell in new[] { Path.Combine(Environment.SystemDirectory, "cmd.exe"), Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe") })
            Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateTargetExecutable(shell));
    }
    [Theory]
    [InlineData("x86")]
    [InlineData("x64")]
    public async Task DirectManagedExecutableAndNaturalExit(string bitness)
    {
        var fixture = Path.Combine(BuiltFixtures.Root, "tests", "FixtureConsole");
        var build = await new MsBuildRunner().BuildAsync(new EnvironmentDiscovery().SelectBestMsBuild().Path, Path.Combine(fixture, "FixtureConsole.csproj"), configuration: bitness == "x86" ? "Debug" : "Release");
        Assert.True(build.ExitCode == 0, build.StandardOutput + build.StandardError);
        var source = Path.Combine(fixture, "Program.cs");
        var line = Array.FindIndex(File.ReadAllLines(source), text => text.Contains("Console.WriteLine")) + 1;
        await using var dap = new DapClient();
        await dap.Request("initialize");
        await dap.Request("launch", new { program = Path.Combine(fixture, "bin", "FixtureConsole.exe"), bitness, cwd = fixture });
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line } } });
        await dap.Request("configurationDone");
        var stopped = await dap.Event("stopped");
        var frame = (await dap.Request("stackTrace", new { threadId = stopped.Number("threadId") })).GetProperty("stackFrames")[0];
        Assert.Equal("FixtureConsole.Program.Main", frame.Text("name"));
        Assert.Equal("42", (await dap.Request("evaluate", new { frameId = frame.Number("id"), expression = "count" })).Text("result"));
        await dap.Request("continue");
        var exited = await dap.Event("exited"); Assert.Equal(7, exited.Number("exitCode"));
        await dap.Request("disconnect"); await dap.WaitForExit();
    }
    [Theory]
    [InlineData("gbk", 936, true)]
    [InlineData("gbk", 936, false)]
    [InlineData("utf-8", 65001, true)]
    public async Task IisExpressRelaysChineseStdoutAndStderr(string encoding, int codePage, bool debug)
    {
        var root = Path.Combine(BuiltFixtures.Root, "tests", "output-encoding-" + Guid.NewGuid().ToString("N"));
        var port = FreePort();
        var args = new[] { "run", "--bitness", "x86", "--path", root, "--port", port.ToString(), "--output-encoding", encoding };
        const string stdout = "IIS-OUT 中文姓名";
        const string stderr = "IIS-ERR 中文诊断";
        Directory.CreateDirectory(root);
        try
        {
            File.WriteAllText(Path.Combine(root, "Default.aspx"), $$"""
                <%@ Page Language="C#" %>
                <script runat="server">
                protected void Page_Load(object sender, EventArgs e)
                {
                    var encoding = System.Text.Encoding.GetEncoding({{codePage}});
                    var stdout = encoding.GetBytes("{{stdout}}\r\n");
                    var stderr = encoding.GetBytes("{{stderr}}\r\n");
                    System.Console.OpenStandardOutput().Write(stdout, 0, stdout.Length);
                    System.Console.OpenStandardError().Write(stderr, 0, stderr.Length);
                }
                </script>
                """, new UTF8Encoding(encoderShouldEmitUTF8Identifier: true));
            using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(20) };
            if (debug)
            {
                await using var dap = new DapClient();
                await dap.Request("initialize");
                await dap.Request("launch", new { program = "netfxdbg", args, cwd = root });
                await dap.Request("configurationDone");
                using var response = await HttpGet(client, port);
                Assert.Equal(HttpStatusCode.OK, response.StatusCode);

                var pending = new Dictionary<string, string> { ["stdout"] = stdout, ["stderr"] = stderr };
                var received = new Dictionary<string, StringBuilder> { ["stdout"] = new(), ["stderr"] = new() };
                while (pending.Count > 0)
                {
                    var output = await dap.Event("output");
                    if (output.Text("category") is not { } category || !pending.TryGetValue(category, out var expected)) continue;
                    var text = received[category].Append(output.Text("output")).ToString();
                    if (!text.Contains("IIS-", StringComparison.Ordinal) || !text.EndsWith("\n", StringComparison.Ordinal)) continue;
                    Assert.Contains(expected, text);
                    pending.Remove(category);
                }
                await dap.Request("disconnect", new { terminateDebuggee = true });
                await dap.WaitForExit();
            }
            else
            {
                using var job = new JobObjectProcessHost();
                using var process = new Process { StartInfo = new ProcessStartInfo(DapClient.Cli) {
                    UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true,
                    StandardOutputEncoding = Encoding.UTF8, StandardErrorEncoding = Encoding.UTF8 } };
                foreach (var arg in args) process.StartInfo.ArgumentList.Add(arg);
                process.Start();
                job.AssignProcess(process);
                using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(30));
                var output = ReadConsoleLine(process.StandardOutput, stdout, timeout.Token);
                var error = ReadConsoleLine(process.StandardError, stderr, timeout.Token);
                using var response = await HttpGet(client, port);
                Assert.Equal(HttpStatusCode.OK, response.StatusCode);
                await Task.WhenAll(output, error);
                job.Kill();
                await process.WaitForExitAsync(timeout.Token);
            }
        }
        finally { Directory.Delete(root, true); }
    }

    private static async Task ReadConsoleLine(StreamReader stream, string expected, CancellationToken cancellationToken)
    {
        while (await stream.ReadLineAsync(cancellationToken) is { } line)
        {
            if (!line.StartsWith("IIS-", StringComparison.Ordinal)) continue;
            Assert.Equal(expected, line);
            return;
        }
        Assert.Fail($"Missing console line: {expected}");
    }

    [Theory]
    [InlineData("45", "x86")]
    [InlineData("48", "x64")]
    public async Task KillingDispatcherKillsNestedEngineAndIisExpress(string version, string bitness)
    {
        await using var dap = new DapClient();
        await dap.Request("initialize");
        await dap.Request("launch", new { program = "netfxdbg", args = new[] { "run", "--bitness", bitness, "--path", BuiltFixtures.Fixture(version), "--port", FreePort().ToString() } });
        var pid = (await dap.Event("process")).Number("systemProcessId");
        using var target = Process.GetProcessById(pid);
        await dap.Request("configurationDone");
        dap.KillAdapter();
        Assert.True(target.WaitForExit(10000), "IIS Express survived dispatcher death.");
    }
    [Theory]
    [InlineData("x86", "exception")]
    [InlineData("x64", "exception")]
    [InlineData("x86", "wait")]
    [InlineData("x64", "wait")]
    public async Task ExceptionFiltersAndExplicitPause(string bitness, string action)
    {
        var fixture = Path.Combine(BuiltFixtures.Root, "tests", "FixtureConsole");
        var build = await new MsBuildRunner().BuildAsync(new EnvironmentDiscovery().SelectBestMsBuild().Path, Path.Combine(fixture, "FixtureConsole.csproj"), configuration: bitness == "x86" ? "Debug" : "Release");
        Assert.True(build.ExitCode == 0, build.StandardOutput);
        await using var dap = new DapClient();
        await dap.Request("initialize");
        await dap.Request("launch", new { program = Path.Combine(fixture, "bin", "FixtureConsole.exe"), args = new[] { action }, cwd = fixture });
        await dap.Request("setExceptionBreakpoints", new { filters = action == "exception" ? new[] { "all" } : Array.Empty<string>() });
        await dap.Request("configurationDone");
        if (action == "wait") { await dap.Event("output"); await dap.Request("pause"); }
        var stopped = await dap.Event("stopped");
        Assert.Equal(action == "wait" ? "pause" : "exception", stopped.Text("reason"));
        await dap.Request("setExceptionBreakpoints", new { filters = Array.Empty<string>() });
        await dap.Request("continue");
        Assert.Equal(7, (await dap.Event("exited")).Number("exitCode"));
        await dap.Request("disconnect"); await dap.WaitForExit();
    }
    [Fact]
    public void ConfigLaunchDerivesSymbolsAndNormalizesApplicationPaths()
    {
        var root = Path.Combine(BuiltFixtures.Root, "tests", "apphost-" + Guid.NewGuid().ToString("N"));
        var directory = Path.Combine(root, ".vs"); Directory.CreateDirectory(directory);
        try
        {
            var config = Path.Combine(directory, "applicationhost.config");
            var fixture = BuiltFixtures.Fixture("48");
            var doc = new System.Xml.Linq.XDocument(new System.Xml.Linq.XElement("configuration",
                new System.Xml.Linq.XElement("system.applicationHost", new System.Xml.Linq.XElement("sites",
                    new System.Xml.Linq.XElement("site", new System.Xml.Linq.XAttribute("name", "Fixture"),
                        new System.Xml.Linq.XElement("application", new System.Xml.Linq.XAttribute("path", "/sub"),
                            new System.Xml.Linq.XElement("virtualDirectory", new System.Xml.Linq.XAttribute("path", "/"), new System.Xml.Linq.XAttribute("physicalPath", fixture))))))));
            doc.Save(config);
            var inspection = new AppHostInspector().Inspect(root); Assert.Equal("/sub", inspection.Configs[0].Sites[0].Applications[0].Path);
            var launch = LaunchOptions.ResolveRun(LaunchOptions.Parse(["--bitness", "x64", "--config", config, "--site", "Fixture", "--clr", "v4.0"]));
            Assert.Contains(Path.Combine(fixture, "bin"), launch.SymbolSearchPaths);
            Assert.Contains("/site:Fixture", launch.Arguments);
        }
        finally { Directory.Delete(root, true); }
    }
    [Theory]
    [InlineData("45", "x86", false)]
    [InlineData("45", "x64", false)]
    [InlineData("48", "x86", false)]
    [InlineData("48", "x64", false)]
    [InlineData("45", "x86", true)]
    [InlineData("45", "x64", true)]
    [InlineData("48", "x86", true)]
    [InlineData("48", "x64", true)]
    public async Task ConfigSiteAndDirectIisLaunchFindShadowCopySymbols(string version, string bitness, bool direct)
    {
        var before = IisExpressProcesses();
        var root = Path.Combine(BuiltFixtures.Root, "tests", "config-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(root);
        try
        {
            var fixture = BuiltFixtures.Fixture(version); var port = FreePort();
            var environment = new EnvironmentDiscovery().Discover();
            var executable = (bitness == "x86" ? environment.IisExpress.X86 : environment.IisExpress.X64)!;
            var doc = System.Xml.Linq.XDocument.Load(Path.Combine(Path.GetDirectoryName(executable)!, "config", "templates", "PersonalWebServer", "applicationhost.config"));
            var site = doc.Descendants("site").First(); site.SetAttributeValue("name", "Fixture");
            var app = site.Element("application")!; app.SetAttributeValue("applicationPool", "Clr4IntegratedAppPool");
            app.Element("virtualDirectory")!.SetAttributeValue("physicalPath", fixture);
            site.Element("bindings")!.Element("binding")!.SetAttributeValue("bindingInformation", $"*:{port}:localhost");
            foreach (var log in doc.Descendants("logFile")) log.SetAttributeValue("enabled", "false");
            var config = Path.Combine(root, "applicationhost.config"); doc.Save(config);
            if (!direct)
            {
                using var job = new JobObjectProcessHost();
                using var process = new Process { StartInfo = new ProcessStartInfo(DapClient.Cli) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true } };
                foreach (var argument in new[] { "run", "--bitness", bitness, "--config", config, "--site", "Fixture", "--clr", "v4.0" }) process.StartInfo.ArgumentList.Add(argument);
                process.Start(); job.AssignProcess(process);
                var output = process.StandardOutput.ReadToEndAsync(); var error = process.StandardError.ReadToEndAsync();
                using var probe = new HttpClient(new HttpClientHandler { UseProxy = false });
                string? failure;
                try
                {
                    failure = await ProbeConfiguredSiteStartup(probe, port, process);
                    if (failure == null && process.HasExited)
                        failure = $"netfxdbg exited with code {process.ExitCode} after serving the page.";
                }
                finally
                {
                    job.Kill();
                    await process.WaitForExitAsync().WaitAsync(TimeSpan.FromSeconds(15));
                    await AssertNoNewIisExpress(before);
                }
                var logs = await Task.WhenAll(output, error).WaitAsync(TimeSpan.FromSeconds(15));
                Assert.True(failure == null, $"{failure}\nstdout:\n{logs[0]}\nstderr:\n{logs[1]}");
            }
            await using var dap = new DapClient();
            await dap.Request("initialize");
            await dap.Request("launch", new { program = direct ? executable : "netfxdbg", args = direct ? new[] { $"/config:{config}", "/site:Fixture" } : new[] { "run", "--bitness", bitness, "--config", config, "--site", "Fixture", "--clr", "v4.0" }, cwd = root });
            var source = Path.Combine(fixture, "Default.aspx.cs");
            await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line = Marker(version, "BP_PAGE_LOAD") } } });
            await dap.Request("configurationDone");
            using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(90) }; var http = HttpGet(client, port);
            var stopped = await dap.Event("stopped"); Assert.Equal("breakpoint", stopped.Text("reason"));
            await dap.Request("continue"); using var response = await http; Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            await dap.Request("disconnect", new { terminateDebuggee = true }); await dap.WaitForExit();
            await AssertNoNewIisExpress(before);
        }
        finally { Directory.Delete(root, true); }
    }
    [Theory]
    [InlineData("45", "x86")]
    [InlineData("45", "x64")]
    [InlineData("48", "x86")]
    [InlineData("48", "x64")]
    public async Task TerminateThenDisconnectAcknowledgesBothAndLeavesNoIisExpress(string version, string bitness)
    {
        var before = IisExpressProcesses();
        await using var dap = new DapClient();
        await dap.Request("initialize");
        await dap.Request("launch", new { program = "netfxdbg", args = new[] { "run", "--bitness", bitness, "--path", BuiltFixtures.Fixture(version), "--port", FreePort().ToString(), "--clr", "v4.0" }, cwd = "" });
        var pid = (await dap.Event("process")).Number("systemProcessId");
        using var target = Process.GetProcessById(pid);
        await dap.Request("configurationDone");
        await dap.Request("terminate");
        Assert.True(target.WaitForExit(10000), "IIS Express survived terminate.");
        await dap.Request("disconnect", new { terminateDebuggee = true });
        await dap.WaitForExit();
        await AssertNoNewIisExpress(before);
    }
    [Theory]
    [InlineData("netfxdbg", null)]
    [InlineData("NETFXDBG.EXE", "")]
    [InlineData(@"C:\Fixtures\dotnet\tools\netfxdbg", " ")]
    [InlineData(@"C:\Fixtures\dotnet\tools\netfxdbg.exe", "\t")]
    public void WrapperPathsAndBlankWorkingDirectoriesResolve(string program, string? cwd)
    {
        using var json = JsonDocument.Parse(JsonSerializer.Serialize(new { program, args = new[] { "run", "--bitness", "x64", "--path", BuiltFixtures.Fixture("48"), "--port", "17848", "--clr", "v4.0" }, cwd }));
        Assert.True(LaunchOptions.IsWrapper(program));
        if (cwd?.Any(char.IsControl) == true)
        {
            Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(json.RootElement));
            return;
        }
        var launch = LaunchOptions.Resolve(json.RootElement);
        Assert.Equal(Path.GetFullPath(Environment.CurrentDirectory), launch.WorkingDirectory);
        Assert.Equal(TargetBitness.X64, launch.Bitness);
        Assert.Contains("/clr:v4.0", launch.Arguments);
        Assert.False(LaunchOptions.IsWrapper(@"C:\tools\other.exe"));
    }
    [Fact]
    public async Task InspectAppHostCliExposesFlatAndGroupedSitesWithPhysicalPathFallbacks()
    {
        var root = Path.Combine(BuiltFixtures.Root, "tests", "apphost-" + Guid.NewGuid().ToString("N"));
        try
        {
            var fixture = BuiltFixtures.Fixture("48");
            var missing = Path.Combine(root, "missing");
            var firstDirectory = Path.Combine(root, ".vs", "first"); Directory.CreateDirectory(firstDirectory);
            var secondDirectory = Path.Combine(root, ".vs", "second"); Directory.CreateDirectory(secondDirectory);
            System.Xml.Linq.XElement Application(string path, string physical) => new("application", new System.Xml.Linq.XAttribute("path", path), new System.Xml.Linq.XElement("virtualDirectory", new System.Xml.Linq.XAttribute("path", "/"), new System.Xml.Linq.XAttribute("physicalPath", physical)));
            System.Xml.Linq.XElement Site(string name, params System.Xml.Linq.XElement[] applications) => new("site", new System.Xml.Linq.XAttribute("name", name), new System.Xml.Linq.XAttribute("id", "7"), applications, new System.Xml.Linq.XElement("bindings", new System.Xml.Linq.XElement("binding", new System.Xml.Linq.XAttribute("protocol", "http"), new System.Xml.Linq.XAttribute("bindingInformation", "*:12345:localhost"))));
            void Save(string directory, params System.Xml.Linq.XElement[] sites) => new System.Xml.Linq.XDocument(new System.Xml.Linq.XElement("configuration", new System.Xml.Linq.XElement("system.applicationHost", new System.Xml.Linq.XElement("sites", sites)))).Save(Path.Combine(directory, "applicationhost.config"));
            Save(firstDirectory, Site("Root", Application("/sub", missing), Application("/", fixture)));
            Save(secondDirectory, Site("Fallback", Application("/sub", missing)), Site("Empty"));
            using var json = JsonDocument.Parse(await RunCli("inspect-app-host", "--project-root", root));
            var inspection = json.RootElement;
            Assert.Equal(root, inspection.Text("projectRoot"));
            var configs = inspection.GetProperty("configs").EnumerateArray().ToArray(); Assert.Equal(2, configs.Length);
            Assert.Equal(configs[0].Text("configPath"), inspection.Text("configPath"));
            var sites = inspection.GetProperty("sites").EnumerateArray().ToArray(); Assert.Equal(3, sites.Length);
            Assert.False(string.IsNullOrEmpty(sites[0].Text("name")));
            Assert.Equal(configs[0].Text("configPath"), sites[0].Text("configPath"));
            Assert.True(sites[0].TryGetProperty("physicalPath", out _));
            Assert.Equal(JsonValueKind.Array, sites[0].GetProperty("bindings").ValueKind);
            foreach (var config in configs)
                foreach (var site in config.GetProperty("sites").EnumerateArray())
                {
                    Assert.Equal(config.Text("configPath"), site.Text("configPath"));
                    Assert.Equal(site.GetRawText(), sites.Single(flat => flat.Text("name") == site.Text("name")).GetRawText());
                    Assert.Equal("7", site.Text("id"));
                    var binding = Assert.Single(site.GetProperty("bindings").EnumerateArray());
                    Assert.Equal("http", binding.Text("protocol")); Assert.Equal("*:12345:localhost", binding.Text("bindingInformation"));
                    Assert.Equal(12345, binding.Number("port")); Assert.Equal("localhost", binding.Text("host")); Assert.Equal("http://localhost:12345", binding.Text("url"));
                    Assert.Equal(JsonValueKind.Array, site.GetProperty("applications").ValueKind);
                }
            var rootSite = sites.Single(site => site.Text("name") == "Root");
            Assert.Equal(fixture, rootSite.Text("physicalPath")); Assert.True(rootSite.Flag("physicalPathExists"));
            var fallback = sites.Single(site => site.Text("name") == "Fallback");
            Assert.Equal(missing, fallback.Text("physicalPath")); Assert.False(fallback.Flag("physicalPathExists"));
            var empty = sites.Single(site => site.Text("name") == "Empty");
            Assert.Equal("", empty.Text("physicalPath")); Assert.False(empty.Flag("physicalPathExists"));
        }
        finally { if (Directory.Exists(root)) Directory.Delete(root, true); }
    }
}
