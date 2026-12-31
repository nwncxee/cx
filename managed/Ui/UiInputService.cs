using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// The framework's raw-input layer: delegates the six SDL/engine input hooks, engine keyboard-mode gate,
/// modifier tracking, cursor-fold, and Nuklear/GUI probes to <c>cx_host::services::ui_input</c>, feeding
/// captured events into the <see cref="UiHost"/> arbiter.
/// </summary>
public sealed unsafe class UiInputService : IExtenderService
{
    private static ExtenderLog? _log;

    private sealed class PointerState
    {
        public uint NuiHeldMask;
        public uint EngineHeldMask;
    }

    private static readonly PointerState _pointer = new();

    private static bool HasNuiButtonHeld => _pointer.NuiHeldMask != 0;
    private static bool HasEngineButtonHeld => _pointer.EngineHeldMask != 0;
    private static bool HasNonLeftEngineButtonHeld => (_pointer.EngineHeldMask & ~(1u << SdlButtonLeft)) != 0;

    private static void MarkNuiButton(byte btn)
    {
        if (btn < 32) _pointer.NuiHeldMask |= 1u << btn;
    }

    private static bool ClearNuiButton(byte btn)
    {
        if (btn >= 32) return false;
        uint bit = 1u << btn;
        bool was = (_pointer.NuiHeldMask & bit) != 0;
        _pointer.NuiHeldMask &= ~bit;
        return was;
    }

    private static void MarkEngineButton(byte btn)
    {
        if (btn < 32) _pointer.EngineHeldMask |= 1u << btn;
    }

    private static bool ClearEngineButton(byte btn)
    {
        if (btn >= 32) return false;
        uint bit = 1u << btn;
        bool was = (_pointer.EngineHeldMask & bit) != 0;
        _pointer.EngineHeldMask &= ~bit;
        return was;
    }

    internal static uint SwapNuiHeld(uint mask)
    {
        uint prev = _pointer.NuiHeldMask;
        _pointer.NuiHeldMask = mask;
        return prev;
    }

    internal static uint SwapEngineHeld(uint mask)
    {
        uint prev = _pointer.EngineHeldMask;
        _pointer.EngineHeldMask = mask;
        return prev;
    }

    private static void ResetPointerState()
    {
        UiHost.ClearPointerGrabs();
        CX.Services.Nui.NuiHapticsService.Cancel();
        _pointer.NuiHeldMask = 0;
        _pointer.EngineHeldMask = 0;
    }

    private static void OnFocusLost()
    {
        ResetPointerState();
        UiHost.NotifyFocusLost();
        CX.Services.Nui.NuiWindowKeys.Cancel();
    }

    /// <summary>Reset pointer-grab, NUI-held, and typing state when the window loses focus, minimises or hides (fires on both Linux and Windows).</summary>
    internal static void OnWindowEvent(byte kind)
    {
        if (kind is SdlWindowHidden or SdlWindowMinimized or SdlWindowFocusLost)
            OnFocusLost();
        if (kind is SdlWindowHidden or SdlWindowMinimized)
            ThemeTransition.Cancel();
    }

    internal const byte SdlButtonLeft = 1;       // not-an-offset: SDL_BUTTON_LEFT
    private const byte SdlButtonRight = 3;       // not-an-offset: SDL_BUTTON_RIGHT
    internal const byte SdlWindowHidden = 2;     // not-an-offset: SDL_WINDOWEVENT_HIDDEN
    internal const byte SdlWindowMinimized = 7;  // not-an-offset: SDL_WINDOWEVENT_MINIMIZED
    internal const byte SdlWindowFocusLost = 13; // not-an-offset: SDL_WINDOWEVENT_FOCUS_LOST
    private const uint SdlEscape = 0x1B;         // not-an-offset: SDL key code
    private const int GuiPressMask = 1, GuiWheelMask = 8;
    internal const int NoCursor = -1;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        UiHost.KeyboardGate = KbGate;

