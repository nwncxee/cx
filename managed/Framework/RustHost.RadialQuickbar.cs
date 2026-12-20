using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustIconFrame
{
    public short Tw, Th, Cw, Ch;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustQuickbarLayoutState
{
    public float X, Y, W, H, S, Grip, GapX, GapY, CellW;
    public int Strips;
    public byte SideBySide;
    public byte Vertical;
    private byte _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustQuickbarSwapResult
{
    public byte Status, GotA, GotB, WantA, WantB;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustDragStateMachine
{
    public int SlopPx, PressX, PressY;
    public byte Armed, Dragging;
    private byte _p0, _p1;
}

[InlineArray(64)]
internal struct RustResrefBuf64
{
    private byte _e0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSkinFontInfo
{
    public float FontSize, SpacingH;
    public uint ResrefLen;
    public byte FontOk, HasAny, PixelSnap, _pad;
    public RustResrefBuf64 Resref;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCardSize
{
    public float W, H, TabH;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCardPlaceStyle
{
    public float CardGap, Offset, Dx, Dy;
    public byte Side, Align, Flip, _pad;
}

public static unsafe partial class RustHost
{
    // ---- Radial ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_radial_init(nint hooks, nint frames, nuint onOpenCb, nuint onAreaEdgeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_set_open_at(byte has, int x, int y, int fallbackVpH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_radial_get_open_at(int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_set_in_invoke(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_set_vanilla(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_gui_viewport(int* outW, int* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_radial_fit_size(float lineH, int vpW, int vpH, float metricsScale, int maxVisible);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_radial_menu_px(float basePx, float size, float minPx, float maxPx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_radial_name_key(uint key, int mods, int curLen, byte* outCh);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_radial_hotkey_digit(uint sdlKey, int mods, byte mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_radial_hotkey_row(int digit, int lead, int itemsLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_radial_row_hotkey_digit(int row, int lead);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_radial_params_match(long pinParam, long slotParam);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_radial_pin_row_valid(byte hasFolder, byte hasIn, byte hasFn, byte isSelf, byte hidden, int pathLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_radial_shift_at_add(int curAt, int insertAt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_radial_shift_at_remove(int curAt, int removedAt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_radial_shift_at_move(int curAt, int from, int to);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_radial_compose_positions(int flowCount, int* fixedAt, int count, int* outAt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_icon_from_extent(int w, int h, int right, int low, RustIconFrame* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_icon_scan_raster(byte* px, int len, int w, int h, int bpp, RustIconFrame* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_icon_scan_plt(byte* pairs, int len, int w, int h, RustIconFrame* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_icon_union(RustIconFrame* a, RustIconFrame* b, RustIconFrame* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_icon_snap_to_cells(RustIconFrame* f, int cellsW, int cellsH, RustIconFrame* outFrame, int* outScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_icon_fit(RustIconFrame* f, float* x, float* y, float* w, float* h, float* outU1, float* outV0, byte rotate);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_radial_icon_content_frac(int cells);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_radial_icon_read_order(ushort winner, ushort* outFirst, ushort* outSecond);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_radial_armor_should_fallback(int foundLayers, byte anyLoading);

    internal static byte RadialInit(HookService hooks, nuint onOpenCb, nuint onAreaEdgeCb)
        => cxrs_radial_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, onOpenCb, onAreaEdgeCb);

    internal static void RadialSetOpenAt(bool has, int x, int y, int fallbackVpH)
        => cxrs_radial_set_open_at(has ? (byte)1 : (byte)0, x, y, fallbackVpH);

    internal static bool RadialGetOpenAt(out int x, out int y)
    {
        int lx = 0, ly = 0;
        byte ok = cxrs_radial_get_open_at(&lx, &ly);
        x = lx; y = ly;
        return ok != 0;
    }

    internal static void RadialSetInInvoke(bool v) => cxrs_radial_set_in_invoke(v ? (byte)1 : (byte)0);
    internal static void RadialSetVanilla(bool v) => cxrs_radial_set_vanilla(v ? (byte)1 : (byte)0);

    internal static void RadialGuiViewport(out int w, out int h)
    {
        int lw = 0, lh = 0;
        cxrs_radial_gui_viewport(&lw, &lh);
        w = lw; h = lh;
    }

    internal static float RadialFitSize(float lineH, int vpW, int vpH, float metricsScale, int maxVisible)
        => cxrs_radial_fit_size(lineH, vpW, vpH, metricsScale, maxVisible);

    internal static float RadialMenuPx(float basePx, float size, float minPx, float maxPx)
        => cxrs_radial_menu_px(basePx, size, minPx, maxPx);

    internal static byte RadialNameKey(uint key, int mods, int curLen, out byte ch)
    {
        byte c = 0;
        byte act = cxrs_radial_name_key(key, mods, curLen, &c);
        ch = c;
        return act;
    }

    internal const byte RadialHotkeysOff = 0, RadialHotkeysAll = 1, RadialHotkeysNumpad = 2;

    internal static int RadialHotkeyDigit(uint sdlKey, int mods, byte mode)
        => cxrs_radial_hotkey_digit(sdlKey, mods, mode);

    internal static int RadialHotkeyRow(int digit, int lead, int itemsLen)
        => cxrs_radial_hotkey_row(digit, lead, itemsLen);

    internal static int RadialRowHotkeyDigit(int row, int lead)
        => cxrs_radial_row_hotkey_digit(row, lead);

    internal static bool RadialParamsMatch(long pinParam, long slotParam)
        => cxrs_radial_params_match(pinParam, slotParam) != 0;

    internal static bool RadialPinRowValid(bool hasFolder, bool hasIn, bool hasFn, bool isSelf, bool hidden, int pathLen)
        => cxrs_radial_pin_row_valid(
            hasFolder ? (byte)1 : (byte)0,
            hasIn ? (byte)1 : (byte)0,
            hasFn ? (byte)1 : (byte)0,
            isSelf ? (byte)1 : (byte)0,
            hidden ? (byte)1 : (byte)0,
            pathLen) != 0;

    internal static int RadialShiftAtAdd(int curAt, int insertAt) => cxrs_radial_shift_at_add(curAt, insertAt);
    internal static int RadialShiftAtRemove(int curAt, int removedAt) => cxrs_radial_shift_at_remove(curAt, removedAt);
    internal static int RadialShiftAtMove(int curAt, int from, int to) => cxrs_radial_shift_at_move(curAt, from, to);

    internal static int RadialComposePositions(int flowCount, ReadOnlySpan<int> fixedAt, Span<int> outAt)
    {
        if (fixedAt.IsEmpty) return flowCount;
        fixed (int* src = fixedAt)
        fixed (int* dst = outAt)
            return cxrs_radial_compose_positions(flowCount, src, Math.Min(fixedAt.Length, outAt.Length), dst);
    }

    internal static RustIconFrame RadialIconFromExtent(int w, int h, int right, int low)
    {
        RustIconFrame r = default;
        cxrs_radial_icon_from_extent(w, h, right, low, &r);
        return r;
    }

    internal static RustIconFrame RadialIconScanRaster(ReadOnlySpan<byte> px, int w, int h, int bpp)
    {
        RustIconFrame r = default;
        if (px.IsEmpty) return r;
        fixed (byte* p = px)
            cxrs_radial_icon_scan_raster(p, px.Length, w, h, bpp, &r);
        return r;
    }

    internal static RustIconFrame RadialIconScanPlt(ReadOnlySpan<byte> pairs, int w, int h)
    {
        RustIconFrame r = default;
        if (pairs.IsEmpty) return r;
        fixed (byte* p = pairs)
            cxrs_radial_icon_scan_plt(p, pairs.Length, w, h, &r);
        return r;
    }

    internal static RustIconFrame RadialIconUnion(in RustIconFrame a, in RustIconFrame b)
    {
        RustIconFrame ca = a, cb = b, r = default;
        cxrs_radial_icon_union(&ca, &cb, &r);
        return r;
    }

    internal static RustIconFrame RadialIconSnapToCells(in RustIconFrame f, int cellsW, int cellsH, out int scale)
    {
        RustIconFrame cf = f, r = default;
        int sc = 1;
        cxrs_radial_icon_snap_to_cells(&cf, cellsW, cellsH, &r, &sc);
        scale = sc;
        return r;
    }

    internal static void RadialIconFit(in RustIconFrame f, ref float x, ref float y, ref float w, ref float h, out float u1, out float v0, bool rotate)
    {
        RustIconFrame cf = f;
        float lx = x, ly = y, lw = w, lh = h, lu1 = 1f, lv0 = 0f;
        cxrs_radial_icon_fit(&cf, &lx, &ly, &lw, &lh, &lu1, &lv0, rotate ? (byte)1 : (byte)0);
        x = lx; y = ly; w = lw; h = lh; u1 = lu1; v0 = lv0;
    }

    internal static float RadialIconContentFrac(int cells) => cxrs_radial_icon_content_frac(cells);

    internal static void RadialIconReadOrder(ushort winner, out ushort first, out ushort second)
    {
        ushort a = 0, b = 0;
        cxrs_radial_icon_read_order(winner, &a, &b);
        first = a; second = b;
    }

    internal static bool RadialArmorShouldFallback(int foundLayers, bool anyLoading)
        => cxrs_radial_armor_should_fallback(foundLayers, anyLoading ? (byte)1 : (byte)0) != 0;

    // ---- Quickbar ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_init_reposition(nint hooks, nint frames, nuint scaleCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_init_native(nint hooks, nint frames, nuint hitCb, nuint catchTipCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_set_cx_armed(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_set_catching_tip(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_mark_dirty();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_take_dirty();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_viewport(int* outW, int* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_refresh_viewport(int* outW, int* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_reposition_live(float guiScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_quickbar_effective_scale(float guiScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_aligned_gui_x(int vpW, float guiScale, byte enabled, int align);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_screen_rect(int vpW, int vpH, float guiScale, byte enabled, int align, float* outX, float* outY, float* outW, float* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_layout(RustQuickbarLayoutState* st, float s, int strips, byte sideBySide, byte vertical, byte grip, float gapX, float gapY, float cellWidth, float maxW, float maxH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_set_of_strip(int k, int strips, byte sideBySide, int held);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_button_of(int slotIdx, int strips, byte sideBySide, int held);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_slot_rect(RustQuickbarLayoutState* st, int i, float* outX0, float* outY0, float* outX1, float* outY1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_slot_at(RustQuickbarLayoutState* st, float px, float py, int held);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_contains(RustQuickbarLayoutState* st, float px, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_grip_at(RustQuickbarLayoutState* st, float px, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_loose_bar_set(int bar, int bars, int held);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_loose_order_raise(int a, int b, int c, int target, int* outA, int* outB, int* outC);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_loose_default_pos(int bar, byte vertical, float vw, float vh, float barW, float barH, float gap, float s, float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_bind_banner_pos(float ax, float ay, float aw, float ah, float bw, float bh, float gap, float vw, float vh, float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_loose_hit_bar(RustQuickbarLayoutState* bars, int* order, int count, float px, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_loose_slot_at(RustQuickbarLayoutState* bars, int* order, int count, float px, float py, int held);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_loose_overlaps_rect(RustQuickbarLayoutState* bars, int count, float rx0, float ry0, float rx1, float ry1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_quickbar_dual_slot_bands(float y0, float y1, float bw, byte rot1, byte rot2, float* outA0, float* outA1, float* outB0, float* outB1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_movable(byte slotType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_snapshotable(byte slotType);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_quickbar_command_sig(nint button);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_swap(nint panel, int a, int b, RustQuickbarSwapResult* outResult);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_put_snapshot_slot(
        nint panel, byte slot, nint button, byte slotType, uint item, uint item2, int param, long spell, uint target);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_suppresses_spell_bg(int baseItem);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_quickbar_can_press(byte hasButton, byte optionsOpen, byte hasCreature, byte aiActive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_resolve_drop_slot(byte modalUp, byte otherCxOver, byte cxShowing, int cxSlot, byte nuiCovers, int nativeSlot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_button_index_from_offset(long diff, int stride);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_quickbar_unpack_cast_spell_param(int param, byte* outSubRadial);

    internal static byte QuickbarInitReposition(HookService hooks, nuint scaleCb)
        => cxrs_quickbar_init_reposition(hooks.RustHandle, FrameRegistry.Global.RustHandle, scaleCb);

    internal static bool QuickbarInitNative(HookService hooks, nuint hitCb, nuint catchTipCb)
        => cxrs_quickbar_init_native(hooks.RustHandle, FrameRegistry.Global.RustHandle, hitCb, catchTipCb) != 0;

    internal static void QuickbarSetCxArmed(bool v) => cxrs_quickbar_set_cx_armed(v ? (byte)1 : (byte)0);
    internal static void QuickbarSetCatchingTip(bool v) => cxrs_quickbar_set_catching_tip(v ? (byte)1 : (byte)0);
    internal static void QuickbarMarkDirty() => cxrs_quickbar_mark_dirty();
    internal static bool QuickbarTakeDirty() => cxrs_quickbar_take_dirty() != 0;

    internal static void QuickbarViewport(out int w, out int h)
    {
        int lw = 0, lh = 0;
        cxrs_quickbar_viewport(&lw, &lh);
        w = lw; h = lh;
    }

    internal static bool QuickbarRefreshViewport(out int w, out int h)
    {
        int lw = 0, lh = 0;
        byte ch = cxrs_quickbar_refresh_viewport(&lw, &lh);
        w = lw; h = lh;
        return ch != 0;
    }

    internal static void QuickbarRepositionLive(float guiScale) => cxrs_quickbar_reposition_live(guiScale);
    internal static float QuickbarEffectiveScale(float guiScale) => cxrs_quickbar_effective_scale(guiScale);

    internal static int QuickbarAlignedGuiX(int vpW, float guiScale, bool enabled, int align)
        => cxrs_quickbar_aligned_gui_x(vpW, guiScale, enabled ? (byte)1 : (byte)0, align);

    internal static (float X, float Y, float W, float H) QuickbarScreenRect(int vpW, int vpH, float guiScale, bool enabled, int align)
    {
        float x = 0, y = 0, w = 0, h = 0;
        cxrs_quickbar_screen_rect(vpW, vpH, guiScale, enabled ? (byte)1 : (byte)0, align, &x, &y, &w, &h);
        return (x, y, w, h);
    }

    internal static void QuickbarLayoutCompute(ref RustQuickbarLayoutState st, float s, int strips, bool sideBySide, bool grip, float gapX, float gapY, float cellWidth, float maxW, float maxH, bool vertical = false)
    {
        fixed (RustQuickbarLayoutState* p = &st)
            cxrs_quickbar_layout(p, s, strips, sideBySide ? (byte)1 : (byte)0, vertical ? (byte)1 : (byte)0, grip ? (byte)1 : (byte)0, gapX, gapY, cellWidth, maxW, maxH);
    }

    internal static int QuickbarSetOfStrip(int k, int strips, bool sideBySide, int held)
        => cxrs_quickbar_set_of_strip(k, strips, sideBySide ? (byte)1 : (byte)0, held);

    internal static int QuickbarButtonOf(int slotIdx, int strips, bool sideBySide, int held)
        => cxrs_quickbar_button_of(slotIdx, strips, sideBySide ? (byte)1 : (byte)0, held);

    internal static void QuickbarSlotRect(in RustQuickbarLayoutState st, int i, out float x0, out float y0, out float x1, out float y1)
    {
        RustQuickbarLayoutState copy = st;
        float lx0 = 0, ly0 = 0, lx1 = 0, ly1 = 0;
        cxrs_quickbar_slot_rect(&copy, i, &lx0, &ly0, &lx1, &ly1);
        x0 = lx0; y0 = ly0; x1 = lx1; y1 = ly1;
    }

    internal static int QuickbarSlotAt(in RustQuickbarLayoutState st, float px, float py, int held)
    {
        RustQuickbarLayoutState copy = st;
        return cxrs_quickbar_slot_at(&copy, px, py, held);
    }

    internal static bool QuickbarContains(in RustQuickbarLayoutState st, float px, float py)
    {
        RustQuickbarLayoutState copy = st;
        return cxrs_quickbar_contains(&copy, px, py) != 0;
    }

    internal static bool QuickbarGripAt(in RustQuickbarLayoutState st, float px, float py)
    {
        RustQuickbarLayoutState copy = st;
        return cxrs_quickbar_grip_at(&copy, px, py) != 0;
    }

    internal static int QuickbarLooseBarSet(int bar, int bars, int held)
        => cxrs_quickbar_loose_bar_set(bar, bars, held);

    internal static void QuickbarLooseOrderRaise(int a, int b, int c, int target, out int oa, out int ob, out int oc)
    {
        int la = a, lb = b, lc = c;
        cxrs_quickbar_loose_order_raise(a, b, c, target, &la, &lb, &lc);
        oa = la; ob = lb; oc = lc;
    }

    internal static void QuickbarLooseDefaultPos(int bar, bool vertical, float vw, float vh, float barW, float barH, float gap, float s, out float x, out float y)
    {
        float lx = 0f, ly = 0f;
        cxrs_quickbar_loose_default_pos(bar, vertical ? (byte)1 : (byte)0, vw, vh, barW, barH, gap, s, &lx, &ly);
        x = lx; y = ly;
    }

    internal static void QuickbarBindBannerPos(float ax, float ay, float aw, float ah, float bw, float bh, float gap, float vw, float vh, out float x, out float y)
    {
        float lx = 0f, ly = 0f;
        cxrs_quickbar_bind_banner_pos(ax, ay, aw, ah, bw, bh, gap, vw, vh, &lx, &ly);
        x = lx; y = ly;
    }

    internal static int QuickbarLooseHitBar(ReadOnlySpan<RustQuickbarLayoutState> bars, ReadOnlySpan<int> order, int count, float px, float py)
    {
        if (bars.Length < 3 || order.Length < 3) return -1;
        fixed (RustQuickbarLayoutState* bp = bars)
        fixed (int* op = order)
            return cxrs_quickbar_loose_hit_bar(bp, op, count, px, py);
    }

    internal static int QuickbarLooseSlotAt(ReadOnlySpan<RustQuickbarLayoutState> bars, ReadOnlySpan<int> order, int count, float px, float py, int held)
    {
        if (bars.Length < 3 || order.Length < 3) return -1;
        fixed (RustQuickbarLayoutState* bp = bars)
        fixed (int* op = order)
            return cxrs_quickbar_loose_slot_at(bp, op, count, px, py, held);
    }

    internal static bool QuickbarLooseOverlapsRect(ReadOnlySpan<RustQuickbarLayoutState> bars, int count, float rx0, float ry0, float rx1, float ry1)
    {
        if (bars.Length < 3) return false;
        fixed (RustQuickbarLayoutState* bp = bars)
            return cxrs_quickbar_loose_overlaps_rect(bp, count, rx0, ry0, rx1, ry1) != 0;
    }

    internal static void QuickbarDualSlotBands(float y0, float y1, float bw, bool rot1, bool rot2, out float a0, out float a1, out float b0, out float b1)
    {
        float la0 = 0, la1 = 0, lb0 = 0, lb1 = 0;
        cxrs_quickbar_dual_slot_bands(y0, y1, bw, rot1 ? (byte)1 : (byte)0, rot2 ? (byte)1 : (byte)0, &la0, &la1, &lb0, &lb1);
        a0 = la0; a1 = la1; b0 = lb0; b1 = lb1;
    }

    internal static bool QuickbarMovable(byte slotType) => cxrs_quickbar_movable(slotType) != 0;
    internal static bool QuickbarSnapshotable(byte slotType) => cxrs_quickbar_snapshotable(slotType) != 0;
    internal static ulong QuickbarCommandSig(IntPtr button) => cxrs_quickbar_command_sig(button);

    internal static byte QuickbarSwap(IntPtr panel, int a, int b, out RustQuickbarSwapResult result)
    {
        RustQuickbarSwapResult r = default;
        byte status = cxrs_quickbar_swap(panel, a, b, &r);
        result = r;
        return status;
    }

    internal static bool QuickbarPutSnapshotSlot(
        IntPtr panel, byte slot, IntPtr button, byte slotType, uint item, uint item2, int param, long spell, uint target)
        => cxrs_quickbar_put_snapshot_slot(panel, slot, button, slotType, item, item2, param, spell, target) != 0;
    internal static bool QuickbarSuppressesSpellBg(int baseItem) => cxrs_quickbar_suppresses_spell_bg(baseItem) != 0;

    internal static bool QuickbarCanPress(bool hasButton, bool optionsOpen, bool hasCreature, bool aiActive)
        => cxrs_quickbar_can_press(
            hasButton ? (byte)1 : (byte)0,
            optionsOpen ? (byte)1 : (byte)0,
            hasCreature ? (byte)1 : (byte)0,
            aiActive ? (byte)1 : (byte)0) != 0;

    internal static int QuickbarResolveDropSlot(bool modalUp, bool otherCxOver, bool cxShowing, int cxSlot, bool nuiCovers, int nativeSlot)
        => cxrs_quickbar_resolve_drop_slot(
            modalUp ? (byte)1 : (byte)0,
            otherCxOver ? (byte)1 : (byte)0,
            cxShowing ? (byte)1 : (byte)0,
            cxSlot,
            nuiCovers ? (byte)1 : (byte)0,
            nativeSlot);

    internal static int QuickbarButtonIndexFromOffset(long diff, int stride)
        => cxrs_quickbar_button_index_from_offset(diff, stride);

    internal static int QuickbarUnpackCastSpellParam(int param, out byte subRadial)
    {
        byte sr = 255;
        int idx = cxrs_quickbar_unpack_cast_spell_param(param, &sr);
        subRadial = sr;
        return idx;
    }

    // ---- NuiItems ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_drag_press(RustDragStateMachine* sm, byte hasId, int x, int y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_drag_motion(RustDragStateMachine* sm, int x, int y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_drag_release(RustDragStateMachine* sm, byte hasOverId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_drag_cancel(RustDragStateMachine* sm);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_drag_live(byte hitArmed, byte nuiEnabled, byte dragEnabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_try_colour(byte* ptr, int len, uint* outRgba);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_row_height_valid(float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_layout_unit_valid(float u);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_items_row_limit_ok(int currentCount, byte alreadyExists);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_items_open_point(byte atPointer, int x, int y, int ptrX, int ptrY, int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_items_parse_skin_font(byte* ptr, int len, RustSkinFontInfo* outInfo);

    internal static bool NuiItemsDragPress(ref RustDragStateMachine sm, bool hasId, int x, int y)
    {
        fixed (RustDragStateMachine* p = &sm)
            return cxrs_nui_items_drag_press(p, hasId ? (byte)1 : (byte)0, x, y) != 0;
    }

    internal static bool NuiItemsDragMotion(ref RustDragStateMachine sm, int x, int y)
    {
        fixed (RustDragStateMachine* p = &sm)
            return cxrs_nui_items_drag_motion(p, x, y) != 0;
    }

    internal static byte NuiItemsDragRelease(ref RustDragStateMachine sm, bool hasOverId)
    {
        fixed (RustDragStateMachine* p = &sm)
            return cxrs_nui_items_drag_release(p, hasOverId ? (byte)1 : (byte)0);
    }

    internal static byte NuiItemsDragCancel(ref RustDragStateMachine sm)
    {
        fixed (RustDragStateMachine* p = &sm)
            return cxrs_nui_items_drag_cancel(p);
    }

    internal static bool NuiItemsDragLive(bool hitArmed, bool nuiEnabled, bool dragEnabled)
        => cxrs_nui_items_drag_live(hitArmed ? (byte)1 : (byte)0, nuiEnabled ? (byte)1 : (byte)0, dragEnabled ? (byte)1 : (byte)0) != 0;

    internal static bool NuiItemsTryColour(ReadOnlySpan<byte> utf8, out uint rgba)
    {
        uint c = 0;
        if (utf8.IsEmpty) { rgba = 0; return false; }
        fixed (byte* p = utf8)
        {
            byte ok = cxrs_nui_items_try_colour(p, utf8.Length, &c);
            rgba = c;
            return ok != 0;
        }
    }

    internal static bool NuiItemsRowHeightValid(float h) => cxrs_nui_items_row_height_valid(h) != 0;
    internal static bool NuiItemsLayoutUnitValid(float u) => cxrs_nui_items_layout_unit_valid(u) != 0;
    internal static bool NuiItemsRowLimitOk(int currentCount, bool alreadyExists)
        => cxrs_nui_items_row_limit_ok(currentCount, alreadyExists ? (byte)1 : (byte)0) != 0;

    internal static (int X, int Y) NuiItemsOpenPoint(bool atPointer, int x, int y, int ptrX, int ptrY)
    {
        int ox = 0, oy = 0;
        cxrs_nui_items_open_point(atPointer ? (byte)1 : (byte)0, x, y, ptrX, ptrY, &ox, &oy);
        return (ox, oy);
    }

    internal static RustSkinFontInfo NuiItemsParseSkinFont(ReadOnlySpan<byte> utf8)
    {
        RustSkinFontInfo info = default;
        if (utf8.IsEmpty) return info;
        fixed (byte* p = utf8)
            cxrs_nui_items_parse_skin_font(p, utf8.Length, &info);
        return info;
    }

    internal static void NuiItemsParseSkinFont(
        string skin, out bool fontOk, out string resref, out float px, out bool hasAny, out float spacing, out bool snap)
    {
        byte[] bytes = System.Text.Encoding.UTF8.GetBytes(skin ?? "");
        RustSkinFontInfo info = NuiItemsParseSkinFont(bytes);
        fontOk = info.FontOk != 0;
        hasAny = info.HasAny != 0;
        px = info.FontSize;
        spacing = info.SpacingH;
        snap = info.PixelSnap != 0;
        int len = (int)Math.Min(info.ResrefLen, 64u);
        resref = len > 0 ? System.Text.Encoding.ASCII.GetString(((ReadOnlySpan<byte>)info.Resref)[..len]) : "";
    }

    // ---- Cards ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_cards_place(
        RustCardSize* sizes, int count, float ex, float ey, float ew, float eh,
        float vw, float vh, float scale, RustCardPlaceStyle* style, float* outXs, float* outYs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_cards_hash_bytes(byte* ptr, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cards_looks_within_limit(int distinctLooks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cards_faces_within_limit(int distinctFaces, int maxFaces);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cards_needs_view_rebuild(
        byte tipTicked, byte forceRebuild, byte hasViews, int viewEpoch, int curEpoch,
        byte scaleSame, int viewTheme, int curTheme, byte viewNative, byte curNative);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cards_late_file_ready(byte lateDone, long loadedAt, long nowMs, int delaySec, byte hasPath);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_cards_capability_live(byte ready, byte nuiEnabled, byte cardsEnabled, byte hitArmed);

    internal static int CardsPlace(
        ReadOnlySpan<RustCardSize> sizes, float ex, float ey, float ew, float eh,
        float vw, float vh, float scale, in RustCardPlaceStyle style, Span<float> outXs, Span<float> outYs)
    {
        int n = Math.Min(sizes.Length, Math.Min(outXs.Length, outYs.Length));
        if (n <= 0) return 0;
        RustCardPlaceStyle st = style;
        fixed (RustCardSize* sp = sizes)
        fixed (float* xp = outXs)
        fixed (float* yp = outYs)
            return cxrs_cards_place(sp, n, ex, ey, ew, eh, vw, vh, scale, &st, xp, yp);
    }

    internal static int CardsHashBytes(ReadOnlySpan<byte> bytes)
    {
        if (bytes.IsEmpty) return cxrs_cards_hash_bytes(null, 0);
        fixed (byte* p = bytes)
            return cxrs_cards_hash_bytes(p, bytes.Length);
    }

    internal static bool CardsLooksWithinLimit(int distinctLooks) => cxrs_cards_looks_within_limit(distinctLooks) != 0;
    internal static bool CardsFacesWithinLimit(int distinctFaces, int maxFaces) => cxrs_cards_faces_within_limit(distinctFaces, maxFaces) != 0;

    internal static bool CardsNeedsViewRebuild(
        bool tipTicked, bool forceRebuild, bool hasViews, int viewEpoch, int curEpoch,
        bool scaleSame, int viewTheme, int curTheme, bool viewNative, bool curNative)
        => cxrs_cards_needs_view_rebuild(
            tipTicked ? (byte)1 : (byte)0,
            forceRebuild ? (byte)1 : (byte)0,
            hasViews ? (byte)1 : (byte)0,
            viewEpoch, curEpoch,
            scaleSame ? (byte)1 : (byte)0,
            viewTheme, curTheme,
            viewNative ? (byte)1 : (byte)0,
            curNative ? (byte)1 : (byte)0) != 0;

    internal static bool CardsLateFileReady(bool lateDone, long loadedAt, long nowMs, int delaySec, bool hasPath)
        => cxrs_cards_late_file_ready(
            lateDone ? (byte)1 : (byte)0,
            loadedAt, nowMs, delaySec,
            hasPath ? (byte)1 : (byte)0) != 0;

    internal static bool CardsCapabilityLive(bool ready, bool nuiEnabled, bool cardsEnabled, bool hitArmed)
        => cxrs_cards_capability_live(
            ready ? (byte)1 : (byte)0,
            nuiEnabled ? (byte)1 : (byte)0,
            cardsEnabled ? (byte)1 : (byte)0,
            hitArmed ? (byte)1 : (byte)0) != 0;
}
