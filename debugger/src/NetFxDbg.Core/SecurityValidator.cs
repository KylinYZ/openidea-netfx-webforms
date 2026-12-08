namespace NetFxDbg.Core;

public enum TargetBitness { X86, X64 }

public static class SecurityValidator
{
    public static string Canonicalize(string path)
    {
        ArgumentException.ThrowIfNullOrWhiteSpace(path);
        if (path.Any(char.IsControl)) throw new ArgumentException("Control characters are forbidden.", nameof(path));
        return Path.GetFullPath(path);
    }

    public static string ExistingFile(string path)
    {
        var full = Canonicalize(path);
        if (!File.Exists(full)) throw new FileNotFoundException("File does not exist.", full);
        RejectReparsePoints(full);
        return full;
    }

    public static string ExistingDirectory(string path)
    {
        var full = Canonicalize(path);
        if (!Directory.Exists(full)) throw new DirectoryNotFoundException(full);
        RejectReparsePoints(full);
        return full;
    }

    public static void ValidateArgument(string value, string paramName)
    {
        ArgumentNullException.ThrowIfNull(value, paramName);
        if (value.Any(char.IsControl)) throw new ArgumentException("Control characters are forbidden.", paramName);
    }

    public static void RejectReparsePoints(string path)
    {
        for (var current = path; current != null; current = Path.GetDirectoryName(current))
            if ((File.Exists(current) || Directory.Exists(current)) &&
                (File.GetAttributes(current) & FileAttributes.ReparsePoint) != 0)
                throw new ArgumentException("Reparse points are not allowed.");
    }

    internal static IEnumerable<string> ProgramDirectories => new[] {
        ProgramFiles64,
        Environment.GetFolderPath(Environment.SpecialFolder.ProgramFilesX86)
    }.Where(path => !string.IsNullOrEmpty(path)).Distinct(StringComparer.OrdinalIgnoreCase);

    internal static string ProgramFiles64 => Environment.GetEnvironmentVariable("ProgramW6432") ?? Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles);

    public static string ValidateMsBuildPath(string path)
    {
        var full = ExistingFile(path);
        if (!Path.GetFileName(full).Equals("MSBuild.exe", StringComparison.OrdinalIgnoreCase))
            throw new ArgumentException("Only MSBuild.exe is allowed.");
        var roots = ProgramDirectories.SelectMany(root => new[] { Path.Combine(root, "Microsoft Visual Studio"), Path.Combine(root, "MSBuild") })
            .Concat(EnvironmentDiscovery.ReadVisualStudioInstances().Select(instance => instance.InstallationPath));
        if (!roots.Any(root => IsInside(root, full))) throw new ArgumentException("MSBuild must belong to Visual Studio or a standard MSBuild installation.");
        return full;
    }

    public static string ValidateVsWherePath(string path)
    {
        var full = ExistingFile(path);
        if (!ProgramDirectories.Any(root => full.Equals(Path.Combine(root, "Microsoft Visual Studio", "Installer", "vswhere.exe"), StringComparison.OrdinalIgnoreCase)))
            throw new ArgumentException("Untrusted vswhere path.");
        return full;
    }

    public static string ValidateIisExpressPath(string path, TargetBitness expectedBitness)
    {
        var full = ExistingFile(path);
        if (!full.Equals(EnvironmentDiscovery.IisPath(expectedBitness), StringComparison.OrdinalIgnoreCase))
            throw new ArgumentException("IIS Express installation does not match expected bitness.");
        return full;
    }

    public static string ValidateProjectPath(string path)
    {
        var full = ExistingFile(path);
        if (!new[] { ".csproj", ".vbproj", ".sln" }.Contains(Path.GetExtension(full), StringComparer.OrdinalIgnoreCase))
            throw new ArgumentException("Unsupported project extension.");
        return full;
    }

    internal static bool IsInside(string root, string candidate) => Canonicalize(candidate).StartsWith(
        Path.TrimEndingDirectorySeparator(Canonicalize(root)) + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase);

    public static string ValidateDirectoryWithinRoot(string rootDir, string candidatePath)
    {
        var full = Canonicalize(candidatePath);
        if (!IsInside(rootDir, full)) throw new ArgumentException("Path must remain strictly inside the root.");
        RejectReparsePoints(full);
        return full;
    }

    public static string ValidateTargetExecutable(string path)
    {
        var full = ExistingFile(path);
        if (!Path.GetExtension(full).Equals(".exe", StringComparison.OrdinalIgnoreCase)) throw new ArgumentException("Expected an executable.");
        if (new[] { "cmd.exe", "powershell.exe", "powershell_ise.exe", "pwsh.exe", "wscript.exe", "cscript.exe", "mshta.exe" }.Contains(Path.GetFileName(full), StringComparer.OrdinalIgnoreCase))
            throw new ArgumentException("Shell and script hosts cannot be debug launch targets.");
        var inspection = PeBitnessInspector.InspectExecutable(full);
        if (!inspection.IsManaged) throw new ArgumentException("Only managed executables or validated IIS Express may be debugged.");
        return full;
    }
}
