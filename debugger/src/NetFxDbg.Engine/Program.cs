using NetFxDbg.Core;
using NetFxDbg.Engine;

var transport = new DapTransport(Console.OpenStandardInput(), Console.OpenStandardOutput());
using var session = new ClrDebugSession(transport);
try
{
    while (await transport.ReadAsync() is { } request)
    {
        try
        {
            var body = session.Handle(request);
            await transport.Respond(request, body);
            if (request.Text("command") == "initialize") await transport.Event("initialized");
            if (request.Text("command") == "disconnect") break;
        }
        catch (Exception error) { await transport.Respond(request, error: error.Message); }
    }
}
catch (Exception error) { Console.Error.WriteLine(error); Environment.ExitCode = 1; }
