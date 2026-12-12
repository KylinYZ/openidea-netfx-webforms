using System.Text;
using System.Text.Json;
using System.Xml;
using System.Xml.Linq;

namespace NetFxDbg.Core;

public sealed record DebugLaunch(string Program, string[] Arguments, string WorkingDirectory, string[] SymbolSearchPaths, TargetBitness Bitness)
{
    public Uri? BrowserUrl { get; init; }
    public Encoding? OutputEncoding { get; init; }
}
public static class LaunchOptions
{
    public static Dictionary<string, string> Parse(string[] args)
    {
        var result = new Dictionary<string, string>(StringComparer.Ordinal);
        for (var i = 0; i < args.Length; i += 2)
        {
            if (!args[i].StartsWith("--") || i + 1 == args.Length || !result.TryAdd(args[i][2..], args[i + 1]))
                throw new ArgumentException("Expected unique --option value pairs.");
        }
        return result;
    }
    public static bool IsWrapper(string program)
    {
        var fileName = Path.GetFileName(program);
        return fileName.Equals("netfxdbg", StringComparison.OrdinalIgnoreCase)
            || fileName.Equals("netfxdbg.exe", StringComparison.OrdinalIgnoreCase);
    }
    public static string? Text(this JsonElement value, string name) => value.ValueKind == JsonValueKind.Object && value.TryGetProperty(name, out var p) && p.ValueKind == JsonValueKind.String ? p.GetString() : null;
    public static int Number(this JsonElement value, string name, int fallback = 0) => value.ValueKind == JsonValueKind.Object && value.TryGetProperty(name, out var p) && p.ValueKind == JsonValueKind.Number && p.TryGetInt32(out var n) ? n : fallback;
    public static bool Flag(this JsonElement value, string name) => value.ValueKind == JsonValueKind.Object && value.TryGetProperty(name, out var p) && p.ValueKind == JsonValueKind.True;
    public static string[] Strings(this JsonElement value, string name) => value.ValueKind == JsonValueKind.Object && value.TryGetProperty(name, out var p) && p.ValueKind == JsonValueKind.Array ? p.EnumerateArray().Select(a => a.GetString() ?? "").ToArray() : [];
    public static TargetBitness ParseBitness(string value) => value switch { "x86" => TargetBitness.X86, "x64" => TargetBitness.X64, _ => throw new ArgumentException("bitness must be x86 or x64.") };
    public static TargetBitness DetermineBitness(JsonElement args, bool attach)
    {
        if (attach) return PeBitnessInspector.GetProcessBitness(args.Number("processId"));
        if (TryResolveAttachWrapper(args, out var attachPid, out _)) return PeBitnessInspector.GetProcessBitness(attachPid);
        var program = args.Text("program") ?? throw new ArgumentException("program is required.");
        var argv = args.Strings("args");
        if (IsWrapper(program) && argv.FirstOrDefault() == "run") return ParseBitness(Parse(argv[1..]).GetValueOrDefault("bitness") ?? "x64");
        if (args.Text("bitness") is { } b) return ParseBitness(b);
        var pe = PeBitnessInspector.InspectExecutable(program);
        return pe.IsAnyCpu ? pe.Prefers32Bit ? TargetBitness.X86 : TargetBitness.X64 : pe.Bitness;
    }
    public static bool TryResolveAttachWrapper(JsonElement args, out int pid, out string? cwd)
    {
        pid = 0; cwd = null;
        if (!IsWrapper(args.Text("program") ?? "")) return false;
        var argv = args.Strings("args");
        if (argv.FirstOrDefault() != "attach") return false;
        foreach (var arg in argv) SecurityValidator.ValidateArgument(arg, "args");
        var options = Parse(argv[1..]);
        if (options.Keys.Except(new[] { "pid", "cwd" }).Any()) throw new ArgumentException("Unknown attach option.");
        if (!int.TryParse(options.GetValueOrDefault("pid"), System.Globalization.NumberStyles.None, System.Globalization.CultureInfo.InvariantCulture, out pid) || pid <= 0)
            throw new ArgumentException("--pid must be a positive 32-bit process ID.");
        if (options.TryGetValue("cwd", out var directory)) cwd = SecurityValidator.ExistingDirectory(directory);
        return true;
    }
    public static DebugLaunch Resolve(JsonElement args)
    {
        var program = args.Text("program") ?? throw new ArgumentException("program is required.");
        var argv = args.Strings("args");
        var rawCwd = args.Text("cwd");
        foreach (var arg in argv) SecurityValidator.ValidateArgument(arg, "args");
        if (rawCwd != null) SecurityValidator.ValidateArgument(rawCwd, "cwd");
        var cwd = SecurityValidator.ExistingDirectory(string.IsNullOrWhiteSpace(rawCwd) ? Environment.CurrentDirectory : rawCwd);
        var bitness = DetermineBitness(args, false);
        var symbols = args.Strings("symbolSearchPaths").Select(SecurityValidator.Canonicalize).ToList();
        Uri? browserUrl = null;
        Encoding? outputEncoding = null;
        if (IsWrapper(program))
        {
            if (argv.FirstOrDefault() != "run") throw new ArgumentException("Wrapper launch requires run.");
            var options = Parse(argv[1..]);
            var run = ResolveRun(options, cwd);
            program = run.Program; argv = run.Arguments; symbols.AddRange(run.SymbolSearchPaths);
            browserUrl = run.BrowserUrl;
            outputEncoding = run.OutputEncoding;
        }
        else if (Path.GetFileName(program).Equals("iisexpress.exe", StringComparison.OrdinalIgnoreCase))
        {
            program = SecurityValidator.ValidateIisExpressPath(program, bitness);
            for (var i = 0; i < argv.Length; i++)
            {
                if (argv[i].StartsWith("/config:", StringComparison.OrdinalIgnoreCase))
                    argv[i] = "/config:" + SecurityValidator.ExistingFile(argv[i][8..]);
                else if (argv[i].StartsWith("/path:", StringComparison.OrdinalIgnoreCase))
                    argv[i] = "/path:" + SecurityValidator.ExistingDirectory(argv[i][6..]);
                else if (argv[i].StartsWith("/site:", StringComparison.OrdinalIgnoreCase))
                    ArgumentException.ThrowIfNullOrWhiteSpace(argv[i][6..], "site");
            }
            var path = argv.FirstOrDefault(a => a.StartsWith("/path:", StringComparison.OrdinalIgnoreCase));
            if (path != null) symbols.Add(Path.Combine(path[6..], "bin"));
            var config = argv.FirstOrDefault(a => a.StartsWith("/config:", StringComparison.OrdinalIgnoreCase));
            var site = argv.FirstOrDefault(a => a.StartsWith("/site:", StringComparison.OrdinalIgnoreCase));
            if (config != null && site != null) symbols.AddRange(ConfigDirectories(config[8..], site[6..]).Select(p => Path.Combine(p, "bin")));
        }
        else {
            program = SecurityValidator.ValidateTargetExecutable(program);
            var target = PeBitnessInspector.InspectExecutable(program);
            if (!target.IsAnyCpu && target.Bitness != bitness) throw new ArgumentException("Executable architecture does not match selected bitness.");
            if (target.IsAnyCpu && bitness != (target.Prefers32Bit ? TargetBitness.X86 : TargetBitness.X64))
                throw new ArgumentException("AnyCPU executable startup architecture is determined by its Prefer32Bit flag; select a matching engine or rebuild the target for the requested architecture.");
        }
        if (Directory.Exists(Path.Combine(cwd, "bin"))) symbols.Add(Path.Combine(cwd, "bin"));
        symbols.Add(Path.GetDirectoryName(program)!);
        return new(program, argv, cwd, symbols.Distinct(StringComparer.OrdinalIgnoreCase).ToArray(), bitness) { BrowserUrl = browserUrl, OutputEncoding = outputEncoding };
    }
    public static DebugLaunch ResolveRun(Dictionary<string, string> options, string? cwd = null)
    {
        if (options.Keys.Except(new[] { "bitness", "config", "site", "path", "port", "clr", "browser-url", "output-encoding" }).Any()) throw new ArgumentException("Unknown run option.");
        var browserUrl = options.TryGetValue("browser-url", out var url) ? ParseBrowserUrl(url) : null;
        var outputEncoding = options.GetValueOrDefault("output-encoding")?.ToLowerInvariant() switch
        {
            null => null,
            "utf-8" => Encoding.UTF8,
            "gbk" => CodePagesEncodingProvider.Instance.GetEncoding(936)!,
            _ => throw new ArgumentException("--output-encoding must be gbk or utf-8.")
        };
        var bitness = ParseBitness(options.GetValueOrDefault("bitness") ?? throw new ArgumentException("--bitness required."));
        var env = new EnvironmentDiscovery().Discover();
        var program = SecurityValidator.ValidateIisExpressPath((bitness == TargetBitness.X86 ? env.IisExpress.X86 : env.IisExpress.X64) ?? throw new FileNotFoundException("IIS Express not installed."), bitness);
        var clr = options.GetValueOrDefault("clr", "v4.0");
        if (clr != "v4.0") throw new ArgumentException("Only Desktop CLR v4.0 is supported.");
        string[] argv; string[] dirs;
        if (options.TryGetValue("config", out var config) && options.TryGetValue("site", out var site) && !options.ContainsKey("path") && !options.ContainsKey("port"))
        {
            config = SecurityValidator.ExistingFile(config);
            ArgumentException.ThrowIfNullOrWhiteSpace(site);
            SecurityValidator.ValidateArgument(site, nameof(site));
            dirs = ConfigDirectories(config, site);
            argv = [$"/config:{config}", $"/site:{site}"];
        }
        else if (options.TryGetValue("path", out var path) && options.TryGetValue("port", out var port) && int.TryParse(port, out var p) && p > 0 && p <= 65535 && !options.ContainsKey("config") && !options.ContainsKey("site"))
        {
            path = SecurityValidator.ExistingDirectory(path);
            dirs = [path]; argv = [$"/path:{path}", $"/port:{p}", "/clr:v4.0"];
        }
        else throw new ArgumentException("Specify --config/--site or --path/--port.");
        return new(program, argv, cwd ?? Environment.CurrentDirectory, dirs.Select(p => Path.Combine(p, "bin")).ToArray(), bitness) { BrowserUrl = browserUrl, OutputEncoding = outputEncoding };
    }
    public static Uri ParseBrowserUrl(string value)
    {
        if (value.Any(character => char.IsControl(character) || char.IsWhiteSpace(character) || character == '\\') ||
            !Uri.TryCreate(value, UriKind.Absolute, out var url) ||
            url.Scheme is not ("http" or "https") || url.Host.Length == 0 || url.UserInfo.Length != 0)
            throw new ArgumentException("浏览器起始网址必须是有效的 HTTP 或 HTTPS 网址，且不能包含登录凭据。");
        return url;
    }
    private static string[] ConfigDirectories(string config, string site)
    {
        config = SecurityValidator.ExistingFile(config);
        using var reader = XmlReader.Create(config, new XmlReaderSettings { DtdProcessing = DtdProcessing.Prohibit, XmlResolver = null });
        var doc = XDocument.Load(reader);
        var selected = doc.Descendants("site").SingleOrDefault(s => string.Equals((string?)s.Attribute("name"), site, StringComparison.OrdinalIgnoreCase)) ?? throw new ArgumentException("Site not found.");
        return selected.Descendants("virtualDirectory").Select(v => Environment.ExpandEnvironmentVariables((string?)v.Attribute("physicalPath") ?? ""))
            .Where(p => !string.IsNullOrWhiteSpace(p)).Select(Path.GetFullPath).ToArray();
    }
    public static string Quote(string arg)
    {
        var result = new System.Text.StringBuilder("\"");
        var slashes = 0;
        foreach (var character in arg)
        {
            if (character == '\\') { slashes++; continue; }
            result.Append('\\', character == '"' ? slashes * 2 + 1 : slashes);
            result.Append(character); slashes = 0;
        }
        return result.Append('\\', slashes * 2).Append('"').ToString();
    }
}
