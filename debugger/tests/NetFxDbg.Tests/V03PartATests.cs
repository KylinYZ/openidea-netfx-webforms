using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text.Json;
using NetFxDbg.Core;
using Xunit;

namespace NetFxDbg.Tests;

public sealed class V03PartATests(BuiltFixtures fixtures) : IClassFixture<BuiltFixtures>
{
    private static int FreePort()
    {
        var listener = new TcpListener(IPAddress.Loopback, 0); listener.Start();
        var port = ((IPEndPoint)listener.LocalEndpoint).Port; listener.Stop(); return port;
    }
    private static async Task<HttpResponseMessage> Get(HttpClient client, int port)
    {
        for (var i = 0; i < 100; i++) {
            try { return await client.GetAsync($"http://localhost:{port}/Default.aspx"); }
            catch (HttpRequestException) { await Task.Delay(100); }
        }
        throw new TimeoutException("IIS Express did not listen.");
    }
    private static async Task<(int Code, string Output, string Error)> Cli(params string[] arguments)
    {
        using var process = new Process { StartInfo = new(DapClient.Cli) { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true } };
        foreach (var argument in arguments) process.StartInfo.ArgumentList.Add(argument);
        process.Start(); var output = process.StandardOutput.ReadToEndAsync(); var error = process.StandardError.ReadToEndAsync();
        await process.WaitForExitAsync(); return (process.ExitCode, await output, await error);
    }
    [Theory]
    [InlineData("w3wp.exe -ap \"My Pool\" -v v4.0", "My Pool")]
    [InlineData("w3wp.exe -AP Simple", "Simple")]
    [InlineData("iisexpress.exe /site:Example", null)]
    [InlineData(null, null)]
    public void ParsesAppPool(string? command, string? pool) => Assert.Equal(pool, ProcessDiscovery.ParseAppPool(command));

    [Fact]
    public void ValidatesAttachWrapper()
    {
        JsonElement Args(params string[] argv) => JsonSerializer.SerializeToElement(new { program = "netfxdbg", args = argv });
        Assert.True(LaunchOptions.TryResolveAttachWrapper(Args("attach", "--pid", Environment.ProcessId.ToString(), "--cwd", BuiltFixtures.Root), out var pid, out var cwd));
        Assert.Equal(Environment.ProcessId, pid); Assert.Equal(BuiltFixtures.Root, cwd);
        Assert.Equal(PeBitnessInspector.GetProcessBitness(pid), LaunchOptions.DetermineBitness(Args("attach", "--pid", pid.ToString()), false));
        foreach (var argv in new[] { new[] { "attach" }, ["attach", "--pid", "0"], ["attach", "--pid", "-1"], ["attach", "--pid", "2147483648"], ["attach", "--pid", "1\n"], ["attach", "--pid", "1", "--unknown", "x"], ["attach", "--pid", "1", "--pid", "2"], ["attach", "--pid", "1", "--cwd", "\t"] })
            Assert.Throws<ArgumentException>(() => LaunchOptions.TryResolveAttachWrapper(Args(argv), out _, out _));
        Assert.False(LaunchOptions.TryResolveAttachWrapper(Args("run"), out _, out _));
    }

