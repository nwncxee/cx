using CX.Framework;
using CX.Ui;

namespace CX.Services.Inventory;

/// <summary>The <c>inventory</c> group: the master (off = the stock panel), the look, size and page count, the
/// window's own typeface and outline (<see cref="Text"/>, Chat-only, its text size following <see cref="Size"/>), and
/// the window position as Hidden state (<see cref="Placed"/> false until the player first drags it, so a fresh install
/// centres). Every row may be held by a server; the overrides no knob exposes are in <c>docs/ui-policy-contract.md</c>.</summary>
internal static class InventoryKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, DragDrop, Search, Kilograms, AboveNui, Placed, TakeAll, DragScroll;
    internal static readonly Knob<string> Mode;
    internal static readonly Knob<float> Size, X, Y;
    internal static readonly TextStyle Text;

    /// <summary>The <see cref="Mode"/> values: vanilla page tabs, or one view scrolling through every page.</summary>
    internal const string ModeTabbed = "tabbed", ModeScrolled = "scrolled";
    private const float RectMax = 16384f;

    static InventoryKnobs()
    {
        G = KnobGroup.Declare("inventory", "Interface", "Game windows", master: "Enable the CX inventory window",
            masterHelp: "The inventory in CX's own window: the vanilla layout, sharp at any resolution, tabs or one view scrolling through every page, search. Off, the stock panel runs.",
            masterDefault: false, masterChanged: InventoryService.MasterChanged, order: 242, title: "Inventory");
        Enabled = G.Master!.AllowServer();
        Size = G.Slider("size", "Size", 0.75f, 3f, 0.05f, 1f, "x",
                        help: "Scale over the UI font scale. The window shrinks itself to fit the screen.", changed: InventoryService.Relayout).AllowServer();
        Mode = G.Dropdown("mode", "Pages", new[] { ModeTabbed, ModeScrolled }, ModeScrolled, new[] { "Tabs", "Scroll" },
                          help: "Tabs is the vanilla layout (a tab per page); Scroll replaces the tabs with a scrollbar that glides through every page, dividers marking where each begins.",
                          changed: InventoryService.Relayout).AllowServer();
        Search = G.Toggle("search", "Search box", true, help: "A box in the title bar that dims every item whose name doesn't match.",
                          changed: InventoryService.Relayout).AllowServer();
        DragScroll = G.Toggle("dragscroll", "Scroll while dragging", false,
                              help: "In Scroll mode, holding a dragged item at the top or bottom edge of the backpack or a container scrolls it. Off, the view stays put while you drag; the mouse wheel still scrolls it.",
                              changed: InventoryService.Relayout).AllowServer();
        TakeAll = G.Toggle("takeall", "Take all button", true,
                           help: "A Take all button in an open container's title bar: it takes every item into the backpack one at a time, each after the server confirms the last, no faster than a player clicking.",
                           changed: InventoryService.Relayout).AllowServer();
        Kilograms = G.Toggle("kilograms", "Kilograms tooltip", false,
                             help: "Hovering the weight shows it in kilograms (1 lb = 0.4536 kg). The window itself keeps the game's pounds.").AllowServer();
        DragDrop = G.Toggle("dropground", "Drag out to drop", true,
                            help: "Releasing a dragged item over the world acts as the stock panel does: on the ground it drops there, on another creature it offers a trade, on you or your associate a potion is drunk. Off: quickbar, barter and store drops still work; world drops are ignored.").AllowServer();
        AboveNui = G.Toggle("abovenui", CX.Ui.Window.AboveNuiLabel, false, help: CX.Ui.Window.AboveNuiHelp).AllowServer();
        G.Section("Text");
        Text = new TextStyle(G, "the inventory", sized: false, changed: InventoryService.Relayout, tier: Tier.ChatOnly);
        X = G.Slider("x", "x", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Y = G.Slider("y", "y", 0f, RectMax, 1f, 0f, tier: Tier.Hidden);
        Placed = G.Toggle("placed", "placed", false, Tier.Hidden);
    }
}
