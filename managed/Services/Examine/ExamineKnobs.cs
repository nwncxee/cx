using CX.Framework;
using CX.Ui;

namespace CX.Services.Examine;

/// <summary>The <c>examine</c> group: the windows that replace the game's examine, spell and feat panels.</summary>
internal static class ExamineKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Multiple, Compare, AboveNui;
    internal static readonly Knob<int> Max;
    internal static readonly Knob<float> Size, Opacity;
    internal static readonly TextStyle Text;
    internal static readonly WindowPlacement[] Items;
    internal static readonly WindowPlacement Other;
    /// <summary>Whether the player sized the windows of a placement; otherwise they are as tall as their text.</summary>
    internal static readonly Knob<bool>[] ItemSized;
    internal static readonly Knob<bool> OtherSized;

    internal const float MinSize = 0.75f, MaxSize = 3f, SizeStep = 0.05f;

    static ExamineKnobs()
    {
        G = KnobGroup.Declare("examine", "Interface", "Examine", master: "CX examine windows",
            masterHelp: "Examining an item, creature, object, spell or feat opens a CX window you can move, resize, keep open and copy text from. Off, the game's own panels open.",
            masterDefault: true, masterChanged: ExamineService.EnabledChanged, order: 248, title: "Examine windows");
        Enabled = G.Master!;
        Enabled.AllowServer();
        Size = G.Slider("size", "Window scale", MinSize, MaxSize, SizeStep, 1f, "x",
            help: "Scales the examine windows and their text relative to your UI size. Ctrl+mouse wheel over one does the same.",
            changed: ExamineService.Rescaled).AllowServer();
        Multiple = G.Toggle("multiple", "Several windows at once", true,
            help: "Each examine opens its own window: two for items, side by side, and more for everything else. Off, a new examine replaces the last one.");
        Compare = G.Toggle("compare", "Compare two items", true,
            help: "With two items open, marks the statistics and properties that differ and shows by how much.", changed: ExamineService.Recompare);
        Compare.ShowIf = static () => Multiple!.V;
        Text = new TextStyle(G, "the examine windows");
        Max = G.Slider("max", "Most windows", 1, 6, 1, 4, "", Tier.Advanced,
            help: "How many creature, object, spell and feat windows stay open. One more replaces the oldest that is not pinned. Items always have two.");
        Max.ShowIf = static () => Multiple!.V;
        Opacity = G.Slider("opacity", "Opacity", 0.25f, 1f, 0.05f, 0.96f, "", Tier.Advanced, help: "Background opacity of the examine windows.");
        AboveNui = G.Toggle("abovenui", Window.AboveNuiLabel, true, Tier.Advanced, help: Window.AboveNuiHelp);
        G.Button("resetpos", "Reset positions", ExamineService.ResetPositions, Tier.Advanced, confirm: true,
            help: "Puts the examine windows back in the middle of the screen, as tall as their text.");
        Items = [Placement("item1"), Placement("item2")];
        Other = Placement("other");
        ItemSized = [Sized("item1"), Sized("item2")];
        OtherSized = Sized("other");
    }

    private static WindowPlacement Placement(string prefix) => new(G, prefix, sized: true, defaultW: 50f, defaultH: 50f);
    private static Knob<bool> Sized(string prefix) => G.Toggle(prefix + "sized", prefix + "sized", false, Tier.Hidden);
}
