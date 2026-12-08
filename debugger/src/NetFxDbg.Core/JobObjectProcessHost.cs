using System.Diagnostics;
using System.Runtime.InteropServices;

namespace NetFxDbg.Core;

public sealed class JobObjectProcessHost : IDisposable
{
    private const uint JobObjectExtendedLimitInformation = 9, KillOnClose = 0x2000;
    [StructLayout(LayoutKind.Sequential)] private struct IoCounters { public ulong ReadOperationCount, WriteOperationCount, OtherOperationCount, ReadTransferCount, WriteTransferCount, OtherTransferCount; }
    [StructLayout(LayoutKind.Sequential)] private struct BasicLimit { public ulong PerProcessUserTimeLimit, PerJobUserTimeLimit; public uint LimitFlags; public UIntPtr MinimumWorkingSetSize, MaximumWorkingSetSize; public uint ActiveProcessLimit; public UIntPtr Affinity; public uint PriorityClass, SchedulingClass; }
    [StructLayout(LayoutKind.Sequential)] private struct ExtendedLimit { public BasicLimit BasicLimit; public IoCounters IoInfo; public UIntPtr ProcessMemoryLimit, JobMemoryLimit, PeakProcessMemoryUsed, PeakJobMemoryUsed; }
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern nint CreateJobObjectW(nint attributes, string? name);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool SetInformationJobObject(nint job, uint infoClass, ref ExtendedLimit info, uint length);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool AssignProcessToJobObject(nint job, nint process);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool TerminateJobObject(nint job, uint code);
    [DllImport("kernel32.dll")] private static extern bool CloseHandle(nint handle);
    private nint _job;
    public JobObjectProcessHost() { _job = CreateJobObjectW(0, null); if (_job == 0) throw new System.ComponentModel.Win32Exception(); var limit = new ExtendedLimit { BasicLimit = new BasicLimit { LimitFlags = KillOnClose } }; if (!SetInformationJobObject(_job, JobObjectExtendedLimitInformation, ref limit, (uint)Marshal.SizeOf<ExtendedLimit>())) { var error = Marshal.GetLastWin32Error(); CloseHandle(_job); _job = 0; throw new System.ComponentModel.Win32Exception(error); } }
    public void AssignProcess(int pid) { using var process = Process.GetProcessById(pid); AssignProcess(process); }
    public void AssignProcess(Process process) { ObjectDisposedException.ThrowIf(_job == 0, this); if (!AssignProcessToJobObject(_job, process.Handle)) throw new System.ComponentModel.Win32Exception(); }
    public Process Launch(string iisExpressPath, TargetBitness bitness, string? configPath = null, string? site = null, string? directory = null, int? port = null, string clr = "v4.0", Action<string>? stdout = null, Action<string>? stderr = null)
    {
        var start = new ProcessStartInfo(SecurityValidator.ValidateIisExpressPath(iisExpressPath, bitness)) { UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardError = true, CreateNoWindow = true };
        ObjectDisposedException.ThrowIf(_job == 0, this);
        if (configPath != null && site != null && directory == null && port == null) { SecurityValidator.ExistingFile(configPath); if (site.Any(char.IsControl)) throw new ArgumentException("Invalid site."); start.ArgumentList.Add($"/config:{Path.GetFullPath(configPath)}"); start.ArgumentList.Add($"/site:{site}"); }
        else if (directory != null && port is > 0 and <= 65535 && configPath == null && site == null && clr is "v4.0" or "v2.0") { var full = SecurityValidator.Canonicalize(directory); if (!Directory.Exists(full)) throw new DirectoryNotFoundException(full); start.ArgumentList.Add($"/path:{full}"); start.ArgumentList.Add($"/port:{port.Value}"); start.ArgumentList.Add($"/clr:{clr}"); } else throw new ArgumentException("Specify config/site or directory/port.");
        var process = Process.Start(start) ?? throw new InvalidOperationException("Cannot launch IIS Express."); try { AssignProcess(process); _ = MsBuildRunner.PumpAsync(process.StandardOutput, stdout); _ = MsBuildRunner.PumpAsync(process.StandardError, stderr); return process; } catch { if (!process.HasExited) process.Kill(true); process.Dispose(); throw; }
    }
    public void Kill() { ObjectDisposedException.ThrowIf(_job == 0, this); if (!TerminateJobObject(_job, 1)) throw new System.ComponentModel.Win32Exception(); }
    public void Dispose() { var job = Interlocked.Exchange(ref _job, 0); if (job != 0) { TerminateJobObject(job, 0); CloseHandle(job); } }
}
