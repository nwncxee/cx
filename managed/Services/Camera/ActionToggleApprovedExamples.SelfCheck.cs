using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Camera;

/// <summary>The action camera toggle key's approved examples, from two Discord reports: a key set on one camera mode's
/// page did nothing in the mode the player was in, a cleared key stayed bound, and the key turned the action camera on
/// in a mode whose CX camera was off. Oracle: the keys, modes and labels written here.</summary>
public sealed unsafe partial class MouseLookService
{
    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static bool ActionToggleApprovedExamples(ExtenderLog log)
    {
        var check = new Checker(log, "ActionToggleApprovedExamples.SelfCheck");
        const string Label = "Action camera toggle key";
        var keyRows = new List<Knob<string>>();
        foreach (KnobGroup g in KnobGroup.All)
            foreach (Knob k in g.Knobs)
                if (k.Label == Label && k is Knob<string> s) keyRows.Add(s);
        var rows = new List<Knob>(keyRows) { ActionCam.Migrated, TabTarget.Enabled, TabTarget.CycleKey, TabTarget.AllyKey, TabTarget.AttackKey, TabTarget.ClearKey, TabTarget.LockKey };
        foreach (CameraModeKnobs m in CameraModes.ByMode) { rows.Add(m.Enabled); rows.Add(m.Action); }
        Knob[] touched = rows.ToArray();
        string[] stored = Array.ConvertAll(touched, k => k.FormatStored());
        string?[] raw = Array.ConvertAll(touched, k => Settings.Raw(k.Key));
        string? chaseZoomRaw = Settings.Raw("chase.zoom");
        string?[] oldRetired = Array.ConvertAll(ActionCam.OldToggleKeys, Settings.Retired);
        void Fresh() { foreach (Knob k in touched) k.Reset(); ActionKeyChanged(); }
        try
        {
            // Given the settings panel
            // When the player looks for the action camera toggle key
            // Then there is one, and it serves Chase Cam, Top Down and Driving alike
            check.Expect(keyRows.Count == 1, $"E1 one action camera toggle key setting, not one per camera mode: {keyRows.Count}");

            // Given the player sets the toggle key to # in the settings panel
            // When they play in Top Down (the game's default), Chase Cam or Driving and press #
            // Then # toggles the action camera there, and ] no longer does
            if (keyRows.Count > 0)
            {
                Fresh();
                keyRows[0].Set("#");
                int chase = ToggleCodeIn(0), topDown = ToggleCodeIn(1), driving = ToggleCodeIn(2);
                check.Expect(chase == '#' && topDown == '#' && driving == '#',
                    $"E2 # is the toggle in every mode: chase {chase}, top-down {topDown}, driving {driving}");
            }

            // Given Chase Cam's CX camera is switched off, so its action camera rows are greyed out
            // When the player presses the toggle key in Chase Cam
            // Then nothing happens, and an action camera left on there stays out of the way
            {
                Fresh();
                ActionCam.Key.Set("]");
                CameraModes.Chase.Enabled.Set(false);
                CameraModes.Chase.Action.Set(true);
                CameraModes.TopDown.Action.Set(true);
                int code = ToggleCodeIn(0);
                bool allowed = ActionAllowedIn(0), topDown = ActionAllowedIn(1) && ToggleCodeIn(1) == ']';
                check.Expect(code == 0 && !allowed, $"E3 with Chase Cam's CX camera off, its toggle binds nothing ({code}) and its action camera stays off (allowed {allowed})");
                check.Expect(topDown, "E3 control: Top Down, whose CX camera is on, keeps its action camera and its ] toggle");
            }

            // Given the action camera toggle key row, or a targeting key row (Cycle, Ally, Attack, Clear, Lock-on)
            // When the player clicks it, presses #, then clicks it again and presses Backspace
            // Then the row waits for a key like the Interact rows, binds #, and Backspace leaves it binding nothing
            var rowsToBind = new List<Knob<string>>(keyRows) { TabTarget.CycleKey, TabTarget.AllyKey, TabTarget.AttackKey, TabTarget.ClearKey, TabTarget.LockKey };
            foreach (Knob<string> key in rowsToBind)
            {
                Fresh();
                TabTarget.Enabled.Set(true);
                KnobPanel p = Panel();
                p.Show(key.Group);
                p.LayoutRows();
                bool waited = Click(p, key);
                p.Key('#');
                bool bound = key.V == "#";
                bool waitedAgain = Click(p, key);
                p.Key(0x08);
                check.Expect(waited && bound && waitedAgain && key.V == "",
                    $"E4 the {key.Key} row waits for a key ({waited}, again {waitedAgain}), binds # ({bound}) and Backspace clears it ('{key.V}')");
                if (key != TabTarget.CycleKey && key != TabTarget.AllyKey && key != TabTarget.AttackKey && key != TabTarget.ClearKey && key != TabTarget.LockKey)
                    check.Expect(ToggleCodeIn(1) == 0, $"E4 a cleared toggle key binds nothing: top-down toggle {ToggleCodeIn(1)}");
            }

            // Given a targeting key row waiting for a key
            // When the player presses a thumb button
            // Then the row keeps waiting, since no targeting key reads a mouse button
            {
                Fresh();
                TabTarget.Enabled.Set(true);
                KnobPanel p = Panel();
                p.Show(TabTarget.G);
                p.LayoutRows();
                bool waited = Click(p, TabTarget.LockKey);
                bool took = p.KeyButton(-4);
                check.Expect(waited && !took && TabTarget.LockKey.V == "F", $"E5 a thumb button on the Lock-on row binds nothing: took {took}, '{TabTarget.LockKey.V}'");
                p.Key(0x1B);
            }

            // Given a new player whose game has no cx.cfg yet
            // When they start the game
            // Then no key toggles the action camera until they bind one
            {
                Fresh();
                ActionCam.Migrated.Set(false);
                ActionCam.Migrate(existed: false);
                check.Expect(ActionCam.Key.V == "" && ToggleCodeIn(1) == 0 && ActionCam.Migrated.V,
                    $"E6 a new install starts with the toggle unbound: '{ActionCam.Key.V}', top-down toggle {ToggleCodeIn(1)}");
            }

            // Given a player upgrading with a cx.cfg from the old CX
            // When they start the game
            // Then the toggle is the key they set: Top Down's, else Chase Cam's, else Driving's, else the ] they had
            (string cfg, string want)[] upgrades =
            {
                ("topdown.actionkey=F8\nchase.actionkey=#\n", "F8"),
                ("chase.actionkey=#\n", "#"),
                ("driving.actionkey=Mouse4\n", "Mouse4"),
                ("chase.zoom=12\n", "]"),
            };
            foreach ((string cfg, string want) in upgrades)
            {
                Fresh();
                ActionCam.Migrated.Set(false);
                Settings.Read(cfg);
                ActionCam.Migrate(existed: true);
                foreach (string old in ActionCam.OldToggleKeys) Settings.Forget(old);
                Settings.Forget("chase.zoom");
                check.Expect(ActionCam.Key.V == want && ActionCam.Migrated.V, $"E7 an upgrade from '{cfg.Replace('\n', ' ').Trim()}' binds {want}: '{ActionCam.Key.V}'");
            }

            // Given an upgraded player who then clears the toggle key
            // When they start the game again
            // Then it stays unbound: the upgrade runs once
            {
                Fresh();
                ActionCam.Migrated.Set(false);
                ActionCam.Migrate(existed: true);
                bool first = ActionCam.Key.V == "]";
                ActionCam.Key.Set("");
                ActionCam.Migrate(existed: true);
                check.Expect(first && ActionCam.Key.V == "", $"E8 a cleared key stays cleared on the next start (first upgrade bound ] {first}, now '{ActionCam.Key.V}')");
            }
        }
        finally
        {
            for (int i = 0; i < touched.Length; i++)
            {
                Knob k = touched[i];
                if (k.FormatStored() != stored[i]) k.Parse(stored[i]);
                if (raw[i] is { } v) Settings.Read($"{k.Key}={v}\n");
                else Settings.Forget(k.Key);
            }
            if (chaseZoomRaw != null) Settings.Read($"chase.zoom={chaseZoomRaw}\n");
            else Settings.Forget("chase.zoom");
            for (int i = 0; i < ActionCam.OldToggleKeys.Length; i++)
            {
                string old = ActionCam.OldToggleKeys[i];
                if (oldRetired[i] is { } v) Settings.Read($"{old}={v}\n");
                else Settings.Forget(old);
            }
            ActionKeyChanged();
        }
        log.Info(check.Ok ? "ActionToggleApprovedExamples.SelfCheck: passed" : "ActionToggleApprovedExamples.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>A click on <paramref name="key"/>'s box, scrolled into view; true when the row then waits for a key.</summary>
    private static bool Click(KnobPanel p, Knob<string> key)
    {
        KnobPanel.Row? r = null;
        foreach (KnobPanel.Row row in p.Rows) if (row.Kind == KnobPanel.RowKind.Knob && ReferenceEquals(row.K, key)) r = row;
        if (r == null) return false;
        p.List.Offset = r.Top - 0.4f * p.Em; p.List.Clamp();
        p.BoxRect(r, p.List.ToScreen(r.Top), out float x0, out float x1, out float y0, out float y1);
        p.MouseDown((x0 + x1) * 0.5f, (y0 + y1) * 0.5f); p.MouseUp();
        return p.Waiting(r);
    }
}
