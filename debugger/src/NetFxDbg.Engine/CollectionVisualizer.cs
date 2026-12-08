using System.Globalization;
using System.Runtime.InteropServices;
using ClrDebug;

namespace NetFxDbg.Engine;

public sealed partial class VariableInspector
{
    private const int DisplayLimit = 100;
    public Func<InspectedVariable, string, IReadOnlyList<InspectedVariable>, InspectedVariable>? Invoke { get; set; }

    internal static CorDebugValue Unwrap(CorDebugValue value)
    {
        for (var depth = 0; depth < 8; depth++)
        {
            if (As<CorDebugReferenceValue>(value) is { } reference)
            {
                if (reference.IsNull) throw new InvalidOperationException("Cannot inspect a null reference.");
                value = reference.Dereference();
            }
            else if (As<CorDebugBoxValue>(value) is { } box) value = box.Object;
            else return value;
        }
        throw new InvalidOperationException("Reference nesting limit exceeded.");
    }

    internal static CorDebugValue Field(CorDebugValue value, params string[] names)
    {
        var obj = Unwrap(value).As<CorDebugObjectValue>();
        for (var type = obj.ExactType; type != null; type = type.Base)
        {
            var cls = type.Class;
            if (cls == null) break;
            var metadata = cls.Module.GetMetaDataInterface<MetaDataImport>();
            foreach (var field in metadata.EnumFields(cls.Token))
            {
                var props = metadata.GetFieldProps(field);
                if ((props.pdwAttr & CorFieldAttr.fdStatic) == 0 && names.Contains(props.szField))
                    return obj.GetFieldValue(cls.Raw, field);
            }
        }
        throw new ArgumentException($"Field unavailable: {string.Join("/", names)}");
    }

    private int Integer(CorDebugValue value) => Convert.ToInt32(Inspect("", value).Raw, CultureInfo.InvariantCulture);
    private string Text(CorDebugValue value) => Inspect("", value).Raw as string ?? "";
    private static CorDebugArrayValue ArrayValue(CorDebugValue value) => Unwrap(value).As<CorDebugArrayValue>();
    private InspectedVariable RawView(CorDebugObjectValue obj) => new("Raw View", "", "", Add(() => Fields(obj)));

    private (CorDebugArrayValue Items, int Count) ListStorage(CorDebugValue value, int depth = 0)
    {
        if (depth >= 8) throw new InvalidOperationException("Collection wrapper nesting limit exceeded.");
        var stored = Field(value, "_items", "items", "_list", "list");
        if (As<CorDebugArrayValue>(Unwrap(stored)) is not { } items) return ListStorage(stored, depth + 1);
        var count = Integer(Field(value, "_size"));
        if (count < 0 || count > items.Count) throw new InvalidOperationException("Invalid collection size.");
        return (items, count);
    }

    private IReadOnlyList<InspectedVariable> ListItems(CorDebugValue value)
    {
        var storage = ListStorage(value);
        return Enumerable.Range(0, Math.Min(storage.Count, DisplayLimit))
            .Select(index => ReadSafely($"[{index}]", () => storage.Items.GetElementAtPosition(index))).ToArray();
    }

    private IEnumerable<(CorDebugValue Key, CorDebugValue Value)> Entries(CorDebugValue value, bool hashtable, int limit)
    {
        if (Integer(Field(value, "count")) == 0) yield break;
        var array = ArrayValue(Field(value, hashtable ? "buckets" : "entries"));
        var bound = hashtable ? array.Count : Integer(Field(value, "count"));
        if (bound < 0 || bound > array.Count) throw new InvalidOperationException("Invalid dictionary size.");
        var found = 0;
        for (var index = 0; index < bound && found < limit; index++)
        {
            var entry = array.GetElementAtPosition(index);
            if (!hashtable && Integer(Field(entry, "hashCode")) < 0) continue;
            var key = Field(entry, "key");
            if (hashtable)
            {
                var reference = As<CorDebugReferenceValue>(key);
                if (reference == null || reference.IsNull || reference.Value == value.As<CorDebugReferenceValue>().Value) continue;
            }
            found++;
            yield return (key, Field(entry, hashtable ? "val" : "value"));
        }
    }

