using System;
using CX.Framework;
using CX.Services.Chat;
using CX.Services.Chat.Core;
using CX.Services.Nui;

namespace CX.Ui;

/// <summary>What keeps a key or a wheel notch from the CX window it is not for: the topmost Esc target, a typing owner,
/// a NUI edit box, a window that does not capture the pointer. Oracle: counted offers and hand-built nuklear flags.</summary>
internal static class UiInputGuardsSelfCheck
{
    /// <summary>The SDL keycodes the checks press.</summary>
    private const uint Esc = 0x1B, KeyA = 0x61;   // not-an-offset: SDL key codes

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "UiInput.Guards.SelfCheck");

        // Given two CX windows Esc would close, a closable NUI window drawn over only the upper one
        // When the player presses Esc
        // Then that NUI window closes
        UiHost.Alone(() =>
        {
            using var nk = new NuiScratch();
            _ = new Window(0, 0, 100, 100) { EscArea = () => (0f, 0f, 100f, 100f) };
            _ = new Window(500, 500, 100, 100) { EscArea = () => (500f, 500f, 100f, 100f) };
            IntPtr ctx = EscOrderApprovedExamples.NuiContext(nk);
            IntPtr nui = EscOrderApprovedExamples.NuiWindow(nk, ctx, EscOrderApprovedExamples.Json + "quest",
                EscOrderApprovedExamples.Closable, 480f, 480f, 200f, 200f);
            bool taken = EscOrderApprovedExamples.Press(ctx);
            check.Expect(taken && EscOrderApprovedExamples.Closed(nui),
                $"Esc closes the NUI window over the topmost CX window: taken={taken} flags 0x{EscOrderApprovedExamples.Flags(nui):x}");
        });

        // Given a CX window typing, and a closable NUI window drawn over a CX window Esc would close
        // When the player presses Esc
        // Then the typing window gets the key and the NUI window stays open
        UiHost.Alone(() =>
        {
            using var nk = new NuiScratch();
            int typed = 0;
            _ = new Window(0, 0, 100, 100) { EscArea = () => (0f, 0f, 100f, 100f) };
            _ = new Window(300, 300, 50, 50) { WantsKeyboard = true, OnKey = (k, m) => { typed++; return true; } };
            IntPtr ctx = EscOrderApprovedExamples.NuiContext(nk);
            IntPtr nui = EscOrderApprovedExamples.NuiWindow(nk, ctx, EscOrderApprovedExamples.Json + "quest",
                EscOrderApprovedExamples.Closable, 0f, 0f, 200f, 200f);
            bool taken = EscOrderApprovedExamples.Press(ctx);
            check.Expect(taken && typed == 1 && EscOrderApprovedExamples.Flags(nui) == EscOrderApprovedExamples.Closable,
                $"a typing window keeps Esc from NUI: taken={taken} typed={typed} flags 0x{EscOrderApprovedExamples.Flags(nui):x}");
        });

        // Given a NUI edit box holding the keyboard, and a CX window that takes every key
        // When the player presses a key
        // Then the key goes to the engine and the CX window never sees it
        UiHost.Alone(() =>
        {
            int seen = 0;
            _ = new Window(0, 0, 100, 100) { OnKey = (k, m) => { seen++; return true; } };
            bool taken = UiInputService.RouteKeyDown(KeyA, 0, true, new UiInputService.EscUnder(false, false, IntPtr.Zero));
            check.Expect(!taken && seen == 0, $"a NUI edit box keeps its key from CX: taken={taken} seen={seen}");
        });

        // Given a CX window over the game's panels that does not capture the pointer, and one that does
        // When the wheel turns over each
        // Then only the capturing one is offered the notch
        UiHost.Alone(() =>
        {
            int plain = 0, capturing = 0;
            _ = new Window(0, 0, 100, 100) { OnMouseWheel = dy => { plain++; return true; } };
            _ = new Window(200, 0, 100, 100) { CapturesPointer = true, OnMouseWheel = dy => { capturing++; return true; } };
            bool overPlain = UiHost.OfferWheelOverGui(1, 10f, 10f);
            bool overCapturing = UiHost.OfferWheelOverGui(1, 210f, 10f);
            check.Expect(!overPlain && plain == 0 && overCapturing && capturing == 1,
                $"the wheel over the game's panels goes only to a capturing CX window: plain {overPlain}/{plain}, capturing {overCapturing}/{capturing}");
        });

        // Given the engine owns keyboard mode (voice menu, debug console, vanilla text field) while a CX window takes Esc
        // When the player presses Esc
        // Then both the pump and key-down steps leave Esc to the engine and the CX window stays open
        UiHost.Alone(() =>
        {
            int closed = 0;
            _ = new Window(0, 0, 100, 100) { OnKey = (k, _) => { if (k == Esc) { closed++; return true; } return false; } };
            var under = new UiInputService.EscUnder(false, false, IntPtr.Zero, EngineKeyboard: true);
            bool pump = UiInputService.PumpKeyDown(Esc, 0, under);
            bool route = UiInputService.RouteKeyDown(Esc, 0, false, under);
            check.Expect(!pump && !route && closed == 0,
                $"engine keyboard mode keeps Esc from CX windows: pump={pump} route={route} closed={closed}");
        });

        // Given a NUI edit box holding the keyboard and a modal (SuppressChords) CX window
        // When the player presses a key at the pump
        // Then the pump leaves the key to the engine and the modal window never sees it
        UiHost.Alone(() =>
        {
            int seen = 0;
            _ = new Window(0, 0, 100, 100) { SuppressChords = true, OnKey = (k, _) => { seen++; return true; } };
            var under = new UiInputService.EscUnder(false, false, IntPtr.Zero, NuiEdit: true);
            bool pump = UiInputService.PumpKeyDown(KeyA, 0, under);
            check.Expect(!pump && seen == 0,
                $"a NUI edit box keeps keys from modal windows at the pump: pump={pump} seen={seen}");
        });

        // Given SDL window coordinates and a 1920x1080 viewport
        // When mapped for CGuiMan::HandleMouseMove
        // Then Y flips bottom-up and both axes clamp to [0, vp - 1]
        {
            var mid = UiInputService.GuiPointer(640, 200, 1920, 1080);
            var tl = UiInputService.GuiPointer(-5, 0, 1920, 1080);
            var br = UiInputService.GuiPointer(2000, 1100, 1920, 1080);
            check.Expect(mid == (640, 880) && tl == (0, 1079) && br == (1919, 0),
                $"GuiPointer flips Y and clamps to [0, vp-1]: mid={mid} tl={tl} br={br}");
        }

        // Given a below-NUI chat window's gear panel open under an AboveNui CX window
        // When the player presses Esc twice
        // Then the AboveNui window takes the first Esc and the below-NUI gear panel takes the second
        {
            bool inGame = GameGate.InGame, typing = ChatService.IsTyping;
            ChatWindow win = ChatExamplesKit.Window(100, 100);
            ChatLayout? was = ChatService.UseLayout(new ChatLayout(win));
            try
            {
                GameGate.InGame = true;
                ChatService.IsTyping = false;
                UiHost.Alone(() =>
                {
                    int aboveHits = 0;
                    bool aboveOpen = true;
                    _ = new Window(0, 0, 100, 100)
                    {
                        Layer = UiLayer.AboveNui,
                        OnKey = (k, _) => { if (k == Esc && aboveOpen) { aboveOpen = false; aboveHits++; return true; } return false; },
                    };
                    _ = ChatService.NewSurfaces();
                    bool gear = UiHost.DispatchMouseButton(true, 1, (int)(win.X + win.W - 2), (int)(win.Y + 2));
                    bool first = EscOrderApprovedExamples.Press();
                    bool second = EscOrderApprovedExamples.Press();
                    bool third = EscOrderApprovedExamples.Press();
                    check.Expect(gear && first && aboveHits == 1 && second && !third,
                        $"Esc respects the chat gear panel's band: gear={gear} aboveHits={aboveHits} presses={first}/{second}/{third}");
                });
            }
            finally { GameGate.InGame = inGame; ChatService.IsTyping = typing; ChatService.UseLayout(was); }
        }

        // Given a below-NUI chat window's gear panel open with a closable server NUI window over it
        // When the player presses Esc twice
        // Then the NUI window closes first and the gear panel closes second
        {
            bool inGame = GameGate.InGame, typing = ChatService.IsTyping;
            ChatWindow win = ChatExamplesKit.Window(100, 100);
            ChatLayout? was = ChatService.UseLayout(new ChatLayout(win));
            try
            {
                GameGate.InGame = true;
                ChatService.IsTyping = false;
                using var nk = new NuiScratch();
                UiHost.Alone(() =>
                {
                    _ = ChatService.NewSurfaces();
                    bool gear = UiHost.DispatchMouseButton(true, 1, (int)(win.X + win.W - 2), (int)(win.Y + 2));
                    IntPtr ctx = EscOrderApprovedExamples.NuiContext(nk);
                    IntPtr over = EscOrderApprovedExamples.NuiWindow(nk, ctx, EscOrderApprovedExamples.Json + "over",
                        EscOrderApprovedExamples.Closable, 0f, 0f, 1920f, 1080f);
                    bool first = EscOrderApprovedExamples.Press(ctx);
                    bool nuiClosed = EscOrderApprovedExamples.Closed(over);
                    bool second = EscOrderApprovedExamples.Press(ctx);
                    bool third = EscOrderApprovedExamples.Press(ctx);
                    check.Expect(gear && first && nuiClosed && second && !third,
                        $"Esc closes a server NUI window over the below-NUI chat gear panel first: gear={gear} nuiClosed={nuiClosed} presses={first}/{second}/{third}");
                });
            }
            finally { GameGate.InGame = inGame; ChatService.IsTyping = typing; ChatService.UseLayout(was); }
        }

        // Given a below-NUI CX window (like CX inventory) overlapped by a NUI window
        // When the pointer moves or releases over the NUI window with no CX capture
        // Then both reach the engine and the below-NUI CX window never sees them
        UiHost.Alone(() =>
        {
            int motion = 0, release = 0;
            _ = new Window(100, 100, 200, 200)
            {
                CapturesPointer = true,
                OnMouseMotion = (_, _) => { motion++; return true; },
                OnMouseButton = (down, _, _, _) => { if (!down) release++; return true; },
            };
            var overNui = new UiInputService.PointerUnder(Nui: true, Gui: false, MenuOurs: false);
            var m = UiInputService.RouteMotion(200, 200, overNui);
            var r = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 200, 200, overNui);
            check.Expect(m == UiInputService.PointerOutcome.Engine && r == UiInputService.PointerOutcome.Engine && motion == 0 && release == 0,
                $"below-NUI CX window yields motion and release over NUI: motion={m}/{motion} release={r}/{release}");
        });

        // Given a NUI drag started on a NUI window and dragged across a below-NUI CX window (including a fast frame where cursor outruns NUI)
        // When the pointer moves and releases over the CX window
        // Then motion and release stay with the engine until released, after which uncovered hover returns to the CX window
        UiHost.Alone(() =>
        {
            int motion = 0, release = 0;
            _ = new Window(100, 100, 200, 200)
            {
                CapturesPointer = true,
                OnMouseMotion = (_, _) => { motion++; return true; },
                OnMouseButton = (down, _, _, _) => { if (!down) release++; return true; },
            };
            var overNui = new UiInputService.PointerUnder(Nui: true, Gui: false, MenuOurs: false);
            var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
            var press = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 150, 150, overNui);
            var moveOver = UiInputService.RouteMotion(180, 180, overNui);
            var moveFast = UiInputService.RouteMotion(220, 220, bare);
            var rel = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 220, 220, bare);
            var after = UiInputService.RouteMotion(220, 220, bare);
            check.Expect(press == UiInputService.PointerOutcome.Engine
                && moveOver == UiInputService.PointerOutcome.Engine
                && moveFast == UiInputService.PointerOutcome.Engine
                && rel == UiInputService.PointerOutcome.Engine
                && motion == 1 && release == 0
                && after == UiInputService.PointerOutcome.Taken,
                $"NUI drag stays with engine over CX window even on fast drag: press={press} over={moveOver} fast={moveFast} rel={rel} after={after} counts={motion}/{release}");
        });

        // Given an AboveNui CX window overlapping a NUI window
        // When the pointer moves or releases over the overlap
        // Then the AboveNui CX window takes both
        UiHost.Alone(() =>
        {
            int motion = 0, release = 0;
            _ = new Window(100, 100, 200, 200)
            {
                Layer = UiLayer.AboveNui,
                CapturesPointer = true,
                OnMouseMotion = (_, _) => { motion++; return true; },
                OnMouseButton = (down, _, _, _) => { if (!down) release++; return true; },
            };
            var overNui = new UiInputService.PointerUnder(Nui: true, Gui: false, MenuOurs: false);
            var m = UiInputService.RouteMotion(200, 200, overNui);
            var r = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 200, 200, overNui);
            check.Expect(m == UiInputService.PointerOutcome.Taken && r == UiInputService.PointerOutcome.Taken && motion == 1 && release == 1,
                $"AboveNui CX window takes motion and release over NUI: motion={m}/{motion} release={r}/{release}");
        });

        // Given a below-NUI CX window holding an active pointer grab (e.g. dragging its titlebar or an item)
        // When the drag passes over a NUI window and releases there
        // Then motion and release continue routing to the grabbing CX window, and hovering NUI afterwards yields to the engine
        UiHost.Alone(() =>
        {
            int motion = 0, release = 0;
            _ = new Window(100, 100, 200, 200)
            {
                CapturesPointer = true,
                OnMouseMotion = (_, _) => { motion++; return true; },
                OnMouseButton = (down, _, _, _) => { if (!down) release++; return true; },
            };
            var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
            var overNui = new UiInputService.PointerUnder(Nui: true, Gui: false, MenuOurs: false);
            var press = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 120, 120, bare);
            var dragOverNui = UiInputService.RouteMotion(250, 250, overNui);
            var relOverNui = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 250, 250, overNui);
            var hoverAfter = UiInputService.RouteMotion(250, 250, overNui);
            check.Expect(press == UiInputService.PointerOutcome.Taken
                && dragOverNui == UiInputService.PointerOutcome.Taken
                && relOverNui == UiInputService.PointerOutcome.Taken
                && hoverAfter == UiInputService.PointerOutcome.Engine
                && motion == 1 && release == 1,
                $"active CX pointer grab keeps motion and release across NUI: press={press} drag={dragOverNui} rel={relOverNui} after={hoverAfter} counts={motion}/{release}");
        });

        // Given an active NUI drag or CX pointer grab when SDL_WINDOWEVENT_FOCUS_LOST (or MINIMIZED / HIDDEN) fires (e.g. Alt-Tab on Windows)
        // When the window event is delivered
        // Then both NuiHeldMask and pointer grabs are cleared, while benign window events leave them intact
        UiHost.Alone(() =>
        {
            int motion = 0;
            _ = new Window(100, 100, 200, 200)
            {
                CapturesPointer = true,
                OnMouseMotion = (_, _) => { motion++; return true; },
                OnMouseButton = (_, _, _, _) => true,
            };
            var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
            var overNui = new UiInputService.PointerUnder(Nui: true, Gui: false, MenuOurs: false);

            // NUI drag cleared by FOCUS_LOST
            _ = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 150, 150, overNui);
            UiInputService.OnWindowEvent(3); // SDL_WINDOWEVENT_EXPOSED: must not clear
            var stillHeld = UiInputService.RouteMotion(150, 150, bare);
            UiInputService.OnWindowEvent(UiInputService.SdlWindowFocusLost);
            var afterFocusLost = UiInputService.RouteMotion(150, 150, bare);
            check.Expect(stillHeld == UiInputService.PointerOutcome.Engine
                && afterFocusLost == UiInputService.PointerOutcome.Taken
                && motion == 1,
                $"SDL_WINDOWEVENT_FOCUS_LOST clears NuiHeldMask: stillHeld={stillHeld} after={afterFocusLost} motion={motion}");

            // CX pointer grab cleared by FOCUS_LOST, MINIMIZED and HIDDEN
            foreach (byte ev in new[] { UiInputService.SdlWindowFocusLost, UiInputService.SdlWindowMinimized, UiInputService.SdlWindowHidden })
            {
                _ = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 150, 150, bare);
                bool grabbedBefore = UiHost.HasPointerGrab;
                UiInputService.OnWindowEvent(ev);
                bool grabbedAfter = UiHost.HasPointerGrab;
                var overAfter = UiInputService.RouteMotion(150, 150, overNui);
                check.Expect(grabbedBefore && !grabbedAfter && overAfter == UiInputService.PointerOutcome.Engine,
                    $"SDL window event {ev} clears pointer grabs: before={grabbedBefore} after={grabbedAfter} overAfter={overAfter}");
            }
        });

        // Given a BelowNui CX window holding a pointer grab and an overlapping AboveNui CX window that consumes hover motion and buttons
        // When the drag passes under the AboveNui window and releases there
        // Then both motion and release route directly to the grabbing BelowNui window, and hover afterwards returns to AboveNui
        UiHost.Alone(() =>
        {
            int belowMotion = 0, belowRelease = 0, aboveMotion = 0, aboveRelease = 0;
            _ = new Window(100, 100, 200, 200)
            {
                Layer = UiLayer.BelowNui,
                CapturesPointer = true,
                OnMouseMotion = (_, _) => { belowMotion++; return true; },
                OnMouseButton = (down, _, _, _) => { if (!down) belowRelease++; return true; },
            };
            _ = new Window(200, 100, 200, 200)
            {
                Layer = UiLayer.AboveNui,
                CapturesPointer = true,
                OnMouseMotion = (_, _) => { aboveMotion++; return true; },
                OnMouseButton = (down, _, x, y) =>
                {
                    if (x < 200) return false;
                    if (!down) aboveRelease++;
                    return true;
                },
            };
            var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
            var press = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 120, 150, bare);
            var dragUnderAbove = UiInputService.RouteMotion(250, 150, bare);
            var relUnderAbove = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 250, 150, bare);
            var hoverAfter = UiInputService.RouteMotion(250, 150, bare);
            check.Expect(press == UiInputService.PointerOutcome.Taken
                && dragUnderAbove == UiInputService.PointerOutcome.Taken
                && relUnderAbove == UiInputService.PointerOutcome.Taken
                && hoverAfter == UiInputService.PointerOutcome.Taken
                && belowMotion == 1 && belowRelease == 1
                && aboveMotion == 1 && aboveRelease == 0,
                $"grabbing BelowNui window receives motion and release under AboveNui: press={press} drag={dragUnderAbove} rel={relUnderAbove} after={hoverAfter} below={belowMotion}/{belowRelease} above={aboveMotion}/{aboveRelease}");
        });

        // Given a BelowNui typing window (WantsKeyboard) with a Popup open above it
        // When the player presses Esc twice at the pump
        // Then the first Esc closes the Popup while keeping typing, and the second Esc exits typing at the pump (swallowed ahead of CExoInput::AddEvent)
        UiHost.Alone(() =>
        {
            bool popupOpen = true, typing = true;
            Window typingWin = new(0, 0, 200, 100)
            {
                WantsKeyboard = true,
                OnKey = (k, _) => { if (k == Esc && typing) { typing = false; return true; } return false; },
            };
            typingWin.OnKey = (k, _) => { if (k == Esc && typing) { typing = false; typingWin.WantsKeyboard = false; return true; } return false; };
            _ = new Window(50, 50, 100, 100)
            {
                Layer = UiLayer.Popup,
                OnEscape = () => { if (!popupOpen) return false; popupOpen = false; return true; },
            };
            var bare = new UiInputService.EscUnder(false, false, IntPtr.Zero);
            bool p1 = UiInputService.PumpKeyDown(Esc, 0, bare);
            bool afterP1 = !popupOpen && typing && typingWin.WantsKeyboard;
            bool p2 = UiInputService.PumpKeyDown(Esc, 0, bare);
            bool afterP2 = !typing && !typingWin.WantsKeyboard;
            bool p3 = UiInputService.PumpKeyDown(Esc, 0, bare);
            check.Expect(p1 && afterP1 && p2 && afterP2 && !p3,
                $"Popup closes before BelowNui keyboard owner and typing Esc swallows at the pump: p={p1}/{p2}/{p3} afterP1={afterP1} afterP2={afterP2}");
        });

        // Given an active engine targeting cursor while a generic closable CX window is open
        // When the player presses Esc with no CX keyboard owner vs with a CX keyboard owner
        // Then targeting takes Esc first when idle, while a typing window still handles Esc first
        UiHost.Alone(() =>
        {
            int closes = 0;
            Window w = new(0, 0, 200, 200) { OnEscape = () => { closes++; return true; } };
            var targeting = new UiInputService.EscUnder(false, false, IntPtr.Zero, Targeting: true);
            bool pumpIdle = UiInputService.PumpKeyDown(Esc, 0, targeting);
            bool routeIdle = UiInputService.RouteKeyDown(Esc, 0, false, targeting);
            w.WantsKeyboard = true;
            bool pumpTyping = UiInputService.PumpKeyDown(Esc, 0, targeting);
            check.Expect(!pumpIdle && !routeIdle && pumpTyping && closes == 1,
                $"targeting yields Esc to engine for idle closable windows, while keyboard owner keeps Esc: idle={pumpIdle}/{routeIdle} typing={pumpTyping} closes={closes}");
        });

        // Given KnobPanel open while its surface is hidden (e.g. GameGate.InGame/AtMainMenu/OptionsOpen all false)
        // When the player presses Esc
        // Then the hidden KnobPanel does not swallow Esc or close behind the scenes
        {
            bool inGame = GameGate.InGame, atMenu = GameGate.AtMainMenu, opts = GameGate.OptionsOpen;
            try
            {
                GameGate.InGame = false; GameGate.AtMainMenu = false; GameGate.OptionsOpen = false;
                UiHost.Alone(() =>
                {
                    var p = new KnobPanel();
                    p.OpenAt(1280f, 720f, 16f, null, null);
                    Window w = KnobPanelService.NewWindow(p);
                    KnobPanelService.Sync(p, w);
                    bool pump = UiInputService.PumpKeyDown(Esc, 0, new UiInputService.EscUnder(false, false, IntPtr.Zero));
                    check.Expect(!pump && p.Open, $"hidden KnobPanel does not swallow Esc: pump={pump} open={p.Open}");
                });
            }
            finally { GameGate.InGame = inGame; GameGate.AtMainMenu = atMenu; GameGate.OptionsOpen = opts; }
        }

        // Given the settings panel open in game but collapsed to its title bar
        // When the player presses a game key (W), a chord (Ctrl+S) or Esc
        // Then none of them is swallowed -- each reaches the game -- and Esc leaves the panel open and collapsed
        {
            bool inGame = GameGate.InGame, atMenu = GameGate.AtMainMenu, opts = GameGate.OptionsOpen;
            try
            {
                GameGate.InGame = true; GameGate.AtMainMenu = false; GameGate.OptionsOpen = false;
                UiHost.Alone(() =>
                {
                    const uint KeyW = 0x77, KeyS = 0x73;   // not-an-offset: SDL key codes
                    const int Ctrl = 0x0040;               // not-an-offset: SDL KMOD_LCTRL
                    var p = new KnobPanel();
                    p.OpenAt(1280f, 720f, 16f, null, null);
                    Window w = KnobPanelService.NewWindow(p);
                    p.ToggleCollapse();
                    KnobPanelService.Sync(p, w);
                    var bare = new UiInputService.EscUnder(false, false, IntPtr.Zero);
                    bool key = UiInputService.PumpKeyDown(KeyW, 0, bare) || UiInputService.RouteKeyDown(KeyW, 0, false, bare);
                    bool chord = UiInputService.PumpKeyDown(KeyS, Ctrl, bare) || UiInputService.RouteKeyDown(KeyS, Ctrl, false, bare);
                    bool esc = UiInputService.PumpKeyDown(Esc, 0, bare) || UiInputService.RouteKeyDown(Esc, 0, false, bare);
                    check.Expect(!key && !chord && !esc && p.Open && p.Collapsed && !w.WantsKeyboard,
                        $"collapsed settings panel lets a key, a chord and Esc through: key={key} chord={chord} esc={esc} open={p.Open} collapsed={p.Collapsed} kb={w.WantsKeyboard}");
                });
            }
            finally { GameGate.InGame = inGame; GameGate.AtMainMenu = atMenu; GameGate.OptionsOpen = opts; }
        }

        // Given the settings panel open and expanded in game, with the peek key bound to Space
        // When the player presses Space, then W while Space is held, then Space again (a key repeat)
        // Then Space starts the peek and lets go of the keyboard, W reaches the game, the repeat is swallowed, and
        // ending the peek gives the panel the keyboard back on the same category with nothing reset
        {
            bool inGame = GameGate.InGame, atMenu = GameGate.AtMainMenu, opts = GameGate.OptionsOpen;
            string peek = UiKnobs.PeekKey.V;
            try
            {
                GameGate.InGame = true; GameGate.AtMainMenu = false; GameGate.OptionsOpen = false;
                UiKnobs.PeekKey.SetTransient("Space");
                UiHost.Alone(() =>
                {
                    const uint Space = 0x20, KeyW = 0x77;   // not-an-offset: SDL key codes
                    var p = new KnobPanel();
                    p.OpenAt(1280f, 720f, 16f, null, null);
                    Window w = KnobPanelService.NewWindow(p);
                    KnobPanelService.Sync(p, w);
                    int cat = p.Category;
                    float x = p.X, y = p.Y;
                    bool owned = w.WantsKeyboard;
                    var bare = new UiInputService.EscUnder(false, false, IntPtr.Zero);
                    // A key the pump lets by reaches the engine's key handler through RouteKeyDown, which is where an
                    // owner or a window's OnKey takes it.
                    bool down = UiInputService.RouteKeyDown(Space, 0, false, bare);
                    bool kbDuring = w.WantsKeyboard, hit = w.HitTestOverride!(p.X + 10f, p.Y + 10f);
                    bool game = UiInputService.PumpKeyDown(KeyW, 0, bare) || UiInputService.RouteKeyDown(KeyW, 0, false, bare);
                    // The repeat is swallowed at the pump itself: a peeking panel neither owns the keyboard nor draws.
                    bool repeat = UiInputService.PumpKeyDown(Space, 0, bare) && UiInputService.RouteKeyDown(Space, 0, false, bare);
                    bool peeking = p.Peeking;
                    p.EndPeek();
                    KnobPanelService.Sync(p, w);
                    bool after = KnobPanelService.PeekEats(Space);
                    check.Expect(owned && down && peeking && !kbDuring && !hit && !game && repeat && !after
                                 && !p.Peeking && w.WantsKeyboard && p.Open && !p.Collapsed && p.Category == cat && p.X == x && p.Y == y,
                        $"hold-to-peek hides the panel and hands keys and pointer to the game: owned={owned} down={down} peeking={peeking} kb={kbDuring} hit={hit} game={game} repeat={repeat} after={after} back={!p.Peeking}/{w.WantsKeyboard}");
                });
            }
            finally
            {
                UiKnobs.PeekKey.SetTransient(peek);
                GameGate.InGame = inGame; GameGate.AtMainMenu = atMenu; GameGate.OptionsOpen = opts;
            }
        }

        // Given a vanilla engine radial menu active (sceneGUI_Overlay, drawn over every CX band)
        // over CX Chat (both BelowNui and AboveNui), a pointer-capturing window, and a Popup window
        // When the player left-clicks, moves, releases, scrolls, or hover-focuses where they overlap
        // Then every pointer event yields to the engine (even when GuiObjectHitCheck is false) and none of the CX windows consume it
        {
            bool inGame = GameGate.InGame, hover = UiHost.HoverToFocus;
            ChatWindow main = ChatExamplesKit.Window(100, 100);
            ChatLayout? was = ChatService.UseLayout(new ChatLayout(main));
            try
            {
                GameGate.InGame = true;
                UiHost.HoverToFocus = true;
                var radial = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false, EngineRadial: true);
                var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);

                // First: CX Chat alone (BelowNui default and AboveNui), reproducing the chat left-click eat bug directly.
                UiHost.Alone(() =>
                {
                    _ = ChatService.NewSurfaces();
                    var leftOverChat = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 200, 200, radial);
                    var relOverChat = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 200, 200, radial);
                    var wheelOverChat = UiInputService.RouteWheel(1, 200, 200, radial);
                    main.AboveNui = true;
                    var leftOverAboveChat = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 200, 200, radial);
                    var relOverAboveChat = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 200, 200, radial);
                    main.AboveNui = false;
                    var normalChatClick = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 200, 200, bare);
                    _ = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 200, 200, bare);
                    check.Expect(leftOverChat == UiInputService.PointerOutcome.Engine
                        && relOverChat == UiInputService.PointerOutcome.Engine
                        && wheelOverChat == UiInputService.PointerOutcome.Engine
                        && leftOverAboveChat == UiInputService.PointerOutcome.Engine
                        && relOverAboveChat == UiInputService.PointerOutcome.Engine
                        && normalChatClick == UiInputService.PointerOutcome.Taken,
                        $"vanilla radial yields clicks and wheel over CX Chat (below & above NUI), while normal chat clicks still work: below={leftOverChat}/{relOverChat}/{wheelOverChat} above={leftOverAboveChat}/{relOverAboveChat} normal={normalChatClick}");
                });

                // Second: AboveNui focusable + modal Popup windows + hover-to-focus + right-click open grab handoff.
                UiHost.Alone(() =>
                {
                    int aboveHits = 0, popupHits = 0, wheelHits = 0, motionHits = 0;
                    Window focusable = new(100, 100, 300, 300)
                    {
                        Focusable = true,
                        Layer = UiLayer.AboveNui,
                        CapturesPointer = true,
                        OnMouseButton = (_, _, _, _) => { aboveHits++; return true; },
                        OnMouseMotion = (_, _) => { motionHits++; return true; },
                        OnMouseWheel = _ => { wheelHits++; return true; },
                    };
                    _ = new Window(100, 100, 300, 300)
                    {
                        Layer = UiLayer.Popup,
                        CapturesPointer = true,
                        SuppressChords = true,
                        OnMouseButton = (_, _, _, _) => { popupHits++; return true; },
                        OnMouseMotion = (_, _) => { motionHits++; return true; },
                        OnMouseWheel = _ => { wheelHits++; return true; },
                    };
                    UiHost.Focus(focusable);
                    var press = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 200, 200, radial);
                    bool blurred = UiHost.Focused == null;
                    UiInputService.HoverMoved(200, 200, radial);
                    bool stayedBlurred = UiHost.Focused == null;
                    var move = UiInputService.RouteMotion(210, 210, radial);
                    var release = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 210, 210, radial);
                    var wheel = UiInputService.RouteWheel(1, 210, 210, radial);
                    check.Expect(press == UiInputService.PointerOutcome.Engine
                        && move == UiInputService.PointerOutcome.Engine
                        && release == UiInputService.PointerOutcome.Engine
                        && wheel == UiInputService.PointerOutcome.Engine
                        && blurred && stayedBlurred
                        && aboveHits == 0 && popupHits == 0 && wheelHits == 0 && motionHits == 0,
                        $"vanilla radial yields press/motion/release/wheel over overlays and suppresses hover-focus: p={press} m={move} r={release} w={wheel} blur={blurred}/{stayedBlurred} hits={aboveHits}/{popupHits}/{wheelHits}/{motionHits}");
                });

                // Third: right-click on a CX window that synchronously opens a vanilla radial must not trap the matching right-release or hover motion.
                UiHost.Alone(() =>
                {
                    const byte Right = 3;
                    int invRelease = 0, motionHits = 0, afterHits = 0;
                    _ = new Window(500, 100, 200, 200)
                    {
                        CapturesPointer = true,
                        OnMouseButton = (down, btn, _, _) =>
                        {
                            if (btn == Right) { if (!down) invRelease++; return true; }
                            if (down) afterHits++;
                            return true;
                        },
                        OnMouseMotion = (_, _) => { motionHits++; return true; },
                    };
                    var openPress = UiInputService.RoutePress(Right, 550, 150, bare);
                    bool grabbedAtOpen = UiHost.HasPointerGrab;
                    var dragMotion = UiInputService.RouteMotion(560, 160, radial);
                    var openRelease = UiInputService.RouteRelease(Right, 560, 160, radial);
                    bool grabCleared = !UiHost.HasPointerGrab;
                    var afterClose = UiInputService.RoutePress(UiInputService.SdlButtonLeft, 550, 150, bare);
                    _ = UiInputService.RouteRelease(UiInputService.SdlButtonLeft, 550, 150, bare);
                    check.Expect(openPress == UiInputService.PointerOutcome.Taken
                        && grabbedAtOpen
                        && dragMotion == UiInputService.PointerOutcome.Engine
                        && openRelease == UiInputService.PointerOutcome.Engine
                        && grabCleared && invRelease == 0 && motionHits == 0
                        && afterClose == UiInputService.PointerOutcome.Taken && afterHits == 1,
                        $"vanilla radial opened from CX right-click yields motion/release and clears grab: open={openPress}/{grabbedAtOpen} drag={dragMotion} rel={openRelease}/{grabCleared} invRel={invRelease} after={afterClose}/{afterHits}");
                });
            }
            finally
            {
                GameGate.InGame = inGame;
                UiHost.HoverToFocus = hover;
                ChatService.UseLayout(was);
            }
        }

        // Given an UnderGui window behind a native engine GUI panel and a BelowNui window drawn over it
        // When pointer motion arrives (idle or during a left-mouse engine drag) or the cursor probe runs
        // Then the UnderGui window is skipped under the native panel while the BelowNui window still gets motion and cursor
        UiHost.Alone(() =>
        {
            int underMotion = 0, belowMotion = 0;
            _ = new Window(0, 0, 100, 100)
            {
                Layer = UiLayer.UnderGui,
                CapturesPointer = true,
                OnMouseMotion = (x, y) => { if (x < 0 || x > 100 || y < 0 || y > 100) return false; underMotion++; return true; },
            };
            _ = new Window(200, 0, 100, 100)
            {
                Layer = UiLayer.BelowNui,
                CapturesPointer = true,
                OnMouseMotion = (x, y) => { if (x < 200 || x > 300 || y < 0 || y > 100) return false; belowMotion++; return true; },
            };
            var overGui = new UiInputService.PointerUnder(Nui: false, Gui: true, MenuOurs: false);
            var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);

            var mUnderIdle = UiInputService.RouteMotion(50, 50, overGui);
            var mBelowIdle = UiInputService.RouteMotion(250, 50, overGui);
            bool curUnderGui = UiInputService.CursorOverUi(50, 50, vanillaGui: true);
            bool curUnderBare = UiInputService.CursorOverUi(50, 50, vanillaGui: false);
            bool curBelowGui = UiInputService.CursorOverUi(250, 50, vanillaGui: true);

            uint prevEngine = UiInputService.SwapEngineHeld(1u << UiInputService.SdlButtonLeft);
            UiInputService.PointerOutcome mUnderDrag, mBelowDrag;
            try
            {
                mUnderDrag = UiInputService.RouteMotion(50, 50, overGui);
                mBelowDrag = UiInputService.RouteMotion(250, 50, overGui);
            }
            finally
            {
                UiInputService.SwapEngineHeld(prevEngine);
            }

            var mUnderBare = UiInputService.RouteMotion(50, 50, bare);
            check.Expect(mUnderIdle == UiInputService.PointerOutcome.Engine
                         && mBelowIdle == UiInputService.PointerOutcome.Taken
                         && mUnderDrag == UiInputService.PointerOutcome.Engine
                         && mBelowDrag == UiInputService.PointerOutcome.Engine
                         && mUnderBare == UiInputService.PointerOutcome.Taken
                         && underMotion == 1 && belowMotion == 2
                         && !curUnderGui && curUnderBare && curBelowGui,
                $"UnderGui yields motion and cursor under native GUI while BelowNui keeps them: idle={mUnderIdle}/{mBelowIdle} drag={mUnderDrag}/{mBelowDrag} bare={mUnderBare} counts={underMotion}/{belowMotion} cur={curUnderGui}/{curUnderBare}/{curBelowGui}");
        });

        if (check.Ok) log.Info("UiInput.Guards.SelfCheck: passed");
    }
}
