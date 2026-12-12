using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Render;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>A tab holding a tell the player has not seen flashes until it is selected (approved examples E1 to E8).
/// Oracle: which tabs flash, written by hand per example; the 400 x 300 window at 500,500 whose two tabs are 120 px
/// wide and whose tab bar is 28 px tall (its plates 27), so the second tab's plate is 620,500-740,527; and the
/// warning colour d9a35a, which every palette keeps.</summary>
internal static class TellFlashApprovedExamples
{
    private const uint Talk = 0x001, Tell = 0x002, Party = 0x008, Dm = 0x400;  // not-an-offset: chat channel flags
    private const uint Alice = 42, You = 1;

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "TellFlashApprovedExamples.SelfCheck");
        ChatLine fromAlice = Line(Tell, Alice, "psst");

        // Given a chat window showing its Talk tab, with Alice's tell tab behind it
        // When Alice sends the player a tell
        // Then Alice's tab flashes
        {
            var win = Win(new Tab("Talk", Talk), AliceTab());
            TellRouter.MarkUnread(new[] { win }, fromAlice, incoming: true);
            check.Expect(win.Tabs[1].Unread, "E1 Alice's tell tab flashes behind a Talk tab that does not show tells");
            check.Expect(!win.Tabs[0].Unread, "E1 the Talk tab, which is showing, does not flash");
        }

        // Given a chat window showing its Party tab, with an All tab behind it and no tell tab anywhere
        // When a tell arrives
        // Then the All tab flashes
        {
            var win = Win(new Tab("Party", Party), new Tab("All", uint.MaxValue));
            TellRouter.MarkUnread(new[] { win }, fromAlice, incoming: true);
            check.Expect(win.Tabs[1].Unread, "E2 the All tab behind a Party tab flashes for a tell no tab is showing");
        }

        // Given one window showing its All tab, and a second showing Party with an All tab and Alice's tab behind it
        // When Alice sends the player a tell
        // Then Alice's tab flashes and the second window's All tab does not, since the first window shows the tell
        {
            var shows = Win(new Tab("All", uint.MaxValue));
            var other = Win(new Tab("Party", Party), new Tab("All", uint.MaxValue), AliceTab());
            TellRouter.MarkUnread(new[] { shows, other }, fromAlice, incoming: true);
            check.Expect(other.Tabs[2].Unread, "E3 Alice's tell tab flashes though another window shows her tell");
            check.Expect(!other.Tabs[1].Unread, "E3 an All tab stays quiet while another window is showing the tell");
        }

        // Given a window showing its Talk tab, with Alice's tell tab behind it
        // When the player sends Alice a tell and its echo comes back
        // Then nothing flashes
        {
            var win = Win(new Tab("Talk", Talk), AliceTab(), new Tab("All", uint.MaxValue));
            ChatLine echo = Line(Tell, You, "hi alice", recipient: "Alice");
            TellRouter.MarkUnread(new[] { win }, echo, TellRouter.IsIncoming(echo, You));
            ChatLine bare = Line(Tell, You, "hi alice");
            TellRouter.MarkUnread(new[] { win }, bare, TellRouter.IsIncoming(bare, You));
            check.Expect(!win.Tabs[1].Unread && !win.Tabs[2].Unread, "E4 the player's own sent tell flashes no tab");
            check.Expect(TellRouter.IsIncoming(fromAlice, You) && TellRouter.IsIncoming(fromAlice, null),
                         "E4 a tell from Alice counts as received, whether or not the player's own id is known");
            check.Expect(!TellRouter.IsIncoming(Line(Talk, Alice, "hello"), You), "E4 a line of talk is not a tell");
        }

        // Given Alice's tell tab flashing behind the Talk tab
        // When the player clicks it
        // Then it stops flashing
        {
            var win = Win(new Tab("Talk", Talk), AliceTab());
            win.Tabs[1].Unread = true;
            win.MouseDown(680, 510);
            win.MouseUp(680, 510);
            check.Expect(win.ActiveTab == 1 && !win.Tabs[1].Unread, "E5 clicking a flashing tab shows it and stops the flash");
        }

        // Given Alice's tell tab flashing behind the Talk tab
        // When the player brings it up another way, such as replying to her
        // Then it stops flashing, and comes back only for her next tell while hidden
        {
            var win = Win(new Tab("Talk", Talk), AliceTab());
            win.Tabs[1].Unread = true;
            win.SelectTab(1);
            check.Expect(!win.Tabs[1].Unread, "E6 a flashing tab brought up by a reply stops flashing");
            TellRouter.MarkUnread(new[] { win }, fromAlice, incoming: true);
            check.Expect(!win.Tabs[1].Unread, "E6 a tell to the tab the player is looking at does not flash it");
            win.SelectTab(0);
            TellRouter.MarkUnread(new[] { win }, fromAlice, incoming: true);
            check.Expect(win.Tabs[1].Unread, "E6 her next tell flashes the tab again once it is hidden");
        }

        // Given a window whose second tab holds an unread tell
        // When the window draws
        // Then the whole tab is an amber plate that blinks, and its name draws outside the blink at full strength
        {
            var atlas = Atlas();
            var win = Win(new Tab("DM", Dm), new Tab("ana", Tell) { PinnedName = "Ana" });
            win.Tabs[1].Unread = true;
            RenderFrame f = Build(win, atlas, false);
            List<Quad> all = Quads(f);
            List<Quad> blink = Quads(f.Verts.AsSpan(f.BlinkStart * VertexBatch.Floats, (f.BlinkEnd - f.BlinkStart) * VertexBatch.Floats));
            check.Expect(blink.Exists(q => !q.Glyph && q.X0 == 620f && q.X1 == 740f && q.Y0 == 500f && q.Y1 == 527f),
                         "E7 the blinking run holds a plate over the whole unread tab");
            check.Expect(blink.TrueForAll(q => !q.Glyph && q.X0 >= 620f && q.X1 <= 740f),
                         "E7 the blinking run holds no letters and nothing outside the unread tab");
            check.Expect(PlateRgb(f) is (0xd9, 0xa3, 0x5a), $"E7 the plate is the warning amber d9a35a (got {PlateRgb(f)})");
            check.Expect(all.Exists(q => q.Glyph && q.X0 >= 620f && q.X1 <= 740f), "E7 the tab's name still draws");
        }

        // Given a window that hides its tab bar while the pointer is away, with Alice's tell tab behind its Talk tab
        // When her tell flags the tab and the window draws with the pointer elsewhere
        // Then the tab bar shows, so the flash is seen
        {
            var atlas = Atlas();
            var win = Win(new Tab("Talk", Talk), AliceTab());
            win.AutoHideHeader = true;
            check.Expect(!TabBar(Build(win, atlas, false), 500, 500), "E8 precondition: the tab bar hides with nothing unread");
            TellRouter.MarkUnread(new[] { win }, fromAlice, incoming: true);
            check.Expect(TabBar(Build(win, atlas, false), 500, 500), "E8 an unread tell brings the hidden tab bar back");
        }

        log.Info(check.Ok ? "TellFlashApprovedExamples.SelfCheck: passed" : "TellFlashApprovedExamples.SelfCheck: FAILED");
    }

    /// <summary>A 400 x 300 window at 500,500 showing its first tab.</summary>
    private static ChatWindow Win(params Tab[] tabs)
    {
        var win = new ChatWindow(500, 500, 400, 300, tabs);
        win.ClampSendChannel();
        return win;
    }

    /// <summary>Alice's tell tab, as an auto-opened tell makes it.</summary>
    private static Tab AliceTab() => new("T:Alice", Tell, Alice) { PinnedName = "Alice" };

    /// <summary>The 0-255 colour of the first vertex in the frame's blinking run.</summary>
    private static (int R, int G, int B) PlateRgb(RenderFrame f)
    {
        if (f.BlinkEnd <= f.BlinkStart) return (-1, -1, -1);
        ShadedVertex v = MemoryMarshal.Cast<float, ShadedVertex>(f.Verts.AsSpan(f.BlinkStart * VertexBatch.Floats))[0];
        return ((int)MathF.Round(v.R * 255f), (int)MathF.Round(v.G * 255f), (int)MathF.Round(v.B * 255f));
    }

    /// <summary>A tell line; <paramref name="recipient"/> marks the player's own sent tell.</summary>
    private static ChatLine Line(uint channel, uint playerId, string raw, string recipient = "") =>
        new(channel, "", playerId, "", [new ColorRun(raw, 1, 1, 1)], DateTime.UtcNow, raw, default, recipient);
}
