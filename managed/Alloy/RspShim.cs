using CX.Alloy.Db;
using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Services.Perf;

namespace CX.Alloy;

/// <summary>Owns the engine's two 3D draw funnels so a vanilla draw never reaches GL: nwmain issues all its
/// 3D geometry through <c>GLRender::RenderVertexData</c> and <c>RenderVertexStreamData</c>, and once
/// <see cref="Armed"/> both are swallowed here -- a GUI scene records the call instead, an engine-owned frame
/// lets it through (<see cref="EngineOwnsDraw"/>), and <see cref="_passed"/> counts what still got past.</summary>
internal static unsafe class RspShim
{

    internal static ExtenderLog? _log;
    private static GlRenderVertexDataFn* _vdoSlot, _vdoBottomSlot;
    private static int* _fullDynamicLighting;
    private static GlRenderVertexStreamDataFn _origStream;

    /// <summary>Chain priority on <c>GLRender::RenderVertexData</c>: strictly between
    /// <see cref="DrawFunnelService"/>'s 50 and DrawStatsService's 10. The funnel service sits ABOVE and calls
    /// the chain before its own <c>Observe</c>, so the bone capture still happens on a swallowed call;
    /// DrawStats sits BELOW, so it does not count a draw that never issued.</summary>
    private const int SwallowPriority = 20;
    /// <summary>...and the honest counter, at the bottom of the same chain. Anything that reaches the
    /// original during the window passes through here, whatever route it took.</summary>
    private const int BottomPriority = -100;


    /// <summary>Did every ENGINE symbol resolve and both draw funnels hook? False is an
    /// <see cref="AlloyGate"/> refusal: Alloy stands down whole rather than leave the engine's draws
    /// suppressed with nothing of ours replacing them.</summary>
    internal static bool Armed => RustHost.P19RendererRspIsArmed();

    /// <summary>Chain placement and Scene vtable displacement invariants required before installing draw-funnel hooks.</summary>
    internal static bool InvariantsOk(out int slotCount)
    {
        // A duplicated displacement is a silent wrong virtual, which reads as a rendering oddity, not a typo.
        slotCount = 2;
        return RustHost.P19RendererRspInvariantsOk(
            SwallowPriority, DrawStatsService.DrawPriority,
            EngineLayout.SceneDoBinBucketSlot, EngineLayout.SceneDoEmitterBucketSlot);
    }

