using System;
using System.Collections.Generic;
using System.Threading;
using CX.Framework;

namespace CX.Ui;

/// <summary>Which side of NUI a window draws on, with Alloy on and off alike.</summary>
public enum UiLayer
{
    /// <summary>Under the vanilla GUI panels: what is anchored to the world, such as a nameplate or a damage number.</summary>
    UnderGui,
    /// <summary>Over the vanilla GUI panels and under every NUI window. The default.</summary>
    BelowNui,
    /// <summary>Over every NUI window: a hover card, or an image that follows the pointer.</summary>
    AboveNui,
    /// <summary>Over every other CX window and NUI, under only the game's overlay and cursor: an open menu, a dropdown's
    /// list, a tooltip. A window is here while its <see cref="Window.PopupOpen"/> says so, or always when set here.</summary>
    Popup,
}

/// <summary>A first-class UI window: rect, z-order, focus/keyboard state, capability flags, and the cursor regions
/// under it. Constructing one registers it with <see cref="UiHost"/> -- there is no discovery interface. The
/// framework owns the chrome (hit-test, cursor, focus) and routes captured input to the content delegates; the
/// service supplies content. Drag/resize mechanics stay in the content; the framework only picks the cursor.</summary>
public sealed class Window
{
    /// <summary>Design px for the built-in chrome regions; multiplied by <see cref="Metrics.Scale"/> so cursor
    /// zones track the UI scale exactly like the chat chrome does.</summary>
    private const byte ChromeCursorMove = 1;
    private const byte ChromeCursorResize = 2;
    private static int _nextGrabId;

    /// <summary>Unique non-zero identifier for this window in <c>PointerGrabSlots</c>.</summary>
    internal readonly uint GrabId = (uint)Interlocked.Increment(ref _nextGrabId);

    public float X, Y, W, H;

    /// <summary>Higher is nearer the top; assigned on register and bumped by <see cref="UiHost.Focus"/>.
    /// Compared within a layer only: <see cref="Order"/> is the whole-screen order.</summary>
    public int Z { get; internal set; }

    /// <summary>Which side of the vanilla GUI and of NUI this window draws on: <see cref="UiLayer.UnderGui"/> while
    /// <see cref="UnderScreenFade"/> or <see cref="DropUnderGui"/> says so, else <see cref="UiLayer.AboveNui"/> while
    /// <see cref="RaiseAboveNui"/> says so, else the layer it was given. A higher layer is above every lower one for
    /// draw, hit-test and input alike.</summary>
    public UiLayer Layer
    {
        get => (UiLayer)RustHost.UiHostWindowLayer(
            (byte)_layer,
            UnderScreenFade,
            DropUnderGui != null && DropUnderGui(),
            RaiseAboveNui != null && RaiseAboveNui());
        set => _layer = value;
    }

    private UiLayer _layer = UiLayer.BelowNui;

    /// <summary>When true, this window stays in its own layer while <see cref="CX.Framework.GameGate.ScreenFade"/>
    /// (<c>FadeToBlack</c> / <c>BlackScreen</c>) is active -- for menu/options chrome, conversations over black
    /// screens, and NUI-attached visuals. False (default) drops in-game HUD windows to <see cref="UiLayer.UnderGui"/>
    /// and yields input so the engine's fade quad covers them smoothly.</summary>
    public bool AboveScreenFade;

    /// <summary>True when this window is currently dropped under the engine's active <c>CGuiFadePanel</c>.</summary>
    internal bool UnderScreenFade => !AboveScreenFade && CX.Framework.GameGate.ScreenFade;

    /// <summary>When true, this window drops to <see cref="UiLayer.UnderGui"/> so a stock engine modal panel (Examine,
    /// purchase confirmation) draws over it rather than behind it. Null when the window stays in its own layer.</summary>
    public Func<bool>? DropUnderGui;

    /// <summary>True while this window stands over the stock modal panel that is up because it was opened from it: Esc is
    /// then offered to it before the panel. Null for a window that leaves Esc to any stock modal.</summary>
    public Func<bool>? OverModal;

