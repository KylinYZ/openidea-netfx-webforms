using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json.Serialization;

namespace NetFxDbg.Core;
public sealed record ProcessInfo([property: JsonPropertyName("pid")] int Pid, [property: JsonPropertyName("name")] string Name, [property: JsonPropertyName("bitness")] string Bitness, [property: JsonPropertyName("commandLine")] string? CommandLine, [property: JsonPropertyName("site")] string? Site,
    [property: JsonPropertyName("appPool")] string? AppPool = null, [property: JsonPropertyName("isElevatedRequired")] bool IsElevatedRequired = false);
public sealed class ProcessDiscovery
{
    public IReadOnlyList<ProcessInfo> List()
    {
        var result = new List<ProcessInfo>();
        foreach (var process in Process.GetProcesses()) using (process)
        {
            try
            {
                var name = process.ProcessName + ".exe";
                if (!name.Equals("iisexpress.exe", StringComparison.OrdinalIgnoreCase) && !name.Equals("w3wp.exe", StringComparison.OrdinalIgnoreCase) && !HasDesktopClr(process)) continue;
                var handle = OpenProcess(0x00100478, false, process.Id);
                var elevated = handle == 0 && Marshal.GetLastWin32Error() == 5;
                if (handle != 0) CloseHandle(handle);
                string? command = null;
                try { command = ReadCommandLine(process.Id); }
                catch (UnauthorizedAccessException) { elevated = true; }
                var bitness = "unknown";
                try { bitness = PeBitnessInspector.GetProcessBitness(process.Id) == TargetBitness.X86 ? "x86" : "x64"; }
                catch (UnauthorizedAccessException) { elevated = true; }
                result.Add(new ProcessInfo(process.Id, name, bitness, command, ParseSite(command), ParseAppPool(command), elevated));
            }
            catch (Exception error) when (error is System.ComponentModel.Win32Exception or InvalidOperationException or NotSupportedException) { }
        }
        return Sort(result);
    }
    public static IReadOnlyList<ProcessInfo> Sort(IEnumerable<ProcessInfo> processes) => processes
        .OrderBy(process => process.Name.Equals("iisexpress.exe", StringComparison.OrdinalIgnoreCase) ? 0
            : process.Name.Equals("w3wp.exe", StringComparison.OrdinalIgnoreCase) ? 1 : 2)
        .ThenBy(process => process.Site ?? process.Name, StringComparer.OrdinalIgnoreCase)
        .ThenBy(process => process.Name, StringComparer.OrdinalIgnoreCase)
        .ThenBy(process => process.Pid).ToArray();
    private static bool HasDesktopClr(Process process) { try { return process.Modules.Cast<ProcessModule>().Any(module => module.ModuleName.Equals("clr.dll", StringComparison.OrdinalIgnoreCase) || module.ModuleName.Equals("mscorwks.dll", StringComparison.OrdinalIgnoreCase)); } catch (Exception error) when (error is System.ComponentModel.Win32Exception or InvalidOperationException or NotSupportedException) { return false; } }
    public static string? ParseSite(string? command)
    {
        if (command == null) return null;
        var arguments = CommandLineToArgvW(command, out var count);
        if (arguments == 0) return null;
        try
        {
            for (var index = 0; index < count; index++)
            {
                var argument = Marshal.PtrToStringUni(Marshal.ReadIntPtr(arguments, index * IntPtr.Size))!;
                foreach (var prefix in new[] { "/site:", "/path:" })
                    if (argument.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) return argument[prefix.Length..];
                if (argument.Equals("-ap", StringComparison.OrdinalIgnoreCase) && index + 1 < count)
                    return Marshal.PtrToStringUni(Marshal.ReadIntPtr(arguments, (index + 1) * IntPtr.Size));
            }
            return null;
        }
        finally { LocalFree(arguments); }
    }
    public static string? ParseAppPool(string? command)
    {
        if (command == null) return null;
        var arguments = CommandLineToArgvW(command, out var count);
        if (arguments == 0) return null;
        try {
            for (var index = 0; index + 1 < count; index++)
                if (string.Equals(Marshal.PtrToStringUni(Marshal.ReadIntPtr(arguments, index * IntPtr.Size)), "-ap", StringComparison.OrdinalIgnoreCase))
                    return Marshal.PtrToStringUni(Marshal.ReadIntPtr(arguments, (index + 1) * IntPtr.Size));
            return null;
        }
        finally { LocalFree(arguments); }
    }
    [DllImport("shell32.dll", CharSet = CharSet.Unicode, SetLastError = true)] private static extern nint CommandLineToArgvW(string commandLine, out int count);
    [DllImport("kernel32.dll")] private static extern nint LocalFree(nint memory);
    [StructLayout(LayoutKind.Sequential)] private struct UnicodeString { public ushort Length, MaximumLength; public nint Buffer; }
    [DllImport("kernel32.dll", SetLastError = true)] private static extern nint OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] private static extern bool CloseHandle(nint handle);
    [DllImport("ntdll.dll")] private static extern int NtQueryInformationProcess(nint process, int infoClass, nint buffer, uint size, out uint returned);
    public static string? ReadCommandLine(int pid)
    {
        var handle = OpenProcess(0x1000, false, pid);
        if (handle == 0) { if (Marshal.GetLastWin32Error() == 5) throw PeBitnessInspector.AccessDenied(pid); return null; }
        try
        {
            var initialStatus = NtQueryInformationProcess(handle, 60, 0, 0, out var needed);
            if (initialStatus == unchecked((int)0xC0000022)) throw PeBitnessInspector.AccessDenied(pid);
            if (needed == 0 || needed > 1024 * 1024) return null;
            var buffer = Marshal.AllocHGlobal((int)needed);
            try
            {
                var status = NtQueryInformationProcess(handle, 60, buffer, needed, out _);
                if (status == unchecked((int)0xC0000022)) throw PeBitnessInspector.AccessDenied(pid);
                if (status < 0) return null;
                var text = Marshal.PtrToStructure<UnicodeString>(buffer);
                return text.Buffer == 0 ? null : Marshal.PtrToStringUni(text.Buffer, text.Length / 2);
            }
            finally { Marshal.FreeHGlobal(buffer); }
        }
        finally { CloseHandle(handle); }
    }
}
