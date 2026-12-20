using CX.Framework;
using CX.Services.Chat.Core;
using CX.Ui;

namespace CX.Services.Quickbar;

public sealed unsafe partial class QuickbarService
{
    /// <summary>The snap grid draws only while a window is being placed (approved examples E1, E3, E6).
    /// Oracle: whether the grid draws, against the hand-written expectation of each case.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SnapGridApprovedExamples(ExtenderLog log)
    {
        var check = new Checker(log, "SnapGridApprovedExamples.SelfCheck");

        // Given "Snap windows to a grid" is on
        // When the player enters the game and moves no window
        // Then no grid is drawn over the screen
        WithSnapGrid(GridTestWindow(), () =>
            check.Expect(!WindowSnap.GridShown, "E1 with Snap on and no window moving, no grid is drawn"));

        // Given "Snap windows to a grid" is on and the player is dragging a chat window
        // When they let go of it
        // Then the grid goes
        ChatWindow dragged = GridTestWindow();
        WithSnapGrid(dragged, () =>
        {
            dragged.MouseDown(250, 5);
            dragged.MouseMove(297, 28);
            dragged.MouseUp(297, 28);
            check.Expect(!dragged.Dragging && !WindowSnap.GridShown, $"E3 the grid goes when the window is let go: dragging={dragged.Dragging}");
        });

        // Given "Snap windows to a grid" is on
        // When the player drags a chat window's scrollbar
        // Then no grid shows
        ChatWindow scrolled = GridTestWindow();
        WithSnapGrid(scrolled, () =>
        {
            scrolled.ViewH = scrolled.H - ChatWindow.TabBarH; scrolled.ContentH = scrolled.ViewH * 3f;
            check.Expect(scrolled.ThumbRect(out float top, out _), "E6 the window has a scrollbar thumb");
            scrolled.MouseDown(scrolled.X + scrolled.W - 3, top + 2);
            scrolled.MouseMove(scrolled.X + scrolled.W - 3, top + 40);
            check.Expect(scrolled.ScrollDragging && !WindowSnap.GridShown, $"E6 dragging the scrollbar shows no grid: scrolling={scrolled.ScrollDragging}");
            scrolled.MouseUp(0, 0);
        });

        // Given "Snap windows to a grid" is on and the player is dragging a chat window
        // When they hold Shift
        // Then the grid hides until Shift is released
        ChatWindow shiftDrag = GridTestWindow();
        WithSnapGrid(shiftDrag, () =>
        {
            bool? saved = WindowSnap.SetSuppressedForCheck(null);
            try
            {
                shiftDrag.MouseDown(250, 5);
                shiftDrag.MouseMove(297, 28);
                bool shownBefore = WindowSnap.GridShown;
                WindowSnap.SetSuppressedForCheck(true);
                bool shownDuring = WindowSnap.GridShown;
                WindowSnap.SetSuppressedForCheck(false);
                bool shownAfter = WindowSnap.GridShown;
                shiftDrag.MouseUp(297, 28);
                check.Expect(shownBefore && !shownDuring && shownAfter,
                    $"holding Shift hides the grid during drag (before={shownBefore}, during={shownDuring}, after={shownAfter})");
            }
            finally
            {
                WindowSnap.SetSuppressedForCheck(saved);
            }
        });

        if (check.Ok) log.Info("SnapGridApprovedExamples.SelfCheck: passed");
    }
}
