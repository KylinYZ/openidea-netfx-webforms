using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text.Json;
using System.Xml;
using System.Xml.Linq;
using NetFxDbg.Core;
using Xunit;

namespace NetFxDbg.Tests;

public sealed class IterationFourTests : IClassFixture<BuiltFixtures>
{
    private static string Iis => new EnvironmentDiscovery().Discover().IisExpress.X64!;
    private static JsonElement Args(string program, string[]? args = null, string? cwd = null, string[]? symbols = null) =>
        JsonSerializer.SerializeToElement(new { program, args = args ?? [], cwd, bitness = "x64", symbolSearchPaths = symbols ?? [] });
    private static Dictionary<string, string> ConfigOptions(string config, string site = "fixture") =>
        new() { ["bitness"] = "x64", ["config"] = config, ["site"] = site };
    private static Dictionary<string, string> PathOptions(string path) =>
        new() { ["bitness"] = "x64", ["path"] = path, ["port"] = "12345" };
    private static string NewDirectory()
    {
        var path = Path.Combine(BuiltFixtures.Root, "tests", "iteration-four-" + Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(path); return path;
    }
    private static string Config(string root)
    {
        var path = Path.Combine(root, "applicationhost.config");
        new XDocument(new XElement("configuration", new XElement("site", new XAttribute("name", "Fixture"),
            new XElement("virtualDirectory", new XAttribute("physicalPath", root))))).Save(path);
        return path;
    }

    [Theory]
    [InlineData("\0")]
    [InlineData("\r")]
    [InlineData("\n")]
    [InlineData("\t")]
    public void RejectsControlCharactersAcrossLaunchInputs(string control)
    {
        var root = NewDirectory();
        try
        {
            var config = Config(root);
            Assert.Throws<ArgumentException>(() => LaunchOptions.ResolveRun(ConfigOptions(config, "fixture" + control)));
            Assert.Throws<ArgumentException>(() => LaunchOptions.ResolveRun(ConfigOptions(config + control)));
            Assert.Throws<ArgumentException>(() => LaunchOptions.ResolveRun(PathOptions(root + control)));
            // Validation must happen before executable inspection, including managed launch inputs.
            foreach (var program in new[] { Iis, Path.Combine(BuiltFixtures.Root, "tests", "FixtureConsole", "bin", "FixtureConsole.exe") })
            {
                Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(program, cwd: control)));
                Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(program, ["valid", "bad" + control], root)));
                Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(program, cwd: root, symbols: [root, root + control])));
            }
        }
        finally { Directory.Delete(root, true); }
    }

    [Fact]
    public void ValidatesConfigPathSiteAndCanonicalArguments()
    {
        var root = NewDirectory();
        try
        {
            var config = Config(root);
            var run = LaunchOptions.ResolveRun(ConfigOptions(config));
            Assert.Contains(Path.Combine(root, "bin"), run.SymbolSearchPaths);
            var direct = LaunchOptions.Resolve(Args(Iis, ["/config:" + config, "/site:fIXTURE"], root));
            Assert.Contains(Path.Combine(root, "bin"), direct.SymbolSearchPaths);
            foreach (var site in new[] { "", " " })
            {
                Assert.Throws<ArgumentException>(() => LaunchOptions.ResolveRun(ConfigOptions(config, site)));
                Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(Iis, ["/site:" + site], root)));
            }
            var missing = Path.Combine(root, "missing");
            Assert.Throws<FileNotFoundException>(() => LaunchOptions.ResolveRun(ConfigOptions(missing)));
            Assert.Throws<FileNotFoundException>(() => LaunchOptions.Resolve(Args(Iis, ["/config:" + missing], root)));
            Assert.Throws<DirectoryNotFoundException>(() => LaunchOptions.Resolve(Args(Iis, ["/path:" + missing], root)));
            Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(Iis, ["/config:"], root)));
            Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(Iis, ["/path:"], root)));
            File.WriteAllText(config, "<invalid>");
            Assert.Throws<XmlException>(() => LaunchOptions.ResolveRun(ConfigOptions(config)));
            var normalized = LaunchOptions.Resolve(Args(Iis, ["/path:" + Path.Combine(root, ".")], root, [Path.Combine(root, ".")]));
            Assert.Contains("/path:" + root, normalized.Arguments);
            Assert.Contains(root, normalized.SymbolSearchPaths);
        }
        finally { Directory.Delete(root, true); }
    }

    [Fact]
    public void RejectsJunctionConfigPathAndWorkingDirectory()
    {
        var root = NewDirectory();
        var target = Path.Combine(root, "target"); Directory.CreateDirectory(target);
        var junction = Path.Combine(root, "junction");
        try
        {
            Config(target);
            // Directory junctions do not require the symbolic-link privilege on Windows.
            using var command = new Process { StartInfo = new ProcessStartInfo("cmd.exe") { UseShellExecute = false, CreateNoWindow = true, RedirectStandardOutput = true, RedirectStandardError = true } };
            foreach (var argument in new[] { "/c", "mklink", "/J", junction, target }) command.StartInfo.ArgumentList.Add(argument);
            command.Start(); command.WaitForExit();
            Assert.True(command.ExitCode == 0, command.StandardOutput.ReadToEnd() + command.StandardError.ReadToEnd());
            var config = Path.Combine(junction, "applicationhost.config");
            Assert.Throws<ArgumentException>(() => SecurityValidator.RejectReparsePoints(junction));
            Assert.Throws<ArgumentException>(() => SecurityValidator.ExistingFile(config));
            Assert.Throws<ArgumentException>(() => LaunchOptions.ResolveRun(ConfigOptions(config)));
            Assert.Throws<ArgumentException>(() => LaunchOptions.ResolveRun(PathOptions(junction)));
            Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(Iis, ["/config:" + config], root)));
            Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(Iis, ["/path:" + junction], root)));
            Assert.Throws<ArgumentException>(() => LaunchOptions.Resolve(Args(Iis, cwd: junction)));
        }
        finally
        {
            if (Directory.Exists(junction)) Directory.Delete(junction);
            Directory.Delete(root, true);
        }
    }

    private static int FreePort()
    {
        var listener = new TcpListener(IPAddress.Loopback, 0); listener.Start();
        var port = ((IPEndPoint)listener.LocalEndpoint).Port; listener.Stop(); return port;
    }
    private static async Task<HttpResponseMessage> Get(HttpClient client, int port)
    {
        for (var i = 0; i < 100; i++)
        {
            try { return await client.GetAsync($"http://localhost:{port}/Default.aspx"); }
            catch (HttpRequestException) { await Task.Delay(100); }
        }
        throw new TimeoutException("IIS Express did not listen.");
    }

    [Theory]
    [InlineData("x86")]
    [InlineData("x64")]
    public async Task PauseWithoutManagedThreadsReturnsErrorAndDoesNotFreezeHttp(string bitness)
    {
        var port = FreePort();
        await using var dap = new DapClient();
        await dap.Request("initialize");
        await dap.Request("launch", new { program = "netfxdbg", args = new[] { "run", "--bitness", bitness, "--path", BuiltFixtures.Fixture("48"), "--port", port.ToString() } });
        await dap.Request("configurationDone");
        var response = await dap.RequestRaw("pause");
        Assert.False(response.Flag("success"), response.GetRawText());
        Assert.Contains("No managed threads are available to pause yet.", response.GetRawText());
        using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(30) };
        using var http = await Get(client, port); Assert.Equal(HttpStatusCode.OK, http.StatusCode);
        await dap.Request("disconnect", new { terminateDebuggee = true }); await dap.WaitForExit();
    }

    [Theory]
    [InlineData("x86")]
    [InlineData("x64")]
    public async Task PauseAtBreakpointDoesNotLeakStopCount(string bitness)
    {
        var port = FreePort(); var source = Path.Combine(BuiltFixtures.Fixture("48"), "Default.aspx.cs");
        var line = Array.FindIndex(File.ReadAllLines(source), text => text.Contains("BP_PAGE_LOAD")) + 1;
        await using var dap = new DapClient();
        await dap.Request("initialize");
        await dap.Request("launch", new { program = "netfxdbg", args = new[] { "run", "--bitness", bitness, "--path", BuiltFixtures.Fixture("48"), "--port", port.ToString() } });
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line } } });
        await dap.Request("configurationDone");
        using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(30) };
        var http = Get(client, port);
        Assert.Equal("breakpoint", (await dap.Event("stopped")).Text("reason"));
        await dap.Request("pause"); await dap.Request("pause");
        await dap.Request("continue");
        using var response = await http; Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        await dap.Request("disconnect", new { terminateDebuggee = true }); await dap.WaitForExit();
    }

    [Fact]
    public async Task AppDomainUnloadUnverifiesBreakpointsAndAllowsClearAndDetach()
    {
        var root = NewDirectory();
        try
        {
            var fixture = BuiltFixtures.Fixture("48");
            foreach (var file in new[] { "Default.aspx", "Default.aspx.cs", "Web.config" })
                File.Copy(Path.Combine(fixture, file), Path.Combine(root, file));
            Directory.CreateDirectory(Path.Combine(root, "bin"));
            foreach (var file in Directory.GetFiles(Path.Combine(fixture, "bin")))
                File.Copy(file, Path.Combine(root, "bin", Path.GetFileName(file)));
            var port = FreePort();
            using var host = new JobObjectProcessHost();
            using var process = host.Launch(Iis, TargetBitness.X64, directory: root, port: port);
            using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(30) };
            using (var warmup = await Get(client, port)) Assert.Equal(HttpStatusCode.OK, warmup.StatusCode);
            await using var dap = new DapClient();
            await dap.Request("initialize");
            await dap.Request("attach", new { processId = process.Id, cwd = root });
            // The copied PDB retains the original source document path.
            var source = Path.Combine(fixture, "Default.aspx.cs");
            var line = Array.FindIndex(File.ReadAllLines(source), text => text.Contains("BP_PAGE_LOAD")) + 1;
            await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line } } });
            await dap.Request("configurationDone");
            JsonElement change;
            do { change = await dap.Event("breakpoint"); } while (!change.GetProperty("breakpoint").Flag("verified"));
            var id = change.GetProperty("breakpoint").Number("id");
            // A config change recycles this isolated application's AppDomain and neuters its COM proxies.
            await File.AppendAllTextAsync(Path.Combine(root, "Web.config"), "\r\n");
            do { change = await dap.Event("breakpoint"); } while (change.GetProperty("breakpoint").Flag("verified"));
            Assert.Equal("changed", change.Text("reason"));
            Assert.Equal(id, change.GetProperty("breakpoint").Number("id"));
            await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = Array.Empty<object>() });
            await dap.Request("disconnect", new { terminateDebuggee = false }); await dap.WaitForExit();
            Assert.False(process.HasExited);
            using var response = await Get(client, port); Assert.Equal(HttpStatusCode.OK, response.StatusCode);
            host.Dispose(); Assert.True(process.WaitForExit(10000));
        }
        finally { Directory.Delete(root, true); }
    }
}
