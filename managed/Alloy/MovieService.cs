using System.Numerics;
using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Ui;

namespace CX.Alloy;

/// <summary>The NDC quad and texture window one movie frame is drawn as: the letterbox fit, as a value.
/// Pure arithmetic over the decoded frame size and the viewport, so it is checkable off-device
/// (<see cref="MovieService.SelfCheck"/>).</summary>
internal readonly unsafe struct MoviePlate
{
    /// <summary>Half-extent of the quad in normalised device coordinates. The larger of the two is always
    /// exactly 1 -- the movie touches the viewport on its long axis and gets bars on the other.</summary>
    internal readonly float Sx, Sy;

    private MoviePlate(float sx, float sy) { Sx = sx; Sy = sy; }

    /// <summary>Fit a frame into the SCREEN, preserving its aspect. The port of <c>ShowFrame</c>'s ortho,
    /// whose terms are the engine's own window size and not the GL viewport: <c>SetOrthoTransform(-right,
    /// right, -top, top)</c> around a fixed [-1,1] quad is the same picture as a [-1/right, 1/right]
    /// clip-space quad, and the GUI scale it multiplies into both terms cancels, so it is not a term here.</summary>
    internal static MoviePlate Fit(int frameW, int frameH, int screenW, int screenH)
    {
        if (RustHost.P18SaMoviePlateFit(frameW, frameH, screenW, screenH, out RustSaMoviePlateFit fit) && fit.Valid != 0)
            return new MoviePlate(fit.Sx, fit.Sy);
        return new MoviePlate(0f, 0f);
    }
}


/// <summary>The movie's pixels are CX's: <see cref="MovieFrame"/> takes them from the decode, and the hook on
/// <c>ShowFrame</c> @0x1165e30 records which frame the coming present owes. Drawn in ALLOY's context into the
/// present image, over the world frame that composited there and before the hand-back blit; the engine keeps
/// its decode loop, which IS the A/V clock. Gated on <c>alloy.enabled</c>, not <see cref="AlloyGate"/>.</summary>
public sealed unsafe partial class MovieService : IExtenderService
{
    private static ExtenderLog? _log;
    private static MovieShowFrameFn _orig;

