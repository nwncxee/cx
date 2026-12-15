using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustPartRangeClamped
{
    public int First, Count;
    public byte Bad;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustDbListMovePlan
{
    public int From, To;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustContentLaneAddr
{
    public nuint MaskEntry, MaskWord, LaneEntry;
    public uint MaskBit;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustContentSnapLayout
{
    public nuint RowCount, PoolEntries, TotalBytes;
    public byte Ok;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustPartUnderResult
{
    public byte Under, Deep;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHitCellFit
{
    public int Lx0, Ly0, Lx1, Ly1;
    public byte InWindow, Fits;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHitSyncPlan
{
    public int Start;
    public byte ResetCursors;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCamClipRect
{
    public int X, Y, W, H;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHoistFogSelect
{
    public int Path;
    public byte On;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneLightOwnerSlot
{
    public byte Kind;
    private byte _p0, _p1, _p2;
    public int Index;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustVec3F32
{
    public float X, Y, Z;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustVec4F32
{
    public float X, Y, Z, W;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustAabbF32
{
    public float MinX, MinY, MinZ, MaxX, MaxY, MaxZ;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHitSlabOut
{
    public byte Hit;
    private byte _p0, _p1, _p2;
    public float T0, T1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHitBoxFaceOut
{
    public int Code;
    public float Tx, Ty, Tz, Nx, Ny, Nz;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHitPointOut
{
    public byte Hit;
    private byte _p0, _p1, _p2;
    public float Hx, Hy, Hz;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCamRectF32
{
    public float X, Y, W, H;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCamDepthRangeF32
{
    public float Near, Far;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustCamPickSegOut
{
    public byte Valid;
    private byte _p0, _p1, _p2;
    public float Fx, Fy, Fz, Tx, Ty, Tz;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustKeyholeCorridorOut
{
    public byte Valid;
    private byte _p0, _p1, _p2;
    public float MinX, MaxX, MinY, MaxY, MaxZ;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustFlickerPulseOut
{
    public byte IsPulse;
    private byte _p0, _p1, _p2;
    public float Lo, Hi;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustFlickerEvalOut
{
    public byte Flickered;
    private byte _p0, _p1, _p2;
    public float Radius, Multiplier, Keep, Phase, Wave;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustGuiServerLanesOut
{
    public float AmbX, AmbY, AmbZ, AmbW, ColX, ColY, ColZ, ColW;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustSceneLightAttenOut
{
    public byte Admit;
    private byte _p0, _p1, _p2;
    public float Atten;
}

public static unsafe partial class RustHost
{
    // ---- 1. HitTestRustService (`cxrs_p18_db_scene_hit_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p18_db_scene_hit_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_period_tick();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_scene_hit_frames();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_db_scene_hit_reset_period();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_db_scene_hit_set_min_door_alpha(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern void cxrs_p18_db_scene_hit_set_walk_mesh_default(byte v);

    internal static bool P18DbSceneHitInit(HookService hooks)
        => cxrs_p18_db_scene_hit_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool P18DbSceneHitIsArmed() => cxrs_p18_db_scene_hit_is_armed() != 0;

    internal static bool P18DbSceneHitPeriodTick() => cxrs_p18_db_scene_hit_period_tick() != 0;

    internal static int P18DbSceneHitFrames() => cxrs_p18_db_scene_hit_frames();

    internal static void P18DbSceneHitResetPeriod() => cxrs_p18_db_scene_hit_reset_period();

    internal static void P18DbSceneHitSetMinDoorAlpha(float v) => cxrs_p18_db_scene_hit_set_min_door_alpha(v);

    internal static void P18DbSceneHitSetWalkMeshDefault(bool v)
        => cxrs_p18_db_scene_hit_set_walk_mesh_default(v ? (byte)1 : (byte)0);

    // ---- 2. HitTest / HitBounds / HitFeed / HitProbe ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_probe_bucket(byte hasInfo, byte boxOnly, int mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_ignore_bit_test(ulong* bitsPtr, nuint bitsLen, int objIdx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_scene_hit_layer_origin(int minW, int maxW, int dim);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_sync_plan(
        int curTakes, long curRemark, long curComposes,
        int stTakes, long stRemark, long stComposes,
        int staticUpTo, int worldUpTo, int guiUpTo,
        byte all, byte wantObjects, byte world,
        RustHitSyncPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p18_db_scene_hit_surface_bit(int surface);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern int cxrs_p18_db_scene_hit_next_pool_cap(int cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_clip_slab(
        float o, float d, float lo, float hi, float t0, float t1, RustHitSlabOut* outSlab);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_box_hit(
        float fx, float fy, float fz, float tx, float ty, float tz,
        float minx, float miny, float minz, float maxx, float maxy, float maxz, float eps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_box_face(
        float fx, float fy, float fz, float tx, float ty, float tz,
        float minx, float miny, float minz, float maxx, float maxy, float maxz,
        RustHitBoxFaceOut* outFace);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_sphere_hit(
        float fx, float fy, float fz, float tx, float ty, float tz,
        float cx, float cy, float cz, float radius);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_poly_hit(
        float ax, float ay, float az, float bx, float by, float bz, float cx, float cy, float cz,
        float fx, float fy, float fz, float tx, float ty, float tz, float eps, RustHitPointOut* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_poly_hit_plane(
        float ax, float ay, float az, float bx, float by, float bz, float cx, float cy, float cz,
        float nx, float ny, float nz, float d,
        float fx, float fy, float fz, float tx, float ty, float tz, float eps, RustHitPointOut* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_ground_zero(
        float fx, float fy, float fz, float tx, float ty, float tz,
        byte ground, byte walkmesh, RustHitPointOut* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_is_floor_probe(
        byte objects, byte walkmesh, float fx, float fy, float fz, float tx, float ty, float tz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_text_quad_bounds(
        float maxWidth, float maxHeight, float hitMargin, RustAabbF32* outBox);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hit_test_text_quad_local(
        float ax, float ay, float az, float bx, float by, float bz,
        float loX, float loY, float hiX, float hiY, float eps, RustHitPointOut* outHit);

    internal static byte P18DbSceneHitProbeBucket(bool hasInfo, byte boxOnly, int mode)
        => cxrs_p18_db_scene_hit_probe_bucket(hasInfo ? (byte)1 : (byte)0, boxOnly, mode);

    internal static bool P18DbSceneHitIgnoreBitTest(ulong[] bits, int objIdx)
    {
        fixed (ulong* p = bits)
            return cxrs_p18_db_scene_hit_ignore_bit_test(p, (nuint)bits.Length, objIdx) != 0;
    }

    internal static int P18DbSceneHitLayerOrigin(int minW, int maxW, int dim)
        => cxrs_p18_db_scene_hit_layer_origin(minW, maxW, dim);

    internal static RustHitSyncPlan P18DbSceneHitSyncPlan(
        int curTakes, long curRemark, long curComposes,
        int stTakes, long stRemark, long stComposes,
        int staticUpTo, int worldUpTo, int guiUpTo,
        bool all, bool wantObjects, bool world)
    {
        RustHitSyncPlan r = default;
        cxrs_p18_db_scene_hit_sync_plan(
            curTakes, curRemark, curComposes, stTakes, stRemark, stComposes,
            staticUpTo, worldUpTo, guiUpTo,
            all ? (byte)1 : (byte)0, wantObjects ? (byte)1 : (byte)0, world ? (byte)1 : (byte)0, &r);
        return r;
    }

    internal static ulong P18DbSceneHitSurfaceBit(int surface) => cxrs_p18_db_scene_hit_surface_bit(surface);

    internal static int P18DbSceneHitNextPoolCap(int cur) => cxrs_p18_db_scene_hit_next_pool_cap(cur);

    internal static bool P18DbSceneHitClipSlab(float o, float d, float lo, float hi, ref float t0, ref float t1)
    {
        RustHitSlabOut s = default;
        if (cxrs_p18_db_scene_hit_clip_slab(o, d, lo, hi, t0, t1, &s) == 0 || s.Hit == 0)
            return false;
        t0 = s.T0; t1 = s.T1;
        return true;
    }

    internal static bool P18DbSceneHitBoxHit(Vector3 from, Vector3 to, Vector3 min, Vector3 max, float eps)
        => cxrs_p18_db_scene_hit_box_hit(from.X, from.Y, from.Z, to.X, to.Y, to.Z,
                                         min.X, min.Y, min.Z, max.X, max.Y, max.Z, eps) != 0;

    internal static int P18DbSceneHitBoxFace(Vector3 from, ref Vector3 to, Vector3 min, Vector3 max, out Vector3 normal)
    {
        RustHitBoxFaceOut f = default;
        if (cxrs_p18_db_scene_hit_box_face(from.X, from.Y, from.Z, to.X, to.Y, to.Z,
                                           min.X, min.Y, min.Z, max.X, max.Y, max.Z, &f) == 0 || f.Code == 0)
        {
            normal = default;
            return 0;
        }
        if (f.Code > 0) to = new Vector3(f.Tx, f.Ty, f.Tz);
        normal = new Vector3(f.Nx, f.Ny, f.Nz);
        return f.Code;
    }

    internal static bool P18DbSceneHitSphereHit(Vector3 from, Vector3 to, Vector3 c, float radius)
        => cxrs_p18_db_scene_hit_sphere_hit(from.X, from.Y, from.Z, to.X, to.Y, to.Z, c.X, c.Y, c.Z, radius) != 0;

    internal static bool P18DbSceneHitPolyHit(Vector3 a, Vector3 b, Vector3 c, Vector3 from, ref Vector3 to, float eps)
    {
        RustHitPointOut h = default;
        if (cxrs_p18_db_scene_hit_poly_hit(a.X, a.Y, a.Z, b.X, b.Y, b.Z, c.X, c.Y, c.Z,
                                           from.X, from.Y, from.Z, to.X, to.Y, to.Z, eps, &h) == 0 || h.Hit == 0)
            return false;
        to = new Vector3(h.Hx, h.Hy, h.Hz);
        return true;
    }

    internal static bool P18DbSceneHitPolyHitPlane(Vector3 a, Vector3 b, Vector3 c, Vector3 n, float d,
                                                   Vector3 from, ref Vector3 to, float eps)
    {
        RustHitPointOut h = default;
        if (cxrs_p18_db_scene_hit_poly_hit_plane(a.X, a.Y, a.Z, b.X, b.Y, b.Z, c.X, c.Y, c.Z,
                                                 n.X, n.Y, n.Z, d,
                                                 from.X, from.Y, from.Z, to.X, to.Y, to.Z, eps, &h) == 0 || h.Hit == 0)
            return false;
        to = new Vector3(h.Hx, h.Hy, h.Hz);
        return true;
    }

    internal static bool P18DbSceneHitGroundZero(Vector3 from, ref Vector3 to, bool ground, bool walkmesh)
    {
        RustHitPointOut h = default;
        if (cxrs_p18_db_scene_hit_ground_zero(from.X, from.Y, from.Z, to.X, to.Y, to.Z,
                                              ground ? (byte)1 : (byte)0, walkmesh ? (byte)1 : (byte)0, &h) == 0 || h.Hit == 0)
            return false;
        to = new Vector3(h.Hx, h.Hy, h.Hz);
        return true;
    }

    internal static bool P18DbSceneHitIsFloorProbe(bool objects, bool walkmesh, Vector3 from, Vector3 to)
        => cxrs_p18_db_scene_hit_is_floor_probe(objects ? (byte)1 : (byte)0, walkmesh ? (byte)1 : (byte)0,
                                                from.X, from.Y, from.Z, to.X, to.Y, to.Z) != 0;

    internal static bool P18DbSceneHitTextQuadBounds(float maxWidth, float maxHeight, float hitMargin,
                                                     out Vector3 lo, out Vector3 hi)
    {
        RustAabbF32 b = default;
        if (cxrs_p18_db_scene_hit_text_quad_bounds(maxWidth, maxHeight, hitMargin, &b) == 0 || b.Valid == 0)
        {
            lo = default; hi = default;
            return false;
        }
        lo = new Vector3(b.MinX, b.MinY, b.MinZ);
        hi = new Vector3(b.MaxX, b.MaxY, b.MaxZ);
        return true;
    }

    internal static bool P18DbSceneHitTestTextQuadLocal(Vector3 a, Vector3 b, Vector3 lo, Vector3 hi,
                                                        float eps, out Vector3 hitLocal)
    {
        RustHitPointOut h = default;
        if (cxrs_p18_db_scene_hit_test_text_quad_local(a.X, a.Y, a.Z, b.X, b.Y, b.Z,
                                                       lo.X, lo.Y, hi.X, hi.Y, eps, &h) == 0 || h.Hit == 0)
        {
            hitLocal = default;
            return false;
        }
        hitLocal = new Vector3(h.Hx, h.Hy, h.Hz);
        return true;
    }

    // ---- 3. SceneDb / Pieces / DbFeed / SceneFeed / ContentTable / ContentRows ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_clamp_part_range(int first, int count, int maxParts, RustPartRangeClamped* outRange);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_dblist_remove_in_bounds(int at, int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_dblist_move_plan(int at, int to, int count, RustDbListMovePlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern nuint cxrs_p18_db_scene_unique_name_prefix_len(nuint baseLen, nuint suffixLen, nuint maxLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern uint cxrs_p18_db_scene_feed_pass_mask(uint dirty, byte isStatic);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_content_lane_addr(int lane, uint cpN, uint cpAt, uint cpLanes, nuint poolLen, RustContentLaneAddr* outAddr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_content_short_pressure(int used, int limit, int poolTop, int maxPool, int share);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_content_param_fits(byte kind, byte isInt, int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_light_atten(float dx, float dy, float dz, float range, RustSceneLightAttenOut* outAtten);

    internal static RustPartRangeClamped P18DbSceneClampPartRange(int first, int count, int maxParts)
    {
        RustPartRangeClamped r = default;
        cxrs_p18_db_scene_clamp_part_range(first, count, maxParts, &r);
        return r;
    }

    internal static bool P18DbSceneDbListRemoveInBounds(int at, int count)
        => cxrs_p18_db_scene_dblist_remove_in_bounds(at, count) != 0;

    internal static RustDbListMovePlan P18DbSceneDbListMovePlan(int at, int to, int count)
    {
        RustDbListMovePlan p = default;
        cxrs_p18_db_scene_dblist_move_plan(at, to, count, &p);
        return p;
    }

    internal static int P18DbSceneUniqueNamePrefixLen(int baseLen, int suffixLen, int maxLen)
        => baseLen <= 0 || maxLen <= 0 ? 0 : (int)cxrs_p18_db_scene_unique_name_prefix_len((nuint)baseLen, (nuint)Math.Max(0, suffixLen), (nuint)maxLen);

    internal static uint P18DbSceneFeedPassMask(uint dirty, bool isStatic)
        => cxrs_p18_db_scene_feed_pass_mask(dirty, isStatic ? (byte)1 : (byte)0);

    internal static RustContentLaneAddr P18DbSceneContentLaneAddr(int lane, uint cpN, uint cpAt, uint cpLanes, int poolLen)
    {
        RustContentLaneAddr a = default;
        if (poolLen > 0) cxrs_p18_db_scene_content_lane_addr(lane, cpN, cpAt, cpLanes, (nuint)poolLen, &a);
        return a;
    }

    internal static bool P18DbSceneContentShortPressure(int used, int limit, int poolTop, int maxPool, int share)
        => cxrs_p18_db_scene_content_short_pressure(used, limit, poolTop, maxPool, share) != 0;

    internal static bool P18DbSceneContentParamFits(byte kind, bool isInt, int count)
        => cxrs_p18_db_scene_content_param_fits(kind, isInt ? (byte)1 : (byte)0, count) != 0;

    internal static bool P18DbSceneLightAtten(float dx, float dy, float dz, float range, out float atten)
    {
        RustSceneLightAttenOut o = default;
        if (cxrs_p18_db_scene_light_atten(dx, dy, dz, range, &o) == 0 || o.Admit == 0)
        {
            atten = 0f;
            return false;
        }
        atten = o.Atten;
        return true;
    }

    // ---- 4. PartTree & DbXform ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_part_merge_can_add(int headVerts, int addVerts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_part_lod_hidden(byte tree, byte shown);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_xform_rot_of(Matrix4x4* m, RustVec4F32* outQuat);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_scene_xform_bound_radius(
        float minx, float miny, float minz, float maxx, float maxy, float maxz, float fallbackRadius);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_xform_round_bbox(float vx, float vy, float vz, float grid, RustVec3F32* outV);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_xform_snap_changed(
        float cpx, float cpy, float cpz, float cqx, float cqy, float cqz, float cqw,
        float npx, float npy, float npz, float nqx, float nqy, float nqz, float nqw,
        float posEpsSq, float rotDotMin);

    internal static bool P18DbScenePartMergeCanAdd(int headVerts, int addVerts)
        => cxrs_p18_db_scene_part_merge_can_add(headVerts, addVerts) != 0;

    internal static bool P18DbScenePartLodHidden(byte tree, byte shown)
        => cxrs_p18_db_scene_part_lod_hidden(tree, shown) != 0;

    internal static Quaternion P18DbSceneXformRotOf(in Matrix4x4 m)
    {
        Matrix4x4 copy = m;
        RustVec4F32 q = default;
        if (cxrs_p18_db_scene_xform_rot_of(&copy, &q) == 0) return Quaternion.Identity;
        return new Quaternion(q.X, q.Y, q.Z, q.W);
    }

    internal static float P18DbSceneXformBoundRadius(Vector3 bmin, Vector3 bmax, float fallbackRadius)
        => cxrs_p18_db_scene_xform_bound_radius(bmin.X, bmin.Y, bmin.Z, bmax.X, bmax.Y, bmax.Z, fallbackRadius);

    internal static Vector3 P18DbSceneXformRoundBBox(Vector3 v, float grid)
    {
        RustVec3F32 r = default;
        cxrs_p18_db_scene_xform_round_bbox(v.X, v.Y, v.Z, grid, &r);
        return new Vector3(r.X, r.Y, r.Z);
    }

    internal static bool P18DbSceneXformSnapChanged(in Vector3 curP, in Quaternion curQ,
                                                    in Vector3 newP, in Quaternion newQ,
                                                    float posEpsSq, float rotDotMin)
        => cxrs_p18_db_scene_xform_snap_changed(
            curP.X, curP.Y, curP.Z, curQ.X, curQ.Y, curQ.Z, curQ.W,
            newP.X, newP.Y, newP.Z, newQ.X, newQ.Y, newQ.Z, newQ.W,
            posEpsSq, rotDotMin) != 0;

    // ---- 5. DbCamera / DbKeyhole / DbInputs.Flicker / DbGui / RenderSnapshot / FrameHoist ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_scene_cam_sanitize_extent(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_cam_rect(
        byte hasOwn, float cx, float cy, float cw, float ch,
        float vpX, float vpY, float vpW, float vpH, float guiScale, RustCamRectF32* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_cam_clip_to_screen(
        int x, int y, int w, int h, int screenW, int screenH, RustCamClipRect* outRect);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_cam_depth_range(
        byte fovyIsZero, byte* namePtr, nuint nameLen, RustCamDepthRangeF32* outRange);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_scene_cam_pick_far(float camFar, float renderFar);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_cam_map_to_screen(
        float wx, float wy, float wz,
        float cpx, float cpy, float cpz,
        float crx, float cry, float crz, float crw,
        float fovDeg, float rx, float ry, float rw, float rh,
        byte normalized, RustVec3F32* outPt);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_cam_mouse_dir(
        int px, int py, float rx, float ry, float rw, float rh, float fovDeg,
        float crx, float cry, float crz, float crw, RustVec3F32* outDir);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_cam_pick_ortho(
        int px, int py, float rx, float ry, float rw, float rh, float grow,
        byte hasGuiModel, float upScale, float pickX, float pickY,
        float cpx, float cpy, float cpz, float near, float farOrtho, RustCamPickSegOut* outSeg);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_scene_keyhole_pitch_deg(
        float ex, float ey, float ez, float px, float py, float pz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_keyhole_corridor(
        float ex, float ey, float ez, float tx, float ty, float tz,
        float fovDeg, float cut, RustKeyholeCorridorOut* outCorridor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_flicker_is_pulse(
        float* valuesPtr, nuint valuesLen, nuint nKeys, int columns, byte bezier, RustFlickerPulseOut* outPulse);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_scene_flicker_wave(float t, float phase, float depth);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_gui_prefix_eq(byte* hayPtr, nuint hayLen, byte* pfxPtr, nuint pfxLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_gui_sync_textures(byte loadScreen, byte inModule, byte loadPanel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_gui_alpha_is_coverage(byte litScene, byte plt, byte envMapped);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_gui_server_lanes(
        float ax, float ay, float az, float cx, float cy, float cz,
        float tx, float ty, float tz, float tw, float alpha, RustGuiServerLanesOut* outLanes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hoist_select_fog(
        byte haveArea, byte haveAreaScene, byte sceneValid, byte hasShell,
        byte colFogOn, byte shellFogOn, RustHoistFogSelect* outFog);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern byte cxrs_p18_db_scene_hoist_fog_moved(float now, float said, float step);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern float cxrs_p18_db_scene_snap_reach_far(float curFar, float candidateFar);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl), SuppressGCTransition]
    private static extern ulong cxrs_p18_db_scene_inputs_quantise_mix(ulong h, float v);

    internal static float P18DbSceneCamSanitizeExtent(float v) => cxrs_p18_db_scene_cam_sanitize_extent(v);

    internal static RustCamRectF32 P18DbSceneCamRect(
        bool hasOwn, float cx, float cy, float cw, float ch,
        float vpX, float vpY, float vpW, float vpH, float guiScale)
    {
        RustCamRectF32 r = default;
        cxrs_p18_db_scene_cam_rect(hasOwn ? (byte)1 : (byte)0, cx, cy, cw, ch, vpX, vpY, vpW, vpH, guiScale, &r);
        return r;
    }

    internal static RustCamClipRect P18DbSceneCamClipToScreen(int x, int y, int w, int h, int screenW, int screenH)
    {
        RustCamClipRect r = default;
        cxrs_p18_db_scene_cam_clip_to_screen(x, y, w, h, screenW, screenH, &r);
        return r;
    }

    internal static void P18DbSceneCamDepthRange(bool fovyIsZero, string name, out float near, out float far)
    {
        Span<byte> buf = stackalloc byte[64];
        int len = Math.Min(name.Length, buf.Length);
        for (int i = 0; i < len; i++) buf[i] = (byte)name[i];
        RustCamDepthRangeF32 r = default;
        fixed (byte* bp = buf)
            cxrs_p18_db_scene_cam_depth_range(fovyIsZero ? (byte)1 : (byte)0, bp, (nuint)len, &r);
        near = r.Near; far = r.Far;
    }

    internal static float P18DbSceneCamPickFar(float camFar, float renderFar)
        => cxrs_p18_db_scene_cam_pick_far(camFar, renderFar);

    internal static Vector3 P18DbSceneCamMapToScreen(
        Vector3 world, Vector3 camPos, Quaternion camRot, float fovDeg,
        float rx, float ry, float rw, float rh, bool normalized)
    {
        RustVec3F32 r = default;
        cxrs_p18_db_scene_cam_map_to_screen(
            world.X, world.Y, world.Z, camPos.X, camPos.Y, camPos.Z,
            camRot.X, camRot.Y, camRot.Z, camRot.W, fovDeg, rx, ry, rw, rh,
            normalized ? (byte)1 : (byte)0, &r);
        return new Vector3(r.X, r.Y, r.Z);
    }

    internal static Vector3 P18DbSceneCamMouseDir(
        int px, int py, float rx, float ry, float rw, float rh, float fovDeg, Quaternion camRot)
    {
        RustVec3F32 r = default;
        cxrs_p18_db_scene_cam_mouse_dir(px, py, rx, ry, rw, rh, fovDeg,
                                        camRot.X, camRot.Y, camRot.Z, camRot.W, &r);
        return new Vector3(r.X, r.Y, r.Z);
    }

    internal static bool P18DbSceneCamPickOrtho(
        int px, int py, float rx, float ry, float rw, float rh, float grow,
        bool hasGuiModel, float upScale, float pickX, float pickY,
        Vector3 camPos, float near, float farOrtho, out Vector3 from, out Vector3 to)
    {
        RustCamPickSegOut r = default;
        if (cxrs_p18_db_scene_cam_pick_ortho(
                px, py, rx, ry, rw, rh, grow,
                hasGuiModel ? (byte)1 : (byte)0, upScale, pickX, pickY,
                camPos.X, camPos.Y, camPos.Z, near, farOrtho, &r) == 0 || r.Valid == 0)
        {
            from = default; to = default;
            return false;
        }
        from = new Vector3(r.Fx, r.Fy, r.Fz);
        to = new Vector3(r.Tx, r.Ty, r.Tz);
        return true;
    }

    internal static float P18DbSceneKeyholePitchDeg(Vector3 eye, Vector3 player)
        => cxrs_p18_db_scene_keyhole_pitch_deg(eye.X, eye.Y, eye.Z, player.X, player.Y, player.Z);

    internal static bool P18DbSceneKeyholeCorridor(Vector3 eye, Vector3 target, float fovDeg, float cut,
                                                   out float minX, out float maxX, out float minY, out float maxY, out float maxZ)
    {
        RustKeyholeCorridorOut r = default;
        if (cxrs_p18_db_scene_keyhole_corridor(eye.X, eye.Y, eye.Z, target.X, target.Y, target.Z, fovDeg, cut, &r) == 0
            || r.Valid == 0)
        {
            minX = maxX = minY = maxY = maxZ = 0f;
            return false;
        }
        minX = r.MinX; maxX = r.MaxX; minY = r.MinY; maxY = r.MaxY; maxZ = r.MaxZ;
        return true;
    }

    internal static bool P18DbSceneFlickerIsPulse(ReadOnlySpan<float> values, int nKeys, int columns, bool bezier,
                                                  out float lo, out float hi)
    {
        if (nKeys < 3) { lo = float.MaxValue; hi = 0f; return false; }
        RustFlickerPulseOut r = default;
        fixed (float* vp = values)
            if (cxrs_p18_db_scene_flicker_is_pulse(vp, (nuint)values.Length, (nuint)nKeys, columns,
                                                   bezier ? (byte)1 : (byte)0, &r) == 0 || r.IsPulse == 0)
            {
                lo = float.MaxValue; hi = 0f;
                return false;
            }
        lo = r.Lo; hi = r.Hi;
        return true;
    }

    internal static float P18DbSceneFlickerWave(float t, float phase, float depth)
        => cxrs_p18_db_scene_flicker_wave(t, phase, depth);

    internal static bool P18DbSceneGuiPrefixEq(byte* hayPtr, int hayLen, ReadOnlySpan<byte> want)
    {
        if (hayPtr == null || hayLen < want.Length) return false;
        fixed (byte* wp = want)
            return cxrs_p18_db_scene_gui_prefix_eq(hayPtr, (nuint)hayLen, wp, (nuint)want.Length) != 0;
    }

    internal static bool P18DbSceneGuiSyncTextures(bool loadScreen, bool inModule, bool loadPanel)
        => cxrs_p18_db_scene_gui_sync_textures(loadScreen ? (byte)1 : (byte)0,
                                               inModule ? (byte)1 : (byte)0,
                                               loadPanel ? (byte)1 : (byte)0) != 0;

    internal static bool P18DbSceneGuiAlphaIsCoverage(bool litScene, bool plt, bool envMapped)
        => cxrs_p18_db_scene_gui_alpha_is_coverage(litScene ? (byte)1 : (byte)0,
                                                   plt ? (byte)1 : (byte)0,
                                                   envMapped ? (byte)1 : (byte)0) != 0;

    internal static void P18DbSceneGuiServerLanes(Vector3 amb, Vector3 col, Vector4 tint, float alpha,
                                                  out Vector4 outAmb, out Vector4 outCol)
    {
        RustGuiServerLanesOut r = default;
        cxrs_p18_db_scene_gui_server_lanes(amb.X, amb.Y, amb.Z, col.X, col.Y, col.Z,
                                           tint.X, tint.Y, tint.Z, tint.W, alpha, &r);
        outAmb = new Vector4(r.AmbX, r.AmbY, r.AmbZ, r.AmbW);
        outCol = new Vector4(r.ColX, r.ColY, r.ColZ, r.ColW);
    }

    internal static RustHoistFogSelect P18DbSceneHoistSelectFog(
        bool haveArea, bool haveAreaScene, bool sceneValid, bool hasShell, bool colFogOn, bool shellFogOn)
    {
        RustHoistFogSelect r = default;
        cxrs_p18_db_scene_hoist_select_fog(
            haveArea ? (byte)1 : (byte)0, haveAreaScene ? (byte)1 : (byte)0,
            sceneValid ? (byte)1 : (byte)0, hasShell ? (byte)1 : (byte)0,
            colFogOn ? (byte)1 : (byte)0, shellFogOn ? (byte)1 : (byte)0, &r);
        return r;
    }

    internal static bool P18DbSceneHoistFogMoved(float now, float said, float step)
        => cxrs_p18_db_scene_hoist_fog_moved(now, said, step) != 0;

    internal static float P18DbSceneSnapReachFar(float curFar, float candidateFar)
        => cxrs_p18_db_scene_snap_reach_far(curFar, candidateFar);

    internal static ulong P18DbSceneInputsQuantiseMix(ulong h, float v)
        => cxrs_p18_db_scene_inputs_quantise_mix(h, v);
}
