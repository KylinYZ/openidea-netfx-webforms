using System.Diagnostics;
using System.Net;
using System.Net.Sockets;
using System.Text.Json;
using NetFxDbg.Core;
using Xunit;

namespace NetFxDbg.Tests;

public sealed class V03PartBTests(BuiltFixtures fixtures) : IClassFixture<BuiltFixtures>
{
    private static async Task<JsonElement[]> Children(DapClient dap, JsonElement parent) =>
        (await dap.Request("variables", new { variablesReference = parent.Number("variablesReference") })).GetProperty("variables").EnumerateArray().ToArray();

    private static async Task CheckValues(DapClient dap, int frameId)
    {
        var scope = (await dap.Request("scopes", new { frameId })).GetProperty("scopes")[0];
        var locals = await Children(dap, scope);
        JsonElement Local(string name) => Assert.Single(locals, item => item.Text("name") == name);
        Assert.Equal("\"Orders\" (Rows = 2, Columns = 3)", Local("table").Text("value"));
        Assert.Equal("\"SampleData\" (Tables = 1)", Local("data").Text("value"));
        Assert.Equal("\"Empty\" (Rows = 0, Columns = 0)", Local("emptyTable").Text("value"));
        Assert.Equal("Count = 0", Local("emptyDictionary").Text("value"));
        Assert.Equal("Raw View", Assert.Single(await Children(dap, Local("emptyDictionary"))).Text("name"));
        Assert.Equal("Count = 2", Local("collection").Text("value"));
        foreach (var name in new[] { "table", "row", "data", "list", "ilist", "dictionary", "numbers", "hashtable", "names", "large" })
            Assert.Contains(await Children(dap, Local(name)), item => item.Text("name") == "Raw View");
        var tableChildren = await Children(dap, Local("table"));
        Assert.Contains(tableChildren, item => item.Text("name") == "[Columns]");
        var rows = await Children(dap, Assert.Single(tableChildren, item => item.Text("name") == "[Rows]"));
        Assert.Contains(rows, item => item.Text("name") == "[1]" && item.Text("value")!.Contains("Last", StringComparison.Ordinal));
        var cells = await Children(dap, rows[0]);
        Assert.Contains(cells, item => item.Text("name") == "Amount" && item.Text("value") == "42");
        Assert.Contains(cells, item => item.Text("name") == "Optional" && item.Text("value") == "DBNull");
        Assert.Equal(101, (await Children(dap, Local("large"))).Length);
        Assert.Equal("Count = 1", Local("dictionary").Text("value"));
        Assert.Contains(await Children(dap, Local("dictionary")), item => item.Text("value") == "[\"answer\"] => 42");
        Assert.Contains(await Children(dap, Local("names")), item => item.Text("name") == "key" && item.Text("value") == "\"one,two\"");
        var comparerCalls = (await dap.Request("evaluate", new { frameId, expression = "comparer.Calls" })).Text("result");
        foreach (var expression in new[] { "dictionary[\"answer\"]", "insensitiveDictionary[\"ANSWER\"]", "ordinalNames[\"KEY\"]", "customDictionary[\"ANSWER\"]", "customNames[\"KEY\"]", "customHashtable[\"ANSWER\"]" })
        {
            var rejected = await dap.RequestRaw("evaluate", new { frameId, expression, context = "hover" });
            Assert.False(rejected.Flag("success"));
            Assert.Contains("unsupported for hover", rejected.Text("message"));
        }
        Assert.Equal(comparerCalls, (await dap.Request("evaluate", new { frameId, expression = "comparer.Calls" })).Text("result"));
        Assert.Equal("42", (await dap.Request("evaluate", new { frameId, expression = "list[0]", context = "hover" })).Text("result"));
        var expressions = new Dictionary<string, string>
        {
            ["list[0]"] = "42", ["collection[1]"] = "84", ["ilist[1]"] = "7", ["array[offset]"] = "84", ["dictionary[\"answer\"]"] = "42",
            ["numbers[7]"] = "\"seven\"", ["hashtable[\"answer\"]"] = "42", ["names[\"KEY\"]"] = "\"one,two\"",
            ["insensitiveDictionary[\"ANSWER\"]"] = "42", ["ordinalNames[\"KEY\"]"] = "null", ["ordinalNames[\"key\"]"] = "\"value\"",
            ["customDictionary[\"ANSWER\"]"] = "42", ["customNames[\"KEY\"]"] = "\"custom\"", ["customHashtable[\"ANSWER\"]"] = "42",
            ["names[0]"] = "\"one,two\"", ["names[\"absent\"]"] = "null", ["names[\"empty\"]"] = "\"\"", ["names[\"null\"]"] = "null",
            ["table.Rows[0][\"Name\"]"] = "\"First\"", ["table.Rows[1][\"Amount\"]"] = "84", ["row[1]"] = "42",
            ["insensitiveTable.Rows[0][\"id\"]"] = "2", ["insensitiveTable.Rows[0][\"customername\"]"] = "\"Two\"",
            ["insensitiveTable.Rows[0][\"ID\"]"] = "2", ["insensitiveTable.Rows[0][\"CustomerName\"]"] = "\"Two\"",
            ["timestamp.ToString()"] = Local("timestampText").Text("value")!, ["timestamp.Date.Year"] = "2024",
            ["identifier.ToString()"] = "\"01234567-89ab-cdef-0123-456789abcdef\"",
            ["point.ToString()"] = "\"Point(4, 2)\"", ["point.Sum"] = "6", ["point.X + point.Y"] = "6",
            ["point.Sum + point.Sum"] = "12", ["timestamp.Year + timestamp.Year"] = "4048",
            ["boxedTimestamp.ToString()"] = Local("timestampText").Text("value")!, ["boxedTimestamp.Year"] = "2024",
            ["boxedIdentifier.ToString()"] = "\"01234567-89ab-cdef-0123-456789abcdef\"",
            ["boxedPoint.ToString()"] = "\"Point(4, 2)\"", ["boxedPoint.Sum"] = "6",
            ["table.Rows.Count + table.Columns.Count"] = "5", ["data.Tables.Count"] = "1", ["large[149]"] = "149",
            ["list.Count == 2 && array.Length == 2"] = "true", ["1 + 2 * 3"] = "7", ["(1 + 2) * 3"] = "9",
            ["7 / 2"] = "3", ["7 % 2"] = "1", ["-2 + +4"] = "2", ["!false && 42 >= 42 && 42 <= 43 && 1 < 2 && 2 > 1"] = "true",
            ["9007199254740992 != 9007199254740993"] = "true", ["9007199254740993 - 9007199254740992"] = "1", ["'A' + 1"] = "66",
            ["42 != 41 || false"] = "true", ["missing?.Computed ?? 12"] = "12", ["missing?.Computed.ToString() ?? \"fallback\""] = "\"fallback\"",
            ["false && obj.Computed == 42"] = "false", ["true || obj.Computed == 42"] = "true", ["\"keep\" ?? obj.Computed"] = "\"keep\"",
            ["obj.Calls"] = "0", ["obj.Automatic"] = "9", ["\"a==b\" == \"a==b\""] = "true", ["\"x\" + 42"] = "\"x42\""
        };
        foreach (var item in expressions)
        {
            var response = await dap.Request("evaluate", new { frameId, expression = item.Key, context = "watch" });
            Assert.True(item.Value == response.Text("result"), $"{item.Key} expected {item.Value}, got {response.GetRawText()}");
        }
        var missingKey = await dap.RequestRaw("evaluate", new { frameId, expression = "dictionary[\"absent\"]", context = "watch" });
        Assert.False(missingKey.Flag("success")); Assert.Contains("threw", missingKey.Text("message"));
        Assert.NotEqual(comparerCalls, (await dap.Request("evaluate", new { frameId, expression = "comparer.Calls" })).Text("result"));
        var hover = await dap.RequestRaw("evaluate", new { frameId, expression = "obj.Computed", context = "hover" });
        Assert.False(hover.Flag("success"));
        Assert.Equal("0", (await dap.Request("evaluate", new { frameId, expression = "obj.Calls" })).Text("result"));
        foreach (var item in new Dictionary<string, string> { ["obj.Computed"] = "42", ["obj.Calls"] = "1", ["obj[5]"] = "105", ["obj[\"key\"]"] = "\"value:key\"", ["obj.ToString()"] = "\"EvalSample preview\"" })
        {
            var response = await dap.Request("evaluate", new { frameId, expression = item.Key, context = "watch" });
            Assert.True(item.Value == response.Text("result"), $"{item.Key} expected {item.Value}, got {response.GetRawText()}");
        }
        foreach (var expression in new[] { "timestamp.ToString()", "point.ToString()", "point.Sum" })
        {
            var first = (await dap.Request("evaluate", new { frameId, expression, context = "watch" })).Text("result");
            var second = (await dap.Request("evaluate", new { frameId, expression, context = "watch" })).Text("result");
            Assert.Equal(first, second);
        }
        Assert.Equal(Local("timestampText").Text("value"), (await dap.Request("evaluate", new { frameId, expression = "timestamp.ToString()", context = "watch" })).Text("result"));
        Assert.Equal("\"Point(4, 2)\"", (await dap.Request("evaluate", new { frameId, expression = "point.ToString()", context = "watch" })).Text("result"));
        Assert.Equal("6", (await dap.Request("evaluate", new { frameId, expression = "point.Sum", context = "watch" })).Text("result"));
        var wrongCase = await dap.RequestRaw("evaluate", new { frameId, expression = "sensitiveTable.Rows[0][\"id\"]", context = "watch" });
        Assert.False(wrongCase.Flag("success")); Assert.Contains("Column not found", wrongCase.Text("message"));
        Assert.Equal("1", (await dap.Request("evaluate", new { frameId, expression = "sensitiveTable.Rows[0][\"ID\"]", context = "watch" })).Text("result"));
        Assert.Equal("\"One\"", (await dap.Request("evaluate", new { frameId, expression = "sensitiveTable.Rows[0][\"CustomerName\"]", context = "watch" })).Text("result"));
        var thrown = await dap.RequestRaw("evaluate", new { frameId, expression = "obj.Throws" });
        Assert.False(thrown.Flag("success")); Assert.Contains("threw", thrown.Text("message"));
        var timer = Stopwatch.StartNew();
        var slow = await dap.RequestRaw("evaluate", new { frameId, expression = "obj.Slow" });
        Assert.False(slow.Flag("success")); Assert.Contains("2000ms", slow.Text("message"));
        Assert.InRange(timer.ElapsedMilliseconds, 1800, 4500);
        Assert.Equal("42", (await dap.Request("evaluate", new { frameId, expression = "obj.Computed" })).Text("result"));
        Assert.Equal("2", (await dap.Request("evaluate", new { frameId, expression = "obj.Calls" })).Text("result"));
        var nativeTimer = Stopwatch.StartNew();
        var native = await dap.RequestRaw("evaluate", new { frameId, expression = "obj.NativeSlow" });
        Assert.False(native.Flag("success")); Assert.Contains("2000ms", native.Text("message"));
        Assert.InRange(nativeTimer.ElapsedMilliseconds, 1800, 4500);
        Assert.Equal("42", (await dap.Request("evaluate", new { frameId, expression = "obj.Computed" })).Text("result"));
        Assert.Equal("84", (await dap.Request("evaluate", new { frameId, expression = "obj.Computed + obj.Computed" })).Text("result"));
        Assert.Contains("\"event\":\"invalidated\"", dap.Log);
        Assert.False((await dap.RequestRaw("variables", new { variablesReference = scope.Number("variablesReference") })).Flag("success"));
        var refreshed = (await dap.Request("scopes", new { frameId })).GetProperty("scopes")[0];
        Assert.Contains(await Children(dap, refreshed), item => item.Text("name") == "table" && item.Text("value") == "\"Orders\" (Rows = 2, Columns = 3)");
    }

