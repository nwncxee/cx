using CX.Framework;
using CX.Ui;

namespace CX.Services.Quickbar;

public sealed unsafe partial class QuickbarService
{
    /// <summary>The engine's hit-test view of the CX bar under a NUI window: the bar's slot when it draws above NUI, none
    /// under it. Oracle: a bar laid out by hand at (100, 100) and the slot its last cell is.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SlotAtSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "QuickbarService.SlotAt.SelfCheck");
        QuickbarBarState was = _cx;
        bool inGame = GameGate.InGame;
        string?[] keys =
        {
            "quickbar.enabled", "quickbar.replace", "quickbar.hidden", "quickbar.abovenui",
            "quickbar.arrange", "quickbar.orient", "quickbar.rows",
            "quickbar.plain_orient", "quickbar.shift_orient", "quickbar.ctrl_orient",
            "quickbar.x", "quickbar.y", "quickbar.placed",
            "quickbar.plain_x", "quickbar.plain_y", "quickbar.plain_placed",
            "quickbar.shift_x", "quickbar.shift_y", "quickbar.shift_placed",
            "quickbar.ctrl_x", "quickbar.ctrl_y", "quickbar.ctrl_placed",
        };
        string?[] stored = new string?[keys.Length], raw = new string?[keys.Length];
        for (int i = 0; i < keys.Length; i++) { stored[i] = KnobGroup.Find(keys[i]!)?.FormatStored(); raw[i] = Settings.Raw(keys[i]!); }
        try
        {
            _cx = new QuickbarBarState { Armed = true };
            _cx.Layout.Layout(1f, 1, false);
            _cx.Layout.X = 100f; _cx.Layout.Y = 100f;
            GameGate.InGame = true;
            QuickbarKnobs.Enabled.Parse("1"); QuickbarKnobs.Replace.Parse("1"); QuickbarKnobs.Hidden.Parse("0");
            int x = (int)(_cx.Layout.X + _cx.Layout.W - 4f), y = (int)(_cx.Layout.Y + _cx.Layout.H / 2f);
            int slot = _cx.Layout.SlotAt(x, y, 0);
            UiHost.Alone(() =>
            {
                _cx.Window = NewWindow();

                // Given the CX quickbar under NUI, and a NUI window over a slot
                // When the engine asks which button is at that point
                // Then the bar answers none, and NUI keeps the press
                QuickbarKnobs.AboveNui.Parse("0");
                check.Expect(SlotAt(x, y, nuiCovers: true) == -1, $"a slot under a NUI window is not the bar's: {SlotAt(x, y, nuiCovers: true)}");

                // Given Draw above NUI on for the CX quickbar, and a NUI window over a slot
                // When the engine asks which button is at that point
                // Then the bar answers its slot, so the press fires it
                QuickbarKnobs.AboveNui.Parse("1");
                check.Expect(slot >= 0 && SlotAt(x, y, nuiCovers: true) == slot,
                    $"above NUI, a slot over a NUI window is the bar's: want {slot}, got {SlotAt(x, y, nuiCovers: true)}");

                // Loose mode: 3 independent bars, empty space between them, grip exclusion, z-order raise, and ResetPositions.
                QuickbarKnobs.Arrange.Parse(QuickbarKnobs.Loose);
                QuickbarKnobs.Rows.Parse("3");
                _cx.LooseMode = true;
                _cx.LooseCount = 3;
                _cx.LooseOrder[0] = 0; _cx.LooseOrder[1] = 1; _cx.LooseOrder[2] = 2;
                for (int k = 0; k < QuickbarLayout.Sets; k++)
                {
                    _cx.Loose[k].Layout(1f, 1, false);
                    _cx.Loose[k].X = 100f;
                    _cx.Loose[k].Y = 400f - k * 120f;
                    _cx.LooseMovers[k] = NewBarFrame(_cx.Loose[k], QuickbarKnobs.LoosePlacements[k].SavePosition);
                }

                check.Expect(OverBar(130f, 420f) && OverBar(130f, 300f) && OverBar(130f, 180f) && !OverBar(130f, 360f),
                    "loose OverBar matches each bar and leaves space between them open");

                QuickbarKnobs.AboveNui.Parse("0");
                check.Expect(SlotAt(130, 420, nuiCovers: false) == 0
                             && SlotAt(130, 300, nuiCovers: false) == 12
                             && SlotAt(130, 180, nuiCovers: false) == 24,
                    "loose SlotAt resolves Plain (0), Shift (12), and Ctrl (24)");
                check.Expect(SlotAt(105, 420, nuiCovers: false) == -1
                             && SlotAt(105, 300, nuiCovers: false) == -1
                             && SlotAt(105, 180, nuiCovers: false) == -1,
                    "loose grips yield -1 when not engine-dragging");
                check.Expect(SlotAt(130, 420, nuiCovers: true) == -1,
                    "loose SlotAt under NUI returns -1 when AboveNui is off");
                QuickbarKnobs.AboveNui.Parse("1");
                check.Expect(SlotAt(130, 420, nuiCovers: true) == 0,
                    "loose SlotAt over NUI returns slot when AboveNui is on");

                // Overlapping bars: bar 1 covers bar 0's right side; bar 0's grip stays exposed on the left.
                _cx.Loose[1].X = 130f;
                _cx.Loose[1].Y = 400f;
                check.Expect(SlotAt(160, 420, nuiCovers: false) == 12,
                    $"overlapping loose bars hit topmost bar 1 first ({SlotAt(160, 420, nuiCovers: false)})");
                check.Expect(BarButton(true, 1, 105, 420), "pressing bar 0's exposed grip grabs bar 0");
                BarButton(false, 1, 105, 420);
                check.Expect(_cx.LooseOrder[2] == 0 && SlotAt(160, 420, nuiCovers: false) == 0,
                    $"grabbing lower bar 0 raises it above bar 1 ({SlotAt(160, 420, nuiCovers: false)})");

                // Orientation ShowIf gating across arrange modes and visible row counts.
                QuickbarKnobs.Arrange.Parse(QuickbarKnobs.Stacked);
                QuickbarKnobs.Rows.Parse("3");
                check.Expect(QuickbarKnobs.Orient.ShowIf!()
                             && !QuickbarKnobs.PlainOrient.ShowIf!() && !QuickbarKnobs.ShiftOrient.ShowIf!() && !QuickbarKnobs.CtrlOrient.ShowIf!(),
                    "stacked shows combined orientation and hides loose per-bar orientations");
                QuickbarKnobs.Arrange.Parse(QuickbarKnobs.SideBySide);
                check.Expect(QuickbarKnobs.Orient.ShowIf!()
                             && !QuickbarKnobs.PlainOrient.ShowIf!() && !QuickbarKnobs.ShiftOrient.ShowIf!() && !QuickbarKnobs.CtrlOrient.ShowIf!(),
                    "side-by-side shows combined orientation and hides loose per-bar orientations");

                // Combined vertical 3-column stacked bar: full-width top grip yields -1 and starts drag; columns map Ctrl/Shift/Plain.
                _cx.LooseMode = false;
                QuickbarKnobs.Arrange.Parse(QuickbarKnobs.Stacked);
                QuickbarKnobs.Orient.Parse(QuickbarKnobs.OrientVertical);
                _cx.Layout.Layout(1f, 3, false, vertical: true);
                _cx.Layout.X = 100f;
                _cx.Layout.Y = 200f;
                _cx.Mover = NewBarFrame(_cx.Layout, QuickbarKnobs.Placement.SavePosition);
                QuickbarKnobs.AboveNui.Parse("0");
                check.Expect(SlotAt(170, 205, nuiCovers: false) == -1 && SlotAt(240, 205, nuiCovers: false) == -1
                             && SlotAt(120, 230, nuiCovers: false) == 24
                             && SlotAt(170, 230, nuiCovers: false) == 12
                             && SlotAt(220, 230, nuiCovers: false) == 0,
                    "combined vertical 3-column stacked bar resolves top grip and Ctrl/Shift/Plain columns");
                check.Expect(BarButton(true, 1, 240, 205), "pressing combined vertical stacked top grip starts a drag");
                BarButton(false, 1, 240, 205);

                // Restore loose mode checks.
                QuickbarKnobs.Arrange.Parse(QuickbarKnobs.Loose);
                _cx.LooseMode = true;
                QuickbarKnobs.Rows.Parse("1");
                check.Expect(!QuickbarKnobs.Orient.ShowIf!()
                             && QuickbarKnobs.PlainOrient.ShowIf!() && !QuickbarKnobs.ShiftOrient.ShowIf!() && !QuickbarKnobs.CtrlOrient.ShowIf!(),
                    "loose 1 row hides combined orientation and shows only Plain orientation");
                QuickbarKnobs.Rows.Parse("2");
                check.Expect(!QuickbarKnobs.Orient.ShowIf!()
                             && QuickbarKnobs.PlainOrient.ShowIf!() && QuickbarKnobs.ShiftOrient.ShowIf!() && !QuickbarKnobs.CtrlOrient.ShowIf!(),
                    "loose 2 rows show Plain and Shift orientations");
                QuickbarKnobs.Rows.Parse("3");
                check.Expect(!QuickbarKnobs.Orient.ShowIf!()
                             && QuickbarKnobs.PlainOrient.ShowIf!() && QuickbarKnobs.ShiftOrient.ShowIf!() && QuickbarKnobs.CtrlOrient.ShowIf!(),
                    "loose 3 rows show all three orientations");

                // Vertical loose bar: top grip yields -1 in SlotAt and starts drag in BarButton; slots run top-to-bottom.
                QuickbarKnobs.ShiftOrient.Parse(QuickbarKnobs.OrientVertical);
                _cx.Loose[1].Layout(1f, 1, false, vertical: true);
                _cx.Loose[1].X = 1200f;
                _cx.Loose[1].Y = 100f;
                _cx.LooseOrder[0] = 0; _cx.LooseOrder[1] = 2; _cx.LooseOrder[2] = 1;
                check.Expect(SlotAt(1220, 105, nuiCovers: false) == -1
                             && SlotAt(1220, 130, nuiCovers: false) == 12
                             && SlotAt(1220, 650, nuiCovers: false) == 23,
                    "vertical loose bar top grip yields -1 and slots run top-to-bottom (12..23)");
                check.Expect(BarButton(true, 1, 1220, 105), "pressing vertical loose bar top grip starts a drag");
                BarButton(false, 1, 1220, 105);

                // ResetPositions clears combined and all three loose placements.
                QuickbarKnobs.Placement.SavePosition(10f, 20f);
                for (int k = 0; k < QuickbarKnobs.LoosePlacements.Length; k++)
                    QuickbarKnobs.LoosePlacements[k].SavePosition(30f + k, 40f + k);
                ResetPositions();
                bool allCleared = !QuickbarKnobs.Placement.IsPlaced && _cx.LooseOrder[0] == 0 && _cx.LooseOrder[1] == 1 && _cx.LooseOrder[2] == 2;
                for (int k = 0; k < QuickbarKnobs.LoosePlacements.Length; k++)
                    allCleared &= !QuickbarKnobs.LoosePlacements[k].IsPlaced;
                check.Expect(allCleared, "ResetPositions clears combined and all loose bar placements");
            });
        }
        finally
        {
            _cx = was;
            GameGate.InGame = inGame;
            for (int i = 0; i < keys.Length; i++)
            {
                if (stored[i] != null) KnobGroup.Find(keys[i]!)?.Parse(stored[i]!);
                if (raw[i] != null) Settings.Read(keys[i] + "=" + raw[i] + "\n"); else Settings.Forget(keys[i]!);
            }
        }
        if (check.Ok) log.Info("QuickbarService.SlotAt.SelfCheck: passed");
    }
}
