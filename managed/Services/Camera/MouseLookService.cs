using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Ui;
using CX.Graphics;

namespace CX.Services.Camera;

/// <summary>
/// Mouse-look on right-drag: the engine's one mouse orbit is middle-drag, and this makes right-drag the same orbit
/// with the cursor captured (<see cref="PointerCapture"/>), every motion swallowed and fed to the engine's impulse path, so
/// locks and limits stay engine-owned; a press under <c>threshold</c> is replayed so the radial menu still opens.
/// The action camera forwards events rewritten to the screen centre. Outermost chain layer, allocates nothing.
/// </summary>
public sealed unsafe partial class MouseLookService : IExtenderService
{
    private static ExtenderLog? _log;
    private static WinMessageHandlerFn* _next;
    private static readonly IntPtr _guiMan = Native.Sym(SymbolMap.GuiMan);

    // ---- SDL_Event layout (same rows UiInputService reads; motion adds the relative pair) ----
    internal const uint SdlWindowEvent = 0x200, SdlMouseMotion = 0x400, SdlMouseDown = 0x401, SdlMouseUp = 0x402;  // not-an-offset: SDL key/event code
    private const byte SdlWindowFocusLost = 0xd, SdlButtonMiddle = 2, SdlButtonRight = 3;  // not-an-offset: SDL key/event code
    /// <summary><c>sizeof(SDL_Event)</c> in SDL2: the held press is copied whole for the replay.</summary>
    private const int SdlEventSize = 56;

    /// <summary>Middle-drag's degrees per pixel at 1920 wide: turn = dx * -75 * 0.2 / (W/1920/0.01), tilt =
    /// -dy * 75 * 0.15 / (W/1080/0.01), both over the viewport WIDTH (engine's own formula, W/1080 included).</summary>
    internal const float TurnPerPx = -288f, TiltPerPx = -121.5f;

    private enum State { Idle, Pending, Looking }
    private static State _state;
    private static byte _button;
    private static int _originX, _originY;
    /// <summary>The held right press, copied whole at capture and replayed on a still release. One block for
    /// the life of the hook (a fixed buffer cannot be a static field), so the handler still allocates nothing.</summary>
    private static byte* _held;

    private static int _looks, _clicks, _actions;
    /// <summary>Action camera held (the cursor captured) and the centre the events are pinned to.</summary>
    private static bool _action;
    /// <summary>Is the action camera actually held this frame (the knob is on AND nothing is pausing it)?
    /// What <see cref="HeadTrackService"/> turns the head on.</summary>
    internal static bool ActionHeld => _action;
    private static int _cx, _cy;
    internal const uint SdlKeyDown = 0x300, SdlKeyUp = 0x301;  // not-an-offset: SDL key/event code
    /// <summary>SDL_KeyboardEvent: <c>repeat</c> byte and <c>keysym.sym</c>; the Alt keycodes.</summary>
    internal const uint SdlkLAlt = 0x400000E2, SdlkRAlt = 0x400000E6;  // not-an-offset: SDL key/event code
    /// <summary>The cursor key that frees the cursor under the action camera.</summary>
    private static readonly CursorKeyState _cursor = new();
    private static WalkPlayerToPointFn _walkOrig;
    private static FeedbackHitCheckHostileFn _pickHostileOrig;
    private static FeedbackHitCheckNonHostileFn _pickNonHostileOrig;
    private static int _walksRefused, _selfHidden;
    /// <summary>The toggle bind, one for every camera mode: an SDL keycode, or a mouse button carried negative (-4 = X1,
    /// -5 = X2); 0 = none.</summary>
    private static int _toggleCode;
    private static int ToggleCode => ToggleCodeIn(CameraService.Mode);

    /// <summary>The press the action camera's toggle answers in camera mode <paramref name="mode"/>; 0 for none, as in a
    /// mode whose CX camera is off, where the panel greys the action camera's rows.</summary>
    internal static int ToggleCodeIn(int mode) => mode is >= 0 and < 3 && CameraModes.ByMode[mode].Enabled.V ? _toggleCode : 0;

