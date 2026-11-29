using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>The voice command menu's regressions: approved examples QC14, which held before the menu was built (the chat
/// bar owns the keyboard while the player types), and QC27 and QC32, which held before the dimming and the scroll were
/// built; a panel the engine deactivated while a category stays set; and a resize of the floating window across frames.</summary>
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

    private static string Spans(GlyphAtlas atlas)
    {
        var s = new System.Text.StringBuilder();
        foreach (var q in Quads(VoiceMenu.Panel.Build(atlas))) s.Append(q.X0).Append(',').Append(q.Y0).Append(';');
        return s.ToString();
    }
}
