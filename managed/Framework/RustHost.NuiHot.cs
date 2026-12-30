using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustNuiWidgetBox
{
    public nint Panel;
    public float Left, X, Y, W, H, ClipX, ClipY, ClipW, ClipH;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustNuiRowSave
{
    private byte _moved;
    public int Index;
    public float AtY, ItemOffset;

    public bool Moved
    {
        readonly get => _moved != 0;
        set => _moved = value ? (byte)1 : (byte)0;
    }
}

/// <summary>A window's screen rectangle as window snapping trades it with <c>cx_core::nui::window_place::PlaceRect</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct NuiSnapRect
{
    public float X, Y, W, H;
}

/// <summary>Content rectangle of a Stage 2 loading server window (<c>cx_core::nui::hydration::LoadingRect</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustNuiLoadingRect
{
    public float X, Y, W, H;
    public uint ElapsedMs;
}

/// <summary>One flat translucent bar or dot in a Stage 2 loading overlay (<c>cx_core::nui::hydration::OverlayFill</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustNuiOverlayFill
{
    public float X0, Y0, X1, Y1, Alpha;
}

public static unsafe partial class RustHost
{
    // ---- NuiService + NuiNuklear ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_widget_init(nint hooks, nint frames, nuint noticeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_widget_activity(long* outDrawn, byte* outCounting);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_widget_status(byte* outHooked, long* outSkipped, long* outSeen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_nuklear_try_box(nint selfPtr, nint ctx, RustNuiWidgetBox* outBox);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_nuklear_start_row(nint panel, RustNuiRowSave* outSave);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_nuklear_end_row(nint panel, RustNuiRowSave* save);

    internal static bool NuiWidgetInit(HookService hooks, nuint noticeCb)
        => cxrs_nui_widget_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noticeCb) != 0;

    internal static void NuiWidgetActivity(out long drawn, out bool counting)
    {
        long d = 0;
        byte c = 0;
        cxrs_nui_widget_activity(&d, &c);
        drawn = d;
        counting = c != 0;
    }

    internal static void NuiWidgetStatus(out bool hooked, out long skipped, out long seen)
    {
        byte h = 0;
        long sk = 0, sn = 0;
        cxrs_nui_widget_status(&h, &sk, &sn);
        hooked = h != 0;
        skipped = sk;
        seen = sn;
    }

    internal static bool NuiNuklearTryBox(nint selfPtr, nint ctx, out RustNuiWidgetBox box)
    {
        RustNuiWidgetBox tmp = default;
        byte ok = cxrs_nui_nuklear_try_box(selfPtr, ctx, &tmp);
        box = tmp;
        return ok != 0;
    }

    internal static RustNuiRowSave NuiNuklearStartRow(nint panel)
    {
        RustNuiRowSave save = default;
        cxrs_nui_nuklear_start_row(panel, &save);
        return save;
    }

    internal static void NuiNuklearEndRow(nint panel, in RustNuiRowSave save)
    {
        RustNuiRowSave copy = save;
        cxrs_nui_nuklear_end_row(panel, &copy);
    }

    // ---- NuiColorHooks + NuiColorText ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_color_init(nint hooks, nint frames, nuint noticeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_color_begin_block();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_color_end_block();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_color_enter_edit();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_color_leave_edit();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_color_end_frame();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_color_mark(ulong from, ulong to, byte edit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_color_plan(
        byte* utf8Ptr, int utf8Len, uint fg, nint userData, float height, nuint widthCb, void* into, int intoCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_color_plan_at(
        ulong at, byte* utf8Ptr, int utf8Len, uint fg, nint userData, float height, nuint widthCb, void* into, int intoCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_nui_color_width(
        byte* utf8Ptr, int utf8Len, nint userData, float height, nuint widthCb);

    internal static bool NuiColorInit(HookService hooks, nuint noticeCb)
        => cxrs_nui_color_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noticeCb) != 0;

    internal static void NuiColorBeginBlock() => cxrs_nui_color_begin_block();
    internal static void NuiColorEndBlock() => cxrs_nui_color_end_block();
    internal static void NuiColorEnterEdit() => cxrs_nui_color_enter_edit();
    internal static void NuiColorLeaveEdit() => cxrs_nui_color_leave_edit();
    internal static void NuiColorEndFrame() => cxrs_nui_color_end_frame();
    internal static void NuiColorMark(ulong from, ulong to, bool edit) => cxrs_nui_color_mark(from, to, edit ? (byte)1 : (byte)0);

    internal static int NuiColorPlan(
        byte* utf8Ptr, int utf8Len, uint fg, nint userData, float height, nuint widthCb, void* into, int intoCap)
        => cxrs_nui_color_plan(utf8Ptr, utf8Len, fg, userData, height, widthCb, into, intoCap);

    internal static int NuiColorPlanAt(
        ulong at, byte* utf8Ptr, int utf8Len, uint fg, nint userData, float height, nuint widthCb, void* into, int intoCap)
        => cxrs_nui_color_plan_at(at, utf8Ptr, utf8Len, fg, userData, height, widthCb, into, intoCap);

    internal static float NuiColorWidth(
        byte* utf8Ptr, int utf8Len, nint userData, float height, nuint widthCb)
        => cxrs_nui_color_width(utf8Ptr, utf8Len, userData, height, widthCb);

    // ---- NuiScrollbars + NuiScrollbarHide ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_scrollbars_init(nint hooks, nint frames, nuint noticeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_scrollbar_hide_init(nint hooks, nint frames, nuint noticeCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_scroll_grow_thumb(
        float thumbKnob, float* s, float* c, float* e0, float* e1,
        int p, int l, float offset, float target, float range,
        float* outStart, float* outSpan, float* outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_nui_scroll_glide_step(
        float* cur, float* dest, byte* live, float dtSecs, float range);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_scroll_fits(int axis, float w, float h, float target);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_scroll_unpack_pair(double d, float* lo, float* hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_set_motion(byte mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_nui_scroll_mark_cmd_buf(nint output);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_scroll_scale_cmd_buf(nint output, ulong from, float alpha);

    internal static bool NuiScrollbarsInit(HookService hooks, nuint noticeCb)
        => cxrs_nui_scrollbars_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noticeCb) != 0;

    internal static bool NuiScrollbarHideInit(HookService hooks, nuint noticeCb)
        => cxrs_nui_scrollbar_hide_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, noticeCb) != 0;

    internal static bool NuiScrollGrowThumb(
        float thumbKnob, float* s, float* c, float* e0, float* e1,
        int p, int l, float offset, float target, float range,
        out float start, out float span, out float len)
    {
        float st = 0, sp = 0, ln = 0;
        byte ok = cxrs_nui_scroll_grow_thumb(thumbKnob, s, c, e0, e1, p, l, offset, target, range, &st, &sp, &ln);
        start = st; span = sp; len = ln;
        return ok != 0;
    }

    internal static float NuiScrollGlideStep(ref float cur, ref float dest, ref bool live, float dtSecs, float range)
    {
        byte l = live ? (byte)1 : (byte)0;
        fixed (float* pc = &cur, pd = &dest)
        {
            float r = cxrs_nui_scroll_glide_step(pc, pd, &l, dtSecs, range);
            live = l != 0;
            return r;
        }
    }

    internal static bool NuiScrollFits(int axis, float w, float h, float target)
        => cxrs_nui_scroll_fits(axis, w, h, target) != 0;

    internal static void NuiScrollUnpackPair(double d, out float lo, out float hi)
    {
        float a = 0, b = 0;
        cxrs_nui_scroll_unpack_pair(d, &a, &b);
        lo = a; hi = b;
    }

    internal static void NuiSetMotion(byte mode) => cxrs_nui_set_motion(mode);
    internal static ulong NuiScrollMarkCmdBuf(nint output) => cxrs_nui_scroll_mark_cmd_buf(output);
    internal static void NuiScrollScaleCmdBuf(nint output, ulong from, float alpha) => cxrs_nui_scroll_scale_cmd_buf(output, from, alpha);

    // ---- NuiHitTest + NuiImageSpot ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_try_get(void* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_try_get_current(void* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_watch_top_window();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_stop_watching();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_take_window_gone();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_follow_pointer(byte on);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_hit_pointed_window(byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_contains(float x, float y, float w, float h, float px, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_hit_resref_length(byte* ptr, int len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_over_current(nint ctx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_inside(nint ctx, RustNuiWidgetBox* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_begin();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_record(nint element, RustNuiWidgetBox* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_hit_covered_above(nint ctx, float mx, float my);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_nui_hit_resolve_id(nint window, nint element, byte* dst, int dstCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_publish();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_track_window();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_nui_hit_sc_begin(nint windowMap, int* arrayIndex, nint* ctxSlot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_sc_end(nint snap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hit_sc_watch_state(byte* outWatching, byte* outName, int outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_spot_watch(int slotIdx, uint tex);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_spot_pointer_on(int slotIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_spot_rect(int slotIdx, float* at);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_place_init(nint hooks, nint frames, nuint rectsCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_place_placing();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_place_rects(NuiSnapRect* outRects, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_nui_lock_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_lock_load(byte* text, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_lock_toggle(byte* id, nuint idLen, byte* dst, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_lock_title_at_pointer(byte* dst, nuint cap, byte* outLocked);

    /// <summary>Hooks the draw of server windows, so a locked one cannot be dragged.</summary>
    internal static bool NuiLockInit(HookService hooks) => cxrs_nui_lock_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;
    /// <summary>Hands over the text of <c>nui.lockedwindows</c>.</summary>
    internal static void NuiLockLoad(ReadOnlySpan<byte> text)
    {
        fixed (byte* p = text) cxrs_nui_lock_load(p, (nuint)text.Length);
    }
    /// <summary>Locks or unlocks a window by id and writes the setting's new text; its length, over
    /// <paramref name="dst"/>'s when it did not fit.</summary>
    internal static int NuiLockToggle(ReadOnlySpan<byte> id, Span<byte> dst)
    {
        fixed (byte* i = id, d = dst) return (int)cxrs_nui_lock_toggle(i, (nuint)id.Length, d, (nuint)dst.Length);
    }
    /// <summary>The id of the server window whose title bar is under the pointer, its length; 0 for none.</summary>
    internal static int NuiLockTitleAtPointer(Span<byte> id, out bool locked)
    {
        byte on = 0;
        int n;
        fixed (byte* p = id) n = (int)cxrs_nui_lock_title_at_pointer(p, (nuint)id.Length, &on);
        locked = on != 0;
        return n;
    }

    /// <summary>Arms the snap and screen fit of server windows; <paramref name="rectsCb"/> writes CX's own window
    /// rectangles (<see cref="NuiSnapRect"/>) for them to snap against.</summary>
    internal static bool NuiPlaceInit(HookService hooks, nuint rectsCb)
        => cxrs_nui_place_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, rectsCb) != 0;
    /// <summary>True while the player moves or resizes a server window that snaps.</summary>
    internal static bool NuiPlacePlacing => cxrs_nui_place_placing() != 0;
    /// <summary>Writes the shown server windows' rectangles into <paramref name="rects"/>; answers how many.</summary>
    internal static int NuiPlaceRects(Span<NuiSnapRect> rects)
    {
        fixed (NuiSnapRect* p = rects) return (int)Math.Min(cxrs_nui_place_rects(p, (nuint)rects.Length), (nuint)rects.Length);
    }
    /// <summary>The buffer a snap-rect callback was handed, at most <paramref name="max"/> long.</summary>
    internal static Span<NuiSnapRect> NuiPlaceBuffer(NuiSnapRect* dst, nuint cap, int max)
        => dst == null ? default : new Span<NuiSnapRect>(dst, (int)Math.Min(cap, (nuint)max));

    internal static bool NuiHitInit(HookService hooks) => cxrs_nui_hit_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;
    internal static bool NuiHitArmed => cxrs_nui_hit_armed() != 0;
    internal static bool NuiHitTryGet(void* outHit) => cxrs_nui_hit_try_get(outHit) != 0;
    internal static bool NuiHitTryGetCurrent(void* outHit) => cxrs_nui_hit_try_get_current(outHit) != 0;
    internal static void NuiHitWatchTopWindow() => cxrs_nui_hit_watch_top_window();
    internal static void NuiHitStopWatching() => cxrs_nui_hit_stop_watching();
    internal static bool NuiHitTakeWindowGone() => cxrs_nui_hit_take_window_gone() != 0;
    internal static void NuiHitFollowPointer(bool on) => cxrs_nui_hit_follow_pointer(on ? (byte)1 : (byte)0);
    internal static int NuiHitPointedWindow(Span<byte> dst)
    {
        fixed (byte* p = dst) return cxrs_nui_hit_pointed_window(p, (nuint)dst.Length);
    }
    internal static bool NuiHitContains(float x, float y, float w, float h, float px, float py) => cxrs_nui_hit_contains(x, y, w, h, px, py) != 0;
    internal static int NuiHitResrefLength(byte* ptr, int len) => cxrs_nui_hit_resref_length(ptr, len);
    internal static bool NuiHitOverCurrent(nint ctx) => cxrs_nui_hit_over_current(ctx) != 0;
    internal static bool NuiHitInside(nint ctx, in RustNuiWidgetBox box) { RustNuiWidgetBox copy = box; return cxrs_nui_hit_inside(ctx, &copy) != 0; }
    internal static void NuiHitBegin() => cxrs_nui_hit_begin();
    internal static void NuiHitRecord(nint element, in RustNuiWidgetBox box) { RustNuiWidgetBox copy = box; cxrs_nui_hit_record(element, &copy); }

    internal static bool NuiHitCoveredAbove(nint ctx, float mx, float my) => cxrs_nui_hit_covered_above(ctx, mx, my) != 0;
    internal static int NuiHitResolveId(nint window, nint element, byte* dst, int dstCap) => cxrs_nui_hit_resolve_id(window, element, dst, dstCap);
    internal static void NuiHitPublish() => cxrs_nui_hit_publish();
    internal static void NuiHitTrackWindow() => cxrs_nui_hit_track_window();
    internal static nint NuiHitScBegin(nint windowMap, int* arrayIndex, nint* ctxSlot) => cxrs_nui_hit_sc_begin(windowMap, arrayIndex, ctxSlot);
    internal static void NuiHitScEnd(nint snap) => cxrs_nui_hit_sc_end(snap);
    internal static void NuiHitScWatchState(byte* outWatching, byte* outName, int outCap) => cxrs_nui_hit_sc_watch_state(outWatching, outName, outCap);
    internal static void NuiSpotWatch(int slotIdx, uint tex) => cxrs_nui_spot_watch(slotIdx, tex);
    internal static bool NuiSpotPointerOn(int slotIdx) => cxrs_nui_spot_pointer_on(slotIdx) != 0;
    /// <summary>Where the slot's watched texture was drawn last frame (x, y, width, height); false when it was not.</summary>
    internal static bool NuiSpotRect(int slotIdx, out System.Numerics.Vector4 at)
    {
        System.Numerics.Vector4 r = default;
        bool drawn = cxrs_nui_spot_rect(slotIdx, (float*)&r) != 0;
        at = r;
        return drawn;
    }

    // ---- NuiHydration ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_hydration_rects(RustNuiLoadingRect* outRects, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_nui_hydration_plan(
        RustNuiLoadingRect* rect, float scale, byte animate, RustNuiOverlayFill* outFills, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_nui_hydration_status(nuint* outActive, ulong* outHeld, ulong* outOverlay);

    /// <summary>Writes the active frame's Stage 2 loading server window content rectangles; answers how many.</summary>
    internal static int NuiHydrationRects(Span<RustNuiLoadingRect> rects)
    {
        if (rects.IsEmpty) return 0;
        fixed (RustNuiLoadingRect* p = rects)
            return (int)Math.Min(cxrs_nui_hydration_rects(p, (nuint)rects.Length), (nuint)rects.Length);
    }

    /// <summary>Plans subtle loading placeholder rectangles inside <paramref name="rect"/>; answers how many.</summary>
    internal static int NuiHydrationPlan(in RustNuiLoadingRect rect, float scale, bool animate, Span<RustNuiOverlayFill> fills)
    {
        if (fills.IsEmpty) return 0;
        RustNuiLoadingRect copy = rect;
        fixed (RustNuiOverlayFill* p = fills)
            return (int)Math.Min(
                cxrs_nui_hydration_plan(&copy, scale, animate ? (byte)1 : (byte)0, p, (nuint)fills.Length),
                (nuint)fills.Length);
    }

    /// <summary>Returns hydration gate counters: active tracked windows, total Stage 1 holds, and total Stage 2 overlays.</summary>
    internal static void NuiHydrationStatus(out int active, out ulong held, out ulong overlay)
    {
        nuint a = 0;
        ulong h = 0, o = 0;
        cxrs_nui_hydration_status(&a, &h, &o);
        active = (int)a;
        held = h;
        overlay = o;
    }
}
