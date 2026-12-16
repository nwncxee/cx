using System;
using CX.Framework;
using CX.Services.Chat;
using CX.Services.Chat.Core;
using CX.Ui;

namespace CX.Services.Quickbar;

public sealed unsafe partial class QuickbarService
{
    /// <summary>A chat window of one All tab at (0, 0), 400x300: its tab bar past the tab is the move handle at
    /// (250, 5), its corner grip at (398, 298).</summary>
    internal static ChatWindow GridTestWindow() => new(0, 0, 400, 300, new[] { new Tab("All", 0xffffffff) });

    /// <summary>Runs <paramref name="act"/> with Snap windows to a grid on at 25px and <paramref name="win"/> as the
    /// only chat window, then puts the stored settings and the chat layout back.</summary>
    internal static void WithSnapGrid(ChatWindow win, Action act)
    {
        string[] keys = { "ui.snap", "ui.gridpx" };
        string?[] stored = new string?[keys.Length], raw = new string?[keys.Length];
        for (int i = 0; i < keys.Length; i++) { stored[i] = KnobGroup.Find(keys[i])?.FormatStored(); raw[i] = Settings.Raw(keys[i]); }
        ChatLayout? was = ChatService.UseLayout(new ChatLayout(win));
        try
        {
            UiKnobs.Snap.Parse("1"); UiKnobs.GridPx.Parse("25");
            act();
        }
        finally
        {
            ChatService.UseLayout(was);
            for (int i = 0; i < keys.Length; i++)
            {
                if (stored[i] != null) KnobGroup.Find(keys[i])?.Parse(stored[i]!);
                if (raw[i] != null) Settings.Read(keys[i] + "=" + raw[i] + "\n"); else Settings.Forget(keys[i]);
            }
        }
    }

    /// <summary>Regression: the grid shows while a chat window is moved or resized with Snap on, as it did before the
    /// grid was hidden the rest of the time (approved examples E2 and E4, which already held where they landed).
    /// Oracle: whether the grid draws, against the hand-written expectation of each drag.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SnapGridSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "QuickbarService.SnapGrid.SelfCheck");

        // Given "Snap windows to a grid" is on
        // When the player drags a chat window by its tab bar
        // Then the grid shows while they drag
        ChatWindow moved = GridTestWindow();
        WithSnapGrid(moved, () =>
        {
            check.Expect(moved.MouseDown(250, 5), "E2 the press on the tab bar is the window's");
            moved.MouseMove(297, 28);
            check.Expect(WindowSnap.GridShown, "E2 the grid shows while a chat window is moved");
            moved.MouseUp(297, 28);
        });

        // Given "Snap windows to a grid" is on
        // When the player drags a chat window's corner grip
        // Then the grid shows while they drag
        ChatWindow sized = GridTestWindow();
        WithSnapGrid(sized, () =>
        {
            check.Expect(sized.MouseDown(398, 298), "E4 the press on the corner grip is the window's");
            sized.MouseMove(425, 311);
            check.Expect(WindowSnap.GridShown, "E4 the grid shows while a chat window is resized");
            sized.MouseUp(425, 311);
        });

        // Snap off: a drag shows no grid.
        ChatWindow off = GridTestWindow();
        WithSnapGrid(off, () =>
        {
            UiKnobs.Snap.Parse("0");
            off.MouseDown(250, 5);
            off.MouseMove(297, 28);
            check.Expect(!WindowSnap.GridShown, "with Snap off, a chat window drag shows no grid");
            off.MouseUp(297, 28);
        });

        // No chat layout yet (before the first frame): no grid.
        WithSnapGrid(GridTestWindow(), () =>
        {
            ChatLayout? was = ChatService.UseLayout(null);
            check.Expect(!WindowSnap.GridShown, "with no chat layout, no grid is drawn");
            ChatService.UseLayout(was);
        });

        if (check.Ok) log.Info("QuickbarService.SnapGrid.SelfCheck: passed");
    }
}
