using System.Diagnostics;
using System.Text;

namespace NetFxDbg.Core;

public enum BuildMode { Safe, Full }
public sealed record BuildResult(int ExitCode, string StandardOutput, string StandardError);

public sealed class MsBuildRunner
{
    public async Task<BuildResult> BuildAsync(string msBuildPath, string projectPath, BuildMode mode = BuildMode.Safe,
        string configuration = "Debug", Action<string>? stdout = null, Action<string>? stderr = null, CancellationToken cancellationToken = default)
    {
        if (configuration is not ("Debug" or "Release")) throw new ArgumentException("Configuration must be Debug or Release.");
        if (!Enum.IsDefined(mode)) throw new ArgumentOutOfRangeException(nameof(mode));
        var start = new ProcessStartInfo(SecurityValidator.ValidateMsBuildPath(msBuildPath)) {
            UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true, CreateNoWindow = true };
        foreach (var argument in new[] { SecurityValidator.ValidateProjectPath(projectPath), "/nologo", $"/p:Configuration={configuration}",
            mode == BuildMode.Safe ? "/t:ResolveReferences;CoreCompile;CopyFilesToOutputDirectory" : "/t:Build" }) start.ArgumentList.Add(argument);
        using var process = Process.Start(start) ?? throw new InvalidOperationException("Cannot launch MSBuild.");
        using var registration = cancellationToken.Register(() => { try { process.Kill(true); } catch (InvalidOperationException) { } });
        var output = PumpAsync(process.StandardOutput, stdout);
        var error = PumpAsync(process.StandardError, stderr);
        await process.WaitForExitAsync(cancellationToken);
        return new BuildResult(process.ExitCode, await output, await error);
    }

    internal static async Task<string> PumpAsync(StreamReader reader, Action<string>? callback)
    {
        var captured = new StringBuilder();
        while (await reader.ReadLineAsync() is { } line) { captured.AppendLine(line); callback?.Invoke(line); }
        return captured.ToString();
    }
}
