using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;

namespace CX.Ui;

/// <summary>
/// Hosts the settings panel: one registered <see cref="Window"/>, the <c>/settings</c> door, the panel's own
/// faces (design <see cref="KnobPanel.FacePx"/> × the game's GUI scale, requested cold at open), keyboard
/// ownership while open, and the per-frame draw -- <see cref="KnobPanel.Emit"/> into a reused batch, uploaded
/// through the shared text rig. Escape, a module unload, or losing the surface it opened on closes it.
/// </summary>
public sealed unsafe class KnobPanelService : IExtenderService
{
    private static ExtenderLog? _log;
    private static readonly KnobPanel _panel = new();
    /// <summary>The panel's registry entry. The window registry is immutable after the first frame, so this
    /// registers at Initialize and gates its content on <see cref="KnobPanel.Open"/>.</summary>
    private static Window? _window;
    private static VertexBatch? _batch;
    private static int _epoch = -1;
    private static float _facePx, _smallPx;
    private static GlyphAtlas? _body, _small;
    private const string FaceOwner = "knobpanel";

    private sealed class HooksState
    {
        public Action? BeforeOpen;
        public Action? AfterOpen;
    }

    private static readonly HooksState _hooks = new();

    /// <summary>The hold-to-peek key as last parsed from <see cref="UiKnobs.PeekKey"/>, re-parsed only when the
    /// setting's string changes, and the footer hint naming it; and the panel whose peek last started, so the input
    /// pump can swallow its key's repeats.</summary>
    private sealed class PeekState
    {
        public string? Spec;
        public int Code, Mods;
        public KnobPanel? Panel;
    }

    private static readonly PeekState _peek = new();

    /// <summary>Register mutual-exclusion callbacks chained before and after <see cref="Open"/> presents the settings panel.</summary>
    internal static void SetOpenHooks(Action? beforeOpen, Action? afterOpen)
    {
        if (beforeOpen != null) _hooks.BeforeOpen += beforeOpen;
        if (afterOpen != null) _hooks.AfterOpen += afterOpen;
    }

    public static bool IsOpen => _panel.Open;

