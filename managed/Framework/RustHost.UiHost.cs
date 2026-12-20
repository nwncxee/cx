using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct UiHostManagedCallbacks
{
    public nuint OnSwapFrame;
    public nuint OnNkFlush;
    public nuint OnWorldUnderGui;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustPointerGrabSlots
{
    public uint S0, S1, S2, S3, S4, S5, S6, S7;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustDrawAppendPlan
{
    public nuint ClampedVerts;
    public nuint AddFloats;
    public nuint FirstVert;
    public nuint NewVertN;
    public nuint NewCap;
    public byte NeedResize;
    public byte DirtyFull;
    private byte _p0, _p1, _p2, _p3, _p4, _p5;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustPlacementRecord
{
    public ushort X, Y, W, H;
    public byte Placed, HasW, HasH, Pad;
}

[InlineArray(32)]
internal struct RustAttnOwners32
{
    private ulong _e0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustGearAttentionQueue
{
    public RustAttnOwners32 Owners;
    public nuint Len;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustUiCmdState
{
    public byte Kind;
    public byte Sampler;
    public byte Clip;
    public byte Occl;
    public byte CircleClip;
    private byte _p0, _p1, _p2;
    public uint Tex;
    public uint Pal;
    public float Alpha;
    public float OffX;
    public float OffY;
    public float U1;
    public float V0;
    public int Cx;
    public int Cy;
    public int Cw;
    public int Ch;
    public float Hidden;
    public float Wx;
    public float Wy;
    public float Wz;
    public float Ax;
    public float Ay;
    public float CircleX;
    public float CircleY;
    public float CircleR;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustMenuGearState
{
    public float X, Y, W, H, Angle, Spin, Bright;
    public byte Hovered;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustThemeTransitionState
{
    public long StartTicks;
    public long PointerTicks;
    public int SnapW;
    public int SnapH;
    public uint SuppressDepth;
    public float OriginX;
    public float OriginY;
    public float AccentR;
    public float AccentG;
    public float AccentB;
    public float PointerX;
    public float PointerY;
    public byte Live;
    public byte PendingCapture;
    public byte Revealing;
    public byte ServerHeld;
    public byte OriginFromPointer;
    public byte HasPointer;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustThemeTransitionFrame
{
    public float OriginX, OriginY, Radius, Feather, AccentR, AccentG, AccentB, GlowAlpha;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustLoadScreenLayout
{
    public float BarW, BarH, BarX0, BarY0, CaptionY, Outline, SkipY, SkipX0, SkipX1, SkipY0, SkipY1;
}

public static unsafe partial class RustHost
{
    // ---- 1. Live Host Services: UiHostService & EngineTtfGuard ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_init(nint hooks, nint frames, UiHostManagedCallbacks* cbs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_init_ttf_guard(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_host_call_swap_orig(nint window);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_host_call_nk_next(float aa);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_swap_hooked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_nk_hooked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_view_hooked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_ttf_guard_hooked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_host_owe_hand_back();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_hand_back_owed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_host_hand_back();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_ui_host_live_internal();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_refresh_gate();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_live_hud_hidden();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_resume_from_options();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_host_sync_gui_scale(float currentScale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_host_want_font_px(float fontKnob, float guiScale, float minPx, float maxPx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_host_resize_tick(nint window, int bootResizeAt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_gear_surface();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_gear_visible(float w, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_gear_button_action(
        byte surface, byte contains, byte down, int button, byte optionsOpen, byte panelOpen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_ttf_params_valid(float height, int count);

    // ---- 2. Pointer-Grab Slot State Machine ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_grab_any(RustPointerGrabSlots* slots);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_grab_set(RustPointerGrabSlots* slots, int button, uint winId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_ui_host_grab_take(RustPointerGrabSlots* slots, int button);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_host_grab_clear_window(RustPointerGrabSlots* slots, uint winId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_host_grab_clear(RustPointerGrabSlots* slots);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_host_grab_next_dispatch(
        RustPointerGrabSlots* slots, int* orders, byte visited, byte* outVisited);

    // ---- 3. Window & WindowPlacement ----

    internal const byte UiAnchorNone = 255;
    internal const byte UiAnchorTopLeft = 0;
    internal const byte UiAnchorTopCenter = 1;
    internal const byte UiAnchorTopRight = 2;
    internal const byte UiAnchorMiddleLeft = 3;
    internal const byte UiAnchorCenter = 4;
    internal const byte UiAnchorMiddleRight = 5;
    internal const byte UiAnchorBottomLeft = 6;
    internal const byte UiAnchorBottomCenter = 7;
    internal const byte UiAnchorBottomRight = 8;

    internal const byte UiAnchorModeAuto = 0;
    internal const byte UiAnchorModeTopLeft = 1;
    internal const byte UiAnchorModeTopCenter = 2;
    internal const byte UiAnchorModeTopRight = 3;
    internal const byte UiAnchorModeMiddleLeft = 4;
    internal const byte UiAnchorModeCenter = 5;
    internal const byte UiAnchorModeMiddleRight = 6;
    internal const byte UiAnchorModeBottomLeft = 7;
    internal const byte UiAnchorModeBottomCenter = 8;
    internal const byte UiAnchorModeBottomRight = 9;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_anchor_detect(float x, float y, float w, float h, float vw, float vh);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_anchor_capture(
        byte mode, float x, float y, float w, float h, float vw, float vh,
        byte* outAnchor, float* outOx, float* outOy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_anchor_resolve(
        byte anchor, float ox, float oy, float w, float h, float vw, float vh, byte clamp,
        float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_window_layer(
        byte baseLayer, byte underFade, byte dropUnderGui, byte raiseAboveNui);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_window_band(
        byte baseLayer, byte underFade, byte dropUnderGui, byte raiseAboveNui, byte popupOpen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_point_in_rect(float px, float py, float x, float y, float w, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_host_clamp_axis(float pos, float size, float viewport);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_window_chrome_cursor(
        float px, float py, float x, float y, float w, float h, float scale, byte resizable, byte draggable);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_placement_resolve_size(
        int vw, int vh, float minW, float minH, float margin,
        byte hasW, float storedW, byte hasH, float storedH, float* outW, float* outH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_placement_resolve_pos(
        int vw, int vh, float w, float h, byte placed,
        float storedX, float storedY, float defX, float defY, float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_ui_host_placement_encode(RustPlacementRecord* rec, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_placement_decode(byte* buf, nuint len, RustPlacementRecord* outRec);

    // ---- 4. UiDrawList / VertexBatch / QuadVerts ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_draw_append_plan(
        int vertN, int vertsCap, int prevVertN, int spanFloats, int reqVerts, RustDrawAppendPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_host_grow_cap(int curCap, int needed);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_dirty_diff_copy(
        float* src, float* dst, int count, int* outHead, int* outTail);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_dirty_span_merge(
        int dirtyStart, int dirtyEnd, int lo, int hi, int* outStart, int* outEnd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_cmd_same_state(RustUiCmdState* a, RustUiCmdState* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_clip_quad(
        float x0, float y0, float x1, float y1,
        float u0, float v0, float u1, float v1,
        float r, float g, float b, float a,
        float clipX0, float clipX1, float clipY0, float clipY1,
        float* outFloats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_glyph_sprite(
        float w, float h, float u0, float v0, float u1, float v1,
        float cx, float cy, float angle,
        float r, float g, float b, float a,
        float* outFloats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_host_nine_slice(
        float x0, float y0, float x1, float y1,
        int tw, int th, int l, int t, int r, int bt,
        float scale, float cr, float cg, float cb, float ca,
        float clipX0, float clipX1, float clipY0, float clipY1,
        float* outFloats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_line_quad(
        float x0, float y0, float x1, float y1, float thickness,
        float su, float sv, float r, float g, float b, float a,
        float* outFloats);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_quad_fill(
        float x0, float y0, float x1, float y1,
        float u0, float v0, float u1, float v1,
        float r, float g, float b, float a,
        void* outQuad);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_host_disc_vert_count(int segs, byte radiusPos);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_host_ring_vert_count(int segs, byte outerPos, byte outerGtInner, byte innerPos);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_host_wedge_vert_count(int segs, byte radiusPos);

    // ---- 5. GuiFrame / NkFrame / LoadScreen / MenuGear / GearAttention / ThemeTransition ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_ui_host_gui_frame_plan(byte windows, byte* outSteps, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_nk_world_step(byte* underDrawn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_nk_flush_from(byte worldDrawn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_load_screen_layout(
        float w, float h, float scale, float lineHeight, float ascent, float skipW,
        byte panel, byte skipOpen, RustLoadScreenLayout* outLayout);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_host_gear_face_for(float scale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_gear_layout(
        RustMenuGearState* st, float vpW, float vpH, float scale, float gw, float gh);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_gear_contains(RustMenuGearState* st, float px, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_gear_badge(
        RustMenuGearState* st, float* outX0, float* outY0, float* outX1, float* outY1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_gear_tick(RustMenuGearState* st, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_gear_tint(
        RustMenuGearState* st, float* outR, float* outG, float* outB, float* outA);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_attention_raise(
        RustGearAttentionQueue* q, ulong owner, int* outIdx, byte* outIsNew);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_attention_clear(RustGearAttentionQueue* q, ulong owner);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_ui_host_attention_head(RustGearAttentionQueue* q);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_attention_badge_shown(RustGearAttentionQueue* q, byte atMainMenu);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_theme_note_pointer(
        RustThemeTransitionState* st, int x, int y, long nowTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_theme_begin_suppress(RustThemeTransitionState* st);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_theme_end_suppress(RustThemeTransitionState* st);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_theme_should_defer(
        RustThemeTransitionState* st, byte visualChanged, byte serverHeld, byte knobOn);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_theme_arm(
        RustThemeTransitionState* st, uint accentRgba, long nowTicks, long freq);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_theme_complete_capture(
        RustThemeTransitionState* st, int w, int h, long nowTicks);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_theme_try_sample(
        RustThemeTransitionState* st, int w, int h, long nowTicks, long freq,
        RustThemeTransitionFrame* outFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_host_theme_cancel(RustThemeTransitionState* st);

    // ---- Safe Managed Wrappers ----

    internal static bool UiHostInit(HookService hooks, in UiHostManagedCallbacks cbs)
    {
        fixed (UiHostManagedCallbacks* p = &cbs)
            return cxrs_ui_host_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, p) != 0;
    }

    internal static bool UiHostInitTtfGuard(HookService hooks)
        => cxrs_ui_host_init_ttf_guard(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static void UiHostCallSwapOrig(IntPtr window) => cxrs_ui_host_call_swap_orig(window);
    internal static void UiHostCallNkNext(float aa) => cxrs_ui_host_call_nk_next(aa);
    internal static bool UiHostSwapHooked => cxrs_ui_host_swap_hooked() != 0;
    internal static bool UiHostNkHooked => cxrs_ui_host_nk_hooked() != 0;
    internal static bool UiHostViewHooked => cxrs_ui_host_view_hooked() != 0;
    internal static bool UiHostTtfGuardHooked => cxrs_ui_host_ttf_guard_hooked() != 0;

    internal static void UiHostOweHandBack() => cxrs_ui_host_owe_hand_back();
    internal static bool UiHostHandBackOwed => cxrs_ui_host_hand_back_owed() != 0;
    internal static void UiHostHandBack() => cxrs_ui_host_hand_back();
    internal static IntPtr UiHostLiveInternal() => cxrs_ui_host_live_internal();
    internal static bool UiHostRefreshGate() => cxrs_ui_host_refresh_gate() != 0;
    internal static bool UiHostLiveHudHidden() => cxrs_ui_host_live_hud_hidden() != 0;
    internal static bool UiHostResumeFromOptions() => cxrs_ui_host_resume_from_options() != 0;
    internal static float UiHostSyncGuiScale(float currentScale) => cxrs_ui_host_sync_gui_scale(currentScale);
    internal static float UiHostWantFontPx(float fontKnob, float guiScale, float minPx, float maxPx)
        => cxrs_ui_host_want_font_px(fontKnob, guiScale, minPx, maxPx);
    internal static void UiHostResizeTick(IntPtr window, int bootResizeAt)
        => cxrs_ui_host_resize_tick(window, bootResizeAt);
    internal static bool UiHostGearSurface => cxrs_ui_host_gear_surface() != 0;
    internal static bool UiHostGearVisible(float w, float h) => cxrs_ui_host_gear_visible(w, h) != 0;
    internal static byte UiHostGearButtonAction(
        bool surface, bool contains, bool down, int button, bool optionsOpen, bool panelOpen)
        => cxrs_ui_host_gear_button_action(
            surface ? (byte)1 : (byte)0, contains ? (byte)1 : (byte)0,
            down ? (byte)1 : (byte)0, button,
            optionsOpen ? (byte)1 : (byte)0, panelOpen ? (byte)1 : (byte)0);
    internal static bool UiHostTtfParamsValid(float height, int count)
        => cxrs_ui_host_ttf_params_valid(height, count) != 0;

    internal static bool UiHostGrabAny(in RustPointerGrabSlots slots)
    {
        fixed (RustPointerGrabSlots* p = &slots)
            return cxrs_ui_host_grab_any(p) != 0;
    }

    internal static bool UiHostGrabSet(ref RustPointerGrabSlots slots, int button, uint winId)
    {
        fixed (RustPointerGrabSlots* p = &slots)
            return cxrs_ui_host_grab_set(p, button, winId) != 0;
    }

    internal static uint UiHostGrabTake(ref RustPointerGrabSlots slots, int button)
    {
        fixed (RustPointerGrabSlots* p = &slots)
            return cxrs_ui_host_grab_take(p, button);
    }

    internal static void UiHostGrabClearWindow(ref RustPointerGrabSlots slots, uint winId)
    {
        fixed (RustPointerGrabSlots* p = &slots)
            cxrs_ui_host_grab_clear_window(p, winId);
    }

    internal static void UiHostGrabClear(ref RustPointerGrabSlots slots)
    {
        fixed (RustPointerGrabSlots* p = &slots)
            cxrs_ui_host_grab_clear(p);
    }

    internal static int UiHostGrabNextDispatch(in RustPointerGrabSlots slots, ReadOnlySpan<int> orders, ref byte visited)
    {
        if (orders.Length < 8) return -1;
        byte v = visited;
        fixed (RustPointerGrabSlots* sp = &slots)
        fixed (int* op = orders)
        {
            int idx = cxrs_ui_host_grab_next_dispatch(sp, op, v, &v);
            visited = v;
            return idx;
        }
    }

    internal static byte UiHostWindowLayer(byte baseLayer, bool underFade, bool dropUnderGui, bool raiseAboveNui)
        => cxrs_ui_host_window_layer(
            baseLayer, underFade ? (byte)1 : (byte)0,
            dropUnderGui ? (byte)1 : (byte)0, raiseAboveNui ? (byte)1 : (byte)0);

    internal static byte UiHostWindowBand(
        byte baseLayer, bool underFade, bool dropUnderGui, bool raiseAboveNui, bool popupOpen)
        => cxrs_ui_host_window_band(
            baseLayer, underFade ? (byte)1 : (byte)0,
            dropUnderGui ? (byte)1 : (byte)0, raiseAboveNui ? (byte)1 : (byte)0,
            popupOpen ? (byte)1 : (byte)0);

    internal static bool UiHostPointInRect(float px, float py, float x, float y, float w, float h)
        => cxrs_ui_host_point_in_rect(px, py, x, y, w, h) != 0;

    internal static float UiHostClampAxis(float pos, float size, float viewport)
        => cxrs_ui_host_clamp_axis(pos, size, viewport);

    internal static byte UiHostWindowChromeCursor(
        float px, float py, float x, float y, float w, float h, float scale, bool resizable, bool draggable)
        => cxrs_ui_host_window_chrome_cursor(
            px, py, x, y, w, h, scale, resizable ? (byte)1 : (byte)0, draggable ? (byte)1 : (byte)0);

    internal static void UiHostPlacementResolveSize(
        int vw, int vh, float minW, float minH, float margin,
        float? storedW, float? storedH, out float w, out float h)
    {
        float lw = 0f, lh = 0f;
        cxrs_ui_host_placement_resolve_size(
            vw, vh, minW, minH, margin,
            storedW.HasValue ? (byte)1 : (byte)0, storedW ?? 0f,
            storedH.HasValue ? (byte)1 : (byte)0, storedH ?? 0f,
            &lw, &lh);
        w = lw; h = lh;
    }

    internal static void UiHostPlacementResolvePos(
        int vw, int vh, float w, float h, bool placed,
        float storedX, float storedY, float defX, float defY, out float x, out float y)
    {
        float lx = 0f, ly = 0f;
        cxrs_ui_host_placement_resolve_pos(
            vw, vh, w, h, placed ? (byte)1 : (byte)0,
            storedX, storedY, defX, defY, &lx, &ly);
        x = lx; y = ly;
    }

    internal static byte UiAnchorDetect(float x, float y, float w, float h, float vw, float vh)
        => cxrs_ui_anchor_detect(x, y, w, h, vw, vh);

    internal static void UiAnchorCapture(
        byte mode, float x, float y, float w, float h, float vw, float vh,
        out byte anchor, out float ox, out float oy)
    {
        byte la = UiAnchorTopLeft;
        float lox = 0f, loy = 0f;
        cxrs_ui_anchor_capture(mode, x, y, w, h, vw, vh, &la, &lox, &loy);
        anchor = la; ox = lox; oy = loy;
    }

    internal static void UiAnchorResolve(
        byte anchor, float ox, float oy, float w, float h, float vw, float vh, bool clamp,
        out float x, out float y)
    {
        float lx = 0f, ly = 0f;
        cxrs_ui_anchor_resolve(anchor, ox, oy, w, h, vw, vh, clamp ? (byte)1 : (byte)0, &lx, &ly);
        x = lx; y = ly;
    }

    internal static int UiHostPlacementEncode(in RustPlacementRecord rec, Span<byte> outBuf)
    {
        fixed (RustPlacementRecord* rp = &rec)
        fixed (byte* bp = outBuf)
            return (int)cxrs_ui_host_placement_encode(rp, bp, (nuint)outBuf.Length);
    }

    internal static bool UiHostPlacementDecode(ReadOnlySpan<byte> buf, out RustPlacementRecord rec)
    {
        RustPlacementRecord r = default;
        fixed (byte* bp = buf)
        {
            bool ok = cxrs_ui_host_placement_decode(bp, (nuint)buf.Length, &r) != 0;
            rec = r;
            return ok;
        }
    }

    internal static bool UiHostDrawAppendPlan(
        int vertN, int vertsCap, int prevVertN, int spanFloats, int reqVerts, out RustDrawAppendPlan plan)
    {
        RustDrawAppendPlan p = default;
        bool ok = cxrs_ui_host_draw_append_plan(vertN, vertsCap, prevVertN, spanFloats, reqVerts, &p) != 0;
        plan = p;
        return ok;
    }

    internal static int UiHostGrowCap(int curCap, int needed) => cxrs_ui_host_grow_cap(curCap, needed);

    internal static bool UiHostDirtyDiffCopy(
        ReadOnlySpan<float> src, Span<float> dst, out int head, out int tail)
    {
        int n = Math.Min(src.Length, dst.Length);
        int h = 0, t = 0;
        if (n <= 0) { head = 0; tail = 0; return false; }
        fixed (float* sp = src)
        fixed (float* dp = dst)
        {
            bool changed = cxrs_ui_host_dirty_diff_copy(sp, dp, n, &h, &t) != 0;
            head = h; tail = t;
            return changed;
        }
    }

    internal static void UiHostDirtySpanMerge(ref int dirtyStart, ref int dirtyEnd, int lo, int hi)
    {
        int s = dirtyStart, e = dirtyEnd;
        if (cxrs_ui_host_dirty_span_merge(s, e, lo, hi, &s, &e) != 0)
        {
            dirtyStart = s;
            dirtyEnd = e;
        }
    }

    internal static bool UiHostCmdSameState(in RustUiCmdState a, in RustUiCmdState b)
    {
        fixed (RustUiCmdState* ap = &a)
        fixed (RustUiCmdState* bp = &b)
            return cxrs_ui_host_cmd_same_state(ap, bp) != 0;
    }

    internal static bool UiHostClipQuad(
        float x0, float y0, float x1, float y1,
        float u0, float v0, float u1, float v1,
        float r, float g, float b, float a,
        float clipX0, float clipX1, float clipY0, float clipY1,
        Span<float> outFloats)
    {
        if (outFloats.Length < 48) return false;
        fixed (float* p = outFloats)
            return cxrs_ui_host_clip_quad(
                x0, y0, x1, y1, u0, v0, u1, v1, r, g, b, a,
                clipX0, clipX1, clipY0, clipY1, p) != 0;
    }

    internal static bool UiHostGlyphSprite(
        float w, float h, float u0, float v0, float u1, float v1,
        float cx, float cy, float angle,
        float r, float g, float b, float a,
        Span<float> outFloats)
    {
        if (outFloats.Length < 48) return false;
        fixed (float* p = outFloats)
            return cxrs_ui_host_glyph_sprite(w, h, u0, v0, u1, v1, cx, cy, angle, r, g, b, a, p) != 0;
    }

    internal static int UiHostNineSlice(
        float x0, float y0, float x1, float y1,
        int tw, int th, int l, int t, int r, int bt,
        float scale, float cr, float cg, float cb, float ca,
        float clipX0, float clipX1, float clipY0, float clipY1,
        Span<float> outFloats)
    {
        if (outFloats.Length < 432) return 0;
        fixed (float* p = outFloats)
            return cxrs_ui_host_nine_slice(
                x0, y0, x1, y1, tw, th, l, t, r, bt,
                scale, cr, cg, cb, ca, clipX0, clipX1, clipY0, clipY1, p);
    }

    internal static bool UiHostLineQuad(
        float x0, float y0, float x1, float y1, float thickness,
        float su, float sv, float r, float g, float b, float a,
        Span<float> outFloats)
    {
        if (outFloats.Length < 48) return false;
        fixed (float* p = outFloats)
            return cxrs_ui_host_line_quad(x0, y0, x1, y1, thickness, su, sv, r, g, b, a, p) != 0;
    }

    internal static bool UiHostQuadFill<TQuad>(
        float x0, float y0, float x1, float y1,
        float u0, float v0, float u1, float v1,
        float r, float g, float b, float a,
        out TQuad outQuad) where TQuad : unmanaged
    {
        TQuad q = default;
        if (sizeof(TQuad) != 48 * sizeof(float))
        {
            outQuad = q;
            return false;
        }
        bool ok = cxrs_ui_host_quad_fill(x0, y0, x1, y1, u0, v0, u1, v1, r, g, b, a, &q) != 0;
        outQuad = q;
        return ok;
    }

    internal static int UiHostDiscVertCount(int segs, bool radiusPos)
        => cxrs_ui_host_disc_vert_count(segs, radiusPos ? (byte)1 : (byte)0);

    internal static int UiHostRingVertCount(int segs, bool outerPos, bool outerGtInner, bool innerPos)
        => cxrs_ui_host_ring_vert_count(
            segs, outerPos ? (byte)1 : (byte)0, outerGtInner ? (byte)1 : (byte)0, innerPos ? (byte)1 : (byte)0);

    internal static int UiHostWedgeVertCount(int segs, bool radiusPos)
        => cxrs_ui_host_wedge_vert_count(segs, radiusPos ? (byte)1 : (byte)0);

    internal static int UiHostGuiFramePlan(bool windows, Span<byte> outSteps)
    {
        fixed (byte* p = outSteps)
            return (int)cxrs_ui_host_gui_frame_plan(windows ? (byte)1 : (byte)0, p, (nuint)outSteps.Length);
    }

    internal static bool UiHostNkWorldStep(ref bool underDrawn)
    {
        byte b = underDrawn ? (byte)1 : (byte)0;
        bool draw = cxrs_ui_host_nk_world_step(&b) != 0;
        underDrawn = b != 0;
        return draw;
    }

    internal static byte UiHostNkFlushFrom(bool worldDrawn)
        => cxrs_ui_host_nk_flush_from(worldDrawn ? (byte)1 : (byte)0);

    internal static RustLoadScreenLayout UiHostLoadScreenLayout(
        float w, float h, float scale, float lineHeight, float ascent, float skipW, bool panel, bool skipOpen)
    {
        RustLoadScreenLayout res = default;
        cxrs_ui_host_load_screen_layout(
            w, h, scale, lineHeight, ascent, skipW,
            panel ? (byte)1 : (byte)0, skipOpen ? (byte)1 : (byte)0, &res);
        return res;
    }

    internal static float UiHostGearFaceFor(float scale) => cxrs_ui_host_gear_face_for(scale);

    internal static void UiHostGearLayout(ref RustMenuGearState st, float vpW, float vpH, float scale, float gw, float gh)
    {
        fixed (RustMenuGearState* p = &st)
            cxrs_ui_host_gear_layout(p, vpW, vpH, scale, gw, gh);
    }

    internal static bool UiHostGearContains(in RustMenuGearState st, float px, float py)
    {
        fixed (RustMenuGearState* p = &st)
            return cxrs_ui_host_gear_contains(p, px, py) != 0;
    }

    internal static (float X0, float Y0, float X1, float Y1) UiHostGearBadge(in RustMenuGearState st)
    {
        float x0 = 0f, y0 = 0f, x1 = 0f, y1 = 0f;
        fixed (RustMenuGearState* p = &st)
            cxrs_ui_host_gear_badge(p, &x0, &y0, &x1, &y1);
        return (x0, y0, x1, y1);
    }

    internal static void UiHostGearTick(ref RustMenuGearState st, float dt)
    {
        fixed (RustMenuGearState* p = &st)
            cxrs_ui_host_gear_tick(p, dt);
    }

    internal static (float R, float G, float B, float A) UiHostGearTint(in RustMenuGearState st)
    {
        float r = 0f, g = 0f, b = 0f, a = 0f;
        fixed (RustMenuGearState* p = &st)
            cxrs_ui_host_gear_tint(p, &r, &g, &b, &a);
        return (r, g, b, a);
    }

    internal static bool UiHostAttentionRaise(ref RustGearAttentionQueue q, ulong owner, out int idx, out bool isNew)
    {
        int i = 0;
        byte n = 0;
        fixed (RustGearAttentionQueue* p = &q)
        {
            bool ok = cxrs_ui_host_attention_raise(p, owner, &i, &n) != 0;
            idx = i; isNew = n != 0;
            return ok;
        }
    }

    internal static bool UiHostAttentionClear(ref RustGearAttentionQueue q, ulong owner)
    {
        fixed (RustGearAttentionQueue* p = &q)
            return cxrs_ui_host_attention_clear(p, owner) != 0;
    }

    internal static ulong UiHostAttentionHead(in RustGearAttentionQueue q)
    {
        fixed (RustGearAttentionQueue* p = &q)
            return cxrs_ui_host_attention_head(p);
    }

    internal static bool UiHostAttentionBadgeShown(in RustGearAttentionQueue q, bool atMainMenu)
    {
        fixed (RustGearAttentionQueue* p = &q)
            return cxrs_ui_host_attention_badge_shown(p, atMainMenu ? (byte)1 : (byte)0) != 0;
    }

    internal static void UiHostThemeNotePointer(ref RustThemeTransitionState st, int x, int y, long nowTicks)
    {
        fixed (RustThemeTransitionState* p = &st)
            cxrs_ui_host_theme_note_pointer(p, x, y, nowTicks);
    }

    internal static void UiHostThemeBeginSuppress(ref RustThemeTransitionState st)
    {
        fixed (RustThemeTransitionState* p = &st)
            cxrs_ui_host_theme_begin_suppress(p);
    }

    internal static void UiHostThemeEndSuppress(ref RustThemeTransitionState st)
    {
        fixed (RustThemeTransitionState* p = &st)
            cxrs_ui_host_theme_end_suppress(p);
    }

    internal static bool UiHostThemeShouldDefer(
        ref RustThemeTransitionState st, bool visualChanged, bool serverHeld, bool knobOn)
    {
        fixed (RustThemeTransitionState* p = &st)
            return cxrs_ui_host_theme_should_defer(
                p, visualChanged ? (byte)1 : (byte)0,
                serverHeld ? (byte)1 : (byte)0, knobOn ? (byte)1 : (byte)0) != 0;
    }

    internal static void UiHostThemeArm(ref RustThemeTransitionState st, uint accentRgba, long nowTicks, long freq)
    {
        fixed (RustThemeTransitionState* p = &st)
            cxrs_ui_host_theme_arm(p, accentRgba, nowTicks, freq);
    }

    internal static bool UiHostThemeCompleteCapture(ref RustThemeTransitionState st, int w, int h, long nowTicks)
    {
        fixed (RustThemeTransitionState* p = &st)
            return cxrs_ui_host_theme_complete_capture(p, w, h, nowTicks) != 0;
    }

    internal static bool UiHostThemeTrySample(
        ref RustThemeTransitionState st, int w, int h, long nowTicks, long freq, out RustThemeTransitionFrame frame)
    {
        RustThemeTransitionFrame f = default;
        fixed (RustThemeTransitionState* p = &st)
        {
            bool ok = cxrs_ui_host_theme_try_sample(p, w, h, nowTicks, freq, &f) != 0;
            frame = f;
            return ok;
        }
    }

    internal static bool UiHostThemeCancel(ref RustThemeTransitionState st)
    {
        fixed (RustThemeTransitionState* p = &st)
            return cxrs_ui_host_theme_cancel(p) != 0;
    }
}
