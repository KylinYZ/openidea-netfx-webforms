using System.Text;
using System.Text.Json;

namespace NetFxDbg.Core;

public sealed class DapTransport(Stream input, Stream output)
{
    private readonly SemaphoreSlim _writer = new(1, 1);
    private int _sequence;
    public async Task<JsonElement?> ReadAsync(CancellationToken cancellationToken = default)
    {
        var header = new List<byte>();
        var one = new byte[1];
        while (true)
        {
            if (await input.ReadAsync(one, cancellationToken) == 0)
            {
                if (header.Count == 0) return null;
                throw new EndOfStreamException("Truncated DAP header.");
            }
            header.Add(one[0]);
            if (header.Count > 8192) throw new InvalidDataException("DAP header too large.");
            if (header.Count >= 4 && header.TakeLast(4).SequenceEqual(new byte[] { 13, 10, 13, 10 })) break;
        }
        var lengths = Encoding.ASCII.GetString(header.ToArray()).Split("\r\n")
            .Where(s => s.StartsWith("Content-Length:", StringComparison.OrdinalIgnoreCase)).ToArray();
        if (lengths.Length != 1 || !int.TryParse(lengths[0][15..].Trim(), out var length) || length < 0 || length > 16 * 1024 * 1024)
            throw new InvalidDataException("Invalid Content-Length.");
        var body = new byte[length];
        await input.ReadExactlyAsync(body, cancellationToken);
        using var json = JsonDocument.Parse(body);
        return json.RootElement.Clone();
    }
    public async Task WriteAsync(object message, CancellationToken cancellationToken = default)
    {
        await _writer.WaitAsync(cancellationToken);
        try
        {
            var node = System.Text.Json.JsonSerializer.SerializeToNode(message)!.AsObject();
            node["seq"] = ++_sequence;
            var bytes = JsonSerializer.SerializeToUtf8Bytes(node);
            await output.WriteAsync(Encoding.ASCII.GetBytes($"Content-Length: {bytes.Length}\r\n\r\n"), cancellationToken);
            await output.WriteAsync(bytes, cancellationToken);
            await output.FlushAsync(cancellationToken);
        }
        finally { _writer.Release(); }
    }
}
