using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Ui;
using CX.Alloy.Db;

namespace CX.Alloy;

/// <summary>The loading-screen hold (<c>lightmap.hold &gt; 0</c>). <c>CNWCMessage::SendPlayerToServerArea_AreaLoaded</c>
/// is always forwarded to the server immediately so <c>MovePlayerToArea</c>, <c>OnAreaEnter</c>, and post-transition
/// server scripts run on vanilla timing without racing the bake. Locally, the hook on
/// <c>CGuiAreaLoadscreen::Update</c> keeps the engine's loading screen up until baseline bakes and fast textures land,
/// the player skips (Escape is open immediately because the character is already placed on the server), or
/// <c>lightmap.hold</c> seconds elapse.</summary>
internal static unsafe partial class LightmapBake
{
    /// <summary>Hard ceiling on the local hold, whatever the knob says.</summary>
    private const float CapSeconds = 45f;
    /// <summary>Slots the enrol sweep visits per frame under the hold -- the whole table in ONE frame, so
    /// "nothing left to enrol" is a one-frame silence rather than a ten-frame one. A slot that is enrolled or
    /// empty costs the sweep two array reads, so the empty majority is a linear scan and the few that do
    /// enrol do the same work they did spread over ten frames.</summary>
    private const int HoldSweepPerFrame = AlloyRenderer.MaxOwned;
    /// <summary>Frames of silence (no close, no enrol, no chart landing) before the queue counts as drained.</summary>
    private static int QuietFrames => AlloyRenderer.MaxOwned / HoldSweepPerFrame + HoldSettleFrames + 2;
    /// <summary>The frame rate <see cref="QuietFrames"/> is sized against. Below it the window is spent in
    /// seconds instead (<see cref="QuietSeconds"/>): the count means "the sweep visited the whole table",
    /// which is frames, but a frame stretched by texture builds or a slow disk must cost the hold that wall
    /// clock rather than multiply it.</summary>
    private const float QuietFps = 30f;
    /// <summary>The quiet window's wall-clock ceiling: <see cref="QuietFrames"/> at <see cref="QuietFps"/>.
    /// Reached first, the hold releases with the sweep part-way -- a slot it had not visited enrols after
    /// placement and draws unbaked for a few frames, which is the trade this ceiling makes.</summary>
    private static float QuietSeconds => QuietFrames / QuietFps;
    private const uint KeyEscape = 27;   // SDLK_ESCAPE

    private sealed class HoldState
    {
        public bool Active;
        public LoadscreenUpdateFn LoadscreenUpdate;
        public int StubForwards;
        public bool SentForLoad;
    }
    private static readonly HoldState _hold = new();
    private static long _holdT0;
    private static bool _skipOpen;
    /// <summary>The last frame something arrived that the bake still has to turn into a landed rect.</summary>
    private static int _quietFrom = int.MinValue;
    /// <summary>...and its timestamp, for the window's wall-clock arm (<see cref="QuietSeconds"/>).</summary>
    private static long _quietT;
    private static long _firstLandT;
    private static Window? _surface;
    private static int _captionN = -1, _captionM = -1, _captionPhase = -1, _chartsSeen = -1;
    /// <summary>The caption <see cref="LoadScreen"/> shows for us; rebuilt only when one of its numbers moves.</summary>
    private static string _caption = "";

    /// <summary>Can a bake hold follow the engine's load? Then the load screen's bar is shared.</summary>
    internal static bool HoldHooked => HoldCanFollow(_loadedSlot != null, _hold.LoadscreenUpdate != null, Enabled, Lightmap.HoldSeconds.V);

    /// <summary>Pure predicate for <see cref="HoldHooked"/>: a bake hold can follow only when both the AreaLoaded
    /// observer and <c>CGuiAreaLoadscreen::Update</c> hooks are installed, baking is enabled, and
    /// <c>lightmap.hold</c> is non-zero.</summary>
    internal static bool HoldCanFollow(bool loadedHooked, bool loadscreenHooked, bool enabled, int holdSeconds)
        => RustHost.P18PassLightLmHoldCanFollow(loadedHooked, loadscreenHooked, enabled, holdSeconds);

    /// <summary>Pure predicate for <see cref="OnLoadscreenUpdate"/>: pause the engine's loading screen only while a
    /// local hold is active AND the panel has already entered its waiting-for-player phase (never freeze fade-in or
    /// fade-out).</summary>
    internal static bool ShouldHoldLoadscreen(bool held, int waitingForPlayer)
        => RustHost.P18PassLightLmShouldHoldLoadscreen(held, waitingForPlayer);

