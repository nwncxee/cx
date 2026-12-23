using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;

namespace CX.Services.Chat;

/// <summary>The chat window on the framework's scroll column and window frame: approved examples E41-E46. Oracle: pixel
/// values worked by hand at UI scale 1 for a 400 x 300 window -- a 28 px tab bar, a 14 px resize grip, the flat bar's
/// 3 px inset -- and the neighbour-snap numbers <c>WindowFrame.SelfCheck</c> pins.</summary>
internal static class ChatScrollApprovedExamples
{
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ChatScrollApprovedExamples.SelfCheck");
        float savedScale = Metrics.Scale;
        RustUiSnapSettings savedSnap = WindowSnap.Settings;
        try
        {
            Metrics.Scale = 1f;
            Scrollbar(check);
            Wheel(check);
            Frame(check);
        }
        finally
        {
            WindowSnap.EndInject();
            WindowSnap.Settings = savedSnap;
            Metrics.Scale = savedScale;
        }
        if (check.Ok) log.Info("ChatScrollApprovedExamples.SelfCheck: passed");
    }

    private static ChatWindow Win(float x = 100f, float y = 100f)
        => new(x, y, 400, 300, new[] { new Tab("All", 0xffffffff), new Tab("Party", 0x040) });

    private static void Scrollbar(Checker check)
    {
        // Given a window whose tab bar is auto-hidden, so its body runs from inside its frame's top edge (103) to inside its bottom one (397)
        // When history three views tall is pinned to the newest line, then scrolled to the oldest
        // Then the thumb ends one grip above that bottom (383), then starts at the body top plus the inset (106)
        {
            ChatWindow win = Win();
            win.HeaderShown = false;
            win.ViewH = 294f; win.ContentH = 900f;
            win.Active.ScrollPx = 0f;
            bool newest = win.ThumbRect(out float t0, out float h0);
            win.Active.ScrollPx = win.MaxScroll;
            bool oldest = win.ThumbRect(out float t1, out _);
            check.Expect(newest && oldest && System.Math.Abs(t0 + h0 - 383f) < 0.5f && System.Math.Abs(t1 - 106f) < 0.5f,
                         $"E41 a hidden tab bar's thumb spans 106..383 (newest ends {t0 + h0}, oldest starts {t1})");
        }

        // Given a window typing with its input strip on top, so its body starts under the strip
        // When its history is scrolled to the oldest line
        // Then the thumb starts at that body top plus the inset, clear of the strip
        {
            ChatWindow win = Win();
            win.FooterVisible = true; win.InputOnTop = true;
            win.BodyRect(out _, out float by, out _, out float bh);
            win.ViewH = bh; win.ContentH = bh * 3f;
            win.Active.ScrollPx = win.MaxScroll;
            bool shown = win.ThumbRect(out float t, out _);
            check.Expect(by > 100f + 28f && shown && System.Math.Abs(t - (by + 3f)) < 0.5f,
                         $"E42 under an input strip on top the thumb starts at {by + 3f} (at {t})");
        }

        // Given a body only 30 px tall, whose bar track (131..144) is shorter than the 24 px least thumb
        // When its long history is at either end
        // Then the thumb stays on the track
        {
            ChatWindow win = Win();
            win.ViewH = 30f; win.ContentH = 3000f;
            win.Active.ScrollPx = 0f;
            bool a = win.ThumbRect(out float t0, out float h0);
            win.Active.ScrollPx = win.MaxScroll;
            bool b = win.ThumbRect(out float t1, out float h1);
            check.Expect(a && b && t0 >= 131f - 0.01f && t0 + h0 <= 144f + 0.01f && t1 >= 131f - 0.01f && t1 + h1 <= 144f + 0.01f,
                         $"E43 a short track holds the thumb (newest {t0}..{t0 + h0}, oldest {t1}..{t1 + h1})");
        }
    }

    private static void Wheel(Checker check)
    {
        // Given a window 10 px short of the top of its history
        // When the wheel scrolls up a notch of three 20 px lines, then another
        // Then the first moves 10 px and stops at the top, the second moves nothing
        ChatWindow win = Win();
        var layout = new ChatLayout(win);
        win.ViewH = 272f; win.ContentH = 816f;
        win.Active.ScrollPx = win.MaxScroll - 10f;
        int hit = ChatService.Wheel(layout, 300f, 250f, 1, static _ => 20f, out float first);
        ChatService.Wheel(layout, 300f, 250f, 1, static _ => 20f, out float second);
        check.Expect(hit == 0 && first == 10f && second == 0f && win.Active.ScrollPx == win.MaxScroll,
                     $"E44 the wheel stops at the top of history (moved {first} then {second}, at {win.Active.ScrollPx} of {win.MaxScroll})");
    }

    private static void Frame(Checker check)
    {
        // Given edge snap on, no grid, and one other window at (0, 90), 200 x 80
        // When a chat window is dragged by its tab bar to (205, 100)
        // Then it sits flush to the neighbour's right with the tops aligned
        WindowSnap.Settings = new RustUiSnapSettings { GridPx = 0f, CentreX = 960f, CentreY = 540f, EdgeThresh = 12f, VpW = 1920f, VpH = 1080f };
        WindowSnap.Inject(new[] { new NuiSnapRect { X = 0f, Y = 90f, W = 200f, H = 80f } });
        {
            ChatWindow win = Win(500f, 500f);
            float hx = win.X + 2f * win.TabW + 10f;
            bool grabbed = win.MouseDown(hx, 505f) && win.Placing;
            win.MouseMove(hx - 295f, 105f);
            win.MouseUp(hx - 295f, 105f);
            check.Expect(grabbed && win.X == 200f && win.Y == 90f, $"E45 a chat move snaps to a neighbour ({win.X}, {win.Y}), want (200, 90)");
        }
        WindowSnap.EndInject();

        // Given the chat window is the layout's only window
        // When it is moved by its tab bar, then released
        // Then the grid's placing sources see it placing only while it moves
        {
            ChatWindow win = Win();
            ChatLayout? was = ChatService.UseLayout(new ChatLayout(win));
            try
            {
                bool before = WindowSnap.AnyPlacing;
                float hx = win.X + 2f * win.TabW + 10f;
                win.MouseDown(hx, 105f);
                win.MouseMove(hx + 40f, 145f);
                bool during = WindowSnap.AnyPlacing && ChatService.AnyWindowPlacing();
                win.MouseUp(hx + 40f, 145f);
                bool after = WindowSnap.AnyPlacing;
                check.Expect(!before && during && !after, $"E46 a chat move counts as placing only while it moves ({before}, {during}, {after})");
            }
            finally { ChatService.UseLayout(was); }
        }
    }
}
