using System.Numerics;
using System;
using System.Globalization;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Camera;
using CX.Services.Chat;
using CX.Services.Chat.Core;

using CX.Ui;

namespace CX.Services.Nameplate;

/// <summary>
/// The overhead nameplate and chat bubble: one <see cref="Window"/> that draws every world-anchored plate and
/// bubble, four cold hooks that feed it, and the <c>nameplate</c> group read on the frame. Vanilla is suppressed
/// by putting the engine in text-bubble mode 0 (its own supported "Off" setting), which stops it drawing either
/// element while still refreshing every bubble-owning object's projected anchor each tick. Live both ways.
/// </summary>
public sealed unsafe class NameplateService : IExtenderService
{
    private static ExtenderLog? _log;
    private static bool _wasInModule;

    /// <summary>Whether the vanilla text-bubble mode-0 suppression is in force. While it is -- and only while
    /// it is -- the engine refreshes every bubble-owning object's projected screen anchor every tick, which is the
    /// anchor <c>CombatTextService</c> reads. It checks this before swallowing anything, so a stood-down OR
    /// switched-off nameplate feature stands the combat text down with it.</summary>
    public static bool Suppressing => RustHost.NameplateSuppressing();

    /// <summary>The engine's own text-bubble mode as last requested (the ini bind, then the options screen),
    /// never applied while suppressed.</summary>
    internal static int EngineMode
    {
        get => RustHost.NameplateEngineMode();
        set => RustHost.NameplateSetEngineMode(value);
    }

    private static readonly PlateTable _table = new();
    private static Window? _plates;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        NameplateNative.UseLog(log);
        UiCategory.Declare();   // the UI groups declare in panel order whether or not the hooks arm
        NameplateStyleRegistry.Init(log);
        // Every pure piece self-checks BEFORE any stand-down return -- run-demo's only gate.
        SelfCheckGuard.Run("NameplateService", log, () =>
        {
            PlateLayout.SelfCheck(log);
            PlateOptionsApprovedExamples.SelfCheck(log);
            NameplateNative.SelfCheck(log);
            PlateTable.SelfCheck(log);
            NameplateStyleRegistry.SelfCheck(log);
            DrawGateSelfCheck(log);
        });
        Capabilities.Register("nameplate", 1, static () => RustHost.NameplateArmed() && NameplateKnobs.Enabled.V);
        NameplateKnobs.Enabled.Changed += Capabilities.Refresh;

        if (!RustHost.NameplateInit(
                hooks,
                (nuint)(delegate* unmanaged[Cdecl]<nint, byte, void>)&OnRustNotePlate,
                (nuint)(delegate* unmanaged[Cdecl]<nint, byte, byte*, nuint, float, int, void>)&OnRustNoteBubble,
                (nuint)(delegate* unmanaged[Cdecl]<void>)&OnRustDismissBubbles))
            return;

        if (!BandWords.Install(hooks))
            log.Info("NameplateService: a TLK or rules hook did not install -- band captions may lag a server's TLK or 2da change");

