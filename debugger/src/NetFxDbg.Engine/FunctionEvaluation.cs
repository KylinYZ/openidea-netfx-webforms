using System.Diagnostics;
using System.Runtime.InteropServices;
using ClrDebug;

namespace NetFxDbg.Engine;

public sealed partial class ClrDebugSession
{
    private sealed class EvaluationState(CorDebugEval evaluation)
    {
        public CorDebugEval Eval = evaluation;
        public bool Done, Failed, TimedOut, RecoveryStop;
    }
    private EvaluationState? _activeEvaluation;
    private readonly List<(CorDebugThread Thread, CorDebugThreadState State)> _savedThreadStates = [];
    private bool _breakpointPending;
    internal bool IsEvaluating => _activeEvaluation is { Done: false };

    internal void HandleBreakpoint(BreakpointCorDebugManagedCallbackEventArgs args)
    {
        _breakpointPending = true;
        ThreadPool.QueueUserWorkItem(_ =>
        {
            lock (Gate)
            {
                try
                {
                    Paused = true; StoppedThread = args.Thread;
                    if (ShouldBreak(args)) Stop(args.Thread, "breakpoint");
                    else Resume();
                }
                catch (Exception error) { Output("stderr", $"Breakpoint evaluation failed: {error.Message}\n"); Stop(args.Thread, "breakpoint"); }
                finally { _breakpointPending = false; Monitor.PulseAll(Gate); }
            }
        });
    }

    internal void CompleteEvaluation(CorDebugEval evaluation, bool failed)
    {
        if (_activeEvaluation == null || !Equals(_activeEvaluation.Eval.Raw, evaluation.Raw)) return;
        _activeEvaluation.Failed = failed;
        _activeEvaluation.Done = true;
        if (_activeEvaluation.RecoveryStop)
        {
            RequireProcess().Continue(false);
            _activeEvaluation.RecoveryStop = false;
        }
        if (_activeEvaluation.TimedOut) Output("console", "Timed-out function evaluation has finished aborting. The target remains paused.\n");
        if (_activeEvaluation.TimedOut) RestoreDebugStates(false);
        Monitor.PulseAll(Gate);
    }

    private InspectedVariable InvokeFunction(InspectedVariable receiver, string methodName, IReadOnlyList<InspectedVariable> arguments)
    {
        RequirePaused();
        RecoverEvaluation();
        RestoreDebugStates(true);
        var thread = StoppedThread!;
        if ((thread.UserState & (CorDebugUserState.USER_UNSAFE_POINT | CorDebugUserState.USER_UNSTARTED)) != 0 || !ManagedFrames(thread).Any())
            throw new InvalidOperationException("Function evaluation requires a safe managed stop point.");
        if (receiver.Target == null) throw new ArgumentException("A managed object receiver is required.");
        var obj = VariableInspector.Unwrap(receiver.Target).As<CorDebugObjectValue>();
        var selected = FindMethod(obj, methodName, arguments);
        var timer = Stopwatch.StartNew();
        var held = new List<CorDebugHandleValue>();
        CorDebugValue result;
        CorDebugValue Hold(CorDebugValue value)
        {
            while (value.Raw is ICorDebugReferenceValue) value = value.As<CorDebugReferenceValue>().Dereference();
            if (value.Raw is not ICorDebugHeapValue) return value;
            var handle = value.As<CorDebugHeapValue>().CreateHandle(CorDebugHandleType.HANDLE_STRONG);
            held.Add(handle); return handle;
        }
        try
        {
            var target = Hold(receiver.Target);
            foreach (var other in RequireProcess().Threads.Where(other => other.Id != thread.Id))
            {
                _savedThreadStates.Add((other, other.DebugState));
                try { other.DebugState = CorDebugThreadState.THREAD_SUSPEND; }
                catch (COMException error) when (error.HResult == unchecked((int)HRESULT.CORDBG_E_BAD_THREAD_STATE))
                {
                    _savedThreadStates.RemoveAt(_savedThreadStates.Count - 1);
                }
            }
            var values = new List<CorDebugValue> { target };
            foreach (var argument in arguments)
            {
                if (argument.Raw is string text) values.Add(Hold(RunEvaluation(thread, evaluation => evaluation.NewString(text), timer)));
                else if (argument.Target != null) values.Add(argument.Target);
                else
                {
                    var evaluation = thread.CreateEval();
                    var value = evaluation.CreateValue(argument.type == "null" ? CorElementType.Class : argument.Raw is bool ? CorElementType.Boolean : CorElementType.I4, null);
                    if (argument.type != "null")
                    {
                        var buffer = Marshal.AllocHGlobal(8);
                        try { Marshal.WriteInt64(buffer, Convert.ToInt32(argument.Raw, System.Globalization.CultureInfo.InvariantCulture)); value.As<CorDebugGenericValue>().SetValue(buffer); }
                        finally { Marshal.FreeHGlobal(buffer); }
                    }
                    values.Add(value);
                }
            }
            result = RunEvaluation(thread, evaluation => evaluation.CallParameterizedFunction(selected.Function.Raw,
                selected.TypeArguments.Length, selected.TypeArguments.Select(type => type.Raw).ToArray(), values.Count, values.Select(value => value.Raw).ToArray()), timer);
        }
        finally
        {
            foreach (var handle in held) { try { handle.Dispose(); } catch (COMException) { } }
            RestoreDebugStates(false);
            _variables.Clear();
            if (_supportsInvalidatedEvent) Emit("invalidated", new { areas = new[] { "variables" } });
        }
        return _variables.Inspect(methodName, result);
    }