    /// <summary>The player's Draw above NUI setting for this window, read every frame so a change moves it at once.
    /// Null for a window with no such setting.</summary>
    public Func<bool>? RaiseAboveNui;

    /// <summary>The label every window's Draw above NUI setting shows.</summary>
    public const string AboveNuiLabel = "Draw above NUI";

    /// <summary>The help text of a window's Draw above NUI setting.</summary>
    public const string AboveNuiHelp = "Draws over the server's NUI windows and takes the clicks where they overlap. Off, a NUI window covers it.";

    /// <summary>Whether this window has a popup open (a dropdown's list, a menu it opened): while true the whole window
    /// draws and takes input in the <see cref="UiLayer.Popup"/> band. Null for a window that opens none.</summary>
    public Func<bool>? PopupOpen;

    /// <summary>The band the window draws and takes input in this frame: <see cref="UiLayer.UnderGui"/> while
    /// <see cref="UnderScreenFade"/> is true, else <see cref="UiLayer.Popup"/> while a popup of its is open, else
    /// its <see cref="Layer"/>.</summary>
    internal UiLayer Band => (UiLayer)RustHost.UiHostWindowBand(
        (byte)_layer,
        UnderScreenFade,
        DropUnderGui != null && DropUnderGui(),
        RaiseAboveNui != null && RaiseAboveNui(),
        PopupOpen != null && PopupOpen());

    /// <summary>The band this frame's draw files the window in, read once a frame so a popup or tooltip that opens or
    /// closes partway through the draw moves the window at the next frame, never drawing it twice or not at all.</summary>
    internal UiLayer DrawBand
    {
        get
        {
            if (_bandFrame != UiHost.DrawFrameNo) { _drawBand = Band; _bandFrame = UiHost.DrawFrameNo; }
            return _drawBand;
        }
    }

    private UiLayer _drawBand;
    private int _bandFrame = -1;

    /// <summary>True when a NUI window covers the point (<paramref name="nuiCovers"/>) and this window draws under NUI.</summary>
    internal bool CoveredByNui(bool nuiCovers) => CX.Framework.RustHost.UiCoveredByNui((byte)Band, nuiCovers);

    /// <summary>The order across bands: draw ascending, hit-test and input descending.</summary>
    internal int Order => (int)CX.Framework.RustHost.UiBandOrder((byte)Band, Z);

    /// <summary>The stock panel this window replaces, if any. While the server has that panel disabled
    /// (<c>SetGuiPanelDisabled</c>) <see cref="UiHost"/> neither draws the window nor routes it input, whatever the
    /// window's own state says, so a new window that replaces a stock panel is covered by naming the panel here.</summary>
    public GuiPanel StandsFor = GuiPanel.None;

    /// <summary>The object the window is showing, for a server that disabled the panel for one object only (the area
    /// of a map, the creature of a sheet). Null when the window asks only about a disable that names none.</summary>
    public Func<uint>? PanelTarget;

    /// <summary>Whether the server opened this window itself over its own disable
    /// (<see cref="GuiPanels.OpenedOverDisable"/> was true as it opened). The server may open a panel it has disabled,
    /// and the engine leaves such a panel up, so a window that says so is not blocked. Null for a window the server
    /// cannot open.</summary>
    public Func<bool>? ServerOpened;

    /// <summary>Called once as the window becomes blocked, before the framework drops its focus, keyboard and
    /// pointer grabs: the service closes what it has open, so nothing comes back when the server enables the panel
    /// again. Runs on the render thread at the start of a frame.</summary>
    public Action? OnPanelDisabled;

    /// <summary>True while the server has <see cref="StandsFor"/> disabled for this window, as
    /// <see cref="UiHost.SyncPanelBlocks"/> read it at the start of the frame.</summary>
    public bool PanelBlocked { get; internal set; }

