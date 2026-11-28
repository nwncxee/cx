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
        var rows = new List<Knob>(keyRows) { TabTarget.Enabled, TabTarget.CycleKey, TabTarget.ClearKey, TabTarget.LockKey };
        foreach (CameraModeKnobs m in CameraModes.ByMode) { rows.Add(m.Enabled); rows.Add(m.Action); }
        Knob[] touched = rows.ToArray();
        string[] stored = Array.ConvertAll(touched, k => k.FormatStored());
        string?[] raw = Array.ConvertAll(touched, k => Settings.Raw(k.Key));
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
                CameraModes.Chase.Enabled.Set(false);
                CameraModes.Chase.Action.Set(true);
                CameraModes.TopDown.Action.Set(true);
                int code = ToggleCodeIn(0);
                bool allowed = ActionAllowedIn(0), topDown = ActionAllowedIn(1) && ToggleCodeIn(1) == ']';
                check.Expect(code == 0 && !allowed, $"E3 with Chase Cam's CX camera off, its toggle binds nothing ({code}) and its action camera stays off (allowed {allowed})");
                check.Expect(topDown, "E3 control: Top Down, whose CX camera is on, keeps its action camera and its ] toggle");
            }

            // Given the toggle key row in the settings panel holds ] (or a targeting key row holds its default)
            // When the player clears the field and presses Enter
            // Then the row is blank and binds nothing
            var cleared = new List<Knob<string>>(keyRows) { TabTarget.CycleKey, TabTarget.ClearKey, TabTarget.LockKey };
            foreach (Knob<string> key in cleared)
            {
                Fresh();
                TabTarget.Enabled.Set(true);
                KnobPanel p = Panel();
                p.Show(key.Group);
                p.LayoutRows();
                KnobPanel.Row? r = null;
                foreach (KnobPanel.Row row in p.Rows) if (row.Kind == KnobPanel.RowKind.Knob && ReferenceEquals(row.K, key)) r = row;
                check.Expect(r != null, $"E4 the {key.Key} row is on its page");
                if (r != null)
                {
                    p.List.Offset = r.Top - 0.4f * p.Em; p.List.Clamp();
                    p.BoxRect(r, p.List.ToScreen(r.Top), out float x0, out float x1, out float y0, out float y1);
                    p.MouseDown((x0 + x1) * 0.5f, (y0 + y1) * 0.5f); p.MouseUp();
                    bool editing = p.Editing;
                    for (int n = p.EditText.Length; n > 0; n--) p.Key(0x08);
                    p.Key(0x0D);
                    bool toggleFree = !ReferenceEquals(key, keyRows.Count > 0 ? keyRows[0] : null) || ToggleCodeIn(1) == 0;
                    check.Expect(editing && key.V == "" && toggleFree,
                        $"E4 a cleared {key.Key} field commits blank and binds nothing: editing {editing}, value '{key.V}', top-down toggle {ToggleCodeIn(1)}");
                }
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
            ActionKeyChanged();
        }
        log.Info(check.Ok ? "ActionToggleApprovedExamples.SelfCheck: passed" : "ActionToggleApprovedExamples.SelfCheck: FAILED");
        return check.Ok;
    }
}
