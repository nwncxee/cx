using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Ui;

/// <summary>Which layer of the fixed input precedence consumes a key.</summary>
public enum InputLayer
{
    /// <summary>The focused window owns the keyboard (typing): it eats every key; chords and keybinds withheld.</summary>
    FocusedContent,
    /// <summary>The gate is clear and a registered chord consumer claimed the key.</summary>
    ChordConsumer,
    /// <summary>Nobody claimed it -- the engine's gameplay keybinds get it.</summary>
    GameplayKeybind,
}

/// <summary>A global hotkey owner that consumes chords without owning a Window. Registered with a priority; the
/// highest-priority consumer wanting a key wins, and only while no window owns the keyboard. <see cref="WantsKey"/>
/// is the off-device arbiter query; <see cref="Fire"/> / <see cref="FireMouse"/> are the live entry points, called
/// once a key or button fell past every window with the chord gate clear -- the consumer self-gates and sends.</summary>
public interface IChordConsumer
{
    int Priority { get; }
    bool WantsKey(int key);
    /// <summary>For a consumer whose keys are whole chords: whether it wants this very one, before every other consumer
    /// (true) or not at all (false). Null, the default, leaves it to <see cref="WantsKey"/> and the priority.</summary>
    bool? WantsChord(int key, int sdlMods) => null;
    /// <summary>A key press fell through to the chord layer. <paramref name="sdlMods"/> is the raw SDL modifier
    /// state (the consumer maps it to its own wire encoding).</summary>
    void Fire(uint key, int sdlMods);
    /// <summary>A mouse button press fell through to the chord layer (mouse buttons are chords too).</summary>
    void FireMouse(int button, int sdlMods);
}

/// <summary>The pure-C# UI arbiter: a static registry of <see cref="Window"/>s plus the value-in/decision-out
/// logic every window needs -- z-order, top-down hit-test, cursor pick, one global keyboard owner, and the fixed
/// input-precedence chain. No GL, no native refs, nothing hooked; <c>UiHostService</c> (the frame host) and
/// <c>UiInputService</c> (the input layer) supply the raw events.</summary>
public static partial class UiHost
{
    /// <summary>Populated at service init and immutable thereafter -- no Register/Unregister after the first frame --
    /// so <see cref="DrawFrame"/>'s render-thread read needs no lock. Focus and keyboard writes land live from the
    /// input thread, but are word-sized: the worst case is one frame of stale z-order. ponytail: a window that ever
    /// mutates <see cref="Window.Regions"/> live needs snapshot-or-swap, a mid-growth read being a real crash.</summary>
    private static readonly List<Window> _windows = new();
    private static readonly List<IChordConsumer> _chords = new();
    private static int _zCounter;

    /// <summary>Per-SDL-button window that consumed a press and owns motion/release until release or focus loss.
    /// Slot transitions and topmost-first dispatch ordering are owned by Verus-verified <c>cx_core::ui_host_core::PointerGrabSlots</c>.</summary>
    private sealed class PointerGrabState
    {
        private const int Slots = 8;
        private RustPointerGrabSlots _slots;
        private readonly Window?[] _byButton = new Window?[Slots];

        public bool Any => RustHost.UiHostGrabAny(in _slots);

        public void Set(int button, Window w)
        {
            if (RustHost.UiHostGrabSet(ref _slots, button, w.GrabId))
                _byButton[button] = w;
        }

        public Window? Take(int button)
        {
            if (RustHost.UiHostGrabTake(ref _slots, button) == 0) return null;
            Window? w = _byButton[button];
            _byButton[button] = null;
            return w;
        }

        public void ClearWindow(Window w)
        {
            RustHost.UiHostGrabClearWindow(ref _slots, w.GrabId);
            for (int i = 0; i < Slots; i++) if (_byButton[i] == w) _byButton[i] = null;
        }

        public void Clear()
        {
            RustHost.UiHostGrabClear(ref _slots);
            Array.Clear(_byButton);
        }

        public bool DispatchMotion(int x, int y)
        {
            Span<int> orders = stackalloc int[Slots];
            for (int i = 0; i < Slots; i++) orders[i] = _byButton[i]?.Order ?? int.MinValue;
            byte visited = 0;
            for (int n = 0; n < Slots; n++)
            {
                int idx = RustHost.UiHostGrabNextDispatch(in _slots, orders, ref visited);
                if (idx < 0) return false;
                Window? best = _byButton[idx];
                if (best?.OnMouseMotion != null && best.OnMouseMotion(x, y)) return true;
            }
            return false;
        }

        public Window?[] Snapshot() => (Window?[])_byButton.Clone();

        public void Restore(Window?[] saved)
        {
            RustHost.UiHostGrabClear(ref _slots);
            Array.Copy(saved, _byButton, Slots);
            for (int i = 0; i < Slots; i++)
                if (_byButton[i] is { } w) RustHost.UiHostGrabSet(ref _slots, i, w.GrabId);
        }
    }

    private static readonly PointerGrabState _grab = new();

