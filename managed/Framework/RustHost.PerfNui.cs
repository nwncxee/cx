using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustNuiSolverStatus
{
    public byte Off;
    public long Calls;
    public long Visited;
    public long Total;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKiwiCallbacks
{
    public nuint AddCn, RemCn, AddEdit, RemEdit, Suggest, PostCheck;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNuiFastSolverStatus
{
    public byte Active;
    public byte Broken;
    public ulong Constraints;
    public ulong FoldedPins;
    public ulong FoldedConsts;
    public ulong DedupedEqs;
    public ulong Suggests;
    public ulong Fallbacks;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustResSourcesSnap
{
    public long Tex0, Tex1, Tex2, Tex3, Tex4, Tex5;
    public long Rest0, Rest1, Rest2, Rest3, Rest4, Rest5;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustModelZonesSnap
{
    public long Calls, Hits, Misses, Binary, Ascii, Tile, Super, Other, Read, Parse, AsciiParse, Tex, Deep;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneWalkDecision
{
    public byte SkipBsp;
    public byte SkipBuckets;
    public byte Cadence;
}

public static unsafe partial class RustHost
{
    // ---- NuiSolver ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_solver_init(nint hooks, nint frames, nuint noticeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_solver_mark_broken();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_solver_is_broken();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_solver_before_optimize_ptr();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_solver_status(RustNuiSolverStatus* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_fast_solver_callbacks(RustKiwiCallbacks* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_fast_solver_init(
        nint hooks, nint frames, nuint noticeCb, nuint* thunks, nuint* outOrigs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_fast_solver_status(RustNuiFastSolverStatus* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_solver_sc_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_solver_sc_free(nuint ctx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_solver_sc_rebuild(nuint ctx, nint begin, nint end);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_solver_sc_collect(
        nuint ctx, ulong sym, nint begin, int count, ulong art, int* outCand, int outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_solver_sc_clear_sym(nuint ctx, ulong sym);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_solver_sc_add(nuint ctx, ulong sym, ulong key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_solver_sc_covered(nuint ctx, ulong sym, nint begin, int count, int k);

    internal static bool NuiSolverInit(HookService hooks, nuint noticeCb)
        => cxrs_nui_solver_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noticeCb) != 0;

    internal static void NuiSolverMarkBroken() => cxrs_nui_solver_mark_broken();
    internal static bool NuiSolverBroken => cxrs_nui_solver_is_broken() != 0;
    internal static nuint NuiSolverBeforeOptimizePtr() => cxrs_nui_solver_before_optimize_ptr();

    internal static RustNuiSolverStatus NuiSolverStatus()
    {
        RustNuiSolverStatus s = default;
        cxrs_nui_solver_status(&s);
        return s;
    }

    internal static RustKiwiCallbacks NuiFastSolverCallbacks()
    {
        RustKiwiCallbacks c = default;
        cxrs_nui_fast_solver_callbacks(&c);
        return c;
    }

    internal static bool NuiFastSolverInit(HookService hooks, nuint noticeCb, nuint* thunks, nuint* outOrigs)
        => cxrs_nui_fast_solver_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noticeCb, thunks, outOrigs) != 0;

    internal static RustNuiFastSolverStatus NuiFastSolverStatus()
    {
        RustNuiFastSolverStatus s = default;
        cxrs_nui_fast_solver_status(&s);
        return s;
    }

    internal static nuint NuiSolverScNew() => cxrs_nui_solver_sc_new();
    internal static void NuiSolverScFree(nuint ctx) => cxrs_nui_solver_sc_free(ctx);
    internal static void NuiSolverScRebuild(nuint ctx, nint begin, nint end) => cxrs_nui_solver_sc_rebuild(ctx, begin, end);

    internal static int NuiSolverScCollect(nuint ctx, ulong sym, nint begin, int count, ulong art, Span<int> outCand)
    {
        fixed (int* p = outCand)
            return cxrs_nui_solver_sc_collect(ctx, sym, begin, count, art, p, outCand.Length);
    }

    internal static void NuiSolverScClearSym(nuint ctx, ulong sym) => cxrs_nui_solver_sc_clear_sym(ctx, sym);
    internal static void NuiSolverScAdd(nuint ctx, ulong sym, ulong key) => cxrs_nui_solver_sc_add(ctx, sym, key);
    internal static bool NuiSolverScCovered(nuint ctx, ulong sym, nint begin, int count, int k)
        => cxrs_nui_solver_sc_covered(ctx, sym, begin, count, k) != 0;

    // ---- FrameProbe ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_frame_probe_is_on();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_frame_probe_lap(long* t, byte running);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_frame_probe_frame(long dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_frame_probe_nearest(long* sorted, int len, int n, int pct);

    internal static bool FrameProbeIsOn => cxrs_frame_probe_is_on() != 0;

    internal static void FrameProbeLap(ref long t, bool running)
    {
        fixed (long* p = &t)
            cxrs_frame_probe_lap(p, running ? (byte)1 : (byte)0);
    }

    internal static void FrameProbeFrame(long dt) => cxrs_frame_probe_frame(dt);

    internal static long FrameProbeNearest(long[] sorted, int n, int pct)
    {
        fixed (long* p = sorted)
            return cxrs_frame_probe_nearest(p, sorted.Length, n, pct);
    }

    // ---- DrawStats ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_draw_stats_init(nint hooks, nint frames, byte arm);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_draw_stats_enabled();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_draw_stats_end_frame();

    internal static bool DrawStatsInit(HookService hooks, bool arm)
        => cxrs_draw_stats_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, arm ? (byte)1 : (byte)0) != 0;

    internal static bool DrawStatsEnabled => cxrs_draw_stats_enabled() != 0;
    internal static void DrawStatsEndFrame() => cxrs_draw_stats_end_frame();

    // ---- EngineZones & ResSources ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_engine_zones_init(nint hooks, nint frames, byte bootEnabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_engine_zones_demand_ticks();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_engine_zones_demand_mdl_ticks();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_engine_zones_demand_other_ticks();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_engine_zones_demand_calls();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_engine_zones_demand_tex_ticks();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_engine_zones_foreground_io_active(byte step);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_res_sources_bucket(int kind);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_res_sources_note(int kind, byte texture);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_res_sources_reset();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_res_sources_snapshot(RustResSourcesSnap* @out);

    internal static void EngineZonesInit(HookService hooks, bool bootEnabled)
        => cxrs_engine_zones_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, bootEnabled ? (byte)1 : (byte)0);

    internal static long EngineZonesDemandTicks => cxrs_engine_zones_demand_ticks();
    internal static long EngineZonesDemandMdlTicks => cxrs_engine_zones_demand_mdl_ticks();
    internal static long EngineZonesDemandOtherTicks => cxrs_engine_zones_demand_other_ticks();
    internal static long EngineZonesDemandCalls => cxrs_engine_zones_demand_calls();
    internal static long EngineZonesDemandTexTicks => cxrs_engine_zones_demand_tex_ticks();
    internal static bool EngineZonesForegroundIoActive(bool step) => cxrs_engine_zones_foreground_io_active(step ? (byte)1 : (byte)0) != 0;

    internal static int ResSourcesBucket(int kind) => cxrs_res_sources_bucket(kind);
    internal static void ResSourcesNote(int kind, bool texture) => cxrs_res_sources_note(kind, texture ? (byte)1 : (byte)0);
    internal static void ResSourcesReset() => cxrs_res_sources_reset();

    internal static RustResSourcesSnap ResSourcesSnapshot()
    {
        RustResSourcesSnap s = default;
        cxrs_res_sources_snapshot(&s);
        return s;
    }

    // ---- ModelZones ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_model_zones_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_model_zones_set_in_transition(byte active);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_model_zones_mark_load_start();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_model_zones_mark_load_end();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_model_zones_load_delta(RustModelZonesSnap* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_model_zones_after_delta(RustModelZonesSnap* @out);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_model_zones_selfcheck_close(
        long childRead, long childElapsed, long childTex,
        long parentRead, long parentElapsed, long parentSelfTex,
        long* outChildParse, long* outOuterParse, RustModelZonesSnap* outSnap);

    internal static bool ModelZonesInit(HookService hooks)
        => cxrs_model_zones_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static void ModelZonesSetInTransition(bool active)
        => cxrs_model_zones_set_in_transition(active ? (byte)1 : (byte)0);

    internal static void ModelZonesMarkLoadStart() => cxrs_model_zones_mark_load_start();
    internal static void ModelZonesMarkLoadEnd() => cxrs_model_zones_mark_load_end();

    internal static bool ModelZonesLoadDelta(out RustModelZonesSnap snap)
    {
        RustModelZonesSnap s = default;
        bool armed = cxrs_model_zones_load_delta(&s) != 0;
        snap = s;
        return armed;
    }

    internal static bool ModelZonesAfterDelta(out RustModelZonesSnap snap)
    {
        RustModelZonesSnap s = default;
        bool armed = cxrs_model_zones_after_delta(&s) != 0;
        snap = s;
        return armed;
    }

    internal static void ModelZonesSelfCheckClose(
        long childRead, long childElapsed, long childTex,
        long parentRead, long parentElapsed, long parentSelfTex,
        out long childParse, out long outerParse, out RustModelZonesSnap snap)
    {
        long cp = 0, op = 0;
        RustModelZonesSnap s = default;
        cxrs_model_zones_selfcheck_close(
            childRead, childElapsed, childTex,
            parentRead, parentElapsed, parentSelfTex,
            &cp, &op, &s);
        childParse = cp;
        outerParse = op;
        snap = s;
    }

    // ---- SceneWalk ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_scene_walk_init(nint hooks, nint frames, int skipBoot, byte timedBoot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_scene_walk_set_alloy(byte active);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern RustSceneWalkDecision cxrs_scene_walk_decide(int skip);

    internal static void SceneWalkInit(HookService hooks, int skipBoot, bool timedBoot)
        => cxrs_scene_walk_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, skipBoot, timedBoot ? (byte)1 : (byte)0);

    internal static void SceneWalkSetAlloy(bool active) => cxrs_scene_walk_set_alloy(active ? (byte)1 : (byte)0);
    internal static RustSceneWalkDecision SceneWalkDecide(int skip) => cxrs_scene_walk_decide(skip);
}