    private IReadOnlyList<InspectedVariable> DictionaryItems(CorDebugValue value, bool hashtable)
    {
        var result = new List<InspectedVariable>();
        foreach (var entry in Entries(value, hashtable, DisplayLimit))
        {
            var key = Inspect("Key", entry.Key);
            var item = Inspect("Value", entry.Value);
            result.Add(new($"[{result.Count}]", $"[{key.value}] => {item.value}", item.type,
                Add(() => new[] { key, item })));
        }
        return result;
    }

    private IReadOnlyList<InspectedVariable> NameValues(CorDebugValue value)
    {
        var entries = ListStorage(Field(value, "_entriesArray"));
        return Enumerable.Range(0, Math.Min(entries.Count, DisplayLimit)).Select(index =>
        {
            var entry = entries.Items.GetElementAtPosition(index);
            var key = Inspect("", Field(entry, "Key"));
            var stored = Field(entry, "Value");
            if (As<CorDebugReferenceValue>(stored) is { IsNull: true } || ListStorage(stored).Count == 0)
                return new InspectedVariable(key.Raw as string ?? "[null]", "null", "null", 0);
            var values = ListItems(stored);
            var text = string.Join(",", values.Select(item => item.Raw as string ?? ""));
            return new InspectedVariable(key.Raw as string ?? "[null]", System.Text.Json.JsonSerializer.Serialize(text), "string", 0, text);
        }).ToArray();
    }

    private CorDebugValue RowAt(CorDebugValue collection, int index)
    {
        if (index < 0 || index >= RowCount(collection)) throw new ArgumentOutOfRangeException(nameof(index));
        var tree = Field(collection, "list");
        var pages = ArrayValue(Field(tree, "_pageTable"));
        var nodeId = Integer(Field(tree, "root"));
        CorDebugValue NodeAt(int id) => ArrayValue(Field(pages.GetElementAtPosition((int)((uint)id >> 16)), "Slots")).GetElementAtPosition(id & 65535);
        for (var depth = 0; nodeId != 0 && depth < 128; depth++)
        {
            var node = NodeAt(nodeId);
            var leftId = Integer(Field(node, "leftId"));
            var leftSize = leftId == 0 ? 0 : Integer(Field(NodeAt(leftId), "subTreeSize"));
            if (index < leftSize) nodeId = leftId;
            else if (index > leftSize) { index -= leftSize + 1; nodeId = Integer(Field(node, "rightId")); }
            else return Field(node, "keyOfNode");
        }
        throw new ArgumentOutOfRangeException(nameof(index), "Row index is outside the collection.");
    }

    private int RowCount(CorDebugValue collection) => Integer(Field(Field(collection, "list"), "_inUseNodeCount")) - 1;
    private CorDebugValue Columns(CorDebugValue table) => Field(Field(table, "columnCollection"), "_list");
    private InspectedVariable Cell(CorDebugValue row, CorDebugValue column)
    {
        var name = Text(Field(column, "_columnName"));
        var record = Integer(Field(row, "tempRecord"));
        if (record < 0) record = Integer(Field(row, "newRecord"));
        if (record < 0) return new(name, "<deleted row>", "", 0);
        var storage = Field(column, "_storage");
        try
        {
            var bits = ArrayValue(Field(Field(storage, "dbNullBits"), "m_array"));
            if ((Integer(bits.GetElementAtPosition(record / 32)) & (1 << (record % 32))) != 0)
                return new(name, "DBNull", "System.DBNull", 0);
        }
        catch (Exception error) when (error is ArgumentException or InvalidOperationException) { }
        var value = Inspect(name, ArrayValue(Field(storage, "values", "_values")).GetElementAtPosition(record));
        return value.type == "null" ? new(name, "DBNull", "System.DBNull", 0) : value;
    }

    private IReadOnlyList<InspectedVariable> RowCells(CorDebugValue row)
    {
        var columns = ListStorage(Columns(Field(row, "_table")));
        return Enumerable.Range(0, Math.Min(columns.Count, DisplayLimit)).Select(index => Cell(row, columns.Items.GetElementAtPosition(index))).ToArray();
    }