    internal static bool HasPointerGrab => _grab.Any;

    internal static Window? TakePointerGrab(int button) => _grab.Take(button);

    internal static void ClearPointerGrabs() => _grab.Clear();

    /// <summary>Notify every registered window that the game window lost OS focus (Alt-Tab, screenshot overlay,
    /// minimize, hide) so active typing/edit bars cancel instead of staying invisibly open.</summary>
    internal static void NotifyFocusLost()
    {
        for (int i = 0; i < _windows.Count; i++)
            _windows[i].OnFocusLost?.Invoke();
    }

    /// <summary>Deliver pointer motion directly to grabbing window(s), topmost-first, without consulting non-grabbing windows.</summary>
    internal static bool DispatchGrabMotion(int x, int y) => _grab.DispatchMotion(x, y);

    /// <summary>Deliver a button release directly to the window that held that button's pointer grab.</summary>
    internal static bool DispatchGrabRelease(Window grabbed, int button, int x, int y)
        => grabbed.OnMouseButton != null && grabbed.OnMouseButton(false, button, x, y);

    /// <summary>Focus-mode preference: false = click-to-focus (default), true = hover-to-focus. The
    /// <c>ui.hoverfocus</c> knob is the storage; the setter is the SelfCheck's (a plain value write, no set).</summary>
    public static bool HoverToFocus { get => UiKnobs.HoverFocus.V; set => UiKnobs.HoverFocus.SetTransient(value); }

    /// <summary>The engine keyboard-capture gate, owned by the framework input layer. It drives
    /// <c>CExoInput::KeyboardMode{On,Off}</c> plus the drive-latch reset (<c>TurnOffKeyboardModal</c>) on the
    /// off→on edge, once for every consumer. Null off-device / under LOCKCHAT (no input layer installed).</summary>
    public static Action<bool>? KeyboardGate;

    /// <summary>The single window that owns focus -- the candidate keyboard owner. Null when nothing is focused.</summary>
    public static Window? Focused { get; private set; }

    /// <summary>SDL's click count for the press being routed: 2 on the second click of a double-click, timed by the
    /// system's own double-click setting.</summary>
    public static int Clicks = 1;

    public static IReadOnlyList<Window> Windows => _windows;

    internal static void Register(Window w)
    {
        w.Z = ++_zCounter;
        _windows.Add(w);
    }

    /// <summary>Z handed out below every registration: <see cref="Register"/> only ever assigns positive
    /// values, so a decreasing counter starting at 0 keeps a sent-back window under all of them.</summary>
    private static int _backZ;

    /// <summary>Push a window under every other one, permanently. Registration order is discovery order,
    /// which is type-name sorted, so a window that must paint BELOW the chat box and the dialog panel
    /// (world-anchored nameplates) cannot get there by naming. <see cref="Focus"/> would raise it again,
    /// but only for a focusable window -- a back window sets <c>Focusable = false</c>.</summary>
    public static void SendToBack(Window w) => w.Z = --_backZ;

    /// <summary>Place a persistent HUD window at the bottom of the normal (positive-Z) stack, above
    /// world-anchored windows sent back with <see cref="SendToBack"/> (<c>Z &lt; 0</c>) and below every
    /// registered or modal-dropped panel (<c>Z &gt;= 1</c>). Used with <see cref="UiLayer.UnderGui"/>
    /// so damage numbers and nameplates draw beneath the minimap while native and CX panels draw over it.</summary>
    public static void SendToHudBack(Window w) => w.Z = 0;

    /// <summary>Remove a window; if it held focus, clear the owner so the keyboard-owned gate drops
    /// (stale-owner safety -- a destroyed typing window must not keep gameplay keys suppressed).</summary>
    public static void Unregister(Window w)
    {
        _windows.Remove(w);
        _grab.ClearWindow(w);
        if (Focused == w) SetFocused(null);
    }

    /// <summary>Focus a registered focusable window and raise it to the top of the z-order. No-op for a
    /// non-focusable or already-unregistered window (no dangling focus owner).</summary>
    public static void Focus(Window w)
    {
        if (!w.Focusable || !_windows.Contains(w)) return;
        SetFocused(w);
        w.Z = ++_zCounter;
    }

    /// <summary>Raise a registered window to the top of its band's z-order (even when <see cref="Window.Focusable"/> is false).</summary>
    internal static void BringToFront(Window w)
    {
        if (_windows.Contains(w)) w.Z = ++_zCounter;
    }

    /// <summary>Move focus, ending the outgoing window's keyboard-ownership. A window that loses focus is no
    /// longer typing, so its <see cref="Window.WantsKeyboard"/> is cleared -- otherwise re-focusing it would
    /// silently re-raise the gate and suppress gameplay keys -- the stuck-input class of bug.</summary>
    private static void SetFocused(Window? w)
    {
        if (Focused == w) return;
        if (Focused != null) Focused.WantsKeyboard = false;
        Focused = w;
    }

