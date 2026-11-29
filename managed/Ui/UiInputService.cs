using System;
using System.Collections.Generic;
using System.IO;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Ui;

/// <summary>
/// The framework's raw-input layer: it owns the SDL/engine input hooks, the centralized keyboard gate, the
/// environmental chord gates and the pointer cursor, feeding every captured event into the <see cref="UiHost"/>
/// arbiter so no service owns capture. Precedence: focused content → chord consumers → gameplay keybinds.
/// </summary>
/// <remarks>State is static (the <c>[UnmanagedCallersOnly]</c> handlers demand it); the hooks are cold, so they may allocate.</remarks>
public sealed unsafe class UiInputService : IExtenderService
{
    private static ExtenderLog? _log;

    // ---- SDL_Event layout (verified against WinMessageHandler; same offsets the old capture used) ----
    private const uint SdlKeyDown = 0x300, SdlKeyUp = 0x301, SdlTextInput = 0x303;  // not-an-offset: SDL key/event code
    private const uint SdlWindowEvent = 0x200;  // not-an-offset: SDL key/event code
    private const uint SdlMouseMotion = 0x400, SdlMouseDown = 0x401, SdlMouseUp = 0x402, SdlMouseWheel = 0x403;  // not-an-offset: SDL key/event code

    // NUI keyboard-focus probe: ctx->active (0x6730) is the focused window; win->edit.active (0x18c) is nonzero
    // while an edit box has focus. NUI runs a parallel SDL pump, so a key typed in a NUI field still reaches us.
    /// <summary>nuklear's window list, as <c>nk_window_is_any_hovered</c> @0xee69f0 walks it: ctx->begin, win->flags
    /// (skipped when hidden|closed), win->bounds (x,y,w,h floats in SDL window pixels -- nk_sdl_handle_event feeds
    /// the raw event x/y), win->next. Minimized windows show only a header, so they cover nothing.</summary>
    private const uint NkWinHiddenClosed = 0x4400, NkWinMinimized = 0x10000;  // not-an-offset: nuklear window flags
    // Native (vanilla) dialog probe: *(gui+0x70) non-null while a native conversation panel is up.
    private const int UiCursorId = 3;   // engine walk/default ground pointer

    private static bool _focused = true;
    private static readonly HashSet<uint> _keysDown = new();   // held keys, for the auto-repeat gate on chords

    private static IntPtr _exoInputGlobal, _appMgr;
    // Resolved at type init, not Initialize: the engine-GUI probes serve MouseLookService before Initialize runs.
    private static readonly IntPtr _nuklearGlobal = Native.Sym(SymbolMap.Nuklear);
    private static readonly NkWindowIsAnyHoveredFn _nkAnyHovered = EngineFn.NkWindowIsAnyHovered;
    private static readonly IntPtr _guiManGlobal = Native.Sym(SymbolMap.GuiMan);         // &g_pGuiMan
    private static bool _kbHeld;   // our view of the engine keyboard-capture gate; edges drive the modal reset

    // Trampolines to the engine originals.
    private static HandleWMKeyDownFn _keyOrig;
    /// <summary>Chain slot on the SDL pump (MouseLookService sits above us); <c>*_winMsg</c> is the next layer.</summary>
    private static WinMessageHandlerFn* _winMsg;
    private static OnGainFocusFn _gainOrig;
    private static OnLostFocusFn _lostOrig;
    private static UpdateMouseCursorAppearanceFn _origUpdateCursor;
    private static SetMouseCursorFn _origSetCursor;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _log = log;
        _exoInputGlobal  = Native.Sym(SymbolMap.ExoInput);
        _appMgr          = Native.Sym(SymbolMap.AppManager);

        UiHost.KeyboardGate = KbGate;   // centralized engine keyboard gate: one owner for all consumers

        _keyOrig    = hooks.InstallHandleWMKeyDown(&OnKeyDown);
        _winMsg     = hooks.ChainWinMessageHandler(&OnWinMessage, 0);
        _gainOrig   = hooks.InstallOnGainFocus(&OnGain);
        _lostOrig   = hooks.InstallOnLostFocus(&OnLost);

