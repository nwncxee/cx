using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>The voice command menu's regressions: approved examples QC14, which held before the menu was built (the chat
/// bar owns the keyboard while the player types), and QC27 and QC32, which held before the dimming and the scroll were
/// built; a panel the engine deactivated while a category stays set; a resize of the floating window across frames; and a
/// click on the menu over a stock GUI object.</summary>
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
        bool inside = painted.TrueForAll(x => x.Q.X0 >= p.X && x.Q.Y0 >= p.Y && x.Q.X1 <= p.X + p.W && x.Q.Y1 <= p.Y + p.H);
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

    private static string Spans(GlyphAtlas atlas)
    {
        var s = new System.Text.StringBuilder();
        foreach (var q in Quads(VoiceMenu.Panel.Build(atlas))) s.Append(q.X0).Append(',').Append(q.Y0).Append(';');
        return s.ToString();
    }
}
