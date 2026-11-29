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

        if (check.Ok) log.Info("UiInput.Guards.SelfCheck: passed");
    }
}
