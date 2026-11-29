using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>Approved examples QC1 to QC31 of the voice command menu V opens, driven through the menu's frame, the
/// framework's pointer and key routes and a fake of the engine's menu (<see cref="VoiceMenuKit"/>). Oracle: the fake
/// menu's hand-written rows, a main chat window at 100,400 sized 400 x 300, and a 1920 x 1080 screen.</summary>
internal static class VoiceMenuApprovedExamples
{
    private const float ChatX = 100f, ChatY = 400f, ChatW = 400f, ChatH = 300f, ScreenW = 1920f, ScreenH = 1080f;
    /// <summary>The SDL keycodes the examples press.</summary>
    private const uint Esc = 0x1B, KeyV = 0x76, KeyQ = 0x71;   // not-an-offset: SDL key codes
    /// <summary>The root list as the kit atlas draws it: each row's letter, then its text (the colon has no glyph).</summary>
    private static readonly string[] RootRows = { "ccombat", "ssocial" };
    private static readonly string[] CombatRows = { "aattack", "hheal" };
    /// <summary>The floating window's title as the kit atlas draws it: its lower-case letters.</summary>
    private const string TitleRow = "oicecommands";

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "VoiceMenuApprovedExamples.SelfCheck");
        ChatLayout was = ChatService.UseLayout(new ChatLayout(Window(ChatX, ChatY, ChatW, ChatH)));
        try
        {
            VoiceMenuKit.Run(check, "QC1", OpensOverChat);
            VoiceMenuKit.Run(check, "QC2", CategoryReplacesList);
            VoiceMenuKit.Run(check, "QC3", VoiceLineFadesOut);
            VoiceMenuKit.Run(check, "QC4", ClickIsLetter);
            VoiceMenuKit.Run(check, "QC5", OtherKeyFadesOut);
            VoiceMenuKit.Run(check, "QC6", FollowsMainWindow);
            VoiceMenuKit.Run(check, "QC7", StaysWhileLinesArrive);
            VoiceMenuKit.Run(check, "QC8", FloatingOpensMidScreen);
            VoiceMenuKit.Run(check, "QC9", DragPlacesFloating);
            VoiceMenuKit.Run(check, "QC10", FloatingFadesLikeOverlay);
            VoiceMenuKit.Run(check, "QC11", SpotSurvivesModeSwitch);
            VoiceMenuKit.Run(check, "QC12", HidesWithInterface);
            VoiceMenuKit.Run(check, "QC15", EdgeWidens);
            VoiceMenuKit.Run(check, "QC16", NarrowsToLongestLine);
            VoiceMenuKit.Run(check, "QC17", LongerListShowsWhole);
            VoiceMenuKit.Run(check, "QC18", WidensToScreenEdge);
            VoiceMenuKit.Run(check, "QC19", WidthIsKept);
            VoiceMenuKit.Run(check, "QC20", GrowsUp);
            VoiceMenuKit.Run(check, "QC21", GrowingUpStaysOnScreen);
            VoiceMenuKit.Run(check, "QC22", OverChatIgnoresOwnWindow);
            VoiceMenuKit.Run(check, "QC23", EightyPercent);
            VoiceMenuKit.Run(check, "QC24", SmallChatShowsWhole);
            VoiceMenuKit.Run(check, "QC25", ChatBehindDimmed);
            VoiceMenuKit.Run(check, "QC26", DimFadesWithMenu);
            VoiceMenuKit.Run(check, "QC28", DimHidesWithInterface);
            VoiceMenuKit.Run(check, "QC29", TallListScrolls);
            VoiceMenuKit.Run(check, "QC30", ScrollStopsAtEnds);
            VoiceMenuKit.Run(check, "QC31", NewListAtTop);
        }
        finally
        {
            ChatService.UseLayout(was);
            ChatService.DropLines();
        }
        log.Info(check.Ok ? "VoiceMenuApprovedExamples.SelfCheck: passed" : "VoiceMenuApprovedExamples.SelfCheck: FAILED");
    }

    private static string Show(List<string> rows) => "[" + string.Join(",", rows) + "]";

    private static bool Same(List<string> rows, params string[] want)
    {
        if (rows.Count != want.Length) return false;
        for (int i = 0; i < want.Length; i++) if (rows[i] != want[i]) return false;
        return true;
    }

    /// <summary>The menu's middle is the main chat window's middle.</summary>
    private static bool Centred(VoicePanel p)
    {
        ChatWindow m = ChatService.MainWindow!;
        return MathF.Abs(p.X + p.W / 2f - (m.X + m.W / 2f)) <= 0.5f && MathF.Abs(p.Y + p.H / 2f - (m.Y + m.H / 2f)) <= 0.5f;
    }

    /// <summary>Centred on the main chat window at 80% of its width and height.</summary>
    private static bool OverChat(VoicePanel p)
    {
        ChatWindow m = ChatService.MainWindow!;
        return Centred(p) && p.W == MathF.Round(m.W * 0.8f) && p.H == MathF.Round(m.H * 0.8f);
    }

    // Given the CX chatbox is on and the voice menu is set to over the chat window
    // When the player presses V in an area
    // Then the voice command list, each entry with its letter, fades in centred on the main chat window
    // And the stock voice panel does not show
    private static void OpensOverChat(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.Frames(atlas, 0, 32);
        kit.PressV();
        kit.Frame(48, atlas);
        float first = VoiceMenu.Panel.Alpha;
        kit.Frames(atlas, 64, 600);
        VoicePanel p = VoiceMenu.Panel;
        var rows = VoiceMenuKit.Rows(atlas);
        check.Expect(Same(rows, RootRows), $"QC1 the list shows each entry with its letter {Show(rows)}");
        check.Expect(first > 0f && first < 1f && p.Alpha == 1f, $"QC1 the list fades in (first frame {first}, later {p.Alpha})");
        check.Expect(Centred(p), $"QC1 the list sits centred on the main chat window ({p.X},{p.Y} {p.W}x{p.H})");
        check.Expect(kit.HiddenPanels.Count == 1 && kit.HiddenPanels[0] == kit.Qc.Panel.Ptr, "QC1 the stock voice panel is hidden");
    }

    // Given the voice menu is open at its first list
    // When the player presses the letter of a category
    // Then the list shows that category's commands in its place
    private static void CategoryReplacesList(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        kit.Enter(kit.Combat);
        kit.Frame(416, atlas);
        var rows = VoiceMenuKit.Rows(atlas);
        check.Expect(Same(rows, CombatRows) && VoiceMenu.Panel.Alpha == 1f, $"QC2 the category's commands replace the list {Show(rows)}");
    }

    // Given the voice menu shows a category's commands
    // When the player presses the letter of a command
    // Then the player's character speaks that voice line
    // And the menu fades out
    private static void VoiceLineFadesOut(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        kit.Enter(kit.Combat);
        kit.Frame(416, atlas);
        check.Expect(!UiHost.DispatchKey('a', 0), "QC3 the command's letter reaches the game, which speaks the line");
        kit.Close();
        kit.Frame(432, atlas);
        float mid = VoiceMenu.Panel.Alpha;
        kit.Frames(atlas, 448, 800);
        check.Expect(mid > 0f && mid < 1f && VoiceMenu.Panel.Alpha == 0f, $"QC3 the menu fades out ({mid}, then {VoiceMenu.Panel.Alpha})");
    }

    // Given the voice menu is open
    // When the player clicks an entry
    // Then the same happens as when they press that entry's letter
    private static void ClickIsLetter(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        VoicePanel p = VoiceMenu.Panel;
        int x = (int)(p.X + 40f), y = (int)(p.Y + p.H / 2f + 10f);
        bool took = UiHost.DispatchMouseButton(true, UiInputService.SdlButtonLeft, x, y);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, x, y);
        check.Expect(took && kit.Selected.Count == 1 && kit.Selected[0] == 2,
                     $"QC4 a click on social picks it as its letter would (took {took}, picked {string.Join(",", kit.Selected)})");
    }

    // Given the voice menu is open
    // When the player presses a key that is no entry's letter, Escape included
    // Then the menu fades out and the character says nothing
    private static void OtherKeyFadesOut(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        var under = new UiInputService.EscUnder(false, false, IntPtr.Zero);
        bool esc = UiInputService.PumpKeyDown(Esc, 0, under) || UiInputService.RouteKeyDown(Esc, 0, false, under);
        bool q = UiInputService.PumpKeyDown(KeyQ, 0, under) || UiInputService.RouteKeyDown(KeyQ, 0, false, under);
        check.Expect(!esc && !q, $"QC5 Escape and another key reach the game's menu, which closes it (Esc taken {esc}, q taken {q})");
        check.Expect(VoiceMenu.Panel.Alpha == 1f, "QC5 the menu was shown before the key");
        kit.Close();
        kit.Frames(atlas, 416, 800);
        check.Expect(VoiceMenu.Panel.Alpha == 0f && kit.Selected.Count == 0, "QC5 the menu fades out and nothing is picked");
    }

    // Given the voice menu is open over the chat window
    // When the player moves or resizes the main chat window
    // Then the menu stays centred on the main chat window and keeps its size in proportion to it
    private static void FollowsMainWindow(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        ChatWindow main = ChatService.MainWindow!;
        main.X = 700f; main.Y = 120f; main.W = 520f; main.H = 380f;
        kit.Frame(416, atlas);
        VoicePanel p = VoiceMenu.Panel;
        bool kept = Centred(p) && p.W / main.W == 0.8f && p.H / main.H == 0.8f;
        check.Expect(kept, $"QC6 the menu stays centred and in proportion ({p.X},{p.Y} {p.W}x{p.H} on 700,120 520x380)");
        main.X = ChatX; main.Y = ChatY; main.W = ChatW; main.H = ChatH;
    }

    // Given the voice menu is open over the chat window
    // When chat lines arrive
    // Then the menu stays where it is and keeps its entries
    private static void StaysWhileLinesArrive(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        for (int i = 0; i < 30; i++) ChatService.EchoLocal("line " + i);
        kit.Frames(atlas, 416, 600);
        VoicePanel p = VoiceMenu.Panel;
        var rows = VoiceMenuKit.Rows(atlas);
        check.Expect(OverChat(p) && Same(rows, RootRows) && p.Alpha == 1f, $"QC7 the menu keeps its place and entries {Show(rows)} at {p.X},{p.Y}");
    }

    // Given the voice menu is set to its own window and the player has never moved it
    // When the player presses V
    // Then the menu opens in the middle of the screen
    private static void FloatingOpensMidScreen(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.Voice.Parse("1");
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        VoicePanel p = VoiceMenu.Panel;
        float cx = p.X + p.W / 2f, cy = p.Y + p.H / 2f;
        var rows = VoiceMenuKit.Rows(atlas);
        check.Expect(MathF.Abs(cx - ScreenW / 2f) <= 1f && MathF.Abs(cy - ScreenH / 2f) <= 1f && p.Alpha == 1f,
                     $"QC8 the menu opens in the middle of the screen (centre {cx},{cy})");
        check.Expect(Same(rows, TitleRow, RootRows[0], RootRows[1]), $"QC8 it is its own window, titled, with the list {Show(rows)}");
    }

    /// <summary>Drag the floating menu by its title by (<paramref name="dx"/>, <paramref name="dy"/>) through the pointer route.</summary>
    private static bool Drag(VoicePanel p, int dx, int dy)
    {
        int x = (int)(p.X + 30f), y = (int)(p.Y + 4f);
        bool took = UiHost.DispatchMouseButton(true, UiInputService.SdlButtonLeft, x, y);
        UiHost.DispatchMouseMotion(x + dx / 2, y + dy / 2);
        UiHost.DispatchMouseMotion(x + dx, y + dy);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, x + dx, y + dy);
        return took;
    }

    // Given the voice menu is open in its own window
    // When the player drags it by its title to another part of the screen
    // Then it follows the pointer there
    // And the next time the player presses V it opens where they left it, after a restart too
    private static void DragPlacesFloating(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.Voice.Parse("1");
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        VoicePanel p = VoiceMenu.Panel;
        float x0 = p.X, y0 = p.Y;
        bool took = Drag(p, -500, -300);
        kit.Frame(416, atlas);
        check.Expect(took && p.X == x0 - 500f && p.Y == y0 - 300f, $"QC9 the menu follows the pointer ({x0},{y0} to {p.X},{p.Y})");
        check.Expect(ChatKnobs.VoicePlaced.V && ChatKnobs.VoiceX.V == x0 - 500f && ChatKnobs.VoiceY.V == y0 - 300f
                     && ChatKnobs.VoiceX.Persisted && ChatKnobs.VoiceY.Persisted && ChatKnobs.VoicePlaced.Persisted,
                     $"QC9 the spot is saved in the settings ({ChatKnobs.VoiceX.V},{ChatKnobs.VoiceY.V})");
        kit.Close();
        kit.Frames(atlas, 432, 800);
        kit.PressV();
        kit.Frames(atlas, 816, 1200);
        check.Expect(p.X == x0 - 500f && p.Y == y0 - 300f && p.Alpha == 1f, $"QC9 the next V opens it where it was left ({p.X},{p.Y})");
    }

    /// <summary>The panel's alpha at each frame from open to 200 ms after, then from close to 200 ms after.</summary>
    private static List<float> FadeCurve(VoiceMenuKit kit, GlyphAtlas atlas)
    {
        var a = new List<float>();
        kit.Frame(0, atlas);
        kit.PressV();
        for (long t = 16; t <= 400; t += 16) { kit.Frame(t, atlas); if (t <= 200) a.Add(VoiceMenu.Panel.Alpha); }
        kit.Close();
        for (long t = 416; t <= 800; t += 16) { kit.Frame(t, atlas); if (t <= 616) a.Add(VoiceMenu.Panel.Alpha); }
        return a;
    }

    // Given the voice menu is set to its own window
    // When the player opens it and then closes it
    // Then it fades in and fades out the way the overlay does
    private static void FloatingFadesLikeOverlay(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        List<float> overlay = FadeCurve(kit, atlas);
        ChatKnobs.Voice.Parse("1");
        List<float> floating = FadeCurve(kit, atlas);
        bool same = overlay.Count == floating.Count;
        for (int i = 0; same && i < overlay.Count; i++) same = overlay[i] == floating[i];
        bool fades = overlay.Exists(a => a > 0f && a < 1f) && overlay.Contains(1f) && overlay[^1] == 0f;
        check.Expect(same && fades, $"QC10 the floating menu fades as the overlay does ({string.Join(" ", floating)})");
    }

    // Given the player has placed the floating menu somewhere
    // When they set the voice menu to over the chat window and then back to its own window
    // Then the menu opens at the spot they placed it
    private static void SpotSurvivesModeSwitch(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.Voice.Parse("1");
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        VoicePanel p = VoiceMenu.Panel;
        Drag(p, 400, 250);
        kit.Frame(416, atlas);
        float sx = p.X, sy = p.Y;
        kit.Close();
        kit.Frames(atlas, 432, 800);
        ChatKnobs.Voice.Parse("0");
        kit.PressV();
        kit.Frames(atlas, 816, 1200);
        bool over = OverChat(p);
        kit.Close();
        kit.Frames(atlas, 1216, 1600);
        ChatKnobs.Voice.Parse("1");
        kit.PressV();
        kit.Frames(atlas, 1616, 2000);
        check.Expect(over && p.X == sx && p.Y == sy && (sx, sy) != (0f, 0f), $"QC11 back in its own window it opens at {sx},{sy} (now {p.X},{p.Y}, overlay {over})");
    }

    // Given the voice menu is open
    // When the player hides the interface with H, or a cutscene hides it
    // Then the menu hides with it
    // And it is back, still open, when the interface shows again
    private static void HidesWithInterface(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        VoicePanel p = VoiceMenu.Panel;
        int x = (int)(p.X + 40f), y = (int)(p.Y + 10f);
        kit.Frame(416, atlas, hidden: true);
        bool gone = p.Alpha == 0f && UiHost.HitTest(x, y) == null;
        kit.Frames(atlas, 432, 800);
        var rows = VoiceMenuKit.Rows(atlas);
        check.Expect(gone, $"QC12 the menu hides with the interface (alpha {p.Alpha})");
        check.Expect(p.Alpha == 1f && Same(rows, RootRows) && UiHost.HitTest(x, y) != null, $"QC12 it is back, still open {Show(rows)}");
    }

    /// <summary>Each drawn row's left and right edge, top to bottom.</summary>
    private static List<(float X0, float X1)> RowSpans(GlyphAtlas atlas)
    {
        var rows = new SortedDictionary<float, (float, float)>();
        foreach (var q in Quads(VoiceMenu.Panel.Build(atlas)))
        {
            if (Letter(q) == '\0') continue;
            rows[q.Y1] = rows.TryGetValue(q.Y1, out var s) ? (MathF.Min(s.Item1, q.X0), MathF.Max(s.Item2, q.X1)) : (q.X0, q.X1);
        }
        return new List<(float, float)>(rows.Values);
    }

    /// <summary>Drag the floating menu's right edge by <paramref name="dx"/> through the pointer route.</summary>
    private static bool EdgeDrag(VoicePanel p, int dx)
    {
        int x = (int)(p.X + p.W) - 2, y = (int)(p.Y + p.H / 2f);
        bool took = UiHost.DispatchMouseButton(true, UiInputService.SdlButtonLeft, x, y);
        UiHost.DispatchMouseMotion(x + dx / 2, y);
        UiHost.DispatchMouseMotion(x + dx, y);
        UiHost.DispatchMouseButton(false, UiInputService.SdlButtonLeft, x + dx, y);
        return took;
    }

    /// <summary>Open the menu in its own window and let it fade in.</summary>
    private static VoicePanel OpenFloating(VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.Voice.Parse("1");
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        return VoiceMenu.Panel;
    }

    private static bool Inside(VoicePanel p, List<(float X0, float X1)> spans) => spans.TrueForAll(s => s.X0 >= p.X && s.X1 <= p.X + p.W);

    // Given the voice menu is open in its own window
    // When the player drags its right edge outward
    // Then the window gets wider and its lines stay where they were
    private static void EdgeWidens(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        VoicePanel p = OpenFloating(kit, atlas);
        float x0 = p.X, w0 = p.W;
        var before = RowSpans(atlas);
        bool took = EdgeDrag(p, 200);
        kit.Frame(416, atlas);
        var after = RowSpans(atlas);
        bool still = before.Count == after.Count && before.TrueForAll(s => after.Contains(s));
        check.Expect(took && p.X == x0 && p.W == w0 + 200f && still && kit.Selected.Count == 0,
                     $"QC15 the window widens by the drag and its lines stay ({w0} to {p.W}, x {x0} to {p.X}, lines kept {still})");
    }

    // Given the voice menu is open in its own window
    // When the player drags its right edge in past its longest line
    // Then the window stops where that line still shows whole
    private static void NarrowsToLongestLine(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        VoicePanel p = OpenFloating(kit, atlas);
        float w0 = p.W;
        EdgeDrag(p, 200);
        kit.Frame(416, atlas);
        float wide = p.W;
        EdgeDrag(p, -1000);
        kit.Frame(432, atlas);
        check.Expect(wide == w0 + 200f && p.W == w0 && Inside(p, RowSpans(atlas)), $"QC16 the window stops at its longest line ({wide} to {p.W}, fit {w0})");
    }

    // Given the player narrowed the window to fit the top list
    // When they open a category with a longer line
    // Then the window widens to show that line whole, and the next list is back at the player's width
    private static void LongerListShowsWhole(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        VoicePanel p = OpenFloating(kit, atlas);
        EdgeDrag(p, 200);
        kit.Frame(416, atlas);
        EdgeDrag(p, -1000);
        kit.Frame(432, atlas);
        float mine = p.W;
        kit.Enter(kit.Social);
        kit.Frame(448, atlas);
        bool whole = p.W > mine && Inside(p, RowSpans(atlas));
        float social = p.W;
        kit.Enter(kit.Combat);
        kit.Frame(464, atlas);
        check.Expect(whole, $"QC17 the longer line shows whole ({mine} to {social})");
        check.Expect(p.W == mine && ChatKnobs.VoiceW.V == mine, $"QC17 the next list is back at the player's width ({p.W}, saved {ChatKnobs.VoiceW.V}, theirs {mine})");
    }

    // Given the voice menu is open in its own window
    // When the player drags its right edge past the edge of the screen
    // Then the window stops at the edge of the screen
    private static void WidensToScreenEdge(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        VoicePanel p = OpenFloating(kit, atlas);
        float x0 = p.X;
        EdgeDrag(p, 5000);
        kit.Frame(416, atlas);
        check.Expect(p.X == x0 && p.X + p.W == ScreenW, $"QC18 the window stops at the screen edge ({p.X} + {p.W})");
    }

    // Given the player widened the window
    // When they restart the game and press V
    // Then the menu opens at that width
    private static void WidthIsKept(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        VoicePanel p = OpenFloating(kit, atlas);
        EdgeDrag(p, 150);
        kit.Frame(416, atlas);
        float wide = p.W;
        bool saved = ChatKnobs.VoiceW.Persisted && ChatKnobs.VoiceW.V == wide;
        kit.Close();
        kit.Frames(atlas, 432, 800);
        VoiceMenu.Reset();
        ChatKnobs.VoiceW.Parse(ChatKnobs.VoiceW.FormatStored());
        kit.PressV();
        kit.Frames(atlas, 816, 1200);
        check.Expect(saved && p.W == wide && p.Alpha == 1f, $"QC19 the menu opens at the width it was given ({wide}, now {p.W}, saved {saved})");
    }

    // Given the menu is set to grow up and the player placed it low on the screen
    // When they open a category with more lines than the list before
    // Then its bottom edge stays where it was and the window grows upward
    private static void GrowsUp(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.VoiceGrow.Parse("1");
        VoicePanel p = OpenFloating(kit, atlas);
        Drag(p, 0, (int)(1000f - (p.Y + p.H)));
        kit.Frame(416, atlas);
        float bottom = p.Y + p.H, h0 = p.H;
        kit.Enter(kit.Social);
        kit.Frame(432, atlas);
        check.Expect(p.H > h0 && p.Y + p.H == bottom, $"QC20 the bottom edge stays and the window grows up (bottom {bottom} to {p.Y + p.H}, height {h0} to {p.H})");
    }

    // Given the menu is set to grow up and the player placed it near the top of the screen
    // When a list too tall to fit above opens
    // Then the window moves down only as far as it must to stay on screen
    private static void GrowingUpStaysOnScreen(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.VoiceGrow.Parse("1");
        VoicePanel p = OpenFloating(kit, atlas);
        Drag(p, 0, (int)(20f - p.Y));
        kit.Frame(416, atlas);
        float y0 = p.Y, h0 = p.H;
        kit.Enter(kit.Social);
        kit.Frame(432, atlas);
        check.Expect(y0 == 20f && p.H - h0 > y0 && p.Y == 0f, $"QC21 the window moves down only to the screen's top ({y0} to {p.Y}, height {h0} to {p.H})");
    }

    /// <summary>Open the menu over the chat window and let it fade in.</summary>
    private static VoicePanel OpenOver(VoiceMenuKit kit, GlyphAtlas atlas, float vpH = ScreenH)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400, vpH: vpH);
        return VoiceMenu.Panel;
    }

    /// <summary>Move the main chat window and keep the frame that follows it.</summary>
    private static void PlaceMain(float x, float y, float w, float h)
    {
        ChatWindow m = ChatService.MainWindow!;
        m.X = x; m.Y = y; m.W = w; m.H = h;
    }

    private static void RestoreMain() => PlaceMain(ChatX, ChatY, ChatW, ChatH);

    // Given the menu is set to show over the chat window, with a width and the grow-up choice set for its own window
    // When the player presses V
    // Then it takes its size from the chat window and stays centred on it, and its edge cannot be dragged
    private static void OverChatIgnoresOwnWindow(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        ChatKnobs.VoiceW.Parse("812");
        ChatKnobs.VoiceGrow.Parse("1");
        ChatKnobs.VoicePlaced.Parse("1");
        ChatKnobs.VoiceX.Parse("50");
        ChatKnobs.VoiceY.Parse("60");
        ChatKnobs.VoiceBottom.Parse("900");
        VoicePanel p = OpenOver(kit, atlas);
        bool sized = OverChat(p);
        float w0 = p.W;
        EdgeDrag(p, 200);
        kit.Frame(416, atlas);
        check.Expect(sized && OverChat(p) && p.W == w0 && ChatKnobs.VoiceW.V == 812f,
                     $"QC22 its size is the chat window's and its edge does not drag ({p.X},{p.Y} {w0} to {p.W}, saved {ChatKnobs.VoiceW.V})");
    }

    // Given a main chat window big enough for the list
    // When the player presses V
    // Then the menu is 80% of the chat window's width and 80% of its height
    private static void EightyPercent(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        VoicePanel p = OpenOver(kit, atlas);
        check.Expect(p.W == ChatW * 0.8f && p.H == ChatH * 0.8f && Centred(p), $"QC23 the menu is 80% of the chat window ({p.W}x{p.H} of {ChatW}x{ChatH})");
        var spans = RowSpans(atlas);
        var glyphs = Quads(p.Build(atlas)).FindAll(q => Letter(q) != '\0');
        float top = float.MaxValue, bottom = float.MinValue, left = float.MaxValue, right = float.MinValue;
        foreach (var q in glyphs) { top = MathF.Min(top, q.Y0); bottom = MathF.Max(bottom, q.Y1); left = MathF.Min(left, q.X0); right = MathF.Max(right, q.X1); }
        float end = float.MinValue;   // the last letter's advance ends the line: the kit atlas advances every letter 40
        foreach (var q in glyphs) end = MathF.Max(end, q.X0 + 40f);
        bool middle = spans.Count == 2 && MathF.Abs(top - p.Y - (p.Y + p.H - bottom)) <= atlas.LineHeight
                      && MathF.Abs(left - p.X - (p.X + p.W - end)) <= 1f;
        check.Expect(middle, $"QC23 the lines sit in the middle of the box (rows {top}..{bottom}, {left}..{end} in {p.X},{p.Y} {p.W}x{p.H})");
    }

    // Given a main chat window so small that 80% of it cannot hold the list
    // When the player presses V
    // Then the menu grows until every line shows whole, still centred on the chat window and still on the screen
    private static void SmallChatShowsWhole(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        PlaceMain(900f, 500f, 100f, 40f);
        VoicePanel p = OpenOver(kit, atlas);
        var rows = VoiceMenuKit.Rows(atlas);
        bool root = Same(rows, RootRows) && Inside(p, RowSpans(atlas)) && p.W > 80f && p.H > 32f && Centred(p);
        kit.Enter(kit.Social);
        kit.Frame(416, atlas);
        bool social = VoiceMenuKit.Rows(atlas).Count == 4 && Inside(p, RowSpans(atlas)) && Centred(p);
        check.Expect(root && social, $"QC24 the menu grows to show every line, centred ({p.X},{p.Y} {p.W}x{p.H}, root {root}, social {social})");
        kit.Close();
        kit.Frames(atlas, 432, 800);
        PlaceMain(1880f, 1060f, 40f, 20f);
        kit.PressV();
        kit.Frames(atlas, 816, 1200);
        bool onScreen = p.X >= 0f && p.Y >= 0f && p.X + p.W <= ScreenW && p.Y + p.H <= ScreenH && Inside(p, RowSpans(atlas));
        check.Expect(onScreen, $"QC24 near the screen's corner it stays on the screen ({p.X},{p.Y} {p.W}x{p.H})");
        RestoreMain();
    }

    /// <summary>The quads the menu builds this frame, in draw order, each with its colour and alpha.</summary>
    internal static List<(Quad Q, float R, float G, float B, float A)> Painted(GlyphAtlas atlas)
    {
        ReadOnlySpan<float> v = VoiceMenu.Panel.Build(atlas);
        List<Quad> quads = Quads(v);
        ReadOnlySpan<QuadVerts> verts = MemoryMarshal.Cast<float, QuadVerts>(v);
        var painted = new List<(Quad, float, float, float, float)>(quads.Count);
        for (int i = 0; i < quads.Count; i++) { ShadedVertex s = verts[i][0]; painted.Add((quads[i], s.R, s.G, s.B, s.A)); }
        return painted;
    }

    /// <summary>The index of the dark see-through quad over the whole main chat window, or -1; its alpha in <paramref name="a"/>.</summary>
    internal static int DimAt(List<(Quad Q, float R, float G, float B, float A)> painted, out float a)
    {
        ChatWindow m = ChatService.MainWindow!;
        for (int i = 0; i < painted.Count; i++)
        {
            var (q, r, g, b, al) = painted[i];
            if (!q.Glyph && q.X0 <= m.X && q.Y0 <= m.Y && q.X1 >= m.X + m.W && q.Y1 >= m.Y + m.H && r + g + b < 0.6f && al > 0f && al < 1f)
            { a = al; return i; }
        }
        a = 0f;
        return -1;
    }

    // Given the voice menu is set to over the chat window
    // When the menu opens
    // Then the main chat window behind it is dimmed, and the menu itself is not
    private static void ChatBehindDimmed(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        VoicePanel p = OpenOver(kit, atlas);
        var painted = Painted(atlas);
        int dim = DimAt(painted, out float a);
        int bg = painted.FindIndex(x => !x.Q.Glyph && x.Q.X0 == p.X && x.Q.Y0 == p.Y && x.Q.X1 == p.X + p.W && x.Q.Y1 == p.Y + p.H);
        check.Expect(dim >= 0 && bg > dim, $"QC25 the chat window is dimmed under the menu (dim quad {dim} at alpha {a}, menu {bg})");
    }

    // Given the voice menu is open over the chat window
    // When it fades out
    // Then the dimming fades out with it and the chat window looks as it did before V
    private static void DimFadesWithMenu(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        float before = VoiceMenu.Panel.Alpha;
        VoicePanel p = OpenOver(kit, atlas);
        DimAt(Painted(atlas), out float full);
        kit.Close();
        kit.Frame(432, atlas);
        bool mid = DimAt(Painted(atlas), out float a) >= 0 && p.Alpha > 0f && p.Alpha < 1f;
        float shown = a * p.Alpha;
        kit.Frames(atlas, 448, 800);
        check.Expect(before == 0f && full > 0f && mid && shown > 0f && shown < full && p.Alpha == 0f,
                     $"QC26 the dimming fades with the menu (full {full}, mid {shown}, menu {p.Alpha})");
    }

    // Given the voice menu is open over the chat window
    // When the player hides the interface with H
    // Then the dimming goes with the menu, and both are back when the interface shows again
    private static void DimHidesWithInterface(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        VoicePanel p = OpenOver(kit, atlas);
        bool dimmed = DimAt(Painted(atlas), out _) >= 0;
        kit.Frame(416, atlas, hidden: true);
        bool gone = p.Alpha == 0f;
        kit.Frames(atlas, 432, 800);
        bool back = p.Alpha == 1f && DimAt(Painted(atlas), out _) >= 0 && Same(VoiceMenuKit.Rows(atlas), RootRows);
        check.Expect(dimmed && gone && back, $"QC28 the dimming hides with the menu and comes back (dimmed {dimmed}, gone {gone}, back {back})");
    }

    /// <summary>Turn the wheel <paramref name="notches"/> times over the menu, down when negative, with a frame after each.</summary>
    private static void Wheel(VoiceMenuKit kit, GlyphAtlas atlas, int notches, long ms, float vpH)
    {
        VoicePanel p = VoiceMenu.Panel;
        UiHost.DispatchMouseMotion((int)(p.X + 40f), (int)(p.Y + p.H / 2f));
        for (int i = 0; i < Math.Abs(notches); i++)
        {
            UiHost.DispatchMouseWheel(Math.Sign(notches));
            kit.Frame(ms + 16 * i, atlas, vpH: vpH);
        }
    }

    private const string Hello = "ghello", Goodbye = "bgoodbyeeveryoneandfarewelltoallofyouhere", Yes = "yyes", No = "nno";

    // Given the voice menu holds more lines than fit on the screen, over the chat window or in its own window
    // When the player turns the mouse wheel over the menu
    // Then its lines scroll to show the rest, and the menu itself stays where it is
    private static void TallListScrolls(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        const float overH = 52f, ownH = 84f;   // the screen holds two lines, over the chat window and in its own window
        PlaceMain(0f, 0f, 1900f, 40f);
        VoicePanel p = OpenOver(kit, atlas, overH);
        kit.Enter(kit.Social);
        kit.Frame(416, atlas, vpH: overH);
        var first = VoiceMenuKit.Rows(atlas);
        var at = (p.X, p.Y, p.W, p.H);
        Wheel(kit, atlas, -1, 432, overH);
        var next = VoiceMenuKit.Rows(atlas);
        check.Expect(Same(first, Hello, Goodbye) && Same(next, Goodbye, Yes) && (p.X, p.Y, p.W, p.H) == at,
                     $"QC29 over the chat window the lines scroll ({Show(first)} to {Show(next)}) and the menu stays ({at} to {p.X},{p.Y},{p.W},{p.H})");
        kit.Close();
        kit.Frames(atlas, 448, 800, vpH: overH);
        RestoreMain();
        ChatKnobs.Voice.Parse("1");
        kit.PressV();
        kit.Frames(atlas, 816, 1200, vpH: ownH);
        kit.Enter(kit.Social);
        kit.Frame(1216, atlas, vpH: ownH);
        first = VoiceMenuKit.Rows(atlas);
        at = (p.X, p.Y, p.W, p.H);
        Wheel(kit, atlas, -1, 1232, ownH);
        next = VoiceMenuKit.Rows(atlas);
        check.Expect(Same(first, TitleRow, Hello, Goodbye) && Same(next, TitleRow, Goodbye, Yes) && (p.X, p.Y, p.W, p.H) == at,
                     $"QC29 in its own window the lines scroll ({Show(first)} to {Show(next)}) and the menu stays ({at} to {p.X},{p.Y},{p.W},{p.H})");
    }

    // Given the voice menu is scrolled to its last line
    // When the player keeps turning the wheel down
    // Then it stays at its last line, and turned up past the first line it stays at the first
    private static void ScrollStopsAtEnds(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        const float vpH = 52f;
        PlaceMain(0f, 0f, 1900f, 40f);
        OpenOver(kit, atlas, vpH);
        kit.Enter(kit.Social);
        kit.Frame(416, atlas, vpH: vpH);
        Wheel(kit, atlas, -2, 432, vpH);
        var last = VoiceMenuKit.Rows(atlas);
        Wheel(kit, atlas, -5, 480, vpH);
        var past = VoiceMenuKit.Rows(atlas);
        Wheel(kit, atlas, 9, 600, vpH);
        var top = VoiceMenuKit.Rows(atlas);
        check.Expect(Same(last, Yes, No) && Same(past, Yes, No) && Same(top, Hello, Goodbye),
                     $"QC30 the scroll stops at the last and the first line ({Show(last)}, {Show(past)}, {Show(top)})");
        RestoreMain();
    }

    // Given the voice menu is scrolled down
    // When the player opens a category
    // Then its list shows from its first line
    private static void NewListAtTop(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        const float vpH = 32f;   // the screen holds one line, so the next list scrolls too
        PlaceMain(0f, 0f, 1900f, 40f);
        OpenOver(kit, atlas, vpH);
        kit.Enter(kit.Social);
        kit.Frame(416, atlas, vpH: vpH);
        Wheel(kit, atlas, -2, 432, vpH);
        var scrolled = VoiceMenuKit.Rows(atlas);
        kit.Enter(kit.Combat);
        kit.Frame(480, atlas, vpH: vpH);
        var opened = VoiceMenuKit.Rows(atlas);
        check.Expect(Same(scrolled, Yes) && Same(opened, "aattack"), $"QC31 the new list shows from its first line ({Show(scrolled)} then {Show(opened)})");
        RestoreMain();
    }
}
