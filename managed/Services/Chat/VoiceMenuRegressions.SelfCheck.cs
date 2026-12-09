using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>The voice command menu's regressions: approved examples QC14, QC27 and QC32, which held before the menu, the
/// dimming and the scroll were built; a panel the engine deactivated while a category stays set; a resize across frames;
/// a click over a stock GUI object; and a click, a wheel notch and a drag let go on the menu over the chat window, with
/// the chatbox's surfaces registered beneath it as the game registers them.</summary>
internal static class VoiceMenuRegressions
{
    private const uint KeyV = 0x76;   // not-an-offset: SDL key code

    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VoiceMenuRegressions.SelfCheck");
        ChatLayout was = ChatService.UseLayout(new ChatLayout(Window(100f, 400f)));
        try
        {
            VoiceMenuKit.Run(check, "QC14", TypedVStaysInLine);
            VoiceMenuKit.Run(check, "deactivated", DeactivatedPanelCloses);
            VoiceMenuKit.Run(check, "resize", ResizeHoldsAcrossFrames);
            VoiceMenuKit.Run(check, "QC27", OwnWindowDimsNothing);
            VoiceMenuKit.Run(check, "QC32", FittingListStill);
            VoiceMenuKit.Run(check, "notches", NotchesInOneFrame);
            VoiceMenuKit.Run(check, "scrolled", ScrolledMenuEdges);
            VoiceMenuKit.Run(check, "overgui", PressOverStockGui);
            VoiceMenuKit.Run(check, "overchat", PressOverChatWindow);
            VoiceMenuKit.Run(check, "wheelchat", WheelOverChatWindow);
            VoiceMenuKit.Run(check, "dragchat", DragOntoChatWindow);
            VoiceMenuKit.Run(check, "unhide-idle", UnHideWhileInactiveNeverLocksKeyboard);
            VoiceMenuKit.Run(check, "unhide-after-close", UnHideAfterCloseNeverLocksKeyboard);
            VoiceMenuKit.Run(check, "unhide-while-open", UnHideWhileOpenRestoresAndStaysClean);
            VoiceMenuKit.Run(check, "close-mid-drag", CloseMidDragCancelsGrab);
        }
        finally { ChatService.UseLayout(was); }
        log.Info(check.Ok ? "VoiceMenuRegressions.SelfCheck: passed" : "VoiceMenuRegressions.SelfCheck: FAILED");
    }

    // Given the player is typing a line in the chat bar
    // When they type v
    // Then a v appears in the line and no voice menu opens
    private static void TypedVStaysInLine(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        var typed = new List<uint>();
        var bar = new Window(0, 0, 10, 10) { WantsKeyboard = true, OnKey = (k, _) => { typed.Add(k); return true; } };
        bool taken = UiInputService.RouteKeyDown(KeyV, 0, false, new UiInputService.EscUnder(false, false, IntPtr.Zero));
        kit.Frames(atlas, 0, 400);
        check.Expect(taken && typed.Count == 1 && typed[0] == KeyV && VoiceMenu.Panel.Alpha == 0f && kit.HiddenPanels.Count == 0,
                     "QC14 the chat bar takes the v and no voice menu opens");
        bar.WantsKeyboard = false;
    }

    // Given the voice menu is open on a category
    // When the engine deactivates its panel without clearing the category (ProcessKey's no-category path, a screen change)
    // Then the menu fades out
    private static void DeactivatedPanelCloses(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        kit.DeactivatePanel();
        kit.Frames(atlas, 416, 800);
        check.Expect(VoiceMenu.Panel.Alpha == 0f, $"a deactivated panel closes the menu (alpha {VoiceMenu.Panel.Alpha})");
    }

    // Given the voice menu is open in its own window at a width saved from an earlier session
    // When the player drags its right edge while frames draw, the pointer past the window's edge
    // Then the window keeps the width under the pointer at every frame, keeps its left edge, and still owns the pointer
    private static void ResizeHoldsAcrossFrames(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.Voice.Parse("1");
        ChatKnobs.VoiceW.Parse("812");
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        VoicePanel p = VoiceMenu.Panel;
        float x0 = p.X;
        int x = (int)(p.X + p.W) - 2, y = (int)(p.Y + p.H / 2f);
        UiHost.DispatchMouseButton(true, UiInputService.SdlButtonLeft, x, y);
        kit.Frame(416, atlas);
        float pressed = p.W;
        UiHost.DispatchMouseMotion(x + 100, y);
        kit.Frame(432, atlas);
        float moved = p.W, movedX = p.X;
        UiHost.DispatchMouseMotion(x + 300, y + 500);
        bool owns = UiHost.HitTest(x + 300, y + 500) != null;
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, x + 300, y + 500);
        kit.Frame(448, atlas);
        check.Expect(pressed == 812f && moved == 912f && movedX == x0 && owns && p.W == 1112f && p.X == x0,
                     $"a resize holds across frames (pressed {pressed}, moved {moved} at {movedX}, owns {owns}, released {p.W} at {p.X}, from {x0})");
    }

    // Given the voice menu is set to its own window
    // When the player presses V
    // Then the chat window is not dimmed
    private static void OwnWindowDimsNothing(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.Voice.Parse("1");
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        VoicePanel p = VoiceMenu.Panel;
        var painted = VoiceMenuApprovedExamples.Painted(atlas);
        bool inside = painted.TrueForAll(x => x.Q.X0 >= p.X && x.Q.Y0 >= p.Y && x.Q.X1 <= p.X + p.W + 6f && x.Q.Y1 <= p.Y + p.H + 6f);
        check.Expect(p.Alpha == 1f && inside && VoiceMenuApprovedExamples.DimAt(painted, out _) < 0,
                     $"QC27 its own window draws nothing outside itself (alpha {p.Alpha}, inside {inside})");
    }

    // Given the whole list fits in the voice menu
    // When the player turns the mouse wheel over it
    // Then nothing in the menu moves
    private static void FittingListStill(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        bool still = true;
        foreach (string mode in new[] { "0", "1" })
        {
            ChatKnobs.Voice.Parse(mode);
            kit.PressV();
            kit.Frames(atlas, 0, 400);
            VoicePanel p = VoiceMenu.Panel;
            var at = (p.X, p.Y, p.W, p.H);
            UiHost.DispatchMouseMotion((int)(p.X + 40f), (int)(p.Y + p.H / 2f));
            string before = string.Join("|", VoiceMenuKit.Rows(atlas)) + Spans(atlas);
            foreach (int dy in new[] { -1, -1, 1, 1, 1 })
            {
                UiHost.DispatchMouseWheel(dy);
                kit.Frame(416, atlas);
                still &= (p.X, p.Y, p.W, p.H) == at && string.Join("|", VoiceMenuKit.Rows(atlas)) + Spans(atlas) == before;
            }
            kit.Close();
            kit.Frames(atlas, 432, 800);
        }
        check.Expect(still, "QC32 a list that fits does not move under the wheel, over the chat window or in its own window");
    }

    // Given the voice menu is scrolled to its last line
    // When the wheel turns down five notches and then up one before the next frame draws
    // Then the menu shows one line above its last
    private static void NotchesInOneFrame(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        const float vpH = 52f;   // the screen holds two lines
        ChatWindow m = ChatService.MainWindow!;
        var was = (m.X, m.Y, m.W, m.H);
        m.X = 0f; m.Y = 0f; m.W = 1900f; m.H = 40f;
        kit.PressV();
        kit.Frames(atlas, 0, 400, vpH: vpH);
        kit.Enter(kit.Social);
        kit.Frame(416, atlas, vpH: vpH);
        VoicePanel p = VoiceMenu.Panel;
        UiHost.DispatchMouseMotion((int)(p.X + 40f), (int)(p.Y + p.H / 2f));
        foreach (int dy in new[] { -1, -1, -1, -1, -1, 1 }) UiHost.DispatchMouseWheel(dy);
        kit.Frame(432, atlas, vpH: vpH);
        var rows = VoiceMenuKit.Rows(atlas);
        (m.X, m.Y, m.W, m.H) = was;
        check.Expect(rows.Count == 2 && rows[0] == "bgoodbyeeveryoneandfarewelltoallofyouhere" && rows[1] == "yyes",
                     $"wheel notches between frames stop at the last line ({string.Join(",", rows)})");
    }

    // Given the voice menu over the chat window is scrolled down a line on a short screen
    // When the pointer rests on it, the player clicks its top edge, turns the wheel away from it, and the screen grows
    // Then the line under the pointer lights, the click picks no hidden line, the wheel away is the game's, and the
    // screen grown by a line shows one more line, still ending at the last
    private static void ScrolledMenuEdges(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        const float vpH = 52f;   // the screen holds two lines
        ChatWindow m = ChatService.MainWindow!;
        var was = (m.X, m.Y, m.W, m.H);
        m.X = 0f; m.Y = 0f; m.W = 1900f; m.H = 40f;
        kit.PressV();
        kit.Frames(atlas, 0, 400, vpH: vpH);
        kit.Enter(kit.Social);
        kit.Frame(416, atlas, vpH: vpH);
        VoicePanel p = VoiceMenu.Panel;
        int x = (int)(p.X + 40f), y = (int)(p.Y + p.H / 2f);
        UiHost.DispatchMouseMotion(x, y);
        int lit0 = p.Hover;
        UiHost.DispatchMouseWheel(-1);
        kit.Frame(432, atlas, vpH: vpH);
        int lit1 = p.Hover;
        UiHost.DispatchMouseButton(true, UiInputService.SdlButtonLeft, x, (int)p.Y + 2);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, x, (int)p.Y + 2);
        int picked = kit.Selected.Count;
        UiHost.DispatchMouseMotion(x, (int)(p.Y + p.H) + 200);
        bool away = UiHost.DispatchMouseWheel(-1);
        UiHost.DispatchMouseMotion(x, y);
        kit.Frame(448, atlas, vpH: vpH);
        var afterAway = VoiceMenuKit.Rows(atlas);
        UiHost.DispatchMouseWheel(-1);
        kit.Frame(464, atlas, vpH: vpH);
        kit.Frame(480, atlas, vpH: vpH + 20f);
        var grown = VoiceMenuKit.Rows(atlas);
        (m.X, m.Y, m.W, m.H) = was;
        check.Expect(lit0 == 1 && lit1 == 2, $"a scrolled menu lights the line under the pointer (before {lit0}, after {lit1})");
        check.Expect(picked == 0, $"a click on a scrolled menu's top edge picks no hidden line (picked {picked})");
        check.Expect(!away && afterAway.Count == 2 && afterAway[0] == "bgoodbyeeveryoneandfarewelltoallofyouhere",
                     $"the wheel away from the menu is the game's (taken {away}, lines {string.Join(",", afterAway)})");
        check.Expect(grown.Count == 3 && grown[0] == "bgoodbyeeveryoneandfarewelltoallofyouhere" && grown[2] == "nno",
                     $"a screen grown by a line shows one line more above the last ({string.Join(",", grown)})");
    }

    // Given the voice menu open over the chat window, with a stock GUI object beneath it
    // When the player clicks one of its lines, and then beside the menu
    // Then the line is spoken, and the click beside the menu is the game's
    private static void PressOverStockGui(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        kit.Enter(kit.Social);
        kit.Frame(416, atlas);
        VoicePanel p = VoiceMenu.Panel;
        var stock = new UiInputService.PointerUnder(Nui: false, Gui: true, MenuOurs: false);
        int x = (int)(p.X + 40f), y = (int)(p.Y + p.H / 2f);
        UiInputService.PointerOutcome on = UiInputService.RoutePress(UiInputService.SdlButtonLeft, x, y, stock);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, x, y);
        int picked = kit.Selected.Count;
        UiInputService.PointerOutcome beside = UiInputService.RoutePress(UiInputService.SdlButtonLeft, x, (int)(p.Y + p.H) + 200, stock);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, x, (int)(p.Y + p.H) + 200);
        check.Expect(on == UiInputService.PointerOutcome.Taken && picked == 1,
                     $"a click on a line over a stock GUI object speaks it (outcome {on}, picked {picked})");
        check.Expect(beside == UiInputService.PointerOutcome.Engine && kit.Selected.Count == 1,
                     $"a click beside the menu over a stock GUI object is the game's (outcome {beside})");
    }

    // Given the voice menu open over the chat window, the chatbox's surfaces registered as the game registers them
    // When the player clicks one of its lines, and then the chat window beside the menu
    // Then the line is spoken, and the click beside the menu is the chat window's
    private static void PressOverChatWindow(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        bool inGame = GameGate.InGame;
        GameGate.InGame = true;
        try
        {
            ChatService.NewSurfaces();
            VoiceMenu.NewWindow();
            kit.PressV();
            kit.Frames(atlas, 0, 400);
            kit.Enter(kit.Social);
            kit.Frame(416, atlas);
            VoicePanel p = VoiceMenu.Panel;
            ChatWindow m = ChatService.MainWindow!;
            var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
            int x = (int)(m.X + m.W / 2f), y = (int)(p.Y + p.H / 2f);
            bool both = p.Hit(x, y) && x >= m.X && x < m.X + m.W && y >= m.Y && y < m.Y + m.H;
            UiInputService.PointerOutcome on = UiInputService.RoutePress(UiInputService.SdlButtonLeft, x, y, bare);
            UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, x, y);
            int picked = kit.Selected.Count;
            int bx = (int)(m.X + 2f), by = (int)(m.Y + 2f);
            bool menuThere = p.Hit(bx, by);
            UiInputService.PointerOutcome beside = UiInputService.RoutePress(UiInputService.SdlButtonLeft, bx, by, bare);
            UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, bx, by);
            check.Expect(both && on == UiInputService.PointerOutcome.Taken && picked == 1,
                         $"a click on a line over the chat window speaks it (on both {both}, outcome {on}, picked {picked})");
            check.Expect(!menuThere && beside == UiInputService.PointerOutcome.Taken && kit.Selected.Count == 1,
                         $"a click on the chat window beside the menu is the chat's (menu there {menuThere}, outcome {beside}, picked {kit.Selected.Count})");
        }
        finally { GameGate.InGame = inGame; }
    }

    // Given the voice menu over the chat window on a short screen, its list longer than it shows, the chatbox's surfaces registered
    // When the wheel turns down a notch over the menu
    // Then the menu scrolls
    private static void WheelOverChatWindow(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        const float vpH = 52f;   // the screen holds two lines
        bool inGame = GameGate.InGame;
        GameGate.InGame = true;
        ChatWindow m = ChatService.MainWindow!;
        var was = (m.X, m.Y, m.W, m.H);
        try
        {
            ChatService.NewSurfaces();
            VoiceMenu.NewWindow();
            m.X = 0f; m.Y = 0f; m.W = 1900f; m.H = 40f;
            kit.PressV();
            kit.Frames(atlas, 0, 400, vpH: vpH);
            kit.Enter(kit.Social);
            kit.Frame(416, atlas, vpH: vpH);
            VoicePanel p = VoiceMenu.Panel;
            UiHost.DispatchMouseMotion((int)(p.X + 40f), (int)(p.Y + p.H / 2f));
            string before = string.Join(",", VoiceMenuKit.Rows(atlas));
            UiHost.DispatchMouseWheel(-1);
            kit.Frame(432, atlas, vpH: vpH);
            string after = string.Join(",", VoiceMenuKit.Rows(atlas));
            check.Expect(after != before, $"a wheel notch over the menu on the chat window scrolls the menu (before {before}, after {after})");
        }
        finally { (m.X, m.Y, m.W, m.H) = was; GameGate.InGame = inGame; }
    }

    // Given the voice menu in its own window away from the chat window, the chatbox's surfaces registered
    // When the player drags it by its title and lets go over the chat window
    // Then the window stays where it was let go
    private static void DragOntoChatWindow(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        bool inGame = GameGate.InGame;
        GameGate.InGame = true;
        try
        {
            ChatService.NewSurfaces();
            VoiceMenu.NewWindow();
            ChatKnobs.Voice.Parse("1");
            ChatKnobs.VoicePlaced.Parse("1");
            ChatKnobs.VoiceX.Parse("900");
            ChatKnobs.VoiceY.Parse("40");
            kit.PressV();
            kit.Frames(atlas, 0, 400);
            VoicePanel p = VoiceMenu.Panel;
            ChatWindow m = ChatService.MainWindow!;
            int x = (int)(p.X + 20f), y = (int)(p.Y + 2f);
            int tx = (int)(m.X + m.W / 2f), ty = (int)(m.Y + m.H / 2f);
            var bare = new UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
            UiInputService.RoutePress(UiInputService.SdlButtonLeft, x, y, bare);
            UiHost.DispatchMouseMotion(tx, ty);
            UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, tx, ty);
            check.Expect(!p.Dragging && ChatKnobs.VoiceX.V != 900f,
                         $"a drag let go over the chat window ends there (dragging {p.Dragging}, placed at {ChatKnobs.VoiceX.V})");
        }
        finally { GameGate.InGame = inGame; }
    }

    // Given the voice menu was never opened
    // When the player opens and closes the game Options menu twice (UnToggleOff -> CQuickChat::UnHide twice)
    // Then the stock panel is never hidden, its hidden bit stays clear, and CQuickChat::UnHide never turns keyboard mode on
    private static void UnHideWhileInactiveNeverLocksKeyboard(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.EngineHide();
        kit.EngineUnHide();
        kit.EngineHide();
        kit.EngineUnHide();
        check.Expect(kit.HiddenPanels.Count == 0 && !kit.Qc.Panel.Hidden && kit.UnHideKeyboardOns == 0,
                     $"UnHide on an inactive menu never poisons the hidden bit or locks keyboard mode (hides {kit.HiddenPanels.Count}, hidden {kit.Qc.Panel.Hidden}, kbOns {kit.UnHideKeyboardOns})");
    }

    // Given the player opened and closed the voice menu once
    // When they then open and close the game Options menu (UnToggleOff -> CQuickChat::UnHide)
    // Then the deactivated panel has no leftover hidden bit and CQuickChat::UnHide never turns keyboard mode on
    private static void UnHideAfterCloseNeverLocksKeyboard(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        kit.Close();
        bool hiddenAfterClose = kit.Qc.Panel.Hidden;
        kit.EngineHide();
        kit.EngineUnHide();
        check.Expect(kit.HiddenPanels.Count == 1 && !hiddenAfterClose && !kit.Qc.Panel.Hidden && kit.UnHideKeyboardOns == 0,
                     $"closing the voice menu leaves no hidden bit for a later Options close (hides {kit.HiddenPanels.Count}, afterClose {hiddenAfterClose}, kbOns {kit.UnHideKeyboardOns})");
    }

    // Given the voice menu is open when a cutscene or HUD toggle hides and restores the interface
    // When ToggleOff and UnToggleOff run and the player then closes the menu and later cycles Options
    // Then UnToggleOff restores keyboard mode once while open, re-hides the stock panel, and leaves no stuck bit after close
    private static void UnHideWhileOpenRestoresAndStaysClean(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.EngineHide();
        kit.EngineUnHide();
        int kbAfterRestore = kit.UnHideKeyboardOns, hidesAfterRestore = kit.HiddenPanels.Count;
        bool hiddenWhileOpen = kit.Qc.Panel.Hidden;
        kit.Close();
        kit.EngineHide();
        kit.EngineUnHide();
        check.Expect(kbAfterRestore == 1 && hidesAfterRestore == 2 && !hiddenWhileOpen && kit.UnHideKeyboardOns == 1 && !kit.Qc.Panel.Hidden,
                     $"an open menu hidden by ToggleOff restores cleanly and never locks after close (restore kb {kbAfterRestore}, hides {hidesAfterRestore}, hidden {hiddenWhileOpen}, final kb {kit.UnHideKeyboardOns})");
    }

    // Given the floating voice menu is being dragged by its title or resized by its edge
    // When the engine closes the menu before the mouse button is released
    // Then Dragging and Resizing clear immediately, Covers drops to false, and mouse-up saves nothing
    private static void CloseMidDragCancelsGrab(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.Voice.Parse("1");
        ChatKnobs.VoicePlaced.Parse("1");
        ChatKnobs.VoiceX.Parse("900");
        ChatKnobs.VoiceY.Parse("40");
        ChatKnobs.VoiceW.Parse("400");
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        VoicePanel p = VoiceMenu.Panel;
        int dx = (int)(p.X + 20f), dy = (int)(p.Y + 2f);
        UiHost.DispatchMouseButton(true, UiInputService.SdlButtonLeft, dx, dy);
        UiHost.DispatchMouseMotion(dx + 120, dy + 80);
        bool wasDragging = p.Dragging;
        kit.Close();
        kit.Frame(416, atlas);
        bool dragCleared = !p.Dragging && !VoiceMenu.Covers(dx + 120, dy + 80);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, dx + 120, dy + 80);
        bool spotKept = ChatKnobs.VoiceX.V == 900f && ChatKnobs.VoiceY.V == 40f;

        kit.PressV();
        kit.Frames(atlas, 432, 832);
        int rx = (int)(p.X + p.W) - 2, ry = (int)(p.Y + p.H / 2f);
        UiHost.DispatchMouseButton(true, UiInputService.SdlButtonLeft, rx, ry);
        UiHost.DispatchMouseMotion(rx + 150, ry);
        bool wasResizing = p.Resizing;
        kit.Close();
        kit.Frame(848, atlas);
        bool resizeCleared = !p.Resizing && !VoiceMenu.Covers(rx + 150, ry);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, rx + 150, ry);
        bool widthKept = ChatKnobs.VoiceW.V == 400f;

        check.Expect(wasDragging && dragCleared && spotKept && wasResizing && resizeCleared && widthKept,
                     $"closing mid-drag/resize drops the grab and saves nothing (drag {wasDragging}/{dragCleared}/{spotKept}, resize {wasResizing}/{resizeCleared}/{widthKept})");
    }

    private static string Spans(GlyphAtlas atlas)
    {
        var s = new System.Text.StringBuilder();
        foreach (var q in Quads(VoiceMenu.Panel.Build(atlas))) s.Append(q.X0).Append(',').Append(q.Y0).Append(';');
        return s.ToString();
    }
}