        var cbs = new UiManagedCallbacks
        {
            OnKeyDown = (nuint)(delegate* unmanaged[Cdecl]<uint, int, byte, byte>)&CbRouteKeyDown,
            OnPumpKeyDown = (nuint)(delegate* unmanaged[Cdecl]<uint, int, byte>)&CbPumpKeyDown,
            OnFireChords = (nuint)(delegate* unmanaged[Cdecl]<uint, int, void>)&CbFireChords,
            OnText = (nuint)(delegate* unmanaged[Cdecl]<nint, void>)&CbText,
            OnMouseMotion = (nuint)(delegate* unmanaged[Cdecl]<int, int, byte>)&CbMouseMotion,
            OnMouseDown = (nuint)(delegate* unmanaged[Cdecl]<byte, byte, int, int, nint, int, byte, byte>)&CbMouseDown,
            OnMouseUp = (nuint)(delegate* unmanaged[Cdecl]<byte, int, int, byte>)&CbMouseUp,
            OnMouseWheel = (nuint)(delegate* unmanaged[Cdecl]<int, float, float, byte>)&CbMouseWheel,
            OnWindowEvent = (nuint)(delegate* unmanaged[Cdecl]<byte, void>)&CbWindowEvent,
            OnCursorProbe = (nuint)(delegate* unmanaged[Cdecl]<int, int, byte>)&CbCursorProbe,
            OnCursorPickInputs = (nuint)(delegate* unmanaged[Cdecl]<byte*, int*, void>)&CbCursorPickInputs,
            OnFocusChanged = (nuint)(delegate* unmanaged[Cdecl]<byte, nint, void>)&CbFocusChanged,
            OnKeyDiagProbe = (nuint)(delegate* unmanaged[Cdecl]<uint, int, byte, byte, byte, byte, void>)&CbKeyDiagProbe,
            OnSnapModChanged = (nuint)(delegate* unmanaged[Cdecl]<int, int, void>)&CbSnapModChanged,
        };
        RustHost.UiInputInit(hooks, in cbs);
    }

    private static void KbGate(bool on) => RustHost.UiKbGate(on);

    /// <summary>Raw-key probe flag, flipped by <c>hotkeys.keydiag</c>.</summary>
    internal static bool KeyDiag
    {
        get => RustHost.UiKeyDiag();
        set => RustHost.UiSetKeyDiag(value);
    }

    /// <summary>The environmental chord gate (`focused && !anyOwner && !anySuppress && !nuiEdit && !kbMode && !nativeDlg`).</summary>
    internal static bool ChordGateClear()
        => RustHost.UiChordGateClear(UiHost.AnyKeyboardOwner, UiHost.AnySuppressChords);

    // ---- Rust -> Managed hook dispatchers ----

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CbKeyDiagProbe(uint key, int _mods, byte focused, byte nuiEdit, byte kbMode, byte natDlg)
    {
        _log?.Info($"[keydiag] key={key} focused={focused != 0} owner={UiHost.AnyKeyboardOwner} " +
                   $"suppress={UiHost.AnySuppressChords} nui={nuiEdit != 0} kbmode={kbMode != 0} natdlg={natDlg != 0}");
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CbRouteKeyDown(uint key, int mods, byte nuiEdit)
        => RouteKeyDown(key, mods, nuiEdit != 0) ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CbPumpKeyDown(uint key, int mods)
        => PumpKeyDown(key, mods) ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CbFireChords(uint key, int mods)
    {
        if (!UiHost.AnyKeyboardOwner && !UiHost.AnySuppressChords)
            UiHost.FireChords(key, mods);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CbWindowEvent(byte kind)
    {
        OnWindowEvent(kind);
        if (WindowNotes.Of(kind) is { } note)
            _log?.Always($"window: {note}");
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CbText(nint textPtr)
    {
        if (!UiHost.AnyKeyboardOwner) CX.Alloy.Db.EditSelect.BeforeText();
        UiHost.DispatchText(textPtr);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CbMouseMotion(int mx, int my)
    {
        ThemeTransition.NotePointer(mx, my);
        CX.Services.Nui.NuiHapticsService.OnMotion(mx, my);
        CX.Services.NuiItems.ItemDragService.OnMotion(mx, my);
        CX.Services.NuiItems.ItemMenuService.OnPointer(mx, my);
        var under = new AtPointer(GuiPressMask);
        if (UiHost.HoverToFocus && !HasNuiButtonHeld && !HasEngineButtonHeld) HoverMoved(mx, my, under);
        return RouteMotion(mx, my, under) == PointerOutcome.Taken ? (byte)1 : (byte)0;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CbMouseDown(byte btn, byte clicks, int mx, int my, nint gui, int mods, byte envClear)
    {
        ThemeTransition.NotePointer(mx, my);
        UiHost.Clicks = clicks;
        if (btn == SdlButtonLeft) CX.Services.Chat.ChatService.NotePress(mx, my);
        if (CaptureMay(new LiveEsc()) && CX.Services.Nui.NuiWindowKeys.CapturesButton(btn, mods)) return 1;
        bool ours = MenuWindowAt(mx, my);
        bool radial = RustHost.UiVanillaRadialOpen();
        if (KeyDiag)
            _log?.Info($"[keydiag] mouse btn={btn} at ({mx},{my}) owner={UiHost.AnyKeyboardOwner} kbmode={RustHost.UiKeyboardModeActive()} held={EngineModifiers.Describe()} gui=0x{gui:x} ({GuiTag(gui)}) menuOurs={ours} radial={radial}");
        var under = new PressUnder(gui != IntPtr.Zero, ours, radial);
        PointerOutcome press = RoutePress(btn, mx, my, under);
        CX.Services.Nui.NuiWindowKeys.OnPress(btn == SdlButtonLeft && press == PointerOutcome.Engine && !radial && under.Nui);
        if (press == PointerOutcome.Taken) return 1;
        if (envClear == 0 || UiHost.AnyKeyboardOwner || UiHost.AnySuppressChords) return 0;
        bool hotkey = CX.Services.Hotkeys.HotkeyInputService.Chord.WantsChord(-btn, mods) == true;
        if (press == PointerOutcome.Unclaimed)
        {
            if (!hotkey && CX.Services.Spellbook.SpellbookService.TryChordMouseDown(btn, mx, my, mods)) { ClearEngineButton(btn); return 1; }
            UiHost.FireMouseChords(btn, mods);
        }
        // A window has no use for a thumb button, so a server's hotkey on one works over it, as a hotkey on a key does.
        else if (hotkey && btn > SdlButtonRight && !radial)
            UiHost.FireMouseChords(btn, mods);
        return 0;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CbMouseUp(byte btn, int mx, int my)
    {
        CX.Alloy.Db.EditSelect.MouseUp();
        if (btn == SdlButtonLeft)
        {
            CX.Services.Nui.NuiHapticsService.OnRelease(mx, my);
            CX.Services.Nui.NuiModelView.OnRelease();
            CX.Services.NuiItems.ItemDragService.OnRelease();
        }
        return RouteRelease(btn, mx, my, new AtPointer(GuiPressMask)) == PointerOutcome.Taken ? (byte)1 : (byte)0;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CbMouseWheel(int dy, float x, float y)
        => RouteWheel(dy, x, y, new AtPointer(GuiWheelMask)) == PointerOutcome.Taken ? (byte)1 : (byte)0;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte CbCursorProbe(int mx, int my)
        => CursorOverUi(mx, my, RustHost.UiVanillaGuiAt(GuiPressMask) != IntPtr.Zero) ? (byte)1 : (byte)0;

    /// <summary>Whether the CX cursor probe claims the pointer: true when a live CX window sits under it,
    /// except when an engine GUI panel covers an <see cref="UiLayer.UnderGui"/> window.</summary>
    internal static bool CursorOverUi(int mx, int my, bool vanillaGui)
        => UiHost.HitTest(mx, my) is { } w && (!vanillaGui || RustHost.UiOverGuiWindow((byte)w.Band, true));

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CbCursorPickInputs(byte* outTargetMode, int* outHeld)
    {
        if (outTargetMode != null)
            *outTargetMode = CX.Services.Camera.TargetFire.Live() != IntPtr.Zero ? (byte)1 : (byte)0;
        if (outHeld != null)
            *outHeld = CX.Services.Nui.HeldImageService.HoldsCursor ? CX.Services.Nui.HeldImageService.HeldCursor : NoCursor;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CbFocusChanged(byte focused, nint exoApp)
    {
        if (exoApp != IntPtr.Zero) ClientApi.LiveExoApp = exoApp;
        if (focused == 0) OnFocusLost();
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void CbSnapModChanged(int mx, int my)
    {
        if (WindowFrame.AnyMovedPlacing && UiHost.HasPointerGrab)
            UiHost.DispatchGrabMotion(mx, my);
    }

    // ---- Shared Arbiter / Esc / Pointer Routing (used directly by SelfChecks too) ----

    internal static bool PumpKeyDown(uint key, int mods) => PumpKeyDown(key, mods, new LiveEsc());

    internal static bool PumpKeyDown<T>(uint key, int mods, in T under) where T : struct, IEscUnder
    {
        bool typing = UiHost.AnyKeyboardOwner || UiHost.AnySuppressChords || under.StockModal || under.Cutscene || under.EngineKeyboard;
        if (CaptureMay(under) && CX.Services.Nui.NuiWindowKeys.Captures(key, mods)) return true;
        if (key == SdlEscape)
        {
            if (under.StockModal && !under.Cutscene && UiHost.DispatchEscapeOverModal(mods)) return true;
            if (StockFirst(under)) return false;
            if (CX.Services.NuiItems.ItemDragService.Dragging)
            {
                CX.Services.NuiItems.ItemDragService.OnCancel();
                return true;
            }
            if (under.NuiEdit) return !typing && CX.Services.Nui.NuiWindowKeys.Presses(key, mods, inField: true);
            if (!typing && UiHost.ChordHeld(key, mods)) return CX.Services.Nui.NuiWindowKeys.Presses(key, mods, inField: false);
            if (UiHost.DispatchEscapeAboveNui(mods)) return true;
            if (!typing && CX.Services.Nui.NuiWindowKeys.Presses(key, mods, inField: false)) return true;
            if (UiHost.DispatchEscapeKeyboardOwnerBelowNui(mods)) return true;
            if (EscClosesNui(under.Nuklear)) return true;
            return UiHost.DispatchEscapeBelowNui(mods);
        }
        if (KnobPanelService.PeekEats(key)) return true;
        if (!typing && CX.Services.Nui.NuiWindowKeys.Presses(key, mods, under.NuiEdit)) return true;
        if (UiHost.AnyKeyboardOwner || under.NuiEdit) return false;
        return UiHost.DispatchKeyPumpSwallow(key, mods);
    }

    /// <summary>Whether an element waiting for a key may have a press. The player's last click asked for it, so it comes
    /// before a chat line or a text field left open and before any window of CX's; the game's own dialog and a cutscene
    /// come first.</summary>
    private static bool CaptureMay<T>(in T under) where T : struct, IEscUnder => !under.StockModal && !under.Cutscene;

    internal static bool RouteKeyDown(uint key, int mods, bool nuiEdit) => RouteKeyDown(key, mods, nuiEdit, new LiveEsc());

    internal static bool RouteKeyDown<T>(uint key, int mods, bool nuiEdit, in T under) where T : struct, IEscUnder
    {
        if (nuiEdit) return false;
        if (key == SdlEscape && StockFirst(under)) return CX.Alloy.Db.EditSelect.OnKey(key, mods);
        if (KnobPanelService.PeekEats(key)) return true;
        return UiHost.DispatchKey(key, mods) || CX.Alloy.Db.EditSelect.OnKey(key, mods);
    }

    private static bool StockFirst<T>(in T under) where T : struct, IEscUnder
        => RustHost.UiStockFirst(under.StockModal, under.Cutscene, UiHost.AnyKeyboardOwner, under.EngineKeyboard, under.Targeting);

    private static bool EscClosesNui(IntPtr nuklear)
    {
        if (!UiHost.TopEscArea(out (float X, float Y, float W, float H)? primary, out (float X, float Y, float W, float H)? secondary))
            return false;
        if (secondary is { } s && EscNui.CloseOver(nuklear, s.X, s.Y, s.W, s.H)) return true;
        return primary is { } p && EscNui.CloseOver(nuklear, p.X, p.Y, p.W, p.H);
    }

    internal interface IEscUnder
    {
        bool StockModal { get; }
        bool Cutscene { get; }
        IntPtr Nuklear { get; }
        bool NuiEdit { get; }
        bool EngineKeyboard { get; }
        bool Targeting { get; }
    }

    internal readonly record struct EscUnder(bool StockModal, bool Cutscene, IntPtr Nuklear, bool NuiEdit = false, bool EngineKeyboard = false, bool Targeting = false) : IEscUnder;

    private readonly struct LiveEsc : IEscUnder
    {
        public bool StockModal => Native.ModalPanelUp();
        public bool Cutscene => RustHost.UiCutsceneMode();
        public IntPtr Nuklear => RustHost.UiNuklearCtx();
        public bool NuiEdit => RustHost.UiNuiEditFocused();
        public bool EngineKeyboard => RustHost.UiKeyboardModeActive();
        public bool Targeting => CX.Services.Camera.TargetFire.Live() != IntPtr.Zero;
    }

    internal interface IPointerUnder
    {
        bool Nui { get; }
        bool Gui { get; }
        bool MenuOurs { get; }
        bool EngineRadial { get; }
    }

    internal readonly record struct PointerUnder(bool Nui, bool Gui, bool MenuOurs, bool EngineRadial = false) : IPointerUnder;

    private readonly struct PressUnder(bool gui, bool ours, bool engineRadial) : IPointerUnder
    {
        public bool Nui => RustHost.UiNuiHovered();
        public bool Gui => gui;
        public bool MenuOurs => ours;
        public bool EngineRadial => engineRadial;
    }

    private readonly struct AtPointer(int mask) : IPointerUnder
    {
        public bool Nui => RustHost.UiNuiHovered();
        public bool Gui => RustHost.UiVanillaGuiAt(mask) != IntPtr.Zero;
        public bool MenuOurs => MenuWindowUnderPointer();
        public bool EngineRadial => RustHost.UiVanillaRadialOpen();
    }

    internal enum PointerOutcome { Taken, Engine, Unclaimed }

    internal static PointerOutcome RoutePress<T>(byte btn, int mx, int my, in T under) where T : struct, IPointerUnder
    {
        UiHost.TakePointerGrab(btn);
        ClearNuiButton(btn);
        ClearEngineButton(btn);
        // The vanilla radial (CRadialMenu) renders in sceneGUI_Overlay above every CX layer and
        // reads pointer input through CGuiMan's mouse capture rather than GuiObjectHitCheck.
        if (under.EngineRadial) { MarkEngineButton(btn); UiHost.Blur(); return PointerOutcome.Engine; }
        bool cxOver = UiHost.OverGuiAt(mx, my);
        if (UiHost.DispatchMouseButton(true, btn, mx, my, captureOnly: true)) return PointerOutcome.Taken;
        if (under.Nui && btn == SdlButtonLeft) { CX.Services.Nui.HeldImageService.OnPress(); CX.Services.NuiItems.ItemDragService.OnPress(mx, my); CX.Services.Nui.NuiModelView.OnPress(); CX.Services.Nui.NuiHapticsService.OnPress(mx, my); }
        if (under.Nui && btn == SdlButtonRight && CX.Services.Nui.NuiWindowLock.OnRightPress(mx, my)) return PointerOutcome.Taken;
        if (under.Nui) { MarkNuiButton(btn); UiHost.Blur(); return PointerOutcome.Engine; }
        if (under.Gui && !under.MenuOurs && !cxOver) { MarkEngineButton(btn); UiHost.Blur(); return PointerOutcome.Engine; }
        if (under.Gui && !under.MenuOurs)
        {
            if (UiHost.OfferOverGui(true, btn, mx, my)) return PointerOutcome.Taken;
            MarkEngineButton(btn);
            UiHost.Blur();
            return PointerOutcome.Engine;
        }
        if (!UiHost.HoverToFocus) UiHost.FocusAt(mx, my);
        if (UiHost.DispatchMouseButton(true, btn, mx, my)) return PointerOutcome.Taken;
        MarkEngineButton(btn);
        return PointerOutcome.Unclaimed;
    }

    internal static PointerOutcome RouteMotion<T>(int mx, int my, in T under) where T : struct, IPointerUnder
    {
        if (under.EngineRadial) return PointerOutcome.Engine;
        if (UiHost.HasPointerGrab)
            return UiHost.DispatchGrabMotion(mx, my) ? PointerOutcome.Taken : PointerOutcome.Unclaimed;
        if (HasNuiButtonHeld) return PointerOutcome.Engine;
        if (HasNonLeftEngineButtonHeld) return PointerOutcome.Engine;
        bool overEngineGui = under.Gui && !under.MenuOurs;
        if (HasEngineButtonHeld)
        {
            // Left-mouse engine drag (e.g. vanilla scrollbar or store item drag): let hover update without swallowing motion.
            UiHost.DispatchMouseMotion(mx, my, overGuiOnly: overEngineGui);
            return PointerOutcome.Engine;
        }
        if (under.Nui)
            return UiHost.DispatchMouseMotion(mx, my, captureOnly: true) ? PointerOutcome.Taken : PointerOutcome.Engine;
        if (overEngineGui)
            return UiHost.DispatchMouseMotion(mx, my, overGuiOnly: true) ? PointerOutcome.Taken : PointerOutcome.Engine;
        return UiHost.DispatchMouseMotion(mx, my) ? PointerOutcome.Taken : PointerOutcome.Unclaimed;
    }

    internal static PointerOutcome RouteRelease<T>(byte btn, int mx, int my, in T under) where T : struct, IPointerUnder
    {
        if (under.EngineRadial)
        {
            UiHost.TakePointerGrab(btn);
            ClearNuiButton(btn);
            ClearEngineButton(btn);
            return PointerOutcome.Engine;
        }
        if (UiHost.TakePointerGrab(btn) is { } grabbed)
        {
            ClearNuiButton(btn);
            ClearEngineButton(btn);
            return UiHost.DispatchGrabRelease(grabbed, btn, mx, my) ? PointerOutcome.Taken : PointerOutcome.Unclaimed;
        }
        if (ClearNuiButton(btn)) return PointerOutcome.Engine;
        if (ClearEngineButton(btn))
        {
            if (btn != SdlButtonLeft) return PointerOutcome.Engine;
            // A stock panel took the press. A window hidden beneath that panel cannot
            // take its release. Explicit CX grabs were handled above; open popups stay in Band.Popup.
            if (under.Gui && !under.MenuOurs && UiHost.HitTest(mx, my) is { Band: UiLayer.UnderGui })
                return PointerOutcome.Engine;
            return UiHost.DispatchMouseButton(false, btn, mx, my) ? PointerOutcome.Taken : PointerOutcome.Engine;
        }
        if (under.Nui)
            return UiHost.DispatchMouseButton(false, btn, mx, my, captureOnly: true) ? PointerOutcome.Taken : PointerOutcome.Engine;
        return UiHost.DispatchMouseButton(false, btn, mx, my) ? PointerOutcome.Taken : PointerOutcome.Unclaimed;
    }

    internal static PointerOutcome RouteWheel<T>(int dy, float x, float y, in T under) where T : struct, IPointerUnder
    {
        if (under.EngineRadial) return PointerOutcome.Engine;
        if (UiHost.DispatchMouseWheel(dy, captureOnly: true, x, y)) return PointerOutcome.Taken;
        if (under.Nui) return CX.Services.Nui.NuiModelView.OnWheel(dy) ? PointerOutcome.Taken : PointerOutcome.Engine;
        if (under.Gui && !under.MenuOurs) return UiHost.OfferWheelOverGui(dy, x, y) ? PointerOutcome.Taken : PointerOutcome.Engine;
        return UiHost.DispatchMouseWheel(dy) ? PointerOutcome.Taken : PointerOutcome.Unclaimed;
    }

    internal static void HoverMoved<T>(int mx, int my, in T under) where T : struct, IPointerUnder
    {
        if (!under.EngineRadial) UiHost.HoverFocusAt(mx, my, under.Nui);
    }

    internal static int CursorFor(int id, bool overUi, bool targetMode, int held)
        => RustHost.UiCursorFor(id, overUi, targetMode, held);

    internal static bool NuiOver(IntPtr ctx, NkWindowIsAnyHoveredFn hovered, int mx, int my)
        => RustHost.UiNuiOver(ctx, (nuint)(nint)hovered, mx, my);

    private static string GuiTag(IntPtr gui)
    {
        if (gui == IntPtr.Zero) return "-";
        uint t = RustHost.UiGuiTagU32(gui);
        return new string(new[] { (char)((t >> 24) & 0xff), (char)((t >> 16) & 0xff), (char)((t >> 8) & 0xff), (char)(t & 0xff) });
    }

    internal static bool EngineGuiWantsPress() => RustHost.UiEngineGuiWantsPress();

    private static bool MenuWindowAt(int x, int y) => GearSurface && UiHost.HitTest(x, y) != null;

    private static bool GearSurface => GameGate.AtMainMenu || GameGate.OptionsOpen;

    private static bool MenuWindowUnderPointer()
        => GearSurface && RustHost.UiMouseState(out int mx, out int my) && UiHost.HitTest(mx, my) != null;

    internal static (int X, int Y) GuiPointer(int mx, int my, int vpW, int vpH)
        => RustHost.UiGuiPointer(mx, my, vpW, vpH);

    internal static bool AppFocused => RustHost.UiAppFocused();

    internal static bool SetAppFocusedForCheck(bool focused) => RustHost.UiSetAppFocused(focused);

    internal static bool NuiCovers(float x, float y) => RustHost.UiNuiCovers(x, y);

    internal static bool NuiCoversIn(IntPtr ctx, float x, float y) => RustHost.UiNuiCoversIn(ctx, x, y);

    internal static IntPtr ExoInput() => RustHost.UiExoInput();
}
