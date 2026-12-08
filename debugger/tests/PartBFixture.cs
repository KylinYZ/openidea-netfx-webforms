using System;
using System.Collections;
using System.Collections.Generic;
using System.Collections.Specialized;
using System.Data;

public sealed class EvalSample
{
    public int Calls;
    public int Automatic { get; set; }
    public int Computed { get { Calls++; return 42; } }
    public int Slow { get { System.Threading.Thread.Sleep(10000); return 99; } }
    [System.Runtime.InteropServices.DllImport("kernel32.dll")]
    private static extern void Sleep(uint milliseconds);
    public int NativeSlow { get { Sleep(2800); return 99; } }
    public int Throws { get { throw new InvalidOperationException("Synthetic getter failure"); } }
    public int this[int index] { get { return index + 100; } }
    public string this[string key] { get { return "value:" + key; } }
    public override string ToString() { return "EvalSample preview"; }
}

public struct Point
{
    public int X;
    public int Y;
    public Point(int x, int y) { X = x; Y = y; }
    public int Sum { get { return X + Y; } }
    public override string ToString() { return $"Point({X}, {Y})"; }
}

public sealed class CountingComparer : StringComparer
{
    public int Calls;
    private static string Normalize(string value) { return value.Replace("-", ""); }
    public override int Compare(string left, string right) { Calls++; return OrdinalIgnoreCase.Compare(Normalize(left), Normalize(right)); }
    public override bool Equals(string left, string right) { Calls++; return OrdinalIgnoreCase.Equals(Normalize(left), Normalize(right)); }
    public override int GetHashCode(string value) { Calls++; return OrdinalIgnoreCase.GetHashCode(Normalize(value)); }
}

public static class PartBFixture
{
    public static int Run()
    {
        var table = new DataTable("Orders");
        table.Columns.Add("Name", typeof(string));
        table.Columns.Add("Amount", typeof(int));
        table.Columns.Add("Optional", typeof(int));
        table.Rows.Add("First", 42, DBNull.Value);
        table.Rows.Add("Removed", 8, 9);
        table.Rows.Add("Last", 84, 10);
        table.Rows.RemoveAt(1);
        var row = table.Rows[0];
        var sensitiveTable = new DataTable("Sensitive") { CaseSensitive = true };
        sensitiveTable.Columns.Add("ID", typeof(int));
        sensitiveTable.Columns.Add("CustomerName", typeof(string));
        sensitiveTable.Rows.Add(1, "One");
        var insensitiveTable = new DataTable("Insensitive");
        insensitiveTable.Columns.Add("ID", typeof(int));
        insensitiveTable.Columns.Add("CustomerName", typeof(string));
        insensitiveTable.Rows.Add(2, "Two");
        var timestamp = new DateTime(2024, 1, 2, 3, 4, 5, DateTimeKind.Utc);
        var timestampText = timestamp.ToString();
        var identifier = new Guid("0123456789abcdef0123456789abcdef");
        var point = new Point(4, 2);
        object boxedTimestamp = timestamp;
        object boxedIdentifier = identifier;
        object boxedPoint = point;
        var data = new DataSet("SampleData"); data.Tables.Add(table);
        var list = new List<int> { 42, 84 };
        var emptyDictionary = new Dictionary<string, int>();
        var emptyTable = new DataTable("Empty");
        var collection = new System.Collections.ObjectModel.Collection<int>(list);
        IList ilist = new ArrayList { "Alpha", 7 };
        var dictionary = new Dictionary<string, int> { { "removed", 9 }, { "answer", 42 } };
        dictionary.Remove("removed");
        var numbers = new Dictionary<int, string> { { 7, "seven" } };
        var hashtable = new Hashtable { { "answer", 42 } };
        var names = new NameValueCollection(); names.Add("key", "one"); names.Add("key", "two");
        names.Add("empty", ""); names.Add("null", null);
        var insensitiveDictionary = new Dictionary<string, int>(StringComparer.OrdinalIgnoreCase) { { "Answer", 42 } };
        var ordinalNames = new NameValueCollection(StringComparer.Ordinal) { { "key", "value" } };
        var comparer = new CountingComparer();
        var customDictionary = new Dictionary<string, int>(comparer) { { "A-nswer", 42 } };
        var customNames = new NameValueCollection(comparer) { { "K-ey", "custom" } };
        var customHashtable = new Hashtable(comparer) { { "A-nswer", 42 } };
        var large = new List<int>(); for (var index = 0; index < 150; index++) large.Add(index);
        var obj = new EvalSample { Automatic = 9 };
        EvalSample missing = null;
        var array = new[] { 42, 84 };
        int offset = 1;
        var workerStop = new System.Threading.ManualResetEvent(false);
        var workerReady = new System.Threading.ManualResetEvent(false);
        int workerTicks = 0;
        var worker = new System.Threading.Thread(() =>
        {
            workerReady.Set();
            while (!workerStop.WaitOne(1)) System.Threading.Interlocked.Increment(ref workerTicks);
        });
        worker.IsBackground = true; worker.Start(); workerReady.WaitOne();
        Console.WriteLine(table.TableName); // BP_PART_B
        int before = workerTicks;
        System.Threading.Thread.Sleep(50);
        workerStop.Set();
        if (!worker.Join(2000) || workerTicks <= before) throw new InvalidOperationException("Worker debug state was not restored.");
        workerStop.Dispose(); workerReady.Dispose();
        if (timestamp != new DateTime(2024, 1, 2, 3, 4, 5, DateTimeKind.Utc) || identifier != new Guid("0123456789abcdef0123456789abcdef") || point.X != 4 || point.Y != 2
            || (DateTime)boxedTimestamp != timestamp || (Guid)boxedIdentifier != identifier || ((Point)boxedPoint).Sum != point.Sum)
            throw new InvalidOperationException("Function evaluation changed value-type storage.");
        GC.KeepAlive(new object[] { table, row, data, list, ilist, dictionary, numbers, hashtable, names, large, obj, missing, array, offset, emptyDictionary, emptyTable, collection, insensitiveDictionary, ordinalNames, comparer, customDictionary, customNames, customHashtable, sensitiveTable, insensitiveTable, timestamp, timestampText, identifier, point, boxedTimestamp, boxedIdentifier, boxedPoint });
        return 7;
    }
}
