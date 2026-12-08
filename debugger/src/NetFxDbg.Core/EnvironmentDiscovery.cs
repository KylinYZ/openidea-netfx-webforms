using System.Diagnostics;
using System.Text.Json;
using System.Text.Json.Serialization;

namespace NetFxDbg.Core;

public sealed record MsBuildInfo(
    [property: JsonPropertyName("path")] string Path,
    [property: JsonPropertyName("version")] string Version,
    [property: JsonPropertyName("displayName")] string DisplayName,
    [property: JsonPropertyName("installationPath")] string InstallationPath,
    [property: JsonPropertyName("hasWebTargets")] bool HasWebTargets);
public sealed record IisExpressInfo(
    [property: JsonPropertyName("x86")] string? X86,
    [property: JsonPropertyName("x64")] string? X64);
public sealed record RoslynInfo(
    [property: JsonPropertyName("serverPath")] string? ServerPath,
    [property: JsonPropertyName("buildHostNet472Path")] string? BuildHostNet472Path,
    [property: JsonPropertyName("buildHostNet472Found")] bool BuildHostNet472Found,
    [property: JsonPropertyName("dotnetSdks")] string[] DotnetSdks);
public sealed record EnvironmentInfo(
    [property: JsonPropertyName("msbuilds")] MsBuildInfo[] MsBuilds,
    [property: JsonPropertyName("iisExpress")] IisExpressInfo IisExpress,
    [property: JsonPropertyName("frameworks")] string[] Frameworks,
    [property: JsonPropertyName("roslyn")] RoslynInfo? Roslyn = null);

public sealed class EnvironmentDiscovery
{
    internal sealed record VsInstance(string InstallationPath, string Version, string DisplayName);

    internal static IReadOnlyList<VsInstance> ReadVisualStudioInstances()
    {
        var path = SecurityValidator.ProgramDirectories.Select(root => Path.Combine(root, "Microsoft Visual Studio", "Installer", "vswhere.exe")).FirstOrDefault(File.Exists);
        if (path == null) return Array.Empty<VsInstance>();
        var start = new ProcessStartInfo(SecurityValidator.ValidateVsWherePath(path)) { UseShellExecute = false, RedirectStandardOutput = true, CreateNoWindow = true };
        foreach (var argument in new[] { "-all", "-products", "*", "-requires", "Microsoft.Component.MSBuild", "-format", "json", "-utf8" }) start.ArgumentList.Add(argument);
        start.StandardOutputEncoding = System.Text.Encoding.UTF8;
        using var process = Process.Start(start) ?? throw new InvalidOperationException("Cannot start vswhere.");
        var json = process.StandardOutput.ReadToEnd();
        process.WaitForExit();
        if (process.ExitCode != 0) throw new InvalidOperationException("vswhere failed.");
        using var document = JsonDocument.Parse(json);
        return document.RootElement.EnumerateArray().Select(instance => new VsInstance(
            instance.GetProperty("installationPath").GetString()!, instance.GetProperty("installationVersion").GetString()!,
            instance.TryGetProperty("displayName", out var name) ? name.GetString()! : "Visual Studio")).ToArray();
    }

    internal static string IisPath(TargetBitness bitness) => Path.Combine(bitness == TargetBitness.X86
        ? Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86) : SecurityValidator.ProgramFiles64, "IIS Express", "iisexpress.exe");

    public EnvironmentInfo Discover()
    {
        var builds = ReadVisualStudioInstances().Select(instance =>
        {
            var executable = new[] { "Current", "15.0" }.Select(version => Path.Combine(instance.InstallationPath, "MSBuild", version, "Bin", "MSBuild.exe")).FirstOrDefault(File.Exists);
            var targetsRoot = Path.Combine(instance.InstallationPath, "MSBuild", "Microsoft", "VisualStudio");
            var webTargets = Directory.Exists(targetsRoot) && Directory.EnumerateDirectories(targetsRoot, "v*")
                .Any(directory => File.Exists(Path.Combine(directory, "WebApplications", "Microsoft.WebApplication.targets")));
            return executable == null ? null : new MsBuildInfo(executable, instance.Version, instance.DisplayName, instance.InstallationPath, webTargets);
        }).OfType<MsBuildInfo>().OrderByDescending(build => build.HasWebTargets).ThenByDescending(build => Version.Parse(build.Version)).ToArray();
        var frameworkRoot = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86), "Reference Assemblies", "Microsoft", "Framework", ".NETFramework");
        var frameworks = Directory.Exists(frameworkRoot) ? Directory.EnumerateDirectories(frameworkRoot).Select(Path.GetFileName)
            .OfType<string>().Where(name => name.StartsWith("v4.", StringComparison.OrdinalIgnoreCase) && Version.TryParse(name[1..], out _))
            .OrderBy(name => Version.Parse(name[1..])).ToArray() : [];
        return new EnvironmentInfo(builds, new IisExpressInfo(File.Exists(IisPath(TargetBitness.X86)) ? IisPath(TargetBitness.X86) : null,
            File.Exists(IisPath(TargetBitness.X64)) ? IisPath(TargetBitness.X64) : null), frameworks, DiscoverRoslyn());
    }

    public static RoslynInfo DiscoverRoslyn() => DiscoverRoslyn(
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "ai.l0ng.openidea", "tools", "roslyn-language-server"),
        Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.UserProfile), ".dotnet", "tools"),
        Path.Combine(SecurityValidator.ProgramFiles64, "dotnet", "sdk"));

    public static RoslynInfo DiscoverRoslyn(string openIdeaRoot, string dotnetToolsRoot, string sdkRoot)
    {
        var roots = new[] { openIdeaRoot, dotnetToolsRoot };
        var files = roots.SelectMany(root => Directory.Exists(root)
            ? Directory.EnumerateFiles(root, "*", new EnumerationOptions { RecurseSubdirectories = true, IgnoreInaccessible = true, AttributesToSkip = FileAttributes.ReparsePoint })
            : []).ToArray();
        var server = roots.SelectMany(root => new[] { Path.Combine(root, "bin"), root, Path.Combine(root, "tool") })
            .SelectMany(root => new[] { "roslyn-language-server.cmd", "roslyn-language-server.exe" }.Select(name => Path.Combine(root, name)))
            .FirstOrDefault(File.Exists);
        server ??= files.Where(path => Path.GetFileName(path) is "roslyn-language-server.cmd" or "roslyn-language-server.exe")
            .OrderBy(path => path, StringComparer.OrdinalIgnoreCase).FirstOrDefault();
        var buildHost = files.Where(path => Path.GetFileName(path).Equals("Microsoft.CodeAnalysis.Workspaces.MSBuild.BuildHost.exe", StringComparison.OrdinalIgnoreCase)
                && string.Equals(Path.GetFileName(Path.GetDirectoryName(path)), "BuildHost-net472", StringComparison.OrdinalIgnoreCase))
            .OrderBy(path => path, StringComparer.OrdinalIgnoreCase).FirstOrDefault();
        var sdks = Directory.Exists(sdkRoot) ? Directory.EnumerateDirectories(sdkRoot)
            .Select(Path.GetFileName).OfType<string>().Where(name => Version.TryParse(name.Split('-')[0], out _))
            .OrderBy(name => Version.Parse(name.Split('-')[0])).ThenBy(name => name, StringComparer.Ordinal).ToArray() : [];
        return new RoslynInfo(server, buildHost, buildHost != null, sdks);
    }

    public MsBuildInfo SelectBestMsBuild() => Discover().MsBuilds.FirstOrDefault() ?? throw new FileNotFoundException("MSBuild not installed.");
}