    /// <summary>Whether camera mode <paramref name="mode"/>'s settings let the action camera run there: its CX camera and
    /// its action camera both on.</summary>
    internal static bool ActionAllowedIn(int mode)
        => mode is >= 0 and < 3 && CameraModes.ByMode[mode].Enabled.V && CameraModes.ByMode[mode].Action.V;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        CameraKnobs.Declare();
        _cursor.KeysChanged();
        if (!EngineLayout.Require(log, "MouseLook", "CGuiMan")) return;
        if (!SymbolMap.Require(log, "MouseLook", SymbolMap.WinMessageHandler, SymbolMap.TurnCamera, SymbolMap.TiltCamera,
                               SymbolMap.SdlSetRelativeMouseMode, SymbolMap.SdlWarpMouseInWindow, SymbolMap.SdlShowCursor,
                               SymbolMap.SdlGetKeyboardFocus, SymbolMap.SdlSetWindowGrab, SymbolMap.SdlGetWindowGrab, SymbolMap.SdlGetWindowSize,
                               SymbolMap.GuiMan, SymbolMap.GuiObjectHitCheck, SymbolMap.GetModule, SymbolMap.AppManager)) return;
        Crosshair.Register();
        ActionKeyChanged();
        UiHost.AddChordConsumer(new ActionToggle());
        // The action camera's two refusals: no click-to-move, and the player is never what the crosshair picks.
        if (SymbolMap.Require(log, "MouseLook.action", SymbolMap.WalkPlayerToPoint, SymbolMap.FeedbackHitCheckHostile, SymbolMap.FeedbackHitCheckNonHostile))
        {
            _walkOrig = hooks.InstallWalkPlayerToPoint(&OnWalkPlayerToPoint);
            _pickHostileOrig = hooks.InstallFeedbackHitCheckHostile(&OnPickHostile);
            _pickNonHostileOrig = hooks.InstallFeedbackHitCheckNonHostile(&OnPickNonHostile);
            log.Info((_walkOrig == null || _pickHostileOrig == null || _pickNonHostileOrig == null)
                ? "MouseLook: action camera refusals partly unhooked (walk/pick install refused) -- click-to-move or self-pick may survive it"
                : "MouseLook: action camera hooks WalkPlayerToPoint + FeedbackHitCheck{Hostile,NonHostile}");
        }
        AimAssist.Init(log, hooks);
        TargetFire.Init(log, hooks);
        ActionFeedback.Init(log, hooks);