    /// <summary>Capability flags. A non-focusable window is skipped by focus hit-testing but still drives the
    /// cursor; draggable/resizable expose the move/resize cursor zones (a <see cref="Frame"/> replaces both, and owns
    /// the drag/resize state machine itself).</summary>
    public bool Focusable = true;
    public bool Draggable;
    public bool Resizable;

    /// <summary>The framework mover this window's owner drives, if any (set by the <see cref="WindowFrame"/>
    /// constructor). When set it supplies the move/resize cursor in place of <see cref="Draggable"/> and
    /// <see cref="Resizable"/>, so the cursor changes exactly where a press would grab.</summary>
    internal WindowFrame? Frame;

    /// <summary>Content asserts this while it owns the keyboard (typing) -- the lift of ChatService.IsTyping.
    /// The arbiter's keyboard-owned gate is set only when this window is ALSO the focused one, so focus alone
    /// never suppresses gameplay keys.</summary>
    public bool WantsKeyboard;

    /// <summary>Content asserts this while it wants global chord consumers (hotkeys) withheld even for keys it
    /// does NOT consume -- a modal window (Dialog) that selectively eats digits/ESC but must not let the rest
    /// fire a hotkey. Distinct from <see cref="WantsKeyboard"/> (a full owner eats everything and drives the
    /// engine keyboard gate); a chord-suppressing window still lets unconsumed keys reach gameplay.</summary>
    public bool SuppressChords;

    /// <summary>When set alongside <see cref="SuppressChords"/>, the window still withholds hotkey chords and
    /// consumes its own keys/clicks, but does not release the action camera (e.g. CX's conversation window).</summary>
    public bool AllowsActionCamera;

    /// <summary>A press on this window's hit area is offered to it before any engine GUI object beneath (it is drawn on
    /// top); declined, the engine object takes it. With <see cref="SuppressChords"/> as well it is modal: it is asked
    /// first for every press and wheel notch, ahead of NUI too, as the radial cascade's click-away needs.</summary>
    public bool CapturesPointer;

    /// <summary>When true, a consumed mouse-down press automatically raises this window to the top of its band via
    /// <see cref="UiHost.BringToFront"/>, keeping draw, click, and Escape close order aligned even while
    /// <see cref="Focusable"/> is false. Leave false on persistent background HUD widgets (chat, quickbar, minimap).</summary>
    public bool RaiseOnPress;

    /// <summary>Content input slots. The framework's raw-input layer routes captured events here in z-order; each
    /// returns true when it consumed the event, which stops routing, and null means the window ignores that channel.
    /// Cold (input thread), so allocation is fine. <see cref="OnKey"/> takes the SDL keycode + raw modifier state;
    /// <see cref="OnEscape"/> is the generic Escape-close hook (checked ahead of <see cref="OnKey"/> on Escape so any
    /// closable window can dismiss itself without implementing full key routing); <see cref="OnText"/> takes the
    /// SDL_TEXTINPUT payload pointer (finished UTF-8) for the keyboard owner.</summary>
    public Func<bool, int, int, int, bool>? OnMouseButton;   // (down, button, x, y) -> consumed
    public Func<int, int, bool>? OnMouseMotion;              // (x, y) -> consumed
    public Func<int, bool>? OnMouseWheel;                    // (dy) -> consumed
    public Func<uint, int, bool>? OnKey;                     // (sdlKey, sdlMods) -> consumed
    /// <summary>A shortcut such as Ctrl+C, asked before the engine queues its own keybind for the key, which
    /// <see cref="OnKey"/> comes too late to stop. Not asked while a window or a text field has the keyboard.</summary>
    public Func<uint, int, bool>? OnShortcut;                // (sdlKey, sdlMods) -> consumed
    public Func<bool>? OnEscape;                             // () -> consumed/closed
    public Action<IntPtr>? OnText;                           // SDL_TEXTINPUT payload
    /// <summary>Called when the game window loses OS focus, minimizes, or hides so typing/edit surfaces close cleanly.</summary>
    public Action? OnFocusLost;

