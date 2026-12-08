using System.Globalization;
using System.Runtime.InteropServices;
using System.Text.Json;
using System.Text.RegularExpressions;
using ClrDebug;
using NetFxDbg.Core;

namespace NetFxDbg.Engine;

public sealed record InspectedVariable(string name, string value, string type, int variablesReference, object? Raw = null, CorDebugValue? Target = null)
{
    public object ToDap() => new { name, value, type, variablesReference };
}

public sealed partial class VariableInspector
{
    private readonly Dictionary<int, Func<IReadOnlyList<InspectedVariable>>> _handles = [];
    private int _nextHandle;
    private int _inspectionDepth;
    public void Clear() => _handles.Clear();
    public int Scope(CorDebugILFrame frame, SymbolProvider? symbols) => Add(() => FrameVariables(frame, symbols));
    private int Add(Func<IReadOnlyList<InspectedVariable>> getter) { var id = ++_nextHandle; _handles[id] = getter; return id; }
    public IReadOnlyList<InspectedVariable> Get(int reference) => _handles.TryGetValue(reference, out var getter) ? getter() : throw new ArgumentException("Variable reference expired; request scopes or evaluate again.");
    public IReadOnlyList<InspectedVariable> FrameVariables(CorDebugILFrame frame, SymbolProvider? symbols)
    {
        var result = new List<InspectedVariable>();
        if (symbols == null) return result;
        var token = frame.FunctionToken.Value;
        foreach (var parameter in symbols.GetParameters(token))
            result.Add(ReadSafely(parameter.Name, () => frame.GetArgument(parameter.Index)));
        var offset = (uint)frame.IP.pnOffset;
        foreach (var local in symbols.GetLocals(token).Where(local => local.ScopeStart <= offset && offset < local.ScopeEnd).GroupBy(local => local.Name).Select(group => group.Last()))
            result.Add(ReadSafely(local.Name, () => frame.GetLocalVariable(local.Index)));
        return result;
    }
    private InspectedVariable ReadSafely(string name, Func<CorDebugValue> getter)
    {
        try { return Inspect(name, getter()); }
        catch (Exception error) when (error is COMException or InvalidCastException or InvalidOperationException)
        { return new(name, "<unavailable>", "", 0); }
    }
    private static T? As<T>(CorDebugValue value) where T : CorDebugValue
    {
        try { return value.As<T>(); }
        catch (Exception error) when (error is COMException or InvalidCastException) { return null; }
    }
    public InspectedVariable Inspect(string name, CorDebugValue value)
    {
        if (_inspectionDepth >= 32) return new(name, "<inspection depth limit>", "", 0);
        _inspectionDepth++;
        try { return InspectValue(name, value); }
        finally { _inspectionDepth--; }
    }
    private InspectedVariable InspectValue(string name, CorDebugValue value)
    {
        var target = value;
        for (var depth = 0; depth < 8; depth++)
        {
            if (As<CorDebugReferenceValue>(value) is { } reference)
            {
                if (reference.IsNull) return new(name, "null", "null", 0);
                value = reference.Dereference(); continue;
            }
            if (As<CorDebugBoxValue>(value) is { } box) { value = box.Object; continue; }
            break;
        }
        if (As<CorDebugStringValue>(value) is { } text) { var content = text.GetString(text.Length + 1); return new(name, JsonSerializer.Serialize(content), "string", 0, content); }
        if (As<CorDebugArrayValue>(value) is { } array)
        {
            var handle = Add(() => Enumerable.Range(0, Math.Min(array.Count, 100)).Select(index => ReadSafely($"[{index}]", () => array.GetElementAtPosition(index))).ToArray());
            return new(name, $"Length = {array.Count}", $"{array.ElementType}[]", handle, array.Count, target);
        }
        if (value.Type is CorElementType.Boolean or CorElementType.Char or CorElementType.I1 or CorElementType.U1 or CorElementType.I2 or CorElementType.U2 or CorElementType.I4 or CorElementType.U4 or CorElementType.I8 or CorElementType.U8 or CorElementType.R4 or CorElementType.R8 or CorElementType.I or CorElementType.U)
        {
            var generic = value.As<CorDebugGenericValue>();
            var buffer = Marshal.AllocHGlobal(Math.Max(value.Size, 8));
            try
            {
                generic.GetValue(buffer);
                var bytes = new byte[Math.Max(value.Size, 8)]; Marshal.Copy(buffer, bytes, 0, value.Size);
                var decoded = value.Type switch {
                    CorElementType.Boolean => ((object)(bytes[0] != 0), "bool"), CorElementType.Char => ((object)BitConverter.ToChar(bytes), "char"),
                    CorElementType.I1 => ((object)unchecked((sbyte)bytes[0]), "sbyte"), CorElementType.U1 => ((object)bytes[0], "byte"),
                    CorElementType.I2 => ((object)BitConverter.ToInt16(bytes), "short"), CorElementType.U2 => ((object)BitConverter.ToUInt16(bytes), "ushort"),
                    CorElementType.I4 => ((object)BitConverter.ToInt32(bytes), "int"), CorElementType.U4 => ((object)BitConverter.ToUInt32(bytes), "uint"),
                    CorElementType.I8 => ((object)BitConverter.ToInt64(bytes), "long"), CorElementType.U8 => ((object)BitConverter.ToUInt64(bytes), "ulong"),
                    CorElementType.R4 => ((object)BitConverter.ToSingle(bytes), "float"), CorElementType.R8 => ((object)BitConverter.ToDouble(bytes), "double"),
                    CorElementType.I => ((object)(value.Size == 8 ? BitConverter.ToInt64(bytes) : BitConverter.ToInt32(bytes)), "IntPtr"),
                    _ => ((object)(value.Size == 8 ? BitConverter.ToUInt64(bytes) : BitConverter.ToUInt32(bytes)), "UIntPtr")
                };
                var (raw, type) = decoded;
                var display = raw is bool flag ? flag ? "true" : "false" : raw is char character ? $"'{character}'" : Convert.ToString(raw, CultureInfo.InvariantCulture)!;
                return new(name, display, type, 0, raw);
            }
            finally { Marshal.FreeHGlobal(buffer); }
        }
        if (As<CorDebugObjectValue>(value) is { } obj)
        {
            var metadata = obj.Class.Module.GetMetaDataInterface<MetaDataImport>();
            var typeName = metadata.GetTypeDefProps(obj.Class.Token).szTypeDef;
            if (typeName is "System.Int32" or "System.Int64" or "System.UInt32" or "System.UInt64" or "System.Int16" or "System.UInt16" or "System.Byte" or "System.SByte" or "System.Boolean" or "System.Char" or "System.Single" or "System.Double")
                return Inspect(name, Field(obj, "m_value"));
            try
            {
                if (Visualize(name, obj, typeName, target) is { } friendly) return friendly;
            }
            catch (Exception error) when (error is COMException or InvalidOperationException or ArgumentException or InvalidCastException) { }
            return new(name, $"{{{typeName}}}", typeName, Add(() => Fields(obj)), obj, target);
        }
        return new(name, $"<{value.Type}>", value.Type.ToString(), 0);
    }
    private IReadOnlyList<InspectedVariable> Fields(CorDebugObjectValue obj)
    {
        var result = new List<InspectedVariable>();
        var type = obj.ExactType;
        for (var depth = 0; type != null && depth < 32; depth++, type = type.Base)
        {
            var cls = type.Class;
            if (cls == null) break;
            var metadata = cls.Module.GetMetaDataInterface<MetaDataImport>();
            foreach (var field in metadata.EnumFields(cls.Token))
            {
                var props = metadata.GetFieldProps(field);
                if ((props.pdwAttr & CorFieldAttr.fdStatic) != 0) continue;
                var name = Regex.Replace(props.szField, "^<(.+)>k__BackingField$", "$1");
                if (result.Any(item => item.name == name)) name = metadata.GetTypeDefProps(cls.Token).szTypeDef + "." + name;
                result.Add(ReadSafely(name, () => obj.GetFieldValue(cls.Raw, field)));
            }
        }
        return result;
    }
}
