using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Plugins;

/// <summary>The hook points as an extension meets them: before/replace/after order, a before's skip, one replace per
/// point, an owner's callbacks revoked whole, and registration closing for good. Oracle: ADR-0066's rules, written out
/// here as the call orders they imply.</summary>
internal static unsafe class HookPointsSelfCheck
{
    /// <summary>What the stand-in callbacks saw, in order.</summary>
    private sealed class TraceState
    {
        public readonly StringBuilder Calls = new();
        public int SkipFrom = -1;
    }

    private static readonly TraceState _t = new();

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "HookPoints.SelfCheck");
        if (!HookPoints.ResetForSelfCheck())
        {
            log.Info("HookPoints.SelfCheck SKIPPED: the live frame points are wired");
            return true;
        }
        try
        {
            Order(check);
            Revoke(check);
            Closing(check, log);
        }
        finally { HookPoints.ResetForSelfCheck(); }
        log.Info(check.Ok ? "HookPoints.SelfCheck: passed" : "HookPoints.SelfCheck: FAILED");
        return check.Ok;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Cb(void* user, void* ctx)
    {
        int id = (int)(nint)user;
        _t.Calls.Append(id).Append(',');
        if (ctx != null) (*(int*)ctx)++;
        return id == _t.SkipFrom ? HookPoints.VerdictSkip : 0;
    }

    private static void Order(Checker check)
    {
        delegate* unmanaged[Cdecl]<void*, void*, int> cb = &Cb;
        int p = HookPoints.Declare("selfcheck.point");
        check.Expect(p >= HookPoints.Builtins.Length && HookPoints.Declare("selfcheck.point") == -1, "a point declares once, after the built-ins");
        check.Expect(!HookPoints.Hooked(p) && HookPoints.ExtensionFires(p) && !HookPoints.ExtensionFires(HookPoints.FrameStart),
                     "a fresh point holds nothing, and only a declared one is the extension's to fire");
        HookPoints.On(p, HookPoints.PhaseBefore, cb, (void*)1, 1);
        HookPoints.On(p, HookPoints.PhaseBefore, cb, (void*)2, 1);
        HookPoints.On(p, HookPoints.PhaseAfter, cb, (void*)3, 1);
        check.Expect(HookPoints.On(p, HookPoints.PhaseReplace, cb, (void*)4, 1) == 0
                     && HookPoints.On(p, HookPoints.PhaseReplace, cb, (void*)5, 2) == HookPoints.RefusedReplaceTaken, "one replace per point, first come");
        check.Expect(HookPoints.On(p, 9, cb, null, 1) == HookPoints.RefusedPhase
                     && HookPoints.On(HookPoints.MaxPoints - 1, 0, cb, null, 1) == HookPoints.RefusedPoint,
                     "a bad phase or an undeclared point is refused");
        int ctx = 0;
        _t.Calls.Clear();
        bool skip = HookPoints.Before(p, &ctx);
        HookPoints.After(p, &ctx);
        check.Expect(skip && _t.Calls.ToString() == "1,2,4,3," && ctx == 4,
                     $"befores in order, then the replace (the work skipped), then the afters ({_t.Calls}, ctx {ctx})");
        _t.SkipFrom = 1;
        _t.Calls.Clear();
        skip = HookPoints.Before(p, null);
        check.Expect(skip && _t.Calls.ToString() == "1,", $"a before's skip stops the rest and the replace ({_t.Calls})");
        _t.SkipFrom = -1;
        HookPoints.ResetForSelfCheck();
    }

    private static void Revoke(Checker check)
    {
        delegate* unmanaged[Cdecl]<void*, void*, int> cb = &Cb;
        int p = HookPoints.Declare("selfcheck.revoke");
        HookPoints.On(p, HookPoints.PhaseBefore, cb, (void*)1, 1);
        HookPoints.On(p, HookPoints.PhaseBefore, cb, (void*)2, 2);
        HookPoints.On(p, HookPoints.PhaseBefore, cb, (void*)3, 1);
        HookPoints.On(p, HookPoints.PhaseAfter, cb, (void*)4, 2);
        HookPoints.On(p, HookPoints.PhaseReplace, cb, (void*)5, 2);
        HookPoints.On(HookPoints.FrameStart, HookPoints.PhaseAfter, cb, (void*)6, 2);
        int gone = HookPoints.Revoke(2);
        _t.Calls.Clear();
        bool skip = HookPoints.Before(p, null);
        HookPoints.After(p, null);
        check.Expect(gone == 4 && !skip && _t.Calls.ToString() == "1,3," && !HookPoints.Hooked(HookPoints.FrameStart),
                     $"a failed start's callbacks go whole, every point and phase, and the others keep their order ({gone} gone, {_t.Calls})");
        check.Expect(HookPoints.On(p, HookPoints.PhaseReplace, cb, (void*)7, 3) == 0, "a revoked replace frees the point for another");
        HookPoints.ResetForSelfCheck();
    }

    private static void Closing(Checker check, ExtenderLog log)
    {
        delegate* unmanaged[Cdecl]<void*, void*, int> cb = &Cb;
        int p = HookPoints.Declare("selfcheck.closing");
        HookPoints.On(p, HookPoints.PhaseAfter, cb, (void*)1, 1);
        // nothing hooks a frame point, so closing wires nothing to the frame walk and the reset below still runs
        HookPoints.Close(log);
        check.Expect(HookPoints.Closed && HookPoints.On(p, HookPoints.PhaseAfter, cb, null, 1) == HookPoints.RefusedClosed
                     && HookPoints.Declare("selfcheck.late") == -1 && HookPoints.Revoke(1) == 0,
                     "nothing registers, declares or revokes once registration closes");
        check.Expect(HookPoints.ResetForSelfCheck(), "closing with no frame point hooked wires nothing to the frame walk");
    }
}