    /// <summary>The effective ceiling of a local hold in seconds.</summary>
    internal static float HoldCapSeconds(int holdSeconds)
        => RustHost.P18PassLightLmHoldCapSeconds(holdSeconds);

    /// <summary>The local loading-screen hold is up (never blocks <c>SendPlayerToServerArea_AreaLoaded</c>).</summary>
    internal static bool Held => _hold.Active;

    /// <summary>The engine's <c>AreaLoaded</c> send arrives here and is ALWAYS forwarded immediately so the server
    /// places the player on vanilla timing. When the hold is active, the local loading-screen hold starts alongside
    /// the immediate send.</summary>
    [UnmanagedCallersOnly]
    private static void OnSendAreaLoaded(IntPtr msg)
    {
        bool canHold = Enabled && Lightmap.HoldSeconds.V > 0 && _surface != null && _hold.LoadscreenUpdate != null;
        // A change of controlled creature can send AreaLoaded again. A real LoadArea resets
        // SentForLoad even when the new area reuses both the pointer and the tile key.
        if (Enabled && _hold.SentForLoad && !Held && _loadAreaSlot != null && _loadArmed && !_loadRefused
            && !_areaEdge && !_edgePending && !_areaChanged && !_reopen && _closed
            && _areaKey != 0 && _areaKey == (ulong)System.Threading.Interlocked.Read(ref _areaKeyPending)
            && _clsArea != IntPtr.Zero && SceneInputs.CurrentArea().Ptr == _clsArea)
        {
            ForwardSameArea(msg);
            return;
        }
        _hold.SentForLoad = true;
        HandleAreaLoaded(msg, canHold);
    }

    private static void ForwardSameArea(IntPtr msg)
    {
        // Keep the live light set, uploads and drain clock. Only the local panel is done.
        LoadScreen.End();
        Forward(msg);
        _log?.Info("LightmapBake: [same-area] AreaLoaded forwarded with the settled world intact");
    }

    private static void HandleAreaLoaded(IntPtr msg, bool canHold)
    {
        OnAreaLoaded();
        StampsReset();
        TakeAreaKey();
        if (!canHold)
        {
            _quietFrom = int.MinValue; _quietT = 0;
            _log?.Info(!Enabled ? "LightmapBake: AreaLoaded send passed through -- no bake"
                     : Lightmap.HoldSeconds.V <= 0 ? "LightmapBake: AreaLoaded send passed through -- hold disabled (lightmap.hold 0)"
                     : "LightmapBake: AreaLoaded send passed through -- loadscreen hook unavailable");
            LoadScreen.End();   // CX-100: no bake phase follows, so the engine's load owns the rest of the shared bar
            Forward(msg); return;
        }
        bool silent = AreaHitReady(out int planned) && TexturesIn;
        if (Held) _log?.Info("LightmapBake: AreaLoaded fired under a hold -- restarting the local hold");
        _hold.Active = true; _holdT0 = Stopwatch.GetTimestamp(); _holdFrame = _frame; _holdPresents = 0; _skipOpen = !silent; _firstLandT = 0;
        _quietFrom = int.MaxValue; _quietT = _holdT0; _sharedEnrols = 0; _captionPhase = -1;
        Hold = true; if (_surface != null) _surface.SuppressChords = true; _silentHold = silent;
        // CX-56: a full hit draws no backdrop -- up for a fifth of a second it is a flicker
        _log?.Info(silent ? $"LightmapBake: AreaLoaded sent; holding loadscreen silently -- area bake cache hit ({planned} rects), released once the plan's rects are claimed"
                          : "LightmapBake: AreaLoaded sent; holding loadscreen locally for the baseline bake");
        Forward(msg);
    }

    /// <summary>Keeps <c>CGuiAreaLoadscreen</c> on screen locally while the bake hold runs, without delaying
    /// <c>SendPlayerToServerArea_AreaLoaded</c>. Once <see cref="Release"/> clears <see cref="Held"/>, the very next
    /// call runs the engine's original path (removes the status bar, shows the mouse, notifies
    /// <c>GUIEVENT_AREA_LOADSCREEN_FINISHED</c>, and fades out).</summary>
    [UnmanagedCallersOnly]
    private static int OnLoadscreenUpdate(IntPtr panel, float dt)
    {
        if (ShouldHoldLoadscreen(_hold.Active, new CGuiAreaLoadscreen(panel).WaitingForPlayer)) return 0;
        return _hold.LoadscreenUpdate != null ? _hold.LoadscreenUpdate(panel, dt) : 0;
    }

