using System.ComponentModel;
using System.Diagnostics;

namespace NetFxDbg.Core;

public sealed class IisExpressBrowser(Uri url, Action<string> reportError, Action<Uri>? open = null)
{
    private readonly object _gate = new();
    private bool _configured, _siteReady, _finished;

    public async Task RelayOutputAsync(StreamReader stdout, Action<string> output)
    {
        while (await stdout.ReadLineAsync() is { } line)
        {
            output(line + Environment.NewLine);
            if (line.Trim() == "IIS Express is running.")
            {
                lock (_gate)
                {
                    _siteReady = true;
                    OpenWhenReady();
                }
            }
        }
    }

    public void ConfigurationDone()
    {
        lock (_gate)
        {
            _configured = true;
            OpenWhenReady();
        }
    }

    public void Finish(bool stopped)
    {
        lock (_gate)
        {
            if (_finished) return;
            _finished = true;
            if (!stopped && !_siteReady)
                reportError("IIS Express 在就绪前已退出，未打开浏览器。请查看启动输出，检查端口和站点配置。");
        }
    }

    private void OpenWhenReady()
    {
        if (!_configured || !_siteReady || _finished) return;
        _finished = true;
        try
        {
            if (open != null) open(url);
            else using (Process.Start(new ProcessStartInfo(url.AbsoluteUri) { UseShellExecute = true })) { }
        }
        catch (Exception error) when (error is Win32Exception or InvalidOperationException)
        {
            reportError($"IIS Express 已启动，但无法打开默认浏览器。请手动访问 {url.AbsoluteUri}。{error.Message}");
        }
    }
}
