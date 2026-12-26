using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Frustum plane matching `cx_core::alloy::renderer_scene::SceneCullPlane` (16 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneCullPlane
{
    public float Nx, Ny, Nz, Offset;
}

/// <summary>Axis-aligned box matching `cx_core::alloy::renderer_scene::SceneBox` (24 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneBox
{
    public float MinX, MinY, MinZ, MaxX, MaxY, MaxZ;
}

/// <summary>Bounding sphere matching `cx_core::alloy::renderer_scene::SceneSphere` (16 bytes).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneSphere
{
    public float Cx, Cy, Cz, Radius;
}

/// <summary>Two-tier matrix motion + teleport outcome matching `cx_core::alloy::renderer_scene::SceneMoveLevelsOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneMoveLevelsOut
{
    public byte CasterMoved;
    public byte MoverMoved;
    public byte Teleported;
    public byte NonFinite;
}

/// <summary>Sky texture/PBR masks and partitioned record slot matching `cx_core::alloy::renderer_scene::SceneSkyMasksOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneSkyMasksOut
{
    public int TexMask;
    public int PbrMask;
    public int Srec;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

/// <summary>EnvMap step transition matching `cx_core::alloy::renderer_scene::SceneEnvMapStepOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneEnvMapStepOut
{
    public byte Action;
    public byte NextOnFallback;
    public byte NextMissing;
    public byte NextDirty;
}

/// <summary>Texture retire/zero-handle scan summary matching `cx_core::alloy::renderer_scene::SceneRetireScanOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneRetireScanOut
{
    public byte Matched;
    private byte _p0, _p1, _p2;
    public int MatchCount;
    public int ZeroedCount;
}

/// <summary>Texture name swap scan summary matching `cx_core::alloy::renderer_scene::SceneSwapScanOut`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneSwapScanOut
{
    public int SwappedCount;
    public byte Overflow;
    private byte _p0, _p1, _p2;
}

/// <summary>2D float vector matching `cx_core::alloy::renderer_scene::SceneVec2Out`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneVec2Out
{
    public float X, Y;
}

/// <summary>3D float vector matching `cx_core::alloy::renderer_scene::SceneVec3Out`.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneVec3Out
{
    public float X, Y, Z;
}

public static unsafe partial class RustHost
{
    private const int P19SceneGateRowBytes = 32;
    private const int P19SceneBoxBytes = 24;
    private const int P19SceneSphereBytes = 16;
    private const int P19ScenePlaneBytes = 16;
    private const int P19SceneBoneMatrices = 64;

    // =======================================================================
    // 1. Slot Masks, Ownership Table, Order Sort & Bulk Scans
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_next_record_own_cap(int ownCount, int currentCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_sky_record_slot(int recOwnCap, int skyN);

    // =======================================================================
    // 2. Open-Addressed Handle Table, Generation & Bulk Scans
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p19_scene_handle_drop(
        int* hTid, ulong* hVal, nuint len, int tid);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_scan_swap_tids(
        nuint ownCount, int oldName, int newName,
        int* recTid, nuint recTidLen, int* recTidS, nuint recTidSLen,
        byte* recSwapped, nuint recSwappedLen, int* swapSlots, nuint swapSlotsLen,
        nuint swapN, byte overflow, RustSceneSwapScanOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_scan_retire_tids(
        nuint ownCount, int* names, nuint namesLen,
        int* recTid, nuint recTidLen, int* recTidS, nuint recTidSLen,
        byte* gates, nuint gatesLen, int* recTexStamp, nuint stampLen,
        RustSceneRetireScanOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_scan_zero_handles(
        nuint ownCount, uint* handles, nuint handlesLen,
        uint* dTexH, nuint dTexHLen, byte* gates, nuint gatesLen,
        int* recTexStamp, nuint stampLen, int* outDirtySlots, nuint dirtyCap,
        RustSceneRetireScanOut* outRes);

    // =======================================================================
    // 3. Route, Visibility, Casters, DbStage, DbPass, DbSky, EnvMap
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_sky_unit_masks(
        uint* unitNames, int recOwnCap, int skyN, RustSceneSkyMasksOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern long cxrs_p19_scene_sky_state_key(uint sceneVal, int validSlots, int roles, byte skyOff);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_sky_park_offset(
        float fx, float fy, float fz, float ox, float oy, float oz, RustSceneVec3Out* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_select_pass_wind(
        byte owned, float baseX, float baseY, float areaX, float areaY, RustSceneVec2Out* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_envmap_copy_resref(byte* src, nuint srcLen, byte* dst);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_envmap_resref_len(byte* buf);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_envmap_same_resref(byte* a, byte* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_envmap_step_decision(
        byte armed, byte dirty, byte missing, byte onFallback, byte texFinal, byte wantedEmpty,
        RustSceneEnvMapStepOut* outRes);

    // =======================================================================
    // 4. Bones & Motion
    // =======================================================================

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p19_scene_next_dangly_prev_cap(int curUsed, int addVerts, int curCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_palette_moved(uint* now, uint* prev);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p19_scene_move_levels(float* was, float* now, RustSceneMoveLevelsOut* outRes);

    // =======================================================================
    // 5. Managed Wrappers (`P19Scene*`)
    // =======================================================================

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneNextRecordOwnCap(int ownCount, int currentCap)
        => cxrs_p19_scene_next_record_own_cap(ownCount, currentCap);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneSkyRecordSlot(int recOwnCap, int skyN)
        => cxrs_p19_scene_sky_record_slot(recOwnCap, skyN);

    internal static ulong P19SceneHandleDrop(Span<int> hTid, Span<ulong> hVal, int tid)
    {
        fixed (int* pt = hTid)
        fixed (ulong* pv = hVal)
            return cxrs_p19_scene_handle_drop(pt, pv, (nuint)hTid.Length, tid);
    }

    internal static RustSceneSwapScanOut P19SceneScanSwapTids(
        int ownCount, int oldName, int newName,
        Span<int> recTid, Span<int> recTidS, Span<bool> recSwapped,
        Span<int> swapSlots, int swapN, bool overflow)
    {
        RustSceneSwapScanOut res = default;
        if (ownCount <= 0) return new RustSceneSwapScanOut { SwappedCount = swapN, Overflow = overflow ? (byte)1 : (byte)0 };
        Span<byte> swappedBytes = MemoryMarshal.Cast<bool, byte>(recSwapped);
        fixed (int* prt = recTid)
        fixed (int* prts = recTidS)
        fixed (byte* psw = swappedBytes)
        fixed (int* pss = swapSlots)
            cxrs_p19_scene_scan_swap_tids(
                (nuint)ownCount, oldName, newName,
                prt, (nuint)recTid.Length, prts, (nuint)recTidS.Length,
                psw, (nuint)swappedBytes.Length, pss, (nuint)swapSlots.Length,
                (nuint)Math.Max(0, swapN), overflow ? (byte)1 : (byte)0, &res);
        return res;
    }

    internal static RustSceneRetireScanOut P19SceneScanRetireTids(
        int ownCount, ReadOnlySpan<int> names,
        ReadOnlySpan<int> recTid, ReadOnlySpan<int> recTidS,
        Span<byte> gateBytes, Span<int> recTexStamp)
    {
        RustSceneRetireScanOut res = default;
        if (ownCount <= 0 || names.IsEmpty) return res;
        fixed (int* pn = names)
        fixed (int* prt = recTid)
        fixed (int* prts = recTidS)
        fixed (byte* pg = gateBytes)
        fixed (int* pst = recTexStamp)
            cxrs_p19_scene_scan_retire_tids(
                (nuint)ownCount, pn, (nuint)names.Length,
                prt, (nuint)recTid.Length, prts, (nuint)recTidS.Length,
                pg, (nuint)(gateBytes.Length / P19SceneGateRowBytes),
                pst, (nuint)recTexStamp.Length, &res);
        return res;
    }

    internal static RustSceneRetireScanOut P19SceneScanZeroHandles(
        int ownCount, ReadOnlySpan<uint> handles,
        Span<uint> dTexHFlat, Span<byte> gateBytes, Span<int> recTexStamp,
        Span<int> outDirtySlots)
    {
        RustSceneRetireScanOut res = default;
        if (ownCount <= 0 || handles.IsEmpty) return res;
        fixed (uint* ph = handles)
        fixed (uint* pdt = dTexHFlat)
        fixed (byte* pg = gateBytes)
        fixed (int* pst = recTexStamp)
        fixed (int* pds = outDirtySlots)
            cxrs_p19_scene_scan_zero_handles(
                (nuint)ownCount, ph, (nuint)handles.Length,
                pdt, (nuint)dTexHFlat.Length,
                pg, (nuint)(gateBytes.Length / P19SceneGateRowBytes),
                pst, (nuint)recTexStamp.Length,
                pds, (nuint)outDirtySlots.Length, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneSkyMasksOut P19SceneSkyUnitMasks(ReadOnlySpan<uint> unitNames, int recOwnCap, int skyN)
    {
        RustSceneSkyMasksOut res = default;
        if (unitNames.Length < 11) return res;
        fixed (uint* pu = unitNames)
            cxrs_p19_scene_sky_unit_masks(pu, recOwnCap, skyN, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static long P19SceneSkyStateKey(uint sceneVal, int validSlots, int roles, bool skyOff)
        => cxrs_p19_scene_sky_state_key(sceneVal, validSlots, roles, skyOff ? (byte)1 : (byte)0);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static Vector3 P19SceneSkyParkOffset(Vector3 focus, Vector3 objPos)
    {
        RustSceneVec3Out res = default;
        cxrs_p19_scene_sky_park_offset(focus.X, focus.Y, focus.Z, objPos.X, objPos.Y, objPos.Z, &res);
        return new Vector3(res.X, res.Y, res.Z);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static Vector2 P19SceneSelectPassWind(bool owned, Vector2 baseWind, Vector2 areaWind)
    {
        RustSceneVec2Out res = default;
        cxrs_p19_scene_select_pass_wind(
            owned ? (byte)1 : (byte)0, baseWind.X, baseWind.Y, areaWind.X, areaWind.Y, &res);
        return new Vector2(res.X, res.Y);
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void P19SceneEnvMapCopyResref(byte* src, int srcLen, byte* dst)
        => cxrs_p19_scene_envmap_copy_resref(src, src != null && srcLen > 0 ? (nuint)srcLen : 0, dst);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneEnvMapResrefLen(byte* buf) => cxrs_p19_scene_envmap_resref_len(buf);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19SceneEnvMapSameResref(byte* a, byte* b)
        => cxrs_p19_scene_envmap_same_resref(a, b) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneEnvMapStepOut P19SceneEnvMapStepDecision(
        bool armed, bool dirty, bool missing, bool onFallback, bool texFinal, bool wantedEmpty)
    {
        RustSceneEnvMapStepOut res = default;
        cxrs_p19_scene_envmap_step_decision(
            armed ? (byte)1 : (byte)0, dirty ? (byte)1 : (byte)0,
            missing ? (byte)1 : (byte)0, onFallback ? (byte)1 : (byte)0,
            texFinal ? (byte)1 : (byte)0, wantedEmpty ? (byte)1 : (byte)0, &res);
        return res;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static int P19SceneNextDanglyPrevCap(int curUsed, int addVerts, int curCap)
        => cxrs_p19_scene_next_dangly_prev_cap(curUsed, addVerts, curCap);

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool P19ScenePaletteMoved(ReadOnlySpan<Matrix4x4> now, ReadOnlySpan<Matrix4x4> prev)
    {
        if (now.Length < P19SceneBoneMatrices || prev.Length < P19SceneBoneMatrices) return false;
        fixed (Matrix4x4* pn = now)
        fixed (Matrix4x4* pp = prev)
            return cxrs_p19_scene_palette_moved((uint*)pn, (uint*)pp) != 0;
    }

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static RustSceneMoveLevelsOut P19SceneMoveLevels(in Matrix4x4 was, in Matrix4x4 now)
    {
        RustSceneMoveLevelsOut res = default;
        fixed (Matrix4x4* pw = &was)
        fixed (Matrix4x4* pn = &now)
            cxrs_p19_scene_move_levels((float*)pw, (float*)pn, &res);
        return res;
    }
}
