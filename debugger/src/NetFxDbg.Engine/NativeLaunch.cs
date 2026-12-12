using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;
using ClrDebug;
using NetFxDbg.Core;

namespace NetFxDbg.Engine;

internal sealed class NativeLaunch : IDisposable
{
    [StructLayout(LayoutKind.Sequential)]
    private struct PipeSecurity { public int Length; public nint Descriptor; public int Inherit; }
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool CreatePipe(out nint read, out nint write, ref PipeSecurity security, int size);
    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetHandleInformation(nint handle, uint mask, uint flags);
    [DllImport("kernel32.dll")]
    private static extern bool CloseHandle(nint handle);
    private nint _stdoutWrite, _stderrWrite;
    private readonly FileStream _stdout, _stderr;
    public NativeLaunch()
    {
        _stdout = MakePipe(out _stdoutWrite);
        try { _stderr = MakePipe(out _stderrWrite); }
        catch { _stdout.Dispose(); CloseHandle(_stdoutWrite); throw; }
    }
    private static FileStream MakePipe(out nint write)
    {
        var security = new PipeSecurity { Length = Marshal.SizeOf<PipeSecurity>(), Inherit = 1 };
        if (!CreatePipe(out var read, out write, ref security, 0)) throw new Win32Exception();
        if (!SetHandleInformation(read, 1, 0)) { CloseHandle(read); CloseHandle(write); throw new Win32Exception(); }
        return new FileStream(new SafeFileHandle(read, true), FileAccess.Read, 4096, false);
    }
    public CorDebugProcess Start(CorDebug debugger, DebugLaunch launch, JobObjectProcessHost job, Action<string, string> output, IisExpressBrowser? browser)
    {
        var startup = new STARTUPINFOW {
            cb = Marshal.SizeOf<STARTUPINFOW>(), dwFlags = STARTF.STARTF_USESTDHANDLES,
            hStdOutput = _stdoutWrite, hStdError = _stderrWrite
        };
        try
        {
            var info = new PROCESS_INFORMATION();
            var process = debugger.CreateProcess(launch.Program,
                string.Join(" ", new[] { launch.Program }.Concat(launch.Arguments).Select(LaunchOptions.Quote)),
                default, default, true, (CreateProcessFlags)0x08000000, 0, launch.WorkingDirectory,
                startup, ref info, CorDebugCreateProcessFlags.DEBUG_NO_SPECIAL_OPTIONS);
            try { job.AssignProcess(process.Id); }
            catch { process.Terminate(1); throw; }
            finally { if (info.hProcess != 0) CloseHandle(info.hProcess); if (info.hThread != 0) CloseHandle(info.hThread); }
            return process;
        }
        finally
        {
            CloseWriters();
            var encoding = launch.OutputEncoding ?? Encoding.UTF8;
            _ = Task.Run(() => Pump(_stdout, encoding, "stdout", output, browser));
            _ = Task.Run(() => Pump(_stderr, encoding, "stderr", output, null));
        }
    }
    private static async Task Pump(Stream stream, Encoding encoding, string category, Action<string, string> output, IisExpressBrowser? browser)
    {
        try
        {
            using var reader = new StreamReader(stream, encoding);
            if (browser != null)
            {
                await browser.RelayOutputAsync(reader, text => output(category, text));
                browser.Finish(stopped: false);
                return;
            }
            var buffer = new char[2048];
            int count;
            while ((count = await reader.ReadAsync(buffer)) > 0) output(category, new string(buffer, 0, count));
        }
        catch (Exception error) when (error is IOException or ObjectDisposedException) { }
    }
    private void CloseWriters()
    {
        var stdout = Interlocked.Exchange(ref _stdoutWrite, 0); if (stdout != 0) CloseHandle(stdout);
        var stderr = Interlocked.Exchange(ref _stderrWrite, 0); if (stderr != 0) CloseHandle(stderr);
    }
    public void Dispose() { CloseWriters(); _stdout.Dispose(); _stderr.Dispose(); }
}
