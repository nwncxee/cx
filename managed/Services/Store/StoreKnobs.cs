using CX.Framework;
using CX.Services.Setup;

namespace CX.Services.Store;

/// <summary>The <c>store</c> group: fast buying and selling for both the stock store/inventory panels and CX's inventory
/// window. Placed under <c>Interface » Inventory</c> right below the inventory window group.</summary>
internal static class StoreKnobs
{
    internal const string FastBuyClick = "click", FastBuyModifier = "modifier", FastBuyOff = "off";
    internal const string QuickSellShiftRight = "shiftright", QuickSellShiftLeft = "shiftleft",
                          QuickSellCtrlLeft = "ctrlleft", QuickSellClick = "click", QuickSellOff = "off";

    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, MultiBuy, MultiSell, GuardEquipped, Tooltips;
    internal static readonly Knob<string> FastBuy, QuickSell;

    internal static byte FastBuyMode => FastBuy.V switch
    {
        FastBuyClick => RustHost.FastBuyClick,
        FastBuyModifier => RustHost.FastBuyModifier,
        _ => RustHost.FastBuyOff,
    };

    internal static byte QuickSellMode => QuickSell.V switch
    {
        QuickSellShiftRight => RustHost.QuickSellShiftRight,
        QuickSellShiftLeft => RustHost.QuickSellShiftLeft,
        QuickSellCtrlLeft => RustHost.QuickSellCtrlLeft,
        QuickSellClick => RustHost.QuickSellClick,
        _ => RustHost.QuickSellOff,
    };

    internal static string QuickSellHint => QuickSell.V switch
    {
        QuickSellShiftRight => "Shift+Right-click",
        QuickSellShiftLeft => "Shift+Click",
        QuickSellCtrlLeft => "Ctrl+Click",
        QuickSellClick => "Click",
        _ => "",
    };

    internal static string MultiSellHint => QuickSell.V == QuickSellShiftLeft ? "Shift+Right-click" : "Shift+Click";

    static StoreKnobs()
    {
        G = KnobGroup.Declare("store", "Interface", "Inventory",
            master: "Enable fast buying & selling",
            masterHelp: "Adds quick-sell shortcuts for both stock and CX inventory, live sell-price tooltips, bulk stack selling, and optional fast-buy / Shift+Click multi-buy in merchant stores.",
            masterDefault: true,
            order: 244,
            title: "Fast buying & selling");
        Enabled = G.Master!.Ladder(SetupKnobs.Interface, false, true, true).AllowServer();

        G.Section("Buying");
        FastBuy = G.Dropdown("fastbuy", "Store click to buy",
            new[] { FastBuyOff, FastBuyModifier, FastBuyClick },
            FastBuyOff,
            new[] { "Stock confirm", "Shift + Right-click", "Single click" },
            help: "Stock confirm keeps vanilla click behaviour. Shift + Right-click buys immediately on Shift+Right-click while keeping the confirm dialog on plain clicks. Single click buys immediately on left-click (dragging still places in a specific slot).",
            changed: StoreService.SyncModes).AllowServer();
        MultiBuy = G.Toggle("multibuy", "Shift+Left-click to buy multiple", false,
            help: "Hold Shift and left-click a stackable store item to open a quantity picker and buy multiple copies in a row.").AllowServer();

        G.Section("Selling");
        QuickSell = G.Dropdown("quicksell", "Inventory quick-sell",
            new[] { QuickSellShiftRight, QuickSellShiftLeft, QuickSellCtrlLeft, QuickSellClick, QuickSellOff },
            QuickSellShiftRight,
            new[] { "Shift + Right-click", "Shift + Left-click", "Ctrl + Left-click", "Single Left-click", "Off" },
            help: "Shortcut to sell an item straight to an open merchant without dragging or using the radial menu. Works in both the stock inventory and CX inventory, including open bags.",
            changed: StoreService.SyncModes).AllowServer();
        MultiSell = G.Toggle("multisell", "Shift+Left-click to sell multiple", true,
            help: "Hold Shift and left-click a stacked item while a merchant store is open (or Shift+Right-click if quick-sell uses Shift+Left-click) to open a quantity picker and sell part or all of the stack.").AllowServer();
        GuardEquipped = G.Toggle("guardequipped", "Protect equipped items from quick-sell", true,
            help: "Prevents quick-sell and bulk-sell shortcuts from selling worn equipment so you never accidentally sell your gear.").AllowServer();
        Tooltips = G.Toggle("tooltips", "Show sell prices in inventory tooltips", true,
            help: "While a merchant store is open, appends the merchant's offer price (or refusal reason) and your selling shortcuts to CX inventory tooltips.").AllowServer();
    }
}
