using CX.Framework;
using CX.Ui;
using CX.Services.Setup;

namespace CX.Services.Quickbar;

/// <summary>The <c>quickbar</c> group and the storage <see cref="QuickbarService"/> reads: the master (off = the stock
/// bar and compass untouched; live both ways), the CX bar (<see cref="Replace"/>: CX draws it, anywhere, its sets
/// stacked or side by side, keys bound by hovering), its flat-look colours, the stock bar's placement rows and the
/// compass (a row of this group that the panel shows under Map). Touched from <c>QuickbarService.Initialize</c>, so the group declares whether the hook arms.</summary>
internal static class QuickbarKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Bars, Hidden, Compass, Replace, Labels, Locked, LockSlots, AboveNui;
    internal static readonly Knob<int> Align, Rows;
    internal static readonly Knob<string> Arrange, Orient, Anchor;
    internal static readonly Knob<string> PlainOrient, ShiftOrient, CtrlOrient;
    internal static readonly Knob<string> PlainAnchor, ShiftAnchor, CtrlAnchor;
    /// <summary>Per-row orientations (Plain, Shift, Ctrl) used when <see cref="Arrange"/> is <see cref="Loose"/>.</summary>
    internal static readonly Knob<string>[] LooseOrients;
    internal static readonly Knob<float> Size, CellWidth, Opacity, GapX, GapY;
    /// <summary>The key rows of the plain, Shift and Ctrl sets.</summary>
    internal static readonly Knob<string>[] Keys;
    /// <summary>The flat look's colours, RGBA.</summary>
    internal static readonly TextStyle Text;
    internal static readonly WindowPlacement Placement;
    /// <summary>Independent saved positions for each row when <see cref="Arrange"/> is <see cref="Loose"/>.</summary>
    internal static readonly WindowPlacement[] LoosePlacements;

    /// <summary>The <see cref="Arrange"/> values.</summary>
    internal const string Stacked = "stacked", SideBySide = "side", Loose = "loose";
    /// <summary>The per-bar orientation values in <see cref="Loose"/> layout.</summary>
    internal const string OrientHorizontal = "horizontal", OrientVertical = "vertical";
    /// <summary>The stock F1..F12 row each set's keys default to, with the set's modifier in front.</summary>
    internal static readonly string[] DefaultKeys =
    {
        "F1 F2 F3 F4 F5 F6 F7 F8 F9 F10 F11 F12",
        "Shift+F1 Shift+F2 Shift+F3 Shift+F4 Shift+F5 Shift+F6 Shift+F7 Shift+F8 Shift+F9 Shift+F10 Shift+F11 Shift+F12",
        "Ctrl+F1 Ctrl+F2 Ctrl+F3 Ctrl+F4 Ctrl+F5 Ctrl+F6 Ctrl+F7 Ctrl+F8 Ctrl+F9 Ctrl+F10 Ctrl+F11 Ctrl+F12",
    };

    static QuickbarKnobs()
    {
        G = KnobGroup.Declare("quickbar", "Interface", "Quickbar", master: "Enable quickbar & compass tweaks",
            masterHelp: "Enables the custom CX quickbar and layout tweaks for the stock quickbar and compass. Off leaves the stock HUD unchanged.",
            masterChanged: QuickbarService.LayoutChanged, order: 230, title: "Quickbar & compass",
            header: "Turn on \"Use CX quickbar\" to drag the bar anywhere, show multiple rows at once, and bind keys by hovering slots.");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, true, true).AllowServer();

        G.Section("CX quickbar");
        Replace = G.Toggle("replace", "Use CX quickbar", false, changed: QuickbarService.LayoutChanged,
                           help: "Replaces the game's quickbar with CX's draggable, multi-row bar with hover keybinding. Clicks, menus, and drag-and-drop work normally.").Ladder(SetupKnobs.Interface, false, false, true).AllowServer();
        Rows = G.Dropdown("rows", "Visible rows", new[] { 1, 2, 3 }, 1, new[] { "1 (as vanilla)", "2 (+ Shift)", "3 (+ Shift, Ctrl)" }, changed: QuickbarService.Relayout,
                          help: "Shows 1, 2, or all 3 quickbar sets (Plain, Shift, Ctrl) at once. With 1 row, holding Shift or Ctrl swaps sets like the stock bar.").AllowServer();
        Arrange = G.Dropdown("arrange", "Row layout", new[] { Stacked, SideBySide, Loose }, Stacked,
                             new[] { "Stacked", "Side by side", "Loose" },
                             changed: QuickbarService.Relayout,
                             help: "Places quickbar sets stacked beside each other, lined up end to end, or as separate bars you can drag anywhere independently.").AllowServer();
        Orient = G.Dropdown("orient", "Bar orientation",
                            new[] { OrientHorizontal, OrientVertical }, OrientHorizontal,
                            new[] { "Horizontal", "Vertical" },
                            changed: QuickbarService.Relayout,
                            help: "Arranges the CX quickbar horizontally or vertically in Stacked and Side by side layouts.").AllowServer();
        Orient.ShowIf = static () => !IsLoose;
        PlainOrient = G.Dropdown("plain_orient", "Plain bar orientation",
                                 new[] { OrientHorizontal, OrientVertical }, OrientHorizontal,
                                 new[] { "Horizontal", "Vertical" },
                                 changed: QuickbarService.Relayout,
                                 help: "Arranges the Plain quickbar horizontally or vertically in Loose layout.").AllowServer();
        PlainOrient.ShowIf = static () => IsLoose;
        ShiftOrient = G.Dropdown("shift_orient", "Shift bar orientation",
                                 new[] { OrientHorizontal, OrientVertical }, OrientHorizontal,
                                 new[] { "Horizontal", "Vertical" },
                                 changed: QuickbarService.Relayout,
                                 help: "Arranges the Shift quickbar horizontally or vertically in Loose layout.").AllowServer();
        ShiftOrient.ShowIf = static () => IsLoose && Rows.V >= 2;
        CtrlOrient = G.Dropdown("ctrl_orient", "Ctrl bar orientation",
                                new[] { OrientHorizontal, OrientVertical }, OrientHorizontal,
                                new[] { "Horizontal", "Vertical" },
                                changed: QuickbarService.Relayout,
                                help: "Arranges the Ctrl quickbar horizontally or vertically in Loose layout.").AllowServer();
        CtrlOrient.ShowIf = static () => IsLoose && Rows.V >= 3;
        LooseOrients = new[] { PlainOrient, ShiftOrient, CtrlOrient };
        Size = G.Slider("size", "Bar scale", 0.5f, 3f, 0.05f, 1f, "x",
                        help: "Scales the CX quickbar buttons relative to your UI size.", changed: QuickbarService.Relayout).AllowServer();
        CellWidth = G.Slider("cellwidth", "Slot width", 1f, 2f, 0.05f, 1f, "x",
                             help: "Width of each CX quickbar button relative to its height. 1x is square; 2x matches vanilla's 2:1 wide buttons.",
                             changed: QuickbarService.Relayout).Ladder(SetupKnobs.Layout, 1f, 1.4f).AllowServer();   // 1.4: as wide a bar as the game's
        Opacity = G.Slider("opacity", "Background opacity", 0.20f, 1f, 0.05f, 0.92f, "",
                           help: "Background opacity of the CX quickbar.").AllowServer();
        Labels = G.Toggle("labels", "Show key labels", true,
                          help: "Displays each slot's bound key in the corner of the button.").AllowServer();
        Locked = G.Toggle("locked", "Lock bar position", false, changed: QuickbarService.Relayout,
                          help: "Hides the drag handle so you don't move the bar by accident.").AllowServer();
        LockSlots = G.Toggle("lockslots", "Lock slot order", false,
                             help: "Prevents dragging buttons onto each other to swap them. Dragging items or spells onto the bar still works.").AllowServer();
        AboveNui = G.Toggle("abovenui", CX.Ui.Window.AboveNuiLabel, false,
                            help: "Draws the CX quickbar on top of server NUI windows so it stays clickable when overlapping. Off lets NUI windows cover it.").AllowServer();
        Anchor = G.Dropdown("anchor", "Anchor point", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels,
                            tier: Tier.Advanced, help: UiAnchor.AnchorHelp, changed: QuickbarService.Reanchor).AllowServer();
        Anchor.ShowIf = static () => !IsLoose;
        PlainAnchor = G.Dropdown("plain_anchor", "Plain bar anchor", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels,
                                 tier: Tier.Advanced, help: UiAnchor.AnchorHelp, changed: static () => QuickbarService.ReanchorLoose(0)).AllowServer();
        PlainAnchor.ShowIf = static () => IsLoose;
        ShiftAnchor = G.Dropdown("shift_anchor", "Shift bar anchor", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels,
                                 tier: Tier.Advanced, help: UiAnchor.AnchorHelp, changed: static () => QuickbarService.ReanchorLoose(1)).AllowServer();
        ShiftAnchor.ShowIf = static () => IsLoose && Rows.V >= 2;
        CtrlAnchor = G.Dropdown("ctrl_anchor", "Ctrl bar anchor", UiAnchor.ModeKeys, UiAnchor.ModeAuto, UiAnchor.ModeLabels,
                                tier: Tier.Advanced, help: UiAnchor.AnchorHelp, changed: static () => QuickbarService.ReanchorLoose(2)).AllowServer();
        CtrlAnchor.ShowIf = static () => IsLoose && Rows.V >= 3;
        G.Button("bind", "Bind keys by hovering", QuickbarService.StartBinding,
                 help: "Enter quick-bind mode: hover any CX quickbar slot and press a key (or Shift/Ctrl/Alt chord). Backspace clears; Esc finishes.");
        GapX = G.Slider("gapx", "Horizontal gap", 0f, 24f, 1f, QuickbarLayout.GapPx, "px", Tier.Advanced, changed: QuickbarService.Relayout,
                        help: "Horizontal spacing between buttons (and stacked vertical columns) before bar scaling.").AllowServer();
        GapY = G.Slider("gapy", "Vertical gap", 0f, 24f, 1f, QuickbarLayout.GapPx, "px", Tier.Advanced, changed: QuickbarService.Relayout,
                        help: "Vertical spacing between buttons (and stacked horizontal rows) before bar scaling.").AllowServer();
        Text = new TextStyle(G, "the CX quickbar", sized: false, outline: 1, changed: QuickbarService.Relayout, tier: Tier.Advanced);
        G.Button("resetpos", "Reset bar positions", QuickbarService.ResetPositions, Tier.Advanced, confirm: true,
                 help: "Moves the CX quickbar (and each loose row) back to its default position.");

        G.Section("Keybindings");
        Keys = new Knob<string>[QuickbarLayout.Sets];
        string[] keyNames = { "keys", "shiftkeys", "ctrlkeys" }, keyLabels = { "Plain keys", "Shift set keys", "Ctrl set keys" };
        for (int set = 0; set < Keys.Length; set++)
            Keys[set] = G.Text(keyNames[set], keyLabels[set], DefaultKeys[set], Tier.Advanced, changed: QuickbarService.KeysChanged,
                               keys: (row, code) => QuickbarKeys.Holds(row, code, KeyNames.Code),
                               help: "Twelve space-separated key names from left to right (e.g. F1, Shift+Q, or - for unbound). Updated automatically by hover binding.").AllowServer();
        G.Button("resetkeys", "Reset keys to F1-F12", QuickbarService.ResetKeys, Tier.Advanced, confirm: true,
                 help: "Restores all three rows to the default F1-F12, Shift+F1-F12, and Ctrl+F1-F12 bindings.");

        G.Section("General");
        Hidden = G.Toggle("hidden", "Hide quickbar", false,
                          help: "Moves the quickbar off-screen. CX quickbar keybinds still work while hidden.",
                          changed: QuickbarService.LayoutChanged).AllowServer();
        Compass = G.Toggle("compass", "Show compass", true,
                           help: "Shows or hides the stock HUD compass.").AllowServer()
                   .InPanel(submenu: "Map", order: 247, title: "Compass", section: "");   // beside the minimap; the key stays quickbar.compass

        G.Section("Stock quickbar");
        Align = G.Dropdown("align", "Horizontal alignment", new[] { (int)QbarAlign.Left, (int)QbarAlign.Center, (int)QbarAlign.Right },
                           (int)QbarAlign.Center, new[] { "left", "centre", "right" }, tier: Tier.Advanced,
                           help: "Aligns the stock quickbar to the left, centre, or right along the bottom edge.", changed: QuickbarService.LayoutChanged).AllowServer();
        Bars = G.Toggle("bars", "Side background bars", true, Tier.Advanced,
                        help: "Draws dark bars filling the space beside the stock quickbar and below chat.",
                        changed: QuickbarService.LayoutChanged).AllowServer();
        Placement = new WindowPlacement(G, anchor: Anchor);
        LoosePlacements = new[]
        {
            new WindowPlacement(G, prefix: "plain_", anchor: PlainAnchor),
            new WindowPlacement(G, prefix: "shift_", anchor: ShiftAnchor),
            new WindowPlacement(G, prefix: "ctrl_", anchor: CtrlAnchor),
        };
    }

    /// <summary>The alignment <see cref="Align"/> stores.</summary>
    internal static QbarAlign Alignment => (QbarAlign)Align.V;

    /// <summary>True when each visible quickbar row is arranged as its own movable bar.</summary>
    internal static bool IsLoose => Arrange.V == Loose;

    /// <summary>True when the combined CX quickbar (Stacked or Side by side) is oriented vertically.</summary>
    internal static bool IsVertical => Orient.V == OrientVertical;

    /// <summary>True when loose bar <paramref name="bar"/> (0 = Plain, 1 = Shift, 2 = Ctrl) is oriented vertically.</summary>
    internal static bool IsLooseVertical(int bar)
        => (uint)bar < (uint)LooseOrients.Length && LooseOrients[bar].V == OrientVertical;

    /// <summary>The CX bar is what shows: the master and <see cref="Replace"/> on.</summary>
    internal static bool Cx => Enabled.V && Replace.V;
}
