using CX.Framework;
using CX.Ui;

namespace CX.Services.Workshop;

/// <summary>The Mod Manager's header move on the framework mover: approved examples W1-W6. Oracle: hand-worked pixels for a
/// manager opened at 18 px on a 1280x800 screen, 1188x688 and centred at (46, 56), so it can travel 92 px across and
/// 112 px down; the snap arithmetic is the chat window's (grid line nearest, then a neighbour edge within 12 px).</summary>
internal static class WorkshopMoveApprovedExamples
{
    private static RustUiSnapSettings Snap(float gridPx, float edgeThresh) => new()
    {
        GridPx = gridPx, CentreX = 640f, CentreY = 400f, EdgeThresh = edgeThresh, VpW = 1280f, VpH = 800f,
    };

    internal static void SelfCheck(ExtenderLog log, GlyphAtlas body, GlyphAtlas small)
    {
        var check = new Checker(log, "WorkshopMoveApprovedExamples.SelfCheck");
        RustUiSnapSettings savedSnap = WindowSnap.Settings;
        var win = new WorkshopWindow();
        int saves = 0;
        float savedX = float.NaN, savedY = float.NaN;
        win.OnMoved = (x, y) => { saves++; savedX = x; savedY = y; };
        try
        {
            WindowSnap.Settings = Snap(0f, 0f);
            win.OpenAt(1280, 800, 18f, body, small);
            check.Expect(win.X == 46f && win.Y == 56f && win.W == 1188f && win.H == 688f,
                $"W0 the manager opens 1188x688 at (46, 56) (got {win.W}x{win.H} at ({win.X}, {win.Y}))");

            // Given snapping off, a press on the header 9 px in from the corner
            // When the pointer moves 20 px right and 30 px down, then is let go
            // Then the grid shows only once it moved, the window follows to (66, 86), and that spot is saved once
            win.MouseDown(55f, 65f);
            bool pressPlacing = win.Placing, pressMoving = win.Moving;
            win.MouseMove(75f, 95f);
            bool movePlacing = win.Placing && WindowFrame.AnyPlacing;
            win.MouseUp();
            check.Expect(pressMoving && !pressPlacing && movePlacing && !win.Moving && !win.Placing
                         && win.X == 66f && win.Y == 86f && saves == 1 && savedX == 66f && savedY == 86f,
                $"W1 a header move lands at (66, 86) and is saved once (at ({win.X}, {win.Y}), saves {saves}, grid {pressPlacing}->{movePlacing})");

            // Given the window at (66, 86) When the header is pressed and let go without moving
            // Then nothing moves, no grid shows, and the spot is saved again, as before the framework
            win.MouseDown(75f, 95f);
            bool clickPlacing = win.Placing;
            win.MouseUp();
            check.Expect(!clickPlacing && win.X == 66f && win.Y == 86f && saves == 2 && savedX == 66f && savedY == 86f,
                $"W2 a header click saves the unchanged spot (saves {saves}, grid {clickPlacing})");

            // Given a header press at (75, 95) When the pointer runs 500 px past the bottom-right, then 500 px past the
            // top-left Then the window stops at (92, 112), then at (0, 0), and the release saves (0, 0)
            win.MouseDown(75f, 95f);
            win.MouseMove(575f, 595f);
            float farX = win.X, farY = win.Y;
            win.MouseMove(-500f, -500f);
            win.MouseUp();
            check.Expect(farX == 92f && farY == 112f && win.X == 0f && win.Y == 0f && savedX == 0f && savedY == 0f,
                $"W3 the move stays on the screen ((92, 112) got ({farX}, {farY}); (0, 0) got ({win.X}, {win.Y}))");

            // Given edge snap on and a 40x100 neighbour at (0, 300) handed over by the host as the move starts
            // When the header is dragged so the window's left edge sits 5 px right of the neighbour's right edge
            // Then the window pulls flush to x 40 and keeps y 60
            WindowSnap.Settings = Snap(0f, 12f);
            var neighbour = new[] { new NuiSnapRect { X = 0f, Y = 300f, W = 40f, H = 100f } };
            win.MouseDown(9f, 9f);
            win.SetSnapRects(neighbour);
            win.MouseMove(54f, 69f);
            win.MouseUp();
            check.Expect(win.X == 40f && win.Y == 60f && savedX == 40f && savedY == 60f,
                $"W4 a neighbour's edge 5 px away pulls the window flush at (40, 60) (got ({win.X}, {win.Y}))");

            // Given the same neighbour handed over while no move runs
            // When the next header move puts the window at (45, 60)
            // Then nothing pulls it: the release dropped the old neighbours and an idle hand-over is ignored
            win.SetSnapRects(neighbour);
            win.MouseDown(49f, 69f);
            win.MouseMove(54f, 69f);
            win.MouseUp();
            check.Expect(win.X == 45f && win.Y == 60f,
                $"W5 no stale neighbours: the window stays at (45, 60) (got ({win.X}, {win.Y}))");

            // Given a 16 px grid centred on the screen, edge snap off
            // When the header is dragged 30 px right and 23 px down from (45, 60)
            // Then the window lands on the grid line nearest (75, 83): (80, 80)
            WindowSnap.Settings = Snap(16f, 0f);
            win.MouseDown(54f, 69f);
            win.MouseMove(84f, 92f);
            win.MouseUp();
            check.Expect(win.X == 80f && win.Y == 80f && savedX == 80f && savedY == 80f,
                $"W6 the move lands on the grid at (80, 80) (got ({win.X}, {win.Y}))");
        }
        finally
        {
            win.Close();
            WindowSnap.Settings = savedSnap;
        }
        if (check.Ok) log.Info("WorkshopMoveApprovedExamples.SelfCheck: passed");
    }
}
