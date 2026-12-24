using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvItemData
{
    public const uint FlagGhost = 1u << 0;
    public const uint FlagStackable = 1u << 1;
    public const uint FlagContainer = 1u << 2;
    public const uint FlagCastSpell = 1u << 3;
    public const uint FlagUnusable = 1u << 4;
    public const uint FlagUnidentified = 1u << 5;

    public uint Oid;
    public int X, Y, W, H, Stack, BaseId;
    public uint SlotMask, Flags;

    public readonly bool Ghost => (Flags & FlagGhost) != 0;
    public readonly bool Stackable => (Flags & FlagStackable) != 0;
    public readonly bool Container => (Flags & FlagContainer) != 0;
    public readonly bool CastSpell => (Flags & FlagCastSpell) != 0;
    public readonly bool Unusable => (Flags & FlagUnusable) != 0;
    public readonly bool Unidentified => (Flags & FlagUnidentified) != 0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvRect
{
    public uint Oid;
    public int X, Y, W, H;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvLabelKey
{
    public uint CreatureId;
    public byte HasStats;
    public byte Strength;
    public short ArmorClass;
    public byte Expertise;
    public byte ImprovedExpertise;
    private ushort _pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvLabelState
{
    public RustInvLabelKey Last;
    public byte HasLast;
    public byte Stale;
    private ushort _pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvWarmupState
{
    public byte Phase;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
    public long StartedAt;
    public int EquipSeqAt;
    public int BagSeqAt;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvGoldCore
{
    public int Max;
    public int Amount;
    public byte Replace;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvGrabState
{
    public byte Phase;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvWorldHit
{
    public byte Kind;
    private byte _p0, _p1, _p2;
    public uint Oid;
    public int ObjType;
    public float Px, Py, Pz;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvCallbacks
{
    public nuint OnSetVisible;
    public nuint OnYield;
    public nuint OnNotice;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvFillBackpackResult
{
    public byte Ok;
    public byte EpochBumped;
    private byte _p0, _p1;
    public int Count;
    public int Gold;
    public int WeightTenths;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvFillLootResult
{
    public byte Open;
    public byte Reset;
    public byte IsItem;
    public byte EpochBumped;
    public byte ArrivedGrace;
    private byte _p0, _p1, _p2;
    public uint Oid;
    public int Pages;
    public int EnginePage;
    public int ArrivedPage;
    public int Count;
    public uint TitleLen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustInvStoreDrag
{
    public uint Oid;
    public int W;
    public int H;
}

public static unsafe partial class RustHost
{
    // ---- Pure inventory_core exports ----

    internal const byte InvGrabIdle = 0, InvGrabPressed = 1, InvGrabDragging = 2, InvGrabSticky = 3, InvGrabEatUp = 4;
    internal const byte InvGrabActNone = 0, InvGrabActArmed = 1, InvGrabActClick = 2, InvGrabActPickUp = 3,
                        InvGrabActDrop = 4, InvGrabActDoubleClick = 5, InvGrabActCancel = 6, InvGrabActEat = 7;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_flip_row(int y, int h, int rows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_footprint_clamp(
        int hx, int hy, int grabCx, int grabCy, int w, int h, int cols, int rows,
        int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_fits_grid(
        RustInvRect* items, nuint count, int x, int y, int w, int h, uint ignore,
        int cols, int rows, int pages);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_first_free_cell(
        RustInvRect* items, nuint count, byte* blanks, nuint blanksLen,
        int w, int h, int fromPage, int cols, int rows, int pages,
        int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_resolve_worn_ids(
        uint* boxes, nuint boxesLen, uint* worn, nuint wornLen, uint* outIds, nuint outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_warmup_step(
        RustInvWarmupState* state, byte canStart, byte inGame, byte invOpen, byte containerOpen,
        byte wornSent, byte arrived, long now, long timeoutTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_warmup_reset(RustInvWarmupState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_warmup_abort(RustInvWarmupState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_label_observe(RustInvLabelState* state, RustInvLabelKey* key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_label_invalidate(RustInvLabelState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_label_synced(RustInvLabelState* state, RustInvLabelKey* key);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_label_reset(RustInvLabelState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_loot_step_plan(
        int enginePage, int want, int pages, byte* outBounce, byte* outForward, int* outSteps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_gold_chip_amount(nuint chipIdx, int max);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_gold_clamp_set(int max, int v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_gold_step_mods(int mods);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_gold_apply_digit(RustInvGoldCore* state, int digit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_gold_apply_backspace(RustInvGoldCore* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_pick_reading_order(RustInvRect* items, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_centred_cell(float px, int size, int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_drop_cell(float hit, float origin, int size, int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_grab_press_left(RustInvGrabState* state, byte onItem, byte sameItem, int clicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_grab_motion(RustInvGrabState* state, byte crossedSlop, byte isGhost);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_grab_release_left(
        RustInvGrabState* state, byte clickGrab, byte canSticky, byte quickSellHandled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_grab_press_other(RustInvGrabState* state);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_grab_cancel(RustInvGrabState* state);

    internal static int InvFlipRow(int y, int h, int rows) => cxrs_inv_flip_row(y, h, rows);

    internal static byte InvGrabPressLeft(ref RustInvGrabState state, bool onItem, bool sameItem, int clicks)
    {
        fixed (RustInvGrabState* sp = &state)
            return cxrs_inv_grab_press_left(sp, onItem ? (byte)1 : (byte)0, sameItem ? (byte)1 : (byte)0, clicks);
    }

    internal static bool InvGrabMotion(ref RustInvGrabState state, bool crossedSlop, bool isGhost)
    {
        fixed (RustInvGrabState* sp = &state)
            return cxrs_inv_grab_motion(sp, crossedSlop ? (byte)1 : (byte)0, isGhost ? (byte)1 : (byte)0) != 0;
    }

    internal static byte InvGrabReleaseLeft(ref RustInvGrabState state, bool clickGrab, bool canSticky, bool quickSellHandled)
    {
        fixed (RustInvGrabState* sp = &state)
            return cxrs_inv_grab_release_left(
                sp,
                clickGrab ? (byte)1 : (byte)0,
                canSticky ? (byte)1 : (byte)0,
                quickSellHandled ? (byte)1 : (byte)0);
    }

    internal static byte InvGrabPressOther(ref RustInvGrabState state)
    {
        fixed (RustInvGrabState* sp = &state)
            return cxrs_inv_grab_press_other(sp);
    }

    internal static bool InvGrabCancel(ref RustInvGrabState state)
    {
        fixed (RustInvGrabState* sp = &state)
            return cxrs_inv_grab_cancel(sp) != 0;
    }

    internal static void InvFootprintClamp(
        int hx, int hy, int grabCx, int grabCy, int w, int h, int cols, int rows,
        out int x, out int y)
    {
        int rx = 0, ry = 0;
        cxrs_inv_footprint_clamp(hx, hy, grabCx, grabCy, w, h, cols, rows, &rx, &ry);
        x = rx;
        y = ry;
    }

    internal static bool InvFitsGrid(
        ReadOnlySpan<RustInvRect> items, int x, int y, int w, int h, uint ignore,
        int cols, int rows, int pages)
    {
        fixed (RustInvRect* ip = items)
            return cxrs_inv_fits_grid(ip, (nuint)items.Length, x, y, w, h, ignore, cols, rows, pages) != 0;
    }

    internal static bool InvFirstFreeCell(
        ReadOnlySpan<RustInvRect> items, ReadOnlySpan<byte> blanks,
        int w, int h, int fromPage, int cols, int rows, int pages,
        out int x, out int y)
    {
        int rx = -1, ry = -1;
        fixed (RustInvRect* ip = items)
        fixed (byte* bp = blanks)
        {
            byte found = cxrs_inv_first_free_cell(
                ip, (nuint)items.Length, bp, (nuint)blanks.Length,
                w, h, fromPage, cols, rows, pages, &rx, &ry);
            x = rx;
            y = ry;
            return found != 0;
        }
    }

    internal static void InvResolveWornIds(
        ReadOnlySpan<uint> boxes, ReadOnlySpan<uint> worn, Span<uint> outIds)
    {
        fixed (uint* bp = boxes)
        fixed (uint* wp = worn)
        fixed (uint* op = outIds)
            cxrs_inv_resolve_worn_ids(bp, (nuint)boxes.Length, wp, (nuint)worn.Length, op, (nuint)outIds.Length);
    }

    internal static byte InvWarmupStep(
        ref RustInvWarmupState state, bool canStart, bool inGame, bool invOpen, bool containerOpen,
        bool wornSent, bool arrived, long now, long timeoutTicks)
    {
        fixed (RustInvWarmupState* sp = &state)
            return cxrs_inv_warmup_step(
                sp,
                canStart ? (byte)1 : (byte)0,
                inGame ? (byte)1 : (byte)0,
                invOpen ? (byte)1 : (byte)0,
                containerOpen ? (byte)1 : (byte)0,
                wornSent ? (byte)1 : (byte)0,
                arrived ? (byte)1 : (byte)0,
                now, timeoutTicks);
    }

    internal static void InvWarmupReset(ref RustInvWarmupState state)
    {
        fixed (RustInvWarmupState* sp = &state)
            cxrs_inv_warmup_reset(sp);
    }

    internal static void InvWarmupAbort(ref RustInvWarmupState state)
    {
        fixed (RustInvWarmupState* sp = &state)
            cxrs_inv_warmup_abort(sp);
    }

    internal static bool InvLabelObserve(ref RustInvLabelState state, in RustInvLabelKey key)
    {
        RustInvLabelKey copy = key;
        fixed (RustInvLabelState* sp = &state)
            return cxrs_inv_label_observe(sp, &copy) != 0;
    }

    internal static void InvLabelInvalidate(ref RustInvLabelState state)
    {
        fixed (RustInvLabelState* sp = &state)
            cxrs_inv_label_invalidate(sp);
    }

    internal static void InvLabelSynced(ref RustInvLabelState state, in RustInvLabelKey key)
    {
        RustInvLabelKey copy = key;
        fixed (RustInvLabelState* sp = &state)
            cxrs_inv_label_synced(sp, &copy);
    }

    internal static void InvLabelReset(ref RustInvLabelState state)
    {
        fixed (RustInvLabelState* sp = &state)
            cxrs_inv_label_reset(sp);
    }

    internal static void InvLootStepPlan(
        int enginePage, int want, int pages, out bool bounce, out bool forward, out int steps)
    {
        byte b = 0, f = 0;
        int s = 0;
        cxrs_inv_loot_step_plan(enginePage, want, pages, &b, &f, &s);
        bounce = b != 0;
        forward = f != 0;
        steps = s;
    }

    internal static int InvGoldChipAmount(int chipIdx, int max)
        => chipIdx < 0 ? 0 : cxrs_inv_gold_chip_amount((nuint)chipIdx, max);

    internal static int InvGoldClampSet(int max, int v) => cxrs_inv_gold_clamp_set(max, v);

    internal static int InvGoldStepMods(int mods) => cxrs_inv_gold_step_mods(mods);

    internal static void InvGoldApplyDigit(ref RustInvGoldCore state, int digit)
    {
        fixed (RustInvGoldCore* sp = &state)
            cxrs_inv_gold_apply_digit(sp, digit);
    }

    internal static void InvGoldApplyBackspace(ref RustInvGoldCore state)
    {
        fixed (RustInvGoldCore* sp = &state)
            cxrs_inv_gold_apply_backspace(sp);
    }

    internal static int InvPickReadingOrder(ReadOnlySpan<RustInvRect> items)
    {
        fixed (RustInvRect* ip = items)
            return cxrs_inv_pick_reading_order(ip, (nuint)items.Length);
    }

    internal static int InvCentredCell(float px, int size, int count)
        => cxrs_inv_centred_cell(px, size, count);

    internal static int InvDropCell(float hit, float origin, int size, int count)
        => cxrs_inv_drop_cell(hit, origin, size, count);

    // ---- Live cx_host inventory service exports ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_attach(nint hooks, nint frames, RustInvCallbacks* cbs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_set_armed(byte armed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_ours(nint panel, int show, uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_adopt();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_bag_seq();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_equip_seq();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_server_events(int* outPanelSeq, int* outPanelPage, int* outExtSeq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_can_warmup(nint panel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_bag_arrived(int page, int since);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_prune_bag_page(int page, int since);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_track_barter_add(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_track_bag_add(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_is_bartered(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_clear_bartered();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_stamp_worn_slot(nint item, uint slot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_inv_player_id();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_inv_my_panel();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_is_my_panel(nint panel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_container_mode(nint panel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_inv_item_nwc_object(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_mods();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_fill_backpack(
        RustInvItemData* equippedOut, nuint equippedCap,
        RustInvItemData* itemsOut, nuint itemsCap,
        RustInvFillBackpackResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_fill_loot(
        nint panel, uint curOid, byte curIsItem, long curOpenedAt, int curAwaiting,
        byte* fresh, nuint freshLen, long now, long grace,
        RustInvItemData* itemsOut, nuint itemsCap,
        byte* titleOut, nuint titleCap,
        RustInvFillLootResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_loot_step(nint panel, byte forward);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_close_container(nint panel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_invalidate_labels();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_reset_labels();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_refresh_labels(
        byte force, byte* acOut, nuint acCap, nuint* acLen,
        byte* maxWtOut, nuint maxWtCap, nuint* maxWtLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_item_name(uint oid, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_inv_item_tooltip(uint oid, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_status(byte visible);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_select_panel(int page);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_equip(uint oid, uint mask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_unequip(uint oid, int x, int y, uint target);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_move(uint oid, int x, int y, uint target);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_use_object(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_split(uint oid, int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_merge(uint dst, uint src);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_double_click(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_activate_radial(uint oid, int flagsOverride);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_pick_world(int sx, int sy, RustInvWorldHit* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_drop_verb(uint oid, byte notBackpack, RustInvWorldHit* hit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_inv_quick_button_at(int sx, int sy, int* outSlot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_assign_quick_button(nint button, uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_inv_gui_object_at(int sx, int sy, int* outTag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_inv_portrait_target(nint guiObj, uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_offer(nint boxPtr, uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_store_drag(RustInvStoreDrag* outDrag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_barter_drag(RustInvStoreDrag* outDrag);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_barter_remove(uint oid, int x, int globalY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_buy(uint oid, int x, int globalY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_price_in_store(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_sell(uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_drop_on(byte verb, uint oid, RustInvWorldHit* hit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_inv_gold_target(RustInvWorldHit* hit, uint* outTarget);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_send_gold(uint target, int amount, RustInvWorldHit* hit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_inv_gold();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_inv_gui_sound(byte* name, nuint len);

    internal static bool InvAttach(HookService hooks, in RustInvCallbacks cbs)
    {
        RustInvCallbacks copy = cbs;
        return cxrs_inv_attach(hooks.RustHandle, FrameRegistry.Global.RustHandle, &copy) != 0;
    }

    internal static void InvSetArmed(bool armed) => cxrs_inv_set_armed(armed ? (byte)1 : (byte)0);

    internal static bool InvOurs(nint panel, int show, uint oid) => cxrs_inv_ours(panel, show, oid) != 0;

    internal static void InvAdopt() => cxrs_inv_adopt();
    internal static int InvBagSeq() => cxrs_inv_bag_seq();
    internal static int InvEquipSeq() => cxrs_inv_equip_seq();

    internal static void InvServerEvents(out int panelSeq, out int panelPage, out int extSeq)
    {
        int ps = 0, pp = -1, es = 0;
        cxrs_inv_server_events(&ps, &pp, &es);
        panelSeq = ps;
        panelPage = pp;
        extSeq = es;
    }
    internal static bool InvCanWarmup(nint panel) => cxrs_inv_can_warmup(panel) != 0;
    internal static bool InvBagArrived(int page, int since) => cxrs_inv_bag_arrived(page, since) != 0;
    internal static void InvPruneBagPage(int page, int since) => cxrs_inv_prune_bag_page(page, since);
    internal static void InvTrackBarterAdd(uint oid) => cxrs_inv_track_barter_add(oid);
    internal static void InvTrackBagAdd(uint oid) => cxrs_inv_track_bag_add(oid);
    internal static bool InvIsBartered(uint oid) => cxrs_inv_is_bartered(oid) != 0;
    internal static void InvClearBartered() => cxrs_inv_clear_bartered();
    internal static void InvStampWornSlot(nint item, uint slot)
        => cxrs_inv_stamp_worn_slot(item, slot);
    internal static uint InvPlayerId() => cxrs_inv_player_id();
    internal static nint InvMyPanel() => cxrs_inv_my_panel();
    internal static bool InvIsMyPanel(nint panel) => cxrs_inv_is_my_panel(panel) != 0;
    internal static bool InvContainerMode(nint panel) => cxrs_inv_container_mode(panel) != 0;
    internal static nint InvItemNwcObject(uint oid) => cxrs_inv_item_nwc_object(oid);
    internal static int InvMods() => cxrs_inv_mods();

    internal static RustInvFillBackpackResult InvFillBackpack(
        Span<RustInvItemData> equippedOut, Span<RustInvItemData> itemsOut)
    {
        RustInvFillBackpackResult res = default;
        fixed (RustInvItemData* eq = equippedOut)
        fixed (RustInvItemData* it = itemsOut)
            cxrs_inv_fill_backpack(eq, (nuint)equippedOut.Length, it, (nuint)itemsOut.Length, &res);
        return res;
    }

    internal static RustInvFillLootResult InvFillLoot(
        nint panel, uint curOid, bool curIsItem, long curOpenedAt, int curAwaiting,
        ReadOnlySpan<bool> fresh, long now, long grace,
        Span<RustInvItemData> itemsOut, out string? resetTitle)
    {
        RustInvFillLootResult res = default;
        byte* titleBuf = stackalloc byte[512];
        fixed (bool* fp = fresh)
        fixed (RustInvItemData* ip = itemsOut)
        {
            cxrs_inv_fill_loot(
                panel, curOid, curIsItem ? (byte)1 : (byte)0, curOpenedAt, curAwaiting,
                (byte*)fp, (nuint)fresh.Length, now, grace,
                ip, (nuint)itemsOut.Length,
                titleBuf, 512,
                &res);
        }
        resetTitle = res.Reset != 0 && res.Open != 0
            ? (res.TitleLen > 0 ? Encoding.Latin1.GetString(titleBuf, (int)Math.Min(res.TitleLen, 512u)) : "")
            : null;
        return res;
    }

    internal static void InvLootStep(nint panel, bool forward)
        => cxrs_inv_loot_step(panel, forward ? (byte)1 : (byte)0);

    internal static void InvCloseContainer(nint panel) => cxrs_inv_close_container(panel);
    internal static void InvInvalidateLabels() => cxrs_inv_invalidate_labels();
    internal static void InvResetLabels() => cxrs_inv_reset_labels();

    internal static bool InvRefreshLabels(bool force, out string armorClass, out string maxWeight)
    {
        byte* acBuf = stackalloc byte[256];
        byte* mwBuf = stackalloc byte[256];
        nuint acLen = 0, mwLen = 0;
        byte refreshed = cxrs_inv_refresh_labels(
            force ? (byte)1 : (byte)0, acBuf, 256, &acLen, mwBuf, 256, &mwLen);
        if (refreshed == 0)
        {
            armorClass = "";
            maxWeight = "";
            return false;
        }
        armorClass = acLen > 0 ? Encoding.UTF8.GetString(acBuf, (int)Math.Min(acLen, (nuint)256)) : "";
        maxWeight = mwLen > 0 ? Encoding.UTF8.GetString(mwBuf, (int)Math.Min(mwLen, (nuint)256)) : "";
        return true;
    }

    private const int ItemTextCap = 4096;

    internal static string InvItemName(uint oid)
    {
        byte* buf = stackalloc byte[ItemTextCap];
        nuint len = cxrs_inv_item_name(oid, buf, ItemTextCap);
        return len > 0 ? Encoding.Latin1.GetString(buf, (int)Math.Min(len, (nuint)ItemTextCap)) : "";
    }

    internal static string InvItemTooltip(uint oid)
    {
        byte* buf = stackalloc byte[ItemTextCap];
        nuint len = cxrs_inv_item_tooltip(oid, buf, ItemTextCap);
        return len > 0 ? Encoding.Latin1.GetString(buf, (int)Math.Min(len, (nuint)ItemTextCap)) : "";
    }

    internal static void InvSendStatus(bool visible) => cxrs_inv_send_status(visible ? (byte)1 : (byte)0);
    internal static void InvSendSelectPanel(int page) => cxrs_inv_send_select_panel(page);
    internal static void InvSendEquip(uint oid, uint mask) => cxrs_inv_send_equip(oid, mask);
    internal static void InvSendUnequip(uint oid, int x, int y, uint target) => cxrs_inv_send_unequip(oid, x, y, target);
    internal static void InvSendMove(uint oid, int x, int y, uint target) => cxrs_inv_send_move(oid, x, y, target);
    internal static void InvSendUseObject(uint oid) => cxrs_inv_send_use_object(oid);
    internal static void InvSendSplit(uint oid, int count) => cxrs_inv_send_split(oid, count);
    internal static void InvSendMerge(uint dst, uint src) => cxrs_inv_send_merge(dst, src);
    internal static void InvDoubleClick(uint oid) => cxrs_inv_double_click(oid);
    internal static void InvActivateRadial(uint oid, int flagsOverride) => cxrs_inv_activate_radial(oid, flagsOverride);

    internal static RustInvWorldHit InvPickWorld(int sx, int sy)
    {
        RustInvWorldHit hit = default;
        cxrs_inv_pick_world(sx, sy, &hit);
        return hit;
    }

    internal static byte InvDropVerb(uint oid, bool notBackpack, in RustInvWorldHit hit)
    {
        RustInvWorldHit copy = hit;
        return cxrs_inv_drop_verb(oid, notBackpack ? (byte)1 : (byte)0, &copy);
    }

    internal static nint InvQuickButtonAt(int sx, int sy, out int slot)
    {
        int s = -1;
        nint btn = cxrs_inv_quick_button_at(sx, sy, &s);
        slot = s;
        return btn;
    }

    internal static void InvAssignQuickButton(nint button, uint oid) => cxrs_inv_assign_quick_button(button, oid);

    internal static nint InvGuiObjectAt(int sx, int sy, out int tag)
    {
        int t = 0;
        nint obj = cxrs_inv_gui_object_at(sx, sy, &t);
        tag = t;
        return obj;
    }

    internal static uint InvPortraitTarget(nint guiObj, uint oid) => cxrs_inv_portrait_target(guiObj, oid);

    internal static void InvOffer(nint boxPtr, uint oid) => cxrs_inv_offer(boxPtr, oid);

    internal static RustInvStoreDrag InvStoreDrag()
    {
        RustInvStoreDrag drag = default;
        cxrs_inv_store_drag(&drag);
        return drag;
    }

    internal static RustInvStoreDrag InvBarterDrag()
    {
        RustInvStoreDrag drag = default;
        cxrs_inv_barter_drag(&drag);
        return drag;
    }

    internal static void InvSendBarterRemove(uint oid, int x, int globalY) => cxrs_inv_send_barter_remove(oid, x, globalY);
    internal static void InvSendBuy(uint oid, int x, int globalY) => cxrs_inv_send_buy(oid, x, globalY);
    internal static void InvPriceInStore(uint oid) => cxrs_inv_price_in_store(oid);
    internal static void InvSendSell(uint oid) => cxrs_inv_send_sell(oid);

    internal static void InvSendDropOn(byte verb, uint oid, in RustInvWorldHit hit)
    {
        RustInvWorldHit copy = hit;
        cxrs_inv_send_drop_on(verb, oid, &copy);
    }

    internal static bool InvGoldTarget(in RustInvWorldHit hit, out uint target)
    {
        RustInvWorldHit copy = hit;
        uint t = 0x7f000000u; // not-an-offset: OBJECT_INVALID
        byte ok = cxrs_inv_gold_target(&copy, &t);
        target = t;
        return ok != 0;
    }

    internal static void InvSendGold(uint target, int amount, in RustInvWorldHit hit)
    {
        RustInvWorldHit copy = hit;
        cxrs_inv_send_gold(target, amount, &copy);
    }

    internal static int InvGold() => cxrs_inv_gold();

    internal static void InvGuiSound(string resref)
    {
        if (string.IsNullOrEmpty(resref)) return;
        int maxBytes = Encoding.UTF8.GetMaxByteCount(resref.Length);
        if (maxBytes <= 128)
        {
            Span<byte> buf = stackalloc byte[maxBytes];
            int len = Encoding.UTF8.GetBytes(resref.AsSpan(), buf);
            fixed (byte* p = buf)
                cxrs_inv_gui_sound(p, (nuint)len);
        }
        else
        {
            byte[] arr = Encoding.UTF8.GetBytes(resref);
            fixed (byte* p = arr)
                cxrs_inv_gui_sound(p, (nuint)arr.Length);
        }
    }
}
