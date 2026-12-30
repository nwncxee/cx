using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Core.Model;
using CX.Services.Chat.Render;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>CX's chat where the game has its own, which is what a new player gets, and the input line that always shows:
/// approved examples G1-G17. Oracle: the stock chat as measured on screen at GUI scale 1 -- 720 px wide at the left edge, over
/// an input line whose foot is 33 px up -- with CX's own 120 px smallest window and 28 px line, multiplied by hand for other
/// scales.</summary>
internal static class ChatPlaceApprovedExamples
{
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ChatPlaceApprovedExamples.SelfCheck");
        float scale = Metrics.Scale, gui = Metrics.GameUiScale;
        Metrics.Scale = Metrics.GameUiScale = 1f;
        try
        {
            Place(check);
            Migration(check);
            Saving(check);
            InputLine(check);
            BarMoves(check);
            Panel(check);
            Typing(check);
        }
        finally { Metrics.Scale = scale; Metrics.GameUiScale = gui; }
        log.Info(check.Ok ? "ChatPlaceApprovedExamples.SelfCheck: passed" : "ChatPlaceApprovedExamples.SelfCheck: FAILED");
    }

    private static bool At(ChatWindow w, float x, float y, float ww, float h) => w.X == x && w.Y == y && w.W == ww && w.H == h;
    private static string Show(ChatWindow w) => $"{w.X},{w.Y} {w.W}x{w.H}";

    private static ChatWindow OnScreen(ChatWindow w, float vw = 1920f, float vh = 1080f)
    {
        w.Follow(vw, vh, 0f, w.StripRise(vw, vh));
        w.BarRect = w.BarHome(vw, vh, 0f);
        return w;
    }

    /// <summary>Every window of <paramref name="l"/> in its place, over Main's input line.</summary>
    private static ChatLayout OnScreen(ChatLayout l, float vw = 1920f, float vh = 1080f)
    {
        float up = OnScreen(l.Main, vw, vh).StripRise(vw, vh);
        for (int i = 1; i < l.Count; i++) l.Windows[i].Follow(vw, vh, 0f, up);
        return l;
    }

    /// <summary>The game's layout, sending on DM: the kit's face has no capitals, so only message and typed letters draw.</summary>
    private static ChatWindow Game()
    {
        ChatWindow m = OnScreen(ChatService.GameLayout(false).Main);
        m.SendChannel = Channel.DM;
        return m;
    }

    private static void Place(Checker check)
    {
        // Given a player with no saved chat windows
        // When the chat first shows, on any screen and at any GUI scale
        // Then it is two windows, talk and log, side by side where the game's multiplayer chat has them, and an
        // input line under both, as wide as they are; nothing goes to neither window
        ChatLayout fresh = OnScreen(ChatService.LayoutOf([]));
        ChatWindow m = fresh.Main, log = fresh.Windows[1];
        check.Expect(fresh.Untouched && fresh.Count == 2 && At(m, 0, 899, 360, 120) && At(log, 360, 899, 360, 120)
                     && m.InputMode == InputMode.Bar && m.Strip is { X: 0, Y: 1019, W: 720, H: 28 },
            $"G1 two windows at 0,899 and 360,899, 360x120, and the input line at 1019 ({Show(m)}, {Show(log)}, line {m.Strip.Y} {m.Strip.W}x{m.Strip.H})");
        check.Expect(m.Tabs[0].ChannelMask == 0x74f && (m.Tabs[0].ChannelMask ^ log.Tabs[0].ChannelMask) == uint.MaxValue, "G3 talk is on the left, everything else on the right");
        OnScreen(fresh, 1280, 720);
        check.Expect(At(m, 0, 539, 360, 120) && At(log, 360, 539, 360, 120), $"G2 a smaller screen moves them along with the bottom edge ({Show(m)})");
        Metrics.Scale = Metrics.GameUiScale = 2f;
        OnScreen(fresh);
        check.Expect(At(m, 0, 718, 720, 240) && At(log, 720, 718, 720, 240) && m.Strip is { Y: 958, W: 1440, H: 56 }, $"G2 twice the scale is twice the size ({Show(m)}, line {m.Strip.Y})");
        Metrics.Scale = Metrics.GameUiScale = 1f;

        // Given that layout
        // When the player attaches the input line to the window instead, or has it only while typing
        // Then the windows stand where the line was
        m.InputMode = InputMode.Attached;
        OnScreen(fresh);
        check.Expect(m.Y + m.H == 1047f && log.Y + log.H == 1047f, $"G4 without a line of its own the windows go down to its foot ({Show(m)})");

        // Given that layout as the player first sees it
        // Then its lines slide in and fade out, as in every CX chat window
        check.Expect(m.AnimEnabled && log.AnimEnabled, "G5 the chat's animations are on");

        // Given the game's layout with one window, picked in the gear panel
        // Then the window is as wide as the two
        m = OnScreen(ChatService.GameLayout(false).Main);
        check.Expect(At(m, 0, 899, 720, 120) && m.Strip is { X: 0, Y: 1019, W: 720, H: 28 }, $"G1 one window at 0,899 720x120 over the same line ({Show(m)}, line {m.Strip.Y})");

        // Given CX's quickbar in its first place, 17 pixels taller than the game's
        // Then the window and the input line stand 17 pixels higher, clear of the bar
        m.Follow(1920f, 1080f, 0f, m.StripRise(1920f, 1080f) + 17f);
        check.Expect(At(m, 0, 882, 720, 120) && m.BarHome(1920f, 1080f, 17f) is { Y: 1002, H: 28 }, $"G6 the chat stands clear of a taller quickbar ({Show(m)})");

        // Given the game's compass, which ends 56 pixels from the foot of the screen, and CX's quickbar, 52 pixels tall
        // Then the input line ends where the compass does; without the compass it stands on the quickbar, as over a taller one
        float level = Quickbar.QuickbarService.ChatLift(1920f, 1080f, 1f, 1028f, compass: true);
        check.Expect(m.BarHome(1920f, 1080f, level).Bottom == 1024f, $"G6 the input line ends level with the compass, at 1024 (lift {level})");
        check.Expect(Quickbar.QuickbarService.ChatLift(1920f, 1080f, 1f, 1028f, compass: false) == 19f && Quickbar.QuickbarService.ChatLift(1920f, 1080f, 1f, 1000f, compass: true) == 47f,
            "G6 with no compass, or over a quickbar that reaches higher, it stands on the quickbar");
    }

    private static KeyValuePair<string, string>[] Old(params (string Key, string Value)[] changed)
    {
        // CX's former default as its 0.17 wrote it: every key the window saves.
        var p = new Dictionary<string, string>
        {
            ["w0.x"] = "60", ["w0.y"] = "40", ["w0.w"] = "520", ["w0.h"] = "300", ["w0.toggles"] = "7", ["w0.sendch"] = "0",
            ["w0.ap"] = "tl", ["w0.ax"] = "60", ["w0.ay"] = "40", ["w0.t0.label"] = "All", ["w0.t0.mask"] = "ffffffff",
        };
        foreach ((string k, string v) in changed) p[k] = v;
        return [.. p];
    }

    private static void Migration(Checker check)
    {
        // Given saved windows that are CX's former default, never changed
        // When the chat loads them
        // Then the player gets the new default
        check.Expect(ChatService.LayoutOf(Old()) is { Untouched: true, Count: 2, Main.Pane: ChatPane.Left },
            "G7 the former default nobody changed becomes the game's layout");
        var written = new ChatLayout(new ChatWindow(ChatWindow.DefaultX, ChatWindow.DefaultY, ChatWindow.DefaultW, ChatWindow.DefaultH, [new Tab("All", uint.MaxValue)]));
        written.Main.CaptureAnchor(1920f, 1080f);
        check.Expect(ChatService.LayoutOf(ChatService.BuildConfig(written).Pairs()).Untouched,
            "G7 and so does what this version writes for that window");

        // Given saved windows with anything changed: the place, a tab, the opacity
        // When the chat loads them
        // Then they are exactly as they were saved, with the input line only while typing
        foreach ((string Key, string Value) change in new[] { ("w0.x", "61"), ("w0.t0.label", "Talk"), ("w0.bgopacity", "0.5"), ("w1.w", "300") })
        {
            ChatLayout kept = ChatService.LayoutOf(Old(change));
            ChatWindow k = kept.Main;
            check.Expect(!kept.Untouched && k.Pane == null && k.InputMode == InputMode.Typing
                         && At(k, change.Key == "w0.x" ? 61 : 60, 40, 520, 300) && k.Typeface.Length == 0,
                $"G8 a setup with {change.Key} changed stays as it was ({Show(k)})");
        }
    }

    private static void Saving(Checker check)
    {
        // Given the default layout, untouched
        // When the player clicks in it and picks another channel
        // Then nothing is saved, so a later version's default reaches them too
        ChatLayout l = OnScreen(ChatService.LayoutOf([]));
        ChatWindow m = l.Main;
        m.SendChannel = Channel.Shout;
        check.Expect(ChatService.SavedPairs(l).Count == 0 && l.Untouched, "G9 an untouched layout saves nothing");

        // Given that layout
        // When the player pulls a window up by the bar on its top
        // Then it is that much higher on the next start, still in its place
        bool pulled = m.MouseDown(200, m.Y + 2);
        m.MouseMove(200, m.Y - 58);
        m.MouseUp(200, m.Y + 2);
        ChatWindow high = OnScreen(ChatService.LayoutOf(ChatService.SavedPairs(l))).Main;
        check.Expect(pulled && !l.Untouched && m.Pane == ChatPane.Left && m.H == 180f && At(high, 0, 839, 360, 180),
            $"G10 a window pulled up stays in its place and keeps its height ({Show(m)}, then {Show(high)})");

        // Given that layout
        // When the player drags the window
        // Then it is saved where it was dropped and stays there
        float grab = m.Y + 60f, x = m.X + 200f;
        bool grabbed = m.MouseDown(x, grab);
        m.MouseMove(x + 100f, grab - 300f);
        m.MouseUp(x + 100f, grab - 300f);
        m.CaptureAnchor(1920f, 1080f);   // as the shell does after a drag
        ChatWindow back = ChatService.LayoutOf(ChatService.SavedPairs(l)).Main;
        check.Expect(grabbed && m.Pane == null && m.X > 0f && m.Y < 839f, $"G10 a dragged window leaves the game's place ({Show(m)})");
        check.Expect(back.InputMode == InputMode.Bar && back.Pane == null && back.X == m.X && back.Y == m.Y && back.H == m.H,
            $"G10 and loads where it was left ({Show(back)})");
    }

    private static void InputLine(Checker check)
    {
        // Given the input line that always shows, with a line left in it, and nobody typing
        // Then the line and its text show, without a caret
        var atlas = Atlas();
        ChatWindow m = Game();
        RenderFrame idle = Idle(m, atlas, "abc"), typing = Build(m, atlas, true, "abc");
        check.Expect(Typed(idle) is { Count: 3 } left && left.TrueForAll(q => q.Y0 >= 1019f && q.Y1 <= 1047f), "G11 the text left in the line shows in it");
        check.Expect(Caret(idle, m) == null && InBand(typing, m, 1019f), "G11 the caret only shows while typing");

        // Given a CX window whose input line always shows under it
        // Then the line is along its bottom edge, a click in it is a click in the text, and the corner grip still resizes
        ChatWindow cx = Window(100, 100);
        cx.InputMode = InputMode.Attached;
        cx.AutoHideFrame = true;
        check.Expect(Typed(Idle(cx, atlas, "abc")).TrueForAll(q => q.Y0 >= 372f && q.Y1 <= 400f) && InputStripLayout.InEditArea(cx, 300, 386),
            "G12 attached, the line is the window's bottom row");
        cx.MouseDown(498, 398); cx.MouseMove(548, 448); cx.MouseUp(548, 448);
        check.Expect(cx.W == 450f && cx.H == 350f, $"G12 and the grip in its corner still resizes the window ({Show(cx)})");
    }

    private static void BarMoves(Checker check)
    {
        // Given the input line as a bar of its own
        // When the player drags the handle at its right end, then the edge there
        // Then it moves, gets narrower, and stays so on the next start, until it is put back
        var place = ChatKnobs.InputPlacement;
        (bool on, float x, float y, float w, bool locked) = (place.Placed.V, place.X.V, place.Y.V, place.W!.V, ChatKnobs.InputLocked.V);
        string ap = place.AnchorPoint.V; float ox = place.OffX.V, oy = place.OffY.V;
        try
        {
            place.Reset();
            ChatKnobs.InputLocked.Reset();
            ChatWindow m = Game();
            m.FooterVisible = true;
            CxRect home = m.BarHome(1920f, 1080f, 0f);
            var bar = new ChatInputBar();
            bar.Sync(1920, 1080, 1f, home);
            check.Expect(m.StripZoneAt(705, 1033) == ChatStripZone.Move && m.StripZoneAt(717, 1033) == ChatStripZone.Width && m.StripZoneAt(600, 1033) == ChatStripZone.Field,
                "G13 the handle and the edge are at the right end");
            bar.Press(ChatStripZone.Width, 717, 1033); bar.Motion(517, 1033); bar.Release(517, 1033);
            check.Expect(bar.Rect is { X: 0, Y: 1019, W: 520, H: 28 }, $"G13 the edge narrows it ({bar.Rect.W})");
            bar.Sync(1920, 1080, 1f, m.BarHome(1920f, 1080f, 23f));
            check.Expect(!place.IsPlaced && bar.Rect is { X: 0, Y: 996, W: 520 }, $"G13 with only its width changed it still follows its place ({bar.Rect.Y})");
            bar.Sync(1920, 1080, 1f, home);
            bar.Press(ChatStripZone.Move, 505, 1033); bar.Motion(705, 733); bar.Release(705, 733);
            var next = new ChatInputBar();
            next.Sync(1920, 1080, 1f, home);
            check.Expect(next.Rect is { X: 200, Y: 719, W: 520 }, $"G13 it is there on the next start ({next.Rect.X},{next.Rect.Y} {next.Rect.W})");

            // Given that line, moved
            // When the player locks it
            // Then it stays there without handles, all of it but the channel button is the field, whatever the window's own lock says
            m.BarRect = next.Rect;
            float open = m.StripTextRight;
            m.Locked = true;
            check.Expect(m.StripZoneAt(717, 733) == ChatStripZone.Width, "G14 the window's lock leaves the line's handles");
            ChatKnobs.InputLocked.Set(true);
            next.Sync(1920, 1080, 1f, home);
            check.Expect(m.StripZoneAt(717, 733) == ChatStripZone.Field && m.StripZoneAt(705, 733) == ChatStripZone.Field && m.StripTextRight > open && next.Rect is { X: 200, Y: 719, W: 520 },
                $"G14 locked, it has no handles and stays where it is ({m.StripZoneAt(705, 733)}, {next.Rect.X},{next.Rect.Y})");
            ChatKnobs.InputLocked.Set(false);

            place.Reset();
            next.Sync(1920, 1080, 1f, home);
            check.Expect(next.Rect is { X: 0, Y: 1019, W: 720 }, "G13 put back, it is under the chat again");
        }
        finally
        {
            place.Reset();
            if (on) { place.X.Set(x); place.Y.Set(y); place.Placed.Set(true); place.AnchorPoint.Set(ap); place.OffX.Set(ox); place.OffY.Set(oy); }
            place.W!.Set(w);
            ChatKnobs.InputLocked.Set(locked);
        }
    }

    private static void Panel(Checker check)
    {
        // Given the gear panel of the main window
        // When the player presses "Use the game's layout" once, then again
        // Then the first press only asks, and the second replaces the windows
        ChatWindow w = Window(100, 100);
        var s = new SettingsWindow();
        GlyphAtlas face = PanelFace();
        s.OpenAt(w, 1920, 1080, body: face, small: face);
        check.Expect(s.Rows.FindIndex(r => r.Act == SetAct.InputLine) is 1, "G15 the input line's row is the first of the panel");
        foreach ((SetAct act, SettingsWindow.GamePick pick) in new[] { (SetAct.UseGameLayout, SettingsWindow.GamePick.Game), (SetAct.UseGameSplit, SettingsWindow.GamePick.Split) })
        {
            PressButton(s, w, s.Rows.Find(r => r.Act == act)!);
            bool asked = s.LayoutPicked == SettingsWindow.GamePick.None && s.LayoutArmed == pick;
            PressButton(s, w, s.Rows.Find(r => r.Act == act)!);
            check.Expect(asked && s.LayoutPicked == pick, $"G15 {act} takes two presses");
            s.LayoutPicked = SettingsWindow.GamePick.None;
        }

        // Given the input line as a bar of its own
        // Then the panel has a switch that locks it; with the line only while typing there is nothing to lock
        check.Expect(!s.Rows.Exists(r => r.Act == SetAct.LockInput), "G15 no lock for a line that shows only while typing");
        w.InputMode = InputMode.Bar;
        s.Layout(w);
        PressRow(s, w, s.Rows.Find(r => r.Act == SetAct.LockInput)!);
        check.Expect(s.BarLockToggled, "G15 the lock's switch asks the chat to lock the line");
        s.BarLockToggled = false;
        w.InputMode = InputMode.Typing;
        s.Layout(w);

        PressButton(s, w, s.Rows.Find(r => r.Act == SetAct.UseGameLayout)!);
        PressRow(s, w, s.Rows.Find(r => r.Act == SetAct.LockWin)!);
        PressButton(s, w, s.Rows.Find(r => r.Act == SetAct.UseGameLayout)!);
        check.Expect(s.LayoutPicked == SettingsWindow.GamePick.None, "G15 another press between them starts over");
    }

    private static void Typing(Checker check)
    {
        bool inGame = GameGate.InGame, typing = ChatService.IsTyping, focused = UiInputService.SetAppFocusedForCheck(true), drafts = ChatKnobs.Drafts.V;
        ChatLayout l = ChatService.GameLayout(false);
        ChatWindow m = OnScreen(l.Main);
        m.FooterVisible = true;
        ChatLayout? was = ChatService.UseLayout(l);
        try
        {
            GameGate.InGame = true;
            ChatService.IsTyping = false;
            ChatKnobs.Drafts.V = false;
            UiHost.Alone(() =>
            {
                ChatService.NewSurfaces();
                // Given the input line that always shows, and nobody typing
                // When the player clicks in it, types, and clicks in the world
                // Then the click starts typing, the second one is the world's, and the text stays in the line
                bool taken = ChatService.OnMouseButton(true, 1, 500, 1033), open = ChatService.IsTyping;
                ChatService.OnMouseButton(false, 1, 500, 1033);
                ChatService.Edit.Insert("abc");
                ChatService.NotePress(1200, 500);
                bool worlds = !ChatService.OnMouseButton(true, 1, 1200, 500);
                check.Expect(taken && open && !ChatService.IsTyping && worlds && m.Active.Draft == "abc",
                    $"G16 a click in the line types, one in the world leaves the text there (typing {open}, then {ChatService.IsTyping}, left '{m.Active.Draft}')");

                // When the player clicks in it again
                // Then they go on with that text; Escape leaves it
                ChatService.OnMouseButton(true, 1, 500, 1033); ChatService.OnMouseButton(false, 1, 500, 1033);
                bool again = ChatService.Edit.Text == "abc" && m.Active.Draft.Length == 0;
                ChatService.CloseChat(false);
                check.Expect(again && !ChatService.IsTyping && m.Active.Draft.Length == 0, "G16 a click goes on with it; Escape, with drafts off, drops it");

                // When the player clicks the channel button, then a channel
                // Then the list opens over the line, the pick is what the line sends on, and nobody types
                void ClickAt(int x, int y) { ChatService.OnMouseButton(true, 1, x, y); ChatService.OnMouseButton(false, 1, x, y); }
                ClickAt(30, 1033);
                bool list = m.ChannelListOpen && !ChatService.IsTyping;
                ClickAt(40, 977);   // the second row up, 28 px each
                check.Expect(list && !m.ChannelListOpen && !ChatService.IsTyping && m.SendChannel == Channel.Shout,
                    $"G17 the button opens the list alone, its second row is Shout (open {list}, now {m.SendChannel}, typing {ChatService.IsTyping})");

                // When a line is sent there, or on another channel by a slash command
                // Then the picked channel stays
                m.AfterSubmit(Channel.Shout, true, m.Stays);
                bool stays = m.SendChannel == Channel.Shout;
                m.AfterSubmit(Channel.Whisper, true, m.Stays);
                check.Expect(stays && m.SendChannel == Channel.Shout, $"G17 the picked channel stays after sending (now {m.SendChannel})");

                // When the list is open and the player presses Escape, or clicks in the world
                // Then it closes, and that click is the world's
                ClickAt(30, 1033);
                bool esc = m.ChannelListOpen && UiHost.DispatchKey(0x1B, 0) && !m.ChannelListOpen;  // not-an-offset: SDL Escape
                ClickAt(30, 1033);
                ChatService.NotePress(1200, 500);
                check.Expect(esc && !m.ChannelListOpen && !ChatService.OnMouseButton(true, 1, 1200, 500), $"G17 Escape or a click elsewhere closes the list (Escape {esc})");

                // Given the pointer over the world or the quickbar beside the line
                // Then nothing of the chat takes a click there
                check.Expect(!ChatService.OnMouseButton(true, 1, 900, 1033) && !ChatService.OnMouseButton(true, 1, 500, 1060), "G17 clicks around the line are the game's");
            });
        }
        finally
        {
            ChatService.CloseChat(false);
            ChatKnobs.Drafts.V = drafts;
            ChatService.UseLayout(was); GameGate.InGame = inGame; ChatService.IsTyping = typing;
            UiInputService.SetAppFocusedForCheck(focused);
        }
    }
}
