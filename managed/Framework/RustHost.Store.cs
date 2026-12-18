using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustStoreBuyQuote
{
    public byte Ok;
    public byte CapReason;
    public byte Stackable;
    private byte _p0;
    public uint UnitPrice;
    public uint BaseCost;
    public uint PlayerGold;
    public int AffordableMax;
    public int MaxStack;
    public int StoreStack;
    public byte InvW;
    public byte InvH;
    private byte _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustStoreSellQuote
{
    public byte Ok;
    public byte Status;
    public byte Equipped;
    public byte CapReason;
    public uint Price;
    public uint BaseCost;
    public int StoreGold;
    public int MaxBuyPrice;
    public int StackSize;
    public int MaxStack;
    public int SellMax;
    public byte MarkDown;
    public byte BmMarkDown;
    public byte Stolen;
    private byte _p0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustStoreBuyPromptCore
{
    public int MaxQty;
    public int Qty;
    public uint UnitPrice;
    public uint PlayerGold;
    public byte Replace;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustStoreMultiBuyStatus
{
    public byte Act;
    public byte StopReason;
    public byte Active;
    private byte _p0;
    public ushort FailFeedback;
    private ushort _p1;
    public uint Oid;
    public int Bought;
    public int Total;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustStoreBulkSellStatus
{
    public byte Act;
    public byte StopReason;
    public byte Active;
    private byte _p0;
    public ushort FailFeedback;
    private ushort _p1;
    public uint Oid;
    public int SellQty;
    public int OrigStack;
}

public static unsafe partial class RustHost
{
    internal const byte FastBuyOff = 0, FastBuyClick = 1, FastBuyModifier = 2;
    internal const byte QuickSellOff = 0, QuickSellShiftRight = 1, QuickSellShiftLeft = 2, QuickSellCtrlLeft = 3, QuickSellClick = 4;
    internal const byte SellStatusOk = 0, SellStatusStolenRefused = 1, SellStatusRestricted = 2, SellStatusMerchantCantAfford = 3, SellStatusZeroValue = 4;
    internal const byte StoreActNone = 0, StoreActBuyOne = 1, StoreActBuyMulti = 2, StoreActSell = 3, StoreActRefuseEquipped = 4, StoreActSellMulti = 5;
    internal const byte CapReasonNone = 0, CapReasonNonStackable = 1, CapReasonGold = 2, CapReasonBagLimit = 3, CapReasonBatchCap = 4,
                        CapReasonInStack = 5, CapReasonMerchantGold = 6, CapReasonZeroValue = 7;
    internal const byte QueueStepNone = 0, QueueStepSend = 1, QueueStepDone = 2, QueueStepStopped = 3;
    internal const byte SellStepNone = 0, SellStepSendSplit = 1, SellStepSendSell = 2, SellStepDone = 3, SellStepStopped = 4;
    internal const byte StopNone = 0, StopCancelled = 1, StopStoreClosed = 2, StopDeclined = 3, StopOutOfStock = 4, StopTimeout = 5;
    internal const ushort FeedbackPlotItem = 0x63, FeedbackContainerNotEmpty = 0x64, FeedbackCantBuyItem = 0x65;   // not-an-offset: CNWSCreature::SendFeedbackMessage IDs
    internal const ushort FeedbackNotEnoughGold = 0x66, FeedbackTxSucceeded = 0x67;                              // not-an-offset: CNWSCreature::SendFeedbackMessage IDs
    internal const ushort FeedbackMerchantNotEnoughGold = 0xf9, FeedbackStolenRefused = 0xfa, FeedbackRestrictedItem = 0xfb; // not-an-offset: CNWSCreature::SendFeedbackMessage IDs
    internal const int MultiBuyMaxQty = 999;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_init(nint hooks, nint frames, nuint openBuyPromptCb, nuint openSellPromptCb, nuint noticeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_store_set_modes(byte fastBuyMode, byte quickSellMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_is_open();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_is_equipped(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_trade_radial_fn_kind(nint fnPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_store_item_gui_icon(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_buy_quote(uint oid, RustStoreBuyQuote* outQuote);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_sell_quote(uint oid, RustStoreSellQuote* outQuote);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_start_multi_buy(uint oid, int qty, uint targetOwner);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_cancel_multi_buy();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_store_tick_multi_buy(long nowMs, RustStoreMultiBuyStatus* outStatus);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_store_multi_buy_progress(RustStoreMultiBuyStatus* outStatus);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_start_bulk_sell(uint oid, int qty, int hintPage);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_cancel_bulk_sell();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_store_tick_bulk_sell(long nowMs, RustStoreBulkSellStatus* outStatus);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_store_bulk_sell_progress(RustStoreBulkSellStatus* outStatus);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_classify_store_click(
        byte enabled, byte fastBuyMode, byte multiBuy, byte shift, byte ctrl, byte alt, byte rightClick);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_store_classify_inv_click(
        byte enabled, byte storeOpen, byte quickSellMode, byte multiSell, byte guardEquipped, byte isEquipped,
        byte isContainer, byte rightClick, byte shift, byte ctrl, byte alt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_store_buy_affordable_max(uint unitPrice, uint playerGold, int cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_store_buy_cap(
        uint unitPrice, uint playerGold, int maxStack, int storeStack, byte invW, byte invH, byte* outReason);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_store_sell_stack_price(
        int qty, int stackSize, uint totalBaseCost, byte stolen, byte markDown, byte bmMarkDown, int maxBuyPrice);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_store_sell_cap(
        int stackSize, uint totalBaseCost, byte stolen, byte markDown, byte bmMarkDown, int maxBuyPrice, int storeGold, byte* outReason);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_store_buy_clamp_qty(int maxQty, int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_store_buy_chip_qty(int idx, int maxQty);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_store_buy_step_mods(int mods);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_store_buy_apply_digit(RustStoreBuyPromptCore* state, int digit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_store_buy_apply_backspace(RustStoreBuyPromptCore* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_store_buy_total_cost(int qty, uint unitPrice);

    internal static byte StoreInit(HookService hooks, nuint openBuyPromptCb, nuint openSellPromptCb, nuint noticeCb)
        => cxrs_store_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, openBuyPromptCb, openSellPromptCb, noticeCb);

    internal static void StoreSetModes(byte fastBuyMode, byte quickSellMode)
        => cxrs_store_set_modes(fastBuyMode, quickSellMode);

    internal static bool StoreIsOpen() => cxrs_store_is_open() != 0;
    internal static bool StoreIsEquipped(uint oid) => cxrs_store_is_equipped(oid) != 0;
    internal static byte StoreTradeRadialFnKind(IntPtr fnPtr) => cxrs_store_trade_radial_fn_kind(fnPtr);
    internal static IntPtr StoreItemGuiIcon(uint oid) => cxrs_store_item_gui_icon(oid);

    internal static bool StoreBuyQuote(uint oid, out RustStoreBuyQuote quote)
    {
        RustStoreBuyQuote q = default;
        byte ok = cxrs_store_buy_quote(oid, &q);
        quote = q;
        return ok != 0;
    }

    internal static bool StoreSellQuote(uint oid, out RustStoreSellQuote quote)
    {
        RustStoreSellQuote q = default;
        byte ok = cxrs_store_sell_quote(oid, &q);
        quote = q;
        return ok != 0;
    }

    internal static bool StoreStartMultiBuy(uint oid, int qty, uint targetOwner)
        => cxrs_store_start_multi_buy(oid, qty, targetOwner) != 0;

    internal static bool StoreCancelMultiBuy() => cxrs_store_cancel_multi_buy() != 0;

    internal static RustStoreMultiBuyStatus StoreTickMultiBuy(long nowMs)
    {
        RustStoreMultiBuyStatus st = default;
        cxrs_store_tick_multi_buy(nowMs, &st);
        return st;
    }

    internal static RustStoreMultiBuyStatus StoreMultiBuyProgress()
    {
        RustStoreMultiBuyStatus st = default;
        cxrs_store_multi_buy_progress(&st);
        return st;
    }

    internal static bool StoreStartBulkSell(uint oid, int qty, int hintPage = -1)
        => cxrs_store_start_bulk_sell(oid, qty, hintPage) != 0;

    internal static bool StoreCancelBulkSell() => cxrs_store_cancel_bulk_sell() != 0;

    internal static RustStoreBulkSellStatus StoreTickBulkSell(long nowMs)
    {
        RustStoreBulkSellStatus st = default;
        cxrs_store_tick_bulk_sell(nowMs, &st);
        return st;
    }

    internal static RustStoreBulkSellStatus StoreBulkSellProgress()
    {
        RustStoreBulkSellStatus st = default;
        cxrs_store_bulk_sell_progress(&st);
        return st;
    }

    internal static byte StoreClassifyStoreClick(
        bool enabled, byte fastBuyMode, bool multiBuy, bool shift, bool ctrl, bool alt, bool rightClick)
        => cxrs_store_classify_store_click(
            enabled ? (byte)1 : (byte)0, fastBuyMode, multiBuy ? (byte)1 : (byte)0,
            shift ? (byte)1 : (byte)0, ctrl ? (byte)1 : (byte)0, alt ? (byte)1 : (byte)0,
            rightClick ? (byte)1 : (byte)0);

    internal static byte StoreClassifyInvClick(
        bool enabled, bool storeOpen, byte quickSellMode, bool multiSell, bool guardEquipped, bool isEquipped,
        bool isContainer, bool rightClick, bool shift, bool ctrl, bool alt)
        => cxrs_store_classify_inv_click(
            enabled ? (byte)1 : (byte)0, storeOpen ? (byte)1 : (byte)0, quickSellMode,
            multiSell ? (byte)1 : (byte)0, guardEquipped ? (byte)1 : (byte)0,
            isEquipped ? (byte)1 : (byte)0, isContainer ? (byte)1 : (byte)0,
            rightClick ? (byte)1 : (byte)0, shift ? (byte)1 : (byte)0,
            ctrl ? (byte)1 : (byte)0, alt ? (byte)1 : (byte)0);

    internal static int StoreBuyAffordableMax(uint unitPrice, uint playerGold, int cap = MultiBuyMaxQty)
        => cxrs_store_buy_affordable_max(unitPrice, playerGold, cap);

    internal static int StoreBuyCap(
        uint unitPrice, uint playerGold, int maxStack, int storeStack, byte invW, byte invH, out byte reason)
    {
        byte r = 0;
        int cap = cxrs_store_buy_cap(unitPrice, playerGold, maxStack, storeStack, invW, invH, &r);
        reason = r;
        return cap;
    }

    internal static uint StoreSellStackPrice(
        int qty, int stackSize, uint totalBaseCost, bool stolen, byte markDown, byte bmMarkDown, int maxBuyPrice)
        => cxrs_store_sell_stack_price(
            qty, stackSize, totalBaseCost, stolen ? (byte)1 : (byte)0, markDown, bmMarkDown, maxBuyPrice);

    internal static int StoreSellCap(
        int stackSize, uint totalBaseCost, bool stolen, byte markDown, byte bmMarkDown, int maxBuyPrice, int storeGold, out byte reason)
    {
        byte r = 0;
        int cap = cxrs_store_sell_cap(
            stackSize, totalBaseCost, stolen ? (byte)1 : (byte)0, markDown, bmMarkDown, maxBuyPrice, storeGold, &r);
        reason = r;
        return cap;
    }

    internal static int StoreBuyClampQty(int maxQty, int v) => cxrs_store_buy_clamp_qty(maxQty, v);
    internal static int StoreBuyChipQty(int idx, int maxQty) => cxrs_store_buy_chip_qty(idx, maxQty);
    internal static int StoreBuyStepMods(int mods) => cxrs_store_buy_step_mods(mods);

    internal static void StoreBuyApplyDigit(ref RustStoreBuyPromptCore state, int digit)
    {
        fixed (RustStoreBuyPromptCore* p = &state) cxrs_store_buy_apply_digit(p, digit);
    }

    internal static void StoreBuyApplyBackspace(ref RustStoreBuyPromptCore state)
    {
        fixed (RustStoreBuyPromptCore* p = &state) cxrs_store_buy_apply_backspace(p);
    }

    internal static ulong StoreBuyTotalCost(int qty, uint unitPrice) => cxrs_store_buy_total_cost(qty, unitPrice);
}