        // Cursor fold needs BOTH hooks: OnUpdateCursor decides "over UI", OnSetMouseCursor forces the pointer.
        // A Zero trampoline means Install did not hook the symbol (prepare failed / unresolved), so the handler is
        // never active -- but only arm the fold when both resolved, mirroring the old CursorService clean bail, so
        // OnUpdateCursor does no useless work when the forcing half is missing.
        _origUpdateCursor = hooks.InstallUpdateMouseCursorAppearance(&OnUpdateCursor);
        if (_origUpdateCursor != null)
        {
            _origSetCursor = hooks.InstallSetMouseCursor(&OnSetMouseCursor);
            _cursorFoldActive = _origSetCursor != null;
            if (!_cursorFoldActive)
                log.Info("UiInputService: cursor fold disabled (SetMouseCursor hook unavailable)");
        }

        log.Info(_winMsg != null
            ? "UiInputService: input capture owned (keys/mouse/focus) -- routing through the UiHost arbiter"
            : "UiInputService: input capture not installed (Chain refused: symbol unresolved or single-owned)");
    }

    // ---- the centralized keyboard gate (was ChatService.KeyboardMode) --------------------------
    /// <summary>Drive the engine's gameplay-key gate for the keyboard owner. On the off→on edge only, also run
    /// vanilla's <c>TurnOffKeyboardModal</c> (the step CGuiEdit::SetFocus does after KeyboardModeOn) to clear the
    /// WASD drive latch and send AbortDriveControl -- without it a keyup gated mid-walk leaves the player stuck
    /// moving. Edge-gated so a re-sync doesn't re-hit the HUD on every key.</summary>
    private static void KbGate(bool on)
    {
        IntPtr inst = ExoInput();
        if (inst == IntPtr.Zero) return;
        if (on)
        {
            if (EngineFn.KeyboardModeOn != null) EngineFn.KeyboardModeOn(inst);
            // TurnOffKeyboardModal double-derefs g_pAppManager unguarded -> gate on a live app manager.
            if (!_kbHeld && EngineFn.TurnOffKeyboardModal != null && _appMgr != IntPtr.Zero && *(IntPtr*)_appMgr != IntPtr.Zero)
                EngineFn.TurnOffKeyboardModal();
        }
        else if (EngineFn.KeyboardModeOff != null) EngineFn.KeyboardModeOff(inst);
        _kbHeld = on;
    }

    private static int RawMods() => EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0;

    /// <summary>Raw-key probe, reporting the framework-level gates. OFF by default -- it logs every keydown,
    /// so the whole point of the feature (not being a keylogger) forbids it as a default. Flipped by
    /// <c>hotkeys.keydiag</c>, which <see cref="CX.Services.Hotkeys.Hotkeys"/> owns; volatile because the command runs on the input
    /// thread and the pump reads it on its own.</summary>
    internal static volatile bool KeyDiag;

    // ---- key path: HandleWMKeyDownMessage --------------------------------------------------------
    [UnmanagedCallersOnly]
    private static int OnKeyDown(uint key, uint flags)
    {
        int mods = RawMods();
        if (KeyDiag)
            _log?.Info($"[keydiag] key={key} focused={_focused} owner={UiHost.AnyKeyboardOwner} " +
                       $"suppress={UiHost.AnySuppressChords} nui={NuiEditFocused()} kbmode={KeyboardModeActive()} natdlg={NativeDialogOpen()}");
        // Precedence: a window (keyboard owner or selective modal) eats it -> don't run the engine original.
        // Unless a NUI edit box has focus: NUI draws over us and runs its own SDL pump, so a key routed to our
        // keyboard owner as well would land in BOTH fields at once.
        if (RouteKeyDown(key, mods, NuiEditFocused())) return 0;
        // Chord layer: only on the fresh press (auto-repeat gate), and only when the gate is clear.
        bool fresh = _keysDown.Add(key);
        if (fresh && ChordGateClear()) UiHost.FireChords(key, mods);
        return _keyOrig != null ? _keyOrig(key, flags) : 0;   // observe, never consume gameplay
    }

    /// <summary>The environmental chord gate: hotkeys fire only while the app is focused and no other text sink or
    /// modal owns input -- the keyboard owner (chat typing), a window withholding chords (our dialog), a NUI edit
    /// box, the engine keyboard mode (debug console / vanilla field), or a native conversation panel. Any null link
    /// reads as "clear". Keys the owner ate never reach here, so the owner check only matters for mouse chords.</summary>
    internal static bool ChordGateClear()
        => _focused && !UiHost.AnyKeyboardOwner && !UiHost.AnySuppressChords
           && !NuiEditFocused() && !KeyboardModeActive() && !NativeDialogOpen();

    // ---- SDL pump: WinMessageHandler ------------------------------------------------------------
    [UnmanagedCallersOnly]
    private static int OnWinMessage(IntPtr ev)
    {
        if (ev != IntPtr.Zero)
        {
            if (EngineModifiers.BarStale) EngineModifiers.OnIdle(KeyboardModeActive());
            switch (*(uint*)ev)
            {
                case SdlWindowEvent:
                    if (WindowNotes.Of(((SdlEvent*)ev)->WindowKind) is { } note) _log?.Always($"window: {note}");
                    break;
                case SdlKeyDown:
                    EngineModifiers.OnKey(((SdlEvent*)ev)->Mod, KeyboardModeActive());
                    if (PumpKeyDown(((SdlEvent*)ev)->SymU, RawMods())) return 0;
                    break;
                case SdlKeyUp:
                    EngineModifiers.OnKey(((SdlEvent*)ev)->Mod, KeyboardModeActive());
                    _keysDown.Remove(((SdlEvent*)ev)->SymU);
                    break;
                case SdlTextInput:
                    // ...and the same for finished text: a focused NUI edit box owns the keyboard outright.
                    if (!NuiEditFocused())
                    {
                        if (!UiHost.AnyKeyboardOwner) CX.Alloy.Db.EditSelect.BeforeText();   // typing replaces a game edit box's selection
                        UiHost.DispatchText((nint)(&((SdlEvent*)ev)->Text));   // finished UTF-8 -> the keyboard owner's edit line
                    }
                    break;
                case SdlMouseMotion:
                {
                    int mx = ((SdlEvent*)ev)->X, my = ((SdlEvent*)ev)->Y;
                    CX.Services.NuiItems.ItemDragService.OnMotion(mx, my);   // a held press turns into a drag once the pointer travels
                    CX.Services.NuiItems.ItemMenuService.OnPointer(mx, my);   // a menu.open=pointer opens here
                    if (UiHost.HoverToFocus) HoverMoved(mx, my, new AtPointer(GuiPressMask));
                    if (UiHost.DispatchMouseMotion(mx, my))
                    {
                        // Swallowing motion starves both nuklear's feed and CGuiMan's tracked cursor, which hang
                        // off CExoInput::AddEvent below us: sync both directly so NuiHovered, VanillaGuiAt and the
                        // software cursor keep tracking while edge-scroll / camera motion stay blocked.
                        if (EngineFn.NkSdlCopyEvent != null) EngineFn.NkSdlCopyEvent(ev);
                        SyncGuiPointer(mx, my);
                        return 0;
                    }
                    break;
                }
                case SdlMouseDown:
                {
                    EngineModifiers.OnButton(RawMods(), KeyboardModeActive());
                    byte btn = ((SdlEvent*)ev)->Button;
                    UiHost.Clicks = ((SdlEvent*)ev)->Clicks;
                    int mx = ((SdlEvent*)ev)->X, my = ((SdlEvent*)ev)->Y;
                    IntPtr gui = VanillaGuiAt(GuiPressMask);
                    bool ours = MenuWindowAt(mx, my);
                    if (KeyDiag)
                        _log?.Info($"[keydiag] mouse btn={btn} at ({mx},{my}) owner={UiHost.AnyKeyboardOwner} kbmode={KeyboardModeActive()} held={EngineModifiers.Describe()} gui=0x{gui:x} ({GuiTag(gui)}) menuOurs={ours}");
                    PointerOutcome press = RoutePress(btn, mx, my, new PressUnder(gui != IntPtr.Zero, ours));
                    if (press == PointerOutcome.Taken) return 0;
                    if (press == PointerOutcome.Unclaimed && ChordGateClear()) UiHost.FireMouseChords(btn, RawMods());
                    break;
                }
                case SdlMouseUp:
                {
                    EngineModifiers.OnButton(RawMods(), KeyboardModeActive());
                    CX.Alloy.Db.EditSelect.MouseUp();
                    if (((SdlEvent*)ev)->Button == SdlButtonLeft) { CX.Services.Nui.NuiModelView.OnRelease(); CX.Services.NuiItems.ItemDragService.OnRelease(); }
                    byte btn = ((SdlEvent*)ev)->Button;
                    int mx = ((SdlEvent*)ev)->X, my = ((SdlEvent*)ev)->Y;
                    if (UiHost.DispatchMouseButton(false, btn, mx, my)) return 0;
                    break;
                }
                case SdlMouseWheel:
                {
                    Pointer(out float x, out float y);
                    if (RouteWheel(((SdlEvent*)ev)->WheelY, x, y, new AtPointer(GuiWheelMask)) == PointerOutcome.Taken) return 0;
                    break;
                }
            }
        }
        return _winMsg != null ? (*_winMsg)(ev) : 0;
    }

    /// <summary>The pump's key-down step, ahead of <c>CExoInput::AddEvent</c> queueing the scancode keybind: Esc drops a
    /// carried item, then closes a server NUI window over a CX one, then a modal window swallows its key while no
    /// keyboard owner is typing. True when the key stops here.</summary>
    internal static bool PumpKeyDown(uint key, int mods) => PumpKeyDown(key, mods, new LiveEsc());

    /// <summary><see cref="PumpKeyDown(uint, int)"/> with what an Esc finds read through <paramref name="under"/>.</summary>
    internal static bool PumpKeyDown<T>(uint key, int mods, in T under) where T : struct, IEscUnder
    {
        if (key == SdlEscape && StockFirst(under)) return false;
        if (key == SdlEscape && CX.Services.NuiItems.ItemDragService.Dragging)
        {
            CX.Services.NuiItems.ItemDragService.OnCancel();
            return true;
        }
        if (UiHost.AnyKeyboardOwner || under.NuiEdit) return false;
        if (key == SdlEscape && EscClosesNui(under.Nuklear)) return true;
        return UiHost.DispatchKeyPumpSwallow(key, mods);
    }

    /// <summary>The key-down step at <c>HandleWMKeyDownMessage</c>: CX's windows, then a game edit box's selection keys,
    /// none of it while a NUI edit box (<paramref name="nuiEdit"/>) has the key. True when CX took it from the engine.</summary>
    internal static bool RouteKeyDown(uint key, int mods, bool nuiEdit) => RouteKeyDown(key, mods, nuiEdit, new LiveEsc());

    /// <summary><see cref="RouteKeyDown(uint, int, bool)"/> with what an Esc finds read through <paramref name="under"/>.</summary>
    internal static bool RouteKeyDown<T>(uint key, int mods, bool nuiEdit, in T under) where T : struct, IEscUnder
    {
        if (nuiEdit) return false;
        if (key == SdlEscape && StockFirst(under)) return CX.Alloy.Db.EditSelect.OnKey(key, mods);
        return UiHost.DispatchKey(key, mods) || CX.Alloy.Db.EditSelect.OnKey(key, mods);
    }

    /// <summary>Esc is the engine's while a stock modal panel is up, a cutscene plays, or the engine itself owns
    /// keyboard mode (voice menu, debug console, vanilla text field) while no CX window owns the keyboard.</summary>
    private static bool StockFirst<T>(in T under) where T : struct, IEscUnder
        => under.StockModal || under.Cutscene || (!UiHost.AnyKeyboardOwner && under.EngineKeyboard);

    /// <summary>Esc closes the server NUI window drawn over the topmost CX window Esc would close, when that window
    /// draws under NUI. True when one closed; the CX window is left open.</summary>
    private static bool EscClosesNui(IntPtr nuklear)
    {
        Window? top = null;
        (float X, float Y, float W, float H) area = default;
        foreach (Window w in UiHost.Windows)
            if ((top == null || w.Order > top.Order) && w.EscArea?.Invoke() is { } a) { top = w; area = a; }
        return top != null && top.Band < UiLayer.AboveNui && EscNui.CloseOver(nuklear, area.X, area.Y, area.W, area.H);
    }

    /// <summary>What an Esc press finds on the engine's side: a stock modal panel, a cutscene, engine keyboard mode,
    /// a NUI edit box holding the keyboard, and the nuklear context. Each is read when asked.</summary>
    internal interface IEscUnder
    {
        bool StockModal { get; }
        bool Cutscene { get; }
        IntPtr Nuklear { get; }
        bool NuiEdit { get; }
        bool EngineKeyboard { get; }
    }

    /// <summary>The engine's answers, settled in advance.</summary>
    internal readonly record struct EscUnder(bool StockModal, bool Cutscene, IntPtr Nuklear, bool NuiEdit = false, bool EngineKeyboard = false) : IEscUnder;

    /// <summary>The engine's answers, read from the live client.</summary>
    private readonly struct LiveEsc : IEscUnder
    {
        public bool StockModal => Native.ModalPanelUp();
        public bool Cutscene
        {
            get
            {
                IntPtr app = CX.Services.Camera.CameraService.App();
                return app != IntPtr.Zero && new CClientExoApp(app).Internal.CutsceneMode != 0;
            }
        }
        public IntPtr Nuklear => _nuklearGlobal != IntPtr.Zero ? *(IntPtr*)_nuklearGlobal : IntPtr.Zero;
        public bool NuiEdit => NuiEditFocused();
        public bool EngineKeyboard => KeyboardModeActive();
    }

    /// <summary>What the engine's probes find under the pointer at a press, a wheel notch or a motion: a NUI window, a
    /// stock GUI object, and whether the gear surface's exemption hands the point to a CX window. Each is read when asked.</summary>
    internal interface IPointerUnder
    {
        bool Nui { get; }
        bool Gui { get; }
        bool MenuOurs { get; }
    }

    /// <summary>The probes' answers, settled in advance.</summary>
    internal readonly record struct PointerUnder(bool Nui, bool Gui, bool MenuOurs) : IPointerUnder;

    /// <summary>A press: the stock GUI and the gear exemption probed before the route, NUI asked only when the route reaches it.</summary>
    private readonly struct PressUnder(bool gui, bool ours) : IPointerUnder
    {
        public bool Nui => NuiHovered();
        public bool Gui => gui;
        public bool MenuOurs => ours;
    }

    /// <summary>Every probe asked at SDL's pointer when the route reaches it, the stock GUI through <paramref name="mask"/>.</summary>
    private readonly struct AtPointer(int mask) : IPointerUnder
    {
        public bool Nui => NuiHovered();
        public bool Gui => VanillaGuiAt(mask) != IntPtr.Zero;
        public bool MenuOurs => MenuWindowUnderPointer();
    }

    /// <summary>Where a press or a wheel notch ended: taken on CX's side, left to the engine, or claimed by no one.</summary>
    internal enum PointerOutcome { Taken, Engine, Unclaimed }

    /// <summary>The press decision the pump makes: CX windows ahead of the GUI yield first, then NUI or a stock GUI object
    /// beneath, then CX's windows. A press left to the engine blurs CX's focus, since it is a click elsewhere.</summary>
    internal static PointerOutcome RoutePress<T>(byte btn, int mx, int my, in T under) where T : struct, IPointerUnder
    {
        bool cxOver = UiHost.OverGuiAt(mx, my);
        if (UiHost.DispatchMouseButton(true, btn, mx, my, captureOnly: true)) return PointerOutcome.Taken;
        if (under.Nui && btn == SdlButtonLeft) { CX.Services.Nui.HeldImageService.OnPress(); CX.Services.NuiItems.ItemDragService.OnPress(mx, my); CX.Services.Nui.NuiModelView.OnPress(); }
        if (under.Nui || (under.Gui && !under.MenuOurs && !cxOver)) { UiHost.Blur(); return PointerOutcome.Engine; }
        if (under.Gui && !under.MenuOurs)
        {
            if (UiHost.OfferOverGui(true, btn, mx, my)) return PointerOutcome.Taken;
            UiHost.Blur();
            return PointerOutcome.Engine;
        }
        if (!UiHost.HoverToFocus) UiHost.FocusAt(mx, my);
        return UiHost.DispatchMouseButton(true, btn, mx, my) ? PointerOutcome.Taken : PointerOutcome.Unclaimed;
    }

    /// <summary>The wheel decision the pump makes at SDL's pointer: CX windows ahead of the GUI yield, a NUI model view,
    /// NUI, a CX window drawn over a stock GUI object then that object, then CX's windows.</summary>
    internal static PointerOutcome RouteWheel<T>(int dy, float x, float y, in T under) where T : struct, IPointerUnder
    {
        if (UiHost.DispatchMouseWheel(dy, captureOnly: true, x, y)) return PointerOutcome.Taken;
        if (under.Nui) return CX.Services.Nui.NuiModelView.OnWheel(dy) ? PointerOutcome.Taken : PointerOutcome.Engine;
        if (under.Gui && !under.MenuOurs) return UiHost.OfferWheelOverGui(dy, x, y) ? PointerOutcome.Taken : PointerOutcome.Engine;
        return UiHost.DispatchMouseWheel(dy) ? PointerOutcome.Taken : PointerOutcome.Unclaimed;
    }

    /// <summary>The pointer moved with hover-to-focus on, over what <paramref name="under"/> finds there.</summary>
    internal static void HoverMoved<T>(int mx, int my, in T under) where T : struct, IPointerUnder => UiHost.HoverFocusAt(mx, my, under.Nui);

    // ---- focus edges ----------------------------------------------------------------------------
    // self is CClientExoApp* -- cache it so the player resolver can walk to the live in-game GUI.
    [UnmanagedCallersOnly] private static void OnGain(IntPtr self) { _focused = true;  ClientApi.LiveExoApp = self; if (_gainOrig != null) _gainOrig(self); }
    [UnmanagedCallersOnly] private static void OnLost(IntPtr self) { _focused = false; ClientApi.LiveExoApp = self; _keysDown.Clear(); EngineModifiers.OnFocusLost(); if (_lostOrig != null) _lostOrig(self); }

    // ---- cursor fold (was CursorService) --------------------------------------------------------
    private static bool _forceDefault, _prevOverUi, _cursorFoldActive;

    [UnmanagedCallersOnly]
    private static void OnUpdateCursor(IntPtr @this, int param1)
    {
        if (!_cursorFoldActive)   // forcing half absent -> forward untouched, do no hit-test work
        {
            if (_origUpdateCursor != null) _origUpdateCursor(@this, param1);
            return;
        }
        int mx = 0, my = 0;
        if (EngineFn.SdlGetMouseState != null) EngineFn.SdlGetMouseState(&mx, &my);
        bool overUi = UiHost.HitTest(mx, my) != null;   // any window's UI under the pointer
        if (overUi != _prevOverUi)
        {
            _prevOverUi = overUi;
            _log?.Info($"[cursor] overUi {!overUi}->{overUi} at ({mx},{my})");
        }
        if (overUi && param1 == 0) param1 = 1;
        _forceDefault = overUi;
        if (_origUpdateCursor != null) _origUpdateCursor(@this, param1);
    }

    // ponytail: over any UI forces the walk cursor (id 3); distinct grip/link cursors
    // need the real engine cursor ids (Ghidra the SetMouseCursor callers) -- add when a report asks for them.
    [UnmanagedCallersOnly]
    private static void OnSetMouseCursor(IntPtr @this, int cursorId, int hotspot, int p3, int p4, int p5)
    {
        if (_origSetCursor == null) return;
        int held = CX.Services.Nui.HeldImageService.HoldsCursor ? CX.Services.Nui.HeldImageService.HeldCursor : NoCursor;
        int pick = CursorFor(cursorId, _forceDefault, CX.Services.Camera.TargetFire.Live() != IntPtr.Zero, held);
        if (pick != cursorId) _origSetCursor(@this, pick, 0, 1, 0, p5);
        else _origSetCursor(@this, cursorId, hotspot, p3, p4, p5);
    }

    /// <summary>No held image holds the cursor.</summary>
    internal const int NoCursor = -1;

    /// <summary>The cursor the fold sets for the engine's <paramref name="id"/>: a held image's (<paramref name="held"/>,
    /// <see cref="NoCursor"/> for none), the walk pointer over CX UI, else the engine's own. A live target mode keeps its
    /// own cursor over CX UI, as it does over a stock panel.</summary>
    internal static int CursorFor(int id, bool overUi, bool targetMode, int held)
        => held != NoCursor ? held : overUi && !targetMode ? UiCursorId : id;

    // ---- environmental probes -------------------------------------------------------------------
    /// <summary>True while the pointer is over a NUI window. Those draw ON TOP of our below-NUI windows, so they take the press
    /// and the wheel; without this a NUI window dragged over the chatbox would look on top and still lose every click
    /// to it. Only the acquisition edges consult it -- motion and button-up stay unconditional, so a drag started on
    /// our window still finishes across a NUI one. Nuklear's hover answer, or its window list where that call is not exported.</summary>
    private static bool NuiHovered()
    {
        if (_nuklearGlobal == IntPtr.Zero) return false;
        int mx = 0, my = 0;
        if (_nkAnyHovered == null)
        {
            if (EngineFn.SdlGetMouseState == null) return false;
            EngineFn.SdlGetMouseState(&mx, &my);
        }
        return NuiOver(*(IntPtr*)_nuklearGlobal, _nkAnyHovered, mx, my);
    }

    /// <summary>Whether NUI is under the pointer in context <paramref name="ctx"/>: nuklear's own hover answer, or, where
    /// that call is not exported (<paramref name="hovered"/> null), its window list at SDL's pointer.</summary>
    internal static bool NuiOver(IntPtr ctx, NkWindowIsAnyHoveredFn hovered, int mx, int my)
    {
        if (hovered == null) return NuiCoversIn(ctx, mx, my);
        return ctx != IntPtr.Zero && hovered(ctx) != 0;
    }

    /// <summary>A GUI object's <c>GetGuiObjType</c> tag as its four letters (<c>'Stor'</c>, <c>'InvB'</c>), for the diagnostic line.</summary>
    private static string GuiTag(IntPtr gui)
    {
        if (gui == IntPtr.Zero) return "-";
        int t = new CGuiObject(gui).GetGuiObjType();
        return new string(new[] { (char)((t >> 24) & 0xff), (char)((t >> 16) & 0xff), (char)((t >> 8) & 0xff), (char)(t & 0xff) });
    }

    /// <summary>The button SDL reports a left press as: the one a press over NUI hands NUI's own press handlers.</summary>
    internal const byte SdlButtonLeft = 1;  // not-an-offset: SDL_BUTTON_LEFT
    private const uint SdlEscape = 0x1B;   // not-an-offset: SDL key code
    /// <summary>Interactivity masks <c>CGuiMan::HandleLMouseDown</c> / <c>HandleMouseWheel</c> pass to the hit check.</summary>
    private const int GuiPressMask = 1, GuiWheelMask = 8;

    /// <summary>Would the ENGINE's GUI take a press right now -- a NUI window under the pointer or a vanilla GUI
    /// object at its tracked position? The engine gets first refusal on a right-drag.</summary>
    internal static bool EngineGuiWantsPress() => NuiHovered() || VanillaGuiAt(GuiPressMask) != IntPtr.Zero;

    /// <summary>The exemption from the engine-GUI yield. At the main menu the viewport-filling
    /// <c>CMainMenuBackgroundPanel</c> accepts every interactivity bit, so <see cref="VanillaGuiAt"/> is non-null
    /// under EVERY press and the yield would hand the gear's and the panel's presses to the engine. Over one of our
    /// windows the press is ours, elsewhere the engine's buttons keep winning; the Options panel needs it the same way.</summary>
    private static bool MenuWindowAt(int x, int y) => GearSurface && UiHost.HitTest(x, y) != null;

    /// <summary>The two surfaces the gear and the settings panel stand on: the main menu and the in-game Options panel.</summary>
    private static bool GearSurface => GameGate.AtMainMenu || GameGate.OptionsOpen;

    /// <summary>SDL's pointer, for the wheel event that has none.</summary>
    private static void Pointer(out float x, out float y)
    {
        int ix = 0, iy = 0;
        if (EngineFn.SdlGetMouseState != null) EngineFn.SdlGetMouseState(&ix, &iy);
        x = ix; y = iy;
    }

    /// <summary>The wheel event carries no position: the same exemption at SDL's pointer.</summary>
    private static bool MenuWindowUnderPointer()
    {
        if (!GearSurface || EngineFn.SdlGetMouseState == null) return false;
        int mx = 0, my = 0;
        EngineFn.SdlGetMouseState(&mx, &my);
        return UiHost.HitTest(mx, my) != null;
    }

    /// <summary>Map an SDL window-pixel pointer (<paramref name="mx"/>, <paramref name="my"/>) into <c>CGuiMan</c>'s
    /// bottom-up pixel space, clamped to <c>[0, vp-1]</c> as <c>HandleInputEvent</c> clamps it.</summary>
    internal static (int X, int Y) GuiPointer(int mx, int my, int vpW, int vpH)
        => (Math.Clamp(mx, 0, vpW - 1), Math.Clamp(vpH - my, 0, vpH - 1));

    /// <summary>Push a swallowed <c>SDL_MOUSEMOTION</c> straight into <c>CGuiMan::HandleMouseMove</c> so NWN's
    /// software cursor keeps moving and <see cref="VanillaGuiAt"/> reads the live position.</summary>
    private static void SyncGuiPointer(int mx, int my)
    {
        if (_guiManGlobal == IntPtr.Zero || EngineFn.GuiManHandleMouseMove == null) return;
        var man = new CGuiMan(*(IntPtr*)_guiManGlobal);
        if (man.IsNull || man.VpWidth <= 0 || man.VpHeight <= 0) return;
        (int gx, int gy) = GuiPointer(mx, my, man.VpWidth, man.VpHeight);
        EngineFn.GuiManHandleMouseMove(man.Ptr, gx, gy);
    }

    /// <summary>The vanilla GUI object under the engine's tracked pointer, or null. Exactly the call the engine's own
    /// press/wheel handler is about to make, so "would the engine find something" is answered by the engine.</summary>
    private static IntPtr VanillaGuiAt(int mask)
    {
        if (_guiManGlobal == IntPtr.Zero || EngineFn.GuiObjectHitCheck == null) return IntPtr.Zero;
        var man = new CGuiMan(*(IntPtr*)_guiManGlobal);
        if (man.IsNull) return IntPtr.Zero;
        return man.GuiObjectHitCheck(man.MouseX, man.MouseY, 0, mask);
    }

    /// <summary>True while the app has window focus (the engine's focus-gain/lost edges).</summary>
    internal static bool AppFocused => _focused;

    /// <summary>True when a shown NUI window covers the point (SDL window pixels) -- it draws over our below-NUI
    /// windows there. The context is anchored on both OSes; the window-list offsets are read off the Linux build.</summary>
    internal static bool NuiCovers(float x, float y)
        => _nuklearGlobal != IntPtr.Zero && NuiCoversIn(*(IntPtr*)_nuklearGlobal, x, y);

    /// <summary><see cref="NuiCovers(float, float)"/> over the window list of context <paramref name="ctx"/>.</summary>
    internal static bool NuiCoversIn(IntPtr ctx, float x, float y)
    {
        if (ctx == IntPtr.Zero) return false;
        IntPtr begin = new NkContext(ctx).WindowBegin;
        var walk = new EscNui.RingGuard(begin);
        for (var w = new NkWindow(begin); !w.IsNull; w = new NkWindow(w.Next))
        {
            if ((w.Flags & (NkWinHiddenClosed | NkWinMinimized)) == 0)
            {
                Span<float> b = w.Bounds;
                if (x >= b[0] && x < b[0] + b[2] && y >= b[1] && y < b[1] + b[3]) return true;
            }
            if (walk.Rings(w.Next)) return false;
        }
        return false;
    }

    private static bool NuiEditFocused()
    {
        if (_nuklearGlobal == IntPtr.Zero) return false;
        IntPtr ctx = *(IntPtr*)_nuklearGlobal;
        if (ctx == IntPtr.Zero) return false;
        var win = new NkWindow(new NkContext(ctx).Active);
        return !win.IsNull && win.EditActive != 0;
    }

    private static bool KeyboardModeActive()
    {
        IntPtr inst = ExoInput();
        return inst != IntPtr.Zero && EngineFn.GetKeyboardMode != null && EngineFn.GetKeyboardMode(inst) != 0;
    }

    /// <summary>The engine's <c>CExoInput</c>, or Zero before it exists (it is null early in-game).</summary>
    internal static IntPtr ExoInput() => _exoInputGlobal != IntPtr.Zero ? *(IntPtr*)_exoInputGlobal : IntPtr.Zero;

    private static bool NativeDialogOpen()
    {
        if (_appMgr == IntPtr.Zero) return false;
        IntPtr mgr = *(IntPtr*)_appMgr;                if (mgr == IntPtr.Zero) return false;
        IntPtr app = *(IntPtr*)mgr;                    if (app == IntPtr.Zero) return false;
        CClientExoAppInternal intern = new CClientExoApp(app).Internal; if (intern.IsNull) return false;
        CGuiInGame gui = intern.InGameGui;
        return !gui.IsNull && gui.Dialog != IntPtr.Zero;
    }
}