    /// <summary>Release focus, as a click on empty space does. For a click that lands somewhere the host
    /// cannot hit-test -- over a NUI window, which draws on top of a below-NUI window and takes the press itself.</summary>
    public static void Blur() => SetFocused(null);

    /// <summary>Topmost window (any) whose live UI covers the point, or null. Drives the cursor -- overlays
    /// count. Uses <see cref="Window.Hit"/> so a window's chrome outside its rect (an open dropdown)
    /// still registers. Zero-alloc, like every per-frame read here: the rows sit on the stack and Rust picks.</summary>
    public static Window? HitTest(float px, float py)
    {
        int n = _windows.Count;
        if (n == 0) return null;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Fill(rows, Read.Pick, px, py);
        return Top(rows, RustHost.UiPlanHit);
    }

    /// <summary>A pointer-capturing CX window drawn over the engine's GUI panels (any layer but
    /// <see cref="UiLayer.UnderGui"/>) is the topmost window at the point: a press there is its to take or decline before
    /// any engine GUI object beneath it, since it is what the player sees on top.</summary>
    public static bool OverGuiAt(float px, float py)
        => HitTest(px, py) is { } w && RustHost.UiOverGuiWindow((byte)w.Layer, w.CapturesPointer);

    /// <summary>Offer a press over the engine GUI to the CX window under the pointer alone: one that declines it leaves it
    /// to the engine object beneath, and no other window, though it would take any press, is asked.</summary>
    public static bool OfferOverGui(bool down, int button, int x, int y)
        => HitTest(x, y) is Window w && new ButtonOffer(down, button, x, y).Offer(w);

    /// <summary>Offer a wheel notch over the engine GUI to the CX window drawn over it at the pointer alone, as
    /// <see cref="OfferOverGui"/> offers a press: one that declines it, or no such window, leaves it to the engine.</summary>
    public static bool OfferWheelOverGui(int dy, float x, float y)
        => HitTest(x, y) is { } w && RustHost.UiOverGuiWindow((byte)w.Layer, w.CapturesPointer) && new WheelOffer(dy).Offer(w);

    /// <summary>Topmost FOCUSABLE window under the point: non-focusable windows are skipped for focus, so a
    /// click passes through an overlay to the focusable window beneath it.</summary>
    public static Window? HitTestFocusable(float px, float py)
    {
        int n = _windows.Count;
        if (n == 0) return null;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Fill(rows, Read.PickFocusable, px, py);
        return Top(rows, RustHost.UiPlanFocusableHit);
    }

    /// <summary>Click-to-focus resolution: focus the topmost focusable window under the point and return it;
    /// a click on empty space (no window at all) releases focus; a click on a non-focusable overlay leaves
    /// focus unchanged.</summary>
    public static Window? FocusAt(float px, float py)
    {
        var w = HitTestFocusable(px, py);
        if (w != null) Focus(w);
        else if (HitTest(px, py) == null) SetFocused(null);
        return w;
    }

    /// <summary>Hover-to-focus resolution: when <see cref="HoverToFocus"/> is set, focus the topmost
    /// focusable window under the point as the pointer moves over it. No-op (returns null) in click-to-focus
    /// mode; empty space never releases focus on hover (only a click does), and a window under NUI is skipped
    /// where <paramref name="nuiCovers"/> says a NUI window covers the point.</summary>
    public static Window? HoverFocusAt(float px, float py, bool nuiCovers)
    {
        if (!HoverToFocus) return null;
        var w = HitTestFocusable(px, py);
        if (w == null || w.CoveredByNui(nuiCovers)) return null;
        Focus(w);
        return w;
    }

    /// <summary>The cursor under the pointer: the topmost window's pick, or <see cref="CursorKind.None"/> when
    /// no window is there (the engine cursor stands).</summary>
    public static CursorKind PickCursor(float px, float py)
    {
        var w = HitTest(px, py);
        return w == null ? CursorKind.None : w.CursorAt(px, py);
    }

    /// <summary>Route the keyboard capture on/off for a window: flip its <see cref="Window.WantsKeyboard"/> and drive
    /// the centralized engine gate through <see cref="KeyboardGate"/>. Releasing a window that did not own the
    /// keyboard is a no-op (never tears down the engine's own keyboard mode for vanilla text fields such as the
    /// stock chatbox), and a release while another window still owns the keyboard leaves the gate up. Contract: a
    /// window that takes the keyboard MUST wire <see cref="Window.OnKey"/> -- the owner consumes every key, which is
    /// how it withholds gameplay keybinds, so a handler-less owner eats all.</summary>
    public static void RequestKeyboard(Window w, bool on)
    {
        bool was = w.WantsKeyboard;
        w.WantsKeyboard = on;
        if (!on && (!was || AnyKeyboardOwner)) return;
        KeyboardGate?.Invoke(on);
    }

    /// <summary>True while any registered window is withholding chord consumers (a modal window is up). The
    /// live input layer reads it to decide whether an unconsumed key/button may fall to the hotkey chords.</summary>
    public static bool AnySuppressChords => AnyOf(RustHost.UiPlanModal);

