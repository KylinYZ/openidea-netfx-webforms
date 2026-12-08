using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

namespace NetFxDbg.Core;

public sealed record PeInspectionResult(TargetBitness Bitness, bool IsManaged, bool IsAnyCpu, bool Prefers32Bit);

public static class PeBitnessInspector
{
    public static PeInspectionResult InspectExecutable(string exePath)
    {
        using var stream = File.OpenRead(SecurityValidator.ExistingFile(exePath));
        using var reader = new BinaryReader(stream);
        if (reader.ReadUInt16() != 0x5A4D) throw new BadImageFormatException("Missing DOS header.");
        stream.Position = 0x3C; stream.Position = reader.ReadUInt32();
        if (reader.ReadUInt32() != 0x4550) throw new BadImageFormatException("Missing PE header.");
        var machine = reader.ReadUInt16(); var sectionCount = reader.ReadUInt16(); reader.ReadUInt32(); reader.ReadUInt32(); reader.ReadUInt32();
        var optionalSize = reader.ReadUInt16(); reader.ReadUInt16(); var optionalStart = stream.Position;
        var magic = reader.ReadUInt16();
        var bitness = machine == 0x14c ? TargetBitness.X86 : machine == 0x8664 ? TargetBitness.X64 : throw new BadImageFormatException("Unsupported machine.");
        var dataDirectory = optionalStart + (magic == 0x10b ? 96 : 112) + 14 * 8;
        if (magic is not (0x10b or 0x20b)) throw new BadImageFormatException("Unsupported optional header.");
        stream.Position = dataDirectory; var cliRva = reader.ReadUInt32();
        var managed = cliRva != 0; uint flags = 0;
        if (managed)
        {
            stream.Position = optionalStart + optionalSize;
            var found = false;
            for (var index = 0; index < sectionCount; index++)
            {
                reader.ReadBytes(8); var virtualSize = reader.ReadUInt32(); var virtualAddress = reader.ReadUInt32();
                var rawSize = reader.ReadUInt32(); var rawPointer = reader.ReadUInt32(); reader.ReadBytes(16);
                if (cliRva >= virtualAddress && cliRva - virtualAddress < Math.Max(virtualSize, rawSize))
                {
                    stream.Position = rawPointer + cliRva - virtualAddress + 16; flags = reader.ReadUInt32(); found = true; break;
                }
            }
            if (!found) throw new BadImageFormatException("CLI directory is outside PE sections.");
        }
        var anyCpu = managed && machine == 0x14c && (flags & 1) != 0 && (flags & 2) == 0;
        var preferred = managed && (flags & 0x20000) != 0;
        return new PeInspectionResult(bitness, managed, anyCpu, preferred);
    }

    [DllImport("kernel32.dll", SetLastError = true)] private static extern nint OpenProcess(uint access, bool inherit, int pid);
    [DllImport("kernel32.dll")] private static extern bool CloseHandle(nint handle);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool IsWow64Process2(nint process, out ushort processMachine, out ushort nativeMachine);
    [DllImport("kernel32.dll", SetLastError = true)] private static extern bool IsWow64Process(nint process, out bool wow64);
    public static TargetBitness GetProcessBitness(int pid)
    {
        const uint QueryLimited = 0x1000; var handle = OpenProcess(QueryLimited, false, pid);
        if (handle == 0) {
            var error = Marshal.GetLastWin32Error();
            if (error == 5) throw AccessDenied(pid);
            throw new Win32Exception(error);
        }
        try {
            try { if (IsWow64Process2(handle, out var processMachine, out var nativeMachine)) return processMachine != 0 ? TargetBitness.X86 : nativeMachine == 0x14c ? TargetBitness.X86 : TargetBitness.X64; } catch (EntryPointNotFoundException) { }
            if (IsWow64Process(handle, out var wow64)) return wow64 ? TargetBitness.X86 : (Environment.Is64BitOperatingSystem ? TargetBitness.X64 : TargetBitness.X86); }
        finally { CloseHandle(handle); }
        throw new Win32Exception(Marshal.GetLastWin32Error());
    }
    public static UnauthorizedAccessException AccessDenied(int pid) => new($"Access denied accessing process {pid}. Run OpenIDEA / netfxdbg as Administrator (UAC elevated) to attach to elevated processes such as w3wp.exe.");
}
