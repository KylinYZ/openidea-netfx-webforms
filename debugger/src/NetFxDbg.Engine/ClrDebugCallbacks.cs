using ClrDebug;

namespace NetFxDbg.Engine;

public sealed class ClrDebugCallbacks
{
    public CorDebugManagedCallback Handler { get; } = new();
    public ClrDebugCallbacks(ClrDebugSession session)
    {
        Handler.OnAnyEvent += (_, args) => {
            args.Continue = false;
            var resume = true;
            try
            {
                lock (session.Gate)
                {
                    switch (args)
                    {
                        case CreateProcessCorDebugManagedCallbackEventArgs created:
                            session.Process = created.Process;
                            if (!session.Configured) { session.Paused = true; resume = false; }
                            break;
                        case CreateAppDomainCorDebugManagedCallbackEventArgs created:
                            created.AppDomain.Attach();
                            foreach (var assembly in created.AppDomain.Assemblies)
                                foreach (var module in assembly.Modules) session.LoadModule(module);
                            break;
                        case LoadModuleCorDebugManagedCallbackEventArgs loaded: session.LoadModule(loaded.Module); break;
                        case UnloadModuleCorDebugManagedCallbackEventArgs unloaded: session.UnloadModule(unloaded.Module); break;
                        case BreakpointCorDebugManagedCallbackEventArgs hit:
                            if (!session.IsEvaluating) { session.HandleBreakpoint(hit); resume = false; }
                            break;
                        case StepCompleteCorDebugManagedCallbackEventArgs step:
                            if (!session.RepeatStep(step.Thread)) { session.Stop(step.Thread, "step"); resume = false; }
                            break;
                        case BreakCorDebugManagedCallbackEventArgs stopped:
                            session.Stop(stopped.Thread, "pause"); resume = false; break;
                        case EvalCompleteCorDebugManagedCallbackEventArgs completed:
                            session.CompleteEvaluation(completed.Eval, false); resume = false; break;
                        case EvalExceptionCorDebugManagedCallbackEventArgs failed:
                            session.CompleteEvaluation(failed.Eval, true); resume = false; break;
                        case Exception2CorDebugManagedCallbackEventArgs exception:
                            if (!session.IsEvaluating && session.HandleException(exception)) resume = false;
                            break;
                        case ExceptionCorDebugManagedCallbackEventArgs:
                            // Desktop CLR v4 reports Exception2; legacy notifications must not stop twice.
                            break;
                        case ExitProcessCorDebugManagedCallbackEventArgs exited:
                            session.Exited(exited.Process); resume = false; break;
                        case DebuggerErrorCorDebugManagedCallbackEventArgs:
                            session.Output("stderr", "CLR debugger reported an error.\n"); break;
                    }
                }
            }
            catch (Exception error) { session.Output("stderr", $"CLR callback {args.Kind}: {error.Message}\n"); }
            finally
            {
                if (resume) { try { args.Controller.Continue(false); } catch (System.Runtime.InteropServices.COMException) { } }
            }
        };
    }
}