    private static nint DrawPendingThunkPtr => (nint)(delegate* unmanaged[Cdecl]<void>)&DrawPendingThunk;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void DrawPendingThunk() => DrawPending();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        SelfCheckGuard.Run("MovieService.SelfCheck", log, () => SelfCheck(log));
        // Read off the knob, not asked of AlloyGate, so this does not depend on service discovery order --
        // and so vanilla installs nothing.
        if (!Renderer.On)
        { log.Info("Movies: standing down (alloy.enabled=0) -- the engine draws its own movie quad"); return; }
        _orig = hooks.InstallMovieShowFrame(&OnShowFrame);
        if (_orig == null)
        { log.Info("Movies: CExoMoviePlayerInternal::ShowFrame did not install -- the engine keeps the movie draw"); return; }
        MovieFrame.Install(log, hooks);
        if (!RustHost.P18SaMovieInit(hooks, DrawPendingThunkPtr))
        {
            FrameRegistry.Global.Register(FramePhase.PrePresent, LastBeforePresent, DrawPending, "Movie.frame", log);
            FrameRegistry.Global.Register(FramePhase.PostPresent, 5, AgePresent, "Movie.onscreen", log);
        }
        log.Info("Movies: Alloy draws the movie frame from the decode, into the present "
               + "image (the engine keeps the decode, the pacing and the present)");
    }

    // ---- "a movie owns the screen" ----

    /// <summary>Is a movie covering the screen? While one is, <see cref="UiHostService"/> holds the window
    /// roll-call back -- chat over a cinematic is not a feature. The engine's own <c>CGuiMan</c> site is
    /// already gated on <c>GetIsPlayingMovie()</c>; this flag is what stops <c>UiHostService.OnSwap</c>'s
    /// present-time roll-call, which on Windows is the only one there is, landing on top of the movie.</summary>
    internal static bool OnScreen => RustHost.P18SaMovieOnScreen();

    private static void AgePresent() => RustHost.P18SaMovieAgePresent();

    /// <summary>After every other <c>PrePresent</c> participant: a module's movie plays over a loaded area, the
    /// engine still asks for the world view, and Alloy composites that view into the present image at the
    /// frame boundary -- a movie drawn before it is covered.</summary>
    private const int LastBeforePresent = 90;

    [UnmanagedCallersOnly]
    private static void OnShowFrame(IntPtr self, int frameW, int frameH, int texW, int texH)
        => RustHost.P18SaMovieRecordShowFrame(unchecked((nuint)(nint)self), frameW, frameH, texW, texH);

    private static void DrawPending()
    {
        if (!RustHost.P18SaMovieTakePending(out RustSaMoviePendingFrame p) || p.Due == 0) return;
        bool hasSyms = ScreenW != null && ScreenH != null;
        int sw = hasSyms ? *ScreenW : 0;
        int sh = hasSyms ? *ScreenH : 0;
        bool onVk = Renderer.OnVulkan && NullGl.Active;
        if (!RustHost.P18SaMovieEvaluateDraw(p, hasSyms, sw, sh, onVk, ScreenOwner.Armed, Renderer.Movie.V, out RustSaMovieDrawDecision dec))
            return;
        if (dec.WarnKnobIgnored != 0)
        {
            _log?.Always("Movies: alloy.movie 0 hands the movie to the engine's GL quad, which a Vulkan session never "
                       + "presents -- Vulkan draws the movie regardless");
        }
        switch (dec.Action)
        {
            case RustHost.SaMovieDecisionSkip:
                return;
            case RustHost.SaMovieDecisionStandBadDims:
                Stand($"the decoder handed us a {p.FrameW}x{p.FrameH} frame in a {p.TexW}x{p.TexH} texture");
                if (!onVk) FallbackEngine(p);
                return;
            case RustHost.SaMovieDecisionStandNoSyms:
                Stand("g_nScreenWidth/Height did not resolve");
                if (!onVk) FallbackEngine(p);
                return;
            case RustHost.SaMovieDecisionNotYetNoScreen:
                NotYet(ref _s.SaidNoScreen, $"the engine's screen size reads {sw}x{sh}");
                if (!onVk) FallbackEngine(p);
                return;
            case RustHost.SaMovieDecisionDrawAlloy:
                if (DrawVk(p.FrameW, p.FrameH, sw, sh))
                {
                    RustHost.P18SaMovieNoteDrawn();
                    return;
                }
                if (!onVk) FallbackEngine(p);
                return;
            case RustHost.SaMovieDecisionFallbackEngine:
                FallbackEngine(p);
                return;
        }
    }

    private static void FallbackEngine(in RustSaMoviePendingFrame p)
    {
        // The engine draws this frame, in its own context and over the screen: its quad opens with Clear(1),
        // so ScreenOwner must let that one through.
        ScreenOwner.EngineFrame = true;
        if (_orig != null) _orig(unchecked((IntPtr)(nint)p.SelfPtr), p.FrameW, p.FrameH, p.TexW, p.TexH);
        ScreenOwner.EngineFrame = false;
    }

    // ---- the draw ----

    /// <summary>Everything the draw owns: the texture names, which belong to ALLOY's device, and the latches
    /// that keep a refusal from re-failing twenty-four times a second. Never replaced --
    /// <see cref="ContextLost"/> drops the names alone, so a device that went does not un-say a refusal.</summary>
    private sealed class MovieDrawState
    {
        internal bool SaidNoContext, SaidNoScreen;
    }

    private static readonly MovieDrawState _s = new();

    /// <summary>The window size the engine lays its own movie quad out in: <c>ShowFrame</c>'s ortho is built
    /// from these, and <see cref="PresentTarget"/>'s image is sized to them.</summary>
    private static readonly int* ScreenW = (int*)Native.Sym(SymbolMap.ScreenWidth);
    private static readonly int* ScreenH = (int*)Native.Sym(SymbolMap.ScreenHeight);

    /// <summary>Our own mechanism failing is loud and hands the frame back -- never a quiet fallback.
    /// Said once, and from then on the engine's quad draws every frame -- on Vulkan, nothing does: a refusal is for
    /// the session, rather than re-failing per frame behind one stale log line.</summary>
    private static bool Stand(string why)
    {
        if (RustHost.P18SaMovieIsStood()) return false;
        RustHost.P18SaMovieSetStood(true);
        _log?.Always($"Movies: Vulkan cannot draw this movie -- {why}. NO movie is drawn for the rest of the "
                   + "session: the screen holds its last frame while one plays");
        return false;
    }

    /// <summary>Something the frame needs is not there YET -- the render device has not come up, or the engine
    /// has not sized its window. Not this mechanism failing, so it is said once per
    /// reason and NOT latched: this frame is the engine's quad's (nobody's on Vulkan), and the next one may well draw.</summary>
    private static bool NotYet(ref bool said, string why)
    {
        if (said) return false;
        said = true;
        _log?.Always($"Movies: {why} -- the movie is NOT DRAWN until Vulkan can take it");
        return false;
    }
}