    /// <summary>Where the panel draws and takes input: in game, at the main menu, or over the in-game Options
    /// panel (the gear's two surfaces) -- never the loading screen. The ESC menu with a sub-panel up hides it;
    /// Resume brings it back in game.</summary>
    private static bool Visible => RustHost.KpServiceVisible(GameGate.InGame, GameGate.AtMainMenu, GameGate.OptionsOpen);

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        _panel.Log = log;
        SelfCheckGuard.Run("KnobPanel.SelfCheck", log, () => KnobPanel.SelfCheck(log));
        // Focusable = false like every CX window: the panel self-manages the keyboard (a framework focus change
        // clears WantsKeyboard silently, which would leave the engine gate up with nobody to drop it). Registered
        // after Chat and Dialog by discovery order, so it paints above them; SuppressChords while open puts it in
        // the modal press pass ahead of a dialog it overlaps.
        _window = NewWindow(_panel);
        // Only the live panel remembers where it was dragged; self-check panels open centred.
        _panel.Placement = UiKnobs.SettingsPlacement;
        _panel.Mover!.OnPlaced = static resized =>
        {
            if (!resized) UiKnobs.SettingsPlacement.SavePosition(_panel.X, _panel.Y, _panel.W, _panel.H, (int)_panel.VpW, (int)_panel.VpH);
        };
        _panel.Mover.RegisterSnapTarget(WindowSnap.Order.Settings, () => _panel.Open && Visible);
        log.Info("KnobPanelService: settings panel registered (/settings opens it)");
    }

    /// <summary>The window the settings panel draws in, registered with the UI host on creation, always above NUI. Its
    /// hit-test, popup answer and input reach <paramref name="panel"/>; its draw is <paramref name="draw"/>, else the service's own
    /// panel's.</summary>
    internal static Window NewWindow(KnobPanel panel, Action? draw = null)
    {
        Window w = null!;
        w = new Window(0, 0, 0, 0)
        {
            Layer = UiLayer.AboveNui,
            Focusable = false,
            RaiseOnPress = true,
            AboveScreenFade = true,
            DrawContent = draw ?? Draw,
            OnMouseButton = (down, button, x, y) => OnMouseButton(panel, w, down, button, x, y),
            OnMouseMotion = (x, y) => OnMouseMotion(panel, w, x, y),
            OnMouseWheel = dy => panel.Open && Visible && !panel.Peeking && panel.MouseWheel(dy),
            OnKey = (sdlKey, mods) => OnKey(panel, w, sdlKey, mods),
            OnFocusLost = panel.CancelDrags,
            OnText = payload => OnText(panel, payload),
            HitTestOverride = (px, py) => panel.Open && Visible && !panel.Peeking && panel.Contains(px, py),
            PopupOpen = () => panel.Drop.Open || panel.Tip.Alpha > 0f,
        };
        // The header drag: the panel decides what is the header and calls Press; the frame moves it (clamped to the
        // screen, snapped to the grid, the screen edges and the other windows). The panel shows no move cursor, so
        // the frame asks for none (MoveAnywhere would cover the whole panel).
        panel.Mover = new WindowFrame(w) { MoveAnywhere = true, ShowsGrid = true, Cursor = FrameCursor.None };
        return w;
    }

    /// <summary>Open the panel: bake its faces, centre it in the last presented viewport, take the keyboard, and show
    /// <paramref name="at"/>'s submenu when given. Cold, input thread; a second call while open unfolds a collapsed panel.</summary>
    public static void Open(KnobGroup? at = null)
    {
        if (_window == null) { _log?.Info("KnobPanelService: /settings -- no window (framework stood down)"); return; }
        float vw = TextRig.ViewportW > 0 ? TextRig.ViewportW : 1280f;
        float vh = TextRig.ViewportH > 0 ? TextRig.ViewportH : 720f;
        RequestFaces(vw, vh);
        if (!_panel.Open)
        {
            _panel.OpenAt(vw, vh, _facePx, _body, _small);
            _log?.Info($"KnobPanelService: opened {_panel.W}x{_panel.H} at ({_panel.X},{_panel.Y}) in {vw}x{vh}, face {_facePx}px");
        }
        else
        {
            _panel.Rebase(vw, vh, _facePx, _body, _small);
        }
        if (_panel.Collapsed) _panel.ToggleCollapse();
        if (at != null) _panel.Show(at);
        _hooks.BeforeOpen?.Invoke();
        UiHost.BringToFront(_window);
        Sync(_panel, _window);
        _hooks.AfterOpen?.Invoke();
    }

    /// <summary>Close and release the keyboard (the panel may already have closed itself on Escape or its ×).</summary>
    public static void Close() => Close(_panel, _window);

    /// <summary>The "Reset settings panel position" button: forget the dragged place, and centre the panel when open.</summary>
    internal static void ResetPlacement()
    {
        UiKnobs.SettingsPlacement.Reset();
        if (!_panel.Open) return;
        _panel.Recentre();
        SyncRect(_panel, _window);
    }

    /// <summary>Close <paramref name="panel"/> and release the keyboard and chords its <paramref name="window"/> held.</summary>
    internal static void Close(KnobPanel panel, Window? window)
    {
        bool was = panel.Open;
        panel.Close();
        if (window != null)
        {
            window.SuppressChords = false;
            if (window.WantsKeyboard) UiHost.RequestKeyboard(window, false);
        }
        if (was) _log?.Info("KnobPanelService: closed");
    }

    /// <summary>Mirror an open <paramref name="panel"/>'s rect and keyboard claim onto its <paramref name="window"/>.</summary>
    internal static void Sync(KnobPanel panel, Window? window)
    {
        SyncRect(panel, window);
        SyncKeyboard(panel, window);
    }

    /// <summary>The panel's faces fitted to the viewport and current GUI scale × settings scale. Releases prior scale sizes.</summary>
    private static void RequestFaces(float vpW, float vpH)
    {
        float settingsScale = RustHost.KpSettingsScaleLive(UiKnobs.SettingsScale.V);
        _panel.FitFacePx(vpW, vpH, Metrics.GameUiScale * settingsScale, out float bodyPx, out float smallPx);
        if (_facePx > 0f && _facePx != bodyPx && _facePx != smallPx) TextRig.ReleaseFace(_facePx, FaceOwner);
        if (_smallPx > 0f && _smallPx != _facePx && _smallPx != bodyPx && _smallPx != smallPx) TextRig.ReleaseFace(_smallPx, FaceOwner);
        _facePx = bodyPx;
        _smallPx = smallPx;
        TextRig.FacePair(_facePx, _smallPx, FaceOwner, out _body, out _small, out _epoch);
        RustHost.KpServiceRecordFaces(_facePx, _smallPx, _epoch);
    }

    /// <summary>Mirror the panel rect onto the window so focus hit-testing and the cursor pick see it.</summary>
    private static void SyncRect(KnobPanel panel, Window? window)
    {
        if (window == null) return;
        window.X = panel.X; window.Y = panel.Y; window.W = panel.W; window.H = panel.ShownH;
    }

    /// <summary>Open and visible, the panel is modal and owns the keyboard; collapsed, hidden or peeked behind it
    /// lets both go, so the game plays behind it.</summary>
    private static void SyncKeyboard(KnobPanel panel, Window? window)
    {
        if (window == null || !panel.Open) return;
        bool own = !panel.Collapsed && Visible && !panel.Peeking;
        window.SuppressChords = own;
        if (window.WantsKeyboard != own) UiHost.RequestKeyboard(window, own);
    }

    /// <summary>A GUI-scale or viewport change while open: re-request the fitted faces and re-lay out.</summary>
    private static void Refit()
    {
        if (!_panel.Open) return;
        int vpW = TextRig.ViewportW, vpH = TextRig.ViewportH;
        float vw = vpW > 0 ? vpW : _panel.VpW, vh = vpH > 0 ? vpH : _panel.VpH;
        float settingsScale = RustHost.KpSettingsScaleLive(UiKnobs.SettingsScale.V);
        _panel.FitFacePx(vw, vh, Metrics.GameUiScale * settingsScale, out float wantBody, out float wantSmall);
        if (!RustHost.KpServiceNeedsRefit(vpW, vpH, _panel.VpW, _panel.VpH, wantBody, wantSmall, out bool face, out _)) return;
        if (face) RequestFaces(vw, vh);
        _panel.Rebase(vw, vh, _facePx, _body, _small);
        SyncRect(_panel, _window);
    }

    private static bool OnMouseButton(KnobPanel panel, Window window, bool down, int button, int x, int y)
    {
        if (!panel.Open || !Visible || panel.Peeking) return false;
        int mods = EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0;
        if (down && panel.WaitingAny && panel.KeyButton(-button, mods))
            return true;
        if (button != 1)
            return down && panel.Contains(x, y);
        if (!down)
        {
            bool up = panel.MouseUp();
            if (!panel.Open) Close(panel, window);
            else { SyncKeyboard(panel, window); SyncRect(panel, window); }
            return up;
        }
        if (ReferenceEquals(panel, _panel)) { Refit(); SyncEpoch(); }
        bool wasEditing = panel.Editing;
        if (!panel.MouseDown(x, y)) return false;
        SyncKeyboard(panel, window);
        if (panel.Editing && !wasEditing && EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput();
        if (!panel.Open) Close(panel, window);
        SyncRect(panel, window);
        return true;
    }

    private static bool OnMouseMotion(KnobPanel panel, Window window, int x, int y)
    {
        if (panel.Peeking) return false;
        bool r = panel.MouseMove(x, y);
        if (panel.Moving) SyncRect(panel, window);
        return r && panel.Open && Visible;
    }

    /// <summary>While open the window owns the keyboard, so every key lands here. Escape closes; Enter,
    /// Backspace and navigation keys drive a field edit; typed characters arrive as text. Collapsed, the panel
    /// takes no key at all -- Escape included -- so the game plays behind its title bar. The peek key, pressed
    /// with nothing being typed, hides the panel until it is let go; while peeking only that key's repeats land here.</summary>
    private static bool OnKey(KnobPanel panel, Window window, uint sdlKey, int sdlMods)
    {
        if (!panel.Open || !Visible || panel.Collapsed) return false;
        PeekKey(out int peekCode, out int peekMods);
        if (panel.Peeking) return RustHost.KpPeekEats(panel.Peeking, panel.Open, peekCode, sdlKey);
        if (RustHost.KpPeekStarts(panel.Open, Visible, panel.Collapsed, panel.Editing || panel.WaitingAny, panel.Peeking,
                                  peekCode, sdlKey, KeyNames.ModsMatch(sdlMods, peekMods)))
        {
            panel.BeginPeek();
            _peek.Panel = panel;
            SyncKeyboard(panel, window);
            return true;
        }
        bool wasEditing = panel.Editing;
        if (!panel.Key(sdlKey, sdlMods)) Close(panel, window);
        else if (panel.Editing && !wasEditing && EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput();
        return true;
    }

    /// <summary>Whether the input pump or the key route must swallow <paramref name="sdlKey"/> because a running peek
    /// holds it. While peeking the panel neither owns the keyboard nor draws, so no window pass reaches it, and the
    /// held key's repeats would otherwise reach the game (held Space toggles pause on every repeat). Cold (input).</summary>
    internal static bool PeekEats(uint sdlKey)
    {
        KnobPanel? p = _peek.Panel;
        if (p == null || !p.Peeking) return false;
        PeekKey(out int code, out _);
        return RustHost.KpPeekEats(p.Peeking, p.Open, code, sdlKey);
    }

    /// <summary>The peek key's SDL code and required modifiers, re-parsed (and the footer hint rebuilt) only when the
    /// setting's string changed. 0 when unbound.</summary>
    private static void PeekKey(out int code, out int mods)
    {
        string spec = UiKnobs.PeekKey.V;
        if (!ReferenceEquals(spec, _peek.Spec))
        {
            _peek.Spec = spec;
            KeyNames.ParseChord(spec, out _peek.Code, out _peek.Mods);
            _panel.PeekHint = _peek.Code > 0 ? "Hold " + spec + " to peek" : "";
        }
        code = _peek.Code;
        mods = _peek.Mods;
    }

    private static void OnText(KnobPanel panel, IntPtr payload)
    {
        if (!panel.Open || !panel.Editing || payload == IntPtr.Zero) return;
        string? s = Marshal.PtrToStringUTF8(payload);
        if (!string.IsNullOrEmpty(s)) panel.EditInsert(s);
    }

    /// <summary>Refresh the panel's cached faces from one live sheet when the atlas epoch moved, re-laying out if
    /// text metrics changed or no field edit is active.</summary>
    private static void SyncEpoch()
    {
        if (!RustHost.KpServiceEpochStale(TextRig.AtlasEpoch)) return;
        GlyphAtlas? prevBody = _panel.Body, prevSmall = _panel.Small;
        TextRig.BakedFacePair(_facePx, _smallPx, out _body, out _small, out _epoch);
        _panel.Body = _body; _panel.Small = _small;
        RustHost.KpServiceSetEpoch(_epoch);
        bool metricsChanged = prevBody?.LineHeight != _body?.LineHeight
                           || prevSmall?.LineHeight != _small?.LineHeight
                           || prevBody?.SpaceAdvance != _body?.SpaceAdvance
                           || prevSmall?.SpaceAdvance != _small?.SpaceAdvance;
        if (!_panel.Editing || metricsChanged)
        {
            _panel.Place();
            _panel.Relayout();
        }
    }

    /// <summary>Per frame (render thread, hot): track the viewport, re-fetch the faces by epoch, emit and upload.
    /// Allocates nothing while open and idle -- the batch is reused and the panel's text is cached. Leaving the
    /// surface the panel is open on -- a module unload, or the main menu replaced by a sub-screen or a load --
    /// closes it; an ESC-menu sub-panel or the hidden HUD only hides it.</summary>
    private static void Draw()
    {
        if (_log == null || !(NullGl.Active || Gl.Init(_log))) return;
        bool left = RustHost.KpServiceStepSurface(GameGate.InModule, GameGate.AtMainMenu);
        if (!_panel.Open) return;
        if (left) { Close(); return; }
        if (!Visible)
        {
            if (_panel.Peeking) _panel.EndPeek();
            SyncKeyboard(_panel, _window);
            return;
        }
        PeekKey(out int peekCode, out _);
        if (_panel.Peeking)
        {
            // Polled, not event-driven: a release lost to alt-tab or a focus change still ends the peek, since the
            // key state reads up whenever the game window is not focused.
            if (RustHost.KpPeekHolds(_panel.Peeking, _panel.Open, Visible, _panel.Collapsed, peekCode)) { SyncKeyboard(_panel, _window); return; }
            _panel.EndPeek();
        }
        SyncKeyboard(_panel, _window);
        _panel.SeeThroughDrag = UiKnobs.SeeThrough.V;
        if (_panel.WaitingAny && EngineFn.SdlGetModState != null) _panel.PollHeldModifier(EngineFn.SdlGetModState());
        Refit();
        SyncEpoch();
        GlyphAtlas? atlas = _panel.Body;
        if (atlas == null) return;
        VertexBatch b = _batch ??= new VertexBatch(atlas.SolidU, atlas.SolidV);
        b.Reset(atlas.SolidU, atlas.SolidV);
        _panel.BgAlpha = RustHost.KpSettingsOpacityLive(UiKnobs.SettingsOpacity.V);
        _panel.Emit(b);
        TextRig.DrawBatch(b.AsSpan(), b.VertexCount);
    }
}
