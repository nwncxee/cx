using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Services.Plugins.Host;

/// <summary>cx.highlight as a plugin meets it: its frame point wrapping the stock choice, and submit / submit_outline
/// staging through the table's own function pointers, with their caps. Oracle: sdk/services/cx_highlight.h.</summary>
internal static unsafe class HighlightHostSelfCheck
{
    /// <summary>What the stand-in callbacks did.</summary>
    private sealed class ProbeState
    {
        public CxHighlightTable* Table;
        public int Triggers = -1, Submit = 99, Custom = 99, Short = 99, Staged = -1;
    }

    private static readonly ProbeState _p = new();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Replace(void* user, void* ctx)
    {
        CxHighlightTable* t = _p.Table;
        _p.Triggers = ((HighlightHost.FrameCtx*)ctx)->Triggers;
        _p.Submit = t->Submit(0, 0f, 1f, 0f, 0.5f, 2f);
        float* sq = stackalloc float[] { 10, 10, 0, 12, 10, 0, 12, 12, 0, 10, 12, 0 };
        _p.Custom = t->SubmitOutline(sq, 4, 1f, 0f, 0f, 0.5f, 1f);
        _p.Short = t->SubmitOutline(sq, 2, 1f, 0f, 0f, 0.5f, 1f);
        _p.Staged = t->Staged();
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Flood(void* user, void* ctx)
    {
        float* tri = stackalloc float[] { 0, 0, 0, 1, 0, 0, 0, 1, 0 };
        int last = 0;
        for (int i = 0; i <= TriggerHighlight.MaxTriggers; i++) last = _p.Table->SubmitOutline(tri, 3, 1f, 1f, 1f, 1f, 1f);
        _p.Custom = last;
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Skip(void* user, void* ctx) => HookPoints.VerdictSkip;

    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "HighlightHost.SelfCheck");
        if (DbTriggers.Count != 0)
        {
            log.Info("HighlightHost.SelfCheck: skipped -- prisms are live");
            return true;
        }
        var svc = new HighlightHost();
        HookPoints.ResetForSelfCheck();
        try
        {
            svc.Prepare(null!, log);
            int point = HighlightHost.Frame;
            CxHighlightTable* t = _p.Table = (CxHighlightTable*)svc.Table("selfcheck");
            check.Expect(point >= 0 && t->Version == 1 && t->Size == (uint)sizeof(CxHighlightTable)
                         && sizeof(CxHighlightTable) == 8 + 6 * sizeof(nint), "cx.highlight says its version and size, six members");
            check.Expect(sizeof(CxHighlightInfo) == 4 * 13, $"CxHighlightTrigger is thirteen 4-byte fields ({sizeof(CxHighlightInfo)})");
            DbTriggers.AddForCheck([new Vector3(0, 0, 0), new Vector3(2, 0, 0), new Vector3(2, 2, 0)], default, 0x5555);
            DbTriggers.Entry e = DbTriggers.At(0);
            e.Outline = [new Vector3(0, 0, 1), new Vector3(2, 0, 1), new Vector3(2, 2, 1)];
            e.Highlighted = true; e.Half = true; e.Height = 1f; e.Colour = new Vector4(1f, 1f, 1f, 0.5f);
            float* xyz = stackalloc float[9];
            check.Expect(t->Count() == 1 && t->Outline(0, xyz, 2) == 3 && xyz[3] == 2f && xyz[5] == 1f && t->Outline(1, xyz, 3) == -1,
                         "count and outline read the prism's copy, cut at the cap");

            // Nothing on the point: the stock choice lights the hovered prism.
            long enrolled = TriggerHighlight.Enrolled;
            TriggerHighlight.Enroll();
            check.Expect(TriggerHighlight.Enrolled == enrolled + 1 && TriggerHighlight.Staged == 1, "with no plugin the hovered prism lights");

            // A replace stages its own: the prism's outline, an outline of its own, and refuses a two-point one.
            delegate* unmanaged[Cdecl]<void*, void*, int> replace = &Replace;
            check.Expect(HookPoints.On(point, HookPoints.PhaseReplace, replace, null) == 0, "a replace registers on cx.highlight.frame");
            e.Colour.W = 0f;
            TriggerHighlight.Enroll();
            check.Expect(_p.Triggers == 1 && _p.Submit == 0 && _p.Custom == 0 && _p.Short == -3 && _p.Staged == 2
                         && TriggerHighlight.Staged == 2 && TriggerHighlight.Enrolled == enrolled + 2,
                         $"the replace staged an unhovered prism and its own outline (triggers {_p.Triggers}, submit {_p.Submit}, "
                         + $"custom {_p.Custom}, short {_p.Short}, staged {_p.Staged})");
            check.Expect(t->Submit(0, 1f, 1f, 1f, 1f, 1f) == -1, "submit outside the point is refused");

            // A before that skips stages nothing, the stock choice included.
            HookPoints.ResetForSelfCheck();
            delegate* unmanaged[Cdecl]<void*, void*, int> skip = &Skip;
            HookPoints.On(point, HookPoints.PhaseBefore, skip, null);
            e.Colour.W = 0.5f;
            TriggerHighlight.Enroll();
            check.Expect(TriggerHighlight.Staged == 0 && TriggerHighlight.Enrolled == enrolled + 2, "a skipping before stages nothing");

            // An after adds to the stock choice, up to the cap.
            HookPoints.ResetForSelfCheck();
            delegate* unmanaged[Cdecl]<void*, void*, int> flood = &Flood;
            HookPoints.On(point, HookPoints.PhaseAfter, flood, null);
            TriggerHighlight.Enroll();
            check.Expect(TriggerHighlight.Staged == TriggerHighlight.MaxTriggers && _p.Custom == -2,
                         $"an after fills past the stock choice to the cap, then is refused ({TriggerHighlight.Staged}, {_p.Custom})");
        }
        finally
        {
            HookPoints.ResetForSelfCheck();
            DbTriggers.ClearForCheck();
            TriggerHighlight.Enroll();
        }
        log.Info(check.Ok ? "HighlightHost.SelfCheck: passed" : "HighlightHost.SelfCheck: FAILED");
        return check.Ok;
    }
}