    [Fact]
    public async Task BuildModesSolutionsAndAbsoluteDiagnosticPaths()
    {
        var root = Path.Combine(BuiltFixtures.Root, "tests", "v03-build-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(root);
        try {
            var project = Path.Combine(BuiltFixtures.Fixture("45"), "FixtureWebForms45.csproj");
            var solution = Path.Combine(root, "Fixture.SLN");
            File.WriteAllText(solution, $$"""
                Microsoft Visual Studio Solution File, Format Version 12.00
                # Visual Studio Version 17
                Project("{FAE04EC0-301F-11D3-BF4B-00C04F79EFBC}") = "FixtureWebForms45", "{{project}}", "{37C2FF14-286C-4B20-B1F6-9136A0C44045}"
                EndProject
                Global
                    GlobalSection(SolutionConfigurationPlatforms) = preSolution
                        Debug|Any CPU = Debug|Any CPU
                    EndGlobalSection
                    GlobalSection(ProjectConfigurationPlatforms) = postSolution
                        {37C2FF14-286C-4B20-B1F6-9136A0C44045}.Debug|Any CPU.ActiveCfg = Debug|AnyCPU
                        {37C2FF14-286C-4B20-B1F6-9136A0C44045}.Debug|Any CPU.Build.0 = Debug|AnyCPU
                    EndGlobalSection
                EndGlobal
                """);
            var runner = new MsBuildRunner();
            foreach (var mode in new[] { BuildMode.Full, BuildMode.Clean, BuildMode.Rebuild, BuildMode.Safe }) {
                var result = await runner.BuildAsync(fixtures.MsBuild.Path, solution, mode);
                Assert.True(result.ExitCode == 0, result.StandardOutput + result.StandardError);
                Assert.True(File.Exists(BuiltFixtures.Assembly("45")) == (mode != BuildMode.Clean),
                    $"Unexpected output state after solution {mode}:{Environment.NewLine}{result.StandardOutput}{result.StandardError}");
            }
            var broken = Path.Combine(root, "Broken.csproj"); var source = Path.Combine(root, "Broken.cs");
            File.WriteAllText(source, "class Broken { void Method() { missing; } }");
            File.WriteAllText(broken, """
                <Project xmlns="http://schemas.microsoft.com/developer/msbuild/2003">
                <PropertyGroup><TargetFrameworkVersion>v4.8</TargetFrameworkVersion><OutputType>Library</OutputType><OutputPath>bin\</OutputPath></PropertyGroup>
                <ItemGroup><Compile Include="Broken.cs" /></ItemGroup>
                <Import Project="$(MSBuildBinPath)\Microsoft.CSharp.targets" />
                </Project>
                """);
            var failed = await runner.BuildAsync(fixtures.MsBuild.Path, broken);
            Assert.NotEqual(0, failed.ExitCode); Assert.Contains(source + "(", failed.StandardOutput);
        }
        finally { Directory.Delete(root, true); }
    }

    [Fact]
    public async Task ProcessSchemaAndDirectAttachGuidance()
    {
        var port = FreePort(); using var job = new JobObjectProcessHost();
        using var target = job.Launch(fixtures.EnvironmentInfo.IisExpress.X64!, TargetBitness.X64, directory: BuiltFixtures.Fixture("48"), port: port);
        var result = await Cli("ps", "--json"); Assert.Equal(0, result.Code);
        var process = Assert.Single(JsonDocument.Parse(result.Output).RootElement.EnumerateArray(), p => p.Number("pid") == target.Id);
        Assert.Equal(new[] { "pid", "name", "bitness", "commandLine", "site", "appPool", "isElevatedRequired" }, process.EnumerateObject().Select(p => p.Name));
        Assert.Equal("x64", process.Text("bitness")); Assert.Equal(JsonValueKind.Null, process.GetProperty("appPool").ValueKind);
        Assert.False(process.Flag("isElevatedRequired"));
        var direct = await Cli("attach", "--pid", target.Id.ToString());
        Assert.Equal(1, direct.Code); Assert.Contains("--interpreter=vscode", direct.Error);
        job.Dispose(); Assert.True(target.WaitForExit(10000));
    }

    [Theory]
    [InlineData("x64", false)]
    [InlineData("x86", false)]
    [InlineData("x64", true)]
    public async Task InlineAspxBreakpointAndAttachWrapperDetach(string bitness, bool attach)
    {
        var port = FreePort(); var fixture = BuiltFixtures.Fixture("48"); var source = Path.Combine(fixture, "Default.aspx");
        var line = Array.FindIndex(File.ReadAllLines(source), s => s.Contains("BP_ASPX_INLINE")) + 1;
        using var host = new JobObjectProcessHost();
        using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(90) };
        using var target = attach ? host.Launch(fixtures.EnvironmentInfo.IisExpress.X64!, TargetBitness.X64, directory: fixture, port: port) : null;
        if (attach) { using var warmup = await Get(client, port); Assert.Equal(HttpStatusCode.OK, warmup.StatusCode); }
        await using var dap = new DapClient(); await dap.Request("initialize");
        await dap.Request("launch", new { program = "netfxdbg", args = attach ? new[] { "attach", "--pid", target!.Id.ToString(), "--cwd", fixture } : new[] { "run", "--bitness", bitness, "--path", fixture, "--port", port.ToString() }, cwd = fixture, symbolSearchPaths = new[] { Path.Combine(fixture, "bin") }, justMyCode = true });
        var pid = (await dap.Event("process")).Number("systemProcessId");
        using var debuggee = Process.GetProcessById(pid);
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line } } });
        await dap.Request("configurationDone"); var http = Get(client, port);
        var stopped = await dap.Event("stopped"); Assert.Equal("breakpoint", stopped.Text("reason"));
        var frame = (await dap.Request("stackTrace", new { threadId = stopped.Number("threadId") })).GetProperty("stackFrames")[0];
        Assert.Equal(source, frame.GetProperty("source").Text("path"), ignoreCase: true); Assert.Equal(line, frame.Number("line"));
        var scope = (await dap.Request("scopes", new { frameId = frame.Number("id") })).GetProperty("scopes")[0];
        var locals = (await dap.Request("variables", new { variablesReference = scope.Number("variablesReference") })).GetProperty("variables");
        Assert.Contains(locals.EnumerateArray(), v => v.Text("name") == "inlineTag" && v.Text("value") == "\"InlineAspx:99\"");
        await dap.Request("continue"); using var response = await http; Assert.Equal(HttpStatusCode.OK, response.StatusCode); Assert.Contains("InlineAspx:99", await response.Content.ReadAsStringAsync());
        await dap.Request("disconnect"); await dap.WaitForExit();
        if (attach) { Assert.False(target!.HasExited); using var after = await Get(client, port); Assert.Equal(HttpStatusCode.OK, after.StatusCode); host.Dispose(); }
        Assert.True(debuggee.WaitForExit(10000));
    }

    [Theory]
    [InlineData("all", "ArgumentException", "exception", false)]
    [InlineData("all", "InvalidOperationException", "exception", true)]
    [InlineData("all", "ArgumentException; System.InvalidOperationException", "exception", true)]
    [InlineData("user-unhandled", "", "exception", false)]
    [InlineData("user-unhandled", "InvalidOperationException", "unhandled", true)]
    [InlineData("user-unhandled", "InvalidOperationException", "framework-caught", true)]
    public async Task ExceptionConditionsInfoAndJustMyCode(string filterId, string condition, string action, bool shouldStop)
    {
        var fixture = Path.Combine(BuiltFixtures.Root, "tests", "FixtureConsole");
        var build = await new MsBuildRunner().BuildAsync(fixtures.MsBuild.Path, Path.Combine(fixture, "FixtureConsole.csproj"), configuration: "Release");
        Assert.True(build.ExitCode == 0, build.StandardOutput);
        await using var dap = new DapClient();
        var capabilities = await dap.Request("initialize"); Assert.True(capabilities.Flag("supportsExceptionInfoRequest")); Assert.True(capabilities.Flag("supportsExceptionFilterOptions"));
        await dap.Request("launch", new { program = Path.Combine(fixture, "bin", "FixtureConsole.exe"), args = new[] { action }, cwd = fixture, justMyCode = true });
        var result = await dap.Request("setExceptionBreakpoints", new { filters = Array.Empty<string>(), filterOptions = new[] { new { filterId, condition } } });
        Assert.True(Assert.Single(result.GetProperty("breakpoints").EnumerateArray()).Flag("verified"));
        await dap.Request("configurationDone");
        if (shouldStop) {
            var stopped = await dap.Event("stopped"); Assert.Equal("exception", stopped.Text("reason"));
            var info = await dap.Request("exceptionInfo", new { threadId = stopped.Number("threadId") });
            Assert.Equal("System.InvalidOperationException", info.Text("exceptionId"));
            Assert.Contains("Fixture", info.Text("description")); Assert.Equal(info.Text("exceptionId"), info.GetProperty("details").Text("typeName"));
            Assert.Equal(filterId == "all" ? "always" : action == "framework-caught" ? "userUnhandled" : "unhandled", info.Text("breakMode"));
            await dap.Request("setExceptionBreakpoints", new { filters = Array.Empty<string>() });
            if (action == "unhandled") { await dap.Request("disconnect", new { terminateDebuggee = true }); await dap.WaitForExit(); return; }
            await dap.Request("continue");
        }
        Assert.Equal(7, (await dap.Event("exited")).Number("exitCode"));
        if (!shouldStop) Assert.DoesNotContain("\"reason\":\"exception\"", dap.Log);
        await dap.Request("disconnect"); await dap.WaitForExit();
    }
}
