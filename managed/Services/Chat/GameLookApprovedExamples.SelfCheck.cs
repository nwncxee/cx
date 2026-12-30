using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Chat.Core.Model;
using CX.Services.Chat.Render;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>The chat in the game's own layout, in CX's look (what a new player gets) and in the game's: approved examples G1-G26. Oracle: the stock chat as measured on screen at GUI
/// scale 1 -- 720 x 78 with its bottom 56 px up, a 12 px bar on top, a 23 px input line 33 px up with its button 72 px
/// wide -- multiplied by hand for other scales.</summary>
internal static class GameLookApprovedExamples
{
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "GameLookApprovedExamples.SelfCheck");
        float scale = Metrics.Scale, gui = Metrics.GameUiScale;
        Metrics.Scale = Metrics.GameUiScale = 1f;
        try
        {
            Place(check);
            Migration(check);
            Saving(check);
            Folding(check);
            Header(check);
            Lines(check);
            InputLine(check);
            BarMoves(check);
            Panel(check);
            Typing(check);
        }
        finally { Metrics.Scale = scale; Metrics.GameUiScale = gui; }
        log.Info(check.Ok ? "GameLookApprovedExamples.SelfCheck: passed" : "GameLookApprovedExamples.SelfCheck: FAILED");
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
        // Given CX's quickbar in its first place, 17 pixels taller than the game's
        // When the chat takes its own first place
        // Then the window and the input line stand 17 pixels higher, clear of the bar
        {
            ChatWindow low = OnScreen(ChatService.GameLayout(false).Main), high = OnScreen(ChatService.GameLayout(false).Main);
            high.Follow(1920f, 1080f, 0f, 17f);
            ChatInputBar stock = new(), over = new();
            stock.Sync(1920f, 1080f, 1f);
            over.Sync(1920f, 1080f, 1f, 17f);
            check.Expect(high.Y == low.Y - 17f && high.H == low.H && over.Rect.Y == stock.Rect.Y - 17f && over.Rect.H == stock.Rect.H,
                         $"the chat stands clear of a taller quickbar: window {Show(high)}, line at {over.Rect.Y}");
        }

        // Given a player with no saved chat windows
        // When the chat first shows, on any screen and at any GUI scale
        // Then it is two windows in CX's look, talk and log, side by side where the game's multiplayer chat has them, and an
        // input line under both, as wide as they are; nothing goes to neither window
        ChatLayout fresh = OnScreen(ChatService.LayoutOf([]));
        ChatWindow m = fresh.Main, log = fresh.Windows[1];
        check.Expect(fresh.Untouched && fresh.Count == 2 && !m.GameLook && !log.GameLook && At(m, 0, 899, 360, 120) && At(log, 360, 899, 360, 120)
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
        check.Expect(m.Y + m.H == 1047f && log.Y + log.H == 1047f, $"G26 without a line of its own the windows go down to its foot ({Show(m)})");

        // Given the game's look picked in the gear panel
        // Then the windows are the game's size, one of 720 px or two of 360 px
        m = OnScreen(ChatService.GameLayout(false).Main);
        check.Expect(At(m, 0, 946, 720, 78) && m.Strip is { X: 0, Y: 1024, W: 1920, H: 23 }, $"G1 in the game's look, one window at 0,946 720x78 and its line at 1024 ({Show(m)}, line {m.Strip.Y})");
        Metrics.GameUiScale = 2f;
        OnScreen(m);
        check.Expect(At(m, 0, 812, 1440, 156) && m.Strip is { Y: 968, H: 46 }, $"G2 twice the GUI scale is twice the size ({Show(m)})");
        Metrics.GameUiScale = 1f;
        ChatLayout split = OnScreen(ChatService.GameLayout(true));
        check.Expect(split.Count == 2 && At(split.Main, 0, 946, 360, 78) && At(split.Windows[1], 360, 946, 360, 78),
            $"G3 in the game's look, two windows: {Show(split.Main)} and {Show(split.Windows[1])}");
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
            "G4 the former default nobody changed becomes the game's layout");
        var written = new ChatLayout(new ChatWindow(ChatWindow.DefaultX, ChatWindow.DefaultY, ChatWindow.DefaultW, ChatWindow.DefaultH, [new Tab("All", uint.MaxValue)]));
        written.Main.CaptureAnchor(1920f, 1080f);
        check.Expect(ChatService.LayoutOf(ChatService.BuildConfig(written).Pairs()).Untouched,
            "G4 and so does what this version writes for that window");

        // Given saved windows with anything changed: the place, a tab, the opacity
        // When the chat loads them
        // Then they are exactly as they were saved, in CX's look, with the input line only while typing
        foreach ((string Key, string Value) change in new[] { ("w0.x", "61"), ("w0.t0.label", "Talk"), ("w0.bgopacity", "0.5"), ("w1.w", "300") })
        {
            ChatLayout kept = ChatService.LayoutOf(Old(change));
            ChatWindow k = kept.Main;
            check.Expect(!kept.Untouched && !k.GameLook && k.Pane == null && k.InputMode == InputMode.Typing
                         && At(k, change.Key == "w0.x" ? 61 : 60, 40, 520, 300) && k.Typeface.Length == 0,
                $"G5 a setup with {change.Key} changed stays as it was ({Show(k)})");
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
        check.Expect(ChatService.SavedPairs(l).Count == 0 && l.Untouched, "G6 an untouched layout saves nothing");

        // Given that layout
        // When the player pulls a window up by the bar on its top
        // Then it is that much higher on the next start, still in its place
        bool pulled = m.MouseDown(200, m.Y + 2);
        m.MouseMove(200, m.Y - 58);
        m.MouseUp(200, m.Y + 2);
        ChatWindow high = OnScreen(ChatService.LayoutOf(ChatService.SavedPairs(l))).Main;
        check.Expect(pulled && !l.Untouched && m.Pane == ChatPane.Left && m.H == 180f && At(high, 0, 839, 360, 180) && !high.GameLook,
            $"G7 a window pulled up stays in its place and keeps its height ({Show(m)}, then {Show(high)})");

        // Given that layout
        // When the player drags the window
        // Then it is saved where it was dropped, looks the same, and stays there
        float grab = m.Y + 60f, x = m.X + 200f;
        bool grabbed = m.MouseDown(x, grab);
        m.MouseMove(x + 100f, grab - 300f);
        m.MouseUp(x + 100f, grab - 300f);
        m.CaptureAnchor(1920f, 1080f);   // as the shell does after a drag
        ChatWindow back = ChatService.LayoutOf(ChatService.SavedPairs(l)).Main;
        check.Expect(grabbed && m.Pane == null && m.X > 0f && m.Y < 839f, $"G7 a dragged window leaves the game's place ({Show(m)})");
        check.Expect(!back.GameLook && back.InputMode == InputMode.Bar && back.Pane == null && back.X == m.X && back.Y == m.Y && back.H == m.H,
            $"G7 and loads where it was left ({Show(back)})");

        // Given the game's look, dragged by its header
        // Then the same is true of it
        l = ChatService.GameLayout(true);
        m = OnScreen(l.Main);
        m.SetHoverTab(100, 950, DateTime.UtcNow);
        grabbed = m.MouseDown(200, m.HeadTop + 5);
        float to = m.HeadTop - 295;
        m.MouseMove(300, to);
        grabbed &= m.Placing;
        m.MouseUp(300, to);
        back = ChatService.LayoutOf(ChatService.SavedPairs(l)).Main;
        check.Expect(grabbed && m.Pane == null && back.GameLook && back.Pane == null && back.X == m.X && back.Y == m.Y && back.H == 78f,
            $"G7 a window in the game's look too ({Show(m)}, then {Show(back)})");
    }

    private static void Folding(Checker check)
    {
        // Given the game's layout
        // When the player clicks the bar on top, then clicks it again
        // Then the window folds down to the bar and opens again, its bottom edge still
        ChatWindow m = OnScreen(ChatService.GameLayout(false).Main);
        Click(m, 300, 951);
        check.Expect(At(m, 0, 1013, 720, 11), $"G8 a click on the bar folds the window to it ({Show(m)})");
        OnScreen(m, 1280, 720);
        check.Expect(At(m, 0, 653, 720, 11), $"G8 folded, it still follows the screen ({Show(m)})");
        OnScreen(m);
        check.Expect(ChatService.BuildConfig(new ChatLayout(m)).Windows[0] is { H: 78f, Y: 946f }, "G8 what is saved is the open window");
        Click(m, 300, 1017);
        check.Expect(At(m, 0, 946, 720, 78), $"G8 a second click opens it ({Show(m)})");

        // When the player drags that bar up by 100 px
        // Then the window is 100 px taller, its bottom edge still, and it follows the GUI scale at that height
        m.MouseDown(300, 951); m.MouseMove(300, 900); m.MouseMove(300, 851); m.MouseUp(300, 851);
        check.Expect(At(m, 0, 846, 720, 178) && m.Pane == ChatPane.Whole, $"G9 dragging the bar changes the height ({Show(m)})");
        Metrics.GameUiScale = 2f;
        OnScreen(m);
        check.Expect(At(m, 0, 612, 1440, 356), $"G9 and that height follows the GUI scale ({Show(m)})");
        Metrics.GameUiScale = 1f;
    }

    private static void Click(ChatWindow w, float x, float y) { w.MouseDown(x, y); w.MouseUp(x, y); }

    private static void Header(Checker check)
    {
        // Given the game's layout and the pointer over its text
        // Then nothing of CX shows, and the gear cannot be pressed
        // When the pointer reaches the bar on top, and moves up from there
        // Then CX's header shows over it, with the gear, until the pointer leaves
        ChatWindow m = OnScreen(ChatService.GameLayout(false).Main);
        Idle(m, Atlas());
        m.GearRect(out float gx0, out float gy0, out float gx1, out float gy1);
        float gx = (gx0 + gx1) / 2f, gy = (gy0 + gy1) / 2f;
        m.SetHoverTab(300, 990, DateTime.UtcNow);
        bool plain = !m.HeadOpen && !m.OverGear(gx, gy) && !m.TakesPointer(300, 940);
        m.SetHoverTab(300, 950, DateTime.UtcNow);
        bool shown = m.HeadOpen;
        m.SetHoverTab(gx, gy, DateTime.UtcNow);
        check.Expect(plain && shown && m.HeadOpen && m.OverGear(gx, gy) && gy < 946f, $"G10 the header shows from the bar and stays under the pointer (gear at {gx},{gy})");
        m.SetHoverTab(float.NaN, 0, DateTime.UtcNow);
        check.Expect(!m.HeadOpen && !m.TakesPointer(300, 940), "G10 and goes when the pointer leaves");
    }

    private static void Lines(Checker check)
    {
        // Given two one-line messages with portraits in the game's layout
        // Then each takes two lines beside its 16 x 25 portrait with 3 px under it, and the text starts at 30 px
        var atlas = Atlas();
        ChatWindow m = Game();
        var store = new ChatStore();
        foreach (string s in new[] { "abc", "de" })
            store.Append(new ChatLine(1u, "", 0, "po_x", [new ColorRun(s, 1, 1, 1)], DateTime.UtcNow, s));
        RenderFrame f = Idle(m, atlas, store: store);
        float block = 2 * FontRegistry.StockChatPx + 3;
        var p = f.Portraits;
        check.Expect(p.Count == 2 && p[0].W == 16f && p[0].H == 25f && p[0].X == 7f && MathF.Abs(p[1].Y - p[0].Y) == block,
            $"G11 two portraits, {block} px apart ({(p.Count == 2 ? p[1].Y - p[0].Y : 0)})");
        check.Expect(Typed(f).TrueForAll(q => q.X0 >= 30f) && Typed(f).Exists(q => q.X0 == 30f), "G11 the text starts at 30 px");
        check.Expect(f.Art.Length > 0 && f.Skin.Length == 0, "G11 the game's own art draws, none of CX's");

        // Given only that much text
        // Then it starts at the top of the window, and new text goes under it without moving it
        m.OpenH = 0f; m.PaneH = 178f; OnScreen(m);
        float first = Idle(m, atlas, store: store).Portraits[^1].Y;
        store.Append(new ChatLine(1u, "", 0, "", [new ColorRun("fg", 1, 1, 1)], DateTime.UtcNow, "fg"));
        check.Expect(first == m.Y + 12 + 2 + 4 && Idle(m, atlas, store: store).Portraits[^1].Y == first, $"G21 a few lines start at the top ({first - m.Y} px down)");
        m.PaneH = 0f; OnScreen(m);
        store.Append(new ChatLine(1u, "", 0, "", [new ColorRun("fg", 1, 1, 1)], DateTime.UtcNow, "fg"));
        check.Expect(Typed(Idle(m, atlas, store: store)).TrueForAll(q => q.X0 >= 30f), "G11 a line without a portrait starts there too");

        // When the wheel turns one notch, or the up arrow is pressed
        // Then the text moves one line
        for (int i = 0; i < 20; i++) store.Append(new ChatLine(1u, "", 0, "", [new ColorRun("a", 1, 1, 1)], DateTime.UtcNow, "a"));
        Idle(m, atlas, store: store);
        ChatService.Wheel(new ChatLayout(m), 300, 990, 1, _ => 20f, out float moved);
        float line = FontRegistry.StockChatPx + 1;
        Click(m, 711, 964);
        check.Expect(moved == line && m.Active.ScrollPx == 2 * line, $"G12 a notch and the arrow scroll {line} px each ({moved}, {m.Active.ScrollPx})");

        // Given a window stretched over the whole of a 3840 x 2160 screen, its scrollbar's thumb almost as long
        // Then the bar on top is whole, down to the triangle, which is drawn last
        m.PaneH = 2092f; OnScreen(m, 3840, 2160);
        CxArtQuad[] art = Idle(m, atlas, store: store).Art;
        check.Expect(m.H == 2092f && Array.Exists(art, q => q.Sheet == 4 && q.Y0 == m.Y + 3f), $"G24 a window as tall as the screen keeps its triangle ({art.Length} pieces)");

        // Given the game's Large Font option off
        // Then its chat text is 14 px high, two lines of it beside a portrait, which sits 2 px under their top
        if (!FontRegistry.UseLargeChat(false) && FontRegistry.StockChatPx != 14) return;
        try
        {
            m = Game();
            m.PaneH = 178f; OnScreen(m);
            var two = new ChatStore();
            foreach (string s in new[] { "abc", "de" })
                two.Append(new ChatLine(1u, "", 0, "po_x", [new ColorRun(s, 1, 1, 1)], DateTime.UtcNow, s));
            p = Idle(m, atlas, store: two).Portraits;
            float lo = MathF.Min(p[0].Y, p[1].Y), hi = MathF.Max(p[0].Y, p[1].Y);
            check.Expect(lo == m.Y + 12 + 2 + 2 && hi - lo == 31f, $"G25 with the Large Font off portraits are 31 px apart ({lo - m.Y} px down, {hi - lo})");
        }
        finally { FontRegistry.UseLargeChat(true); }
    }

    private static void InputLine(Checker check)
    {
        // Given the input line that always shows, with a line left in it, and nobody typing
        // Then the line and its text show, without a caret
        var atlas = Atlas();
        ChatWindow m = Game();
        RenderFrame idle = Idle(m, atlas, "abc"), typing = Build(m, atlas, true, "abc");
        var typed = Typed(idle);
        check.Expect(typed.Count == 3 && typed.TrueForAll(q => q.Y0 >= 1024f && q.Y1 <= 1047f) && typed[0].X0 == 78f,
            $"G13 the text left in the line shows in it from 78 px ({typed.Count} letters)");
        check.Expect(idle.CaretEnd == idle.CaretStart && typing.CaretEnd > typing.CaretStart, "G13 the caret only shows while typing");

        // Given a CX window whose input line always shows under it
        // Then the line is along its bottom edge, a click in it is a click in the text, and the corner grip still resizes
        ChatWindow cx = Window(100, 100);
        cx.InputMode = InputMode.Attached;
        cx.AutoHideFrame = true;
        check.Expect(Typed(Idle(cx, atlas, "abc")).TrueForAll(q => q.Y0 >= 372f && q.Y1 <= 400f) && InputStripLayout.InEditArea(cx, 300, 386),
            "G14 attached, the line is the window's bottom row");
        cx.MouseDown(498, 398); cx.MouseMove(548, 448); cx.MouseUp(548, 448);
        check.Expect(cx.W == 450f && cx.H == 350f, $"G14 and the grip in its corner still resizes the window ({Show(cx)})");
        ChatWindow under = OnScreen(ChatService.GameLayout(false).Main);
        under.InputMode = InputMode.Attached; under.FooterVisible = true;
        check.Expect(under.Strip is { X: 0, Y: 1024, W: 720, H: 23 } && under.HitTestFull(500, 1035) && !under.HitTestFull(900, 1035),
            "G14 under a window in the game's look, the line is as wide as the window");
    }

    private static void BarMoves(Checker check)
    {
        // Given the input line as a bar of its own
        // When the player drags the handle at its right end, then the edge there
        // Then it moves, gets narrower, and stays so on the next start, until it is put back
        var place = ChatKnobs.InputPlacement;
        (bool on, float x, float y, float w) = (place.Placed.V, place.X.V, place.Y.V, place.W!.V);
        string ap = place.AnchorPoint.V; float ox = place.OffX.V, oy = place.OffY.V;
        try
        {
            place.Reset();
            var bar = new ChatInputBar();
            bar.Sync(1920, 1080, 1f);
            CxStripParts parts = RustHost.ChatStripParts(bar.Rect, 1f, 16f, true);
            float hx = parts.Handle.X + 5f, ex = parts.Edge.X + 3f;
            check.Expect(RustHost.ChatStripZoneAt(bar.Rect, 1f, true, hx, 1035) == ChatStripZone.Move
                         && RustHost.ChatStripZoneAt(bar.Rect, 1f, true, ex, 1035) == ChatStripZone.Width, "G15 the handle and the edge are at the right end");
            bar.Press(ChatStripZone.Width, ex, 1035); bar.Motion(ex - 1000, 1035); bar.Release(ex - 1000, 1035);
            check.Expect(bar.Rect is { X: 0, Y: 1024, W: 920, H: 23 }, $"G15 the edge narrows it ({bar.Rect.W})");
            bar.Press(ChatStripZone.Move, 900, 1035); bar.Motion(1100, 735); bar.Release(1100, 735);
            var next = new ChatInputBar();
            next.Sync(1920, 1080, 1f);
            check.Expect(next.Rect is { X: 200, Y: 724, W: 920 }, $"G15 it is there on the next start ({next.Rect.X},{next.Rect.Y} {next.Rect.W})");
            place.Reset();
            next.Sync(1920, 1080, 1f);
            check.Expect(next.Rect is { X: 0, Y: 1024, W: 1920 }, "G15 put back, it is where the game has it");
        }
        finally
        {
            place.Reset();
            if (on) { place.X.Set(x); place.Y.Set(y); place.Placed.Set(true); place.AnchorPoint.Set(ap); place.OffX.Set(ox); place.OffY.Set(oy); }
            place.W!.Set(w);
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
        check.Expect(s.Rows.FindIndex(r => r.Act == SetAct.InputLine) is 1, "G16 the input line's row is the first of the panel");
        foreach ((SetAct act, SettingsWindow.GamePick pick) in new[] { (SetAct.UseGameLayout, SettingsWindow.GamePick.Game), (SetAct.UseGameSplit, SettingsWindow.GamePick.Split) })
        {
            PressButton(s, w, s.Rows.Find(r => r.Act == act)!);
            bool asked = s.LayoutPicked == SettingsWindow.GamePick.None && s.LayoutArmed == pick;
            PressButton(s, w, s.Rows.Find(r => r.Act == act)!);
            check.Expect(asked && s.LayoutPicked == pick, $"G16 {act} takes two presses");
            s.LayoutPicked = SettingsWindow.GamePick.None;
        }
        PressButton(s, w, s.Rows.Find(r => r.Act == SetAct.UseGameLayout)!);
        PressRow(s, w, s.Rows.Find(r => r.Act == SetAct.LockWin)!);
        PressButton(s, w, s.Rows.Find(r => r.Act == SetAct.UseGameLayout)!);
        check.Expect(s.LayoutPicked == SettingsWindow.GamePick.None, "G16 another press between them starts over");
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
                bool taken = ChatService.OnMouseButton(true, 1, 500, 1035), open = ChatService.IsTyping;
                ChatService.OnMouseButton(false, 1, 500, 1035);
                ChatService.Edit.Insert("abc");
                ChatService.NotePress(1200, 500);
                bool worlds = !ChatService.OnMouseButton(true, 1, 1200, 500);
                check.Expect(taken && open && !ChatService.IsTyping && worlds && m.Active.Draft == "abc",
                    $"G17 a click in the line types, one in the world leaves the text there (typing {open}, then {ChatService.IsTyping}, left '{m.Active.Draft}')");

                // When the player clicks in it again
                // Then they go on with that text; Escape leaves it
                ChatService.OnMouseButton(true, 1, 500, 1035); ChatService.OnMouseButton(false, 1, 500, 1035);
                bool again = ChatService.Edit.Text == "abc" && m.Active.Draft.Length == 0;
                ChatService.CloseChat(false);
                check.Expect(again && !ChatService.IsTyping && m.Active.Draft.Length == 0, "G18 a click goes on with it; Escape, with drafts off, drops it");

                // When the player clicks the channel button, then a channel
                // Then the list opens over the line, in the game's order, the pick is what the line sends on, and nobody types
                void ClickAt(int x, int y) { ChatService.OnMouseButton(true, 1, x, y); ChatService.OnMouseButton(false, 1, x, y); }
                ClickAt(30, 1035);
                bool list = m.ChannelListOpen && !ChatService.IsTyping;
                ClickAt(40, 948);
                check.Expect(list && !m.ChannelListOpen && !ChatService.IsTyping && m.SendChannel == Channel.Shout,
                    $"G19 the button opens the list alone, its top row is Shout (open {list}, now {m.SendChannel}, typing {ChatService.IsTyping})");

                // When a line is sent there, or on another channel by a slash command
                // Then the picked channel stays
                m.AfterSubmit(Channel.Shout, true, m.Stays);
                bool stays = m.SendChannel == Channel.Shout;
                m.AfterSubmit(Channel.Whisper, true, m.Stays);
                check.Expect(stays && m.SendChannel == Channel.Shout, $"G22 the picked channel stays after sending (now {m.SendChannel})");

                // When the list is open and the player presses Escape, or clicks in the world
                // Then it closes, and that click is the world's
                ClickAt(30, 1035);
                bool esc = m.ChannelListOpen && UiHost.DispatchKey(0x1B, 0) && !m.ChannelListOpen;  // not-an-offset: SDL Escape
                ClickAt(30, 1035);
                ChatService.NotePress(1200, 500);
                check.Expect(esc && !m.ChannelListOpen && !ChatService.OnMouseButton(true, 1, 1200, 500), $"G23 Escape or a click elsewhere closes the list (Escape {esc})");

                // Given the pointer over the world or the quickbar beside the line
                // Then nothing of the chat takes a click there
                check.Expect(!ChatService.OnMouseButton(true, 1, 900, 1000) && !ChatService.OnMouseButton(true, 1, 900, 1060), "G20 clicks around the line are the game's");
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