    [Theory]
    [InlineData("Debug")]
    [InlineData("Release")]
    public async Task ConsoleCollectionsPropertiesOperatorsAndTimeoutRecovery(string configuration)
    {
        var fixture = Path.Combine(BuiltFixtures.Root, "tests", "FixtureConsole");
        var result = await new MsBuildRunner().BuildAsync(fixtures.MsBuild.Path, Path.Combine(fixture, "FixtureConsole.csproj"), configuration: configuration);
        Assert.True(result.ExitCode == 0, result.StandardOutput + result.StandardError);
        await using var dap = new DapClient(); await dap.Request("initialize");
        await dap.Request("launch", new { program = Path.Combine(fixture, "bin", "FixtureConsole.exe"), args = new[] { "collections" }, cwd = fixture });
        var source = Path.Combine(BuiltFixtures.Root, "tests", "PartBFixture.cs");
        var line = Array.FindIndex(File.ReadAllLines(source), text => text.Contains("BP_PART_B", StringComparison.Ordinal)) + 1;
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line, condition = "list.Count == 2 && obj.Computed == 42" } } });
        await dap.Request("configurationDone");
        var stopped = await dap.Event("stopped");
        var frame = (await dap.Request("stackTrace", new { threadId = stopped.Number("threadId") })).GetProperty("stackFrames")[0];
        Assert.Equal(line, frame.Number("line"));
        Assert.Equal("1", (await dap.Request("evaluate", new { frameId = frame.Number("id"), expression = "obj.Calls" })).Text("result"));
        await dap.Request("continue");
        Assert.Equal(7, (await dap.Event("exited")).Number("exitCode"));
        await dap.Request("disconnect"); await dap.WaitForExit();

        await using var second = new DapClient(); await second.Request("initialize", new { supportsInvalidatedEvent = true });
        await second.Request("launch", new { program = Path.Combine(fixture, "bin", "FixtureConsole.exe"), args = new[] { "collections" }, cwd = fixture });
        await second.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line } } });
        await second.Request("configurationDone");
        var stop = await second.Event("stopped");
        var frameId = (await second.Request("stackTrace", new { threadId = stop.Number("threadId") })).GetProperty("stackFrames")[0].Number("id");
        await CheckValues(second, frameId);
        Assert.False((await second.RequestRaw("evaluate", new { frameId, expression = "obj.NativeSlow" })).Flag("success"));
        await second.Request("continue"); Assert.Equal(7, (await second.Event("exited")).Number("exitCode"));
        await second.Request("disconnect"); await second.WaitForExit();
    }

    [Theory]
    [InlineData("x86", false)]
    [InlineData("x64", false)]
    [InlineData("x86", true)]
    [InlineData("x64", true)]
    public async Task WebFormsCollectionsAndEvaluationContinueAfterAbort(string bitness, bool attach)
    {
        var listener = new TcpListener(IPAddress.Loopback, 0); listener.Start(); var port = ((IPEndPoint)listener.LocalEndpoint).Port; listener.Stop();
        var fixture = BuiltFixtures.Fixture("48");
        var source = Path.Combine(BuiltFixtures.Root, "tests", "PartBFixture.cs");
        var line = Array.FindIndex(File.ReadAllLines(source), text => text.Contains("BP_PART_B", StringComparison.Ordinal)) + 1;
        using var host = new JobObjectProcessHost();
        using var target = attach ? host.Launch((bitness == "x86" ? fixtures.EnvironmentInfo.IisExpress.X86 : fixtures.EnvironmentInfo.IisExpress.X64)!, bitness == "x86" ? TargetBitness.X86 : TargetBitness.X64, directory: fixture, port: port) : null;
        using var client = new HttpClient { Timeout = TimeSpan.FromSeconds(90) };
        async Task<HttpResponseMessage> Get(bool collections)
        {
            for (var attempt = 0; attempt < 100; attempt++)
            {
                try { return await client.GetAsync($"http://localhost:{port}/Default.aspx?collections={(collections ? "1" : "0")}"); }
                catch (HttpRequestException) { await Task.Delay(100); }
            }
            throw new TimeoutException("IIS Express did not listen.");
        }
        if (attach) { using var warmup = await Get(false); Assert.Equal(HttpStatusCode.OK, warmup.StatusCode); }
        await using var dap = new DapClient(); await dap.Request("initialize", new { supportsInvalidatedEvent = true });
        await dap.Request("launch", new { program = "netfxdbg", args = attach ? new[] { "attach", "--pid", target!.Id.ToString(), "--cwd", fixture } : new[] { "run", "--bitness", bitness, "--path", fixture, "--port", port.ToString(), "--clr", "v4.0" }, cwd = fixture });
        await dap.Request("setBreakpoints", new { source = new { path = source }, breakpoints = new[] { new { line } } });
        await dap.Request("configurationDone");
        var http = Get(true);
        var stopped = await dap.Event("stopped");
        var frameId = (await dap.Request("stackTrace", new { threadId = stopped.Number("threadId") })).GetProperty("stackFrames")[0].Number("id");
        await CheckValues(dap, frameId);
        Assert.False((await dap.RequestRaw("evaluate", new { frameId, expression = "obj.NativeSlow" })).Flag("success"));
        if (attach)
        {
            await dap.Request("disconnect"); await dap.WaitForExit();
            using var detachedResponse = await http; Assert.Equal(HttpStatusCode.OK, detachedResponse.StatusCode);
            Assert.False(target!.HasExited);
            using var after = await Get(true); Assert.Equal(HttpStatusCode.OK, after.StatusCode);
            host.Dispose(); Assert.True(target.WaitForExit(10000)); return;
        }
        await dap.Request("continue"); using var response = await http; Assert.Equal(HttpStatusCode.OK, response.StatusCode);
        await dap.Request("disconnect"); await dap.WaitForExit();
    }
}
