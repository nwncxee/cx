using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17QuatWxyz
{
    public float W, X, Y, Z;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17DanglyGridPlan
{
    public uint Columns, Segments, JointCount, BoneCount;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17DanglySpringParams
{
    public float Omega, Zeta;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17DanglyPartWind
{
    public Vector3 BaseDir, BaseSide, BaseZ, EddyPhases;
    public float Turb, Speed;
    public byte Active, HasTurb, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17DanglyBodyBoxResult
{
    public byte Accepted, Dropped, _p0, _p1;
    public Vector3 A, B;
    public float Radius;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17DanglyStepParams
{
    public Matrix4x4 PartWorld;
    public Vector3 Mean, Point;
    public float Time, Field, Dt, WindGain, Tilt, Cage, StrandKnob, Omega, Zeta, AirGain, Cone;
    public Vector3 RestDown, Hang;
    public byte ClassId, Shear, RigStrand, Worn;
    public uint Columns, Segments;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17DanglyStateHeader
{
    public float Moved, PrevScale;
    public Vector3 PrevPos;
    public Quaternion PrevRot;
    public Matrix4x4 PrevWorld, InvWorld, WorldRot, WorldRotT;
    public byte Seeded, HasWorld, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17VanillaStateHeader
{
    public Vector3 PrevPos;
    public Quaternion PrevRot;
    public float Acc;
    public byte Seeded, _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AirTileSummary
{
    public uint TileCount, TreeTiles, DesertTiles, SwampTiles;
    public byte HasLava, HasWaterCorner, HasWaterEdge, HasSnow;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AirLookResult
{
    public byte Place, Winter, Water, Cave;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AirAreaEpochState
{
    public ulong Epoch;
    public byte HasLoaded, TableReady, _p0, _p1;
    public uint Flags, TileCount, TrunkCount;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17MistBox
{
    public int X0, X1, Y0, Y1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17MistVisChunkAddr
{
    public long Key;
    public uint LocalIndex, _pad;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17MistStepOut
{
    public byte Sent, _p0, _p1, _p2;
    public RustP17MistBox NextBox;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17MistCoastOut
{
    public byte Any, _p0, _p1, _p2;
    public float AirTop;
    public RustP17MistBox AirBox;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17AnimKeyResult
{
    public int Idx;
    public float Alpha;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17MorphFrameResult
{
    public int PosFrame, UvFrame;
    public byte LerpPos, LerpUv, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17ParentChainWalk
{
    public uint Hops;
    public byte ReachedRoot, CyclicOrOob, _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustP17NavBasisResult
{
    public Vector3 Forward, Right;
}

/// <summary>Phase 17 Slice 3 (<c>alloy_sims_p17</c>) thin P/Invoke bridge for Alloy CPU simulations &amp; math.</summary>
public static unsafe partial class RustHost
{
    // ---- 1. Services: BehaviorService & AirArea / AirPlaces ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_behavior_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_behavior_selfcheck();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_area_init(nint hooks, nint frames, nuint enterCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_as_air_area_set_table_ready(byte ready);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_area_epoch_state(RustP17AirAreaEpochState* outSt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p17_as_air_area_commit_enter(
        byte* tilesetPtr, nuint tilesetLen, uint flags, RustP17AirTileSummary* summary,
        Vector2* trunksPtr, nuint trunksLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p17_as_air_area_reset();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_as_air_places_clear_overrides();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_places_put_override(
        byte* setPtr, nuint setLen, byte* placePtr, nuint placeLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_places_lookup(byte* setPtr, nuint setLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_places_resolve(
        byte* setPtr, nuint setLen, uint flags, byte heldEnforced,
        byte* heldPtr, nuint heldLen, RustP17AirTileSummary* summary, RustP17AirLookResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_as_air_tile_count(int tileW, int tileH);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_tile_coords(uint idx, uint tileW, uint* outCol, uint* outRow);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_classify_corner(byte* tagPtr, nuint tagLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_is_water_edge(byte* tagPtr, nuint tagLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_air_parse_place(byte* rawPtr, nuint rawLen);

    internal static bool P17AsBehaviorInit(HookService hooks)
        => cxrs_p17_as_behavior_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool P17AsBehaviorSelfCheck() => cxrs_p17_as_behavior_selfcheck() != 0;

    internal static bool P17AsAirAreaInit(HookService hooks, nint enterCb)
        => cxrs_p17_as_air_area_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, unchecked((nuint)enterCb)) != 0;

    internal static void P17AsAirAreaSetTableReady(bool ready)
        => cxrs_p17_as_air_area_set_table_ready(ready ? (byte)1 : (byte)0);

    internal static RustP17AirAreaEpochState P17AsAirAreaEpochState()
    {
        RustP17AirAreaEpochState st = default;
        cxrs_p17_as_air_area_epoch_state(&st);
        return st;
    }

    internal static ulong P17AsAirAreaCommitEnter(
        string tileset, uint flags, in RustP17AirTileSummary summary, ReadOnlySpan<Vector2> trunks)
    {
        RustP17AirTileSummary sum = summary;
        byte[] setBytes = string.IsNullOrEmpty(tileset) ? [] : Encoding.UTF8.GetBytes(tileset);
        fixed (byte* sp = setBytes)
        fixed (Vector2* tp = trunks)
            return cxrs_p17_as_air_area_commit_enter(
                sp, (nuint)setBytes.Length, flags, &sum, tp, (nuint)trunks.Length);
    }

    internal static ulong P17AsAirAreaReset() => cxrs_p17_as_air_area_reset();

    internal static void P17AsAirPlacesClearOverrides() => cxrs_p17_as_air_places_clear_overrides();

    internal static bool P17AsAirPlacesPutOverride(string set, string place)
    {
        if (string.IsNullOrEmpty(set) || string.IsNullOrEmpty(place)) return false;
        byte[] sb = Encoding.UTF8.GetBytes(set);
        byte[] pb = Encoding.UTF8.GetBytes(place);
        fixed (byte* sp = sb)
        fixed (byte* pp = pb)
            return cxrs_p17_as_air_places_put_override(sp, (nuint)sb.Length, pp, (nuint)pb.Length) != 0;
    }

    internal static RustP17AirLookResult P17AsAirPlacesResolve(
        string tileset, uint flags, bool heldEnforced, string? heldName, in RustP17AirTileSummary summary)
    {
        RustP17AirTileSummary sum = summary;
        RustP17AirLookResult res = default;
        byte[] sb = string.IsNullOrEmpty(tileset) ? [] : Encoding.UTF8.GetBytes(tileset);
        byte[] hb = string.IsNullOrEmpty(heldName) ? [] : Encoding.UTF8.GetBytes(heldName);
        fixed (byte* sp = sb)
        fixed (byte* hp = hb)
            cxrs_p17_as_air_places_resolve(
                sp, (nuint)sb.Length, flags, heldEnforced ? (byte)1 : (byte)0,
                hp, (nuint)hb.Length, &sum, &res);
        return res;
    }

    internal static uint P17AsAirTileCount(int tileW, int tileH) => cxrs_p17_as_air_tile_count(tileW, tileH);

    internal static bool P17AsAirTileCoords(uint idx, uint tileW, out uint col, out uint row)
    {
        uint c = 0, r = 0;
        byte ok = cxrs_p17_as_air_tile_coords(idx, tileW, &c, &r);
        col = c; row = r;
        return ok != 0;
    }

    internal static byte P17AsAirClassifyCorner(string? tag)
    {
        if (string.IsNullOrEmpty(tag)) return 0;
        Span<byte> buf = stackalloc byte[128];
        int len = Encoding.UTF8.GetByteCount(tag) <= buf.Length
            ? Encoding.UTF8.GetBytes(tag, buf)
            : -1;
        if (len >= 0)
        {
            fixed (byte* p = buf)
                return cxrs_p17_as_air_classify_corner(p, (nuint)len);
        }
        byte[] big = Encoding.UTF8.GetBytes(tag);
        fixed (byte* p = big)
            return cxrs_p17_as_air_classify_corner(p, (nuint)big.Length);
    }

    internal static bool P17AsAirIsWaterEdge(string? tag)
    {
        if (string.IsNullOrEmpty(tag)) return false;
        Span<byte> buf = stackalloc byte[128];
        int len = Encoding.UTF8.GetByteCount(tag) <= buf.Length
            ? Encoding.UTF8.GetBytes(tag, buf)
            : -1;
        if (len >= 0)
        {
            fixed (byte* p = buf)
                return cxrs_p17_as_air_is_water_edge(p, (nuint)len) != 0;
        }
        byte[] big = Encoding.UTF8.GetBytes(tag);
        fixed (byte* p = big)
            return cxrs_p17_as_air_is_water_edge(p, (nuint)big.Length) != 0;
    }

    // ---- 2. Dangly Physics ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_compute_spring(
        float tightness, float period, nuint moving, double csum, RustP17DanglySpringParams* outSp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_dangly_height_corr(float* mobPtr, Vector3* posPtr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_classify(nuint moving, float corr, float zeta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_grid_plan(
        byte isSwing, float width, float length, RustP17DanglyGridPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_dangly_air_gust(float carried, float across);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_air_at(
        Vector3* at, float t, Vector3* mean, float field, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_air_sample_part(
        Vector3* origin, float t, Vector3* mean, float field, RustP17DanglyPartWind* outW);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_air_at_part(
        RustP17DanglyPartWind* w, Vector3* delta, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_body_closest(
        Vector3* a, Vector3* b, Vector3* p, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_body_add_box(
        Vector3* lo, Vector3* hi, Matrix4x4* world, nuint currentCount, RustP17DanglyBodyBoxResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_body_push(
        Vector3* capA, Vector3* capB, float* capR, nuint capCount,
        Vector3* x, Vector3* target, int* parent, nuint nj, Vector3* shove);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_colliders_push(
        Vector4* plane, Vector4* e0, Vector4* e1, Vector4* e2, nuint faces,
        int* first, int* count, nuint firstLen,
        int* pairFace, float* pairClear, nuint pairs,
        Vector3* x, Vector3* was, nuint nj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_dangly_joints_step(
        RustP17DanglyStepParams* p,
        Vector3* jointRest, int* jointParent, float* jointCap, nuint nj,
        Vector3* dragDiag, Vector3* dragOff, nuint dragLen,
        int* boneJoint, nuint nb,
        RustP17DanglyStateHeader* hdr,
        Vector3* sx, Vector3* sv, Vector3* published, Vector3* cachedTarget, nuint cachedTargetLen,
        Vector4* wallPlane, Vector4* wallE0, Vector4* wallE1, Vector4* wallE2, nuint wallFaces,
        int* wallFirst, int* wallCount, nuint wallFirstLen,
        int* wallPairFace, float* wallPairClear, nuint wallPairs,
        Vector3* bodyA, Vector3* bodyB, float* bodyR, nuint bodyCount,
        Matrix4x4* bonesOut, nuint bonesCap,
        byte* outPublished);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_vanilla_dangly_run(
        Vector3* rest, float* constraints, nuint n,
        float displacement, float tightness, float period,
        RustP17VanillaStateHeader* hdr,
        Vector3* cur, Vector3* prev, Vector3* vel,
        Vector3* worldPos, Quaternion* worldRot, Vector3* wind, float dt,
        Vector3* dst, float* outMoved);

    internal static RustP17DanglySpringParams P17AsDanglyComputeSpring(
        float tightness, float period, int moving, double csum)
    {
        RustP17DanglySpringParams sp = default;
        cxrs_p17_as_dangly_compute_spring(tightness, period, moving > 0 ? (nuint)moving : 0, csum, &sp);
        return sp;
    }

    internal static float P17AsDanglyHeightCorr(ReadOnlySpan<float> mob, ReadOnlySpan<Vector3> pos)
    {
        int n = Math.Min(mob.Length, pos.Length);
        if (n <= 0) return 0f;
        fixed (float* mp = mob)
        fixed (Vector3* pp = pos)
            return cxrs_p17_as_dangly_height_corr(mp, pp, (nuint)n);
    }

    internal static byte P17AsDanglyClassify(int moving, float corr, float zeta)
        => cxrs_p17_as_dangly_classify(moving > 0 ? (nuint)moving : 0, corr, zeta);

    internal static RustP17DanglyGridPlan P17AsDanglyGridPlan(bool isSwing, float width, float length)
    {
        RustP17DanglyGridPlan plan = default;
        cxrs_p17_as_dangly_grid_plan(isSwing ? (byte)1 : (byte)0, width, length, &plan);
        return plan;
    }

    internal static float P17AsDanglyAirGust(float carried, float across)
        => cxrs_p17_as_dangly_air_gust(carried, across);

    internal static Vector3 P17AsDanglyAirAt(Vector3 at, float t, Vector3 mean, float field)
    {
        Vector3 res = default;
        cxrs_p17_as_dangly_air_at(&at, t, &mean, field, &res);
        return res;
    }

    internal static RustP17DanglyPartWind P17AsDanglyAirSamplePart(Vector3 origin, float t, Vector3 mean, float field)
    {
        RustP17DanglyPartWind w = default;
        cxrs_p17_as_dangly_air_sample_part(&origin, t, &mean, field, &w);
        return w;
    }

    internal static Vector3 P17AsDanglyAirAtPart(in RustP17DanglyPartWind w, Vector3 delta)
    {
        RustP17DanglyPartWind copy = w;
        Vector3 res = default;
        cxrs_p17_as_dangly_air_at_part(&copy, &delta, &res);
        return res;
    }

    internal static Vector3 P17AsDanglyBodyClosest(Vector3 a, Vector3 b, Vector3 p)
    {
        Vector3 res = default;
        cxrs_p17_as_dangly_body_closest(&a, &b, &p, &res);
        return res;
    }

    internal static RustP17DanglyBodyBoxResult P17AsDanglyBodyAddBox(
        Vector3 lo, Vector3 hi, in Matrix4x4 world, int currentCount)
    {
        Matrix4x4 w = world;
        RustP17DanglyBodyBoxResult res = default;
        cxrs_p17_as_dangly_body_add_box(&lo, &hi, &w, currentCount > 0 ? (nuint)currentCount : 0, &res);
        return res;
    }

    internal static void P17AsDanglyBodyPush(
        ReadOnlySpan<Vector3> capA, ReadOnlySpan<Vector3> capB, ReadOnlySpan<float> capR, int capCount,
        Span<Vector3> x, ReadOnlySpan<Vector3> target, ReadOnlySpan<int> parent, int nj, Span<Vector3> shove)
    {
        capCount = Math.Min(capCount, Math.Min(capA.Length, Math.Min(capB.Length, capR.Length)));
        nj = Math.Min(nj, Math.Min(x.Length, Math.Min(target.Length, Math.Min(parent.Length, shove.Length))));
        if (capCount <= 0 || nj <= 0) return;
        fixed (Vector3* pa = capA)
        fixed (Vector3* pb = capB)
        fixed (float* pr = capR)
        fixed (Vector3* px = x)
        fixed (Vector3* pt = target)
        fixed (int* pp = parent)
        fixed (Vector3* ps = shove)
            cxrs_p17_as_dangly_body_push(pa, pb, pr, (nuint)capCount, px, pt, pp, (nuint)nj, ps);
    }

    internal static void P17AsDanglyCollidersPush(
        ReadOnlySpan<Vector4> plane, ReadOnlySpan<Vector4> e0, ReadOnlySpan<Vector4> e1, ReadOnlySpan<Vector4> e2, int faces,
        ReadOnlySpan<int> first, ReadOnlySpan<int> count,
        ReadOnlySpan<int> pairFace, ReadOnlySpan<float> pairClear, int pairs,
        Span<Vector3> x, ReadOnlySpan<Vector3> was, int nj)
    {
        faces = Math.Min(faces, Math.Min(plane.Length, Math.Min(e0.Length, Math.Min(e1.Length, e2.Length))));
        pairs = Math.Min(pairs, Math.Min(pairFace.Length, pairClear.Length));
        nj = Math.Min(nj, Math.Min(x.Length, was.Length));
        if (faces <= 0 || pairs <= 0 || nj <= 0) return;
        fixed (Vector4* ppl = plane)
        fixed (Vector4* pe0 = e0)
        fixed (Vector4* pe1 = e1)
        fixed (Vector4* pe2 = e2)
        fixed (int* pf = first)
        fixed (int* pc = count)
        fixed (int* ppf = pairFace)
        fixed (float* ppc = pairClear)
        fixed (Vector3* px = x)
        fixed (Vector3* pw = was)
            cxrs_p17_as_dangly_colliders_push(
                ppl, pe0, pe1, pe2, (nuint)faces,
                pf, pc, (nuint)Math.Min(first.Length, count.Length),
                ppf, ppc, (nuint)pairs, px, pw, (nuint)nj);
    }

    internal static bool P17AsDanglyJointsStep(
        in RustP17DanglyStepParams p,
        ReadOnlySpan<Vector3> jointRest, ReadOnlySpan<int> jointParent, ReadOnlySpan<float> jointCap,
        ReadOnlySpan<Vector3> dragDiag, ReadOnlySpan<Vector3> dragOff, ReadOnlySpan<int> boneJoint,
        ref RustP17DanglyStateHeader hdr,
        Span<Vector3> sx, Span<Vector3> sv, Span<Vector3> published, Span<Vector3> cachedTarget,
        ReadOnlySpan<Vector4> wallPlane, ReadOnlySpan<Vector4> wallE0, ReadOnlySpan<Vector4> wallE1, ReadOnlySpan<Vector4> wallE2, int wallFaces,
        ReadOnlySpan<int> wallFirst, ReadOnlySpan<int> wallCount,
        ReadOnlySpan<int> wallPairFace, ReadOnlySpan<float> wallPairClear, int wallPairs,
        ReadOnlySpan<Vector3> bodyA, ReadOnlySpan<Vector3> bodyB, ReadOnlySpan<float> bodyR, int bodyCount,
        Span<Matrix4x4> bonesOut)
    {
        int nj = Math.Min(
            Math.Min(jointRest.Length, Math.Min(jointParent.Length, jointCap.Length)),
            Math.Min(sx.Length, Math.Min(sv.Length, published.Length)));
        if (nj <= 0) return false;
        int dragLen = Math.Min(dragDiag.Length, dragOff.Length);
        int wallFirstLen = Math.Min(wallFirst.Length, wallCount.Length);
        wallFaces = Math.Clamp(wallFaces, 0, Math.Min(wallPlane.Length, Math.Min(wallE0.Length, Math.Min(wallE1.Length, wallE2.Length))));
        wallPairs = Math.Clamp(wallPairs, 0, Math.Min(wallPairFace.Length, wallPairClear.Length));
        bodyCount = Math.Clamp(bodyCount, 0, Math.Min(bodyA.Length, Math.Min(bodyB.Length, bodyR.Length)));
        RustP17DanglyStepParams pc = p;
        RustP17DanglyStateHeader hc = hdr;
        byte did = 0;
        fixed (Vector3* pjr = jointRest)
        fixed (int* pjp = jointParent)
        fixed (float* pjc = jointCap)
        fixed (Vector3* pdd = dragDiag)
        fixed (Vector3* pdo = dragOff)
        fixed (int* pbj = boneJoint)
        fixed (Vector3* psx = sx)
        fixed (Vector3* psv = sv)
        fixed (Vector3* ppub = published)
        fixed (Vector3* pct = cachedTarget)
        fixed (Vector4* pwpl = wallPlane)
        fixed (Vector4* pwe0 = wallE0)
        fixed (Vector4* pwe1 = wallE1)
        fixed (Vector4* pwe2 = wallE2)
        fixed (int* pwf = wallFirst)
        fixed (int* pwc = wallCount)
        fixed (int* pwpf = wallPairFace)
        fixed (float* pwpc = wallPairClear)
        fixed (Vector3* pba = bodyA)
        fixed (Vector3* pbb = bodyB)
        fixed (float* pbr = bodyR)
        fixed (Matrix4x4* pbo = bonesOut)
        {
            cxrs_p17_as_dangly_joints_step(
                &pc,
                pjr, pjp, pjc, (nuint)nj,
                pdd, pdo, (nuint)dragLen,
                pbj, (nuint)boneJoint.Length,
                &hc,
                psx, psv, ppub, pct, (nuint)cachedTarget.Length,
                pwpl, pwe0, pwe1, pwe2, (nuint)wallFaces,
                pwf, pwc, (nuint)wallFirstLen,
                pwpf, pwpc, (nuint)wallPairs,
                pba, pbb, pbr, (nuint)bodyCount,
                pbo, (nuint)bonesOut.Length,
                &did);
        }
        hdr = hc;
        return did != 0;
    }

    internal static float P17AsVanillaDanglyRun(
        ReadOnlySpan<Vector3> rest, ReadOnlySpan<float> constraints,
        float displacement, float tightness, float period,
        ref RustP17VanillaStateHeader hdr,
        Span<Vector3> cur, Span<Vector3> prev, Span<Vector3> vel,
        Vector3 worldPos, Quaternion worldRot, Vector3 wind, float dt, Span<Vector3> dst)
    {
        int n = Math.Min(Math.Min(rest.Length, constraints.Length), Math.Min(dst.Length, Math.Min(cur.Length, Math.Min(prev.Length, vel.Length))));
        if (n <= 0) return 0f;
        RustP17VanillaStateHeader hc = hdr;
        float moved = 0f;
        fixed (Vector3* pr = rest)
        fixed (float* pc = constraints)
        fixed (Vector3* pcur = cur)
        fixed (Vector3* pprev = prev)
        fixed (Vector3* pvel = vel)
        fixed (Vector3* pdst = dst)
        {
            cxrs_p17_as_vanilla_dangly_run(
                pr, pc, (nuint)n, displacement, tightness, period,
                &hc, pcur, pprev, pvel, &worldPos, &worldRot, &wind, dt, pdst, &moved);
        }
        hdr = hc;
        return moved;
    }

    // ---- 3. Ground Mist ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_as_mist_corner_for(float feet);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_as_mist_column(byte laid, int ox, int oy, float x, float y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_as_mist_fine_index(byte laid, int ox, int oy, float x, float y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_vis_tri_span_ok(long wx0, long wx1, long wy0, long wy1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_vis_chunk_addr(int wx, int wy, RustP17MistVisChunkAddr* outAddr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_mist_area_level(byte on, float amount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_raise_floor(float* floor, float z, float top, byte surface);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_try_slope(
        Vector3* a, Vector3* b, Vector3* c, float inv, byte water, Vector2* outSlope);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_mist_hauls(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_eddy(Vector2* rel, float sign, Vector2* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_lobes_phases(Vector3* at, float* out3);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_mist_lobes_of(float* phases3, float angle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_as_mist_air_substeps(float dt, float airTop);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_next_stamp(int stamp, int* outNext, byte* outClear);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_flow_step(
        float* depth, float* floor, byte* link, float* next,
        RustP17MistBox* mbox, RustP17MistBox* fbox, byte flat, float dt, RustP17MistStepOut* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_drift_step(
        float* depth, float* floor, byte* link, float* next,
        RustP17MistBox* boxIn, float area, float dt, Vector2* wind, byte* outSent);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_lift_falls(float* depth, float* lift, nuint len, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_air_carry(
        float* floor, byte* link, float* vx, float* vy,
        float* depth, float* lift, float* dd, float* dq,
        RustP17MistBox* airBox, float h, RustP17MistBox* outBox);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_mist_air_coast(
        float* floor, float* gx, float* gy, float* vx, float* vy, float* nx, float* ny,
        RustP17MistBox* airBox, float h, RustP17MistCoastOut* outRes);

    internal static int P17AsMistCornerFor(float feet) => cxrs_p17_as_mist_corner_for(feet);

    internal static int P17AsMistColumn(bool laid, int ox, int oy, float x, float y)
        => cxrs_p17_as_mist_column(laid ? (byte)1 : (byte)0, ox, oy, x, y);

    internal static int P17AsMistFineIndex(bool laid, int ox, int oy, float x, float y)
        => cxrs_p17_as_mist_fine_index(laid ? (byte)1 : (byte)0, ox, oy, x, y);

    internal static bool P17AsMistVisTriSpanOk(long wx0, long wx1, long wy0, long wy1)
        => cxrs_p17_as_mist_vis_tri_span_ok(wx0, wx1, wy0, wy1) != 0;

    internal static long P17AsMistVisChunkKey(int wx, int wy, out int localIdx)
    {
        RustP17MistVisChunkAddr addr = default;
        cxrs_p17_as_mist_vis_chunk_addr(wx, wy, &addr);
        localIdx = (int)addr.LocalIndex;
        return addr.Key;
    }

    internal static float P17AsMistAreaLevel(bool on, float amount)
        => cxrs_p17_as_mist_area_level(on ? (byte)1 : (byte)0, amount);

    internal static bool P17AsMistRaiseFloor(ref float floor, float z, float top, bool surface)
    {
        float local = floor;
        byte ok = cxrs_p17_as_mist_raise_floor(&local, z, top, surface ? (byte)1 : (byte)0);
        floor = local;
        return ok != 0;
    }

    internal static bool P17AsMistTrySlope(Vector3 a, Vector3 b, Vector3 c, float inv, bool water, out Vector2 slope)
    {
        Vector2 s = default;
        byte ok = cxrs_p17_as_mist_try_slope(&a, &b, &c, inv, water ? (byte)1 : (byte)0, &s);
        slope = s;
        return ok != 0;
    }

    internal static float P17AsMistHauls(float v) => cxrs_p17_as_mist_hauls(v);

    internal static Vector2 P17AsMistEddy(Vector2 rel, float sign)
    {
        Vector2 res = default;
        cxrs_p17_as_mist_eddy(&rel, sign, &res);
        return res;
    }

    internal static void P17AsMistLobesPhases(Vector3 at, out float a, out float b, out float c)
    {
        Span<float> p = stackalloc float[3];
        fixed (float* pp = p)
            cxrs_p17_as_mist_lobes_phases(&at, pp);
        a = p[0]; b = p[1]; c = p[2];
    }

    internal static float P17AsMistLobesOf(float a, float b, float c, float angle)
    {
        Span<float> p = stackalloc float[3];
        p[0] = a; p[1] = b; p[2] = c;
        fixed (float* pp = p)
            return cxrs_p17_as_mist_lobes_of(pp, angle);
    }

    internal static int P17AsMistAirSubsteps(float dt, float airTop)
        => (int)cxrs_p17_as_mist_air_substeps(dt, airTop);

    internal static int P17AsMistNextStamp(int stamp, out bool needClear)
    {
        int next = 1;
        byte clr = 0;
        cxrs_p17_as_mist_next_stamp(stamp, &next, &clr);
        needClear = clr != 0;
        return next;
    }

    private const int P17MistCells = 256 * 256;

    internal static RustP17MistStepOut P17AsMistFlowStep(
        ReadOnlySpan<float> depth, ReadOnlySpan<float> floor, ReadOnlySpan<byte> link, Span<float> next,
        RustP17MistBox mbox, RustP17MistBox fbox, bool flat, float dt)
    {
        RustP17MistStepOut res = default;
        if (depth.Length < P17MistCells || floor.Length < P17MistCells
            || link.Length < P17MistCells || next.Length < P17MistCells)
            return res;
        fixed (float* pd = depth)
        fixed (float* pf = floor)
        fixed (byte* pl = link)
        fixed (float* pn = next)
            cxrs_p17_as_mist_flow_step(pd, pf, pl, pn, &mbox, &fbox, flat ? (byte)1 : (byte)0, dt, &res);
        return res;
    }

    internal static bool P17AsMistDriftStep(
        ReadOnlySpan<float> depth, ReadOnlySpan<float> floor, ReadOnlySpan<byte> link, Span<float> next,
        RustP17MistBox boxIn, float area, float dt, Vector2 wind)
    {
        if (depth.Length < P17MistCells || floor.Length < P17MistCells
            || link.Length < P17MistCells || next.Length < P17MistCells)
            return false;
        byte sent = 0;
        fixed (float* pd = depth)
        fixed (float* pf = floor)
        fixed (byte* pl = link)
        fixed (float* pn = next)
            cxrs_p17_as_mist_drift_step(pd, pf, pl, pn, &boxIn, area, dt, &wind, &sent);
        return sent != 0;
    }

    internal static bool P17AsMistLiftFalls(ReadOnlySpan<float> depth, Span<float> lift, float dt)
    {
        int n = Math.Min(depth.Length, lift.Length);
        if (n <= 0) return false;
        fixed (float* pd = depth)
        fixed (float* pl = lift)
            return cxrs_p17_as_mist_lift_falls(pd, pl, (nuint)n, dt) != 0;
    }

    internal static RustP17MistBox P17AsMistAirCarry(
        ReadOnlySpan<float> floor, ReadOnlySpan<byte> link, ReadOnlySpan<float> vx, ReadOnlySpan<float> vy,
        Span<float> depth, Span<float> lift, Span<float> dd, Span<float> dq,
        RustP17MistBox airBox, float h)
    {
        RustP17MistBox outBox = default;
        if (floor.Length < P17MistCells || link.Length < P17MistCells
            || vx.Length < P17MistCells || vy.Length < P17MistCells
            || depth.Length < P17MistCells || lift.Length < P17MistCells
            || dd.Length < P17MistCells || dq.Length < P17MistCells)
            return outBox;
        fixed (float* pf = floor)
        fixed (byte* pl = link)
        fixed (float* pvx = vx)
        fixed (float* pvy = vy)
        fixed (float* pd = depth)
        fixed (float* plift = lift)
        fixed (float* pdd = dd)
        fixed (float* pdq = dq)
            cxrs_p17_as_mist_air_carry(pf, pl, pvx, pvy, pd, plift, pdd, pdq, &airBox, h, &outBox);
        return outBox;
    }

    internal static RustP17MistCoastOut P17AsMistAirCoast(
        ReadOnlySpan<float> floor, ReadOnlySpan<float> gx, ReadOnlySpan<float> gy,
        Span<float> vx, Span<float> vy, Span<float> nx, Span<float> ny,
        RustP17MistBox airBox, float h)
    {
        RustP17MistCoastOut outRes = default;
        if (floor.Length < P17MistCells || gx.Length < P17MistCells || gy.Length < P17MistCells
            || vx.Length < P17MistCells || vy.Length < P17MistCells
            || nx.Length < P17MistCells || ny.Length < P17MistCells)
            return outRes;
        fixed (float* pf = floor)
        fixed (float* pgx = gx)
        fixed (float* pgy = gy)
        fixed (float* pvx = vx)
        fixed (float* pvy = vy)
        fixed (float* pnx = nx)
        fixed (float* pny = ny)
            cxrs_p17_as_mist_air_coast(pf, pgx, pgy, pvx, pvy, pnx, pny, &airBox, h, &outRes);
        return outRes;
    }

    // ---- 4. Anim & Behavior ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_anim_key(float* timesPtr, int n, float t, RustP17AnimKeyResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_anim_slerp(
        RustP17QuatWxyz* a, RustP17QuatWxyz* b, float w, RustP17QuatWxyz* outQ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_anim_morph_frames(
        int frame, int vf, int tf, RustP17MorphFrameResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_quat_mul(
        RustP17QuatWxyz* a, RustP17QuatWxyz* b, RustP17QuatWxyz* outQ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_quat_rotate(
        RustP17QuatWxyz* q, Vector3* v, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_ypr(float yaw, float pitch, float roll, RustP17QuatWxyz* outQ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_quat_dot(RustP17QuatWxyz* a, RustP17QuatWxyz* b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_quat_norm(RustP17QuatWxyz* q, RustP17QuatWxyz* outQ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_quat_yaw(RustP17QuatWxyz* q);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_quat_pitch(RustP17QuatWxyz* q);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_quat_roll(RustP17QuatWxyz* q);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_quat_forward(RustP17QuatWxyz* q, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_clamp(float v, float lo, float hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_as_beh_round(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_yaw_of(Vector3* v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_cross(Vector3* a, Vector3* b, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_zoom(float dist, float zoomVel, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_step(float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_as_beh_lag(float rate, float dt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_focus_step(
        Vector3* focus, Vector3* target, Vector3* offset, float a, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_rig(
        Vector3* focus, float dist, RustP17QuatWxyz* q, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_gui_scaled(Vector3* p, float scale, Vector3* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_as_beh_viewport_span(float lo, float hi);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_as_beh_nav_basis(float yawDeg, RustP17NavBasisResult* outRes);

    internal static void P17AsAnimKey(float* times, int n, float t, out int idx, out float alpha)
    {
        RustP17AnimKeyResult res = default;
        cxrs_p17_as_anim_key(times, n, t, &res);
        idx = res.Idx;
        alpha = res.Alpha;
    }

    internal static RustP17QuatWxyz P17AsAnimSlerp(RustP17QuatWxyz a, RustP17QuatWxyz b, float w)
    {
        RustP17QuatWxyz res = default;
        cxrs_p17_as_anim_slerp(&a, &b, w, &res);
        return res;
    }

    internal static RustP17MorphFrameResult P17AsAnimMorphFrames(int frame, int vf, int tf)
    {
        RustP17MorphFrameResult res = default;
        cxrs_p17_as_anim_morph_frames(frame, vf, tf, &res);
        return res;
    }

    internal static RustP17QuatWxyz P17AsBehQuatMul(RustP17QuatWxyz a, RustP17QuatWxyz b)
    {
        RustP17QuatWxyz res = default;
        cxrs_p17_as_beh_quat_mul(&a, &b, &res);
        return res;
    }

    internal static Vector3 P17AsBehQuatRotate(RustP17QuatWxyz q, Vector3 v)
    {
        Vector3 res = default;
        cxrs_p17_as_beh_quat_rotate(&q, &v, &res);
        return res;
    }

    internal static RustP17QuatWxyz P17AsBehYawPitchRoll(float yaw, float pitch, float roll)
    {
        RustP17QuatWxyz res = default;
        cxrs_p17_as_beh_ypr(yaw, pitch, roll, &res);
        return res;
    }

    internal static float P17AsBehQuatDot(RustP17QuatWxyz a, RustP17QuatWxyz b)
        => cxrs_p17_as_beh_quat_dot(&a, &b);

    internal static RustP17QuatWxyz P17AsBehQuatNormalize(RustP17QuatWxyz q)
    {
        RustP17QuatWxyz res = default;
        cxrs_p17_as_beh_quat_norm(&q, &res);
        return res;
    }

    internal static float P17AsBehQuatYaw(RustP17QuatWxyz q) => cxrs_p17_as_beh_quat_yaw(&q);
    internal static float P17AsBehQuatPitch(RustP17QuatWxyz q) => cxrs_p17_as_beh_quat_pitch(&q);
    internal static float P17AsBehQuatRoll(RustP17QuatWxyz q) => cxrs_p17_as_beh_quat_roll(&q);

    internal static Vector3 P17AsBehQuatForward(RustP17QuatWxyz q)
    {
        Vector3 res = default;
        cxrs_p17_as_beh_quat_forward(&q, &res);
        return res;
    }

    internal static float P17AsBehClamp(float v, float lo, float hi) => cxrs_p17_as_beh_clamp(v, lo, hi);
    internal static int P17AsBehRound(float v) => cxrs_p17_as_beh_round(v);
    internal static float P17AsBehYawOf(Vector3 v) => cxrs_p17_as_beh_yaw_of(&v);

    internal static Vector3 P17AsBehCross(Vector3 a, Vector3 b)
    {
        Vector3 res = default;
        cxrs_p17_as_beh_cross(&a, &b, &res);
        return res;
    }

    internal static float P17AsBehZoom(float dist, float zoomVel, float dt)
        => cxrs_p17_as_beh_zoom(dist, zoomVel, dt);

    internal static float P17AsBehStep(float dt) => cxrs_p17_as_beh_step(dt);
    internal static float P17AsBehLag(float rate, float dt) => cxrs_p17_as_beh_lag(rate, dt);

    internal static Vector3 P17AsBehFocusStep(Vector3 focus, Vector3 target, Vector3 offset, float a)
    {
        Vector3 res = default;
        cxrs_p17_as_beh_focus_step(&focus, &target, &offset, a, &res);
        return res;
    }

    internal static Vector3 P17AsBehRig(Vector3 focus, float dist, RustP17QuatWxyz q)
    {
        Vector3 res = default;
        cxrs_p17_as_beh_rig(&focus, dist, &q, &res);
        return res;
    }

    internal static Vector3 P17AsBehGuiScaled(Vector3 p, float scale)
    {
        Vector3 res = default;
        cxrs_p17_as_beh_gui_scaled(&p, scale, &res);
        return res;
    }

    internal static int P17AsBehViewportSpan(float lo, float hi) => cxrs_p17_as_beh_viewport_span(lo, hi);

    internal static RustP17NavBasisResult P17AsBehNavBasis(float yawDeg)
    {
        RustP17NavBasisResult res = default;
        cxrs_p17_as_beh_nav_basis(yawDeg, &res);
        return res;
    }

    // ---- Footstep dust simulation (cx_core::alloy::sims::foot_dust) ----

    [DllImport("cxrs")]
    private static extern nint cxrs_foot_dust_new();

    [DllImport("cxrs")]
    private static extern void cxrs_foot_dust_free(nint ptr);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_foot_dust_clear(nint ptr);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern void cxrs_foot_dust_emit(nint ptr, float x, float y, float z, float hx, float hy,
                                                   byte surfaceKind, float intensity, float scale, float wetness);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_foot_dust_step(nint ptr, float dt, float windX, float windY);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_foot_dust_count(nint ptr);

    [DllImport("cxrs"), SuppressGCTransition]
    private static extern uint cxrs_foot_dust_pack(nint ptr, void* outPtr, uint cap);

    internal static nint FootDustNew() => cxrs_foot_dust_new();
    internal static void FootDustFree(nint ptr) => cxrs_foot_dust_free(ptr);
    internal static void FootDustClear(nint ptr) => cxrs_foot_dust_clear(ptr);
    internal static void FootDustEmit(nint ptr, Vector3 pos, Vector2 heading, byte surfaceKind,
                                      float intensity, float scale, float wetness)
        => cxrs_foot_dust_emit(ptr, pos.X, pos.Y, pos.Z, heading.X, heading.Y, surfaceKind, intensity, scale, wetness);
    internal static int FootDustStep(nint ptr, float dt, Vector2 wind)
        => (int)cxrs_foot_dust_step(ptr, dt, wind.X, wind.Y);
    internal static int FootDustCount(nint ptr) => (int)cxrs_foot_dust_count(ptr);
    internal static int FootDustPack<T>(nint ptr, Span<T> dst) where T : unmanaged
    {
        if (ptr == 0 || dst.IsEmpty) return 0;
        fixed (T* p = dst) return (int)cxrs_foot_dust_pack(ptr, p, (uint)dst.Length);
    }
}