    /// <summary>Overrides the rect hit-test for cursor pick + click routing: true when the point is over this
    /// window's live UI (a service whose chrome extends outside its rect -- an open dropdown or
    /// channel list -- supplies this). Null falls back to <see cref="Contains"/>. Zero-alloc: read on the render
    /// thread by the cursor pick and on the input thread by focus routing.</summary>
    public Func<float, float, bool>? HitTestOverride;

    /// <summary>The screen rect an Esc would close in this window, or null while Esc closes nothing here. A server NUI
    /// window drawn over that rect from above is closed by Esc first. Null for a window Esc does not close.</summary>
    public Func<(float X, float Y, float W, float H)?>? EscArea;

    /// <summary>True while this window should free the action camera's cursor though Esc closes nothing in it. A window
    /// with a live <see cref="EscArea"/> frees it without this (<see cref="UiHost.AnyFreesCursor"/>).</summary>
    public Func<bool>? FreesCursor;

    /// <summary>An optional companion rect closed by Esc before the primary panel (e.g. the inventory's attached
    /// chest/container loot pane), checked ahead of <see cref="EscArea"/> for overlapping server NUI windows.</summary>
    public Func<(float X, float Y, float W, float H)?>? EscAreaSecondary;

    /// <summary>Content-supplied cursor regions (absolute px). Mutated cold when content relayouts, read hot
    /// during cursor pick. Built-in grip/drag zones are derived from the rect, not stored here.</summary>
    public readonly List<HitRegion> Regions = new();

    /// <summary>The service's per-frame content draw, invoked by <see cref="UiHost.DrawFrame"/> on the render
    /// thread once per frame in z-order. The framework owns the roll-call; the service owns what happens inside
    /// (its own GL draw, gate-branching, cold->hot frame hand-off). Null for an inert window. Hot: a cached
    /// delegate invoke, zero-alloc.</summary>
    public Action? DrawContent;
    /// <summary>Drawn after every window's content, over all of them: a tooltip that must not hide under a neighbour.</summary>
    public Action? DrawOver;

    public Window(float x, float y, float w, float h)
    {
        X = x; Y = y; W = w; H = h;
        UiHost.Register(this);
    }

    public bool Contains(float px, float py) => RustHost.UiHostPointInRect(px, py, X, Y, W, H);

    /// <summary>Whether the point is over this window's live UI: false while covered by a screen fade or while the
    /// server has its panel disabled, else <see cref="HitTestOverride"/> if the content supplied one (chrome outside
    /// the rect), else the plain rect <see cref="Contains"/>.</summary>
    public bool Hit(float px, float py) => !UnderScreenFade && !PanelBlocked && (HitTestOverride?.Invoke(px, py) ?? Contains(px, py));

    /// <summary>Clamp one axis of a window so its <paramref name="size"/>-wide span stays fully inside a
    /// <paramref name="viewport"/>-wide screen.</summary>
    public static float ClampAxis(float pos, float size, float viewport)
        => RustHost.UiHostClampAxis(pos, size, viewport);

    /// <summary>The cursor requested at an absolute point already known to be inside this window. Built-in
    /// chrome (resize grip, then drag handle) wins by capability flag; then content regions; else Default.
    /// Zero-alloc: a plain scan, no LINQ or closures -- this runs on the render thread.</summary>
    public CursorKind CursorAt(float px, float py)
    {
        if (Frame is { } frame)
        {
            CursorKind grab = frame.CursorAt(px, py);
            if (grab != CursorKind.None) return grab;
        }
        else
        {
            byte chrome = RustHost.UiHostWindowChromeCursor(px, py, X, Y, W, H, Metrics.Scale, Resizable, Draggable);
            if (chrome == ChromeCursorResize) return CursorKind.Resize;
            if (chrome == ChromeCursorMove) return CursorKind.Move;
        }
        for (int i = 0; i < Regions.Count; i++)
            if (Regions[i].Contains(px, py)) return Regions[i].Cursor;
        return CursorKind.Default;
    }
}