    private InspectedVariable? Visualize(string name, CorDebugObjectValue obj, string typeName, CorDebugValue target)
    {
        InspectedVariable Friendly(string summary, Func<IReadOnlyList<InspectedVariable>> children) =>
            new(name, summary, typeName, Add(() => children().Append(RawView(obj)).ToArray()), obj, target);
        if (IsType(obj, "System.Collections.Generic.List`") || IsType(obj, "System.Collections.ArrayList") || IsType(obj, "System.Collections.ObjectModel.Collection`") || IsType(obj, "System.Collections.ObjectModel.ReadOnlyCollection`"))
            return Friendly($"Count = {ListStorage(target).Count}", () => ListItems(target));
        if (typeName.StartsWith("System.Collections.Generic.Dictionary`", StringComparison.Ordinal) || typeName == "System.Collections.Hashtable")
        {
            var hashtable = typeName == "System.Collections.Hashtable";
            var count = Integer(Field(target, "count")) - (hashtable ? 0 : Integer(Field(target, "freeCount")));
            return Friendly($"Count = {count}", () => DictionaryItems(target, hashtable));
        }
        if (IsType(obj, "System.Collections.Specialized.NameValueCollection"))
            return Friendly($"Count = {ListStorage(Field(target, "_entriesArray")).Count}", () => NameValues(target));
        if (IsType(obj, "System.Data.DataTable"))
        {
            var rows = Field(target, "rowCollection");
            var columns = Columns(target);
            return Friendly($"{System.Text.Json.JsonSerializer.Serialize(Text(Field(target, "tableName")))} (Rows = {RowCount(rows)}, Columns = {ListStorage(columns).Count})", () =>
                new[] { Inspect("[Columns]", Field(target, "columnCollection")), Inspect("[Rows]", rows) });
        }
        if (IsType(obj, "System.Data.DataSet"))
        {
            var tables = Field(target, "tableCollection");
            return Friendly($"{System.Text.Json.JsonSerializer.Serialize(Text(Field(target, "dataSetName")))} (Tables = {ListStorage(Field(tables, "_list")).Count})", () => new[] { Inspect("[Tables]", tables) });
        }
        if (typeName is "System.Data.DataColumnCollection" or "System.Data.DataTableCollection")
            return Friendly($"Count = {ListStorage(Field(target, "_list")).Count}", () => ListItems(Field(target, "_list")));
        if (typeName == "System.Data.DataRowCollection")
            return Friendly($"Count = {RowCount(target)}", () => Enumerable.Range(0, Math.Min(RowCount(target), DisplayLimit)).Select(index => Inspect($"[{index}]", RowAt(target, index))).ToArray());
        if (IsType(obj, "System.Data.DataRow"))
            return Friendly("{" + string.Join(", ", RowCells(target).Select(cell => $"{cell.name} = {cell.value}")) + "}", () => RowCells(target));
        return null;
    }

    internal static bool IsType(CorDebugObjectValue obj, string name)
    {
        for (var type = obj.ExactType; type != null; type = type.Base)
        {
            var cls = type.Class;
            if (cls == null) continue;
            var typeName = cls.Module.GetMetaDataInterface<MetaDataImport>().GetTypeDefProps(cls.Token).szTypeDef;
            if (name.EndsWith('`') ? typeName.StartsWith(name, StringComparison.Ordinal) : typeName == name) return true;
        }
        return false;
    }

    public InspectedVariable Member(InspectedVariable current, string member, bool allowEvaluation)
    {
        if (current.type == "string" && member == "Length") return Number(((string)current.Raw!).Length);
        if (current.Target != null)
        {
            var value = Unwrap(current.Target);
            if (As<CorDebugArrayValue>(value) is { } array && member is "Length" or "Count") return Number(array.Count);
            if (As<CorDebugObjectValue>(value) is { } obj)
            {
                try { return Inspect(member, Field(obj, member, $"<{member}>k__BackingField")); }
                catch (ArgumentException) { }
                var child = Get(current.variablesReference).FirstOrDefault(item => item.name == member || item.name == $"[{member}]");
                if (child != null) return child;
                if (member == "Count" && current.value.StartsWith("Count = ", StringComparison.Ordinal) && int.TryParse(current.value[8..], out var count)) return Number(count);
            }
        }
        if (allowEvaluation && Invoke != null) return Invoke(current, "get_" + member, []);
        throw new ArgumentException($"Member unavailable without function evaluation: {member}");
    }