        _plates = NewWindow();
        NameplateKnobs.G.Status = Status;
    }

    /// <summary>The one window every plate and chat bubble draws in, under the game's panels and every CX window.
    /// It has no hit-test override: a plate must never answer <see cref="UiHost.HitTest"/> (<see cref="OnPlateClick"/>).</summary>
    internal static Window NewWindow()
    {
        var w = new Window(0, 0, 0, 0)
        {
            Focusable = false,
            Layer = UiLayer.UnderGui,
            DrawContent = static () => { long t = FrameZones.Now; Draw(); FrameZones.Add(FrameZones.Zone.Plates, t); },
            OnMouseButton = OnPlateClick,
        };
        UiHost.SendToBack(w);
        return w;
    }

    // ---- Rust hook callbacks -----------------------------------------------------------------

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustNotePlate(nint obj, byte type)
    {
        try { _table.Note(obj, type); }
        catch (Exception e) { _log?.Info($"[nameplate] plate note fault: {e.GetType().Name}"); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustNoteBubble(nint obj, byte type, byte* textPtr, nuint textLen, float decaySec, int channel)
    {
        try
        {
            string text = RustHost.DecodeLatin1Bytes(textPtr, textLen);
            _table.NoteBubble(obj, type, text, decaySec, channel, Environment.TickCount64);
        }
        catch (Exception e) { _log?.Info($"[nameplate] bubble note fault: {e.GetType().Name}"); }
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnRustDismissBubbles()
    {
        try { _table.NoteDismissBubbles(); }
        catch (Exception e) { _log?.Info($"[nameplate] bubble dismiss fault: {e.GetType().Name}"); }
    }

    // ---- the per-frame draw ------------------------------------------------------------------

    /// <summary>Plate/bubble geometry, reused. Doubling is a guard, not a path.</summary>
    private static float[] _verts = new float[8192];

    private static readonly float[] _boxX = new float[PlateTable.MaxEntries];
    private static readonly float[] _boxY = new float[PlateTable.MaxEntries];
    private static readonly float[] _boxW = new float[PlateTable.MaxEntries];
    private static readonly float[] _boxH = new float[PlateTable.MaxEntries];
    private static readonly float[] _boxA = new float[PlateTable.MaxEntries];
    /// <summary>Where <c>Place</c> put each box, before separation and before the slide residual. Kept so the
    /// push can be measured on its own and absorbed into the residual rather than teleporting the box.</summary>
    private static readonly float[] _boxBaseY = new float[PlateTable.MaxEntries];
    private static readonly long[] _boxKey = new long[PlateTable.MaxEntries];
    private static readonly uint[] _boxId = new uint[PlateTable.MaxEntries];
    private static readonly bool[] _boxIn = new bool[PlateTable.MaxEntries];
    /// <summary>Height and width of the plate stacked under a bubble (<c>nameplate.whiletalking</c>); 0 = none. The
    /// bubble leaves to that plate what it already shows (<see cref="UseCard"/>).</summary>
    private static readonly float[] _boxStackH = new float[PlateTable.MaxEntries];
    private static readonly float[] _boxPlateW = new float[PlateTable.MaxEntries];
    private static readonly int[] _boxOrder = new int[PlateTable.MaxEntries];

    /// <summary>One clickable plate, published for the input thread.</summary>
    private struct Hit { public float X, Y, W, H; public string Name; public uint Id; }

    /// <summary>Double-buffered so the render thread can publish without allocating and the input thread
    /// never reads a half-written array. A torn read across the flip costs one stale rect, nothing worse.</summary>
    private static readonly Hit[][] _hits = { new Hit[PlateTable.MaxEntries], new Hit[PlateTable.MaxEntries] };
    private static readonly int[] _hitCount = new int[2];
    private static volatile int _hitCur;

    private const int MaxPortraitsPerFrame = 32;

    /// <summary>The frame's emitted plates as vertex ranges: where each one's vertices end in <c>_verts</c>, which visible
    /// entry it is, and the plate each queued portrait belongs to. Refilled by every draw.</summary>
    private sealed class SpanState
    {
        public readonly int[] End = new int[PlateTable.MaxEntries], Entry = new int[PlateTable.MaxEntries];
        public readonly int[] PortraitOf = new int[MaxPortraitsPerFrame];
        public int N;
    }

    private static readonly SpanState _spans = new();

    private struct SkinBox { public float X0, Y0, X1, Y1; public uint Tint; public int Span; }

    /// <summary>Lifetime owner for themed box chrome: native nine-slice skin, exterior drop-shadow vertices, and
    /// per-span skin rects so each creature's chrome flushes under its own depth-occlusion anchor.</summary>
    private sealed class DrawChromeState
    {
        public readonly ThemedSkin Skin = new();
        public float[] ShadowVerts = new float[2048];
        public int ShadowN;
        public readonly int[] ShadowEnd = new int[PlateTable.MaxEntries];
        public readonly SkinBox[] SkinBoxes = new SkinBox[PlateTable.MaxEntries * 5];
        public int SkinBoxCount;
    }

    private static readonly DrawChromeState _chrome = new();

    /// <summary>The world point a plate's scene test reads: mid-body over the object's feet.</summary>
    private const float AnchorLiftM = 1f;

    /// <summary>Anchor the draws below to visible entry <paramref name="i"/>'s creature, shown at its plate anchor.</summary>
    private static void Anchor(int i, float hidden)
    {
        PlateTable.Entry e = _table.Visible[i];
        if (!e.HasWorld || hidden >= 1f) { TextRig.Unanchor(); return; }
        TextRig.Anchor(e.World + new System.Numerics.Vector3(0f, 0f, AnchorLiftM), e.AnchorX, e.AnchorY, hidden);
    }
    private static readonly string[] _portraitRef = new string[MaxPortraitsPerFrame];
    private static readonly float[] _portraitRect = new float[MaxPortraitsPerFrame * 5];   // x,y,w,h,alpha

    /// <summary>The entry being measured or emitted: its style's halo offsets (<see cref="TextStyle.HaloOffsets"/>) and
    /// the key its wraps are cached under (<see cref="TextStyle.Stamp"/>), set by <see cref="Use"/>. Render thread only.</summary>
    private static readonly float[] _haloOff = new float[TextStyle.MaxHaloFloats];
    private static int _haloN, _wrapKey;

    /// <summary>Point the measure / emit helpers at a plate's or a bubble's text style.</summary>
    private static void Use(TextStyle s) { _haloN = TextStyle.HaloOffsets(s.HaloPx, _haloOff).Length; _wrapKey = s.Stamp; }

    /// <summary>The emitted entry's glyph bodies, held back while its halos go straight into <see cref="_verts"/> and
    /// appended by <see cref="FlushBodies"/> once it is done: every halo of a plate or bubble lies under every glyph of it.</summary>
    private static float[] _bodies = new float[4096];
    private static int _bn;

    /// <summary>Vertical gap between a bubble box and the one queued above it, design px.</summary>
    private const float BubbleGapPx = 2f;
    /// <summary>Gap between two queued lines inside one speech card, design px -- wider than
    /// <see cref="BubbleGapPx"/>, since no box edge separates them there.</summary>
    private const float CardParaGapPx = 4f;
    /// <summary>Vertical clearance the separation pass leaves between two overlapping boxes, design px.</summary>
    private const float SeparationGapPx = 2f;
    /// <summary>How far below its resting place a new plate/bubble starts, design px. It eases up from there
    /// while the entry fades in; the same residual absorbs a box that grows under a newer line.</summary>
    private const float SlideUpPx = 14f;

    /// <summary>Monotonic clock the animation deltas come off -- <c>Environment.TickCount64</c>, the only
    /// dt source the framework has. Primed on the first drawn frame so a long load is not a 30s step.</summary>
    private static long _animClockMs;
    private static bool _animPrimed;

    /// <summary>Set by the <c>nameplate.probe</c> button; the next drawn frame dumps one line per tracked entry
    /// and clears it. Cold by construction -- one press, one dump.</summary>
    private static volatile bool _probe;

    /// <summary>The <c>probe</c> button's press.</summary>
    internal static void ArmProbe() => _probe = true;

    /// <summary><see cref="DrawGate"/>'s answer, the values of <c>cx_core::services::nameplate::GATE_*</c>.</summary>
    internal enum Gate : byte { Hidden, Bubbles, All }

    /// <summary>What may draw over the world this frame. Vanilla <c>CGuiInGame::ToggleOff</c> (<c>H</c>) hides HUD
    /// panels without suppressing per-object hover tooltips, so plates stay visible while in-world with the HUD
    /// hidden. Menus and photo mode hide everything; a cutscene hides the plates and keeps the chat bubbles, which
    /// are its spoken lines.</summary>
    internal static Gate DrawGate(bool inGame, bool inWorld, bool optionsOpen, bool freeCam, bool cutscene)
        => (Gate)RustHost.NameplateDrawGate(inGame, inWorld, optionsOpen, freeCam, cutscene);

    internal static void DrawGateSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "NameplateService.DrawGateSelfCheck");
        check.Expect(DrawGate(inGame: true, inWorld: true, optionsOpen: false, freeCam: false, cutscene: false) == Gate.All,
            "draws normally in-game with HUD visible");
        check.Expect(DrawGate(inGame: false, inWorld: true, optionsOpen: false, freeCam: false, cutscene: false) == Gate.All,
            "still draws object hover plates when HUD is hidden via H (inGame=false, inWorld=true)");
        check.Expect(DrawGate(inGame: false, inWorld: false, optionsOpen: false, freeCam: false, cutscene: false) == Gate.Hidden,
            "hidden on main menu / loading screen / options sub-panels");
        check.Expect(DrawGate(inGame: false, inWorld: true, optionsOpen: true, freeCam: false, cutscene: false) == Gate.Hidden,
            "hidden while ESC/options panel is open");
        check.Expect(DrawGate(inGame: false, inWorld: true, optionsOpen: false, freeCam: true, cutscene: false) == Gate.Hidden,
            "hidden while photo mode is active");
        check.Expect(DrawGate(inGame: false, inWorld: true, optionsOpen: false, freeCam: false, cutscene: true) == Gate.Bubbles,
            "a cutscene keeps its chat bubbles and hides the plates");
        check.Expect(DrawGate(inGame: false, inWorld: true, optionsOpen: true, freeCam: false, cutscene: true) == Gate.Hidden,
            "a menu open in a cutscene hides the bubbles too");

        bool prevWorld = GameGate.InWorld;
        try
        {
            GameGate.InWorld = true;
            check.Expect(GameGate.InWorld, "GameGate.InWorld round-trips true through Rust host");
            GameGate.InWorld = false;
            check.Expect(!GameGate.InWorld, "GameGate.InWorld round-trips false through Rust host");
        }
        finally { GameGate.InWorld = prevWorld; }
        log.Info(check.Ok ? "NameplateService.DrawGateSelfCheck: passed" : "NameplateService.DrawGateSelfCheck: FAILED");
    }

    private static void Draw()
    {
        bool inModule = GameGate.InModule;
        if (_wasInModule && !inModule) _table.Clear();
        if (_wasInModule != inModule) BandWords.Stale();
        _wasInModule = inModule;

        if (!RustHost.NameplateArmed()) return;
        bool want = NameplateKnobs.Enabled.V;
        if (want != RustHost.NameplateSuppressing()) ApplyMaster(want);
        BandWords.Refresh();

        int queue = NameplateKnobs.Queue.V;
        float animMs = RustHost.NameplateEffectiveAnim(NameplateKnobs.Anim.V, UiMotion.ModeByte);
        _table.Retitle(NameplateKnobs.Titles.V);
        _table.Drain(queue, animMs);   // BEFORE every early return below: the hook ring is fixed-size

        _hitCount[_hitCur ^ 1] = 0;
        Gate gate = DrawGate(GameGate.InGame, GameGate.InWorld, GameGate.OptionsOpen,
                             PhotoModeService.Active, RustHost.UiCutsceneMode());
        if (gate == Gate.Hidden) { Publish(0); return; }
        bool plates = gate == Gate.All;
        GlyphAtlas? atlas = TextRig.Atlas;
        if (atlas == null || !want) { Publish(0); return; }

        float vpW = TextRig.ViewportW, vpH = TextRig.ViewportH;
        long now = Environment.TickCount64;
        long dt = _animPrimed ? now - _animClockMs : 0L;
        _animClockMs = now; _animPrimed = true;
        _table.Refresh(now, dt, animMs, NameplateKnobs.MaxDist.V, NameplateKnobs.FadeDist.V, queue, vpW, vpH, plates);
        if (_probe) { _probe = false; Probe(vpW, vpH); }

        int count = _table.VisibleCount;
        if (count == 0) { Publish(0); return; }

        float scale = Metrics.Scale;
        GlyphAtlas plate = NameplateKnobs.Plate.Face(atlas)!, bubble = NameplateKnobs.Bubble.Face(atlas)!;
        bool portraits = NameplateKnobs.Portraits.V;
        bool background = NameplateKnobs.Background.V;
        bool stackPlate = plates && NameplateKnobs.WhileTalking.V;
        bool apart = NameplateKnobs.Apart.V;

        Skin? skin = null;
        if (background && NameplateStyleRegistry.WantsNative())
        {
            skin = _chrome.Skin.ArmOnly(_log);
            if (skin == null && _chrome.Skin.Raw.Arm(_log, ""))
                skin = _chrome.Skin.Raw;
            skin?.Begin();
        }
        RustResolvedNameplateStyle style = NameplateStyleRegistry.Resolve(skin != null);

        // Pass 1: measure and place every box at its anchor. The slide residual is NOT folded in yet -- it is
        // applied after separation, so a box easing into place cannot perturb the overlap tests.
        for (int i = 0; i < count; i++)
        {
            PlateTable.Entry e = _table.Visible[i];
            float w, h, stackH = 0f;
            if (e.ShowBubble)
            {
                bool stacked = stackPlate && e.Plated && PlateHasContent(e);
                Use(NameplateKnobs.Bubble);
                MeasureBubble(e, bubble, scale, bubble.LineHeight, stacked, background, in style, out w, out h);
                if (stacked)
                {
                    Use(NameplateKnobs.Plate);
                    MeasurePlate(e, plate, scale, plate.LineHeight, portraits, in style, out float pw, out stackH);
                    _boxPlateW[i] = pw;
                    if (pw > w) w = pw;
                    h += stackH;
                }
            }
            else { Use(NameplateKnobs.Plate); MeasurePlate(e, plate, scale, plate.LineHeight, portraits, in style, out w, out h); }
            _boxStackH[i] = stackH;
            PlateLayout.Place(e.AnchorX, e.AnchorY, w, h, vpW, vpH, out _boxX[i], out _boxBaseY[i]);
            // A newcomer starts a slide below its place; afterwards, GROWTH of the box (a newer line queued
            // beneath the older ones) pushes the top edge up, and feeding that delta back into the residual
            // makes the older lines EASE to the new offset instead of jumping to it. Shrink is deliberately
            // NOT absorbed: the box's bottom is pinned to the anchor, so when the oldest line expires every
            // surviving line stays exactly where it was and there is no displacement to animate.
            bool landed = stackH > 0f && !e.LastBubble;
            if (e.AnimNew) { e.AnimNew = false; e.YOff = animMs > 0f ? SlideUpPx * scale : 0f; }
            else if (!landed && e.LastH > 0f && h > e.LastH) e.YOff += animMs > 0f ? h - e.LastH : 0f;
            else if (e.ShowBubble && stackH < e.LastStackH) e.YOff -= animMs > 0f ? e.LastStackH - stackH : 0f;
            e.LastH = h; e.LastStackH = stackH; e.LastBubble = e.ShowBubble;
            _boxY[i] = _boxBaseY[i];
            _boxW[i] = w; _boxH[i] = h;
            _boxKey[i] = e.SortKey;
            _boxId[i] = e.Id;
            _boxIn[i] = PlateLayout.TakesPart(e.FadingOut, e.ShowBubble, apart);
            // The bubble's own fade is now PER LINE (PlateTable.ExpireLines), applied inside EmitBubble; all the
            // box alpha still owes it is the "no line left to draw" cut.
            _boxA[i] = e.DistanceFade * e.Alpha * (e.ShowBubble && e.TopLine < 0 ? 0f : 1f);
            if (e.ShowBubble && !PlateLayout.Reaches(e.AnchorX, e.AnchorY, w, h, vpW, vpH))
            { _boxA[i] = 0f; _boxIn[i] = false; }
        }

        int sepCount = PlateLayout.OrderByRecency(_boxOrder, _boxKey, _boxId, _boxIn, count);
        PlateLayout.Separate(_boxX, _boxY, _boxW, _boxH, _boxOrder, sepCount, SeparationGapPx * scale, vpH);

        // Absorb whatever the push changed by into the slide residual, then draw at placed + push + residual.
        // A FADING box keeps the push it last had, so it fades where it stands rather than sliding back down to
        // its bare anchor as the stack it belonged to dissolves around it. A plate that stopped stacking eases back.
        for (int i = 0; i < count; i++)
        {
            PlateTable.Entry e = _table.Visible[i];
            if (!e.FadingOut) PlateLayout.AbsorbPush(ref e.YOff, ref e.LastPush, _boxY[i] - _boxBaseY[i]);
            if (animMs <= 0f) e.YOff = 0f;
            _boxY[i] = _boxBaseY[i] + e.LastPush + e.YOff;
            if (vpH <= 0f) continue;
            float maxY = vpH - _boxH[i];
            if (_boxY[i] > maxY) _boxY[i] = maxY;
            if (_boxY[i] < 0f) _boxY[i] = 0f;
        }

        // Pass 2: emit. Order of emission IS draw order (no depth), so chrome before text.
        int n = 0, pn = 0;
        _spans.N = 0;
        _chrome.ShadowN = 0;
        _chrome.SkinBoxCount = 0;
        float su = atlas.SolidU, sv = atlas.SolidV;
        int hitN = 0;
        Hit[] hits = _hits[_hitCur ^ 1];
        for (int i = 0; i < count; i++)
        {
            PlateTable.Entry e = _table.Visible[i];
            float a = _boxA[i];
            if (a <= 0f) continue;
            if (!e.ShowBubble && !PlateHasContent(e)) continue;
            float stackH = _boxStackH[i];
            if (e.ShowBubble)
            {
                Use(NameplateKnobs.Bubble);
                EmitBubble(ref n, ref pn, su, sv, bubble, e, _boxX[i], _boxY[i], _boxW[i], a, scale, bubble.LineHeight,
                           background, stackH > 0f, in style);
                if (stackH > 0f)
                {
                    FlushBodies(ref n);
                    Use(NameplateKnobs.Plate);
                    EmitPlate(ref n, ref pn, su, sv, plate, e, _boxX[i] + (_boxW[i] - _boxPlateW[i]) * 0.5f,
                              _boxY[i] + _boxH[i] - stackH, a, scale, plate.LineHeight, portraits, background,
                              in style, hits, ref hitN);
                }
            }
            else
            {
                Use(NameplateKnobs.Plate);
                EmitPlate(ref n, ref pn, su, sv, plate, e, _boxX[i], _boxY[i], a, scale, plate.LineHeight, portraits,
                          background, in style, hits, ref hitN);
            }
            FlushBodies(ref n);
            _chrome.ShadowEnd[_spans.N] = _chrome.ShadowN;
            _spans.End[_spans.N] = n; _spans.Entry[_spans.N++] = i;
        }

        float hidden = NameplateKnobs.BehindWalls.V / 100f;
        int skinIdx = 0;
        for (int k = 0, from = 0, sFrom = 0, p = 0; k < _spans.N; from = _spans.End[k], sFrom = _chrome.ShadowEnd[k], k++)
        {
            Anchor(_spans.Entry[k], hidden);
            int sEnd = _chrome.ShadowEnd[k];
            if (sEnd > sFrom)
                TextRig.DrawBatch(_chrome.ShadowVerts.AsSpan(sFrom, sEnd - sFrom), (sEnd - sFrom) / VertexBatch.Floats);
            if (skin != null && skinIdx < _chrome.SkinBoxCount && _chrome.SkinBoxes[skinIdx].Span == k)
            {
                skin.ClearBatches();
                while (skinIdx < _chrome.SkinBoxCount && _chrome.SkinBoxes[skinIdx].Span == k)
                {
                    SkinBox sb = _chrome.SkinBoxes[skinIdx++];
                    skin.Draw(NativeChrome.Frame, sb.X0, sb.Y0, sb.X1, sb.Y1, sb.Tint);
                }
                skin.Flush();
            }
            int end = _spans.End[k];
            if (end > from) TextRig.DrawBatch(_verts.AsSpan(from, end - from), (end - from) / VertexBatch.Floats);
            int pEnd = PlateLayout.PortraitEnd(_spans.PortraitOf, pn, p, k);
            if (pEnd > p) DrawPortraits(p, pEnd);
            p = pEnd;
        }
        TextRig.Unanchor();
        Publish(hitN);
    }

    /// <summary>The master's edge, on the frame (the one thread the bubble mode is written from): on = text-bubble mode 0 and
    /// the table starts empty, so every entry is re-noted through the hooks and its anchor unfrozen; off = the
    /// engine's own mode back (one cold <c>ReloadModel</c> walk) and the table dropped, since nothing would keep
    /// its entries' anchors fresh.</summary>
    private static void ApplyMaster(bool on)
    {
        RustHost.NameplateApplyMaster(on);
        _table.Clear();
    }

    /// <summary>COLD, one shot per probe press: every term of the anchor conversion, so a residual
    /// offset can be settled from a single log rather than another disassembly session. Logs the raw
    /// bubble-anchor floats, what they converted to, both viewports, the GUI scale, and the
    /// behind-camera dot product for every tracked slot -- including the ones the frame gates rejected.</summary>
    private static void Probe(float vpW, float vpH)
    {
        ExtenderLog? log = _log;
        if (log == null) return;

        bool hasRect = NameplateNative.ViewportRect(out float rx, out float ry, out float rw, out float rh);
        bool hasCamRect = NameplateNative.CameraViewportRect(out float mx, out float my, out float mw, out float mh);
        bool hasGl = NameplateNative.GlViewportRect(out float gx, out float gy, out float gw, out float gh);
        bool hasCam = NameplateNative.CameraPosition(out float cx, out float cy, out float cz);
        bool hasFwd = NameplateNative.CameraForward(out float fx, out float fy, out float fz);
        float gui = Metrics.GameUiScale;

        log.Info($"[nameplate probe] draw={vpW}x{vpH} used={(hasRect ? "" : "MISSING ")}({rx},{ry},{rw},{rh}) "
               + $"camvp={(hasCamRect ? "" : "MISSING ")}({mx},{my},{mw},{mh}) "
               + $"glvp={(hasGl ? "" : "MISSING ")}({gx},{gy},{gw},{gh}) "
               + $"guiscale={gui.ToString("F3", CultureInfo.InvariantCulture)} "
               + $"campos={(hasCam ? $"({cx},{cy},{cz})" : "MISSING")} "
               + $"camfwd={(hasFwd ? $"({fx},{fy},{fz})" : "MISSING")} visible={_table.VisibleCount}");

        PlateTable.Entry[] all = _table.Entries;
        for (int i = 0; i < all.Length; i++)
        {
            PlateTable.Entry e = all[i];
            if (!e.Used) continue;
            IntPtr obj = NameplateNative.GameObject(e.Id);
            if (obj == IntPtr.Zero) { log.Info($"[nameplate probe] id=0x{e.Id:x} <no live object>"); continue; }
            if (!NameplateNative.AnchorRaw(obj, out float ax, out float ay))
            { log.Info($"[nameplate probe] id=0x{e.Id:x} <no bubble>"); continue; }

            PlateLayout.ToDrawSpace(ax, ay, rx, ry, rw, rh, gui, vpW, vpH, out float dx2, out float dy2);
            NameplateNative.Position(obj, out float ox, out float oy, out float oz);
            float dot = hasCam && hasFwd ? (ox - cx) * fx + (oy - cy) * fy + (oz - cz) * fz : float.NaN;
            log.Info($"[nameplate probe] id=0x{e.Id:x} type={e.Type} name='{e.Name}' "
                   + $"raw=({ax},{ay}) draw=({dx2},{dy2}) world=({ox},{oy},{oz}) "
                   + $"fwddot={dot.ToString("F2", CultureInfo.InvariantCulture)} "
                   + $"dist={e.Distance.ToString("F1", CultureInfo.InvariantCulture)} "
                   + $"alpha={e.Alpha.ToString("F2", CultureInfo.InvariantCulture)} "
                   + $"yoff={e.YOff.ToString("F1", CultureInfo.InvariantCulture)} "
                   + $"plated={e.Plated} bubble={e.ShowBubble} alive={e.Alive} band={e.Damage} "
                   + $"ovmode={e.OverrideMode} ovparas={e.ParaCount} ov='{e.OverrideText.Replace("\n", "\\n")}'");
        }
    }

    private static void Publish(int count)
    {
        int back = _hitCur ^ 1;
        _hitCount[back] = count;
        _hitCur = back;
    }

    // ---- measurement -------------------------------------------------------------------------

    private static float MeasureRunes(GlyphAtlas atlas, ReadOnlySpan<char> s)
    {
        float w = 0f;
        foreach (Rune r in s.EnumerateRunes()) w += atlas.AdvanceOf(r);
        return w;
    }

    /// <summary>Width of one wrapped name line, the ellipsis included on the last line of a name the wrap had
    /// to cut. Hot, but the ellipsis measure only happens on a cut name.</summary>
    private static float NameLineW(PlateTable.Entry e, GlyphAtlas atlas, int i, int lines)
    {
        float w = MeasureRunes(atlas, e.Name.AsSpan(e.NameStart[i], e.NameLen[i]));
        if (e.NameTruncated && i == lines - 1) w += MeasureRunes(atlas, PlateTable.Ellipsis);
        return w;
    }

    /// <summary>Widest of the entry's name lines, and how many there are. The single funnel through which the
    /// name acquires its wrap: <c>EnsureNameWrap</c> is cold-on-change (keyed on width + atlas epoch + scale),
    /// so a steady frame is three compares and the measure walks preallocated spans, allocating nothing.</summary>
    private static float MeasureName(PlateTable.Entry e, GlyphAtlas atlas, float maxW, out int lines)
    {
        PlateTable.EnsureNameWrap(e, atlas.AdvanceOfCached, maxW, _wrapKey);
        lines = e.NameLineCount;
        float w = 0f;
        for (int i = 0; i < lines; i++)
        {
            float lw = NameLineW(e, atlas, i, lines);
            if (lw > w) w = lw;
        }
        return w;
    }

    private static bool PlateHasContent(PlateTable.Entry e)
    {
        bool hasBand = NameplateKnobs.HealthBand.V && e.Damage >= 0
                       && PlateLayout.BandText(BandWords.Current, e.Damage).Length != 0;
        return PlateLayout.HasContent(e.Name.Length != 0, hasBand, e.OverrideMode, e.ParaCount);
    }

    /// <summary>The max width a plate name column and a bubble box share -- one knob, <c>nameplate.width</c>.</summary>
    private static float TextMaxW(float scale) => NameplateKnobs.Width.V * scale;

    private static void MeasurePlate(PlateTable.Entry e, GlyphAtlas atlas, float scale, float lineH,
                                     bool portraits, in RustResolvedNameplateStyle style, out float w, out float h)
    {
        bool band = NameplateKnobs.HealthBand.V && e.Damage >= 0;
        string bandText = band ? PlateLayout.BandText(BandWords.Current, e.Damage) : "";
        bool hasBandText = bandText.Length != 0;
        float nameW = MeasureName(e, atlas, TextMaxW(scale), out int nameLines);
        float bandW = hasBandText ? MeasureRunes(atlas, bandText) : 0f;
        bool portrait = portraits && e.PortraitResref.Length != 0;
        OverrideLayout ov = LayoutOverride(e, atlas, scale, nameLines, band, hasBandText, bandW);
        PlateMetrics m = PlateLayout.Measure(ov.ShowName ? nameW : 0f, ov.ShowName ? nameLines : 0,
                                             bandW, portrait, ov.ShowBand, lineH, scale,
                                             ov.PreLines, ov.PostLines, ov.ExtraW,
                                             style.Pad, style.PortraitGap);
        w = m.W; h = m.H;
    }

    /// <param name="stacked">a nameplate is stacked under this bubble (<see cref="UseCard"/>).</param>
    private static void MeasureBubble(PlateTable.Entry e, GlyphAtlas atlas, float scale, float lineH, bool stacked,
                                      bool background, in RustResolvedNameplateStyle style, out float w, out float h)
    {
        if (UseCard(e, stacked, out bool name, out bool portrait))
        {
            CardMetrics m = MeasureCardOf(e, atlas, scale, lineH, name, portrait, background, in style);
            w = m.W; h = m.H + TailH(scale, background, in style);
            return;
        }
        float pad = style.BubblePad * scale, gap = BubbleGapPx * scale;
        float maxW = TextMaxW(scale);
        w = 0f; h = 0f;
        for (int i = 0; i < e.LineCount; i++)
        {
            PlateTable.BubbleLine ln = e.Lines[i];
            PlateTable.EnsureWrap(ln, atlas, maxW, _wrapKey, NameplateKnobs.Lines.V);
            float bw = ln.WrapPixelW + pad * 2f;
            if (bw > w) w = bw;
            h += ln.SpanCount * lineH + pad * 2f + (i > 0 ? gap : 0f);
        }
        if (w <= 0f) w = pad * 2f;
        if (h <= 0f) h = lineH + pad * 2f;
        h += TailH(scale, background, in style);   // the band the tail hangs into; the box's own bottom edge stops above it
    }

    /// <summary>Whether this bubble draws as a speech card, and with which parts (<see cref="PlateLayout.CardParts"/>).</summary>
    private static bool UseCard(PlateTable.Entry e, bool stacked, out bool name, out bool portrait)
        => PlateLayout.CardParts(NameplateKnobs.Speaker.V, stacked, NameplateKnobs.Portraits.V, e.Name.Length != 0,
                                 e.PortraitResref.Length != 0, out name, out portrait);

    private static float CardNameGapPx(bool background, in RustResolvedNameplateStyle style)
        => background && style.DividerThick > 0f && (style.DividerRgba & 0xFFu) != 0 ? style.DividerThick + 4f : 2f;

    /// <summary>Wrap every queued line -- past the engine's <c>"[speaker]: "</c> prefix when the header already names
    /// the speaker -- and lay the card out around the widest of them and the header. The header is the plate's own
    /// name wrap (same lines, same cache), so a "name + title" name keeps both lines.</summary>
    private static CardMetrics MeasureCardOf(PlateTable.Entry e, GlyphAtlas atlas, float scale, float lineH,
                                             bool name, bool portrait, bool background, in RustResolvedNameplateStyle style)
    {
        float maxW = TextMaxW(scale), gap = CardParaGapPx * scale, bodyH = 0f;
        int nameLines = 0;
        float textW = name ? MeasureName(e, atlas, maxW, out nameLines) : 0f;
        for (int i = 0; i < e.LineCount; i++)
        {
            PlateTable.BubbleLine ln = e.Lines[i];
            PlateTable.EnsureWrap(ln, atlas, maxW, _wrapKey, NameplateKnobs.Lines.V, name ? ln.Prefix : 0);
            if (ln.WrapPixelW > textW) textW = ln.WrapPixelW;
            bodyH += ln.SpanCount * lineH + (i > 0 ? gap : 0f);
        }
        return PlateLayout.MeasureCard(textW, bodyH, nameLines, portrait ? NameplateKnobs.PortraitLines.V : 0, lineH,
                                       style.BubblePad * scale, scale, style.PortraitGap, CardNameGapPx(background, in style));
    }

    /// <summary>The chrome the speech tail needs, or 0 when there is no box for it to hang off (the background
    /// turned off or <c>tailh = 0</c>). A plate never gets one -- it is a label, not speech.</summary>
    private static float TailH(float scale, bool background, in RustResolvedNameplateStyle style)
        => background && style.TailH > 0f ? style.TailH * scale : 0f;

    // ---- emit --------------------------------------------------------------------------------

    private static void Grow(int need)
    {
        while (need > _verts.Length) Array.Resize(ref _verts, _verts.Length * 2);
    }

    private static void GrowBuf(ref float[] buf, int need)
    {
        while (need > buf.Length) Array.Resize(ref buf, buf.Length * 2);
    }

    private static void VtxBuf(float[] q, ref int n, float x, float y, float u, float v,
                               float r, float g, float b, float a)
    { q[n++] = x; q[n++] = y; q[n++] = u; q[n++] = v; q[n++] = r; q[n++] = g; q[n++] = b; q[n++] = a; }

    private static void Vtx(ref int n, float x, float y, float u, float v,
                            float r, float g, float b, float a)
    { float[] q = _verts; q[n++] = x; q[n++] = y; q[n++] = u; q[n++] = v; q[n++] = r; q[n++] = g; q[n++] = b; q[n++] = a; }

    private static void EmitRect(ref int n, float su, float sv, float x0, float y0, float x1, float y1,
                                 float r, float g, float b, float a)
    {
        if (x1 <= x0 || y1 <= y0 || a <= 0f) return;
        Grow(n + 6 * VertexBatch.Floats);
        Vtx(ref n, x0, y0, su, sv, r, g, b, a); Vtx(ref n, x1, y0, su, sv, r, g, b, a); Vtx(ref n, x1, y1, su, sv, r, g, b, a);
        Vtx(ref n, x0, y0, su, sv, r, g, b, a); Vtx(ref n, x1, y1, su, sv, r, g, b, a); Vtx(ref n, x0, y1, su, sv, r, g, b, a);
    }

    private static void EmitGradRectBuf(ref float[] buf, ref int n, float su, float sv,
                                        float x0, float y0, float x1, float y1,
                                        (float r, float g, float b, float a) tl,
                                        (float r, float g, float b, float a) tr,
                                        (float r, float g, float b, float a) br,
                                        (float r, float g, float b, float a) bl)
    {
        if (x1 <= x0 || y1 <= y0) return;
        GrowBuf(ref buf, n + 6 * VertexBatch.Floats);
        VtxBuf(buf, ref n, x0, y0, su, sv, tl.r, tl.g, tl.b, tl.a);
        VtxBuf(buf, ref n, x1, y0, su, sv, tr.r, tr.g, tr.b, tr.a);
        VtxBuf(buf, ref n, x1, y1, su, sv, br.r, br.g, br.b, br.a);
        VtxBuf(buf, ref n, x0, y0, su, sv, tl.r, tl.g, tl.b, tl.a);
        VtxBuf(buf, ref n, x1, y1, su, sv, br.r, br.g, br.b, br.a);
        VtxBuf(buf, ref n, x0, y1, su, sv, bl.r, bl.g, bl.b, bl.a);
    }

    private static void EmitRgbaRect(ref int n, float su, float sv, float x0, float y0, float x1, float y1,
                                     uint rgba, float alphaMul)
    {
        (float r, float g, float b, float ca) = RustHost.UiChromeRgbaToFloats(rgba);
        EmitRect(ref n, su, sv, x0, y0, x1, y1, r, g, b, ca * alphaMul);
    }

    private static void EmitSolidQuad(ref int n, float su, float sv,
                                      float x0, float y0, float x1, float y1, float x2, float y2, float x3, float y3,
                                      float r, float g, float b, float a)
    {
        if (a <= 0f) return;
        Grow(n + 6 * VertexBatch.Floats);
        Vtx(ref n, x0, y0, su, sv, r, g, b, a); Vtx(ref n, x1, y1, su, sv, r, g, b, a); Vtx(ref n, x2, y2, su, sv, r, g, b, a);
        Vtx(ref n, x0, y0, su, sv, r, g, b, a); Vtx(ref n, x2, y2, su, sv, r, g, b, a); Vtx(ref n, x3, y3, su, sv, r, g, b, a);
    }

    private static uint MixRgba(uint a, uint b, float t)
    {
        t = Math.Clamp(t, 0f, 1f);
        float u = 1f - t;
        uint r = (uint)(((a >> 24) & 0xFFu) * u + ((b >> 24) & 0xFFu) * t);
        uint g = (uint)(((a >> 16) & 0xFFu) * u + ((b >> 16) & 0xFFu) * t);
        uint bl = (uint)(((a >> 8) & 0xFFu) * u + ((b >> 8) & 0xFFu) * t);
        uint al = (uint)((a & 0xFFu) * u + (b & 0xFFu) * t);
        return (r << 24) | (g << 16) | (bl << 8) | al;
    }

    /// <summary>Emit themed box chrome (exterior drop shadow, native nine-slice or flat/gradient fill, split border,
    /// subtle raised bevel, and optional decorative corners). Zero allocations.</summary>
    private static void EmitBoxChrome(ref int n, float su, float sv, float x0, float y0, float x1, float y1,
                                      float a, float scale, in RustResolvedNameplateStyle style,
                                      bool isBubble, bool hasTail, float tailBaseL, float tailBaseR)
    {
        if (a <= 0f || x1 <= x0 || y1 <= y0) return;

        // 1. Exterior drop shadow (strictly outside the box; submitted before native skin and flat fills).
        if (style.Shadow != 0 && style.ShadowSpread > 0f)
        {
            Span<RustShadowStrip> strips = stackalloc RustShadowStrip[3];
            int sc = RustHost.UiChromeDropShadowPlan(x0, y0, x1, y1, float.MaxValue, float.MaxValue,
                                                     a, style.ShadowSpread, scale, strips);
            for (int i = 0; i < sc; i++)
            {
                ref readonly RustShadowStrip s = ref strips[i];
                EmitGradRectBuf(ref _chrome.ShadowVerts, ref _chrome.ShadowN, su, sv,
                                s.X0, s.Y0, s.X1, s.Y1,
                                (0f, 0f, 0f, s.TlA), (0f, 0f, 0f, s.TrA),
                                (0f, 0f, 0f, s.BrA), (0f, 0f, 0f, s.BlA));
            }
        }

        // 2. Box fill + border + bevel.
        if (style.EffectiveLook == NameplateStyleRegistry.LookNative)
        {
            if (_chrome.SkinBoxCount < _chrome.SkinBoxes.Length)
                _chrome.SkinBoxes[_chrome.SkinBoxCount++] = new SkinBox
                {
                    X0 = x0, Y0 = y0, X1 = x1, Y1 = y1,
                    Tint = NativeChrome.White(style.BgOpacity * a),
                    Span = _spans.N,
                };
        }
        else
        {
            uint bgFrom = isBubble ? style.BubbleBgFrom : style.PlateBgFrom;
            uint bgTo = isBubble ? style.BubbleBgTo : style.PlateBgTo;
            byte bgGrad = isBubble ? style.BubbleBgGrad : style.PlateBgGrad;
            byte bgDir = isBubble ? style.BubbleBgDir : style.PlateBgDir;
            if (bgGrad == 0)
            {
                EmitRgbaRect(ref n, su, sv, x0, y0, x1, y1, bgFrom, a);
            }
            else
            {
                var cFrom = RustHost.UiChromeRgbaToFloats(bgFrom);
                var cTo = RustHost.UiChromeRgbaToFloats(bgTo);
                cFrom = (cFrom.R, cFrom.G, cFrom.B, cFrom.A * a);
                cTo = (cTo.R, cTo.G, cTo.B, cTo.A * a);
                if (bgDir == NameplateStyleRegistry.BgDirHorizontal)
                    EmitGradRectBuf(ref _verts, ref n, su, sv, x0, y0, x1, y1, cFrom, cTo, cTo, cFrom);
                else if (bgDir == NameplateStyleRegistry.BgDirDiagonal)
                {
                    var cMid = RustHost.UiChromeRgbaToFloats(MixRgba(bgFrom, bgTo, style.DiagMix));
                    cMid = (cMid.R, cMid.G, cMid.B, cMid.A * a);
                    EmitGradRectBuf(ref _verts, ref n, su, sv, x0, y0, x1, y1, cFrom, cMid, cTo, cMid);
                }
                else
                    EmitGradRectBuf(ref _verts, ref n, su, sv, x0, y0, x1, y1, cFrom, cFrom, cTo, cTo);
            }

            if (style.BorderW > 0f && style.SidesMask != 0 && (style.BorderRgba & 0xFFu) != 0)
            {
                Span<float> borderRects = stackalloc float[5 * 4];
                int bc = RustHost.NameplateBorderWithTail(x0, y0, x1, y1, style.BorderW, scale,
                                                          style.SidesMask, hasTail, tailBaseL, tailBaseR, borderRects);
                for (int i = 0; i < bc; i++)
                {
                    int o = i * 4;
                    EmitRgbaRect(ref n, su, sv, borderRects[o], borderRects[o + 1], borderRects[o + 2], borderRects[o + 3],
                                 style.BorderRgba, a);
                }
            }

            if (style.Bevel != 0)
            {
                Span<RustChromeFillRect> bevels = stackalloc RustChromeFillRect[4];
                int bvc = RustHost.UiChromeBevelPlan(x0, y0, x1, y1, raised: true, a, bevels);
                for (int i = 0; i < bvc; i++)
                {
                    ref readonly RustChromeFillRect rc = ref bevels[i];
                    (float r, float g, float b) = RustHost.UiChromeRgbToFloats(rc.Rgb);
                    // Keep the speech tail throat open if this is the bottom bevel strip.
                    if (hasTail && tailBaseR > tailBaseL && rc.Y0 >= y1 - 3f && rc.X1 - rc.X0 > 2f)
                    {
                        float gl = Math.Clamp(tailBaseL, rc.X0, rc.X1);
                        float gr = Math.Clamp(tailBaseR, rc.X0, rc.X1);
                        if (gl > rc.X0) EmitRect(ref n, su, sv, rc.X0, rc.Y0, gl, rc.Y1, r, g, b, rc.Alpha);
                        if (gr < rc.X1) EmitRect(ref n, su, sv, gr, rc.Y0, rc.X1, rc.Y1, r, g, b, rc.Alpha);
                    }
                    else
                        EmitRect(ref n, su, sv, rc.X0, rc.Y0, rc.X1, rc.Y1, r, g, b, rc.Alpha);
                }
            }
        }

        // 3. Optional decorative corner brackets (server nameplatestyle.corners).
        if ((style.CornersRgba & 0xFFu) != 0 && style.CornerLen > 0f && style.CornerW > 0f)
        {
            Span<float> corners = stackalloc float[8 * 4];
            int cc = RustHost.NameplateCornerRects(x0, y0, x1, y1, style.CornerLen, style.CornerW, scale, corners);
            for (int i = 0; i < cc; i++)
            {
                int o = i * 4;
                EmitRgbaRect(ref n, su, sv, corners[o], corners[o + 1], corners[o + 2], corners[o + 3],
                             style.CornersRgba, a);
            }
        }
    }

    /// <summary>1 px outer frame around a portrait quad, drawn into <see cref="_verts"/> outside the portrait rect so
    /// the portrait never covers it or loses pixels to it.</summary>
    private static void EmitPortraitFrame(ref int n, float su, float sv, float px, float py, float pw, float ph,
                                          float a, in RustResolvedNameplateStyle style)
    {
        if (style.PortraitFrame == 0 || (style.PortraitBorderRgba & 0xFFu) == 0 || a <= 0f) return;
        float x0 = px - 1f, y0 = py - 1f, x1 = px + pw + 1f, y1 = py + ph + 1f;
        EmitRgbaRect(ref n, su, sv, x0, y0, x1, py, style.PortraitBorderRgba, a);
        EmitRgbaRect(ref n, su, sv, x0, py + ph, x1, y1, style.PortraitBorderRgba, a);
        EmitRgbaRect(ref n, su, sv, x0, py, px, py + ph, style.PortraitBorderRgba, a);
        EmitRgbaRect(ref n, su, sv, px + pw, py, x1, py + ph, style.PortraitBorderRgba, a);
    }

    /// <summary>Solid-colour triangle, for the speech tail. The batch is submitted as <c>GL_TRIANGLES</c> with
    /// culling off, so three vertices in any winding is a whole primitive.</summary>
    private static void EmitTri(ref int n, float su, float sv, float x0, float y0, float x1, float y1,
                                float x2, float y2, float r, float g, float b, float a)
    {
        Grow(n + 3 * VertexBatch.Floats);
        Vtx(ref n, x0, y0, su, sv, r, g, b, a); Vtx(ref n, x1, y1, su, sv, r, g, b, a); Vtx(ref n, x2, y2, su, sv, r, g, b, a);
    }

    /// <summary>One sheared glyph quad into <paramref name="q"/> at <paramref name="n"/>, growing it on demand.</summary>
    private static void GlyphQuad(ref float[] q, ref int n, in Glyph gl, float penX, float baseline,
                                  float r, float g, float b, float a, float shear)
    {
        if (gl.W <= 0) return;
        while (n + 6 * VertexBatch.Floats > q.Length) Array.Resize(ref q, q.Length * 2);
        float x0 = penX + gl.XOff, y0 = baseline + gl.YOff, x1 = x0 + gl.W, y1 = y0 + gl.H;
        float dx = shear * gl.H;
        Span<float> v = q.AsSpan(n, 6 * VertexBatch.Floats);
        v[0] = x0 + dx; v[1] = y0; v[2] = gl.U0; v[3] = gl.V0;
        v[8] = x1 + dx; v[9] = y0; v[10] = gl.U1; v[11] = gl.V0;
        v[16] = x1; v[17] = y1; v[18] = gl.U1; v[19] = gl.V1;
        v[24] = x0 + dx; v[25] = y0; v[26] = gl.U0; v[27] = gl.V0;
        v[32] = x1; v[33] = y1; v[34] = gl.U1; v[35] = gl.V1;
        v[40] = x0; v[41] = y1; v[42] = gl.U0; v[43] = gl.V1;
        for (int o = 4; o < v.Length; o += VertexBatch.Floats) { v[o] = r; v[o + 1] = g; v[o + 2] = b; v[o + 3] = a; }
        n += 6 * VertexBatch.Floats;
    }

    /// <summary>One glyph: its halo (the style's black rings, the whole readability answer over a bright world) into
    /// <see cref="_verts"/> now, its body into <see cref="_bodies"/> for <see cref="FlushBodies"/>.</summary>
    private static void EmitGlyph(ref int n, in Glyph gl, float penX, float baseline,
                                  float r, float g, float b, float a, float shear)
    {
        for (int o = 0; o < _haloN; o += 2)
            GlyphQuad(ref _verts, ref n, gl, penX + _haloOff[o], baseline + _haloOff[o + 1], 0f, 0f, 0f, a, shear);
        GlyphQuad(ref _bodies, ref _bn, gl, penX, baseline, r, g, b, a, shear);
    }

    /// <summary>Append the entry's held-back glyph bodies after its halos.</summary>
    private static void FlushBodies(ref int n)
    {
        if (_bn == 0) return;
        Grow(n + _bn);
        Array.Copy(_bodies, 0, _verts, n, _bn);
        n += _bn; _bn = 0;
    }

    /// <summary>One string at one colour, outlined when the style asks.</summary>
    private static void EmitString(ref int n, GlyphAtlas atlas, ReadOnlySpan<char> s, float penX, float baseline,
                                   float r, float g, float b, float a, float shear)
    {
        foreach (Rune ru in s.EnumerateRunes())
        {
            if (!atlas.TryGet(ru.Value, out Glyph gl)) { penX += atlas.AdvanceOf(ru); continue; }
            EmitGlyph(ref n, gl, penX, baseline, r, g, b, a, shear);
            penX += gl.Advance;
        }
    }

    /// <summary>One line of a plate NAME. Same glyphs as <see cref="EmitString"/>, except that a char the name's
    /// own <c>&lt;cRGB&gt;</c> tags coloured wins over the reaction colour. <paramref name="colours"/> is indexed
    /// by char of <c>Entry.Name</c>, so the line's own char offset is passed in rather than assumed to be
    /// zero.</summary>
    private static void EmitNameLine(ref int n, GlyphAtlas atlas, ReadOnlySpan<char> s, uint[]? colours,
                                     int offset, float penX, float baseline,
                                     float r, float g, float b, float a, uint plain = PlateLayout.Plain)
    {
        if (colours == null) { EmitString(ref n, atlas, s, penX, baseline, r, g, b, a, 0f); return; }
        int ci = 0;
        while (ci < s.Length)
        {
            Rune.DecodeFromUtf16(s.Slice(ci), out Rune ru, out int used);
            int at = offset + ci;
            uint c = at < colours.Length ? colours[at] : plain;
            float cr = r, cg = g, cb = b;
            if (c != plain)
            { cr = ((c >> 16) & 0xFF) / 255f; cg = ((c >> 8) & 0xFF) / 255f; cb = (c & 0xFF) / 255f; }
            ci += used;
            if (!atlas.TryGet(ru.Value, out Glyph gl)) { penX += atlas.AdvanceOf(ru); continue; }
            EmitGlyph(ref n, gl, penX, baseline, cr, cg, cb, a, 0f);
            penX += gl.Advance;
        }
    }

    /// <summary>Emit one run of already-parsed, per-rune-coloured text and return the pen. The one place colour
    /// runs become glyphs: the bubble's wrapped spans and the plate's override lines both come through here.
    /// <paramref name="fallbackRgb"/> re-colours only runes the parser left at plain white, which is how a
    /// channel style tints untagged text without overriding the author's own colours.</summary>
    private static float EmitRuns(ref int n, GlyphAtlas atlas, List<Rune> runes, uint[] colours,
                                  int from, int to, float penX, float baseline, float a,
                                  uint fallbackRgb, float shear, out uint tailRgb)
    {
        tailRgb = 0xffffffu;
        for (int k = from; k < to && k < runes.Count; k++)
        {
            Rune ru = runes[k];
            uint c = k < colours.Length ? colours[k] : 0xffffffu;
            tailRgb = c;
            if (!atlas.TryGet(ru.Value, out Glyph gl)) { penX += atlas.AdvanceOf(ru); continue; }
            if (c == 0xffffffu && fallbackRgb != 0u) c = fallbackRgb;
            float r = ((c >> 16) & 0xFF) / 255f, g = ((c >> 8) & 0xFF) / 255f, b = (c & 0xFF) / 255f;
            EmitGlyph(ref n, gl, penX, baseline, r, g, b, a, shear);
            penX += gl.Advance;
        }
        return penX;
    }

    /// <summary>Width of one wrapped span of a colour-run line. Hot but tiny -- override lines are status
    /// labels, and a plate carries at most <see cref="PlateTable.MaxParas"/> of them.</summary>
    private static float SpanW(GlyphAtlas atlas, PlateTable.BubbleLine ln, int s)
    {
        TextWrapper.LineSpan sp = ln.Spans[s];
        float w = 0f;
        for (int k = sp.Start; k < sp.End && k < ln.Runes.Count; k++) w += atlas.AdvanceOf(ln.Runes[k]);
        return w;
    }

    /// <summary>Where an entry's <c>ObjectTextBubbleOverride</c> lands on the plate, resolved once and used by
    /// both the measure and the emit. The engine composes ONE string, <c>name\nband</c>, and glues the override
    /// onto its head or tail -- so the segment at the joint continues an existing line and the rest become
    /// lines of their own.</summary>
    private struct OverrideLayout
    {
        public bool ShowName, ShowBand;
        public PlateSplice Target;
        /// <summary>Para spliced onto <see cref="Target"/>'s line, or -1.</summary>
        public int SpliceIdx;
        public int PreFrom, PreTo, PostFrom, PostTo;
        public int PreLines, PostLines;
        public float SpliceW, ExtraW;
    }

    /// <summary>True when <paramref name="runes"/> contains at least one non-whitespace rune. Hot, zero-alloc.</summary>
    private static bool HasVisibleRunes(List<Rune> runes)
    {
        for (int i = 0; i < runes.Count; i++)
            if (!Rune.IsWhiteSpace(runes[i])) return true;
        return false;
    }

    /// <summary>Wrap the override's lines around the placement <see cref="PlateLayout.PlaceOverride"/> chose.
    /// The splice keeps to a SINGLE line, wrapped into whatever its anchor leaves of the column: a status
    /// suffix is short, and letting it wrap would put half of it under the band and half beside it.
    /// <para>ponytail: raise that cap here if a server ever glues a paragraph onto the injury line.</para></summary>
    private static OverrideLayout LayoutOverride(PlateTable.Entry e, GlyphAtlas atlas, float scale,
                                                 int nameLines, bool band, bool hasBandText, float bandW)
    {
        OverrideLayout o = default;
        o.Target = PlateLayout.PlaceOverride(e.OverrideMode, e.ParaCount, nameLines, band,
                                             out o.ShowName, out o.ShowBand, out o.SpliceIdx,
                                             out o.PreFrom, out o.PreTo, out o.PostFrom, out o.PostTo);
        if (e.OverrideMode == 0 || e.ParaCount == 0)
        {
            o.ShowBand = PlateLayout.BandLineVisible(o.ShowBand, hasBandText, o.Target, false);
            return o;
        }

        bool spliceVisible = o.SpliceIdx >= 0 && HasVisibleRunes(e.Paras[o.SpliceIdx].Runes);
        o.ShowBand = PlateLayout.BandLineVisible(o.ShowBand, hasBandText, o.Target, spliceVisible);

        float maxW = TextMaxW(scale);
        bool dropBandSplice = !o.ShowBand && o.Target is PlateSplice.BandFirst or PlateSplice.BandLast;
        if (o.SpliceIdx >= 0 && !dropBandSplice)
        {
            float anchorW = o.Target switch
            {
                PlateSplice.BandFirst or PlateSplice.BandLast => bandW,
                PlateSplice.NameFirst => NameLineW(e, atlas, 0, nameLines),
                PlateSplice.NameLast => NameLineW(e, atlas, nameLines - 1, nameLines),
                _ => 0f,
            };
            PlateTable.BubbleLine sp = e.Paras[o.SpliceIdx];
            if (sp.Runes.Count != 0)
            {
                float room = maxW - anchorW;
                float floorW = maxW * SpliceMinFraction;
                if (room < floorW) room = floorW;
                PlateTable.EnsureWrap(sp, atlas, room, _wrapKey, 1);
                o.SpliceW = sp.SpanCount > 0 ? SpanW(atlas, sp, 0) : 0f;
                if (sp.Truncated) o.SpliceW += MeasureRunes(atlas, PlateTable.Ellipsis);
            }
            o.ExtraW = anchorW + o.SpliceW;
        }

        o.PreLines = WrapParas(e, atlas, maxW, o.PreFrom, o.PreTo, ref o.ExtraW);
        o.PostLines = WrapParas(e, atlas, maxW, o.PostFrom, o.PostTo, ref o.ExtraW);
        return o;
    }

    /// <summary>Least of the text column a spliced segment is allowed, however wide the line it joins.</summary>
    private const float SpliceMinFraction = 0.25f;

    private static int WrapParas(PlateTable.Entry e, GlyphAtlas atlas, float maxW, int from, int to,
                                 ref float extraW)
    {
        int lines = 0;
        for (int i = from; i < to; i++)
        {
            PlateTable.BubbleLine ln = e.Paras[i];
            if (ln.Runes.Count == 0) continue;   // the empty segment that says "nothing glues here"
            PlateTable.EnsureWrap(ln, atlas, maxW, _wrapKey, NameplateKnobs.Lines.V);
            lines += ln.SpanCount;
            if (ln.WrapPixelW > extraW) extraW = ln.WrapPixelW;
        }
        return lines;
    }

    /// <summary>Draw the spliced override segment -- its single wrapped line -- at the pen the plate line it
    /// continues left off at.</summary>
    private static void EmitSplice(ref int n, GlyphAtlas atlas, PlateTable.Entry e, in OverrideLayout ov,
                                   float penX, float baseline, float a, uint fallbackRgb)
    {
        PlateTable.BubbleLine sp = e.Paras[ov.SpliceIdx];
        // An EMPTY splice segment ("\nSneaking") keeps whatever spans the pooled line last held; it is never
        // re-wrapped, so the run count is the only honest liveness test.
        if (sp.Runes.Count == 0 || sp.SpanCount == 0) return;
        float end = EmitRuns(ref n, atlas, sp.Runes, sp.Colours, sp.Spans[0].Start, sp.Spans[0].End,
                             penX, baseline, a, fallbackRgb, 0f, out uint tail);
        if (!sp.Truncated) return;
        if (tail == PlateLayout.Plain && fallbackRgb != 0u) tail = fallbackRgb;
        EmitString(ref n, atlas, PlateTable.Ellipsis, end, baseline,
                   ((tail >> 16) & 0xFF) / 255f, ((tail >> 8) & 0xFF) / 255f, (tail & 0xFF) / 255f, a, 0f);
    }

    /// <summary>Draw a range of standalone override lines down from <paramref name="top"/>, and return the y
    /// past the last one.</summary>
    private static float EmitParas(ref int n, GlyphAtlas atlas, PlateTable.Entry e, int from, int to,
                                   float colX, float textW, float top, float a, float lineH, uint fallbackRgb)
    {
        for (int i = from; i < to; i++)
        {
            PlateTable.BubbleLine ln = e.Paras[i];
            if (ln.Runes.Count == 0) continue;
            for (int s = 0; s < ln.SpanCount; s++)
            {
                float lw = SpanW(atlas, ln, s);
                float lx = PlateLayout.LineX(colX, textW, lw);
                EmitRuns(ref n, atlas, ln.Runes, ln.Colours, ln.Spans[s].Start, ln.Spans[s].End,
                         lx, top + atlas.Ascent, a, fallbackRgb, 0f, out _);
                top += lineH;
            }
        }
        return top;
    }

    private static void EmitPlate(ref int n, ref int pn, float su, float sv, GlyphAtlas atlas,
                                  PlateTable.Entry e, float x, float y, float a, float scale, float lineH,
                                  bool portraits, bool background, in RustResolvedNameplateStyle style,
                                  Hit[] hits, ref int hitN)
    {
        bool band = NameplateKnobs.HealthBand.V && e.Damage >= 0;
        float nameW = MeasureName(e, atlas, TextMaxW(scale), out int nameLines);
        BandCaption bandCap = band ? PlateLayout.BandEntry(BandWords.CurrentCaptions, e.Damage) : new BandCaption("", null);
        bool hasBandText = band && bandCap.Text.Length != 0;
        float bandW = hasBandText ? MeasureRunes(atlas, bandCap.Text) : 0f;
        bool portrait = portraits && e.PortraitResref.Length != 0;
        OverrideLayout ov = LayoutOverride(e, atlas, scale, nameLines, band, hasBandText, bandW);
        band = ov.ShowBand;
        if (!ov.ShowName) nameLines = 0;
        PlateMetrics m = PlateLayout.Measure(ov.ShowName ? nameW : 0f, nameLines, bandW, portrait, band,
                                             lineH, scale, ov.PreLines, ov.PostLines, ov.ExtraW,
                                             style.Pad, style.PortraitGap);

        if (background)
            EmitBoxChrome(ref n, su, sv, x, y, x + m.W, y + m.H, a, scale, in style,
                          isBubble: false, hasTail: false, 0f, 0f);

        (float r, float g, float b) nc = PlateLayout.ReactionColor(e.Reaction);
        float colX = x + m.NameX;

        // Override lines that sit above the name (prepend mode) or replace the plate outright (mode 1).
        EmitParas(ref n, atlas, e, ov.PreFrom, ov.PreTo, colX, m.TextW, y + m.PreY, a, lineH, style.TextRgb);

        for (int i = 0; i < nameLines; i++)
        {
            ReadOnlySpan<char> line = e.Name.AsSpan(e.NameStart[i], e.NameLen[i]);
            float lw = NameLineW(e, atlas, i, nameLines);
            bool prefixed = ov.Target == PlateSplice.NameFirst && i == 0;
            bool suffixed = ov.Target == PlateSplice.NameLast && i == nameLines - 1;
            float lx = PlateLayout.LineX(colX, m.TextW, lw + (prefixed || suffixed ? ov.SpliceW : 0f));
            float by = y + m.NameY + i * lineH + atlas.Ascent;
            if (prefixed) { EmitSplice(ref n, atlas, e, ov, lx, by, a, style.TextRgb); lx += ov.SpliceW; }
            EmitNameLine(ref n, atlas, line, e.NameColours, e.NameStart[i], lx, by, nc.r, nc.g, nc.b, a);
            float penX = lx + lw;
            if (e.NameTruncated && i == nameLines - 1)
                EmitString(ref n, atlas, PlateTable.Ellipsis,
                           lx + lw - MeasureRunes(atlas, PlateTable.Ellipsis), by, nc.r, nc.g, nc.b, a, 0f);
            if (suffixed) EmitSplice(ref n, atlas, e, ov, penX, by, a, style.TextRgb);
        }

        // The name glyphs only, never the plate box or the override -- see OnPlateClick. Every line centres in
        // the text column, so the column IS the rect: a narrower one would miss the name it just moved.
        if (NameplateKnobs.ClickToTell.V && ov.ShowName && e.Name.Length != 0 && nameW > 0f && hitN < hits.Length)
            hits[hitN++] = new Hit { X = colX, Y = y + m.NameY, W = m.TextW,
                                     H = lineH * nameLines, Name = e.Name, Id = e.Id };

        if (band)
        {
            (float r, float g, float b) bc = PlateLayout.BandColor(e.Damage);
            float by = y + m.BandY + atlas.Ascent;
            bool spliced = ov.Target is PlateSplice.BandFirst or PlateSplice.BandLast;
            float bx = PlateLayout.LineX(x + m.BandX, m.TextW, bandW + (spliced ? ov.SpliceW : 0f));
            // A prepend that has no name line to run into runs into the band instead -- in FRONT of it.
            if (ov.Target == PlateSplice.BandFirst) { EmitSplice(ref n, atlas, e, ov, bx, by, a, style.TextRgb); bx += ov.SpliceW; }
            EmitNameLine(ref n, atlas, bandCap.Text, bandCap.Colours, 0, bx, by, bc.r, bc.g, bc.b, a, PlateLayout.BandUntagged);
            if (ov.Target == PlateSplice.BandLast) EmitSplice(ref n, atlas, e, ov, bx + bandW, by, a, style.TextRgb);
        }

        // ... and the ones below it (append mode).
        EmitParas(ref n, atlas, e, ov.PostFrom, ov.PostTo, colX, m.TextW, y + m.PostY, a, lineH, style.TextRgb);

        if (portrait)
        {
            float px = x + m.PortraitX, py = y + m.PortraitY;
            float pw = m.PortraitSize * TextRig.PortraitAspect, ph = m.PortraitSize;
            EmitPortraitFrame(ref n, su, sv, px, py, pw, ph, a, in style);
            AddPortrait(ref pn, e.PortraitResref, px, py, pw, ph, a);
        }
    }

    /// <summary>Queue one portrait for <see cref="DrawPortraits"/>. Past <see cref="MaxPortraitsPerFrame"/> the
    /// rest go without.</summary>
    private static void AddPortrait(ref int pn, string resref, float x, float y, float w, float h, float a)
    {
        if (pn >= MaxPortraitsPerFrame) return;
        _portraitRef[pn] = resref;
        _spans.PortraitOf[pn] = _spans.N;
        int o = pn * 5;
        _portraitRect[o] = x; _portraitRect[o + 1] = y; _portraitRect[o + 2] = w; _portraitRect[o + 3] = h;
        _portraitRect[o + 4] = a;
        pn++;
    }

    private static void EmitBubble(ref int n, ref int pn, float su, float sv, GlyphAtlas atlas, PlateTable.Entry e,
                                   float x, float y, float w, float a, float scale, float lineH, bool background,
                                   bool stacked, in RustResolvedNameplateStyle style)
    {
        if (UseCard(e, stacked, out bool name, out bool portrait))
        {
            EmitCard(ref n, ref pn, su, sv, atlas, e, x, y, w, a, scale, lineH, background, name, portrait, in style);
            return;
        }
        float pad = style.BubblePad * scale, gap = BubbleGapPx * scale;
        float th = TailH(scale, background, in style);
        float cy = y;
        // The tail hangs off the NEWEST line's box -- the bottom-most one -- so it is the last one's geometry
        // and alpha the tail is drawn from.
        float tailX = x, tailW = w, tailY = y, tailA = 0f, tailL = 0f, tailR = 0f, tailTip = 0f;
        for (int i = 0; i < e.LineCount; i++)
        {
            PlateTable.BubbleLine ln = e.Lines[i];
            float bh = ln.SpanCount * lineH + pad * 2f;
            float bw = ln.WrapPixelW + pad * 2f;
            float bx = x + (w - bw) * 0.5f;
            // Oldest at the top, so it is also the first to fade out from under the newer lines. Each line
            // carries its OWN fade (PlateTable.ExpireLines), which is what stops a dying line from popping.
            float la = a * ln.Alpha * (i == e.TopLine ? 1f : style.OlderTextAlpha);
            bool isLast = i == e.LineCount - 1;
            bool hasTail = isLast && background && th > 0f && la > 0f;
            float bl = 0f, br = 0f, tipX = 0f;
            if (hasTail)
            {
                PlateLayout.TailPoints(e.AnchorX, bx, bw, style.TailW * scale, pad, out bl, out br, out tipX);
                hasTail = br > bl;
                tailX = bx; tailW = bw; tailY = cy + bh; tailA = la; tailL = bl; tailR = br; tailTip = tipX;
            }
            ChannelStyle st = StyleOf(ln.Channel);
            if (background)
                EmitBoxChrome(ref n, su, sv, bx, cy, bx + bw, cy + bh, la, scale, in style,
                              isBubble: true, hasTail: hasTail, bl, br);

            EmitLineSpans(ref n, atlas, ln, bx + pad, cy + pad, la, lineH, st, style.TextRgb);
            cy += bh + gap;
        }

        if (background && th > 0f && tailR > tailL && tailA > 0f)
            EmitTail(ref n, su, sv, tailX, tailW, tailY, tailL, tailR, tailTip, th, tailA, scale, in style);
    }

    /// <summary>A speech card: one box with the speaker's portrait top-left, their name as a header in the reaction
    /// colour, then every queued line oldest first, left-aligned under it. The box, header and portrait take the
    /// NEWEST line's alpha -- the card lives as long as that line -- while each line keeps its own fade and the older
    /// ones are dimmed, as in the plain boxes.</summary>
    private static void EmitCard(ref int n, ref int pn, float su, float sv, GlyphAtlas atlas, PlateTable.Entry e,
                                 float x, float y, float w, float a, float scale, float lineH, bool background,
                                 bool name, bool portrait, in RustResolvedNameplateStyle style)
    {
        if (e.TopLine < 0) return;
        CardMetrics m = MeasureCardOf(e, atlas, scale, lineH, name, portrait, background, in style);
        float pad = style.BubblePad * scale, gap = CardParaGapPx * scale;
        float cx = x + (w - m.W) * 0.5f;
        float boxA = a * e.Lines[e.TopLine].Alpha;
        float th = TailH(scale, background, in style);
        float tailL = 0f, tailR = 0f, tailTip = 0f;
        bool hasTail = background && th > 0f && boxA > 0f;
        if (hasTail)
        {
            PlateLayout.TailPoints(e.AnchorX, cx, m.W, style.TailW * scale, pad, out tailL, out tailR, out tailTip);
            hasTail = tailR > tailL;
        }
        if (background)
            EmitBoxChrome(ref n, su, sv, cx, y, cx + m.W, y + m.H, boxA, scale, in style,
                          isBubble: true, hasTail: hasTail, tailL, tailR);

        float colX = cx + m.ColX;
        int nameLines = name ? e.NameLineCount : 0;
        if (background && nameLines > 0)
        {
            float nameGap = CardNameGapPx(background, in style) * scale;
            float divY = y + pad + nameLines * lineH + MathF.Round(nameGap * 0.5f);
            float borderInset = style.EffectiveLook == NameplateStyleRegistry.LookNative
                ? 3f * scale
                : (style.BorderW > 0f ? MathF.Max(1f, style.BorderW * scale) : 0f);
            if ((style.HeaderBgRgba & 0xFFu) != 0)
            {
                float hx0 = portrait ? MathF.Max(cx + borderInset, colX - MathF.Min(pad * 0.5f, 3f * scale)) : cx + borderInset;
                float hx1 = cx + m.W - borderInset;
                float hy0 = y + borderInset;
                if (hx1 > hx0 && divY > hy0)
                    EmitRgbaRect(ref n, su, sv, hx0, hy0, hx1, divY, style.HeaderBgRgba, boxA);
            }
            if (style.DividerThick > 0f && (style.DividerRgba & 0xFFu) != 0)
            {
                float dt = MathF.Max(1f, style.DividerThick * scale);
                float dx0 = portrait ? colX : cx + pad;
                float dx1 = cx + m.W - pad;
                if (dx1 > dx0)
                    EmitRgbaRect(ref n, su, sv, dx0, divY, dx1, divY + dt, style.DividerRgba, boxA);
            }
        }

        (float r, float g, float b) nc = PlateLayout.ReactionColor(e.Reaction);
        for (int i = 0; i < nameLines; i++)
        {
            float by = y + pad + i * lineH + atlas.Ascent;
            EmitNameLine(ref n, atlas, e.Name.AsSpan(e.NameStart[i], e.NameLen[i]), e.NameColours, e.NameStart[i],
                         colX, by, nc.r, nc.g, nc.b, boxA);
            if (e.NameTruncated && i == nameLines - 1)
                EmitString(ref n, atlas, PlateTable.Ellipsis,
                           colX + NameLineW(e, atlas, i, nameLines) - MeasureRunes(atlas, PlateTable.Ellipsis), by,
                           nc.r, nc.g, nc.b, boxA, 0f);
        }

        float top = y + m.BodyY;
        for (int i = 0; i < e.LineCount; i++)
        {
            PlateTable.BubbleLine ln = e.Lines[i];
            float la = a * ln.Alpha * (i == e.TopLine ? 1f : style.OlderTextAlpha);
            EmitLineSpans(ref n, atlas, ln, colX, top, la, lineH, StyleOf(ln.Channel), style.TextRgb);
            top += ln.SpanCount * lineH + gap;
        }

        if (portrait)
        {
            float px = cx + pad, py = y + pad;
            EmitPortraitFrame(ref n, su, sv, px, py, m.PortraitW, m.PortraitH, boxA, in style);
            AddPortrait(ref pn, e.PortraitResref, px, py, m.PortraitW, m.PortraitH, boxA);
        }
        if (hasTail)
            EmitTail(ref n, su, sv, cx, m.W, y + m.H, tailL, tailR, tailTip, th, boxA, scale, in style);
    }

    /// <summary>One queued line's wrapped spans, left-aligned at <paramref name="x"/> down from <paramref name="top"/>
    /// in its channel style (falling back to the theme's text colour for untagged runs). A line the wrap cut says so
    /// with an ellipsis on its last kept span rather than stopping mid-word.</summary>
    private static void EmitLineSpans(ref int n, GlyphAtlas atlas, PlateTable.BubbleLine ln, float x, float top,
                                      float la, float lineH, ChannelStyle st, uint themeTextRgb)
    {
        uint fallbackRgb = st.Rgb != 0u ? st.Rgb : themeTextRgb;
        for (int s = 0; s < ln.SpanCount; s++)
        {
            float baseline = top + s * lineH + atlas.Ascent;
            TextWrapper.LineSpan sp = ln.Spans[s];
            float penX = EmitRuns(ref n, atlas, ln.Runes, ln.Colours, sp.Start, sp.End, x, baseline,
                                  la * st.Alpha, fallbackRgb, st.Shear, out uint tail);
            if (!ln.Truncated || s != ln.SpanCount - 1) continue;
            if (tail == PlateLayout.Plain && fallbackRgb != 0u) tail = fallbackRgb;
            EmitString(ref n, atlas, PlateTable.Ellipsis, penX, baseline,
                       ((tail >> 16) & 0xFF) / 255f, ((tail >> 8) & 0xFF) / 255f, (tail & 0xFF) / 255f,
                       la * st.Alpha, st.Shear);
        }
    }

    /// <summary>The speech tail under a box whose bottom edge is at <paramref name="bottom"/>, its tip leaning toward
    /// the speaker's anchor (<see cref="PlateLayout.TailPoints"/>), with themed fill and angled border legs.</summary>
    private static void EmitTail(ref int n, float su, float sv, float boxX, float boxW, float bottom,
                                 float bl, float br, float tipX, float th, float ta, float scale,
                                 in RustResolvedNameplateStyle style)
    {
        if (th <= 0f || ta <= 0f || br <= bl) return;
        uint fillRgba = style.BubbleBgFrom;
        if (style.EffectiveLook != NameplateStyleRegistry.LookNative && style.BubbleBgGrad != 0)
        {
            if (style.BubbleBgDir == NameplateStyleRegistry.BgDirHorizontal && boxW > 0f)
                fillRgba = MixRgba(style.BubbleBgFrom, style.BubbleBgTo, (tipX - boxX) / boxW);
            else
                fillRgba = style.BubbleBgTo;
        }
        (float fr, float fg, float fb, float fa) = RustHost.UiChromeRgbaToFloats(fillRgba);
        float topY = style.EffectiveLook == NameplateStyleRegistry.LookNative ? bottom - 1f : bottom - 0.5f;
        EmitTri(ref n, su, sv, bl, topY, br, topY, tipX, bottom + th, fr, fg, fb, fa * ta);

        if (style.BorderW > 0f && (style.BorderRgba & 0xFFu) != 0)
        {
            float legThick = MathF.Max(1f, style.BorderW * scale);
            Span<float> quads = stackalloc float[2 * 8];
            int qc = RustHost.NameplateTailBorderQuads(bl, br, bottom, tipX, th, legThick, quads);
            (float brR, float brG, float brB, float brA) = RustHost.UiChromeRgbaToFloats(style.BorderRgba);
            for (int i = 0; i < qc; i++)
            {
                int o = i * 8;
                EmitSolidQuad(ref n, su, sv,
                              quads[o], quads[o + 1], quads[o + 2], quads[o + 3],
                              quads[o + 4], quads[o + 5], quads[o + 6], quads[o + 7],
                              brR, brG, brB, brA * ta);
            }
        }
    }

    // ---- channel styling ---------------------------------------------------------------------

    /// <summary>Per-channel emphasis: a tint applied only to text the server did not colour itself, an
    /// alpha multiplier and a synthetic-italic shear.</summary>
    private readonly struct ChannelStyle
    {
        public readonly uint Rgb; public readonly float Alpha, Shear;
        public ChannelStyle(uint rgb, float alpha, float shear) { Rgb = rgb; Alpha = alpha; Shear = shear; }
    }

    private static ChannelStyle StyleOf(int channel)
    {
        RustChannelStyleSpec st = RustHost.NameplateChannelStyle(RustHost.NameplateChatHooked(), NameplateKnobs.ChannelStyle.V, channel);
        return new ChannelStyle(st.Rgb, st.Alpha, st.Shear);
    }

    // ---- portraits ---------------------------------------------------------------------------

    /// <summary>One plate's queued portraits, drawn right after its own box and text so a plate drawn later covers
    /// them: one quad each over the portrait texture, read through the texture's own filter. The caller has anchored
    /// the plate. A texture id of 0 means the engine has not uploaded it yet: skip it this frame.</summary>
    private static void DrawPortraits(int from, int to)
    {
        if (!AurTex.Ready) return;
        QuadVerts v = default;
        for (int i = from; i < to; i++)
        {
            int o = i * 5;
            int tid = TextRig.ResolveTid(_portraitRef[i]);
            if (tid == 0) continue;
            TextRig.FillQuad(ref v,
                             new CX.Services.Chat.Core.Model.PortraitQuad(
                                 _portraitRect[o], _portraitRect[o + 1], _portraitRect[o + 2], _portraitRect[o + 3],
                                 _portraitRef[i], default),
                             0f, _portraitRect[o + 4]);
            TextRig.DrawPortraitQuad(tid, in v, false);
        }
    }

    // ---- input: click a plate -> /tell -------------------------------------------------------

    /// <summary>Set while a press landed on a plate name, so the matching release is consumed too and the engine
    /// never sees a button-up with no button-down.</summary>
    private static bool _plateGrab;

    /// <summary>A plate name as one line again, for the chat entry: the name carries the LFs
    /// <c>PlateTable.SetName</c> put there, and an embedded newline in a <c>/tell</c> prefill is a bug.
    /// Cold (a click), so the copy costs nothing that matters; a break-free name is returned as-is.</summary>
    private static string Flatten(string name) => name.IndexOf('\n') < 0 ? name : name.Replace('\n', ' ');

    /// <summary>Click a plate's NAME to start a tell to it, through the chat's own Tell entry path
    /// (<see cref="ChatService.StartTell"/>). This window publishes NO hit-test override, so the pointer over a
    /// plate is not framework UI: the cursor stays the engine's and every click outside the narrow name box falls
    /// through to the world. Opt-in, because even the name box is world the player would otherwise have clicked.</summary>
    private static bool OnPlateClick(bool down, int button, int x, int y)
    {
        if (button != 1) return false;
        if (!down) { bool had = _plateGrab; _plateGrab = false; return had; }
        if (!NameplateKnobs.ClickToTell.V) return false;
        int cur = _hitCur;
        Hit[] h = _hits[cur];
        int n = _hitCount[cur];
        for (int i = 0; i < n && i < h.Length; i++)
            if (x >= h[i].X && x < h[i].X + h[i].W && y >= h[i].Y && y < h[i].Y + h[i].H)
            { ChatService.StartTell(Flatten(h[i].Name), h[i].Id); _plateGrab = true; return true; }
        return false;
    }

    /// <summary>The bare <c>/nameplate</c> line: the rows, then the table's live counters.</summary>
    private static string Status()
        => $"{NameplateKnobs.G.Report()} | tracked={_table.VisibleCount} overflow={_table.Overflow} feedbackword={NameplateNative.FeedbackWord()}";
}
