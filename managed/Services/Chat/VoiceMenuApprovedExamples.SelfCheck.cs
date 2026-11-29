using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;
using static CX.Services.Chat.ChatExamplesKit;

namespace CX.Services.Chat;

/// <summary>Approved examples QC1 to QC12 of the voice command menu V opens, driven through the menu's frame, the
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
        }
        finally
        {
            ChatService.UseLayout(was);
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

    private static bool OverChat(VoicePanel p) => p.X == ChatX && p.Y == ChatY && p.W == ChatW;

    // Given the CX chatbox is on and the voice menu is set to over the chat window
    // When the player presses V in an area
    // Then the voice command list, each entry with its letter, fades in over the top of the main chat window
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
        check.Expect(OverChat(p) && p.Y + p.H <= ChatY + ChatH, $"QC1 the list sits over the top of the main chat window ({p.X},{p.Y} {p.W}x{p.H})");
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
        int x = (int)(p.X + 40f), y = (int)(p.Y + p.H - 10f);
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
    // Then the menu stays over the top of the main chat window
    private static void FollowsMainWindow(Checker check, VoiceMenuKit kit, GlyphAtlas atlas)
    {
        kit.PressV();
        kit.Frames(atlas, 0, 400);
        ChatWindow main = ChatService.MainWindow!;
        main.X = 700f; main.Y = 120f; main.W = 520f; main.H = 380f;
        kit.Frame(416, atlas);
        VoicePanel p = VoiceMenu.Panel;
        check.Expect(p.X == 700f && p.Y == 120f && p.W == 520f, $"QC6 the menu follows the main chat window ({p.X},{p.Y} {p.W})");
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
}
