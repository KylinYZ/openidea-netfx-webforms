using NetFxDbg.Core;
using Xunit;

namespace NetFxDbg.Tests;

public sealed class ProcessDiscoveryTests
{
    [Fact]
    public void SortsIisExpressAndWorkerProcessesAheadOfOtherClrProcesses()
    {
        var processes = new[]
        {
            new ProcessInfo(501, "Listary.exe", "x64", null, null),
            new ProcessInfo(302, "w3wp.exe", "x64", null, "Shop"),
            new ProcessInfo(403, "iisexpress.exe", "x86", null, "Beta"),
            new ProcessInfo(201, "iisexpress.exe", "x64", null, "Alpha"),
            new ProcessInfo(404, "iisexpress.exe", "x86", null, null),
            new ProcessInfo(605, "Sample.exe", "x64", null, null),
            new ProcessInfo(304, "w3wp.exe", "x64", null, "Alpha"),
        };
        var sorted = ProcessDiscovery.Sort(processes);
        Assert.Equal(new[] { 201, 403, 404, 304, 302, 501, 605 }, sorted.Select(process => process.Pid));
    }
}
