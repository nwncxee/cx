using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>The game window losing focus mid-drag: approved examples E37-E40. Oracle: the rects and knob values, written by
/// hand; focus loss takes the pointer grab away, so a drag ends where the last motion left it instead of following the
/// pointer back in, and the release that comes later is the game's.</summary>
internal static class FocusLossApprovedExamples
{
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "FocusLossApprovedExamples.SelfCheck");

        // Given a chat window being moved by its tab bar, 50 px right and 30 px down so far
        // When the game window loses focus and the pointer comes back somewhere else
        // Then the window stays where the move left it, the move is saved, and the release is not the window's
        {
            var win = TwoTabs();
            var layout = new ChatLayout(win);
            float hx = 100 + 2 * win.TabW + 5;
            bool grabbed = win.MouseDown(hx, 105) && win.Placing;
            win.MouseMove(hx + 50, 135);
            bool save = ChatService.CancelPointer(layout, out bool any);
            bool followed = win.MouseMove(hx + 300, 400);
            check.Expect(grabbed && any && save && !followed && !win.Dragging && win.X == 150 && win.Y == 130,
                         $"E37 a move cut by focus loss stays at (150, 130) and is saved (at ({win.X}, {win.Y}), save {save})");
            check.Expect(!win.MouseUp(hx + 300, 400), "E37 the release after it goes to the game");
        }

        // Given a chat window being resized by its corner grip, 100 px wider and 80 px taller so far
        // When the game window loses focus and the pointer comes back somewhere else
        // Then the window keeps the size the resize left it, and the resize is saved
        {
            var win = TwoTabs();
            var layout = new ChatLayout(win);
            float rx = win.X + win.W, ry = win.Y + win.H;
            bool grabbed = win.MouseDown(rx - 2, ry - 2) && win.Placing;
            win.MouseMove(rx + 98, ry + 78);
            bool save = ChatService.CancelPointer(layout, out _);
            win.MouseMove(rx + 400, ry + 400);
            check.Expect(grabbed && save && !win.Dragging && win.W == 500 && win.H == 380,
                         $"E38 a resize cut by focus loss keeps 500 x 380 and is saved ({win.W} x {win.H}, save {save})");
        }

        // Given a press in a chat window's body, which grabs nothing
        // When the game window loses focus before the release
        // Then there is nothing to save, and the release that comes later goes to the game
        {
            var win = TwoTabs();
            var layout = new ChatLayout(win);
            bool pressed = win.MouseDown(300, 250) && !win.Dragging;
            bool save = ChatService.CancelPointer(layout, out bool any);
            check.Expect(pressed && !save && !any && !win.MouseUp(300, 250),
                         $"E39 a body press cut by focus loss saves nothing and leaves the release to the game (save {save}, grab {any})");
        }

        // Given the floating voice menu placed at (900, 40), 400 wide, being dragged by its title
        // When the game window loses focus before the mouse button is released
        // Then the drag ends at once, the menu no longer takes the whole screen's pointer, and its place is not saved
        ChatLayout? was = ChatService.UseLayout(new ChatLayout(Window(100f, 400f)));
        try { VoiceMenuKit.Run(check, "E40", VoiceDragCutByFocusLoss); }
        finally { ChatService.UseLayout(was); }

        if (check.Ok) log.Info("FocusLossApprovedExamples.SelfCheck: passed");
    }

    private static ChatWindow TwoTabs()
        => new(100, 100, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("Talk", 0x001) });

    private static void VoiceDragCutByFocusLoss(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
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
        UiHost.ClearPointerGrabs();   // what the input layer does on focus loss, then it tells every window
        UiHost.NotifyFocusLost();
        kit.Frame(416, atlas);
        bool cleared = !p.Dragging && !VoiceMenu.Covers(10, 10);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, dx + 120, dy + 80);
        bool spotKept = ChatKnobs.VoiceX.V == 900f && ChatKnobs.VoiceY.V == 40f;
        kit.Close();
        check.Expect(wasDragging && cleared && spotKept,
                     $"E40 focus loss mid-drag drops the voice menu's grab and saves nothing (drag {wasDragging}, cleared {cleared}, kept {spotKept})");
    }
}