    /// <summary>True while any registered chord-suppressing window also blocks the action camera (menus, settings,
    /// modals). Windows with <see cref="Window.AllowsActionCamera"/> (such as CX's conversation window) are excluded
    /// so the player retains camera control during dialogue.</summary>
    public static bool AnyBlocksActionCamera => AnyOf(RustHost.UiPlanBlocksActionCamera);

    /// <summary>True while a window the player opened to work in is up: one with something for Esc to close, or one that
    /// asks (<see cref="Window.FreesCursor"/>). A HUD panel has neither, so it never counts. Read once a frame.</summary>
    public static bool AnyFreesCursor
    {
        get
        {
            for (int i = 0; i < _windows.Count; i++)
            {
                Window w = _windows[i];
                if (w.UnderScreenFade || w.PanelBlocked) continue;
                if (w.FreesCursor?.Invoke() == true || w.EscArea?.Invoke() != null || w.EscAreaSecondary?.Invoke() != null) return true;
            }
            return false;
        }
    }

    /// <summary>True while a window is the full keyboard owner (chat typing). The pump-level swallow is gated on
    /// its negation -- an owner already suppresses engine keybinds via the keyboard-mode gate, so no swallow.</summary>
    public static bool AnyKeyboardOwner => AnyOf(RustHost.UiPlanKeyboardOwner);