        PointerCapture.Init(log, hooks);
        _next = hooks.ChainWinMessageHandler(&OnWinMessage, 100);
        if (_next == null) { log.Info("MouseLook: standing down (WinMessageHandler chain refused)"); return; }
        _held = (byte*)NativeMemory.AllocZeroed(SdlEventSize);
        log.Info(!MouseLook.Enabled.V ? "MouseLook: chained, this mode's mouselook=0 -- the stock middle-drag runs until it is turned on"
            : MouseLook.Right.V
            ? $"MouseLook: right-drag orbits (sensitivity {MouseLook.Sens.V}, invert {MouseLook.Invert.V}, threshold {MouseLook.Threshold.V}px); radial menu = a still right-click; middle-drag captured"
            : "MouseLook: middle-drag captured (cursor hidden, back where it began on release); right-drag off (opt in with the mode's Right-drag row)");
    }

    [UnmanagedCallersOnly]
    private static int OnWinMessage(IntPtr ev)
    {
        if (ev == IntPtr.Zero) return Forward(ev);
        if (!MouseLook.Enabled.V)
        {
            if (_state != State.Idle) Release();
            if (_action) { _cursor.Reset(); SetAction(false); }
            return Forward(ev);
        }
        bool took = _cursor.Feed((SdlEvent*)ev, ActionGateOpen(), CameraService.Mode);
        bool want = ActionWanted();
        if (want != _action) SetAction(want);
        if (took) return 0;
        if (_action) return OnActionEvent(ev);
        if (_state == State.Looking && *(uint*)ev is SdlMouseDown or SdlMouseUp && ((SdlEvent*)ev)->Button != _button)
            return PinToOrigin(ev);
        switch (*(uint*)ev)
        {
            case SdlMouseDown:
                byte b = ((SdlEvent*)ev)->Button;
                if (_state != State.Idle || (b != SdlButtonMiddle && !(b == SdlButtonRight && MouseLook.Right.V))) break;
                int mx = ((SdlEvent*)ev)->X, my = ((SdlEvent*)ev)->Y;
                if (UiInputService.EngineGuiWantsPress() || UiHost.HitTest(mx, my) != null) break;   // the GUI's press
                _originX = mx; _originY = my; _button = b;
                if (b == SdlButtonMiddle)
                {
                    // The engine's own orbit button: it keeps the press, we keep the cursor.
                    _state = State.Looking; _looks++;
                    PointerCapture.Begin(mx, my, false);
                    return Forward(ev);
                }
                Buffer.MemoryCopy((void*)ev, _held, SdlEventSize, SdlEventSize);
                _state = State.Pending;
                return 0;
            case SdlMouseMotion:
                if (_state == State.Idle) break;
                if (_state == State.Pending)
                {
                    int dx = ((SdlEvent*)ev)->X - _originX, dy = ((SdlEvent*)ev)->Y - _originY;
                    int threshold = MouseLook.Threshold.V;
                    if (dx * dx + dy * dy <= threshold * threshold) break;   // a still click so far: the engine tracks it
                    _state = State.Looking; _looks++;
                    PointerCapture.Begin(((SdlEvent*)ev)->X, ((SdlEvent*)ev)->Y, false);
                    return 0;   // this event's delta already moved the (soon warped-back) cursor; start clean
                }
                if (CameraService.GateUp || FreeCameraService.Active) { Release(); return 0; }
                Turn(ev);
                return 0;
            case SdlMouseUp:
                if (_state == State.Idle || ((SdlEvent*)ev)->Button != _button) break;
                if (_button == SdlButtonMiddle)
                {
                    // CExoInputInternal::AddEvent turns a button event's x/y into a mouse-move BEFORE the button
                    // action, and the engine's orbit is still armed on the up: while captured that x/y is
                    // wherever the captured cursor drifted, so the up would carry the whole drag as one turn.
                    Release();
                    ((SdlEvent*)ev)->X = _originX; ((SdlEvent*)ev)->Y = _originY;
                    return Forward(ev);
                }
                if (_state == State.Pending)
                {
                    // A click, not a drag: the engine sees press then release, and opens the radial as it always did.
                    _state = State.Idle; _clicks++;
                    Forward((IntPtr)_held);
                    return Forward(ev);
                }
                Release();
                return 0;
            case SdlWindowEvent:
                if (((SdlEvent*)ev)->WindowKind == SdlWindowFocusLost && _state != State.Idle) Release();
                break;
        }
        return Forward(ev);
    }

    /// <summary>Another button during a look reaches the engine where the cursor was when the look began.
    /// <c>CExoInputInternal::AddEvent</c> turns a button event's x/y into a mouse move before the click, and under
    /// capture that x/y is wherever the captured cursor drifted: with the middle orbit armed, the whole drag
    /// so far would land as one turn, and any click would land wherever the drift put it.</summary>
    private static int PinToOrigin(IntPtr ev)
    {
        ((SdlEvent*)ev)->X = _originX; ((SdlEvent*)ev)->Y = _originY;
        return Forward(ev);
    }

    // ---- the action camera ----

    private static bool ActionWanted() => ActionGateOpen() && !_cursor.Freed(CameraService.Mode);

    /// <summary>Everything the action camera needs except the cursor key itself -- the gate the cursor key works in, so
    /// the key pressed out of game, in a dialog or while anything owns the keyboard is just a key.</summary>
    private static bool ActionGateOpen()
        => ActionAllowedIn(CameraService.Mode) && GameGate.InGame && !CameraService.GateUp && !FreeCameraService.Active
           && KeyboardFree();

    /// <summary>No window owns the keyboard and none is modal: a key typed into chat or a dialog is never the cursor key.</summary>
    private static bool KeyboardFree() => !UiHost.AnyKeyboardOwner && !UiHost.AnySuppressChords;


    private static void SetAction(bool on)
    {
        if (on)
        {
            if (_state != State.Idle) Release();
            ViewportCentre(out _cx, out _cy);
            PointerCapture.Begin(_cx, _cy, true); _actions++;
        }
        else
        {
            PointerCapture.End();
            if (EngineFn.SdlWarpMouseInWindow != null) EngineFn.SdlWarpMouseInWindow(IntPtr.Zero, _cx, _cy);   // the cursor appears where the engine believes it is
        }
        _action = on;
        Crosshair.Visible = on;
    }

    /// <summary>Every event under the action camera: motion turns the camera and reaches the engine as "the cursor
    /// is at the centre, it did not move"; buttons reach it at the centre; the rest is untouched. The centre is
    /// the aim point, which <see cref="AimAssist"/> moves off the exact centre when it has a candidate -- one
    /// packed load, so the hot path stays two field writes either way.</summary>
    private static int OnActionEvent(IntPtr ev)
    {
        if (!AimAssist.Point(out int ax, out int ay)) { ax = _cx; ay = _cy; }
        switch (*(uint*)ev)
        {
            case SdlMouseMotion:
                Turn(ev);
                ((SdlEvent*)ev)->X = ax; ((SdlEvent*)ev)->Y = ay;
                ((SdlEvent*)ev)->XRel = 0; ((SdlEvent*)ev)->YRel = 0;
                break;
            case SdlMouseDown:
            case SdlMouseUp:
                ((SdlEvent*)ev)->X = ax; ((SdlEvent*)ev)->Y = ay;
                break;
            case SdlWindowEvent:
                // The latch too: a toggled-free cursor must not survive the alt-tab that freed it.
                if (((SdlEvent*)ev)->WindowKind == SdlWindowFocusLost) { _cursor.Reset(); SetAction(false); }
                break;
        }
        return Forward(ev);
    }

    /// <summary>A walk CX asks for itself, Interact taking a transition: it passes the action camera's refusal of a
    /// click's walk and goes straight to the engine, on <paramref name="app"/>'s Internal object, the walk's this.
    /// Cold: a key press.</summary>
    internal static int WalkPastActionCamera(CClientExoApp app, float x, float y, float z, int flags, uint obj, int extra)
    {
        CClientExoAppInternal self = app.Internal;
        return _walkOrig != null ? _walkOrig(self.Ptr, x, y, z, flags, obj, extra) : self.WalkPlayerToPoint(x, y, z, flags, obj, extra);
    }

    [UnmanagedCallersOnly]
    private static int OnWalkPlayerToPoint(IntPtr appInternal, float x, float y, float z, int flags, uint obj, int extra)
    {
        if (_action) { _walksRefused++; return 0; }   // 0 = the engine's own "not walkable" verdict
        return _walkOrig(appInternal, x, y, z, flags, obj, extra);
    }

    [UnmanagedCallersOnly]
    private static int OnPickHostile(IntPtr app, IntPtr* obj, IntPtr point, int* p3, int p4)
        => TargetFire.OverridePick(obj, point, out int v) ? v : HidePlayer(_pickHostileOrig(app, obj, point, p3, p4), obj);

    [UnmanagedCallersOnly]
    private static int OnPickNonHostile(IntPtr app, IntPtr* obj, IntPtr point, int* p3, int p4)
        => TargetFire.OverridePick(obj, point, out int v) ? v : HidePlayer(_pickNonHostileOrig(app, obj, point, p3, p4), obj);

    /// <summary>Both world picks are hooked (so <see cref="TargetFire"/>'s substitution has a seam to stand on).</summary>
    internal static bool PicksHooked => _pickHostileOrig != null && _pickNonHostileOrig != null;

    /// <summary>Under the action camera the crosshair sits on the player half the time: a pick that landed on the
    /// player creature becomes "nothing" (the engine's 0 verdict), so no self-hover, self-tooltip or self-select.</summary>
    private static int HidePlayer(int verdict, IntPtr* obj)
    {
        if (!_action || verdict == 0 || obj == null || *obj == IntPtr.Zero || *obj != CameraService.PlayerCreature()) return verdict;
        *obj = IntPtr.Zero; _selfHidden++;
        return 0;
    }

    /// <summary>Re-parse <c>actioncam.key</c>: "MouseN" is a button, anything else goes through SDL's own key-name table
    /// (cold: a chord edit, not a hot hook).</summary>
    internal static void ActionKeyChanged() => _toggleCode = ParseKey(ActionCam.Key.V);

    /// <summary>Every mode's <c>cursorkey</c>'s <c>changed:</c>.</summary>
    internal static void CursorKeysChanged() => _cursor.KeysChanged();

    private static int ParseKey(string? name)
    {
        int code = KeyNames.Code(name);
        if (code == 0 && !string.IsNullOrWhiteSpace(name)) _log?.Info($"MouseLook: actioncam.key '{name}' is not an SDL key name; nothing bound");
        return code;
    }

    /// <summary>The chord that flips the live mode's <c>action</c>: the key or mouse button named by
    /// <c>actioncam.key</c>, fired when no window consumed it and no chord ranked above it (Interact's) wants it.</summary>
    private sealed class ActionToggle : IChordConsumer
    {
        public int Priority => 1;
        public bool WantsKey(int key) => Wants(ToggleCode, key);
        /// <summary>Whether a chord on <paramref name="key"/> is the toggle bound to <paramref name="toggle"/>: a key, or a
        /// thumb button carried negative; 0 binds none.</summary>
        internal static bool Wants(int toggle, int key) => toggle != 0 && key == toggle;
        public void Fire(uint key, int sdlMods) { if (ToggleCode > 0 && (int)key == ToggleCode) Flip(); }
        public void FireMouse(int button, int sdlMods) { if (ToggleCode < 0 && -button == ToggleCode) Flip(); }
        private static void Flip() => MouseLook.Action.Set(!MouseLook.Action.V);
    }

    /// <summary>The action toggle's <c>changed:</c>: the off edge frees the cursor at once (the on edge waits for
    /// the next event, which reads the knob).</summary>
    internal static void ActionChanged() { _cursor.Reset(); if (!MouseLook.Action.V && _action) SetAction(false); }

    /// <summary>The master's <c>changed:</c>: the off edge releases a look or a held press at once, so the
    /// cursor is never left captured waiting for the next mouse event. Nothing on the on edge -- the next press
    /// reads <c>MouseLook.Enabled.V</c>.</summary>
    internal static void MasterChanged() { if (!MouseLook.Enabled.V) { Release(); if (_action) { _cursor.Reset(); SetAction(false); } } }

    /// <summary>Called on the camera tick after the mode or gate updates: drops a live action camera at once if the
    /// live mode's mouse-look is off or the action gate closed, without waiting for the next input event.</summary>
    internal static void SyncAction()
    {
        if (_action && (!MouseLook.Enabled.V || !ActionWanted())) { _cursor.Reset(); SetAction(false); }
    }

    /// <summary>End a look or a held press: cursor back where the drag began and shown again, state idle.</summary>
    private static void Release()
    {
        if (_state == State.Looking)
        {
            PointerCapture.End();
            EngineFn.SdlWarpMouseInWindow(IntPtr.Zero, _originX, _originY);   // NULL window = the one with mouse focus
        }
        _state = State.Idle;
    }

    /// <summary>One motion's turn and tilt, through <see cref="PointerCapture"/>'s delta.</summary>
    private static void Turn(IntPtr ev)
    {
        if (!PointerCapture.Delta(ev, out int dx, out int dy)) return;
        IntPtr module = CameraService.Module();
        if (module == IntPtr.Zero) return;
        float k = MouseLook.Sens.V / ViewportWidth();
        var mod = new CNWCModule(module);
        mod.TurnCamera(dx * TurnPerPx * k, 1);
        mod.TiltCamera(dy * TiltPerPx * k * (MouseLook.Invert.V ? -1f : 1f), 1);
    }

    /// <summary>The screen point the action camera pins every event to, in the SDL window pixels the engine's
    /// own hit-tests run in. The one source of that space: <see cref="AimAssist"/> projects into it.</summary>
    internal static void Centre(out int x, out int y) { x = _cx; y = _cy; }

    /// <summary>The viewport centre in SDL window pixels, whether or not the action camera is up.</summary>
    internal static void ViewportCentre(out int x, out int y)
    {
        ViewportSize(out int w, out int h);
        x = w / 2; y = h / 2;
    }

    internal static float ViewportWidth()
    {
        ViewportSize(out int w, out _);
        return w;
    }

    /// <summary>The size a viewport is taken to have before the GUI manager reports one.</summary>
    private const int FallbackWidth = 1920, FallbackHeight = 1080;

    /// <summary>The viewport in SDL window pixels, or the fallback while the GUI manager reports none.</summary>
    internal static void ViewportSize(out int w, out int h)
    {
        var gm = new CGuiMan(_guiMan != IntPtr.Zero ? *(IntPtr*)_guiMan : IntPtr.Zero);
        w = !gm.IsNull ? gm.VpWidth : 0;
        h = !gm.IsNull ? gm.VpHeight : 0;
        if (w <= 0 || h <= 0) { w = FallbackWidth; h = FallbackHeight; }
    }

    private static int Forward(IntPtr ev) => (*_next)(ev);

    /// <summary>The mouse-look line of the live mode's status.</summary>
    internal static string Report() =>
        FormattableString.Invariant($"{(MouseLook.Enabled.V ? "on" : "OFF (the stock middle-drag)")}; right-drag {(MouseLook.Right.V ? "on" : "off")}, middle-drag {(MouseLook.Enabled.V ? "captured" : "stock")}; sensitivity {MouseLook.Sens.V:0.##} invert {(MouseLook.Invert.V ? 1 : 0)} threshold {MouseLook.Threshold.V}px | {_looks} look(s), {_clicks} replayed click(s), state {_state}, {PointerCapture.Report()}; action camera {(MouseLook.Action.V ? (_action ? "on" : "paused") : "off")}, {_actions} capture(s), {_walksRefused} walk(s) refused, {_selfHidden} self-pick(s) hidden | {AimAssist.Report()} | {ActionFeedback.Report()} | {HeadTrackService.Fragment}");
}

