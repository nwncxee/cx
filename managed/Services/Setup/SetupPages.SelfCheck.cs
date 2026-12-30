using System;
using System.Linq;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Services.Setup;

internal static partial class SetupPages
{
    /// <summary>What each card leaves on, written out by hand; the switches the table does not name are the same in all.</summary>
    private static readonly (string Key, bool[] On)[] CardTable =
    [
        ("chat.enabled", [false, false, true, true, true]),
        ("nameplate.enabled", [false, false, true, true, true]),
        ("dialog.enabled", [false, false, true, true, true]),
        ("examine.enabled", [false, false, true, true, true]),
        ("radial.enabled", [false, false, true, true, true]),
        ("quickbar.replace", [false, false, false, false, true]),
        ("inventory.enabled", [false, false, false, false, true]),
        ("spellbook.enabled", [false, false, false, false, true]),
        ("map.enabled", [false, false, false, false, true]),
        ("activeeffects.enabled", [false, false, false, false, true]),
        ("actionqueue.enabled", [false, false, false, false, true]),
        ("chase.enabled", [false, true, false, true, true]),
        ("alloy.enabled", [false, true, false, true, true]),
        ("sound.enabled", [false, true, false, true, true]),
        ("anim.enabled", [false, false, false, false, false]),
        ("ui.nativemove", [false, false, false, false, false]),
    ];

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SetupPages.SelfCheck");
        check.Expect(RustHost.SetupAbiMismatch() is null, $"the window's records are Rust's: {RustHost.SetupAbiMismatch()}");
        check.Expect(Cards.Length == RustHost.SetupCards, "as many cards as Rust lays out");
        (Knob Knob, object? Was)[] saved = KnobGroup.All.SelectMany(static g => g.Knobs).Select(static k => (k, k.CaptureState())).ToArray();
        try
        {
            Choices(check);
        }
        finally
        {
            foreach ((Knob k, object? was) in saved) k.RestoreIfChanged(was);
        }
        log.Info(check.Ok ? "SetupPages.SelfCheck: passed" : "SetupPages.SelfCheck: FAILED");
    }

    private static void Choices(Checker check)
    {
        SetupPageRow[] rows = Rows(1);
        foreach (SetupPageRow r in rows)
            check.Expect(r.Choices.Length != 1 && r.Choices.Length <= 7, $"{r.Label}: {r.Choices.Length} choices fit Rust's row");

        for (int c = 0; c < Cards.Length; c++)
        {
            // From a setup nobody ships: every switch of the table the other way round.
            foreach ((string key, bool[] on) in CardTable)
                if (key is not ("anim.enabled" or "ui.nativemove")) Flag(key).Set(!on[c]);
            RustSetupRow[] seen = Draft(rows, Cards[c]);
            Apply(Cards[c], rows, null, 1);
            foreach ((string key, bool[] on) in CardTable)
                check.Expect(Flag(key).V == on[c], $"{Cards[c].Title}: {key} is {on[c]}");
            for (int i = 0; i < rows.Length; i++)
                check.Expect(rows[i].Now() == seen[i].Value || !Cards[c].Graphics && rows[i].Label == "Quality",
                             $"{Cards[c].Title}: Adjust shows {rows[i].Label} as the card sets it ({seen[i].Value}, then {rows[i].Now()})");
            check.Expect(SetupKnobs.Stage.V == SetupKnobs.Done, $"{Cards[c].Title}: a choice is not asked for again");
            check.Expect(!Cards[c].Graphics || Alloy.Quality.Preset.V == "medium", $"{Cards[c].Title}: a new player gets the suggested quality");
        }

        // What a player had switched on themselves goes with Just the fixes, and stays with every other card.
        string[] own = ["anim.enabled", "chatlog.enabled", "tabtarget.enabled", "fps.enabled", "ui.nativemove", "ui.stocktips"];
        for (int c = 0; c < Cards.Length; c++)
        {
            foreach (string key in own) Flag(key).Set(true);
            Apply(Cards[c], rows, null, 1);
            foreach (string key in own) check.Expect(Flag(key).V == (c != 0), $"{Cards[c].Title}: {key} the player had on is {(c != 0 ? "kept" : "off")}");
            foreach (string key in own) Flag(key).Set(false);
        }

        // Animations used to be on by default: who had them keeps them, once; a new player starts without.
        AnimKnobs.Migrated.Set(false);
        AnimKnobs.Migrate(existed: false);
        check.Expect(!AnimKnobs.Enabled.V, "a new installation starts without character animations");
        AnimKnobs.Migrated.Set(false);
        AnimKnobs.Migrate(existed: true);
        check.Expect(AnimKnobs.Enabled.V, "an update leaves the animations on for a player who never touched the switch");
        AnimKnobs.Enabled.Set(false);
        AnimKnobs.Migrate(existed: true);
        check.Expect(!AnimKnobs.Enabled.V, "animations turned off after that stay off");

        // Adjust: the changes land over the card, and a row that is off writes nothing.
        RustSetupRow[] draft = Draft(rows, Cards[3]);
        draft[At("Area map")].Value = 1;
        draft[At("Quickbar")].Value = 1;
        draft[At("Nameplates and chat bubbles")].Value = 0;
        draft[At("Combat text")] = draft[At("Combat text")] with { Value = 0, Flags = RustHost.SetupRowOff };
        draft[At("Quality")].Value = 0;
        Flag("quickbar.enabled").Set(false);
        Apply(Cards[3], rows, draft, 1);
        check.Expect(Flag("map.enabled").V && Flag("quickbar.replace").V && Flag("quickbar.enabled").V && !Flag("nameplate.enabled").V && !Flag("inventory.enabled").V,
                     "Recommended adjusted: the map and the quickbar on, the nameplates off, the inventory still the game's");
        check.Expect(Flag("combattext.enabled").V, "a row that is off keeps what the card set");
        check.Expect(Alloy.Quality.Preset.V == "low", "the picked quality wins over the suggested one");

        Flag("quickbar.enabled").Set(false);
        check.Expect(rows[At("Quickbar")].Now() == 0, "CX's quickbar does not show as on while the switch over it is off");

        // Without a card only what the player changed is written.
        Flag("chat.enabled").Set(false);
        Alloy.Quality.Preset.Set("ultra");
        rows = Rows(-1);
        draft = Draft(rows, null);
        draft[At("Inventory")].Value = 1;
        string before = Text("inventory.enabled");
        Apply(null, rows, draft, -1);
        check.Expect(Flag("inventory.enabled").V && Text("inventory.enabled") == before, "no card, one row changed: nothing else moves");

        // The restart page names a waiting setting by its row, and leaves out graphics that never ran.
        Knob<bool> renderer = Alloy.Renderer.Enabled;
        renderer.Set(!renderer.Boot);
        check.Expect(Waits(noGraphics: false), "the graphics switch waits for a restart under its row's name");
        check.Expect(!Waits(noGraphics: true), "where the graphics cannot run they wait for nothing");
        renderer.Set(renderer.Boot);
        check.Expect(!Waits(noGraphics: false), "back as the game started, nothing waits");
        return;

        bool Waits(bool noGraphics) => WaitsForRestart(rows, noGraphics).Contains("CX's graphics");

        int At(string label) => Array.FindIndex(rows, r => r.Label == label);

        static RustSetupRow[] Draft(SetupPageRow[] rows, SetupCard? card)
            => Array.ConvertAll(rows, r => new RustSetupRow { Choices = (byte)r.Choices.Length, Value = (byte)(card != null ? r.Under(card) : r.Now()) });

        static string Text(string except)
            => string.Join("\n", KnobGroup.All.SelectMany(static g => g.Knobs).Where(k => k.Persisted && k.Key != except).Select(static k => k.Key + "=" + k.FormatStored()));
    }
}
