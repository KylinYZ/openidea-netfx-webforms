using System.Diagnostics;
using System.Runtime.InteropServices;
using System.Text.Json;
using ClrDebug;
using NetFxDbg.Core;
using static ClrDebug.Extensions;

namespace NetFxDbg.Engine;

public sealed partial class ClrDebugSession : IDisposable
{
    internal sealed record LoadedModule(CorDebugModule Module, SymbolProvider Symbols);
    internal sealed record BoundBreakpoint(CorDebugModule Module, CorDebugFunctionBreakpoint Breakpoint);
    internal sealed class SourceBreakpoint(int id, string path, int line, string? condition, string? hitCondition)
    {
        public int Id = id, Line = line, Hits;
        public string Path = path;
        public string? Condition = condition, HitCondition = hitCondition;
        public List<BoundBreakpoint> Bound = [];
        public object Dap() => new { id = Id, verified = Bound.Count > 0, line = Line, source = new { name = System.IO.Path.GetFileName(Path), path = Path } };
    }
    private readonly DapTransport _transport;
    internal readonly object Gate = new();
    internal readonly List<LoadedModule> Modules = [];
    internal readonly List<SourceBreakpoint> Breakpoints = [];
    private readonly Dictionary<int, CorDebugILFrame> _frames = [];
    private readonly Dictionary<int, (int ThreadId, int Depth)> _frameLocations = [];
    private readonly VariableInspector _variables = new();
    private readonly ExpressionEvaluator _evaluator;
    private CorDebug? _debugger;
    private CLRMetaHost? _metaHost;
    private ClrDebugCallbacks? _callbacks;
    internal CorDebugProcess? Process;
    private JobObjectProcessHost? _job;
    private NativeLaunch? _nativeLaunch;
    private IisExpressBrowser? _browser;
    private System.Diagnostics.Process? _nativeProcess;
    internal string[] SymbolSearchPaths = [];
    private bool _isAttach, _disposed, _exited;
    private bool _supportsInvalidatedEvent;
    internal bool Paused, Configured, BreakOnAll, BreakOnUnhandled = true;
    internal bool JustMyCode = true;
    internal string[] AllExceptionTypeFilters = [], UnhandledExceptionTypeFilters = [];
    internal sealed record ExceptionInfo(string ExceptionId, string Description, string BreakMode);
    internal ExceptionInfo? LastExceptionInfo;
    private readonly Dictionary<int, bool> _userThrows = [];
    internal CorDebugThread? StoppedThread;
    private int _nextBreakpoint, _nextFrame;
    private CorDebugStepper? _stepper;
    private (uint Token, int Line, string Path)? _stepOrigin;
    private bool _stepIn;
    private int _stepAttempts;
    public ClrDebugSession(DapTransport transport) { _transport = transport; _evaluator = new(_variables); _variables.Invoke = InvokeFunction; }
    internal void Emit(string name, object? body = null) => _transport.Event(name, body).GetAwaiter().GetResult();
    internal void Output(string category, string text) => Emit("output", new { category, output = text });
    private void InitializeDebugger()
    {
        if (_debugger != null) throw new InvalidOperationException("A debug session is already active.");
        _metaHost = CLRCreateInstance().CLRMetaHost;
        var runtime = _metaHost.GetRuntime("v4.0.30319");
        _debugger = runtime.GetInterface<CorDebug>(CLSID_CLRDebuggingLegacy);
        _debugger.Initialize();
        _callbacks = new(this);
        _debugger.SetManagedHandler(_callbacks.Handler);
    }
    public object? Handle(JsonElement request)
    {
        lock (Gate) { while (_breakpointPending) Monitor.Wait(Gate); }
        var command = request.Text("command");
        var args = request.TryGetProperty("arguments", out var arguments) ? arguments : default;
        switch (command)
        {
            case "initialize": _supportsInvalidatedEvent = args.Flag("supportsInvalidatedEvent"); return DapProtocol.Capabilities;
            case "launch": Launch(args); return new { };
            case "attach": Attach(args); return new { };
            case "configurationDone":
                lock (Gate) { Configured = true; if (Paused && StoppedThread == null) Resume(); }
                _browser?.ConfigurationDone();
                return new { };
            case "setBreakpoints": return SetBreakpoints(args);
            case "setExceptionBreakpoints":
                lock (Gate) return SetExceptionBreakpoints(args);
            case "exceptionInfo":
                lock (Gate) {
                    RequirePaused();
                    var info = LastExceptionInfo ?? throw new InvalidOperationException("No exception stop is active.");
                    if (args.Number("threadId", StoppedThread!.Id) != StoppedThread!.Id) throw new ArgumentException("No exception stop on this thread.");
                    return new { exceptionId = info.ExceptionId, description = info.Description, breakMode = info.BreakMode, details = new { message = info.Description, typeName = info.ExceptionId } };
                }
            case "threads":
                return WithStopped(() => new { threads = RequireProcess().Threads.Select(t => new { id = t.Id, name = $"Managed thread {t.Id}" }).ToArray() });
            case "stackTrace": lock (Gate) return StackTrace(args);
            case "scopes":
                lock (Gate) {
                    var frame = Frame(args.Number("frameId"));
                    return new { scopes = new[] { new { name = "Locals", expensive = false, variablesReference = _variables.Scope(frame, Symbols(frame.Function.Module)) } } };
                }
            case "variables": lock (Gate) { RequirePaused(); return new { variables = _variables.Get(args.Number("variablesReference")).Select(v => v.ToDap()).ToArray() }; }
            case "evaluate":
                lock (Gate) {
                    var id = args.Number("frameId");
                    IReadOnlyList<InspectedVariable> Locals()
                    {
                        var frame = id != 0 ? Frame(id) : CurrentFrame();
                        return _variables.FrameVariables(frame, Symbols(frame.Function.Module));
                    }
                    var evaluated = _evaluator.Evaluate(args.Text("expression") ?? "", Locals, args.Text("context") != "hover");
                    return new { result = evaluated.value, type = evaluated.type, variablesReference = evaluated.variablesReference };
                }
            case "continue": lock (Gate) { Resume(); return new { allThreadsContinued = true }; }
            case "next": case "stepIn": case "stepOut": lock (Gate) { StartStep(command); return new { }; }
            case "pause":
                CorDebugProcess process;
                lock (Gate) { if (Paused) return new { }; process = RequireProcess(); }
                process.Stop(0);
                lock (Gate)
                {
                    if (_breakpointPending)
                    {
                        process.Continue(false);
                        return new { };
                    }
                    // A callback owns its own stop count; release only our explicit stop.
                    if (Paused)
                    {
                        try { process.Continue(false); } catch (COMException) { }
                        return new { };
                    }
                    var thread = process.Threads.FirstOrDefault();
                    if (thread == null)
                    {
                        try { process.Continue(false); } catch (COMException) { }
                        throw new InvalidOperationException("No managed threads are available to pause yet.");
                    }
                    Stop(thread, "pause");
                }
                return new { };
            case "disconnect": Shutdown(args.Flag("terminateDebuggee")); return new { };
            case "terminate": Shutdown(true); return new { };
            default: throw new NotSupportedException($"Unsupported DAP request: {command}");
        }
    }
    private void Launch(JsonElement args)
    {
        if (LaunchOptions.TryResolveAttachWrapper(args, out var attachPid, out var wrapperCwd)) {
            AttachByPid(attachPid, wrapperCwd ?? args.Text("cwd"), args.Strings("symbolSearchPaths"), args); return;
        }
        JustMyCode = ReadJustMyCode(args);
        var launch = LaunchOptions.Resolve(args);
        var actual = Environment.Is64BitProcess ? TargetBitness.X64 : TargetBitness.X86;
        if (actual != launch.Bitness) throw new ArgumentException("Launch target does not match engine bitness.");
        SymbolSearchPaths = launch.SymbolSearchPaths;
        if (launch.BrowserUrl is { } url)
            _browser = new IisExpressBrowser(url, message => Output("stderr", message + Environment.NewLine));
        InitializeDebugger();
        _job = new(); _nativeLaunch = new();
        try { Process = _nativeLaunch.Start(_debugger!, launch, _job, Output, _browser); }
        catch { Shutdown(true); throw; }
        _nativeProcess = System.Diagnostics.Process.GetProcessById(Process.Id);
        _ = _nativeProcess.Handle;
        Emit("process", new { name = Path.GetFileName(launch.Program), systemProcessId = Process.Id, isLocalProcess = true, startMethod = "launch" });
    }
    private void Attach(JsonElement args)
    {
        AttachByPid(args.Number("processId"), args.Text("cwd"), args.Strings("symbolSearchPaths"), args);
    }
    private static bool ReadJustMyCode(JsonElement args)
    {
        if (!args.TryGetProperty("justMyCode", out var value)) return true;
        if (value.ValueKind is not (JsonValueKind.True or JsonValueKind.False)) throw new ArgumentException("justMyCode must be a boolean.");
        return value.GetBoolean();
    }
    private void AttachByPid(int pid, string? cwd, string[] symbolSearchPaths, JsonElement args)
    {
        if (pid <= 0) throw new ArgumentException("processId must be positive.");
        JustMyCode = ReadJustMyCode(args);
        if (PeBitnessInspector.GetProcessBitness(pid) != (Environment.Is64BitProcess ? TargetBitness.X64 : TargetBitness.X86)) throw new ArgumentException("Attach target does not match engine bitness.");
        SymbolSearchPaths = symbolSearchPaths.Select(SecurityValidator.Canonicalize).ToArray();
        if (cwd != null) cwd = SecurityValidator.ExistingDirectory(cwd);
        if (cwd != null && Directory.Exists(Path.Combine(cwd, "bin"))) SymbolSearchPaths = [.. SymbolSearchPaths, Path.Combine(cwd, "bin")];
        using var target = System.Diagnostics.Process.GetProcessById(pid);
        nint handle;
        try { handle = target.Handle; }
        catch (System.ComponentModel.Win32Exception error) when (error.NativeErrorCode == 5) { throw PeBitnessInspector.AccessDenied(pid); }
        InitializeDebugger(); _isAttach = true;
        var loadedRuntimes = _metaHost!.EnumerateLoadedRuntimes(handle).ToArray();
        if (!loadedRuntimes.Any(raw => new CLRRuntimeInfo((ICLRRuntimeInfo)raw).VersionString == "v4.0.30319"))
            throw new ArgumentException("Target has no loaded Desktop CLR v4.0.30319.");
        Process = _debugger!.DebugActiveProcess(pid, false);
        _nativeProcess = System.Diagnostics.Process.GetProcessById(pid);
        _ = _nativeProcess.Handle;
        Emit("process", new { name = target.ProcessName, systemProcessId = pid, isLocalProcess = true, startMethod = "attach" });
    }
    internal void AttachDomains(CorDebugProcess process)
    {
        foreach (var domain in process.AppDomains)
        {
            domain.Attach();
            foreach (var assembly in domain.Assemblies)
                foreach (var module in assembly.Modules) LoadModule(module);
        }
    }
    internal void LoadModule(CorDebugModule module)
    {
        try { module.EnableJITDebugging(true, false); } catch (Exception error) when (error is COMException) { }
        try { module.JITCompilerFlags = CorDebugJITCompilerFlags.CORDEBUG_JIT_DISABLE_OPTIMIZATION; } catch (Exception error) when (error is COMException) { }
        if (Modules.Any(item => SameModule(item.Module, module))) return;
        var path = module.Name.TrimEnd('\0');
        if (path.StartsWith(@"\\?\", StringComparison.Ordinal)) path = path[4..];
        SymbolProvider? symbols = null;
        if (!string.IsNullOrWhiteSpace(path) && File.Exists(path)) {
            try { symbols = new SymbolProvider(path, SymbolSearchPaths); }
            catch (Exception error) when (error is BadImageFormatException or IOException or ArgumentException or UnauthorizedAccessException) { }
        }
        var isUserModule = symbols?.DocumentPaths.Count > 0 && !IsFrameworkPath(path);
        try { module.SetJMCStatus(isUserModule, 0, null); } catch (COMException) { }
        if (symbols == null) return;
        var loaded = new LoadedModule(module, symbols); Modules.Add(loaded);
        foreach (var breakpoint in Breakpoints) Bind(breakpoint, loaded);
    }
    private static bool IsFrameworkPath(string path)
    {
        var windows = Environment.GetFolderPath(Environment.SpecialFolder.Windows);
        return path.StartsWith(Path.Combine(windows, "Microsoft.NET") + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)
            || path.StartsWith(Path.Combine(windows, "assembly") + Path.DirectorySeparatorChar, StringComparison.OrdinalIgnoreCase)
            || path.Contains("\\GAC_", StringComparison.OrdinalIgnoreCase);
    }
    private bool IsUserFrame(CorDebugFrame? frame)
    {
        try { return frame != null && !IsFrameworkPath(frame.Function.Module.Name) && Symbols(frame.Function.Module)?.DocumentPaths.Count > 0; }
        catch (COMException) { return false; }
    }
    private object SetExceptionBreakpoints(JsonElement args)
    {
        var filters = args.Strings("filters");
        BreakOnAll = filters.Contains("all"); BreakOnUnhandled = filters.Contains("user-unhandled");
        AllExceptionTypeFilters = []; UnhandledExceptionTypeFilters = [];
        var options = args.TryGetProperty("filterOptions", out var list) ? list.EnumerateArray().ToArray() : [];
        foreach (var option in options) {
            var types = (option.Text("condition") ?? "").Split([',', ';'], StringSplitOptions.TrimEntries | StringSplitOptions.RemoveEmptyEntries);
            switch (option.Text("filterId")) {
                case "all": BreakOnAll = true; AllExceptionTypeFilters = types; break;
                case "user-unhandled": BreakOnUnhandled = true; UnhandledExceptionTypeFilters = types; break;
            }
        }
        return new { breakpoints = options.Select(_ => new { verified = true }).ToArray() };
    }
    internal ExceptionInfo InspectException(CorDebugThread thread)
    {
        var typeName = "System.Exception"; var message = "";
        try {
            CorDebugValue value = thread.CurrentException;
            var reference = value.As<CorDebugReferenceValue>();
            if (reference.IsNull) return new(typeName, message, "always");
            var obj = reference.Dereference().As<CorDebugObjectValue>();
            var cls = obj.Class;
            typeName = cls.Module.GetMetaDataInterface<MetaDataImport>().GetTypeDefProps(cls.Token).szTypeDef;
            for (var type = obj.ExactType; type != null; type = type.Base) {
                cls = type.Class;
                if (cls == null) break;
                var metadata = cls.Module.GetMetaDataInterface<MetaDataImport>();
                foreach (var field in metadata.EnumFields(cls.Token)) {
                    if (metadata.GetFieldProps(field).szField != "_message") continue;
                    var text = obj.GetFieldValue(cls.Raw, field).As<CorDebugReferenceValue>();
                    if (!text.IsNull) { var str = text.Dereference().As<CorDebugStringValue>(); message = str.GetString(str.Length + 1); }
                    return new(typeName, message, "always");
                }
            }
        }
        catch (Exception error) when (error is COMException or InvalidCastException) { }
        return new(typeName, message, "always");
    }
    internal bool HandleException(Exception2CorDebugManagedCallbackEventArgs exception)
    {
        var kind = exception.EventType;
        if (kind == CorDebugExceptionCallbackType.DEBUG_EXCEPTION_FIRST_CHANCE)
            _userThrows[exception.Thread.Id] = IsUserFrame(exception.Frame) || IsUserFrame(ManagedFrames(exception.Thread).FirstOrDefault());
        var all = BreakOnAll && kind == CorDebugExceptionCallbackType.DEBUG_EXCEPTION_FIRST_CHANCE;
        var unhandled = BreakOnUnhandled && (kind == CorDebugExceptionCallbackType.DEBUG_EXCEPTION_UNHANDLED ||
            (JustMyCode && kind == CorDebugExceptionCallbackType.DEBUG_EXCEPTION_CATCH_HANDLER_FOUND &&
             _userThrows.GetValueOrDefault(exception.Thread.Id) && !IsUserFrame(exception.Frame)));
        if (!all && !unhandled) return false;
        var info = InspectException(exception.Thread);
        var types = all ? AllExceptionTypeFilters : UnhandledExceptionTypeFilters;
        if (types.Length != 0 && !types.Any(t => t.Equals(info.ExceptionId, StringComparison.OrdinalIgnoreCase) || t.Equals(info.ExceptionId[(info.ExceptionId.LastIndexOf('.') + 1)..], StringComparison.OrdinalIgnoreCase))) return false;
        LastExceptionInfo = info with { BreakMode = all ? "always" : kind == CorDebugExceptionCallbackType.DEBUG_EXCEPTION_UNHANDLED ? "unhandled" : "userUnhandled" };
        Stop(exception.Thread, "exception"); return true;
    }
    internal static bool SameModule(CorDebugModule left, CorDebugModule right) => Equals(left.Raw, right.Raw);
    internal void UnloadModule(CorDebugModule module)
    {
        foreach (var breakpoint in Breakpoints)
        {
            var removed = breakpoint.Bound.Where(bound => SameModule(bound.Module, module)).ToArray();
            foreach (var bound in removed)
            {
                // During unload some proxies still accept deactivation; others are already neutered.
                try { bound.Breakpoint.Activate(false); } catch (COMException) { }
                breakpoint.Bound.Remove(bound);
            }
            if (removed.Length > 0 && breakpoint.Bound.Count == 0)
                Emit("breakpoint", new { reason = "changed", breakpoint = breakpoint.Dap() });
        }
        foreach (var item in Modules.Where(item => SameModule(item.Module, module)).ToArray()) { item.Symbols.Dispose(); Modules.Remove(item); }
    }
    internal SymbolProvider? Symbols(CorDebugModule module) => Modules.FirstOrDefault(item => SameModule(item.Module, module))?.Symbols;
    private object SetBreakpoints(JsonElement args)
    {
        var source = args.GetProperty("source");
        var path = Path.GetFullPath(source.Text("path") ?? throw new ArgumentException("Source path required."));
        return WithStopped(() => {
                foreach (var old in Breakpoints.Where(b => b.Path.Equals(path, StringComparison.OrdinalIgnoreCase)).ToArray())
                { foreach (var bound in old.Bound) { try { bound.Breakpoint.Activate(false); } catch (COMException) { } } Breakpoints.Remove(old); }
                var added = new List<SourceBreakpoint>();
                if (args.TryGetProperty("breakpoints", out var list)) foreach (var item in list.EnumerateArray())
                {
                    var line = item.Number("line"); if (line <= 0) throw new ArgumentException("Breakpoint line must be positive.");
                    var breakpoint = new SourceBreakpoint(++_nextBreakpoint, path, line, item.Text("condition"), item.Text("hitCondition"));
                    Breakpoints.Add(breakpoint); added.Add(breakpoint);
                    foreach (var module in Modules) Bind(breakpoint, module);
                }
                return new { breakpoints = added.Select(b => b.Dap()).ToArray() };
        });
    }
    private void Bind(SourceBreakpoint breakpoint, LoadedModule loaded)
    {
        foreach (var point in loaded.Symbols.FindNearest(breakpoint.Path, breakpoint.Line))
        {
            try {
                var bp = loaded.Module.GetFunctionFromToken(new mdMethodDef(point.MethodToken)).ILCode.CreateBreakpoint((int)point.IlOffset);
                bp.Activate(true); breakpoint.Bound.Add(new(loaded.Module, bp)); breakpoint.Line = point.StartLine;
                Emit("breakpoint", new { reason = "changed", breakpoint = breakpoint.Dap() });
            }
            catch (COMException error) { Output("console", $"Breakpoint binding deferred: {error.Message}\n"); }
        }
    }
    private T WithStopped<T>(Func<T> operation)
    {
        var process = Process;
        var running = process != null && !Paused && process.IsRunning;
        var stopped = false;
        if (running) { process!.Stop(0); stopped = true; }
        try
        {
            lock (Gate)
            {
                if (stopped && _breakpointPending)
                {
                    process!.Continue(false); stopped = false;
                    while (_breakpointPending) Monitor.Wait(Gate);
                }
                return operation();
            }
        }
        finally
        {
            if (stopped)
            {
                try { process!.Continue(false); } catch (COMException) { }
            }
        }
    }
    private CorDebugProcess RequireProcess() => Process ?? throw new InvalidOperationException("No active debug process.");
    private void RequirePaused() { if (!Paused || StoppedThread == null) throw new InvalidOperationException("Pause the target before inspecting values."); RecoverEvaluation(); }
    private CorDebugILFrame Frame(int id)
    {
        RequirePaused();
        if (!_frames.ContainsKey(id) || !_frameLocations.TryGetValue(id, out var location)) throw new ArgumentException("Stack frame expired; request stackTrace again.");
        return ManagedFrames(RequireProcess().GetThread(location.ThreadId)).ElementAtOrDefault(location.Depth) ?? throw new ArgumentException("Stack frame expired; request stackTrace again.");
    }
    private CorDebugILFrame CurrentFrame() { RequirePaused(); return ManagedFrames(StoppedThread!).FirstOrDefault() ?? throw new InvalidOperationException("No managed frame."); }
    private static IEnumerable<CorDebugILFrame> ManagedFrames(CorDebugThread thread) => thread.Chains.Where(chain => chain.IsManaged).SelectMany(chain => chain.Frames).OfType<CorDebugILFrame>();
    private object StackTrace(JsonElement args)
    {
        RequirePaused();
        var thread = RequireProcess().GetThread(args.Number("threadId", StoppedThread!.Id));
        var all = ManagedFrames(thread).ToArray();
        var selected = all.Skip(args.Number("startFrame")).Take(args.Number("levels") > 0 ? args.Number("levels") : int.MaxValue);
        var frames = selected.Select((frame, index) => {
            var id = ++_nextFrame; _frames[id] = frame; _frameLocations[id] = (thread.Id, args.Number("startFrame") + index);
            var token = frame.FunctionToken.Value;
            var symbols = Symbols(frame.Function.Module);
            var point = symbols?.Resolve(token, (uint)frame.IP.pnOffset);
            string name;
            if (symbols != null) name = symbols.GetMethodDisplayName(token);
            else {
                try { var metadata = frame.Function.Module.GetMetaDataInterface<MetaDataImport>(); var method = metadata.GetMethodProps(frame.FunctionToken); name = metadata.GetTypeDefProps(method.pClass).szTypeDef + "." + method.szMethod; }
                catch (COMException) { name = $"{Path.GetFileName(frame.Function.Module.Name)}!0x{token:X8}"; }
            }
            return new { id, name, source = point == null ? null : new { name = Path.GetFileName(point.DocumentPath), path = point.DocumentPath }, line = point?.StartLine ?? 0, column = point?.StartColumn ?? 0, endLine = point?.EndLine ?? 0, endColumn = point?.EndColumn ?? 0 };
        }).ToArray();
        return new { stackFrames = frames, totalFrames = all.Length };
    }
    internal void Stop(CorDebugThread thread, string reason)
    {
        Paused = true; StoppedThread = thread; _variables.Clear(); _frames.Clear(); _frameLocations.Clear();
        if (reason != "exception") LastExceptionInfo = null;
        Emit("stopped", new { reason, threadId = thread.Id, allThreadsStopped = true, description = LastExceptionInfo?.Description, text = LastExceptionInfo?.ExceptionId });
    }
    private void Resume()
    {
        var process = RequireProcess();
        if (!Paused) throw new InvalidOperationException("Target is already running.");
        RecoverEvaluation();
        RestoreDebugStates(true);
        Paused = false; StoppedThread = null; LastExceptionInfo = null; _variables.Clear(); _frames.Clear(); _frameLocations.Clear();
        process.Continue(false);
    }

    internal bool ShouldBreak(BreakpointCorDebugManagedCallbackEventArgs args)
    {
        var bp = Breakpoints.FirstOrDefault(b => b.Bound.Any(bound => Equals(bound.Breakpoint.Raw, args.Breakpoint.Raw)));
        if (bp == null) return true;
        bp.Hits++;
        try
        {
            if (!string.IsNullOrWhiteSpace(bp.HitCondition))
            {
                var condition = bp.HitCondition.Trim();
                if (int.TryParse(condition, out var count)) { if (bp.Hits != count) return false; }
                else if (condition.StartsWith('%') && int.TryParse(condition[1..].Trim(), out count) && count > 0) { if (bp.Hits % count != 0) return false; }
                else {
                    var hit = new InspectedVariable("hits", bp.Hits.ToString(), "int", 0, bp.Hits);
                    if (_evaluator.Evaluate("hits " + condition, [hit], true).Raw is not true) return false;
                }
            }
            if (!string.IsNullOrWhiteSpace(bp.Condition))
            {
                IReadOnlyList<InspectedVariable> Locals()
                {
                    var frame = ManagedFrames(args.Thread).First();
                    return _variables.FrameVariables(frame, Symbols(frame.Function.Module));
                }
                if (_evaluator.Evaluate(bp.Condition, Locals, true).Raw is not true) return false;
            }
            return true;
        }
        catch (Exception error) { Output("stderr", $"Breakpoint condition error: {error.Message}\n"); return true; }
        finally { _variables.Clear(); }
    }
    private void StartStep(string command)
    {
        var frame = CurrentFrame();
        var point = Symbols(frame.Function.Module)?.Resolve(frame.FunctionToken.Value, (uint)frame.IP.pnOffset);
        _stepOrigin = point == null ? null : (point.MethodToken, point.StartLine, point.DocumentPath);
        _stepAttempts = 0; _stepIn = command == "stepIn";
        _stepper?.Deactivate(); _stepper = frame.CreateStepper();
        if (JustMyCode) { try { _stepper.SetJMC(true); } catch (COMException) { } }
        if (command == "stepOut") { _stepOrigin = null; _stepper.StepOut(); }
        else StepRange(frame);
        Resume();
    }
    private void StepRange(CorDebugILFrame frame)
    {
        var ranges = Symbols(frame.Function.Module)?.GetStepRanges(frame.FunctionToken.Value, (uint)frame.IP.pnOffset) ?? [];
        _stepper!.SetRangeIL(true);
        if (JustMyCode) { try { _stepper.SetJMC(true); } catch (COMException) { } }
        _stepper.SetUnmappedStopMask(CorDebugUnmappedStop.STOP_NONE);
        if (ranges.Length == 0) _stepper.Step(_stepIn);
        else _stepper.StepRange(_stepIn, ranges.Select(r => new COR_DEBUG_STEP_RANGE { startOffset = (int)r.Start, endOffset = (int)r.End }).ToArray(), ranges.Length);
    }
    internal bool RepeatStep(CorDebugThread thread)
    {
        if (_stepOrigin == null || ++_stepAttempts > 128) return false;
        var frame = ManagedFrames(thread).FirstOrDefault();
        if (frame == null) return false;
        var symbols = Symbols(frame.Function.Module);
        var token = frame.FunctionToken.Value;
        var raw = symbols?.GetSequencePointsForMethod(token).LastOrDefault(p => p.IlOffset <= (uint)frame.IP.pnOffset);
        var origin = _stepOrigin.Value;
        if (raw == null || raw.StartLine == 0xFEEFEE || (raw.MethodToken == origin.Token && raw.StartLine == origin.Line && raw.DocumentPath == origin.Path))
        { _stepper = frame.CreateStepper(); StepRange(frame); return true; }
        return false;
    }
    internal void Exited(CorDebugProcess process)
    {
        if (_exited) return; _exited = true;
        var exitCode = 0;
        try { if (_nativeProcess != null) exitCode = _nativeProcess.ExitCode; } catch (Exception error) when (error is InvalidOperationException or ArgumentException or System.ComponentModel.Win32Exception) { }
        Emit("exited", new { exitCode }); Emit("terminated"); _job?.Dispose();
    }
    private void Shutdown(bool terminate)
    {
        _browser?.Finish(stopped: true);
        var process = Process;
        if (process != null && !_exited)
        {
            if (_isAttach && !terminate)
            {
                if (!Paused) process.Stop(0);
                lock (Gate) {
                    RecoverEvaluation();
                    RestoreDebugStates(true);
                    foreach (var breakpoint in Breakpoints) foreach (var bp in breakpoint.Bound)
                        try { bp.Breakpoint.Activate(false); } catch (COMException) { }
                    try { _stepper?.Deactivate(); } catch (COMException) { }
                    process.Detach();
                }
            }
            else { try { process.Stop(0); process.Terminate(0); } catch (COMException) { } _job?.Dispose(); }
        }
        _job?.Dispose();
        if (_debugger != null) { try { _debugger.Terminate(); } catch (COMException) { } _debugger = null; }
        Process = null;
    }
    public void Dispose()
    {
        if (_disposed) return; _disposed = true;
        try { Shutdown(false); }
        finally { _job?.Dispose(); _nativeLaunch?.Dispose(); _nativeProcess?.Dispose(); foreach (var module in Modules) module.Symbols.Dispose(); Modules.Clear(); }
    }
}