/// <summary>The action camera's crosshair: a small four-arm reticle at the viewport centre, drawn as a registered
/// window with no rect (it hits nothing), only while <see cref="Visible"/>. Contextual: the engine's live mouse
/// cursor id (<see cref="AimAssist.CursorId"/>) is the same field the vanilla cursor reads, so the reticle takes
/// that verb's colour and arm length; four corner ticks appear while the assist holds a candidate.</summary>
internal static class Crosshair
{
    internal static volatile bool Visible;
    private static Window? _window;
    private static VertexBatch? _batch;
    /// <summary>Arm length, gap from the centre and thickness, in px at GUI scale 1.</summary>
    private const float Arm = 8f, Gap = 3f, Thick = 2f;
    /// <summary>Assist brackets: half-size of the corner square and the length of each tick, same units.</summary>
    private const float Bracket = 14f, BracketTick = 5f;

    private const byte FamPlain = 0, FamAttack = 1, FamTalk = 2, FamUse = 3, FamMagic = 4, FamHeal = 5, FamRefused = 6;

    /// <summary>Cursor id -&gt; verb family. An odd id is a verb's "up" art and the next even one its pressed
    /// twin, so every verb is one pair; a <c>no&lt;verb&gt;</c> is its own following pair, not the even half.
    /// Anything this table does not name -- default/walk/nowalk, the 59..90 movement arrows and the 93+ module
    /// custom cursors -- is the plain cross.</summary>
    private static readonly byte[] Family = BuildFamilies();

