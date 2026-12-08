using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Text.Json;
using NetFxDbg.Core;
using Xunit;

[assembly: CollectionBehavior(DisableTestParallelization = true)]

namespace NetFxDbg.Tests;

public sealed class BuiltFixtures : IAsyncLifetime
{
    public static string Root { get; } = FindRoot();
    public EnvironmentInfo EnvironmentInfo { get; private set; } = null!;
    public MsBuildInfo MsBuild { get; private set; } = null!;
    public static string Fixture(string version) => Path.Combine(Root, "tests", "FixtureWebForms" + version);
    public static string Assembly(string version) => Path.Combine(Fixture(version), "bin", "FixtureWebForms" + version + ".dll");
    private static string FindRoot()
    {
        for (var current = new DirectoryInfo(AppContext.BaseDirectory); current != null; current = current.Parent)
            if (File.Exists(Path.Combine(current.FullName, "NetFxDbg.slnx"))) return current.FullName;
        throw new DirectoryNotFoundException("Solution root not found.");
    }
    public async Task InitializeAsync()
    {
        EnvironmentInfo = new EnvironmentDiscovery().Discover();
        MsBuild = new EnvironmentDiscovery().SelectBestMsBuild();
        var runner = new MsBuildRunner();
        foreach (var version in new[] { "45", "48" })
        {
            var marker = Path.Combine(Fixture(version), "obj", "beforebuild.ran");
            if (File.Exists(marker)) File.Delete(marker);
            var result = await runner.BuildAsync(MsBuild.Path, Path.Combine(Fixture(version), $"FixtureWebForms{version}.csproj"));
            Assert.True(result.ExitCode == 0, result.StandardOutput + result.StandardError);
            Assert.False(File.Exists(marker));
        }
    }
    public Task DisposeAsync() => Task.CompletedTask;
}

public sealed class IterationOneTests : IClassFixture<BuiltFixtures>
{
    private readonly BuiltFixtures _fixtures;
    public IterationOneTests(BuiltFixtures fixtures) => _fixtures = fixtures;

    [Fact]
    public void DiscoversRealEnvironmentAndExactJson()
    {
        Assert.True(_fixtures.MsBuild.HasWebTargets);
        Assert.True(Version.TryParse(_fixtures.MsBuild.Version, out var msbuildVersion) && msbuildVersion.Major >= 15, $"Unexpected MSBuild version: {_fixtures.MsBuild.Version}");
        Assert.True(File.Exists(_fixtures.EnvironmentInfo.IisExpress.X86));
        Assert.True(File.Exists(_fixtures.EnvironmentInfo.IisExpress.X64));
        Assert.Contains("v4.5", _fixtures.EnvironmentInfo.Frameworks);
        Assert.Contains("v4.8", _fixtures.EnvironmentInfo.Frameworks);
        using var json = JsonDocument.Parse(JsonSerializer.Serialize(_fixtures.EnvironmentInfo));
        Assert.Equal(new[] { "msbuilds", "iisExpress", "frameworks", "roslyn" }, json.RootElement.EnumerateObject().Select(property => property.Name));
        Assert.True(json.RootElement.GetProperty("msbuilds")[0].GetProperty("hasWebTargets").GetBoolean());
        var roslyn = json.RootElement.GetProperty("roslyn");
        Assert.Equal(new[] { "serverPath", "buildHostNet472Path", "buildHostNet472Found", "dotnetSdks" }, roslyn.EnumerateObject().Select(property => property.Name));
        Assert.Equal(_fixtures.EnvironmentInfo.Roslyn!.BuildHostNet472Path != null, roslyn.GetProperty("buildHostNet472Found").GetBoolean());
        Assert.Equal(JsonValueKind.Array, roslyn.GetProperty("dotnetSdks").ValueKind);
    }

