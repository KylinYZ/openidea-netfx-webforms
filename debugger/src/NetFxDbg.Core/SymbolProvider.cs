using dnlib.DotNet;
using dnlib.DotNet.Pdb;
using dnlib.PE;
using System.Text;

namespace NetFxDbg.Core;

public sealed record SourcePoint(uint MethodToken, uint IlOffset, int StartLine, int EndLine, int StartColumn, int EndColumn, string DocumentPath);
public sealed record LocalVariable(int Index, string Name, uint ScopeStart, uint ScopeEnd);
public sealed record ParameterInfo(int Index, string Name);

public sealed class SymbolProvider : IDisposable
{
    private readonly ModuleDefMD _module;
    private readonly Dictionary<string, List<SourcePoint>> _source = new(StringComparer.OrdinalIgnoreCase);
    private readonly Dictionary<(uint, uint), SourcePoint> _offsets = [];
    private readonly Dictionary<uint, List<SourcePoint>> _methods = [];
    public IReadOnlyCollection<string> DocumentPaths => _source.Keys;
    private static string NormalizeDocument(string url) => Path.GetFullPath(url.StartsWith("file://", StringComparison.OrdinalIgnoreCase) ? new Uri(url).LocalPath : url).Replace('/', '\\');
    public SymbolProvider(string modulePath, IEnumerable<string>? symbolSearchPaths = null)
    {
        var full = SecurityValidator.Canonicalize(modulePath);
        if (!File.Exists(full)) throw new FileNotFoundException("Managed module not found.", full);
        var bytes = File.ReadAllBytes(full);
        var pdb = Path.ChangeExtension(full, ".pdb");
        if (!File.Exists(pdb)) pdb = ReadEmbeddedPdbPath(bytes);
        if (pdb == null || !File.Exists(pdb)) pdb = (symbolSearchPaths ?? []).Select(dir => Path.Combine(dir, Path.GetFileNameWithoutExtension(full) + ".pdb")).FirstOrDefault(File.Exists) ?? throw new FileNotFoundException("PDB not found.");
        _module = ModuleDefMD.Load(bytes, new ModuleCreationOptions { TryToLoadPdbFromDisk = false });
        try { _module.LoadPdb(PdbReaderOptions.NoDiaSymReader, File.ReadAllBytes(pdb));
        foreach (var method in _module.GetTypes().SelectMany(type => type.Methods).Where(method => method.HasBody))
            foreach (var instruction in method.Body.Instructions)
                if (instruction.SequencePoint is { } point)
                {
                    var url = point.Document?.Url;
                    if (string.IsNullOrWhiteSpace(url)) continue;
                    string source;
                    try { source = NormalizeDocument(url); }
                    catch (Exception error) when (error is ArgumentException or NotSupportedException or PathTooLongException or UriFormatException) { continue; }
                    var token = method.MDToken.Raw; var item = new SourcePoint(token, instruction.Offset, point.StartLine, point.EndLine, point.StartColumn, point.EndColumn, source);
                    if (!_methods.TryGetValue(token, out var methodPoints)) _methods[token] = methodPoints = [];
                    methodPoints.Add(item);
                    if (point.StartLine != 0xFEEFEE) {
                        if (!_source.TryGetValue(source, out var list)) _source[source] = list = []; list.Add(item);
                        _offsets[(token, instruction.Offset)] = item;
                    }
                }
        foreach (var points in _source.Values) points.Sort((left, right) => left.StartLine != right.StartLine ? left.StartLine.CompareTo(right.StartLine) : left.IlOffset.CompareTo(right.IlOffset));
        } catch { _module.Dispose(); throw; }
    }
    private static string? ReadEmbeddedPdbPath(byte[] bytes)
    {
        using var image = new PEImage(bytes);
        foreach (var directory in image.ImageDebugDirectories)
        {
            if ((uint)directory.Type != 2 || directory.SizeOfData < 25) continue;
            var reader = image.CreateReader(directory.AddressOfRawData, directory.SizeOfData);
            if (reader.ReadUInt32() != 0x53445352) continue;
            reader.ReadBytes(20);
            return Encoding.UTF8.GetString(reader.ReadBytes((int)directory.SizeOfData - 24)).TrimEnd('\0');
        }
        return null;
    }
    public IReadOnlyList<SourcePoint> Find(string sourcePath, int line) => _source.TryGetValue(NormalizeDocument(sourcePath), out var points) ? points.Where(point => point.StartLine == line).ToArray() : [];
    public IReadOnlyList<SourcePoint> FindNearest(string sourcePath, int line)
    {
        if (!_source.TryGetValue(NormalizeDocument(sourcePath), out var points)) return [];
        static SourcePoint[] Unique(IEnumerable<SourcePoint> items) => items.GroupBy(p => (p.MethodToken, p.StartLine)).Select(g => g.MinBy(p => p.IlOffset)!).ToArray();
        var exact = points.Where(p => p.StartLine == line).ToArray();
        if (exact.Length != 0) return Unique(exact);
        var covering = points.Where(p => p.StartLine <= line && p.EndLine >= line).ToArray();
        if (covering.Length != 0) return Unique(covering);
        var next = points.FirstOrDefault(p => p.StartLine > line && p.StartLine <= line + 5);
        return next == null ? [] : Unique(points.Where(p => p.StartLine == next.StartLine));
    }
    public IReadOnlyList<SourcePoint> GetSequencePointsForMethod(uint methodToken) => _methods.TryGetValue(methodToken, out var points) ? points.ToArray() : [];
    public string GetMethodDisplayName(uint methodToken) => _module.ResolveToken(methodToken) is MethodDef method
        ? $"{method.DeclaringType.FullName.Replace('/', '.')}.{method.Name}" : $"0x{methodToken:X8}";
    public (uint Start, uint End)[] GetStepRanges(uint methodToken, uint ilOffset)
    {
        if (!_methods.TryGetValue(methodToken, out var points) || points.Count == 0) return [];
        var current = points.LastOrDefault(p => p.IlOffset <= ilOffset);
        if (current == null) return [];
        if (current.StartLine == 0xFEEFEE) current = points.LastOrDefault(p => p.IlOffset <= ilOffset && p.StartLine != 0xFEEFEE) ?? current;
        var method = (MethodDef)_module.ResolveToken(methodToken);
        var last = method.Body.Instructions.Last();
        var end = last.Offset + (uint)last.GetSize();
        var ranges = new List<(uint Start, uint End)>();
        for (var i = 0; i < points.Count; i++) {
            var p = points[i];
            if (p.StartLine != 0xFEEFEE && (p.StartLine != current.StartLine || p.DocumentPath != current.DocumentPath)) continue;
            var rangeEnd = i + 1 < points.Count ? points[i + 1].IlOffset : end;
            if (ranges.Count > 0 && ranges[^1].End == p.IlOffset) ranges[^1] = (ranges[^1].Start, rangeEnd);
            else ranges.Add((p.IlOffset, rangeEnd));
        }
        return ranges.ToArray();
    }
    public SourcePoint? Resolve(uint methodToken, uint ilOffset) => _offsets.Where(item => item.Key.Item1 == methodToken && item.Key.Item2 <= ilOffset).OrderByDescending(item => item.Key.Item2).Select(item => item.Value).FirstOrDefault();
    public IReadOnlyList<LocalVariable> GetLocals(uint methodToken)
    {
        var method = _module.ResolveToken(methodToken) as MethodDef;
        if (method?.Body == null) return [];
        var locals = new List<LocalVariable>();
        void Visit(PdbScope scope)
        {
            foreach (var variable in scope.Variables) locals.Add(new LocalVariable(variable.Index, variable.Name, scope.Start?.Offset ?? 0, scope.End?.Offset ?? method.Body.Instructions.Last().Offset + (uint)method.Body.Instructions.Last().GetSize()));
            foreach (var nested in scope.Scopes) Visit(nested);
        }
        if (method.Body.PdbMethod?.Scope is { } root) Visit(root);
        foreach (var variable in method.Body.Variables.Where(variable => locals.All(local => local.Index != variable.Index))) locals.Add(new LocalVariable(variable.Index, variable.Name ?? $"V_{variable.Index}", 0, uint.MaxValue));
        return locals;
    }
    public IReadOnlyList<ParameterInfo> GetParameters(uint methodToken) => (_module.ResolveToken(methodToken) as MethodDef)?.Parameters.Select(parameter => new ParameterInfo(parameter.Index, parameter.IsHiddenThisParameter ? "this" : parameter.Name)).ToArray() ?? [];
    public void Dispose() => _module.Dispose();
}