    private static void Forward(IntPtr msg)
    {
        if (_loadedSlot != null) (*_loadedSlot)(msg);
    }

    /// <summary>The set closed, a rect was minted, a chart landed: the drain clock restarts, on both arms.
    /// <paramref name="why"/> is carried for the release line's quiet term only.</summary>
    private static void Arrived(byte why) { if (Held) { _quietFrom = _frame; _quietT = Stopwatch.GetTimestamp(); _stWhy = why; } }

    /// <summary>An enrolment's verdict for the hold. Only a rect the bake has yet to produce is work the hold
    /// waits on; a slot that joined a rect already on file is not -- and that is what a streaming texture's
    /// re-enrol always produces, the bake key carrying no texture term -- so counting one would restart the
    /// quiet clock on every texture that landed and the hold could never go quiet while textures streamed.</summary>
    private static void Enrolled(bool minted) { if (minted) { _stMints++; Arrived(WhyMint); } else _sharedEnrols++; }
    /// <summary>Enrolments that found their rect already on file, since the hold began.</summary>
    private static long _sharedEnrols;

    private static bool TexturesIn => !Renderer.On || TexRegistry.FastInFlight == 0;

    /// <summary>True when both the bake baseline and queued fast-path textures have landed.</summary>
    internal static bool BaselineReady(bool bakeReady, bool texturesIn)
        => RustHost.P18PassLightLmBaselineReady(bakeReady, texturesIn);

    /// <summary>Nothing left to enrol, pack or bake, for a quiet window past the last arrival -- or a set that
    /// closed with no static light (SetHash 0): nothing to bake, nothing to wait for. On a confirmed area-cache hit
    /// whose blobs have uploaded and whose baseline rects are already claimed, release without blocking on a handful
    /// of newcomer props that chart and bake seamlessly in play. A <c>LoadArea</c> the engine refused closes no set
    /// at all, and that is the whole of the wait too. A lit set with no rect minted is a world the sweep has not seen
    /// yet, not a drained one.</summary>
    private static bool BaselineIn
        => _loadRefused
        || BaselineReady(
            (_closed || _areaAdopted) && !_edgePending
            && (SetHash == 0
                || (_areaAdopted && _areaSetOk && AreaUploadsIn && _areaBase > 0 && _areaClaimed * 2 >= _areaBase)
                || (_rectN > 0 && AreaUploadsIn && MeshChart.InFlight == 0 && _toPack.Count == 0 && _pending == 0 && _bakePage < 0
                    && ClaimsIn && Drained(_frame, _quietFrom, QuietFrames, QuietSince, QuietSeconds))),
            TexturesIn);

    /// <summary>Wall clock since the last arrival; 0 until one happens under this hold.</summary>
    private static float QuietSince => (Stopwatch.GetTimestamp() - _quietT) / (float)Stopwatch.Frequency;

    /// <summary>The quiet verdict, frames OR wall clock, whichever lands first. The frame count is what the
    /// window MEANS -- <see cref="HoldSweepPerFrame"/> makes "nothing left to enrol" a whole-table sweep, and
    /// a sweep is frames -- and the seconds are its ceiling. A clock never touched
    /// (<see cref="int.MaxValue"/>) is not drained on either arm: nothing has arrived yet.</summary>
    internal static bool Drained(int frame, int quietFrom, int windowFrames, float since, float windowSeconds)
        => RustHost.P18PassLightLmDrained(frame, quietFrom, windowFrames, since, windowSeconds);