    [Fact]
    public void DiscoverRoslynLocatesNestedFilesAndSdkVersions()
    {
        var root = Path.Combine(Path.GetTempPath(), "netfxdbg-roslyn-" + Guid.NewGuid().ToString("N"));
        var sdkRoot = Path.Combine(root, "sdks");
        var toolRoot = Path.Combine(root, "tools");
        try
        {
            Directory.CreateDirectory(Path.Combine(root, "tool", ".store", "package", "1.0", "package.win-x64", "1.0", "tools", "net10.0", "win-x64", "BuildHost-net472"));
            Directory.CreateDirectory(Path.Combine(sdkRoot, "8.0.100"));
            Directory.CreateDirectory(Path.Combine(sdkRoot, "10.0.100-preview.1"));
            Directory.CreateDirectory(Path.Combine(toolRoot));
            File.WriteAllText(Path.Combine(root, "tool", ".store", "package", "1.0", "package.win-x64", "1.0", "tools", "net10.0", "win-x64", "BuildHost-net472", "Microsoft.CodeAnalysis.Workspaces.MSBuild.BuildHost.exe"), "");
            File.WriteAllText(Path.Combine(toolRoot, "roslyn-language-server.cmd"), "");
            File.WriteAllText(Path.Combine(sdkRoot, "ignored.txt"), "");
            var roslyn = EnvironmentDiscovery.DiscoverRoslyn(root, toolRoot, sdkRoot);
            Assert.Equal(Path.Combine(toolRoot, "roslyn-language-server.cmd"), roslyn.ServerPath);
            Assert.True(roslyn.BuildHostNet472Found);
            Assert.Contains("BuildHost-net472", roslyn.BuildHostNet472Path);
            Assert.Equal(new[] { "8.0.100", "10.0.100-preview.1" }, roslyn.DotnetSdks);
            var missing = EnvironmentDiscovery.DiscoverRoslyn(Path.Combine(root, "absent"), toolRoot, Path.Combine(root, "absent-sdk"));
            Assert.False(missing.BuildHostNet472Found);
            Assert.Null(missing.BuildHostNet472Path);
            Assert.Empty(missing.DotnetSdks);
        }
        finally { Directory.Delete(root, true); }
    }

