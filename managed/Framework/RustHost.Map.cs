using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Managed callback table passed to <see cref="RustHost.MapHooksAttach"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMapCallbacks
{
    public nuint OnToggle;
    public nuint OnPopup;
    public nuint OnCloseModals;
    public nuint OnAreaTransition;
}

/// <summary>Tile minimap-icon UV coordinates for world corners TL, TR, BR, BL.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMapTileUvs
{
    public float U0, V0, U1, V1, U2, V2, U3, V3;
}

/// <summary>Per-tile animated visual parameters sampled from Rust <c>ExploreAnimator</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMapTileVisual
{
    public float Alpha;
    public float Scale;
    public float Glow;
    public byte Visible;
    public byte Pad0, Pad1, Pad2;
}

/// <summary>Expanding radial discovery shockwave ring sampled from Rust <c>ExploreAnimator</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMapWaveRing
{
    public float OriginWx;
    public float OriginWy;
    public float RadiusM;
    public float WidthM;
    public float Alpha;
}

/// <summary>Clamped off-screen minimap rim indicator.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMapEdgeIndicator
{
    public float X;
    public float Y;
    public float Angle;
    public byte Clamped;
    public byte Pad0, Pad1, Pad2;
}

/// <summary>Outer visual margins by which drawn minimap rim controls protrude past <c>(X, Y, Size, TotalH)</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMinimapMargins
{
    public float Left;
    public float Top;
    public float Right;
    public float Bottom;
}

/// <summary>What <see cref="RustHost.MapMinimapAreaView"/> places: the player and the area in world metres, the
/// viewport in screen pixels.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMinimapViewInput
{
    public float PlayerWx, PlayerWy;
    public float AreaW, AreaH;
    public float HalfW, HalfH;
    public float Inset;
    public float PxPerMeter, MaxPxPerMeter;
    public float RotRad;
    public byte IsCircle;
    public byte Rotates;
    public byte Pad0, Pad1;
}

/// <summary>The world point at the middle of the minimap, and its zoom.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMinimapView
{
    public float CenterWx, CenterWy;
    public float PxPerMeter;
}

/// <summary>Computed horizontal text layout for the minimap info pill (area name + optional coords/clock).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMinimapPillLayout
{
    public float NameX;
    public float NameClipX;
    public float RightX;
    public float RightClipX;
    public byte DrawName;
    public byte DrawRight;
    public byte Pad0, Pad1;
}