    /// <summary>The idle exit's wall-clock arm, and now its ceiling: the login send fires before the world scene
    /// exists (nothing renders until the player is placed -- 2026-09-21's log held 23 s over an empty frame), and
    /// a bake that never ticks has nothing to wait for either. Kept for a client presenting too slowly for
    /// <see cref="IdlePresents"/> to mean anything.</summary>
    private const float IdleSeconds = 2f;
    /// <summary>The idle exit's frame arm -- presents under the hold with no Alloy pass behind them.
    /// <see cref="DrawSurface"/> runs at every present while <see cref="_frame"/> moves only inside the pass,
    /// so this counts what the clock could not tell apart: a real area reaches the frame anchor within the
    /// first present, a scene-less one never reaches it at all. Eight is several times the live latency.</summary>
    private const int IdlePresents = 8;
    /// <summary>Presents drawn under this hold, reset with it.</summary>
    private static int _holdPresents;
    /// <summary>The bake frame at the hold's start: unchanged = the pass never ran under it.</summary>
    private static int _holdFrame;
    private static bool IdleUnderHold => _frame == _holdFrame || _edgePending;
    /// <summary>The idle exit's verdict: presents with no pass behind them OR the clock, the two arms
    /// <see cref="Drained"/> carries and for the same reason -- the count is what the exit MEANS, and the
    /// seconds are its ceiling so a stretched frame costs the hold wall clock rather than multiplying it.</summary>
    private static bool IdleOut(int presents, float since)
        => RustHost.P18PassLightLmIdleOut(presents, since);

    /// <summary>The hold is waiting for rects that cannot arrive: a rect is minted from a CHARTED draw, and a
    /// draw that comes out of the mesh arena carries no chart -- so the lights closed a static set, the set
    /// gave the bake a subject, and no receiver ever appeared. This is the stand-down, not the fix: counted
    /// and said once rather than a quiet early release, which is indistinguishable from a bake that worked.</summary>
    private static bool NoRectSource
        => _closed && SetHash != 0 && _rectN == 0 && MeshChart.Offered == 0;

    /// <summary>Said once per session, loudly: an unlit world is a visible difference, not a detail.</summary>
    private static void NoRectSourceNotice()
    {
        if (_saidNoRects) return;
        _saidNoRects = true;
        Notice.Show(_log, "CX: the lightmap bake has no receivers in scene-database mode -- the draw comes out "
                        + "of the mesh arena, which carries no lightmap chart yet, so static lighting is not "
                        + "baked here. The load is released rather than held; tiles are lit dynamically.");
    }
    private static bool _saidNoRects;

    /// <summary>Lift the local loading-screen hold and log its length, exit reason, static-set walk, and census.
    /// <c>SendPlayerToServerArea_AreaLoaded</c> was already forwarded when the hold started.</summary>
    private static void Release(string why)
    {
        float s = HeldSeconds;
        string stages = StampsClause();   // CX-56 step 0
        bool complete = BaselineIn;   // CX-56: the release's own verdict, and what decides whether the area plan is written
        End();
        float first = _firstLandT == 0 ? -1f : (_firstLandT - _holdT0) / (float)Stopwatch.Frequency;
        _log?.Info($"LightmapBake: hold released after {s:F1} s ({why}) -- first bake at {(first < 0 ? "never" : $"{first:F1} s")}, "
                 + $"{_landed} rects landed ({_landedHits} cached) / {_pending} pending, pages {Layers}, set {(_closed ? $"closed at walk {_walks}" : "OPEN")} "
                 + $"SetHash {SetHash:x16}, "
                 + $"charts {MeshChart.Done}/{MeshChart.Offered}, {_sharedEnrols} enrols shared a standing rect; census at the close static={_closeStatic} dynamic={_closeDynamic}, now static {CensusStatic} dynamic {CensusDynamic}"
                 + stages + AreaStats() + $", texFast {TexRegistry.FastInFlight}");
        // CX-54 step 0: the key sample is chosen over the whole area, so it is emitted here, not on the first rect.
        FlushKeySample();
        // refresh the area probe now that baked lighting is in
        EnvProbe.Revoke();
        AreaWrite(complete);
    }

    /// <summary>The world edge under a hold (a part-table wipe or disconnect): lift the local hold. The one
    /// exception is the area edge, which IS the edge this hold was raised for.</summary>
    private static void DropHold() { if (Held && !_areaEdge) Release("world edge"); }

    /// <summary><c>AlloyRenderer.AreaEdge</c> runs <see cref="Revoke"/> as part of the one area-edge
    /// revoke list. Bracketed by these two, that revoke neither drops the local hold nor loses the edge
    /// marks the static set closes against -- <see cref="EndAreaEdge"/> re-arms them, so the bake restarts on
    /// the new area's inputs rather than falling back to the long walk-counted close.</summary>
    private static bool _areaEdge;
    internal static void BeginAreaEdge()
    {
        _areaEdge = true;
        _hold.SentForLoad = false;
    }
    internal static void EndAreaEdge()
    {
        _areaEdge = false; _edgePresent = FramePump.Presents; OnAreaLoaded(); StampEdge();
        // the world scene dies BEFORE the next LoadArea: outside a hold the pending key is the area being left
        if (Held) TakeAreaKey();
    }

