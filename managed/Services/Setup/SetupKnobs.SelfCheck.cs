using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Setup;

internal static partial class SetupKnobs
{
    /// <summary>What each choice turns on, written out by hand: the key, then the game's own / basic / everything.</summary>
    private static readonly (string Key, bool Original, bool Basic, bool Full)[] InterfaceTable =
    [
        ("chat.enabled", false, true, true), ("snippets.enabled", false, true, true),
        ("nameplate.enabled", false, true, true), ("combattext.enabled", false, true, true), ("dialog.enabled", false, true, true),
        ("examine.enabled", false, true, true), ("store.enabled", false, true, true), ("quickbar.enabled", false, true, true),
        ("radial.enabled", false, true, true), ("nui.enabled", false, true, true),
        ("quickbar.replace", false, false, true), ("inventory.enabled", false, false, true), ("spellbook.enabled", false, false, true),
        ("map.enabled", false, false, true), ("actionqueue.enabled", false, false, true), ("activeeffects.enabled", false, false, true),
    ];

    /// <summary>The feature switches no choice moves, each with why that is right for a player who asked for the game's own.</summary>
    private static readonly Dictionary<string, string> Unmoved = new()
    {
        ["alloy"] = "the setup window sets it itself, and every other graphics group needs it",
        ["sound"] = "the setup window sets it itself, the one audio switch",
        ["halos"] = "off, the stock renderer loses the halos it draws itself",
        ["fps"] = "off in every choice", ["tabtarget"] = "off in every choice", ["anim"] = "off in every choice", ["perf"] = "off in every choice",
        ["chatlog"] = "writes files and shows no window, and works with the game's chat too",
        ["photo"] = "shows nothing until the player enters it", ["interact"] = "its keys start unbound",
        ["hotkeys"] = "shows nothing until a server asks, and then asks the player", ["workshop"] = "shows nothing until it is opened",
    };

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        foreach ((string key, bool original, bool basic, bool full) in InterfaceTable)
        {
            bool onLadder = KnobGroup.Find(key) is Knob<bool> k && ReferenceEquals(k.Driver, Interface)
                && k.RungValue(0) == original && k.RungValue(1) == basic && k.RungValue(2) == full;
            check.Expect(onLadder, $"{key} follows setup.interface: {original} / {basic} / {full}");
        }
        check.Expect(Interface.Members?.Count == InterfaceTable.Length, $"setup.interface moves the {InterfaceTable.Length} switches of the table and no other");
        foreach (string mode in new[] { "chase", "topdown", "driving" })
            check.Expect(KnobGroup.Find(mode + ".enabled") is Knob<bool> k && ReferenceEquals(k.Driver, Camera) && !k.RungValue(0) && k.RungValue(1),
                $"{mode}.enabled follows setup.camera: off / on");
        check.Expect(Interface.Default == "basic" && Layout.Default == "cx" && Camera.Default == "cx",
            "a player who never chose keeps what CX always shipped: the basic windows in CX's own layout, and the CX camera");

        check.Expect(Layout.Members?.Count == 3 && Map.MapKnobs.Minimap is { Driver: { } m } mini && ReferenceEquals(m, Layout) && mini.RungValue(0) && !mini.RungValue(1) && Quickbar.QuickbarKnobs.CellWidth is { Driver: { } w } wide && ReferenceEquals(w, Layout) && wide.RungValue(0) == 1f && wide.RungValue(1) == 2f
            && Effects.EffectsKnobs.Direction is { Driver: { } d } way && ReferenceEquals(d, Layout) && way.RungValue(0) == RustHost.HudDirRight && way.RungValue(1) == RustHost.HudDirLeft,
            "like the game: no minimap, the quickbar's slots are twice as wide as high and effects grow away from the portrait");

        // A new feature has to say what it does for a player who asked for the game's own interface.
        foreach (KnobGroup g in KnobGroup.All)
        {
            if (g.Master is not { Tier: Tier.User } master || g.AlloyOnly || master.OnLadder || Unmoved.ContainsKey(g.Name)) continue;
            check.Expect(false, $"{master.Key} neither ladders on setup.interface or setup.camera nor is listed in SetupKnobs.Unmoved with the reason");
        }
        log.Info(check.Ok ? "SetupKnobs.SelfCheck: passed" : "SetupKnobs.SelfCheck: FAILED");
    }
}
