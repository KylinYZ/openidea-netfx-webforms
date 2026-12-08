using System.Text.Json;
using NetFxDbg.Core;

namespace NetFxDbg.Engine;
public sealed record DapRequest(int seq, string command, JsonElement arguments);
public sealed record DapResponse(string type, int request_seq, string command, bool success, object? body = null, string? message = null);
public sealed record DapEvent(string type, string @event, object? body);
public static class DapProtocol
{
    public static object Capabilities => new {
        supportsConfigurationDoneRequest = true, supportsTerminateRequest = true,
        supportsConditionalBreakpoints = true, supportsHitConditionalBreakpoints = true,
        supportsEvaluateForHovers = true, supportsExceptionInfoRequest = true,
        supportsExceptionFilterOptions = true,
        exceptionBreakpointFilters = new[] { new { filter = "all", label = "All Exceptions (First-Chance)", @default = false, supportsCondition = true, conditionDescription = "Comma-separated exception type names (optional)" }, new { filter = "user-unhandled", label = "User-Unhandled Exceptions", @default = true, supportsCondition = true, conditionDescription = "Comma-separated exception type names (optional)" } }
    };
    public static Task Respond(this DapTransport transport, JsonElement request, object? body = null, string? error = null) =>
        transport.WriteAsync(new DapResponse("response", request.Number("seq"), request.Text("command")!, error == null, body, error));
    public static Task Event(this DapTransport transport, string name, object? body = null) => transport.WriteAsync(new DapEvent("event", name, body));
}
