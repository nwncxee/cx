using System;
using CX.Framework;
using CX.Ui;
using CX.Services.Setup;

namespace CX.Services.Inventory;

/// <summary>The <c>inventory</c> group: the master (off = the stock panel), the look, size and page count, the
/// window's own typeface and outline (<see cref="Text"/>, Chat-only, its text size following <see cref="Size"/>), and
/// the window position as Hidden state (<see cref="Placed"/> false until the player first drags it, so a fresh install
/// centres). Every row may be held by a server; the overrides no knob exposes are in <c>docs/ui-policy-contract.md</c>.</summary>
internal static class InventoryKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, DragDrop, Search, Kilograms, AboveNui, Placed, TakeAll, MovePage, Sort, SortReturn, DragScroll, ClickGrab, EscClosesContainerFirst,
        SortColumns, SortUnusableLast, SortUnknownTogether, SortMerge;
    internal static readonly Knob<string> Mode, SortBy, SortFrom;
    internal static readonly Knob<float> Size, Opacity, MovePace, X, Y;
    internal static readonly TextStyle Text;
    internal static readonly WindowPlacement Placement;
    /// <summary>What each character locked and set the pages to (<see cref="InventorySort"/>).</summary>
    internal static readonly KnobBag Places;
    /// <summary>The player's own groups of items (<see cref="Framework.ItemGroups"/>), the same for every character.</summary>
    internal static readonly KnobBag Groups;

    /// <summary>The <see cref="Mode"/> values: vanilla page tabs, or one view scrolling through every page.</summary>
    internal const string ModeTabbed = "tabbed", ModeScrolled = "scrolled";

    /// <summary>The <see cref="SortBy"/> values, in the order of <c>RustHost.InvOrder*</c>, and the <see cref="SortFrom"/> ones, in that of
    /// the bits <c>RustHost.InvPackRight</c> and <c>InvPackBottom</c>; and as the settings and the Sort menu name them.</summary>
    internal static readonly string[] SortOrders = { "fit", "kind", "value", "weight", "name" },
                                      SortCorners = { "topleft", "topright", "bottomleft", "bottomright" },
                                      SortOrderNames = { "Best fit", "Kind", "Value", "Weight", "Name" },
                                      SortCornerNames = { "Top left", "Top right", "Bottom left", "Bottom right" };

    /// <summary>How the player wants a sort to arrange the items.</summary>
    internal static RustSortHow SortHow() => new()
    {
        Order = (byte)Math.Max(0, Array.IndexOf(SortOrders, SortBy.V)),
        Pack = (byte)(Math.Max(0, Array.IndexOf(SortCorners, SortFrom.V)) | (SortColumns.V ? RustHost.InvPackDown : 0)),
        Opts = (byte)((SortUnusableLast.V ? RustHost.InvOptUnusableLast : 0) | (SortUnknownTogether.V ? RustHost.InvOptUnknownTogether : 0)
                      | (SortMerge.V ? RustHost.InvOptMerge : 0)),
    };

    static InventoryKnobs()
    {
        G = KnobGroup.Declare("inventory", "Interface", "Inventory", master: "Enable CX inventory window",
            masterHelp: "Replaces the stock inventory with a sharp, scalable window featuring search and optional continuous scrolling. Off uses the stock inventory.",
            masterDefault: false, masterChanged: InventoryService.MasterChanged, order: 242, title: "Inventory window");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, false, true).AllowServer();

        G.Section("Layout");
        Size = G.Slider("size", "Window scale", 0.75f, 3f, 0.05f, 1f, "x",
                        help: "Scales the inventory window relative to your UI size. Automatically shrinks to fit on screen.",
                        changed: InventoryService.Relayout).AllowServer();
        Opacity = G.Slider("opacity", "Background opacity", 0.25f, 1f, 0.05f, 0.97f, "",
                           help: "Background opacity of the inventory and container windows.").AllowServer();
        Mode = G.Dropdown("mode", "Page layout", new[] { ModeTabbed, ModeScrolled }, ModeScrolled, new[] { "Tabs", "Scroll" },
                          help: "Tabs matches the classic page tabs. Scroll combines all pages into one continuous scrollable view with page dividers.",
                          changed: InventoryService.Relayout).AllowServer();
        AboveNui = G.Toggle("abovenui", CX.Ui.Window.AboveNuiLabel, false, help: CX.Ui.Window.AboveNuiHelp).AllowServer();

        G.Section("Convenience");
        Search = G.Toggle("search", "Search box", true,
                          help: "Adds a filter box in the title bar that dims items whose names don't match, in your backpack and in an open container.",
                          changed: InventoryService.Relayout).AllowServer();
        TakeAll = G.Toggle("takeall", "Take all button", true,
                           help: "Adds a Take all button to open containers that transfers items into your backpack one at a time.",
                           changed: InventoryService.Relayout).AllowServer();
        MovePage = G.Toggle("movepage", "Move several items at once", true,
                            help: "Adds a Move page button to the backpack and open containers, and lets you drag a box around items, with Alt held if you start on one. What you pick up keeps its layout where you put it down: another page, a container, or a bag in your backpack.",
                            changed: InventoryService.Relayout).AllowServer();
        Sort = G.Toggle("sort", "Sort button", true,
                        help: "Adds a Sort button to the backpack. Its menu sorts one page or all of them, locks items in their places so that they come back to them, and sets what each page is for. Alt+click locks a single item.",
                        changed: InventoryService.Relayout).AllowServer();
        SortReturn = G.Toggle("sortreturn", "Gained items return to their place", true,
                              help: "When a locked item left your backpack and you get it back, it goes to its locked place by itself, if that place is free. An item you move by hand stays where you put it.",
                              changed: InventoryService.Relayout).AllowServer();
        SortBy = G.Dropdown("sortby", "Sort by", SortOrders, SortOrders[0], SortOrderNames,
                            help: "What a sort puts first. Best fit packs big items before small ones and leaves the most room. Kind keeps armor, weapons, potions and so on apart. Value and Weight start with the highest. Small items fill the gaps between larger ones.").AllowServer();
        SortFrom = G.Dropdown("sortfrom", "Sort from", SortCorners, SortCorners[0], SortCornerNames,
                              help: "The corner of a page that a sort fills first.").AllowServer();
        SortColumns = G.Toggle("sortcolumns", "Sort down the columns", false,
                               help: "Fills a page column by column. Off fills it row by row.").AllowServer();
        SortUnusableLast = G.Toggle("sortunusable", "Sort unusable items last", false,
                                    help: "Puts items your character cannot use after all others.").AllowServer();
        SortUnknownTogether = G.Toggle("sortunidentified", "Sort unidentified items together", false,
                                       help: "Puts unidentified items together, after the identified ones. Sorting by value always does.").AllowServer();
        SortMerge = G.Toggle("sortmerge", "Merge stacks when sorting", false,
                             help: "Puts stacks of the same item together before a sort. A locked stack takes from others and is never emptied. If an emptied stack was on your quickbar, its slot stops working.").AllowServer();
        MovePace = G.Slider("movepace", "Wait between moves", 0.5f, 5f, 0.1f, 0.5f, " s",
                            help: "On a server, the least time between two requests while Sort, Move page or Take all works through many items. They wait longer by themselves when the server is slow to answer. Single player does not wait.").AllowServer();
        Places = G.Bag("lock");
        Groups = G.Bag("group");
        DragScroll = G.Toggle("dragscroll", "Auto-scroll while dragging", false,
                              help: "In Scroll mode, holding a dragged item near the top or bottom edge scrolls the inventory automatically.",
                              changed: InventoryService.Relayout).AllowServer();
        DragDrop = G.Toggle("dropground", "Drag out to world", true,
                            help: "Dropping a dragged item into the world drops it on the ground, trades it, or uses potions on characters and party portraits. Off ignores world drops.").AllowServer();
        ClickGrab = G.Toggle("clickgrab", "One-click to grab items", true,
                             help: "Clicking an item once picks it up onto the cursor so you can move it and click again to place or drop it, matching vanilla inventory behaviour. Holding and dragging still works.",
                             changed: InventoryService.Relayout).AllowServer();
        Kilograms = G.Toggle("kilograms", "Weight in kilograms", false,
                             help: "Shows item weight in kilograms in tooltips (1 lb = 0.45 kg) while keeping pounds on the main window.").AllowServer();
        EscClosesContainerFirst = G.Toggle("esccontainerfirst", "Esc closes container first", true,
                                           help: "Pressing Escape while a container is open closes the container first and keeps your inventory open; a second press closes the inventory. Off closes both at once.").AllowServer();
        G.Section("Text");
        Text = new TextStyle(G, "the inventory", sized: false, changed: InventoryService.Relayout, tier: Tier.ChatOnly);
        Placement = new WindowPlacement(G);
        X = Placement.X; Y = Placement.Y; Placed = Placement.Placed;
    }
}