    /// <summary>Per family: r, g, b, arm scale. Stride 4, indexed by the family byte.</summary>
    private static readonly float[] Tint =
    {
        1f,    1f,    1f,    1f,      // plain
        1f,    0.28f, 0.22f, 1.35f,   // attack / kill: red, longer arms
        0.38f, 0.82f, 1f,    1f,      // talk / examine / follow
        1f,    0.85f, 0.28f, 1f,      // use / door / lock / disarm / pickup / action
        0.76f, 0.48f, 1f,    1f,      // magic
        0.42f, 1f,    0.55f, 1f,      // heal
        0.58f, 0.58f, 0.58f, 0.8f,    // refused: dim, short, plus a centre dot
    };

    private static byte[] BuildFamilies()
    {
        byte[] f = new byte[93];
        void P(int odd, byte fam) { f[odd] = fam; f[odd + 1] = fam; }
        P(7, FamAttack); P(51, FamAttack);
        P(11, FamTalk); P(15, FamTalk); P(17, FamTalk);
        P(21, FamUse); P(23, FamUse); P(25, FamUse); P(33, FamUse);
        P(37, FamUse); P(41, FamUse); P(45, FamUse); P(47, FamUse); P(91, FamUse);
        P(29, FamMagic);
        P(55, FamHeal);
        P(9, FamRefused); P(13, FamRefused); P(19, FamRefused); P(27, FamRefused); P(31, FamRefused);
        P(35, FamRefused); P(39, FamRefused); P(43, FamRefused); P(49, FamRefused);
        P(53, FamRefused); P(57, FamRefused);
        return f;
    }