    [Fact]
    public void SecurityRejectsShellsTraversalAndMissingFiles()
    {
        Assert.Equal(_fixtures.MsBuild.Path, SecurityValidator.ValidateMsBuildPath(_fixtures.MsBuild.Path));
        Assert.Equal(_fixtures.EnvironmentInfo.IisExpress.X86, SecurityValidator.ValidateIisExpressPath(_fixtures.EnvironmentInfo.IisExpress.X86!, TargetBitness.X86));
        Assert.Equal(_fixtures.EnvironmentInfo.IisExpress.X64, SecurityValidator.ValidateIisExpressPath(_fixtures.EnvironmentInfo.IisExpress.X64!, TargetBitness.X64));
        Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateIisExpressPath(_fixtures.EnvironmentInfo.IisExpress.X64!, TargetBitness.X86));
        foreach (var shell in new[] { Path.Combine(Environment.SystemDirectory, "cmd.exe"), Path.Combine(Environment.SystemDirectory, "WindowsPowerShell", "v1.0", "powershell.exe") })
            Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateMsBuildPath(shell));
        Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateDirectoryWithinRoot(BuiltFixtures.Root, Path.Combine(BuiltFixtures.Root, "..", "escape")));
        Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateDirectoryWithinRoot(BuiltFixtures.Root, BuiltFixtures.Root));
        Assert.Throws<FileNotFoundException>(() => SecurityValidator.ValidateTargetExecutable(Path.Combine(BuiltFixtures.Root, "missing.exe")));
        Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateProjectPath("test\0.csproj"));
        Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateProjectPath("test\n.csproj"));
        Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateVsWherePath(_fixtures.MsBuild.Path));
        Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateProjectPath(BuiltFixtures.Assembly("45")));
    }

    [Fact]
    public async Task FullBuildRunsBeforeBuildAndSafeDoesNot()
    {
        var marker = Path.Combine(BuiltFixtures.Fixture("45"), "obj", "beforebuild.ran");
        File.Delete(marker);
        var project = Path.Combine(BuiltFixtures.Fixture("45"), "FixtureWebForms45.csproj");
        var runner = new MsBuildRunner(); var lines = new List<string>();
        var safe = await runner.BuildAsync(_fixtures.MsBuild.Path, project, stdout: lines.Add);
        Assert.True(safe.ExitCode == 0, safe.StandardOutput + safe.StandardError);
        Assert.False(File.Exists(marker)); Assert.NotEmpty(lines);
        var full = await runner.BuildAsync(_fixtures.MsBuild.Path, project, BuildMode.Full);
        Assert.True(full.ExitCode == 0, full.StandardOutput + full.StandardError);
        Assert.True(File.Exists(marker)); File.Delete(marker);
    }

    [Theory]
    [InlineData("45")]
    [InlineData("48")]
    public void ClassicPdbSymbolsLocalsParametersAndShadowCopy(string version)
    {
        var assembly = BuiltFixtures.Assembly(version); var pdb = Path.ChangeExtension(assembly, ".pdb");
        Assert.StartsWith("Microsoft C/C++ MSF 7.00", Encoding.ASCII.GetString(File.ReadAllBytes(pdb), 0, 32));
        var source = Path.Combine(BuiltFixtures.Fixture(version), "Default.aspx.cs");
        var line = Array.FindIndex(File.ReadAllLines(source), text => text.Contains("// BP_PAGE_LOAD")) + 1;
        using var symbols = new SymbolProvider(assembly);
        var point = Assert.Single(symbols.Find(source.ToUpperInvariant(), line));
        Assert.NotEqual(0u, point.MethodToken); Assert.Equal(0x06000000u, point.MethodToken & 0xff000000u);
        var reverse = symbols.Resolve(point.MethodToken, point.IlOffset); Assert.Equal(point, reverse);
        Assert.Equal(point, symbols.Resolve(point.MethodToken, point.IlOffset + 1));
        var locals = symbols.GetLocals(point.MethodToken);
        foreach (var name in new[] { "greeting", "count", "item", "doubled" }) Assert.Contains(locals, local => local.Name == name && local.ScopeEnd > local.ScopeStart);
        Assert.Contains(symbols.GetParameters(point.MethodToken), parameter => parameter.Name == "sender");
        using (File.Open(assembly, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { }
        using (File.Open(pdb, FileMode.Open, FileAccess.ReadWrite, FileShare.None)) { }
        var shadow = Path.Combine(BuiltFixtures.Root, "tests", "shadow-" + Guid.NewGuid().ToString("N")); Directory.CreateDirectory(shadow);
        try
        {
            var copied = Path.Combine(shadow, Path.GetFileName(assembly)); File.Copy(assembly, copied);
            Assert.False(File.Exists(Path.ChangeExtension(copied, ".pdb")));
            using var shadowSymbols = new SymbolProvider(copied);
            Assert.Equal(point, Assert.Single(shadowSymbols.Find(source, line)));
        }
        finally { Directory.Delete(shadow, true); }
    }

    [Fact]
    public void InspectsNativeManagedAndRunningProcessBitness()
    {
        var x86 = PeBitnessInspector.InspectExecutable(_fixtures.EnvironmentInfo.IisExpress.X86!);
        var x64 = PeBitnessInspector.InspectExecutable(_fixtures.EnvironmentInfo.IisExpress.X64!);
        Assert.Equal(TargetBitness.X86, x86.Bitness); Assert.False(x86.IsManaged);
        Assert.Equal(TargetBitness.X64, x64.Bitness); Assert.False(x64.IsManaged);
        var managed = PeBitnessInspector.InspectExecutable(BuiltFixtures.Assembly("45"));
        Assert.True(managed.IsManaged); Assert.True(managed.IsAnyCpu); Assert.False(managed.Prefers32Bit);
        Assert.Equal(Environment.Is64BitProcess ? TargetBitness.X64 : TargetBitness.X86, PeBitnessInspector.GetProcessBitness(Environment.ProcessId));
    }

    [Theory]
    [InlineData("iisexpress.exe /site:\"Test Site\"", "Test Site")]
    [InlineData("iisexpress.exe \"/path:C:\\Test Site\" /port:1234", "C:\\Test Site")]
    [InlineData("w3wp.exe -ap \"Example App Pool\"", "Example App Pool")]
    [InlineData("iisexpress.exe /port:1234", null)]
    public void ParsesQuotedSitePathAndPool(string command, string? expected) => Assert.Equal(expected, ProcessDiscovery.ParseSite(command));

    [Fact]
    public void ReadsCurrentCommandLineAndPortablePdb()
    {
        Assert.False(string.IsNullOrEmpty(ProcessDiscovery.ReadCommandLine(Environment.ProcessId)));
        var assembly = typeof(SecurityValidator).Assembly.Location;
        using var symbols = new SymbolProvider(assembly);
        var source = Path.Combine(BuiltFixtures.Root, "src", "NetFxDbg.Core", "SecurityValidator.cs");
        var lines = File.ReadAllLines(source);
        var line = Array.FindIndex(lines, text => text.Contains("ArgumentException.ThrowIfNullOrWhiteSpace(path);")) + 1;
        Assert.NotEmpty(symbols.Find(source, line));
    }

    [Fact]
    public async Task RebuildWhileClassicSymbolsRemainLoaded()
    {
        using var symbols = new SymbolProvider(BuiltFixtures.Assembly("48"));
        var result = await new MsBuildRunner().BuildAsync(_fixtures.MsBuild.Path, Path.Combine(BuiltFixtures.Fixture("48"), "FixtureWebForms48.csproj"), BuildMode.Full);
        Assert.True(result.ExitCode == 0, result.StandardOutput + result.StandardError);
        var source = Path.Combine(BuiltFixtures.Fixture("48"), "Default.aspx.cs");
        var line = Array.FindIndex(File.ReadAllLines(source), text => text.Contains("// BP_PAGE_LOAD")) + 1;
        Assert.NotEmpty(symbols.Find(source, line));
    }

    [Fact]
    public void ParsesApplicationHostAndRejectsTraversal()
    {
        var root = Path.Combine(BuiltFixtures.Root, "tests", "apphost-" + Guid.NewGuid().ToString("N"));
        var directory = Path.Combine(root, ".vs", "site", "config"); Directory.CreateDirectory(directory);
        try
        {
            var config = new System.Xml.Linq.XDocument(new System.Xml.Linq.XElement("configuration", new System.Xml.Linq.XElement("system.applicationHost", new System.Xml.Linq.XElement("sites", new System.Xml.Linq.XElement("site", new System.Xml.Linq.XAttribute("name", "Test Site"), new System.Xml.Linq.XAttribute("id", "7"),
                new System.Xml.Linq.XElement("application", new System.Xml.Linq.XAttribute("path", "/"), new System.Xml.Linq.XElement("virtualDirectory", new System.Xml.Linq.XAttribute("path", "/"), new System.Xml.Linq.XAttribute("physicalPath", root))),
                new System.Xml.Linq.XElement("bindings", new System.Xml.Linq.XElement("binding", new System.Xml.Linq.XAttribute("protocol", "http"), new System.Xml.Linq.XAttribute("bindingInformation", "*:12345:localhost"))))))));
            config.Save(Path.Combine(directory, "applicationhost.config"));
            var inspection = new AppHostInspector().Inspect(root); var site = Assert.Single(Assert.Single(inspection.Configs).Sites);
            Assert.Equal("Test Site", site.Name); Assert.Equal("7", site.Id);
            var binding = Assert.Single(site.Bindings); Assert.Equal(12345, binding.Port); Assert.Equal("http://localhost:12345", binding.Url);
            Assert.True(Assert.Single(site.Applications).PhysicalPathExists);
            Assert.Equal("/", Assert.Single(site.Applications).Path);
            Assert.Throws<ArgumentException>(() => SecurityValidator.ValidateDirectoryWithinRoot(root, Path.Combine(root, "..", "escape")));
            using var json = JsonDocument.Parse(JsonSerializer.Serialize(inspection)); Assert.True(json.RootElement.TryGetProperty("projectRoot", out _));
        }
        finally { Directory.Delete(root, true); }
    }

    [Theory]
    [InlineData("45", TargetBitness.X86)]
    [InlineData("48", TargetBitness.X64)]
    public async Task JobHostServesPageAndLeavesNoTestProcess(string version, TargetBitness bitness)
    {
        var listener = new TcpListener(IPAddress.Loopback, 0); listener.Start(); var port = ((IPEndPoint)listener.LocalEndpoint).Port; listener.Stop();
        var host = new JobObjectProcessHost(); Process? process = null; var output = new System.Collections.Concurrent.ConcurrentQueue<string>();
        try
        {
            process = host.Launch(bitness == TargetBitness.X86 ? _fixtures.EnvironmentInfo.IisExpress.X86! : _fixtures.EnvironmentInfo.IisExpress.X64!, bitness,
                directory: BuiltFixtures.Fixture(version), port: port, stdout: output.Enqueue, stderr: output.Enqueue);
            Assert.Equal(bitness, PeBitnessInspector.GetProcessBitness(process.Id));
            using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(3) };
            string? response = null; var timer = Stopwatch.StartNew();
            while (timer.Elapsed < TimeSpan.FromSeconds(45))
            {
                Assert.False(process.HasExited, string.Join(Environment.NewLine, output));
                try { using var result = await client.GetAsync($"http://localhost:{port}/Default.aspx"); var text = await result.Content.ReadAsStringAsync(); Assert.True(result.StatusCode == HttpStatusCode.OK, text); response = text; break; }
                catch (HttpRequestException) { await Task.Delay(200); }
                catch (TaskCanceledException) { await Task.Delay(200); }
            }
            Assert.NotNull(response); Assert.Contains("Hello WebForms: 42 -&gt; 84", WebUtility.HtmlEncode(WebUtility.HtmlDecode(response)));
            var listed = Assert.Single(new ProcessDiscovery().List(), item => item.Pid == process.Id);
            Assert.Equal(bitness == TargetBitness.X86 ? "x86" : "x64", listed.Bitness);
            Assert.Contains($"/port:{port}", listed.CommandLine); Assert.Equal(BuiltFixtures.Fixture(version), listed.Site);
        }
        finally
        {
            host.Dispose(); host.Dispose();
            if (process != null) { Assert.True(process.WaitForExit(10000), "Test IIS Express survived job disposal."); process.Dispose(); }
        }
    }
}
