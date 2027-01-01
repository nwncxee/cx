using System;
using System.Collections.Generic;
using System.Linq;
using CX.Framework;
using CX.Services.Anim;
using CX.Services.Chat;
using CX.Services.Chat.Core;
using CX.Services.Inventory;
using CX.Services.Quickbar;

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
        ("quickbar.replace", [false, false, true, true, true]),
        ("inventory.enabled", [false, false, true, true, true]),
        ("spellbook.enabled", [false, false, true, true, true]),
        ("map.enabled", [false, false, true, true, true]),
        ("activeeffects.enabled", [false, false, true, true, true]),
        ("actionqueue.enabled", [false, false, true, true, true]),
        ("chase.enabled", [false, true, false, true, true]),
        ("alloy.enabled", [false, true, false, true, true]),
        ("sound.enabled", [false, true, false, true, true]),
        ("anim.enabled", [false, false, false, false, false]),
        ("ui.nativemove", [false, false, false, false, true]),
        ("quickbar.compass", [true, true, true, true, false]),
        ("map.minimap", [false, false, false, false, true]),
    ];

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SetupPages.SelfCheck");
        check.Expect(RustHost.SetupAbiMismatch() is null, $"the window's records are Rust's: {RustHost.SetupAbiMismatch()}");
        check.Expect(Cards.Length == RustHost.SetupCards, "as many cards as Rust lays out");
        KeyValuePair<string, string>[] chat = [.. ChatKnobs.Windows.Pairs];
        (Knob Knob, object? Was)[] saved = KnobGroup.All.SelectMany(static g => g.Knobs).Select(static k => (k, k.CaptureState())).ToArray();
        try
        {
            Choices(check);
        }
        finally
        {
            foreach ((Knob k, object? was) in saved) k.RestoreIfChanged(was);
            ChatKnobs.Windows.Replace(chat);
            ChatService.ReloadConfig(SetupParts.Chat);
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

        // What a player had switched on themselves goes with Fixes only, and stays with every other card.
        string[] own = ["anim.enabled", "chatlog.enabled", "tabtarget.enabled", "fps.enabled", "ui.nativemove", "ui.stocktips", "post.framegen"];
        for (int c = 0; c < Cards.Length; c++)
        {
            foreach (string key in own) Flag(key).Set(true);
            Apply(Cards[c], rows, null, 1);
            foreach (string key in own) check.Expect(Flag(key).V == (c != 0), $"{Cards[c].Title}: {key} the player had on is {(c != 0 ? "kept" : "off")}");
            foreach (string key in own) Flag(key).Set(false);
        }

        // Both recommended cards turn every optional graphics effect on; Fixes only turns them off, the others keep the player's.
        foreach (bool had in new[] { false, true })
            for (int c = 0; c < Cards.Length; c++)
            {
                SetEffects(had);
                Apply(Cards[c], rows, null, 1);
                bool now = c >= 3 || (had && c != 0);
                foreach (string key in Effects) check.Expect(Flag(key).V == now, $"{Cards[c].Title}: {key}, {(had ? "on" : "off")} before, is {now}");
            }
        RustSetupRow[] plain = Draft(rows, Cards[3]);
        plain[At("Extra effects")].Value = 0;
        Apply(Cards[3], rows, plain, 1);
        foreach (string key in Effects) check.Expect(!Flag(key).V, $"Recommended without the extra effects: {key} is off");
        foreach (Knob<bool> k in KnobGroup.All.Where(static g => g.Category == "Graphics").SelectMany(static g => g.Knobs).OfType<Knob<bool>>())
            if (k.Tier == Tier.User && !k.Default && k.Key is not ("post.framegen" or "dangly.cloak"))
                check.Expect(Effects.Contains(k.Key), $"{k.Key} is an effect players have to find by themselves: list it in SetupPages.Effects, or here with frame generation");

        // A card with CX's windows says where they are: moved ones go there. One without leaves them alone.
        for (int c = 0; c < Cards.Length; c++)
        {
            bool puts = c >= 2;
            foreach (Knob<bool> k in Placed()) k.Set(true);
            InventoryKnobs.Placement.SavePosition(500f, 400f);
            QuickbarKnobs.Orient.Set(QuickbarKnobs.OrientVertical);
            QuickbarKnobs.Rows.Set(3);
            QuickbarKnobs.Size.Set(1.25f);
            QuickbarKnobs.CellWidth.Set(1.5f);
            ChatKnobs.Windows.Replace([new("w0.x", "300"), new("w0.y", "200")]);
            Apply(Cards[c], rows, null, 1);
            check.Expect(SetupKnobs.LikeGame == (c != 4), $"{Cards[c].Title}: the windows are {(c != 4 ? "where the game has its own" : "in CX's own layout")}");
            foreach (Knob<bool> k in Placed()) check.Expect(k.V != puts, $"{Cards[c].Title}: {k.Key} is {(puts ? "back in its place" : "left where it was")}");
            check.Expect(ChatKnobs.Windows.Pairs.Length == 0 == puts && QuickbarKnobs.Orient.IsDefault == puts,
                         $"{Cards[c].Title}: the chat's windows and the quickbar's direction are {(puts ? "the default again" : "kept")}");
            bool like = puts && c != 4;
            check.Expect((QuickbarKnobs.Rows.V, QuickbarKnobs.Size.V) == (like ? (1, 1f) : (3, 1.25f)),
                         $"{Cards[c].Title}: {QuickbarKnobs.Rows.V} quickbar rows at {QuickbarKnobs.Size.V}x; one at 1x only where the windows go to the game's places");
            check.Expect(QuickbarKnobs.CellWidth.V == (c != 4 ? 2f : 1f), $"{Cards[c].Title}: slots {QuickbarKnobs.CellWidth.V}x wide, 2x in the game's layout and 1x in CX's");
        }
        QuickbarKnobs.Rows.Reset();
        QuickbarKnobs.Size.Reset();
        QuickbarKnobs.CellWidth.Reset();
        SetupLayout.PutWindowsBack();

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
        draft[At("Inventory")].Value = 0;
        int from = LayoutIn(rows, draft);
        draft[At("Window layout")].Value = 0;
        MinimapFollows(rows, draft, from);
        check.Expect(draft[At("Minimap")].Value == 1, "CX's own layout picked in Adjust shows the minimap on");
        draft[At("Nameplates and chat bubbles")].Value = 0;
        draft[At("Combat text")] = draft[At("Combat text")] with { Value = 0, Flags = RustHost.SetupRowOff };
        draft[At("Quality")].Value = 0;
        Apply(Cards[3], rows, draft, 1);
        check.Expect(Flag("map.enabled").V && Flag("quickbar.replace").V && !Flag("nameplate.enabled").V && !Flag("inventory.enabled").V
                     && !SetupKnobs.LikeGame && !Flag("quickbar.compass").V && Flag("map.minimap").V,
                     "Recommended adjusted: the nameplates off, the inventory the game's, the rest CX's in its own layout, with the minimap for the compass");
        check.Expect(Flag("combattext.enabled").V, "a row that is off keeps what the card set");
        check.Expect(Alloy.Quality.Preset.V == "low", "the picked quality wins over the suggested one");
        draft = Draft(rows, Cards[3]);
        draft[At("Minimap")].Value = 1;
        Apply(Cards[3], rows, draft, -1);
        check.Expect(SetupKnobs.LikeGame && Flag("map.minimap").V, "Recommended with the minimap switched on in Adjust keeps it");

        draft = Draft(rows, Cards[1]);
        draft[At("Quickbar")].Value = 1;
        Apply(Cards[1], rows, draft, 1);
        check.Expect(Flag("quickbar.replace").V && Flag("quickbar.enabled").V && !Flag("chat.enabled").V, "one CX window picked: the quickbar comes on with the switch over it, and nothing else");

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

        // Every window a player can move that is part of the game's screen; SetupLayout names the ones that are not.
        static IEnumerable<Knob<bool>> Placed()
            => KnobGroup.All.SelectMany(static g => g.Knobs).OfType<Knob<bool>>().Where(static k => k.Name.EndsWith("placed", StringComparison.Ordinal)
                && k.Key is not ("ui.settingsplaced" or "fps.placed" or "chatlog.placed" or "workshop.placed"));

        static RustSetupRow[] Draft(SetupPageRow[] rows, SetupCard? card)
            => Array.ConvertAll(rows, r => new RustSetupRow { Choices = (byte)r.Choices.Length, Value = (byte)(card != null ? r.Under(card) : r.Now()) });

        static string Text(string except)
            => string.Join("\n", KnobGroup.All.SelectMany(static g => g.Knobs).Where(k => k.Persisted && k.Key != except).Select(static k => k.Key + "=" + k.FormatStored()));
    }
}