/// <summary>One breadcrumb trail vertex in world space.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMapTrailPoint
{
    public float Wx;
    public float Wy;
    public byte BreakBefore;
    public byte Pad0, Pad1, Pad2;
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_map_anim_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_anim_free(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_anim_reset(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_map_anim_sync(
        nint ptr, uint areaId, uint width, uint height, byte* bits, nuint bitsLen,
        float playerWx, float playerWy, double nowSec, byte style);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_map_anim_sample(
        nint ptr, double nowSec, byte style,
        CxMapTileVisual* outTiles, nuint tilesLen,
        CxMapWaveRing* outRings, nuint ringsLen,
        uint* outRingCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_map_trail_new();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_trail_free(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_trail_clear(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_trail_push(nint ptr, uint areaId, float wx, float wy, float minStepM);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_map_trail_copy(nint ptr, CxMapTrailPoint* outPts, nuint outLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_tile_uvs(byte orientation, CxMapTileUvs* outUvs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_edge_indicator(
        float sx, float sy, float cx, float cy, float halfW, float halfH,
        byte isCircle, float inset, CxMapEdgeIndicator* outInd);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_minimap_margins(
        float size, float scale, byte isCircle, byte labelAbove, byte rotate,
        CxMinimapMargins* outMargins);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_minimap_pill_layout(
        float px0, float px1, float scale, byte gripInPill, byte gripLeft,
        float nameW, float rightW, CxMinimapPillLayout* outLayout);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_minimap_area_view(CxMinimapViewInput* input, CxMinimapView* outView);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_hooks_attach(nint hooks, nint frames, CxMapCallbacks cbs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_map_close_stock_if_open(nint gui);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_notify_gui_event(nint gui, int eventType, int integer, uint oid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_send_pin_add(float x, float y, float z, byte* raw, nuint rawLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_send_pin_change(float x, float y, float z, byte* raw, nuint rawLen, uint pinId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_send_pin_remove(uint pinId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_local_update_pin(uint pinId, float x, float y, float z, byte* raw, nuint rawLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_local_remove_pin(nint areaPtr, uint pinId);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_can_dm_jump();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_send_dm_goto(uint areaId, float x, float y, float z, byte allPlayers);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_map_walk_to_point(float x, float y, float z);

    internal static nint MapAnimNew() => cxrs_map_anim_new();
    internal static void MapAnimFree(nint ptr) => cxrs_map_anim_free(ptr);
    internal static void MapAnimReset(nint ptr) => cxrs_map_anim_reset(ptr);

    internal static uint MapAnimSync(
        nint ptr, uint areaId, int width, int height, ReadOnlySpan<byte> bits,
        float playerWx, float playerWy, double nowSec, byte style)
    {
        if (ptr == 0 || width <= 0 || height <= 0) return 0;
        fixed (byte* bp = bits)
            return cxrs_map_anim_sync(ptr, areaId, (uint)width, (uint)height, bp, (nuint)bits.Length, playerWx, playerWy, nowSec, style);
    }

    internal static int MapAnimSample(
        nint ptr, double nowSec, byte style,
        Span<CxMapTileVisual> tiles, Span<CxMapWaveRing> rings, out int ringCount)
    {
        ringCount = 0;
        if (ptr == 0) return 0;
        uint rn = 0;
        fixed (CxMapTileVisual* tp = tiles)
        fixed (CxMapWaveRing* rp = rings)
        {
            uint active = cxrs_map_anim_sample(ptr, nowSec, style, tp, (nuint)tiles.Length, rp, (nuint)rings.Length, &rn);
            ringCount = (int)rn;
            return (int)active;
        }
    }

    internal static nint MapTrailNew() => cxrs_map_trail_new();
    internal static void MapTrailFree(nint ptr) => cxrs_map_trail_free(ptr);
    internal static void MapTrailClear(nint ptr) => cxrs_map_trail_clear(ptr);
    internal static void MapTrailPush(nint ptr, uint areaId, float wx, float wy, float minStepM)
        => cxrs_map_trail_push(ptr, areaId, wx, wy, minStepM);

    internal static int MapTrailCopy(nint ptr, Span<CxMapTrailPoint> outPts)
    {
        if (ptr == 0 || outPts.Length == 0) return 0;
        fixed (CxMapTrailPoint* pp = outPts)
            return (int)cxrs_map_trail_copy(ptr, pp, (nuint)outPts.Length);
    }

    internal static CxMapTileUvs MapTileUvs(byte orientation)
    {
        CxMapTileUvs uv = default;
        cxrs_map_tile_uvs(orientation, &uv);
        return uv;
    }

    internal static CxMapEdgeIndicator MapEdgeIndicator(
        float sx, float sy, float cx, float cy, float halfW, float halfH, bool isCircle, float inset)
    {
        CxMapEdgeIndicator ind = default;
        cxrs_map_edge_indicator(sx, sy, cx, cy, halfW, halfH, isCircle ? (byte)1 : (byte)0, inset, &ind);
        return ind;
    }

    internal static CxMinimapMargins MapMinimapMargins(
        float size, float scale, bool isCircle, bool labelAbove, bool rotate)
    {
        CxMinimapMargins m = default;
        cxrs_map_minimap_margins(size, scale, isCircle ? (byte)1 : (byte)0, labelAbove ? (byte)1 : (byte)0, rotate ? (byte)1 : (byte)0, &m);
        return m;
    }

    internal static CxMinimapPillLayout MapMinimapPillLayout(
        float px0, float px1, float scale, bool gripInPill, bool gripLeft, float nameW, float rightW)
    {
        CxMinimapPillLayout layout = default;
        cxrs_map_minimap_pill_layout(px0, px1, scale, gripInPill ? (byte)1 : (byte)0, gripLeft ? (byte)1 : (byte)0, nameW, rightW, &layout);
        return layout;
    }

    /// <summary>The minimap view that stays inside the area (<c>map.withinarea</c>).</summary>
    internal static CxMinimapView MapMinimapAreaView(CxMinimapViewInput input)
    {
        CxMinimapView view = default;
        cxrs_map_minimap_area_view(&input, &view);
        return view;
    }

    internal static bool MapHooksAttach(HookService hooks, in CxMapCallbacks cbs)
        => cxrs_map_hooks_attach(hooks.RustHandle, FrameRegistry.Global.RustHandle, cbs) != 0;

    internal static void MapCloseStockIfOpen(nint gui) => cxrs_map_close_stock_if_open(gui);
    internal static bool MapNotifyGuiEvent(nint gui, int eventType, int integer, uint oid)
        => cxrs_map_notify_gui_event(gui, eventType, integer, oid) != 0;

    internal static bool MapSendPinAdd(float x, float y, float z, ReadOnlySpan<byte> rawBytes)
    {
        fixed (byte* p = rawBytes)
            return cxrs_map_send_pin_add(x, y, z, p, (nuint)rawBytes.Length) != 0;
    }

    internal static bool MapSendPinChange(float x, float y, float z, ReadOnlySpan<byte> rawBytes, uint pinId)
    {
        fixed (byte* p = rawBytes)
            return cxrs_map_send_pin_change(x, y, z, p, (nuint)rawBytes.Length, pinId) != 0;
    }

    internal static bool MapSendPinRemove(uint pinId) => cxrs_map_send_pin_remove(pinId) != 0;

    internal static bool MapLocalUpdatePin(uint pinId, float x, float y, float z, ReadOnlySpan<byte> rawBytes)
    {
        fixed (byte* p = rawBytes)
            return cxrs_map_local_update_pin(pinId, x, y, z, p, (nuint)rawBytes.Length) != 0;
    }

    internal static bool MapLocalRemovePin(nint areaPtr, uint pinId)
        => cxrs_map_local_remove_pin(areaPtr, pinId) != 0;

    internal static bool MapCanDmJump() => cxrs_map_can_dm_jump() != 0;

    internal static bool MapSendDmGoto(uint areaId, float x, float y, float z, bool allPlayers)
        => cxrs_map_send_dm_goto(areaId, x, y, z, allPlayers ? (byte)1 : (byte)0) != 0;

    internal static bool MapWalkToPoint(float x, float y, float z)
        => cxrs_map_walk_to_point(x, y, z) != 0;
}
