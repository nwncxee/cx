using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Ui;
using CX.Alloy.Db;

namespace CX.Alloy;

/// <summary>The loading-screen hold (<c>lightmap.hold &gt; 0</c>) is a COVER: a picture CX draws over the frame while the
/// baseline bake and the fast textures land, and nothing else. It keeps nothing from the engine and nothing from
/// the server. <c>CNWCMessage::SendPlayerToServerArea_AreaLoaded</c> is forwarded before this file looks at it, and
/// the engine's own load screen (<c>CGuiAreaLoadscreen</c>) ends when the engine ends it: the server hears its
/// load-screen-finished GUI event, and input comes back, on vanilla timing. While the engine's panel still shows its
/// art the cover is a caption on it; once the engine is done the cover shows that art as CX kept it, with a bar of its own.
/// <para>A cover hides the world, so it never outlives the player's first input: any key but a modifier lifts it and goes on
/// to the engine, a click or Escape lifts it and is spent on that, and a character that is being driven lifts it whatever
/// the pump saw. Nor does it hide what the player is to read and answer: a conversation or a dialog of the game's ends the
/// wait and its picture (<see cref="StepAside"/>). Both earlier holds broke play by withholding something: the AreaLoaded send (#452), then
/// <c>CGuiAreaLoadscreen::Update</c>, which held back the engine's input and its drive packets for the length of
/// the hold. <c>tools/gates/hold-draw-only.sh</c> keeps this file from hooking the engine again.</para>
/// <para>It is also the picture of the load's wait (<see cref="LoadProgress.WaitStep"/>, <c>ui.loadwait</c>), which runs from the
/// area's first frame for as long as textures and shaders near the player are missing and keep coming. While it runs none of
/// the bake's reasons lifts the cover, and where the bake has none up, or a silent one, the wait puts it up, before the player
/// sees the area or not at all. With the area-change effect on, the effect is the picture and takes input as the cover does.</para></summary>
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
        public int StubForwards;
        public bool SentForLoad;
        /// <summary>The engine's panel was seen waiting for the player under this cover: once it stops, its art is fading out.</summary>
        public bool EngineWaited;
        /// <summary>Mouse buttons whose press the cover spent, by SDL button bit: their release is spent with it.</summary>
        public int SpentButtons;
        /// <summary><c>LoadArea</c> has run and no send has gone for its area yet.</summary>
        public bool AreaCame;
        /// <summary>The world frames painted as of the last present (<see cref="PostChain.ResolveSeq"/>).</summary>
        public int Painted;
        /// <summary>A frame has shown the area with the player in it since the load, as the load's wait saw it.</summary>
        public bool Placed;
        /// <summary>What the load's wait said at the last present, and that it raised this hold.</summary>
        public LoadProgress.Waits Wait;
        public bool WaitRaised;
        /// <summary>The wait's picture is the area-change effect, and the load's words stand over it from the next frame on.</summary>
        public bool OverSwap, Words;
        /// <summary>Why the picture is to go at the next present; null when nothing asks for it.</summary>
        public volatile string? Aside;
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

    /// <summary>Can a hold follow the engine's load, for the bake or for the load's wait? Then the load screen's bar is shared.</summary>
    internal static bool HoldHooked => HoldCanFollow(_loadedSlot != null, Enabled, Lightmap.HoldSeconds.V)
                                    || HoldCanFollow(_loadedSlot != null, Renderer.On, UiKnobs.LoadWait.V);

    /// <summary>Pure predicate for <see cref="HoldHooked"/>: a hold can follow only when the AreaLoaded observer is
    /// installed, what it is for is enabled, and its knob (<c>lightmap.hold</c>, <c>ui.loadwait</c>) is non-zero.</summary>
    internal static bool HoldCanFollow(bool loadedHooked, bool enabled, int holdSeconds)
        => RustHost.P18PassLightLmHoldCanFollow(loadedHooked, enabled, holdSeconds);

    /// <summary>The cover is on screen: a hold that draws. A silent hold (an area-cache hit) draws nothing, so the
    /// world is in view the moment the engine shows it and no input is the cover's to take.</summary>
    internal static bool Covering => Held && !_silentHold;

    /// <summary>A picture stands before the player: the cover, or the area-change effect while the load waits.</summary>
    private static bool Stands => Covering || _hold.OverSwap;

    /// <summary>The present will put the load's words over the area-change effect.</summary>
    internal static bool WordsOverSwap => _hold.Words;

    /// <summary>The area is loaded and no frame of it has been presented yet. The present of the first one puts a picture over it
    /// if a draw is missing from it, so nobody sees that frame either.</summary>
    internal static bool BeforeFirst => LoadProgress.WaitOwed && !_hold.Wait.Stays;

    /// <summary>Something opened that the player is to read and answer, as a conversation: the picture goes at the next present.
    /// Any thread.</summary>
    internal static void StepAside(string why)
    {
        if (LoadProgress.WaitOwed || Covering) _hold.Aside = why;
    }

    /// <summary>A key against the cover (<see cref="CoverInput"/>). A modifier on its own is the start of a chord, often of one that
    /// leaves the game's window, and does nothing to it.</summary>
    private static bool CoverKey(uint key)
        => !KeyNames.IsModifier(key) && CoverInput(key == KeyEscape ? RustHost.LmCoverEscape : RustHost.LmCoverKey, 0);

    /// <summary>One input event against the cover, decided in <c>cx_core</c> (<c>lm_cover_input</c>): a key lifts
    /// the cover and is the engine's; Escape and a press lift it and are spent; a release is spent only when its
    /// press was. Returns "consumed".</summary>
    private static bool CoverInput(byte kind, int button)
    {
        int bit = 1 << (button & 31);
        byte verdict = RustHost.P18PassLightLmCoverInput(Stands, kind, (_hold.SpentButtons & bit) != 0);
        bool spent = (verdict & RustHost.LmCoverSpend) != 0;
        if (kind == RustHost.LmCoverPress && spent) _hold.SpentButtons |= bit;
        else if (kind is RustHost.LmCoverPress or RustHost.LmCoverRelease) _hold.SpentButtons &= ~bit;
        if ((verdict & RustHost.LmCoverLift) != 0)
            Lift(kind == RustHost.LmCoverKey ? "a key was pressed" : kind == RustHost.LmCoverPress ? "skipped -- a click" : "skipped");
        return spent;
    }

    /// <summary>The player wants the area: no picture stands, and the load waits for nothing more. A silent hold goes on for
    /// the bake.</summary>
    private static void Lift(string why)
    {
        bool cover = Covering;
        if (LoadProgress.WaitOwed) WaitOver(why);
        if (cover && Held) Release(why);
    }

    /// <summary>The effective ceiling of a local hold in seconds.</summary>
    internal static float HoldCapSeconds(int holdSeconds)
        => RustHost.P18PassLightLmHoldCapSeconds(holdSeconds);

    /// <summary>The hold is up: the bake has the frame's budget, and unless it is silent the cover is drawn.</summary>
    internal static bool Held => _hold.Active;

    /// <summary>The engine's <c>AreaLoaded</c> send. It is forwarded FIRST and unconditionally, so nothing below --
    /// no branch, no early return, no exception path -- can keep it from the server; the hold only watches it go.</summary>
    [UnmanagedCallersOnly]
    private static void OnSendAreaLoaded(IntPtr msg)
    {
        Forward(msg);
        bool canHold = Enabled && Lightmap.HoldSeconds.V > 0 && _surface != null;
        // one wait a load: a send for another creature of the player's is in the middle of play
        bool canWait = (_loadAreaSlot != null ? _hold.AreaCame : !_hold.SentForLoad)
                    && UiKnobs.LoadWait.V > 0 && Renderer.On && _surface != null;
        _hold.AreaCame = false;
        // A change of controlled creature can send AreaLoaded again. A real LoadArea resets
        // SentForLoad even when the new area reuses both the pointer and the tile key.
        if (Enabled && _hold.SentForLoad && !Held && _loadAreaSlot != null && _loadArmed && !_loadRefused
            && !_areaEdge && !_edgePending && !_areaChanged && !_reopen && _closed
            && _areaKey != 0 && _areaKey == (ulong)System.Threading.Interlocked.Read(ref _areaKeyPending)
            && _clsArea != IntPtr.Zero && SceneInputs.CurrentArea().Ptr == _clsArea)
        {
            SameAreaSent();
            return;
        }
        _hold.SentForLoad = true;
        AreaLoadedSent(canHold, canWait);
    }

    private static void SameAreaSent()
    {
        // Keep the live light set, uploads and drain clock. Only the local panel is done.
        LoadScreen.End();
        _log?.Info("LightmapBake: [same-area] AreaLoaded forwarded with the settled world intact");
    }

    /// <summary>After the send has gone: raise the hold, or say why there is none.</summary>
    private static void AreaLoadedSent(bool canHold, bool canWait = false)
    {
        if (LoadProgress.WaitOwed) WaitOver("another area is loaded");
        _hold.Aside = null; _hold.Placed = false;
        OnAreaLoaded();
        StampsReset();
        TakeAreaKey();
        if (canWait) { LoadProgress.WaitArm(); _hold.Painted = PostChain.ResolveSeq; }
        if (!canHold)
        {
            _quietFrom = int.MinValue; _quietT = 0;
            _log?.Info(!Enabled ? "LightmapBake: AreaLoaded send passed through -- no bake"
                     : Lightmap.HoldSeconds.V <= 0 ? "LightmapBake: AreaLoaded send passed through -- hold disabled (lightmap.hold 0)"
                     : "LightmapBake: AreaLoaded send passed through -- the hold has no surface to draw on");
            if (!canWait) LoadScreen.End();   // CX-100: no phase of ours follows, so the engine's load owns the rest of the shared bar
            return;
        }
        // the area-change effect is already showing the new area: a cover over it would hide what it builds
        bool cached = AreaHitReady(out int planned) && TexturesIn, silent = cached || AreaSwap.Covering;
        if (Held) _log?.Info("LightmapBake: AreaLoaded fired under a hold -- restarting the local hold");
        Raise(silent);
        _quietFrom = int.MaxValue; _quietT = _holdT0; _sharedEnrols = 0;
        _hold.EngineWaited = false;
        // CX-56: a full hit draws no cover -- up for a fifth of a second it is a flicker
        _log?.Info(silent && !cached ? "LightmapBake: AreaLoaded sent; holding silently, no cover -- the area-change effect has the screen"
                 : silent ? $"LightmapBake: AreaLoaded sent; holding silently, no cover -- area bake cache hit ({planned} rects), released once the plan's rects are claimed"
                          : "LightmapBake: AreaLoaded sent; holding loadscreen locally for the baseline bake");
    }

    /// <summary>A hold goes up; a silent one draws nothing and takes no input.</summary>
    private static void Raise(bool silent)
    {
        _hold.Active = true; _holdT0 = Stopwatch.GetTimestamp(); _holdFrame = _frame; _holdPresents = 0; _skipOpen = !silent; _firstLandT = 0;
        _captionPhase = -1;
        Hold = true; _silentHold = silent; if (_surface != null) _surface.SuppressChords = !silent;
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
    /// at all, and that is the whole of the wait too. Nor is a rect waited for whose page the pool has no room for. A lit set with no rect minted is a world the sweep has not seen
    /// yet, not a drained one.</summary>
    private static bool BaselineIn => _loadRefused || BaselineReady(BakeIn, TexturesIn);

    /// <summary>The bake's half of <see cref="BaselineIn"/>.</summary>
    private static bool BakeIn
        => (_closed || _areaAdopted) && !_edgePending
           && (SetHash == 0
               || (_areaAdopted && _areaSetOk && AreaUploadsIn && _areaBase > 0 && _areaClaimed * 2 >= _areaBase)
               || (_rectN > 0 && AreaUploadsIn && MeshChart.InFlight == 0 && AllBaked
                   && ClaimsIn && Drained(_frame, _quietFrom, QuietFrames, QuietSince, QuietSeconds)));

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

    /// <summary>Lift the hold and log its length, exit reason, static-set walk, and census. There is nothing to
    /// hand back to the engine: the hold never took anything from it.</summary>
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
    private static void DropHold()
    {
        if (_areaEdge) return;
        if (LoadProgress.WaitOwed) WaitOver("world edge");
        if (Held) Release("world edge");
    }

    /// <summary><c>AlloyRenderer.AreaEdge</c> runs <see cref="Revoke"/> as part of the one area-edge
    /// revoke list. Bracketed by these two, that revoke neither drops the local hold nor loses the edge
    /// marks the static set closes against -- <see cref="EndAreaEdge"/> re-arms them, so the bake restarts on
    /// the new area's inputs rather than falling back to the long walk-counted close.</summary>
    private static bool _areaEdge;
    internal static void BeginAreaEdge()
    {
        // one that runs is the wait of the area that goes; one still to start is the next area's, whose send a login has first
        if (_hold.Wait.Stays) WaitOver("the area is left");
        _areaEdge = true;
        _hold.SentForLoad = false;
    }
    internal static void EndAreaEdge()
    {
        _areaEdge = false; _edgePresent = FramePump.Presents; OnAreaLoaded(); StampEdge();
        // the world scene dies BEFORE the next LoadArea: outside a hold the pending key is the area being left
        if (Held) TakeAreaKey();
    }

    /// <summary>The window is the input side only (<see cref="CoverInput"/>); the draw is <see cref="LoadScreen"/>'s,
    /// at the present, over everything the engine drew.</summary>
    private static void End()
    {
        _silentHold = false; _hold.Active = false; Hold = false; _skipOpen = false; _hold.EngineWaited = false;
        if (_surface != null) _surface.SuppressChords = false;
        // CX-100: the hold was the last phase of the one screen, so the screen is over too, unless the load's wait is still to start
        if (!LoadProgress.WaitOwed) LoadScreen.End();
    }

    private static void InstallHold(ExtenderLog log)
    {
        _surface = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            AboveScreenFade = true,
            // it is drawn over the server's windows too, which would else have the click meant for it
            CapturesPointer = true,
            OnKey = (key, _) => CoverKey(key),
            OnMouseButton = (down, button, _, _) => CoverInput(down ? RustHost.LmCoverPress : RustHost.LmCoverRelease, button),
        };
        FrameRegistry.Global.Register(FramePhase.PrePresent, 20, DrawSurface, "LightmapBake.hold", log);
    }

    /// <summary>The engine's own load screen still shows its art: its panel is up and has not yet stopped waiting for
    /// the player (<c>CGuiAreaLoadscreen::Update</c> clears the flag once the player creature, its model and its
    /// area exist, then fades the panel out). Past that the cover draws the whole screen, so the world does not
    /// show through the engine's fade.</summary>
    private static bool EngineArtUp(CClientExoAppInternal app)
    {
        if (app.IsNull) return false;
        CGuiAreaLoadscreen panel = app.Loadscreen;
        if (panel.IsNull) return false;
        bool waiting = panel.WaitingForPlayer != 0;
        if (waiting) _hold.EngineWaited = true;
        return waiting || !_hold.EngineWaited;
    }

    /// <summary>The engine is driving the character: a movement key is down or drive-walk is on. Read off the
    /// engine's own flags, so it holds however the key reached them.</summary>
    private static bool PlayerDriving(CClientExoAppInternal app)
    {
        if (app.IsNull) return false;
        if (app.DriveWalk != 0) return true;
        foreach (int key in app.DriveKeys) if (key != 0) return true;
        return false;
    }

    private static float HeldSeconds => (Stopwatch.GetTimestamp() - _holdT0) / (float)Stopwatch.Frequency;

    /// <summary>One present of the load's wait, armed or under way. While it runs the picture that is up stays; a cover goes up
    /// where there is none, unless the area-change effect is the picture: then the hold is a silent one, for the load's share
    /// of the frame.</summary>
    private static void WaitTick()
    {
        // a scene the player is not to miss
        if (RustHost.UiCutsceneMode()) { WaitOver("a cutscene is on"); return; }
        bool placed = PostChain.ResolveSeq != _hold.Painted && !LoadScreen.Waiting;
        _hold.Painted = PostChain.ResolveSeq;
        _hold.Placed |= placed;
        // the game's own load screen is one of its modal panels, and is still there while it fades out
        if (placed && Native.ModalPanels() > (LoadScreen.PanelUp ? 1 : 0)) { Lift("a dialog of the game's is open"); return; }
        bool swap = AreaSwap.Covering;
        LoadProgress.Waits w = LoadProgress.WaitStep(placed, picture: swap || Covering);
        switch (w.Event)
        {
            case LoadProgress.WaitEvent.In:
                if (!_hold.Wait.Stays) _log?.Info("LoadWait: nothing near the player is missing on the area's first frame");
                WaitOver("everything near the player is in", in w);
                return;
            case LoadProgress.WaitEvent.Stalled: WaitOver("nothing more came", in w); return;
            case LoadProgress.WaitEvent.Cap: WaitOver($"{UiKnobs.LoadWait.V} s are up", in w); return;
            case LoadProgress.WaitEvent.Seen: WaitOver("no picture is up, so the rest comes in view", in w); return;
        }
        if (!w.Stays) return;
        _hold.Wait = w;
        _hold.EngineWaited = true;   // the area is shown, so what is left of the engine's art is fading out
        if (!Held)
        {
            if (swap || w.Cover) { StampsReset(); Raise(silent: swap); _hold.WaitRaised = true; }
        }
        else if (_silentHold && !swap && w.Cover) { _silentHold = false; _captionPhase = -1; }
        _hold.OverSwap = swap && _silentHold;
        if (_surface != null) _surface.SuppressChords = Stands;
        if (w.Event == LoadProgress.WaitEvent.Began)
            _log?.Info($"LoadWait: missing near the player on the area's first frame: {Missing(w)} -- "
                     + (swap || Covering ? $"waiting up to {UiKnobs.LoadWait.V} s under the {(swap ? "area-change effect" : "loading picture")}" : "too little for a picture"));
    }

    private static string Missing(in LoadProgress.Waits w)
        => $"{w.Textures} textures, {w.Builds} draws whose shader is not built" + (w.Builds > 0 ? $" (the first: {LoadProgress.BuildNamed})" : "");

    private static void WaitOver(string why) => WaitOver(why, in _hold.Wait);

    /// <summary>The load waits for nothing more: what it kept up goes, and the hold goes on for the bake if it was the bake's.</summary>
    private static void WaitOver(string why, in LoadProgress.Waits last)
    {
        LoadProgress.WaitEnd();
        if (_hold.Wait.Stays)
        {
            // where nothing is missing any more, the build named is of the frame before
            string rest = last.Textures + last.Builds > 0 ? $"still missing: {Missing(last)}"
                        : $"the last to come was {(LoadProgress.BuildNamed is { Length: > 0 } build ? build : "a texture")}";
            _log?.Info($"LoadWait: over after {last.Time:F1} s ({why}); {rest}");
        }
        bool own = _hold.WaitRaised;
        _hold.Wait = default; _hold.WaitRaised = _hold.OverSwap = _hold.Words = false;
        if (own) { Release(why); return; }
        if (_surface != null) _surface.SuppressChords = Covering;
        if (!Held) LoadScreen.End();
    }

    /// <summary>Per presented frame. Ticks the exits, then feeds <see cref="LoadScreen"/> -- the ONE loading
    /// screen the engine's own load phase already drew -- and draws it over everything the engine drew.
    /// ponytail: the caption is a string built whenever its number moves; under an opaque backdrop a gen0
    /// pause shows nowhere, and a char buffer is the fix if it ever does.</summary>
    private static void DrawSurface()
    {
        if (_hold.Aside is { } aside) { _hold.Aside = null; Lift(aside); }
        if (LoadProgress.WaitOwed) WaitTick();
        if (!Held) return;
        bool waits = _hold.Wait.Stays;
        _holdPresents++;
        if (MeshChart.Done != _chartsSeen) { _chartsSeen = MeshChart.Done; Arrived(WhyChart); }
        StampTick();
        float s = HeldSeconds;
        RustLmHoldEvalOut verdict = RustHost.P18PassLightLmHoldStepVerdict(
            BaselineIn, IdleUnderHold, IdleOut(_holdPresents, s), NoRectSource,
            s >= HoldCapSeconds(Lightmap.HoldSeconds.V), Enabled, _silentHold, s >= SilentCapSeconds, waits, s >= CapSeconds);
        if (verdict.ShouldRelease != 0)
        {
            switch (verdict.Reason)
            {
                case 1: Release(_loadRefused ? "the engine refused the area load" : SetHash == 0 ? "no static light -- nothing to bake" : _silentHold ? $"baseline in, silent -- {_areaClaimed} of {_areaBase} baseline rects claimed" : "baseline in"); return;
                case 2: Release($"Alloy idle under the hold -- no scene yet after {_holdPresents} presents"); return;
                case 3: NoRectSourceNotice(); Release("no receiver geometry -- the bake has nothing to bake ONTO"); return;
                case 4: if (waits) WaitOver("cap"); if (Held) Release("cap"); return;
                case 5: Release("bake stood down"); return;
                case 6: Release($"silent hold ceiling -- {_areaClaimed} of {_areaBase} baseline rects claimed"); return;
            }
        }
        if (!Stands) return;
        CClientExoAppInternal app = UiHostService.LiveInternal();
        // The engine clears these flags when a load starts and takes no input until its load screen ends, so a
        // set flag is a player moving NOW, in a world the cover hides.
        if (PlayerDriving(app)) { Lift("the player is moving"); return; }
        _skipOpen = true;
        if (_hold.OverSwap)
        {
            // the flush that draws the effect is told a frame ahead that words come over it
            bool told = _hold.Words;
            _hold.Words = _hold.Wait.Says;
            if (!told) return;
        }
        bool bakeDone = (_closed || _areaAdopted) && !_edgePending
            && (SetHash == 0 || _rectN > 0 && AreaUploadsIn && MeshChart.InFlight == 0 && AllBaked);
        int phase = waits ? (_hold.Wait.Textures > 0 ? 3 : 4)
                  : bakeDone && !TexturesIn ? 2 : (_closed && MeshChart.InFlight == 0 ? 1 : 0);
        int n = phase switch { 0 => MeshChart.Done, 1 => PagesDone(), 2 => TexRegistry.FastInFlight, 3 => _hold.Wait.Textures, _ => _hold.Wait.Builds };
        int m = phase switch { 0 => MeshChart.Offered, 1 => PagesUsed, _ => 0 };
        if (n != _captionN || m != _captionM || phase != _captionPhase)
        {
            _captionN = n; _captionM = m; _captionPhase = phase;
            _caption = phase switch
            {
                0 => $"Building light charts {n}/{m}",
                1 => $"Baking the shadows... {n}/{m} pages",
                4 => $"Building shaders... ({n} left)",
                _ => $"Loading textures... ({n} left)",
            };
        }
        LoadScreen.BakeStep(waits ? _hold.Wait.Done : phase == 2 ? 1f : BakeFraction(phase, n, m), _caption, _skipOpen);
        LoadScreen.Draw(_hold.OverSwap || EngineArtUp(app), _log);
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
        if (!Held && _edgePresent != now || _noticeAt == now || TextRig.Atlas == null || LoadScreen.PanelUp || AreaSwap.Covering) return;
        if (TextRig.ViewportW <= 0 || TextRig.ViewportH <= 0) return;
        _noticeAt = now; _captionPhase = -1;
        LoadScreen.Notice("Compiling shaders…", "Only once: the result is saved for next time", _log);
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
        check.Expect(HoldCanFollow(true, true, 20)
                  && !HoldCanFollow(true, true, 0)
                  && !HoldCanFollow(false, true, 20)
                  && !HoldCanFollow(true, false, 20),
            "HoldCanFollow requires the AreaLoaded observer, baking enabled, and lightmap.hold > 0");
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
        // The hold is a cover: raising it, lifting it and a repeated send never touch the AreaLoaded send, which
        // OnSendAreaLoaded has already forwarded by the time any of them runs.
        ExtenderLog? live = _log; _log = null;   // headless self-check must not pollute cx.log
        SendAreaLoadedFn* savedSlot = _loadedSlot;
        int savedKeyless = _areaKeyless; bool savedStHave = _stHave, savedEdge = _edgePending;
        SendAreaLoadedFn stubFn = &StubAreaLoaded;
        _loadedSlot = &stubFn;
        _hold.StubForwards = 0;
        AreaLoadedSent(canHold: true);
        check.Expect(_hold.StubForwards == 0 && Held && Hold && _skipOpen,
            $"raising the hold must not send AreaLoaded itself, and must open the skip at once (forwards={_hold.StubForwards}, held={Held}, hold={Hold}, skip={_skipOpen})");
        // CoverInput on the live cover: a key lifts it and is left for the engine.
        bool savedSilent = _silentHold; int savedSpent = _hold.SpentButtons;
        _silentHold = false; _hold.SpentButtons = 0;
        check.Expect(!CoverInput(RustHost.LmCoverKey, 0) && !Held, "a key under the cover must lift it and go on to the engine");
        AreaLoadedSent(canHold: true); _silentHold = false;
        check.Expect(CoverInput(RustHost.LmCoverPress, 1) && !Held, "a click on the cover must lift it and be spent");
        check.Expect(CoverInput(RustHost.LmCoverRelease, 1), "the release of a click the cover spent must be spent with it");
        check.Expect(!CoverInput(RustHost.LmCoverRelease, 1) && !CoverInput(RustHost.LmCoverPress, 1) && !CoverInput(RustHost.LmCoverKey, 0),
            "with no cover up every event is the engine's");
        AreaLoadedSent(canHold: true); _silentHold = true;
        check.Expect(!CoverInput(RustHost.LmCoverPress, 1) && !CoverInput(RustHost.LmCoverEscape, 0) && Held,
            "a silent hold draws nothing, so it must take no input and outlive it");
        _silentHold = false;
        check.Expect(CoverInput(RustHost.LmCoverEscape, 0) && !Held, "Escape must lift the cover and be spent");
        AreaLoadedSent(canHold: true);
        Release("selfcheck");
        check.Expect(_hold.StubForwards == 0 && !Held && !Hold,
            $"Release must end the hold without sending AreaLoaded (forwards={_hold.StubForwards}, held={Held}, hold={Hold})");
        bool beforeRepeat = _edgePending;
        SameAreaSent();
        check.Expect(_hold.StubForwards == 0 && !Held && !Hold && _edgePending == beforeRepeat,
            "a repeated send must not reopen the hold or the static light set");
        _silentHold = savedSilent; _hold.SpentButtons = savedSpent;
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