    /// <summary>The window is the input side only (Escape, the clicks it eats); the draw is <see cref="LoadScreen"/>'s,
    /// at the present, after the GL bracket hands the engine's context back -- the window roll-call sits under the
    /// engine's loadscreen (the NUI chain), and the first live run showed the stock screen, not this one.</summary>
    private static void End()
    {
        _silentHold = false; _hold.Active = false; Hold = false; _skipOpen = false;
        if (_surface != null) _surface.SuppressChords = false;
        LoadScreen.End();   // CX-100: the hold was the last phase of the one screen, so the screen is over too
    }

    private static void InstallHold(ExtenderLog log, HookService hooks)
    {
        _hold.LoadscreenUpdate = hooks.InstallLoadscreenUpdate(&OnLoadscreenUpdate);
        if (_hold.LoadscreenUpdate == null)
        {
            log.Always("LightmapBake: CGuiAreaLoadscreen::Update did not resolve -- the local loading hold is disabled; AreaLoaded still goes through immediately");
            return;
        }
        _surface = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            AboveScreenFade = true,
            OnKey = (key, _) => { if (!Held) return false; if (key == KeyEscape) Release("skipped"); return true; },
            OnMouseButton = (down, button, x, y) =>
            {
                if (!Held) return false;
                if (down && button == 1 && _skipOpen && LoadScreen.HitSkip(x, y)) Release("skipped");
                return true;
            },
        };
        FrameRegistry.Global.Register(FramePhase.PrePresent, 20, DrawSurface, "LightmapBake.hold", log);
    }

    private static float HeldSeconds => (Stopwatch.GetTimestamp() - _holdT0) / (float)Stopwatch.Frequency;

    /// <summary>Per presented frame. Ticks the exits, then feeds <see cref="LoadScreen"/> -- the ONE loading
    /// screen the engine's own load phase already drew -- and draws it over everything the engine drew.
    /// ponytail: the caption is a string built whenever its number moves; under an opaque backdrop a gen0
    /// pause shows nowhere, and a char buffer is the fix if it ever does.</summary>
    private static void DrawSurface()
    {
        if (!Held) return;
        _holdPresents++;
        if (MeshChart.Done != _chartsSeen) { _chartsSeen = MeshChart.Done; Arrived(WhyChart); }
        StampTick();
        float s = HeldSeconds;
        RustLmHoldEvalOut verdict = RustHost.P18PassLightLmHoldStepVerdict(
            BaselineIn, IdleUnderHold, IdleOut(_holdPresents, s), NoRectSource,
            s >= HoldCapSeconds(Lightmap.HoldSeconds.V), Enabled, _silentHold, s >= SilentCapSeconds);
        if (verdict.ShouldRelease != 0)
        {
            switch (verdict.Reason)
            {
                case 1: Release(_loadRefused ? "the engine refused the area load" : SetHash == 0 ? "no static light -- nothing to bake" : _silentHold ? $"baseline in, silent -- {_areaClaimed} of {_areaBase} baseline rects claimed" : "baseline in"); return;
                case 2: Release($"Alloy idle under the hold -- no scene yet after {_holdPresents} presents"); return;
                case 3: NoRectSourceNotice(); Release("no receiver geometry -- the bake has nothing to bake ONTO"); return;
                case 4: Release("cap"); return;
                case 5: Release("bake stood down"); return;
                case 6: Release($"silent hold ceiling -- {_areaClaimed} of {_areaBase} baseline rects claimed"); return;
            }
        }
        if (_silentHold) return;
        _skipOpen = true;
        bool bakeDone = (_closed || _areaAdopted) && !_edgePending
            && (SetHash == 0 || _rectN > 0 && AreaUploadsIn && MeshChart.InFlight == 0 && _toPack.Count == 0 && _pending == 0 && _bakePage < 0);
        int phase = bakeDone && !TexturesIn ? 2 : (_closed && MeshChart.InFlight == 0 ? 1 : 0);
        int n = phase == 2 ? TexRegistry.FastInFlight : (phase == 0 ? MeshChart.Done : PagesDone());
        int m = phase == 2 ? 0 : (phase == 0 ? MeshChart.Offered : PagesUsed);
        if (n != _captionN || m != _captionM || phase != _captionPhase)
        {
            _captionN = n; _captionM = m; _captionPhase = phase;
            _caption = phase == 2 ? $"Loading textures... ({n} left)"
                     : phase == 0 ? $"Building light charts {n}/{m}"
                     : $"Baking the shadows... {n}/{m} pages";
        }
        LoadScreen.BakeStep(phase == 2 ? 1f : BakeFraction(phase, n, m), _caption, _skipOpen);
        LoadScreen.Draw();
    }

    /// <summary>The hold's two sub-phases as one 0..1 term: charts fill the first half, pages the second. Without
    /// the split the bar would stall at the charts' full mark while the pages counted up from zero.</summary>
    internal static float BakeFraction(int phase, int n, int m)
        => RustHost.P18PassLightLmBakeFraction(phase, n, m);

    /// <summary>The present "Compiling shaders" last went up in: once per present, the screen keeps it until the next.</summary>
    private static int _noticeAt = -1;
    /// <summary>The present the last area edge ran in: nothing of that area is on screen until it ends. A persistent world's login
    /// runs its edge ~125 ms after the AreaLoaded send, past the hold's idle exit (2026-09-29: the module's whole
    /// program set compiled on that frame, 9,6 s, with no hold up).</summary>
    private static int _edgePresent = -1;

    /// <summary>A shader compile is about to block the render thread on a loading screen -- under the hold, or
    /// on the frame an area edge ran in: put the backdrop up with "Compiling shaders…" NOW, as its own
    /// present, since every other draw comes after the compile. Mid-play first-use compiles get no notice: a
    /// backdrop flashing over the world is worse than the hitch.</summary>
    internal static void CompileNotice()
    {
        int now = FramePump.Presents;
        CompileNoticeVk(now);
    }

    /// <summary><see cref="CompileNotice"/> on Vulkan: the backdrop recorded over the screen and presented by Vulkan at
    /// once, ahead of the compile. No GL bracket to step out of; the frame's own present follows as usual.</summary>
    private static void CompileNoticeVk(int now)
    {
        if (!Held && _edgePresent != now || _noticeAt == now || TextRig.Atlas == null || LoadScreen.PanelUp) return;
        if (TextRig.ViewportW <= 0 || TextRig.ViewportH <= 0) return;
        _noticeAt = now; _captionPhase = -1;
        LoadScreen.Notice("Compiling shaders…", "Only once: the result is saved for next time");
        if (ScreenOwner.PresentVulkanNow())
            _log?.Info($"LightmapBake: a shader compile {(Held ? "under the hold" : "on an area's first frame")} -- \"Compiling shaders\" is on screen (Vulkan) until it finishes");
    }

    /// <summary>Pages with no rect still queued, probing or packing.</summary>
    private static int PagesDone()
    {
        Span<bool> busy = stackalloc bool[MaxPages]; busy.Clear();
        for (int ri = 0; ri < _rectN; ri++)
        {
            RState st = _rects[ri].State;
            if ((st == RState.Queued || st == RState.Probing) && (uint)_rects[ri].Page < MaxPages) busy[_rects[ri].Page] = true;
        }
        int done = 0;
        for (int p = 0, used = PagesUsed; p < used; p++) if (!busy[p]) done++;
        return done;
    }

    [UnmanagedCallersOnly]
    private static void StubAreaLoaded(IntPtr msg) => _hold.StubForwards++;

    /// <summary>Headless: the drain clock, exits, and non-blocking AreaLoaded contract, no GL, no window.</summary>
    internal static bool HoldSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "LightmapBake.HoldSelfCheck");
        check.Expect(Lightmap.HoldSeconds.Default == 3, "lightmap.hold must default to 3 s so warm loads finish under the local hold while cold loads never linger");
        check.Expect(HoldCanFollow(true, true, true, 20)
                  && !HoldCanFollow(true, true, true, 0)
                  && !HoldCanFollow(true, false, true, 20)
                  && !HoldCanFollow(false, true, true, 20)
                  && !HoldCanFollow(true, true, false, 20),
            "HoldCanFollow requires AreaLoaded hook, LoadscreenUpdate hook, baking enabled, and lightmap.hold > 0");
        check.Expect(ShouldHoldLoadscreen(true, 1) && !ShouldHoldLoadscreen(false, 1) && !ShouldHoldLoadscreen(true, 0),
            "ShouldHoldLoadscreen pauses CGuiAreaLoadscreen::Update only while held and waiting for player placement");
        check.Expect(HoldCapSeconds(20) == 20f && HoldCapSeconds(40) == 40f && HoldCapSeconds(99) == CapSeconds && HoldCapSeconds(0) == 0f,
            "HoldCapSeconds clamps lightmap.hold to [0, CapSeconds]");
        check.Expect(CapSeconds > Lightmap.HoldSeconds.Max, "the hard cap must sit above the knob's range");
        check.Expect(QuietFrames < 60, "the drain clock is a second or more: a second visit would not hold ~0 s");
        check.Expect(AlloyRenderer.MaxOwned / HoldSweepPerFrame == 1, "the hold's sweep no longer covers the whole table in one frame, so QuietFrames' sweep term is wrong");
        check.Expect(BakeFraction(0, 0, 0) == 0f, "an unopened chart phase starts the bake term at zero");
        check.Expect(BakeFraction(0, 4, 4) == 0.5f, "a finished chart phase hands over at the halfway mark");
        check.Expect(BakeFraction(1, 0, 4) == 0.5f, "...and the page phase picks it up there, so the bar never stalls");
        check.Expect(BakeFraction(1, 4, 4) == 1f, "a finished bake fills the bake term");
        check.Expect(BakeFraction(0, 9, 0) == 0f, "a zero denominator is a zero term, not a NaN");
        check.Expect(IdleSeconds < CapSeconds && IdleSeconds <= Lightmap.HoldSeconds.Max, "the idle exit must come before the cap");
        // CX-56: the idle exit counts presents -- the draw slot runs at every present while the bake's frame
        // moves only inside the Alloy pass -- with the seconds kept as the ceiling, Drained's two-arm shape.
        check.Expect(!IdleOut(IdlePresents - 1, IdleSeconds - 0.01f), "the idle exit fires before either arm is reached");
        check.Expect(IdleOut(IdlePresents, 0f), "the present arm does not release a hold no Alloy pass ran under");
        check.Expect(IdleOut(0, IdleSeconds), "the clock ceiling no longer releases a hold that barely presented");
        check.Expect(IdlePresents / QuietFps < IdleSeconds, "the present arm cannot fire before the ceiling: the idle exit is still a two-second wait");
        // CX-54: the quiet verdict, both arms and the ceiling that stops a stretched frame multiplying
        const int w = 16; const float ws = 0.5f;
        check.Expect(!Drained(100, int.MaxValue, w, 99f, ws), "an untouched drain clock releases on the clock arm");
        check.Expect(!Drained(100, 90, w, 0.1f, ws), "a window neither arm has reached counts as drained");
        check.Expect(Drained(106, 90, w, 0.1f, ws), "the frame arm does not release after QuietFrames of silence");
        check.Expect(Drained(95, 90, w, 0.6f, ws), "the clock arm does not release when the frames stretched past the window's seconds");
        check.Expect(Drained(106, 90, w, 0.6f, ws) && !Drained(99, 90, w, 0.0f, ws), "the verdict is monotone in both frames and seconds");
        check.Expect(QuietSeconds > 0f && QuietSeconds < CapSeconds, "the quiet ceiling must sit inside the hold's own cap");
        // Non-blocking contract: HandleAreaLoaded must forward SendPlayerToServerArea_AreaLoaded IMMEDIATELY even
        // when raising a local hold, and Release must not double-forward it.
        ExtenderLog? live = _log; _log = null;   // headless self-check must not pollute cx.log
        SendAreaLoadedFn* savedSlot = _loadedSlot;
        int savedKeyless = _areaKeyless; bool savedStHave = _stHave, savedEdge = _edgePending;
        SendAreaLoadedFn stubFn = &StubAreaLoaded;
        _loadedSlot = &stubFn;
        _hold.StubForwards = 0;
        HandleAreaLoaded((IntPtr)1, canHold: true);
        check.Expect(_hold.StubForwards == 1 && Held && Hold && _skipOpen,
            $"AreaLoaded must forward immediately when raising a local hold with immediate skip (forwards={_hold.StubForwards}, held={Held}, hold={Hold}, skip={_skipOpen})");
        Release("selfcheck");
        check.Expect(_hold.StubForwards == 1 && !Held && !Hold,
            $"Release must end the local hold without re-sending AreaLoaded (forwards={_hold.StubForwards}, held={Held}, hold={Hold})");
        bool beforeRepeat = _edgePending;
        ForwardSameArea((IntPtr)1);
        check.Expect(_hold.StubForwards == 2 && !Held && !Hold && _edgePending == beforeRepeat,
            "a repeated send forwards once without reopening the local hold or the static light set");
        _loadedSlot = savedSlot; _areaKeyless = savedKeyless; _stHave = savedStHave; _edgePending = savedEdge;
        // CX-54: only a MINTED rect is an arrival. A shared one is what a landing texture's re-enrol always
        // produces, and counting it is what kept the hold running while textures streamed.
        bool wasActive = _hold.Active; int qf = _quietFrom; long qt = _quietT;
        _hold.Active = true; _frame = 100; _quietFrom = 50; _quietT = 0;
        Enrolled(false);
        check.Expect(_quietFrom == 50, "a shared enrol restarted the quiet clock");
        Enrolled(true);
        check.Expect(_quietFrom == 100, "a minted rect did not restart the quiet clock");
        _hold.Active = wasActive; _quietFrom = qf; _quietT = qt; _sharedEnrols = 0;
        _quietFrom = int.MaxValue; _frame = 100;
        check.Expect(!BaselineIn, "an untouched drain clock counts as drained");
        // CX-56: the close is LoadArea's return and the blends, not a walk count. A lightless area sees no
        // light at all -- the set still closes on the first armed walk, the bake stays un-armed (SetHash 0)
        // and the hold has nothing to wait for.
        // CX-56: a silent hold waits for half the plan's baseline rects to be claimed; a loud one never does
        _silentHold = true; _areaBase = 10; _areaClaimed = 4;
        check.Expect(!ClaimsIn, "a silent hold released with fewer than half of the plan's rects claimed");
        _areaClaimed = 5;
        check.Expect(ClaimsIn, "a silent hold with half the plan claimed still waits");
        _silentHold = false; _areaClaimed = 0;
        check.Expect(ClaimsIn, "a loud hold waits on claims");
        _areaBase = 0;
        _clsArea = 1; Reopen(); _edgePending = false; _stN = 0; CensusDynamic = CensusUnsettled = 0; SetHash = 0xBEEF;
        _loadArmed = false; _walks = 1; EndWalk();
        check.Expect(!_closed, "the set closed with LoadArea still unarmed -- a half-spawned area can be baked");
        _loadArmed = true; EndWalk();
        check.Expect(_closed, "a lightless area never closes its static set on the first walk past LoadArea");
        check.Expect(SetHash == 0 && _setN == 0, "a lightless close armed the bake");
        check.Expect(!MeshChart.HasRoom(), "a closed empty set still accepts draw-time chart jobs");
        _edgePending = true;
        check.Expect(MeshChart.HasRoom(), "the previous empty set blocked the next area's first chart");
        _edgePending = false;
        SetHash = 1;
        check.Expect(MeshChart.HasRoom(), "a closed lit set blocked its charts");
        SetHash = 0;
        check.Expect(BaselineIn, "a closed lightless set does not release the hold");
        // ...and a light still blending its animation in holds the close open, up to the ceiling
        Reopen(); _stN = 0; CensusUnsettled = 1; _walks = 1; EndWalk();
        check.Expect(!_closed, "a static light still blending did not hold the close open");
        check.Expect(MeshChart.HasRoom(), "a reopened set cannot seed the light census");
        _walks = BlendCeiling; EndWalk();
        check.Expect(_closed, "the blend wait has no ceiling: one stuck blend would hold the loading screen to its cap");
        check.Expect(!BaselineReady(false, true) && !BaselineReady(true, false) && BaselineReady(true, true),
            "BaselineReady must hold until both the bake and fast-path textures have landed");
        _log = live;
        _clsArea = IntPtr.Zero; Reopen(); _loadArmed = false; CensusUnsettled = 0; SetHash = 0; _quietFrom = int.MinValue;
        if (check.Ok) log.Info($"LightmapBake.HoldSelfCheck: passed (cap {CapSeconds:F0} s, drain {QuietFrames} frames or {QuietSeconds:F2} s, idle {IdlePresents} presents or {IdleSeconds:F0} s)");
        return check.Ok;
    }
}