    private static (CorDebugFunction Function, CorDebugType[] TypeArguments) FindMethod(CorDebugObjectValue obj, string name, IReadOnlyList<InspectedVariable> arguments)
    {
        for (var type = obj.ExactType; type != null; type = type.Base)
        {
            var cls = type.Class;
            if (cls == null) continue;
            var metadata = cls.Module.GetMetaDataInterface<MetaDataImport>();
            foreach (var method in metadata.EnumMethodsWithName(cls.Token, name))
            {
                var props = metadata.GetMethodProps(method);
                if ((props.pdwAttr & CorMethodAttr.mdStatic) != 0) continue;
                var signature = new byte[props.pcbSigBlob]; Marshal.Copy(props.ppvSigBlob, signature, 0, signature.Length);
                if (signature.Length < 3 || (signature[0] & 0x10) != 0 || signature[1] != arguments.Count) continue;
                if (arguments.Count == 1 && signature.Length >= 4)
                {
                    var parameter = (CorElementType)signature[3];
                    if (arguments[0].Raw is string && parameter is not (CorElementType.String or CorElementType.Object or CorElementType.Var)) continue;
                    if (arguments[0].Raw is int && parameter is not (CorElementType.I4 or CorElementType.Object or CorElementType.Var)) continue;
                }
                return (cls.Module.GetFunctionFromToken(method), type.TypeParameters);
            }
            if (name == "get_Item")
            {
                foreach (var property in metadata.EnumProperties(cls.Token))
                {
                    var props = metadata.GetPropertyProps(property);
                    if (props.pmdGetter.Value == 0) continue;
                    var getter = metadata.GetMethodProps(props.pmdGetter);
                    if ((getter.pdwAttr & CorMethodAttr.mdStatic) != 0) continue;
                    var signature = new byte[getter.pcbSigBlob]; Marshal.Copy(getter.ppvSigBlob, signature, 0, signature.Length);
                    if (signature.Length < 3 || (signature[0] & 0x10) != 0 || signature[1] != arguments.Count) continue;
                    return (cls.Module.GetFunctionFromToken(props.pmdGetter), type.TypeParameters);
                }
            }
        }
        throw new ArgumentException($"Method unavailable: {name}");
    }

    private CorDebugValue RunEvaluation(CorDebugThread thread, Action<CorDebugEval> start, Stopwatch timer)
    {
        var process = RequireProcess();
        var state = new EvaluationState(thread.CreateEval());
        _activeEvaluation = state;
        var continued = false;
        try
        {
            if (timer.ElapsedMilliseconds >= 2000) throw new TimeoutException("Function evaluation exceeded its 2000ms execution budget.");
            start(state.Eval);
            process.Continue(false); continued = true;
            while (!state.Done && timer.ElapsedMilliseconds < 2000) Monitor.Wait(Gate, Math.Max(1, 2000 - (int)timer.ElapsedMilliseconds));
            if (!state.Done)
            {
                state.TimedOut = true;
                process.Stop(0);
                try { state.Eval.Abort(); }
                catch (COMException error) { Output("stderr", $"Function-evaluation Abort failed: {error.Message}\n"); }
                finally { process.Continue(false); }
                var abortTimer = Stopwatch.StartNew();
                while (!state.Done && abortTimer.ElapsedMilliseconds < 100) Monitor.Wait(Gate, 10);
                if (!state.Done)
                {
                    process.Stop(0);
                    try { state.Eval.RudeAbort(); }
                    catch (COMException error) { Output("stderr", $"Function-evaluation RudeAbort failed: {error.Message}\n"); }
                    finally { process.Continue(false); }
                    while (!state.Done && abortTimer.ElapsedMilliseconds < 200) Monitor.Wait(Gate, 10);
                }
                if (!state.Done) { process.Stop(0); state.RecoveryStop = true; }
                throw new TimeoutException(state.Done
                    ? "Function evaluation exceeded 2000ms and was aborted. The target remains paused."
                    : "Function evaluation exceeded 2000ms. Abort is pending at a native or unsafe point. The target remains paused; continue or evaluate retries abort recovery.");
            }
            if (state.Failed) throw new InvalidOperationException("The evaluated member threw an exception.");
            return state.Eval.Result;
        }
        finally
        {
            if (state.Done || !continued) _activeEvaluation = null;
        }
    }

    private void RecoverEvaluation()
    {
        var state = _activeEvaluation;
        if (state == null || state.Done) { _activeEvaluation = null; return; }
        if (state.RecoveryStop) { RequireProcess().Continue(false); state.RecoveryStop = false; }
        var timer = Stopwatch.StartNew();
        while (!state.Done && timer.ElapsedMilliseconds < 2000) Monitor.Wait(Gate, 20);
        if (!state.Done)
        {
            RequireProcess().Stop(0); state.RecoveryStop = true;
            throw new InvalidOperationException("Function-evaluation abort is still pending at a native or unsafe point. Target is paused. Retry continue or disconnect when the native call returns.");
        }
        _activeEvaluation = null;
    }

    private void RestoreDebugStates(bool requireRestored)
    {
        for (var index = _savedThreadStates.Count - 1; index >= 0; index--)
        {
            var state = _savedThreadStates[index];
            try { state.Thread.DebugState = state.State; _savedThreadStates.RemoveAt(index); }
            catch (COMException error) when (error.HResult == unchecked((int)HRESULT.CORDBG_E_BAD_THREAD_STATE))
            {
                _savedThreadStates.RemoveAt(index);
            }
            catch (COMException error)
            {
                if (_exited) { _savedThreadStates.RemoveAt(index); continue; }
                Output("stderr", $"Thread debug-state restoration is pending: {error.Message}\n");
            }
        }
        if (requireRestored && _savedThreadStates.Count != 0)
            throw new InvalidOperationException("Thread debug-state restoration is pending. The target remains paused; retry continue or disconnect.");
    }
}