    /// <summary>The invariants the shim cannot discover at runtime and would fail silently on:
    /// <see cref="SwallowPriority"/> must sit above DrawStatsService's, or the draw histogram counts draws that
    /// never issued, and the Scene vtable displacements must be distinct. Neither shows up as an error; both
    /// read as a wrong-looking session.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        bool ok = InvariantsOk(out int slotCount);
        log.Info(ok ? $"RspShim.SelfCheck: passed (swallow at {SwallowPriority}, "
                    + $"above {DrawStatsService.DrawPriority}; "
                    + $"{slotCount} distinct Scene vtable slots)"
                    : "RspShim.SelfCheck: FAILED -- chain placement or a vtable displacement is wrong; the "
                    + "cutover would miscount or call the wrong virtual");
        return ok;
    }

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _log = log;
        if (!InvariantsOk(out _))
        {
            log.Always("RspShim: chain placement or a Scene vtable displacement is wrong -- standing down");
            return;
        }
        // The engine's frame delta: every ported integrator steps on it, so a gap shows up in the one
        // refusal line below.
        FrameDelta.Resolve(log);
        _fullDynamicLighting = (int*)Native.Sym(SymbolMap.FullDynamicLighting);
        // Named, not counted: "an engine symbol did not resolve" is unactionable, and this list is the only
        // place that knows which one.
        string? missing = FrameDelta.Missing
                        ?? (_fullDynamicLighting == null ? SymbolMap.FullDynamicLighting : null)
                        // The particle simulation cannot stand itself down: the only thing behind it is
                        // Scene::DoEmitterBucket, whose draws are the engine's, so the choice is an owned
                        // simulation or a vanilla frame.
                        ?? EmitterSim.Missing;
        if (missing != null)
        {
            log.Info($"RspShim: {missing} did not resolve -- the shim stands down and with it the whole "
                   + "Alloy path (AlloyGate refuses an unarmed shim); the engine renders");
            return;
        }

        _vdoSlot = hooks.ChainGlRenderVertexData(&OnVdoDraw, SwallowPriority);
        _vdoBottomSlot = hooks.ChainGlRenderVertexData(&OnVdoBottom, BottomPriority);
        _origStream = hooks.InstallGlRenderVertexStreamData(&OnStreamDraw);
        if (_vdoSlot == null || _vdoBottomSlot == null || _origStream == null)
        {
            log.Info("RspShim: a draw-funnel hook failed -- the cutover stands down rather than replace "
                   + "RenderSinglePass with a shim that cannot prove it drew nothing");
            return;
        }

        RustHost.P19RendererRspSetArmed(true);
        FrameRegistry.Global.Register(FramePhase.PostPresent, 30, Period, "RspShim.period", log);
        log.Info("RspShim: ARMED -- Scene::RenderSinglePass replaced by the mutate-only shim on "
               + "the Alloy path ([rspshim] every 900 frames; alloy.enabled=0 restores it)");
    }

    /// <summary>The swallow, layer 20 of the <c>RenderVertexData</c> chain. Returning here skips every lower
    /// subscriber AND the original, while <see cref="DrawFunnelService"/> at 50 still runs its bone
    /// observation after this returns -- which is how the bone capture survives a swallowed draw.</summary>
    [UnmanagedCallersOnly]
    private static void OnVdoDraw(IntPtr vdo, uint item, uint prim, uint size, uint offset)
    {
        if (RustHost.P19RendererRspOnDraw() == RustHost.P19RspActSwallow) return;
        if (_vdoSlot != null)
        {
            GlRenderVertexDataFn next = *_vdoSlot;
            if (next != null) next(vdo, item, prim, size, offset);
        }
    }

    /// <summary>One engine draw the funnel kept from the original.</summary>
    internal static void CountSwallowed() => RustHost.P19RendererRspCountSwallowed();

    /// <summary>One engine draw that reached the original.</summary>
    internal static void CountPassed() => RustHost.P19RendererRspCountPassed();

    /// <summary>The acceptance counter, at the bottom of the same chain: a call reaching here reached the
    /// ORIGINAL, by whatever route. Zero is the claim, bar the movie quad of a handed-back frame.</summary>
    [UnmanagedCallersOnly]
    private static void OnVdoBottom(IntPtr vdo, uint item, uint prim, uint size, uint offset)
    {
        CountPassed();
        if (_vdoBottomSlot != null)
        {
            GlRenderVertexDataFn next = *_vdoBottomSlot;
            if (next != null) next(vdo, item, prim, size, offset);
        }
    }

    /// <summary>The second funnel. Sole owner (nothing else hooks it), so entries are swallowed here and
    /// anything that reaches the trampoline counts as a pass-through.</summary>
    [UnmanagedCallersOnly]
    private static void OnStreamDraw(IntPtr vsdo, uint prim, uint size, uint offset)
    {
        if (RustHost.P19RendererRspOnDraw() == RustHost.P19RspActSwallow) return;
        if (_origStream != null) _origStream(vsdo, prim, size, offset);
    }

    /// <summary>The acceptance line: <c>passed</c> is the exit bar's draw counter and must read 0. The borrowed
    /// count is a DELTA over the period, not a lifetime total -- a lifetime figure would let one transient
    /// refusal in one area taint every later line, and telling a new regression from a historic one is the only
    /// thing this column exists for. The delta is signed, and a negative reads as recovery.</summary>
    internal static void Period()
    {
        RustRendererRspPeriodOut p = RustHost.P19RendererRspPeriod(OwnedTextures.Borrowed);
        if (p.ShouldReport == 0) return;
        _log?.Info($"RspShim: [rspshim] {p.Frames} shim frames, {p.SwallowedPerFrame} engine draws swallowed/frame, "
                 + $"PASSED {p.Passed} (must be 0 unless a movie frame was handed back), "
                 + $"borrowed {p.BorrowedDelta} textures this period (must be 0){OwnedTextures.BorrowNote()}"
                 // The ported light tick has no other visible surface: `moved` counting down to a handful
                 // once an area settles, and `focus` tracking day/night, is what says it is running.
                 + $"; {FrameDelta.Describe()}");
    }
}
