using System.Reflection;
using System.Runtime.InteropServices;
using ClrDebug;
using NetFxDbg.Core;
using NetFxDbg.Engine;
using Xunit;

namespace NetFxDbg.Tests;

public sealed class ThreadStateRecoveryTests
{
    [Fact]
    public void TerminalVmThreadIsRemovedEvenBeforeExitThreadCallback()
    {
        using var output = new MemoryStream();
        using var session = new ClrDebugSession(new DapTransport(new MemoryStream(), output));
        var terminal = DispatchProxy.Create<ICorDebugThread, ThreadProxy>();
        var proxy = (ThreadProxy)(object)terminal;
        proxy.Result = HRESULT.CORDBG_E_BAD_THREAD_STATE;
        var saved = SavedStates(session);
        saved.Add((new CorDebugThread(terminal), CorDebugThreadState.THREAD_RUN));

        Restore(session, true);
        Restore(session, true);

        Assert.Empty(saved);
        Assert.Equal(1, proxy.SetCalls);
        Assert.Equal(0, proxy.UserStateCalls);
    }

    [Fact]
    public void LiveThreadFailureRemainsPendingAndBlocksUntilRestored()
    {
        using var output = new MemoryStream();
        using var session = new ClrDebugSession(new DapTransport(new MemoryStream(), output));
        var live = DispatchProxy.Create<ICorDebugThread, ThreadProxy>();
        var proxy = (ThreadProxy)(object)live;
        proxy.Result = HRESULT.E_FAIL;
        var saved = SavedStates(session);
        saved.Add((new CorDebugThread(live), CorDebugThreadState.THREAD_RUN));

        Restore(session, false);
        Assert.Single(saved);
        var error = Assert.Throws<TargetInvocationException>(() => Restore(session, true));
        Assert.IsType<InvalidOperationException>(error.InnerException);
        Assert.Contains("restoration is pending", error.InnerException!.Message);
        Assert.Single(saved);
        Assert.Equal(2, proxy.SetCalls);

        proxy.Result = HRESULT.S_OK;
        Restore(session, true);
        Assert.Empty(saved);
        Assert.Equal(3, proxy.SetCalls);
        Assert.Equal(CorDebugThreadState.THREAD_RUN, proxy.LastState);
    }

    [Fact]
    public void TerminalThreadDoesNotPreventRestoringOtherLiveThreads()
    {
        using var output = new MemoryStream();
        using var session = new ClrDebugSession(new DapTransport(new MemoryStream(), output));
        var live = DispatchProxy.Create<ICorDebugThread, ThreadProxy>();
        var terminal = DispatchProxy.Create<ICorDebugThread, ThreadProxy>();
        ((ThreadProxy)(object)terminal).Result = HRESULT.CORDBG_E_BAD_THREAD_STATE;
        var saved = SavedStates(session);
        saved.Add((new CorDebugThread(live), CorDebugThreadState.THREAD_RUN));
        saved.Add((new CorDebugThread(terminal), CorDebugThreadState.THREAD_RUN));

        Restore(session, true);

        Assert.Empty(saved);
        Assert.Equal(1, ((ThreadProxy)(object)live).SetCalls);
        Assert.Equal(1, ((ThreadProxy)(object)terminal).SetCalls);
    }

    private static List<(CorDebugThread Thread, CorDebugThreadState State)> SavedStates(ClrDebugSession session) =>
        (List<(CorDebugThread Thread, CorDebugThreadState State)>)typeof(ClrDebugSession)
            .GetField("_savedThreadStates", BindingFlags.Instance | BindingFlags.NonPublic)!.GetValue(session)!;

    private static void Restore(ClrDebugSession session, bool required) => typeof(ClrDebugSession)
        .GetMethod("RestoreDebugStates", BindingFlags.Instance | BindingFlags.NonPublic)!.Invoke(session, [required]);

    public class ThreadProxy : DispatchProxy
    {
        public HRESULT Result = HRESULT.S_OK;
        public int SetCalls, UserStateCalls;
        public CorDebugThreadState LastState;

        protected override object? Invoke(MethodInfo? targetMethod, object?[]? args)
        {
            if (targetMethod!.Name == nameof(ICorDebugThread.SetDebugState))
            {
                SetCalls++;
                LastState = (CorDebugThreadState)args![0]!;
                return Result;
            }
            if (targetMethod.Name == nameof(ICorDebugThread.GetUserState))
            {
                UserStateCalls++;
                args![0] = CorDebugUserState.USER_UNSAFE_POINT;
                return HRESULT.S_OK;
            }
            throw new NotSupportedException(targetMethod.Name);
        }
    }
}
