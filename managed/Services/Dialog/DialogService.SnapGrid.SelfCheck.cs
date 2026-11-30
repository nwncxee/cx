using CX.Framework;
using CX.Services.Quickbar;
using CX.Ui;

namespace CX.Services.Dialog;

public sealed unsafe partial class DialogService
{
    /// <summary>Regression: the snap grid shows while the CX dialog window is moved or resized with Snap on (approved
    /// example E5, which already held where it landed). The stub host bakes no glyph sheet, so the window's frame
    /// is laid out by hand at (100, 100), 400 wide. Oracle: whether the grid draws, against each drag's expectation.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SnapGridSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DialogService.SnapGrid.SelfCheck");
        if (ClientApi.Message() != System.IntPtr.Zero) { check.Skip("a live session would put the checks' replies on the wire"); return; }
        var x = DialogKnobs.X.V; var y = DialogKnobs.Y.V; var w = DialogKnobs.W.V; var h = DialogKnobs.MaxHeight.V;
        bool placed = DialogKnobs.Placed.V;
        try
        {
            UiHost.Alone(() =>
            {
                _ = NewWindow();
                QuickbarService.WithSnapGrid(QuickbarService.GridTestWindow(), () =>
                {
                    // Given "Snap windows to a grid" is on and a conversation is open in the CX dialog window
                    // When the player drags the dialog window by its title or its corner grip
                    // Then the grid shows while they drag
                    Node(42, 7, new[] { "Yes.", "No." }, 0);
                    _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f };
                    _bodyHPub = 200f;
                    check.Expect(OnMouseButton(true, 1, 300, 115), "E5 the press on the title is the dialog's");
                    OnMouseMotion(330, 145);
                    check.Expect(QuickbarService.GridShown, "E5 the grid shows while the dialog window is moved");
                    OnMouseButton(false, 1, 330, 145);

                    _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f };
                    int gx = 498, gy = 328;
                    check.Expect(OnMouseButton(true, 1, gx, gy), "E5 the press on the corner grip is the dialog's");
                    OnMouseMotion(gx + 30, gy + 30);
                    check.Expect(QuickbarService.GridShown, "E5 the grid shows while the dialog window is resized");
                    OnMouseButton(false, 1, gx + 30, gy + 30);

                    // Dragging the dialog's scrollbar shows no grid.
                    _frame = new DialogFrame { PanelX = 100f, PanelY = 100f, PanelW = 400f, TitleH = 30f, ContentH = DialogKnobs.MaxHeight.V * 3f + 100f };
                    _scroll = 0f;
                    bool thumb = ScrollGeom(_frame, out float top, out float th, out _);
                    check.Expect(thumb, "the dialog has a scrollbar thumb");
                    int sx = (int)(500f - ScrollbarW / 2f), sy = (int)(top + th / 2f);
                    check.Expect(OnMouseButton(true, 1, sx, sy), "the press on the thumb is the dialog's");
                    OnMouseMotion(sx, sy + 20);
                    check.Expect(_grab == Grab.Scroll && !QuickbarService.GridShown, $"dragging the dialog's scrollbar shows no grid: grab={_grab}");
                    OnMouseButton(false, 1, sx, sy + 20);
                    _scroll = 0f;
                });
            });
        }
        finally
        {
            _engineOwns = false;
            Close();
            DialogKnobs.X.V = x; DialogKnobs.Y.V = y; DialogKnobs.W.V = w; DialogKnobs.MaxHeight.V = h;
            DialogKnobs.Placed.V = placed;
        }
        if (check.Ok) log.Info("DialogService.SnapGrid.SelfCheck: passed");
    }
}