    /// <summary>Whether a walk of <paramref name="kind"/> would visit any window, its flags read now.</summary>
    private static bool AnyOf(byte kind)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Fill(rows, Read.Flags);
        return RustHost.UiRegistryPick(rows, kind, 0) >= 0;
    }

    /// <summary>SDL keycode for Escape, swallowed at the pump by any window that consumes it.</summary>
    private const uint SdlEscape = 0x1B;  // not-an-offset: SDL key code

    /// <summary>Offer Escape to <paramref name="w"/> through its generic <see cref="Window.OnEscape"/> hook first,
    /// then its <see cref="Window.OnKey"/> handler.</summary>
    private static bool TryEscape(Window w, int sdlMods)
        => (w.OnEscape != null && w.OnEscape()) || (w.OnKey != null && w.OnKey(SdlEscape, sdlMods));

    /// <summary>Pump-level swallow ahead of <c>CExoInput::AddEvent</c>: modal (<see cref="Window.SuppressChords"/>)
    /// windows take any key they handle here, then any window its <see cref="Window.OnShortcut"/>. On Escape any
    /// selective window takes it here too, so the engine does not also enqueue its Escape keybind. Topmost-first.</summary>
    public static bool DispatchKeyPumpSwallow(uint key, int sdlMods)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<uint> order = n <= StackRows ? stackalloc uint[StackRows] : new uint[n];
        Fill(rows, Read.Walk);
        bool esc = key == SdlEscape;
        foreach (Window next in Walk(rows, esc ? RustHost.UiPlanLive : RustHost.UiPlanModal, UiLayer.UnderGui, order))
        {
            if (esc) { if (TryEscape(next, sdlMods)) return true; }
            else if (next.OnKey != null && next.OnKey(key, sdlMods)) return true;
        }
        if (esc || ChordHeld(key, sdlMods)) return false;
        foreach (Window next in Walk(rows, RustHost.UiPlanLive, UiLayer.UnderGui, order))
            if (next.OnShortcut != null && next.OnShortcut(key, sdlMods)) return true;
        return false;
    }

    /// <summary>Escape while a stock modal panel is up: offered, topmost-first, to the windows opened from that panel
    /// (<see cref="Window.OverModal"/>), which draw over it.</summary>
    internal static bool DispatchEscapeOverModal(int sdlMods)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<uint> order = n <= StackRows ? stackalloc uint[StackRows] : new uint[n];
        Fill(rows, Read.Walk);
        foreach (Window next in Walk(rows, RustHost.UiPlanLive, UiLayer.UnderGui, order))
            if (next.OverModal != null && next.OverModal() && TryEscape(next, sdlMods)) return true;
        return false;
    }

    /// <summary>ADR-0064 Escape pass for windows drawn above NUI (<see cref="UiLayer.Popup"/> then
    /// <see cref="UiLayer.AboveNui"/>): within each band, keyboard owners run before selective/closable windows.</summary>
    internal static bool DispatchEscapeAboveNui(int sdlMods)
        => DispatchEscapeBand(UiLayer.Popup, sdlMods) || DispatchEscapeBand(UiLayer.AboveNui, sdlMods);

    /// <summary>ADR-0064 Escape pass for below-NUI keyboard owners (chat typing, search inputs, quickbar bind mode):
    /// runs ahead of server NUI close so Escape leaves typing before closing an overlapping NUI window, and swallows
    /// at the pump so Escape cannot leak into <c>CExoInput::AddEvent</c>.</summary>
    internal static bool DispatchEscapeKeyboardOwnerBelowNui(int sdlMods)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Fill(rows, Read.Walk);
        if (Top(rows, RustHost.UiPlanBelowNuiOwner) is not { } owner) return false;
        TryEscape(owner, sdlMods);
        return true;
    }

    /// <summary>ADR-0064 Escape pass for windows drawn below NUI (<see cref="UiLayer.BelowNui"/> then
    /// <see cref="UiLayer.UnderGui"/>), topmost-first.</summary>
    internal static bool DispatchEscapeBelowNui(int sdlMods)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<uint> order = n <= StackRows ? stackalloc uint[StackRows] : new uint[n];
        Fill(rows, Read.Walk);
        foreach (Window next in Walk(rows, RustHost.UiPlanBelowNui, UiLayer.UnderGui, order))
            if (TryEscape(next, sdlMods)) return true;
        return false;
    }

    /// <summary>One band's Escape: its topmost keyboard owner takes Escape outright; with none, its other windows are
    /// asked topmost-first until one consumes it.</summary>
    private static bool DispatchEscapeBand(UiLayer band, int sdlMods)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<uint> order = n <= StackRows ? stackalloc uint[StackRows] : new uint[n];
        Fill(rows, Read.Walk);
        if (Top(rows, RustHost.UiPlanBandOwner, band) is { } owner)
        {
            TryEscape(owner, sdlMods);
            return true;
        }
        foreach (Window next in Walk(rows, RustHost.UiPlanBandSelective, band, order))
            if (TryEscape(next, sdlMods)) return true;
        return false;
    }

    /// <summary>Route a mouse button (press/release) to window content, true at the first window that consumes it.
    /// <paramref name="captureOnly"/> visits only <see cref="Window.CapturesPointer"/> windows: the pump's extra pass BEFORE the engine-GUI yield.</summary>
    public static bool DispatchMouseButton(bool down, int button, int x, int y, bool captureOnly = false)
    {
        if (!down && !captureOnly && _grab.Take(button) is { } grabbed)
            return DispatchGrabRelease(grabbed, button, x, y);
        return Route(new ButtonOffer(down, button, x, y), captureOnly, x, y);
    }

    /// <summary>What <see cref="Route"/> hands each window it visits. Implemented by readonly structs so the
    /// routing call is constrained to one and a pointer event allocates nothing.</summary>
    private interface IOffer { bool Offer(Window w); }

    private readonly struct ButtonOffer(bool down, int button, int x, int y) : IOffer
    {
        public bool Offer(Window w)
        {
            if (w.OnMouseButton == null || !w.OnMouseButton(down, button, x, y)) return false;
            if (down)
            {
                if (w.RaiseOnPress) BringToFront(w);
                _grab.Set(button, w);
            }
            return true;
        }
    }

    private readonly struct WheelOffer(int dy) : IOffer
    {
        public bool Offer(Window w) => w.OnMouseWheel != null && w.OnMouseWheel(dy);
    }

    /// <summary>The modal routing both pointer events take: topmost-first, and when not
    /// <paramref name="captureOnly"/> modal (<see cref="Window.SuppressChords"/>) windows win the event ahead of the
    /// rest -- one plan from <c>cx_core::ui::registry::plan_route</c>, each window visited exactly once, so no
    /// double-invoke. Allocation-free, which is why the offer is a struct: input runs on the pump, and every click
    /// would pay for a closure.</summary>
    private static bool Route<T>(in T offer, bool captureOnly, float x, float y) where T : struct, IOffer
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<uint> order = n <= StackRows ? stackalloc uint[StackRows] : new uint[n];
        Fill(rows, captureOnly ? Read.WalkHit : Read.Walk, x, y);
        foreach (Window next in Walk(rows, captureOnly ? RustHost.UiPlanCapture : RustHost.UiPlanRoute, UiLayer.UnderGui, order))
            if (offer.Offer(next)) return true;
        return false;
    }

    /// <summary>Route pointer motion to window content, topmost-first; true at the first consumer (a drag owns
    /// motion until release, so handlers self-gate on their own grab state). <paramref name="captureOnly"/> visits
    /// only windows that take input ahead of NUI: a modal pointer-capturing window always, and one in a band over NUI
    /// while the pointer is over it (<c>cx_core::ui::arbiter::takes_before_nui</c>). <paramref name="overGuiOnly"/>
    /// skips <see cref="UiLayer.UnderGui"/> windows when an engine GUI panel covers the pointer.</summary>
    public static bool DispatchMouseMotion(int x, int y, bool captureOnly = false, bool overGuiOnly = false)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<uint> order = n <= StackRows ? stackalloc uint[StackRows] : new uint[n];
        Fill(rows, captureOnly ? Read.WalkHit : Read.Walk, x, y);
        byte plan = captureOnly ? RustHost.UiPlanCapture : overGuiOnly ? RustHost.UiPlanOverGui : RustHost.UiPlanLive;
        foreach (Window next in Walk(rows, plan, UiLayer.UnderGui, order))
            if (next.OnMouseMotion != null && next.OnMouseMotion(x, y)) return true;
        return false;
    }

    /// <summary>Route a wheel notch to window content, as <see cref="DispatchMouseButton"/> routes a press; the
    /// wheel event has no position, so the caller supplies the pointer's.</summary>
    public static bool DispatchMouseWheel(int dy, bool captureOnly = false, float px = float.NaN, float py = float.NaN)
        => Route(new WheelOffer(dy), captureOnly, px, py);

    /// <summary>Rows a walk keeps on the stack; more registered windows than this take a heap array instead.</summary>
    private const int StackRows = 128;

    /// <summary>What <see cref="Fill"/> reads of each window beyond its flags. Every read here once ran as the walk
    /// visited each window; reading only what the walk needs keeps the delegate calls behind <see cref="Window.Band"/>
    /// and <see cref="Window.Hit"/> to the windows that read them before.</summary>
    private enum Read : byte
    {
        /// <summary>Flags only: a yes/no gate needs no order.</summary>
        Flags,
        /// <summary>Flags and band: an ordered walk.</summary>
        Walk,
        /// <summary>As <see cref="Read.Walk"/>, plus whether the point hits each live window in a band over NUI (the
        /// windows asked ahead of the NUI yield).</summary>
        WalkHit,
        /// <summary>Whether the point hits each window, and the band of each one it hits.</summary>
        Pick,
        /// <summary>As <see cref="Read.Pick"/>, for focusable windows only.</summary>
        PickFocusable,
    }

    private static byte B(bool v) => v ? (byte)1 : (byte)0;

    /// <summary>Copy each registered window into its row as the event starts: the walk Rust plans over them is fixed
    /// from here, so a handler that raises a window, closes a popup or opens a window changes nothing the walk has
    /// left to visit. <paramref name="rows"/> holds one row per registered window, in registration order.</summary>
    private static void Fill(Span<RustUiWindowRow> rows, Read read, float x = 0, float y = 0)
    {
        for (int i = 0; i < rows.Length; i++)
        {
            Window w = _windows[i];
            // A window whose stock panel the server has disabled takes no input, as one under a screen fade takes none.
            bool faded = w.UnderScreenFade || w.PanelBlocked;
            bool hit = read switch
            {
                Read.Pick => w.Hit(x, y),
                Read.PickFocusable => w.Focusable && w.Hit(x, y),
                _ => false,
            };
            bool band = !faded && (read is Read.Walk or Read.WalkHit || hit);
            UiLayer b = band ? w.Band : UiLayer.UnderGui;
            if (read == Read.WalkHit && !faded && b >= UiLayer.AboveNui) hit = w.Hit(x, y);
            rows[i] = new RustUiWindowRow
            {
                Id = w.GrabId,
                Z = w.Z,
                Band = (byte)b,
                Faded = B(faded),
                Focusable = B(w.Focusable),
                WantsKeyboard = B(w.WantsKeyboard),
                SuppressChords = B(w.SuppressChords),
                CapturesPointer = B(w.CapturesPointer),
                AllowsActionCamera = B(w.AllowsActionCamera),
                Hit = B(hit),
            };
        }
    }

    /// <summary>The registered window a row was copied from, or null once it is unregistered.</summary>
    private static Window? Resolve(uint id, int index)
    {
        if (index < _windows.Count && _windows[index].GrabId == id) return _windows[index];
        for (int i = 0; i < _windows.Count; i++)
            if (_windows[i].GrabId == id) return _windows[i];
        return null;
    }

    /// <summary>The window a walk of <paramref name="kind"/> visits first, or null.</summary>
    private static Window? Top(ReadOnlySpan<RustUiWindowRow> rows, byte kind, UiLayer band = UiLayer.UnderGui)
    {
        int i = RustHost.UiRegistryPick(rows, kind, (byte)band);
        return i < 0 ? null : Resolve(rows[i].Id, i);
    }

    /// <summary>The walk of <paramref name="kind"/> over <paramref name="rows"/>, planned by
    /// <c>cx_core::ui::registry</c> into <paramref name="order"/> (one slot per row).</summary>
    private static Plan Walk(ReadOnlySpan<RustUiWindowRow> rows, byte kind, UiLayer band, Span<uint> order)
        => new() { Rows = rows, Order = order[..RustHost.UiRegistryPlan(rows, kind, (byte)band, order)] };

    /// <summary>The windows a plan visits, in its order, each found by id as the walk reaches it: one unregistered
    /// partway is skipped. A ref struct over the caller's stack rows, so a walk allocates nothing.</summary>
    private ref struct Plan
    {
        internal ReadOnlySpan<RustUiWindowRow> Rows;
        internal ReadOnlySpan<uint> Order;
        private int _k;
        public Window Current { get; private set; }
        public readonly Plan GetEnumerator() => this;
        public bool MoveNext()
        {
            while (_k < Order.Length)
            {
                int i = (int)Order[_k++];
                if (Resolve(Rows[i].Id, i) is { } w)
                {
                    Current = w;
                    return true;
                }
            }
            return false;
        }
    }

    /// <summary>The topmost live window under NUI that names an Escape-closes-NUI area, with both of its areas, each
    /// window's area delegates asked once; false when none names one.</summary>
    internal static bool TopEscArea(out (float X, float Y, float W, float H)? primary, out (float X, float Y, float W, float H)? secondary)
    {
        primary = null;
        secondary = null;
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<EscAreas> areas = n <= StackRows ? stackalloc EscAreas[StackRows] : new EscAreas[n];
        Fill(rows, Read.Walk);
        for (int i = 0; i < n; i++)
        {
            areas[i] = default;
            if (rows[i].Faded != 0 || rows[i].Band >= (byte)UiLayer.AboveNui) continue;
            Window w = _windows[i];
            areas[i].Primary = w.EscArea?.Invoke();
            areas[i].Secondary = w.EscAreaSecondary?.Invoke();
            rows[i].EscArea = B(areas[i].Primary != null || areas[i].Secondary != null);
        }
        int top = RustHost.UiRegistryPick(rows, RustHost.UiPlanEscArea, 0);
        if (top < 0) return false;
        primary = areas[top].Primary;
        secondary = areas[top].Secondary;
        return true;
    }

    /// <summary>One window's Escape-closes-NUI areas, as <see cref="TopEscArea"/> asked them.</summary>
    private struct EscAreas
    {
        public (float X, float Y, float W, float H)? Primary;
        public (float X, float Y, float W, float H)? Secondary;
    }

    /// <summary>The fixed key precedence, live. First a full keyboard owner (chat typing) eats every key;
    /// then selective consumers (a modal dialog) top-down eat what they handle. Returns true when a window
    /// consumed the key -- the caller then does NOT run the engine's original handler. An unconsumed key falls
    /// to the chord layer (subject to <see cref="AnySuppressChords"/>) and then gameplay keybinds.</summary>
    public static bool DispatchKey(uint key, int sdlMods)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<uint> order = n <= StackRows ? stackalloc uint[StackRows] : new uint[n];
        Fill(rows, Read.Walk);
        // Pass 1: the topmost full keyboard owner eats everything.
        if (Top(rows, RustHost.UiPlanKeyboardOwner) is { } owner)
        {
            if (key == SdlEscape && owner.OnEscape != null) { owner.OnEscape(); return true; }
            owner.OnKey?.Invoke(key, sdlMods);
            return true;
        }
        if (key == SdlEscape && ChordHeld(key, sdlMods)) return false;
        // Pass 2: selective consumers, topmost-first.
        foreach (Window next in Walk(rows, RustHost.UiPlanLive, UiLayer.UnderGui, order))
        {
            if (key == SdlEscape) { if (TryEscape(next, sdlMods)) return true; }
            else if (next.OnKey != null && next.OnKey(key, sdlMods)) return true;
        }
        return false;
    }

    /// <summary>Deliver finished text (SDL_TEXTINPUT payload) to the keyboard owner's <see cref="Window.OnText"/>.
    /// Returns true when an owner took it. No owner -> false (the text is dropped, as gameplay has no text sink).</summary>
    public static bool DispatchText(IntPtr payload)
    {
        int n = _windows.Count;
        if (n == 0) return false;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Fill(rows, Read.Walk);
        if (Top(rows, RustHost.UiPlanKeyboardOwner) is not { } owner) return false;
        owner.OnText?.Invoke(payload);
        return true;
    }

    /// <summary>Fire a fallen-through key at the one chord consumer <see cref="ResolveChord"/> ranks first for it; that
    /// consumer still self-gates on its own arm/consent/debounce state.</summary>
    public static void FireChords(uint key, int sdlMods) => ResolveChord((int)key, sdlMods)?.Fire(key, sdlMods);

    /// <summary>Fire a fallen-through mouse button at the chord consumer ranked first for it, asked as key -button.</summary>
    public static void FireMouseChords(int button, int sdlMods) => ResolveChord(-button, sdlMods)?.FireMouse(button, sdlMods);

    /// <summary>The frame's draw count: every frame's draw starts at <see cref="UiLayer.UnderGui"/>, once.</summary>
    private sealed class DrawFrameState { public int No; }

    private static readonly DrawFrameState _drawFrame = new();

    /// <summary>The current frame's number, the stamp <see cref="Window.DrawBand"/> latches against.</summary>
    internal static int DrawFrameNo => _drawFrame.No;

    /// <summary>Every layer, bottom to top.</summary>
    internal static readonly UiLayer[] Layers = Enum.GetValues<UiLayer>();

    /// <summary>The per-frame draw roll-call over every layer, bottom to top, for a site that cannot draw between
    /// the vanilla GUI and NUI; one that can calls <see cref="DrawFrame(UiLayer)"/> at each layer's place.</summary>
    public static void DrawFrame()
    {
        foreach (UiLayer layer in Layers) DrawFrame(layer);
    }

    /// <summary>One band's roll-call: every window's <see cref="Window.DrawContent"/> in that band in ascending z, so the
    /// focused window paints last; the popup band then draws every <see cref="Window.DrawOver"/>. Zero-alloc: it runs on the render
    /// thread inside SwapBuffers, its rows on the stack. Each window's z and band are read once as the band starts, and
    /// <c>cx_core::ui::registry</c> plans the order.</summary>
    public static void DrawFrame(UiLayer layer)
    {
        if (layer == UiLayer.UnderGui)
        {
            _drawFrame.No++;
            SyncPanelBlocks();
        }
        int n = _windows.Count;
        if (n == 0) return;
        Span<RustUiWindowRow> rows = n <= StackRows ? stackalloc RustUiWindowRow[StackRows] : new RustUiWindowRow[n];
        rows = rows[..n];
        Span<uint> order = n <= StackRows ? stackalloc uint[StackRows] : new uint[n];
        for (int i = 0; i < n; i++)
        {
            Window w = _windows[i];
            rows[i] = new RustUiWindowRow { Id = w.GrabId, Z = w.Z, DrawBand = (byte)w.DrawBand };
        }
        foreach (Window next in Walk(rows, RustHost.UiPlanDraw, layer, order))
            if (!next.PanelBlocked) next.DrawContent?.Invoke();
        if (layer is UiLayer.UnderGui or UiLayer.Popup)
            foreach (Window next in Walk(rows, RustHost.UiPlanDrawOver, layer, order))
                if (!next.PanelBlocked) next.DrawOver?.Invoke();
    }

    /// <summary>Read, once a frame, whether the server has disabled the stock panel each window stands in for
    /// (<see cref="Window.StandsFor"/>), from the engine's own record. A window that becomes blocked is told
    /// (<see cref="Window.OnPanelDisabled"/>) and then loses its focus, keyboard and pointer grabs; until the server
    /// enables the panel again it is not drawn and is offered no input. Zero-alloc: a window that stands in for no
    /// panel costs one compare.</summary>
    internal static void SyncPanelBlocks()
    {
        for (int i = 0; i < _windows.Count; i++)
        {
            Window w = _windows[i];
            if (w.StandsFor == GuiPanel.None) continue;
            bool blocked = RustHost.GuiPanelWindowBlocked(
                (int)w.StandsFor,
                w.PanelTarget?.Invoke() ?? GuiPanels.AnyTarget,
                w.ServerOpened != null && w.ServerOpened());
            if (blocked == w.PanelBlocked) continue;
            w.PanelBlocked = blocked;
            if (!blocked) continue;
            w.OnPanelDisabled?.Invoke();
            if (w.WantsKeyboard) RequestKeyboard(w, false);
            _grab.ClearWindow(w);
            if (Focused == w) SetFocused(null);
        }
    }

    public static void AddChordConsumer(IChordConsumer c) { if (!_chords.Contains(c)) _chords.Add(c); }
    public static void RemoveChordConsumer(IChordConsumer c) => _chords.Remove(c);

    /// <summary>The highest-priority chord consumer wanting this key, or null. (The gate is not applied here;
    /// callers use <see cref="ResolveKey"/> for the full precedence, and this to reach the winner.)</summary>
    public static IChordConsumer? ResolveChord(int key)
    {
        IChordConsumer? pick = null;
        for (int i = 0; i < _chords.Count; i++)
        {
            var c = _chords[i];
            if (c.WantsKey(key) && (pick == null || c.Priority > pick.Priority)) pick = c;
        }
        return pick;
    }

    /// <summary>The chord consumer a press goes to: one that wants the very chord (<see cref="IChordConsumer.WantsChord"/>),
    /// else the highest-priority one wanting the key.</summary>
    internal static IChordConsumer? ResolveChord(int key, int sdlMods)
    {
        IChordConsumer? pick = null;
        for (int i = 0; i < _chords.Count; i++)
        {
            var c = _chords[i];
            bool? exact = c.WantsChord(key, sdlMods);
            if (exact == true) return c;
            if (exact == null && c.WantsKey(key) && (pick == null || c.Priority > pick.Priority)) pick = c;
        }
        return pick;
    }

    /// <summary>Whether a chord consumer holds this very chord and may have it now, so no open window may take the press
    /// as its own shortcut. Escape alone always stays with the windows.</summary>
    internal static bool ChordHeld(uint key, int sdlMods)
    {
        if (AnyKeyboardOwner || AnySuppressChords) return false;
        if (key == SdlEscape && RustHost.HotkeyCode((int)key, sdlMods) == (int)key) return false;
        for (int i = 0; i < _chords.Count; i++)
            if (_chords[i].WantsChord((int)key, sdlMods) == true) return true;
        return false;
    }

    /// <summary>The fixed input precedence: keyboard-owned gate → chord consumers → gameplay keybinds. When a
    /// window owns the keyboard, its content eats every key and chords/keybinds are withheld. The gate is
    /// <see cref="AnyKeyboardOwner"/>, so the owner need not be the focused window (chat self-manages focus).</summary>
    public static InputLayer ResolveKey(int key)
        => (InputLayer)RustHost.UiResolveKeyLayer(AnyKeyboardOwner, ResolveChord(key) != null);
}