    public InspectedVariable Index(InspectedVariable current, InspectedVariable index, bool allowEvaluation)
    {
        if (current.type == "string" && index.Raw is IConvertible) return new("", "'" + ((string)current.Raw!)[Convert.ToInt32(index.Raw, CultureInfo.InvariantCulture)] + "'", "char", 0, ((string)current.Raw!)[Convert.ToInt32(index.Raw, CultureInfo.InvariantCulture)]);
        if (current.Target != null)
        {
            var value = Unwrap(current.Target);
            if (As<CorDebugArrayValue>(value) is { } array)
            {
                var offset = Convert.ToInt32(index.Raw, CultureInfo.InvariantCulture);
                if (offset < 0 || offset >= array.Count) throw new ArgumentOutOfRangeException(nameof(index));
                return Inspect($"[{offset}]", array.GetElementAtPosition(offset));
            }
            var obj = value.As<CorDebugObjectValue>();
            if (IsType(obj, "System.Data.DataRow"))
            {
                var table = Field(value, "_table");
                var columns = ListStorage(Columns(table));
                if (index.Raw is string columnName)
                {
                    for (var offset = 0; offset < columns.Count; offset++)
                    {
                        var column = columns.Items.GetElementAtPosition(offset);
                        if (Text(Field(column, "_columnName")) == columnName) return Cell(value, column);
                    }
                    if (Inspect("", Field(table, "_caseSensitive", "caseSensitive")).Raw is false)
                    {
                        CorDebugValue? match = null;
                        for (var offset = 0; offset < columns.Count; offset++)
                        {
                            var column = columns.Items.GetElementAtPosition(offset);
                            if (!Text(Field(column, "_columnName")).Equals(columnName, StringComparison.OrdinalIgnoreCase)) continue;
                            if (match != null) throw new ArgumentException("Column name is ambiguous.");
                            match = column;
                        }
                        if (match != null) return Cell(value, match);
                    }
                    throw new ArgumentException("Column not found.");
                }
                var ordinal = Convert.ToInt32(index.Raw, CultureInfo.InvariantCulture);
                if (ordinal < 0 || ordinal >= columns.Count) throw new ArgumentOutOfRangeException(nameof(index));
                return Cell(value, columns.Items.GetElementAtPosition(ordinal));
            }
            if (IsType(obj, "System.Collections.Specialized.NameValueCollection") || IsType(obj, "System.Collections.Generic.Dictionary`") || IsType(obj, "System.Collections.Hashtable"))
            {
                if (!allowEvaluation) throw new NotSupportedException("Collection indexer is unsupported for hover because its configured comparer may execute target code. Use watch or repl to evaluate the real indexer.");
                return Invoke?.Invoke(current, "get_Item", [index]) ?? throw new InvalidOperationException("Function evaluation is unavailable for this collection indexer.");
            }
            if (index.Raw is int offsetIndex)
            {
                if (current.type == "System.Data.DataRowCollection") return Inspect("", RowAt(value, offsetIndex));
                CorDebugValue list = current.type is "System.Data.DataColumnCollection" or "System.Data.DataTableCollection" ? Field(value, "_list") : value;
                try
                {
                    var storage = ListStorage(list);
                    if (offsetIndex < 0 || offsetIndex >= storage.Count) throw new ArgumentOutOfRangeException(nameof(index));
                    return Inspect("", storage.Items.GetElementAtPosition(offsetIndex));
                }
                catch (ArgumentException error) when (error is not ArgumentOutOfRangeException) { }
            }
        }
        if (allowEvaluation && Invoke != null) return Invoke(current, "get_Item", [index]);
        throw new ArgumentException("Indexer unavailable without function evaluation.");
    }

    internal static InspectedVariable Number(int value) => new("", value.ToString(CultureInfo.InvariantCulture), "int", 0, value);
}
