using CX.Framework;
using CX.Ui;

namespace CX.Services.Quickbar;

/// <summary>The CX bar's drag, as the player does it: a press on the grip, the bar following the pointer (on the grid when
/// snapping is on), the release saving where it landed, and a drag cut short (the bar hides, focus is lost) saving nothing.
/// Oracle: hand-worked pixel values of the arithmetic the bar's own move had before the framework mover.</summary>
internal static class QuickbarFrameSelfCheck
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "QuickbarFrame.SelfCheck");
        RustUiSnapSettings saved = WindowSnap.Settings;
        WindowFrame? mover = null;
        try
        {
            WindowSnap.Settings = default;
            var l = new QuickbarLayout { X = 100f, Y = 100f, W = 300f, H = 40f };
            int saves = 0;
            float sx = 0f, sy = 0f;
            mover = QuickbarService.NewBarFrame(l, (x, y) => { saves++; sx = x; sy = y; });

            // Given the bar at (100,100) and snapping off
            // When the grip is pressed at (110,105) and dragged to (160,125), then let go
            // Then the bar followed by (50,20), the grid showed meanwhile, and the release saved where it sits
            bool took = mover.Press(110f, 105f);
            bool motion = mover.Motion(160f, 125f);
            bool placing = mover.Placing && WindowFrame.AnyPlacing;
            bool released = mover.Release();
            check.Expect(took && motion && placing && released && l.X == 150f && l.Y == 120f && saves == 1 && sx == 150f && sy == 120f && !mover.Placing,
                $"drag by (50,20): bar ({l.X},{l.Y}) saves={saves} saved=({sx},{sy}) placing={placing}");

            // A press with no motion is still a placement: the old release saved the bar where it stood
            mover.Press(160f, 125f);
            mover.Release();
            check.Expect(saves == 2 && sx == 150f && sy == 120f, $"a press and release saves the bar where it stands ({sx},{sy}) saves={saves}");

            // Given a drag cut short (the bar hides, the game loses focus)
            // Then the bar stays where the last motion put it, nothing is saved, and the stale release is nothing
            mover.Press(160f, 125f);
            mover.Motion(200f, 145f);
            bool cut = mover.Cancel();
            bool stale = mover.Release();
            bool idle = mover.Motion(300f, 300f);
            check.Expect(cut && !stale && !idle && l.X == 190f && l.Y == 140f && saves == 2 && !mover.Placing,
                $"cancelled drag: bar ({l.X},{l.Y}) saves={saves} stale={stale} idle={idle}");

            // Given a 25 px grid anchored at the screen centre (960,540)
            // When the bar is dragged to (163,123)
            // Then its top-left lands on the nearest grid line: (160,115)
            WindowSnap.Settings = new RustUiSnapSettings { GridPx = 25f, CentreX = 960f, CentreY = 540f };
            l.X = 100f; l.Y = 100f;
            mover.Press(110f, 105f);
            mover.Motion(173f, 128f);
            mover.Release();
            check.Expect(l.X == 160f && l.Y == 115f && sx == 160f && sy == 115f, $"grid snap: bar ({l.X},{l.Y}) saved=({sx},{sy}), want (160,115)");

            // Loose quickbar rows snap magnetically flush against each other via WriteSnapRects + SnapExclude
            // while excluding themselves, and save positions independently.
            string[] snapKeys = { "quickbar.enabled", "quickbar.replace", "quickbar.hidden", "quickbar.arrange", "quickbar.rows" };
            string?[] stored = new string?[snapKeys.Length], raw = new string?[snapKeys.Length];
            for (int i = 0; i < snapKeys.Length; i++) { stored[i] = KnobGroup.Find(snapKeys[i])?.FormatStored(); raw[i] = Settings.Raw(snapKeys[i]); }
            bool prevInGame = GameGate.InGame;
            var savedQuickbar = QuickbarService.SnapshotBarStateForCheck();
            WindowFrame? looseMover = null;
            try
            {
                GameGate.InGame = true;
                QuickbarKnobs.Enabled.Parse("1"); QuickbarKnobs.Replace.Parse("1"); QuickbarKnobs.Hidden.Parse("0");
                QuickbarKnobs.Arrange.Parse(QuickbarKnobs.Loose); QuickbarKnobs.Rows.Parse("2");
                WindowSnap.Settings = new RustUiSnapSettings { EdgeThresh = WindowSnap.EdgeMagnet, VpW = 1920f, VpH = 1080f };
                var (bar0, bar1) = QuickbarService.SetTwoLooseBarsForCheck(
                    x0: 200f, y0: 600f, w0: 300f, h0: 40f,
                    x1: 200f, y1: 400f, w1: 300f, h1: 40f);
                int s0 = 0, s1 = 0;
                float s0x = 0f, s0y = 0f, s1x = 0f, s1y = 0f;
                looseMover = QuickbarService.NewBarFrame(bar1, (x, y) => { s1++; s1x = x; s1y = y; });
                using var _ = new DetachGuard(QuickbarService.NewBarFrame(bar0, (x, y) => { s0++; s0x = x; s0y = y; }));

                looseMover.Press(210f, 410f);
                looseMover.Motion(216f, 563f); // puts bar1 top at 553, bottom at 593 (7 px above bar0 at 600)
                looseMover.Release();
                check.Expect(bar1.X == 200f && bar1.Y == 560f && s1 == 1 && s1x == 200f && s1y == 560f && s0 == 0,
                    $"loose bar snaps flush to sibling bar and saves independently: bar1=({bar1.X},{bar1.Y}) s0={s0} s1={s1} ({s1x},{s1y})");
            }
            finally
            {
                looseMover?.Detach();
                QuickbarService.RestoreBarStateForCheck(savedQuickbar);
                GameGate.InGame = prevInGame;
                for (int i = 0; i < snapKeys.Length; i++)
                {
                    if (stored[i] != null) KnobGroup.Find(snapKeys[i])?.Parse(stored[i]!);
                    if (raw[i] != null) Settings.Read(snapKeys[i] + "=" + raw[i] + "\n"); else Settings.Forget(snapKeys[i]);
                }
            }
        }
        finally
        {
            mover?.Detach();
            WindowSnap.Settings = saved;
        }
        log.Info(check.Ok ? "QuickbarFrame.SelfCheck: passed" : "QuickbarFrame.SelfCheck: FAILED");
    }

    private readonly struct DetachGuard(WindowFrame frame) : System.IDisposable
    {
        public void Dispose() => frame.Detach();
    }
}
