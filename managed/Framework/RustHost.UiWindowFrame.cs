using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>One window's move/resize grab, as <c>cx_core::ui::window_frame::FrameGrab</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustUiFrameGrab
{
    public byte Kind, Edges;
}

/// <summary>The live snapping settings, as <c>cx_core::ui::window_frame::SnapSettings</c>: grid pitch (0 = off), the
/// grid's anchor, the edge magnet (0 = off) and the screen it applies on.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustUiSnapSettings
{
    public float GridPx, CentreX, CentreY, EdgeThresh, VpW, VpH;
}

/// <summary>Where a frame's resize zones sit and how deep they are, as <c>cx_core::ui::window_frame::FrameZones</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustUiFrameZones
{
    public float X, Y, W, H, Grip, Edge;
    public byte Allowed, Grips, Inclusive, Bounded;
}

public static unsafe partial class RustHost
{
    // ---- Window frame (cx_core::ui::window_frame) ----

    internal const byte FrameGrabNone = 0, FrameGrabPending = 1, FrameGrabMove = 2, FrameGrabResize = 3;
    internal const byte FrameEdgeLeft = 1, FrameEdgeTop = 2, FrameEdgeRight = 4, FrameEdgeBottom = 8;
    internal const byte FrameStepIdle = 0, FrameStepApply = 1, FrameStepCancelled = 2;
    internal const byte FrameReleaseNone = 0, FrameReleaseClick = 1, FrameReleaseMoved = 2, FrameReleaseResized = 3;
    internal const byte FrameGripBottomRight = 1, FrameGripBottomLeft = 2, FrameGripTopRight = 4, FrameGripTopLeft = 8;
    internal const byte FrameResizeFree = 0, FrameResizeFarSnap = 1, FrameResizeGrid = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_grab_press(RustUiFrameGrab* g, byte edges, byte locked, byte pending);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_grab_motion(RustUiFrameGrab* g, byte passed, byte locked, byte cancelOnLock);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_grab_release(RustUiFrameGrab* g);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_grab_cancel(RustUiFrameGrab* g);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_sync_snap(RustUiSnapSettings* s, byte gridOn, int gridPx, byte edgeOn, int vpW, int vpH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_snap_rect(RustUiSnapSettings* s, float* x, float* y, float w, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_snap_to_rects(float* x, float* y, float w, float h, NuiSnapRect* rects, int n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_snap_resize_to_rects(byte edges, float* x, float* y, float* w, float* h, float minW, float maxW, float minH, float maxH, NuiSnapRect* rects, int n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_snap_move(RustUiSnapSettings* s, float* x, float* y, float w, float h, NuiSnapRect* rects, int n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_frame_snap_far(RustUiSnapSettings* s, byte axis, float origin, float startLen, float delta, float minLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_frame_grid_line(float v, float centre, float px);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_drag_passed(float dx, float dy, float threshold, byte inclusive);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_frame_ease_out_cubic(float t);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_open_fade(double elapsed, float dur, float* alpha);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_zone_edges(RustUiFrameZones* z, float px, float py);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_size_bounds(float* min, float* max, byte minBoundedByMax);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_frame_resize_axis(RustUiSnapSettings* s, byte axis, byte mode, byte far, float origin, float startLen, float delta, float minLen, float maxLen, float* pos, float* len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_frame_clamp_span(float pos, float size, float lo, float hi, float start, float len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_frame_anchor_of(float pos, float len, float lo, float hi, byte nearGrip);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_frame_place_from_anchor(float anchor, float len, float lo, float hi, byte nearGrip);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_frame_square_target(float start, float dx, float dy, byte gripLeft, byte gripTop, float min, float max);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_ui_frame_square_fit(RustUiSnapSettings* s, float next, float ax, float ay, byte gripLeft, byte gripTop, float padW, float padH, float extraH, float min, float max, float vw, float vh);

    /// <summary>A press on a window's frame: <paramref name="edges"/> 0 moves, else resizes by those edges;
    /// <paramref name="pending"/> waits for the drag threshold. True when a grab was taken.</summary>
    internal static bool UiFrameGrabPress(ref RustUiFrameGrab g, byte edges, bool locked, bool pending)
    {
        fixed (RustUiFrameGrab* p = &g)
            return cxrs_ui_frame_grab_press(p, edges, locked ? (byte)1 : (byte)0, pending ? (byte)1 : (byte)0) != 0;
    }

    /// <summary>A pointer motion: one of <see cref="FrameStepIdle"/>, <see cref="FrameStepApply"/>, <see cref="FrameStepCancelled"/>.</summary>
    internal static byte UiFrameGrabMotion(ref RustUiFrameGrab g, bool passed, bool locked, bool cancelOnLock)
    {
        fixed (RustUiFrameGrab* p = &g)
            return cxrs_ui_frame_grab_motion(p, passed ? (byte)1 : (byte)0, locked ? (byte)1 : (byte)0, cancelOnLock ? (byte)1 : (byte)0);
    }

    /// <summary>The release, which always ends the grab: one of the <c>FrameRelease*</c> outcomes.</summary>
    internal static byte UiFrameGrabRelease(ref RustUiFrameGrab g)
    {
        fixed (RustUiFrameGrab* p = &g)
            return cxrs_ui_frame_grab_release(p);
    }

    /// <summary>Drops the grab with no outcome; true when there was one.</summary>
    internal static bool UiFrameGrabCancel(ref RustUiFrameGrab g)
    {
        fixed (RustUiFrameGrab* p = &g)
            return cxrs_ui_frame_grab_cancel(p) != 0;
    }

    /// <summary>The per-frame refresh of <paramref name="s"/> from the snapping knobs and the viewport.</summary>
    internal static void UiFrameSyncSnap(ref RustUiSnapSettings s, bool gridOn, int gridPx, bool edgeOn, int vpW, int vpH)
    {
        fixed (RustUiSnapSettings* p = &s)
            cxrs_ui_frame_sync_snap(p, gridOn ? (byte)1 : (byte)0, gridPx, edgeOn ? (byte)1 : (byte)0, vpW, vpH);
    }

    /// <summary>The grid and screen-edge snap of a window's top-left, in place.</summary>
    internal static void UiFrameSnapRect(in RustUiSnapSettings s, ref float x, ref float y, float w, float h)
    {
        RustUiSnapSettings copy = s;
        float lx = x, ly = y;
        if (cxrs_ui_frame_snap_rect(&copy, &lx, &ly, w, h) != 0) { x = lx; y = ly; }
    }

    /// <summary>The pull toward neighbouring windows' edges, in place.</summary>
    internal static void UiFrameSnapToRects(ref float x, ref float y, float w, float h, ReadOnlySpan<NuiSnapRect> rects)
    {
        float lx = x, ly = y;
        fixed (NuiSnapRect* r = rects)
            if (cxrs_ui_frame_snap_to_rects(&lx, &ly, w, h, r, rects.Length) != 0) { x = lx; y = ly; }
    }

    /// <summary>The pull of resized edges (<c>FrameEdge*</c>) toward neighbouring windows' edges, respecting
    /// <paramref name="minW"/>..<paramref name="maxW"/> and <paramref name="minH"/>..<paramref name="maxH"/>, in place.</summary>
    internal static void UiFrameSnapResizeToRects(byte edges, ref float x, ref float y, ref float w, ref float h,
                                                  float minW, float maxW, float minH, float maxH, ReadOnlySpan<NuiSnapRect> rects)
    {
        float lx = x, ly = y, lw = w, lh = h;
        fixed (NuiSnapRect* r = rects)
            if (cxrs_ui_frame_snap_resize_to_rects(edges, &lx, &ly, &lw, &lh, minW, maxW, minH, maxH, r, rects.Length) != 0)
            {
                x = lx; y = ly; w = lw; h = lh;
            }
    }

    /// <summary>A moved window's top-left: grid, screen edges, then (edge snap on) neighbouring windows, in place.</summary>
    internal static void UiFrameSnapMove(in RustUiSnapSettings s, ref float x, ref float y, float w, float h, ReadOnlySpan<NuiSnapRect> rects)
    {
        RustUiSnapSettings copy = s;
        float lx = x, ly = y;
        fixed (NuiSnapRect* r = rects)
            if (cxrs_ui_frame_snap_move(&copy, &lx, &ly, w, h, r, rects.Length) != 0) { x = lx; y = ly; }
    }

    /// <summary>One side of a window resized by its far edge (<paramref name="axis"/> 0 = width, else height).</summary>
    internal static float UiFrameSnapFar(in RustUiSnapSettings s, byte axis, float origin, float startLen, float delta, float minLen)
    {
        RustUiSnapSettings copy = s;
        return cxrs_ui_frame_snap_far(&copy, axis, origin, startLen, delta, minLen);
    }

    internal static float UiFrameGridLine(float v, float centre, float px) => cxrs_ui_frame_grid_line(v, centre, px);

    internal static bool UiFrameDragPassed(float dx, float dy, float threshold, bool inclusive)
        => cxrs_ui_frame_drag_passed(dx, dy, threshold, inclusive ? (byte)1 : (byte)0) != 0;

    internal static float UiFrameEaseOutCubic(float t) => cxrs_ui_frame_ease_out_cubic(t);

    /// <summary>The resize edges under the pointer (<c>FrameEdge*</c> mask), 0 for none: a grip corner first, then the
    /// side bands.</summary>
    internal static byte UiFrameZoneEdges(in RustUiFrameZones z, float px, float py)
    {
        RustUiFrameZones copy = z;
        return cxrs_ui_frame_zone_edges(&copy, px, py);
    }

    /// <summary>A resize's floor and cap made consistent: with <paramref name="minBoundedByMax"/> the floor gives way to a
    /// smaller cap, else the cap to the floor.</summary>
    internal static void UiFrameSizeBounds(ref float min, ref float max, bool minBoundedByMax)
    {
        float lo = min, hi = max;
        if (cxrs_ui_frame_size_bounds(&lo, &hi, minBoundedByMax ? (byte)1 : (byte)0) != 0) { min = lo; max = hi; }
    }

    /// <summary>One axis of a resize by one edge (<paramref name="far"/>: right or bottom), in a <c>FrameResize*</c>
    /// mode: the new position and length.</summary>
    internal static (float Pos, float Len) UiFrameResizeAxis(in RustUiSnapSettings s, byte axis, byte mode, bool far, float origin, float startLen, float delta, float minLen, float maxLen)
    {
        RustUiSnapSettings copy = s;
        float pos = origin, len = startLen;
        cxrs_ui_frame_resize_axis(&copy, axis, mode, far ? (byte)1 : (byte)0, origin, startLen, delta, minLen, maxLen, &pos, &len);
        return (pos, len);
    }

    /// <summary>One axis kept inside <c>[start, start + len]</c> with <paramref name="lo"/>/<paramref name="hi"/> px kept clear
    /// around the window.</summary>
    internal static float UiFrameClampSpan(float pos, float size, float lo, float hi, float start, float len)
        => cxrs_ui_frame_clamp_span(pos, size, lo, hi, start, len);

    internal static float UiFrameAnchorOf(float pos, float len, float lo, float hi, bool nearGrip)
        => cxrs_ui_frame_anchor_of(pos, len, lo, hi, nearGrip ? (byte)1 : (byte)0);

    internal static float UiFramePlaceFromAnchor(float anchor, float len, float lo, float hi, bool nearGrip)
        => cxrs_ui_frame_place_from_anchor(anchor, len, lo, hi, nearGrip ? (byte)1 : (byte)0);

    internal static float UiFrameSquareTarget(float start, float dx, float dy, bool gripLeft, bool gripTop, float min, float max)
        => cxrs_ui_frame_square_target(start, dx, dy, gripLeft ? (byte)1 : (byte)0, gripTop ? (byte)1 : (byte)0, min, max);

    /// <summary>A square resize's side fitted between the anchor and the viewport, then pulled to a screen edge within
    /// the magnet.</summary>
    internal static float UiFrameSquareFit(in RustUiSnapSettings s, float next, float ax, float ay, bool gripLeft, bool gripTop, float padW, float padH, float extraH, float min, float max, float vw, float vh)
    {
        RustUiSnapSettings copy = s;
        return cxrs_ui_frame_square_fit(&copy, next, ax, ay, gripLeft ? (byte)1 : (byte)0, gripTop ? (byte)1 : (byte)0, padW, padH, extraH, min, max, vw, vh);
    }

    /// <summary>The open fade <paramref name="elapsed"/> seconds into one of <paramref name="dur"/> seconds: the alpha, and
    /// whether it still runs.</summary>
    internal static bool UiFrameOpenFade(double elapsed, float dur, out float alpha)
    {
        float a = 1f;
        bool running = cxrs_ui_frame_open_fade(elapsed, dur, &a) != 0;
        alpha = a;
        return running;
    }
}