    internal static void Register()
    {
        _window ??= new Window(0, 0, 0, 0) { Focusable = false, DrawContent = Draw, HitTestOverride = (_, _) => false };
    }

    private static unsafe void Draw()
    {
        if (!Visible) return;
        GlyphAtlas? sheet = TextRig.Atlas;
        if (sheet == null) return;
        int id = AimAssist.CursorId();
        byte fam = (uint)id < (uint)Family.Length ? Family[id] : FamPlain;
        int k = fam * 4;
        float r = Tint[k], gr = Tint[k + 1], bl = Tint[k + 2], arms = Tint[k + 3];
        float s = Metrics.GameUiScale < 1f ? 1f : Metrics.GameUiScale;
        float cx = TextRig.ViewportW * 0.5f, cy = TextRig.ViewportH * 0.5f, a = Arm * s * arms, g = Gap * s, t = Thick * s * 0.5f;
        VertexBatch b = _batch ??= new VertexBatch(sheet.SolidU, sheet.SolidV);
        b.Reset(sheet.SolidU, sheet.SolidV);
        // Dark outline under a light cross so it reads on any ground.
        Emit(b, cx, cy, a + 1f, g - 1f, t + 1f, 0f, 0f, 0f, 0.6f);
        Emit(b, cx, cy, a, g, t, r, gr, bl, 0.9f);
        if (fam == FamRefused) b.Rect(cx - t, cy - t, cx + t, cy + t, r, gr, bl, 0.9f);
        if (AimAssist.AssistTarget != 0) Corners(b, cx, cy, Bracket * s, BracketTick * s, t, r, gr, bl, 0.75f);
        ActionFeedback.Draw(b, cx, cy, s, t);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }

    private static void Emit(VertexBatch b, float cx, float cy, float a, float g, float t, float r, float gr, float bl, float al)
    {
        b.Rect(cx - a, cy - t, cx - g, cy + t, r, gr, bl, al);
        b.Rect(cx + g, cy - t, cx + a, cy + t, r, gr, bl, al);
        b.Rect(cx - t, cy - a, cx + t, cy - g, r, gr, bl, al);
        b.Rect(cx - t, cy + g, cx + t, cy + a, r, gr, bl, al);
    }

    /// <summary>Four corner ticks (two segments each) on the square of half-size <paramref name="k"/>: the
    /// "aim assist has a target" tell.</summary>
    private static void Corners(VertexBatch b, float cx, float cy, float k, float len, float t,
                                float r, float gr, float bl, float al)
    {
        for (int i = 0; i < 4; i++)
        {
            float sx = (i & 1) == 0 ? -1f : 1f, sy = (i & 2) == 0 ? -1f : 1f;
            float x = cx + sx * k, y = cy + sy * k;
            float x2 = x - sx * len, y2 = y - sy * len;
            b.Rect(MathF.Min(x, x2), y - t, MathF.Max(x, x2), y + t, r, gr, bl, al);
            b.Rect(x - t, MathF.Min(y, y2), x + t, MathF.Max(y, y2), r, gr, bl, al);
        }
    }
}
