using System;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Radial;

public sealed unsafe partial class RadialService
{
    /// <summary>Edges of the Size examples: a tall narrow window shrinks a wide menu to its width, and the text outline
    /// grows with the size. A regression test, not an approved one. Oracle: the window and the outline at Size 1.</summary>
    internal static void SizeRegressions(ExtenderLog log)
    {
        var check = new Checker(log, "RadialSizeRegressions.SelfCheck");
        if (KnobGroup.Find("radial.size") is not Knob<float> size) { check.Expect(false, "radial.size is a setting"); return; }

        // Given the radial menu Size at 3x on a 600 by 1600 window
        // When a player right-clicks on something whose rows are wider than the window at that size
        // Then the whole menu is on screen
        var wide = new[] { new CascadeItem(new string('w', 80)), new CascadeItem("attack") };
        MenuShape narrow = SizedShape(log, size, 3f, items: wide, x: 590f, y: 100f, vpW: 600, vpH: 1600);
        check.Expect(narrow.OnScreen && narrow.W > 0f, $"at 3x a wide menu in a 600 px wide window is on screen (box {narrow.X},{narrow.Y} {narrow.W}x{narrow.H})");

        // Given the radial menu Size at 3x on a 1920 by 900 window, too short for 3x and tall enough for 2x
        // When a player right-clicks on a creature
        // Then the menu shrinks only as far as the window needs: its rows stay taller than at 1x
        MenuShape baseRow = SizedShape(log, size, 1f, x: 100f, y: 100f, vpW: 1920, vpH: 900);
        MenuShape shortWin = SizedShape(log, size, 3f, x: 100f, y: 100f, vpW: 1920, vpH: 900);
        check.Expect(shortWin.OnScreen && shortWin.RowH > 1.5f * baseRow.RowH && shortWin.RowH < 3f * baseRow.RowH, $"at 3x a 900 px tall window keeps the menu between 1.5x and 3x (row {shortWin.RowH} vs {baseRow.RowH})");

        // Given the radial menu text outline on and Size at 2x
        // When the menu draws
        // Then its outline is as thick as at Size 1 with twice the text size
        Knob<int> outline = RadialKnobs.Font.Outline;
        int wasOutline = outline.V;
        float wasSize = size.V;
        outline.V = 1; size.V = 2f;
        try
        {
            WithMenuOpen(log, CreatureRows(), () =>
            {
                OpenRows(CreatureRows(), 100f, 100f, 1920, 1080, ProportionalFace);
                float want = TextStyle.HaloOf(1, 2f * RadialKnobs.Font.Px);
                check.Expect(want > TextStyle.HaloOf(1, RadialKnobs.Font.Px) && MenuHalo() == want, $"the outline at 2x is the outline of twice the text ({MenuHalo()} vs {want})");
            });
        }
        finally { outline.V = wasOutline; size.V = wasSize; }

        log.Info(check.Ok ? "RadialSizeRegressions.SelfCheck: passed" : "RadialSizeRegressions.SelfCheck: FAILED");
    }
}
