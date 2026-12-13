using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct RustTriggerHit
{
    public byte Hit;
    private byte _p0, _p1, _p2;
    public float T, Hx, Hy, Hz;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustEditSelectState
{
    public int Anchor;
    public byte Dragging;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustEditSelectionRange
{
    public byte HasSel;
    private byte _p0, _p1, _p2;
    public int Lo, Hi;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustEditLineCol
{
    public int Line, Col;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustEditWordSpan
{
    public int Start, End;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTileOrientCosSin
{
    public int Cos, Sin;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTileGridCoord
{
    public int Gx, Gy;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTilePosF32
{
    public float X, Y;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHlodChunkCoord
{
    public int Cx, Cy;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHlodTagDecoded
{
    public byte Mode, Valid;
    private byte _p0, _p1;
    public int Cx, Cy;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHlodSettleState
{
    public int LastStaticGen, StableFrames, BuiltForGen;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustHlodSettleAction
{
    public byte ShouldBuild, ShouldClear;
    private byte _p0, _p1;
    public int NextStableFrames;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustLightSlotDecoded
{
    public byte IsStatic, IsAmbient;
    private byte _p0, _p1;
    public int Slot, SetIndex;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustLightAdjusted
{
    public float AdjRadius, R, G, B;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTextScrollPlan
{
    public int TopLine, VisibleLines;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTextDeletePlan
{
    public int Start, Count;
    public byte DeleteWholeLine;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTextCaretWalkResult
{
    public int Line, Col;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTextPermVerdict
{
    public byte Valid, Moved;
    private byte _p0, _p1;
}

[StructLayout(LayoutKind.Sequential)]
internal struct RustTextQuadBounds
{
    public nuint Verts;
    public byte Ok;
    private byte _p0, _p1, _p2, _p3, _p4, _p5, _p6;
}

public static unsafe partial class RustHost
{
    // ---- 1. DbTriggers (`cxrs_p17_db_trigger_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_trigger_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_trigger_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_trigger_tri_vert_count(int rawVerts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_trigger_surface_admits(ulong surfaceMask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_db_trigger_sanitize_height(float height);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p17_db_trigger_next_synthetic_id();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_trigger_upsert(nuint ptr, int rawVerts, byte highlight);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_trigger_remove(nuint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_trigger_set_highlight(nuint ptr, byte enabled);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_db_trigger_clear();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_db_trigger_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p17_db_trigger_version();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_trigger_segment_tri(
        float ax, float ay, float az,
        float bx, float by, float bz,
        float v0x, float v0y, float v0z,
        float v1x, float v1y, float v1z,
        float v2x, float v2y, float v2z,
        float eps, RustTriggerHit* outHit);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_trigger_segment_mesh(
        float ax, float ay, float az,
        float bx, float by, float bz,
        float* vertsPtr, nuint vertsLen,
        float eps, RustTriggerHit* outHit);

    internal static bool P17DbTriggerSegmentTri(
        Vector3 a, Vector3 b, Vector3 v0, Vector3 v1, Vector3 v2, float eps, out Vector3 hit)
    {
        RustTriggerHit res = default;
        if (cxrs_p17_db_trigger_segment_tri(
                a.X, a.Y, a.Z, b.X, b.Y, b.Z,
                v0.X, v0.Y, v0.Z, v1.X, v1.Y, v1.Z, v2.X, v2.Y, v2.Z,
                eps, &res) == 0 || res.Hit == 0)
        {
            hit = default;
            return false;
        }
        hit = new Vector3(res.Hx, res.Hy, res.Hz);
        return true;
    }

    internal static bool P17DbTriggerInit(HookService hooks)
        => cxrs_p17_db_trigger_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool P17DbTriggerIsArmed() => cxrs_p17_db_trigger_is_armed() != 0;

    internal static int P17DbTriggerTriVertCount(int rawVerts) => cxrs_p17_db_trigger_tri_vert_count(rawVerts);

    internal static bool P17DbTriggerSurfaceAdmits(ulong surfaceMask)
        => cxrs_p17_db_trigger_surface_admits(surfaceMask) != 0;

    internal static float P17DbTriggerSanitizeHeight(float height)
        => cxrs_p17_db_trigger_sanitize_height(height);

    internal static nint P17DbTriggerNextSyntheticId()
        => unchecked((nint)cxrs_p17_db_trigger_next_synthetic_id());

    internal static bool P17DbTriggerUpsert(nint ptr, int rawVerts, bool highlight)
        => cxrs_p17_db_trigger_upsert(unchecked((nuint)ptr), rawVerts, highlight ? (byte)1 : (byte)0) != 0;

    internal static bool P17DbTriggerRemove(nint ptr)
        => cxrs_p17_db_trigger_remove(unchecked((nuint)ptr)) != 0;

    internal static bool P17DbTriggerSetHighlight(nint ptr, bool enabled)
        => cxrs_p17_db_trigger_set_highlight(unchecked((nuint)ptr), enabled ? (byte)1 : (byte)0) != 0;

    internal static void P17DbTriggerClear() => cxrs_p17_db_trigger_clear();

    internal static int P17DbTriggerCount() => unchecked((int)cxrs_p17_db_trigger_count());

    internal static ulong P17DbTriggerVersion() => cxrs_p17_db_trigger_version();

    internal static bool P17DbTriggerSegmentMesh(Vector3 a, Vector3 b, ReadOnlySpan<Vector3> verts, float eps, out Vector3 hit)
    {
        hit = default;
        if (verts.Length < 3) return false;
        RustTriggerHit res = default;
        fixed (Vector3* vp = verts)
        {
            if (cxrs_p17_db_trigger_segment_mesh(
                    a.X, a.Y, a.Z, b.X, b.Y, b.Z,
                    (float*)vp, (nuint)verts.Length * 3u, eps, &res) == 0 || res.Hit == 0)
                return false;
        }
        hit = new Vector3(res.Hx, res.Hy, res.Hz);
        return true;
    }

    // ---- 2. EditSelect (`cxrs_p17_db_edit_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_edit_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_edit_is_armed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_edit_enabled();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_db_edit_set_enabled(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_db_edit_on_focus(nuint editPtr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_db_edit_focused();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_edit_backspace_key(byte isWindows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_edit_clear_collapsed_anchor(int anchor, int caret, int total);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_edit_selection_range(int anchor, int caret, int total, RustEditSelectionRange* outRange);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_edit_total_bytes(int* lensPtr, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_edit_caret_at(int* lensPtr, nuint count, int caretLine, int caretCol);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_edit_locate(int* lensPtr, nuint count, byte lastEndsNewline, int pos, RustEditLineCol* outLc);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_edit_word_left(byte* ptr, nuint len, int p);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_edit_word_right(byte* ptr, nuint len, int p);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_edit_word_at(byte* ptr, nuint len, int p, RustEditWordSpan* outSpan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_edit_next_buf_cap(int cur, int need);

    internal static bool P17DbEditInit(HookService hooks)
        => cxrs_p17_db_edit_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    internal static bool P17DbEditIsArmed() => cxrs_p17_db_edit_is_armed() != 0;

    internal static bool P17DbEditEnabled() => cxrs_p17_db_edit_enabled() != 0;

    internal static void P17DbEditSetEnabled(bool v) => cxrs_p17_db_edit_set_enabled(v ? (byte)1 : (byte)0);

    internal static void P17DbEditOnFocus(nint editPtr) => cxrs_p17_db_edit_on_focus(unchecked((nuint)editPtr));

    internal static nint P17DbEditFocused() => unchecked((nint)cxrs_p17_db_edit_focused());

    internal static int P17DbEditBackspaceKey(bool isWindows) => cxrs_p17_db_edit_backspace_key(isWindows ? (byte)1 : (byte)0);

    internal static int P17DbEditClearCollapsedAnchor(int anchor, int caret, int total)
        => cxrs_p17_db_edit_clear_collapsed_anchor(anchor, caret, total);

    internal static bool P17DbEditSelectionRange(int anchor, int caret, int total, out int lo, out int hi)
    {
        RustEditSelectionRange r = default;
        if (cxrs_p17_db_edit_selection_range(anchor, caret, total, &r) == 0 || r.HasSel == 0)
        {
            lo = 0; hi = 0;
            return false;
        }
        lo = r.Lo; hi = r.Hi;
        return true;
    }

    internal static int P17DbEditTotalBytes(ReadOnlySpan<int> lineLens)
    {
        fixed (int* p = lineLens)
            return cxrs_p17_db_edit_total_bytes(p, (nuint)lineLens.Length);
    }

    internal static int P17DbEditCaretAt(ReadOnlySpan<int> lineLens, int caretLine, int caretCol)
    {
        fixed (int* p = lineLens)
            return cxrs_p17_db_edit_caret_at(p, (nuint)lineLens.Length, caretLine, caretCol);
    }

    internal static (int Line, int Col) P17DbEditLocate(ReadOnlySpan<int> lineLens, bool lastEndsNewline, int pos)
    {
        RustEditLineCol r = default;
        fixed (int* p = lineLens)
            cxrs_p17_db_edit_locate(p, (nuint)lineLens.Length, lastEndsNewline ? (byte)1 : (byte)0, pos, &r);
        return (r.Line, r.Col);
    }

    internal static int P17DbEditWordLeft(ReadOnlySpan<byte> s, int p)
    {
        fixed (byte* bp = s)
            return cxrs_p17_db_edit_word_left(bp, (nuint)s.Length, p);
    }

    internal static int P17DbEditWordRight(ReadOnlySpan<byte> s, int p)
    {
        fixed (byte* bp = s)
            return cxrs_p17_db_edit_word_right(bp, (nuint)s.Length, p);
    }

    internal static (int Start, int End) P17DbEditWordAt(ReadOnlySpan<byte> s, int p)
    {
        RustEditWordSpan r = default;
        fixed (byte* bp = s)
            cxrs_p17_db_edit_word_at(bp, (nuint)s.Length, p, &r);
        return (r.Start, r.End);
    }

    internal static int P17DbEditNextBufCap(int cur, int need) => cxrs_p17_db_edit_next_buf_cap(cur, need);

    // ---- 3. DoorFade (`cxrs_p17_db_door_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_db_door_cache_reset(ulong sceneEpoch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_door_cache_track(nuint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_door_cache_untrack(nuint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_door_cache_lookup(nuint obj);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_db_door_cache_active_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_db_door_clamp(float alpha, float floor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_db_door_step(float alpha, float dt, byte opaque, float floor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_door_box_enter_face(
        float ax, float ay, float az,
        float bx, float by, float bz,
        float minx, float miny, float minz,
        float maxx, float maxy, float maxz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_door_opaque(
        float ax, float ay, float az,
        float bx, float by, float bz,
        float minx, float miny, float minz,
        float maxx, float maxy, float maxz,
        float nx, float ny, float nz,
        byte hasNorm);

    internal static void P17DbDoorCacheReset(ulong sceneEpoch) => cxrs_p17_db_door_cache_reset(sceneEpoch);

    internal static int P17DbDoorCacheTrack(int obj)
        => obj < 0 ? -1 : cxrs_p17_db_door_cache_track((nuint)obj);

    internal static bool P17DbDoorCacheUntrack(int obj)
        => obj >= 0 && cxrs_p17_db_door_cache_untrack((nuint)obj) != 0;

    internal static int P17DbDoorCacheLookup(int obj)
        => obj < 0 ? -1 : cxrs_p17_db_door_cache_lookup((nuint)obj);

    internal static int P17DbDoorCacheActiveCount() => unchecked((int)cxrs_p17_db_door_cache_active_count());

    internal static float P17DbDoorClamp(float alpha, float floor) => cxrs_p17_db_door_clamp(alpha, floor);

    internal static float P17DbDoorStep(float alpha, float dt, bool opaque, float floor)
        => cxrs_p17_db_door_step(alpha, dt, opaque ? (byte)1 : (byte)0, floor);

    internal static int P17DbDoorBoxEnterFace(Vector3 a, Vector3 b, Vector3 min, Vector3 max)
        => cxrs_p17_db_door_box_enter_face(a.X, a.Y, a.Z, b.X, b.Y, b.Z, min.X, min.Y, min.Z, max.X, max.Y, max.Z);

    internal static bool P17DbDoorOpaque(Vector3 a, Vector3 b, Vector3 min, Vector3 max, Vector3 norm, bool hasNorm)
        => cxrs_p17_db_door_opaque(
            a.X, a.Y, a.Z, b.X, b.Y, b.Z,
            min.X, min.Y, min.Z, max.X, max.Y, max.Z,
            norm.X, norm.Y, norm.Z, hasNorm ? (byte)1 : (byte)0) != 0;

    // ---- 4. TileBuild, TileBuild.Stitch & TileHlod (`cxrs_p17_db_tile_*`, `stitch_*`, `hlod_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_tile_orient_norm(int orient);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_tile_orient_cos_sin(int orient, RustTileOrientCosSin* outCs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_tile_ring_for_area(int gridW, int gridH, byte borderEnabled, int areaBorderRing);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_tile_past_ring(int gx, int gy, int gridW, int gridH, int ring);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_tile_cell_pos(int gx, int gy, RustTilePosF32* outPos);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_tile_cell_from_pos(float wx, float wy, RustTileGridCoord* outCoord);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_stitch_neighbor_coord(int gx, int gy, int dx, int dy, RustTileGridCoord* outCoord);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_stitch_validate_tri(uint i0, uint i1, uint i2, nuint vertCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_stitch_on_perimeter(float lx, float ly, float eps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p17_db_stitch_cell_key_3d(float x, float y, float z, float invEps);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p17_db_stitch_cell_key_3d_i64(int ix, int iy, int iz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_hlod_chunk_key_pack(int cx, int cy);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_hlod_chunk_key_unpack(int key, RustHlodChunkCoord* outCoord);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_db_hlod_tag_encode_bits(int cx, int cy, byte mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_hlod_tag_decode_bits(uint bits, RustHlodTagDecoded* outDec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_hlod_accept_bucket(int memberCount, int totalTris);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_hlod_bucket_can_add(int curVerts, int addVerts, int curTris, int addTris);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_hlod_next_cap(int cur, int need);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_hlod_settle_step(RustHlodSettleState* st, int staticGen, byte enabled, RustHlodSettleAction* outAct);

    internal static int P17DbTileOrientNorm(int orient) => cxrs_p17_db_tile_orient_norm(orient);

    internal static (int Cos, int Sin) P17DbTileOrientCosSin(int orient)
    {
        RustTileOrientCosSin cs = default;
        cxrs_p17_db_tile_orient_cos_sin(orient, &cs);
        return (cs.Cos, cs.Sin);
    }

    internal static int P17DbTileRingForArea(int gridW, int gridH, bool borderEnabled, int areaBorderRing)
        => cxrs_p17_db_tile_ring_for_area(gridW, gridH, borderEnabled ? (byte)1 : (byte)0, areaBorderRing);

    internal static bool P17DbTilePastRing(int gx, int gy, int gridW, int gridH, int ring)
        => cxrs_p17_db_tile_past_ring(gx, gy, gridW, gridH, ring) != 0;

    internal static Vector2 P17DbTileCellPos(int gx, int gy)
    {
        RustTilePosF32 p = default;
        cxrs_p17_db_tile_cell_pos(gx, gy, &p);
        return new Vector2(p.X, p.Y);
    }

    internal static bool P17DbTileCellFromPos(float wx, float wy, out int gx, out int gy)
    {
        RustTileGridCoord c = default;
        if (cxrs_p17_db_tile_cell_from_pos(wx, wy, &c) == 0 || c.Valid == 0)
        {
            gx = 0; gy = 0;
            return false;
        }
        gx = c.Gx; gy = c.Gy;
        return true;
    }

    internal static bool P17DbStitchNeighborCoord(int gx, int gy, int dx, int dy, out int nx, out int ny)
    {
        RustTileGridCoord c = default;
        if (cxrs_p17_db_stitch_neighbor_coord(gx, gy, dx, dy, &c) == 0 || c.Valid == 0)
        {
            nx = 0; ny = 0;
            return false;
        }
        nx = c.Gx; ny = c.Gy;
        return true;
    }

    internal static bool P17DbStitchValidateTri(uint i0, uint i1, uint i2, int vertCount)
        => vertCount > 0 && cxrs_p17_db_stitch_validate_tri(i0, i1, i2, (nuint)vertCount) != 0;

    internal static bool P17DbStitchOnPerimeter(float lx, float ly, float eps)
        => cxrs_p17_db_stitch_on_perimeter(lx, ly, eps) != 0;

    internal static long P17DbStitchCellKey3D(float x, float y, float z, float invEps)
        => cxrs_p17_db_stitch_cell_key_3d(x, y, z, invEps);

    internal static long P17DbStitchCellKey3DI64(int ix, int iy, int iz)
        => cxrs_p17_db_stitch_cell_key_3d_i64(ix, iy, iz);

    internal static int P17DbHlodChunkKeyPack(int cx, int cy) => cxrs_p17_db_hlod_chunk_key_pack(cx, cy);

    internal static bool P17DbHlodChunkKeyUnpack(int key, out int cx, out int cy)
    {
        RustHlodChunkCoord c = default;
        if (cxrs_p17_db_hlod_chunk_key_unpack(key, &c) == 0)
        {
            cx = 0; cy = 0;
            return false;
        }
        cx = c.Cx; cy = c.Cy;
        return true;
    }

    internal static uint P17DbHlodTagEncodeBits(int cx, int cy, byte mode)
        => cxrs_p17_db_hlod_tag_encode_bits(cx, cy, mode);

    internal static bool P17DbHlodTagDecodeBits(uint bits, out byte mode, out int cx, out int cy)
    {
        RustHlodTagDecoded d = default;
        if (cxrs_p17_db_hlod_tag_decode_bits(bits, &d) == 0 || d.Valid == 0)
        {
            mode = 0; cx = 0; cy = 0;
            return false;
        }
        mode = d.Mode; cx = d.Cx; cy = d.Cy;
        return true;
    }

    internal static bool P17DbHlodAcceptBucket(int memberCount, int totalTris)
        => cxrs_p17_db_hlod_accept_bucket(memberCount, totalTris) != 0;

    internal static bool P17DbHlodBucketCanAdd(int curVerts, int addVerts, int curTris, int addTris)
        => cxrs_p17_db_hlod_bucket_can_add(curVerts, addVerts, curTris, addTris) != 0;

    internal static int P17DbHlodNextCap(int cur, int need) => cxrs_p17_db_hlod_next_cap(cur, need);

    internal static RustHlodSettleAction P17DbHlodSettleStep(ref RustHlodSettleState st, int staticGen, bool enabled)
    {
        RustHlodSettleAction act = default;
        fixed (RustHlodSettleState* sp = &st)
            cxrs_p17_db_hlod_settle_step(sp, staticGen, enabled ? (byte)1 : (byte)0, &act);
        return act;
    }

    // ---- 5. DbLights (`cxrs_p17_db_light_*`) ----

    internal const byte LightAdmitReject = 0;
    internal const byte LightAdmitLocal = 1;
    internal const byte LightAdmitDir = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_light_pack_slot_word(int slot, byte isStatic, byte isAmbient, int setIndex);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_light_is_static_word(int w);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_light_decode_slot_word(int w, RustLightSlotDecoded* outDec);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_light_static_source_eligible(byte isTile, byte dynamic, byte ambientOnly, byte lensFlare, byte shadowCaster);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_light_resync_due(int sinceResync);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p17_db_light_fnv1a_mix(ulong h, ulong v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_light_classify_admit(byte enabled, float range, float inten, float r, float g, float b, float dirRange);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_light_subtracts(float r, float g, float b);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_db_light_area_term_clamp(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_light_adjust(
        float range, float inten, float radiusMult, float overbrightScale,
        float r, float g, float b, RustLightAdjusted* outAdj);

    internal static int P17DbLightPackSlotWord(int slot, bool isStatic, bool isAmbient, int setIndex)
        => cxrs_p17_db_light_pack_slot_word(slot, isStatic ? (byte)1 : (byte)0, isAmbient ? (byte)1 : (byte)0, setIndex);

    internal static bool P17DbLightIsStaticWord(int w) => cxrs_p17_db_light_is_static_word(w) != 0;

    internal static RustLightSlotDecoded P17DbLightDecodeSlotWord(int w)
    {
        RustLightSlotDecoded d = default;
        cxrs_p17_db_light_decode_slot_word(w, &d);
        return d;
    }

    internal static bool P17DbLightStaticSourceEligible(bool isTile, bool dynamic, bool ambientOnly, bool lensFlare, bool shadowCaster)
        => cxrs_p17_db_light_static_source_eligible(
            isTile ? (byte)1 : (byte)0,
            dynamic ? (byte)1 : (byte)0,
            ambientOnly ? (byte)1 : (byte)0,
            lensFlare ? (byte)1 : (byte)0,
            shadowCaster ? (byte)1 : (byte)0) != 0;

    internal static bool P17DbLightResyncDue(int sinceResync) => cxrs_p17_db_light_resync_due(sinceResync) != 0;

    internal static ulong P17DbLightFnv1aMix(ulong h, ulong v) => cxrs_p17_db_light_fnv1a_mix(h, v);

    internal static byte P17DbLightClassifyAdmit(bool enabled, float range, float inten, Vector3 rgb, float dirRange)
        => cxrs_p17_db_light_classify_admit(enabled ? (byte)1 : (byte)0, range, inten, rgb.X, rgb.Y, rgb.Z, dirRange);

    internal static bool P17DbLightSubtracts(Vector3 rgb) => cxrs_p17_db_light_subtracts(rgb.X, rgb.Y, rgb.Z) != 0;

    internal static float P17DbLightAreaTermClamp(float v) => cxrs_p17_db_light_area_term_clamp(v);

    internal static void P17DbLightAdjust(float range, float inten, float radiusMult, float overbrightScale, ref Vector3 rgb, out float adjR)
    {
        RustLightAdjusted a = default;
        cxrs_p17_db_light_adjust(range, inten, radiusMult, overbrightScale, rgb.X, rgb.Y, rgb.Z, &a);
        rgb = new Vector3(a.R, a.G, a.B);
        adjR = a.AdjRadius;
    }

    // ---- 6. TextObjects & TextSlots (`cxrs_p17_db_text_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_db_text_pool_alloc();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_pool_valid(uint handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_pool_free(uint handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_text_max_lines_norm(int maxLines);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_quad_vert_count(nuint glyphCount, RustTextQuadBounds* outBounds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_text_indexed_color_len(int index);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_db_text_item_array_cap(int n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_validate_permutation(
        nint* sentinelsPtr, nuint sentinelsLen,
        byte* scratchPtr, nuint scratchLen,
        RustTextPermVerdict* outVerdict);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_index_in_bounds(int at, int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_delete_line_scroll_fixup(
        int at, int newLineCount, int curTop, int curVisible, RustTextScrollPlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_delete_at_caret_clamp(
        int lineLen, int col, int count, RustTextDeletePlan* outPlan);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_caret_column_walk(
        int* lineLensPtr, byte* endsNlPtr, nuint lineCount,
        int startLine, int column, int maxLines, RustTextCaretWalkResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_db_text_gui_to_pixel_valid(float v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_db_text_align_to_pixel(float v, float guiToPixel);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_db_text_caret_alpha(uint milliseconds);

    internal static uint P17DbTextPoolAlloc() => cxrs_p17_db_text_pool_alloc();

    internal static bool P17DbTextPoolValid(uint handle) => cxrs_p17_db_text_pool_valid(handle) != 0;

    internal static bool P17DbTextPoolFree(uint handle) => cxrs_p17_db_text_pool_free(handle) != 0;

    internal static int P17DbTextMaxLinesNorm(int maxLines) => cxrs_p17_db_text_max_lines_norm(maxLines);

    internal static bool P17DbTextQuadVertCount(int glyphCount, out int verts)
    {
        verts = 0;
        if (glyphCount < 0) return false;
        RustTextQuadBounds b = default;
        if (cxrs_p17_db_text_quad_vert_count((nuint)glyphCount, &b) == 0 || b.Ok == 0 || b.Verts > int.MaxValue)
            return false;
        verts = (int)b.Verts;
        return true;
    }

    internal static int P17DbTextIndexedColorLen(int index) => cxrs_p17_db_text_indexed_color_len(index);

    internal static int P17DbTextItemArrayCap(int n) => cxrs_p17_db_text_item_array_cap(n);

    internal static RustTextPermVerdict P17DbTextValidatePermutation(ReadOnlySpan<nint> sentinels, Span<byte> scratch)
    {
        RustTextPermVerdict v = default;
        fixed (nint* sp = sentinels)
        fixed (byte* sc = scratch)
            cxrs_p17_db_text_validate_permutation(sp, (nuint)sentinels.Length, sc, (nuint)scratch.Length, &v);
        return v;
    }

    internal static RustTextPermVerdict P17DbTextValidatePermutationPtr(nint sentinelsPtr, int len)
    {
        RustTextPermVerdict v = default;
        if (len <= 0 || sentinelsPtr == 0) return v;
        if (len <= 256)
        {
            Span<byte> sc = stackalloc byte[len];
            fixed (byte* sp = sc)
                cxrs_p17_db_text_validate_permutation((nint*)sentinelsPtr, (nuint)len, sp, (nuint)len, &v);
            return v;
        }
        byte[] heap = new byte[len];
        fixed (byte* sp = heap)
            cxrs_p17_db_text_validate_permutation((nint*)sentinelsPtr, (nuint)len, sp, (nuint)len, &v);
        return v;
    }

    internal static bool P17DbTextIndexInBounds(int at, int count) => cxrs_p17_db_text_index_in_bounds(at, count) != 0;

    internal static RustTextScrollPlan P17DbTextDeleteLineScrollFixup(int at, int newLineCount, int curTop, int curVisible)
    {
        RustTextScrollPlan p = default;
        cxrs_p17_db_text_delete_line_scroll_fixup(at, newLineCount, curTop, curVisible, &p);
        return p;
    }

    internal static RustTextDeletePlan P17DbTextDeleteAtCaretClamp(int lineLen, int col, int count)
    {
        RustTextDeletePlan p = default;
        cxrs_p17_db_text_delete_at_caret_clamp(lineLen, col, count, &p);
        return p;
    }

    internal static RustTextCaretWalkResult P17DbTextCaretColumnWalk(
        ReadOnlySpan<int> lineLens, ReadOnlySpan<byte> endsNl, int startLine, int column, int maxLines)
    {
        RustTextCaretWalkResult r = default;
        int n = Math.Min(lineLens.Length, endsNl.Length);
        fixed (int* lp = lineLens)
        fixed (byte* np = endsNl)
            cxrs_p17_db_text_caret_column_walk(lp, np, (nuint)n, startLine, column, maxLines, &r);
        return r;
    }

    internal static bool P17DbTextGuiToPixelValid(float v) => cxrs_p17_db_text_gui_to_pixel_valid(v) != 0;

    internal static float P17DbTextAlignToPixel(float v, float guiToPixel) => cxrs_p17_db_text_align_to_pixel(v, guiToPixel);

    internal static float P17DbTextCaretAlpha(uint milliseconds) => cxrs_p17_db_text_caret_alpha(milliseconds);
}
