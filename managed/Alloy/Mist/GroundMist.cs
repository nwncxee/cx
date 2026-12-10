using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;

namespace CX.Alloy;

/// <summary>Ground mist: a depth of mist per metre column over the walkmesh around the player, and the floor heights
/// the air's dust lies on; <see cref="Pack"/> hands both to the dust stage. Area fog lays an even floor of mist and each
/// mist emitter a disc.</summary>
internal static partial class GroundMist
{
    /// <summary>The field's lifetime owner: replaced whole at an area edge.</summary>
    private static GroundMistState _s = new();

    /// <summary>The columns along each side of the field, one metre each, and the half-metre grid side.</summary>
    internal const int Side = 256;
    private const int FineSide = Side * 2;

    /// <summary>Cardinal link bitmasks for <see cref="GroundMistState.Link"/>.</summary>
    private const byte LinkNegX = 1, LinkPosX = 2, LinkNegY = 4, LinkPosY = 8, AllLinks = LinkNegX | LinkPosX | LinkNegY | LinkPosY;

    /// <summary>The field recentres on the feet in steps of this many metres, so the floors are laid again rarely.</summary>
    private const int Snap = 16;

    /// <summary>Headroom over the player's feet used to resolve overlapping multi-level columns (such as a bridge
    /// deck above a road); non-overlapping higher ground falls back to its lowest face above headroom.</summary>
    private const float Headroom = 2f;

    /// <summary>The feet climb or drop this far before the floors are laid again, for a deck over a road.</summary>
    private const float Relay = 1f;

    /// <summary>Metres of mist one metre of the area's fog amount lays, and the deepest floor area fog lays.</summary>
    private const float DepthPerAmount = 1f / 3f, MaxArea = 2f;

    /// <summary>The depth a mist emitter's disc fills to.</summary>
    internal const float SourceDepth = 1f;

    /// <summary>The limits on an emitter disc's radius.</summary>
    private const float MinReach = 2f, MaxReach = 10f;

    /// <summary>Seconds a column takes to rise toward what lays it, and to settle once nothing does.</summary>
    private const float RiseTau = 4f, SettleTau = 20f;

    /// <summary>Below this depth a column holds no mist.</summary>
    private const float Trace = 1e-4f;

    /// <summary>How fast mist evens out over flat ground: the share of a depth difference one metre of depth sends a second.</summary>
    private const float FlowRate = 0.5f;

    /// <summary>How much harder a drop in the floor drives mist than the same difference in its depth: it runs off
    /// slopes and creeps on the flat, so a pool keeps its place while a hillside drains.</summary>
    private const float SlopeGain = 30f;

    /// <summary>The most of a height difference one flow step moves across one edge; past a quarter the step rings.</summary>
    private const float MaxShare = 0.24f;

    /// <summary>The highest floor step mist crosses between neighbouring columns: a deck's edge is a drop, not a slope.</summary>
    private const float MaxStep = 1f;

    /// <summary>How many emitters one frame may feed; overflow emitters return false from <see cref="TrySource"/>
    /// so their vanilla sprites draw instead of disappearing. Sized for dense multi-emitter fog placeables
    /// (e.g. <c>silm_fog_50_*</c> carries 25 emitter nodes per placeable).</summary>
    internal const int MaxSources = 512;

    /// <summary>Take in one tile part's walkmesh, as the area seats it: its faces in model space under
    /// <paramref name="world"/>, each with its surfacemat.2da row. The floors of every column come from these.</summary>
    internal static void TakeWalk(MeshDef walk, Matrix4x4 world)
    {
        GroundMistState s = _s;
        foreach (FaceDef f in walk.Faces)
        {
            if (TileBuild.Solid(f.Surface)) continue;
            if ((uint)f.V0 >= (uint)walk.Positions.Length || (uint)f.V1 >= (uint)walk.Positions.Length
                || (uint)f.V2 >= (uint)walk.Positions.Length) continue;
            Vector3 a = Vector3.Transform(walk.Positions[f.V0], world);
            Vector3 b = Vector3.Transform(walk.Positions[f.V1], world);
            Vector3 c = Vector3.Transform(walk.Positions[f.V2], world);
            if (TryBakeFace(a, b, c, TileBuild.Water(f.Surface), checkSlope: true, out MistFace face))
                s.Tri.Add(face);
        }
        s.Stale = true;
    }

    /// <summary>The least share of a water face's normal that points up: steeper faces are a fall or a bank, not the
    /// surface the mist lies on.</summary>
    private const float Level = 0.9f;

    /// <summary>The steepest a water face is taken to climb squared, metres a metre, matching <see cref="Level"/>:
    /// a waterfall or chasm drop-off tagged as water or deep water is a wall, not a floor the mist lies on.</summary>
    private const float WaterMaxSlopeSq = (1f - Level * Level) / (Level * Level);

    /// <summary>Take in one tile part's water surface under <paramref name="world"/>: its near-level faces, which lift
    /// the floor of each column whose own floor lies below them, so mist lies on a pool rather than its bed.</summary>
    internal static void TakeWater(MeshDef mesh, Matrix4x4 world)
    {
        GroundMistState s = _s;
        uint[] ix = mesh.Indices;
        int n = mesh.Positions.Length;
        for (int i = 0; i + 2 < ix.Length; i += 3)
        {
            if (ix[i] >= (uint)n || ix[i + 1] >= (uint)n || ix[i + 2] >= (uint)n) continue;
            Vector3 a = Vector3.Transform(mesh.Positions[ix[i]], world), b = Vector3.Transform(mesh.Positions[ix[i + 1]], world);
            Vector3 c = Vector3.Transform(mesh.Positions[ix[i + 2]], world);
            Vector3 up = Vector3.Cross(b - a, c - a);
            float len = up.Length();
            if (len < 1e-8f || MathF.Abs(up.Z) < Level * len) continue;
            if (TryBakeFace(a, b, c, wet: true, checkSlope: false, out MistFace face))
                s.Pool.Add(face);
        }
        s.Stale = true;
    }

    /// <summary>Precompute inverse area determinant, slope and XY bounds for a triangle, rejecting degenerate or
    /// overly steep faces once at intake.</summary>
    private static bool TryBakeFace(Vector3 a, Vector3 b, Vector3 c, bool wet, bool checkSlope, out MistFace face)
    {
        float det = (b.X - a.X) * (c.Y - a.Y) - (c.X - a.X) * (b.Y - a.Y);
        if (MathF.Abs(det) < 1e-8f) { face = default; return false; }
        float inv = 1f / det;
        Vector2 slope = Vector2.Zero;
        if (checkSlope && !TrySlope(a, b, c, inv, wet, out slope)) { face = default; return false; }
        face = new MistFace(a, b, c, inv, slope,
            MathF.Min(a.X, MathF.Min(b.X, c.X)), MathF.Max(a.X, MathF.Max(b.X, c.X)),
            MathF.Min(a.Y, MathF.Min(b.Y, c.Y)), MathF.Max(a.Y, MathF.Max(b.Y, c.Y)), wet);
        return true;
    }

    /// <summary>The minimum |Z| share of a visual triangle's normal to count as floor/slope rather than a sheer wall,
    /// the vertical tolerance between a column's walkmesh floor and its backing visual mesh (metres), and the minimum
    /// vertical separation between overlapping walkmesh faces that creates a headroom-dependent multi-level split.</summary>
    private const float VisMinUp = 0.35f, VisTol = 1f, OverlapSep = 0.1f;

    /// <summary>Maximum world-space span (metres) of a single visual triangle accepted into the backing grid,
    /// guarding against malformed/unbounded sky meshes.</summary>
    private const int VisMaxTriSpan = 4096;

    /// <summary>Take in one tile or static part's rendered visual mesh under <paramref name="world"/>, rasterizing its
    /// floor-facing triangles once into the world-space backing grid so <see cref="PruneFloating"/> does O(1) column
    /// lookups instead of re-transforming every visual mesh on each follow.</summary>
    internal static void TakeVisual(MeshDef mesh, Matrix4x4 world)
    {
        Vector3[] pos = mesh.Positions;
        if (pos.Length == 0 || (mesh.Indices.Length < 3 && mesh.Faces.Length == 0)) return;
        GroundMistState s = _s;
        if (s.VisScratch.Length < pos.Length) s.VisScratch = new Vector3[Math.Max(pos.Length, s.VisScratch.Length * 2)];
        Vector3[] wpos = s.VisScratch;
        for (int i = 0; i < pos.Length; i++)
            wpos[i] = Vector3.Transform(pos[i], world);

        uint[] ix = mesh.Indices;
        if (ix.Length >= 3)
        {
            for (int i = 0; i + 2 < ix.Length; i += 3)
            {
                uint i0 = ix[i], i1 = ix[i + 1], i2 = ix[i + 2];
                if (i0 >= (uint)pos.Length || i1 >= (uint)pos.Length || i2 >= (uint)pos.Length) continue;
                BakeVisualTri(s, wpos[i0], wpos[i1], wpos[i2]);
            }
        }
        else
        {
            foreach (FaceDef f in mesh.Faces)
            {
                if ((uint)f.V0 >= (uint)pos.Length || (uint)f.V1 >= (uint)pos.Length || (uint)f.V2 >= (uint)pos.Length) continue;
                BakeVisualTri(s, wpos[f.V0], wpos[f.V1], wpos[f.V2]);
            }
        }
        s.HasVis = true;
        s.Stale = true;
    }

    /// <summary>Centre the field on the player's feet, laying the floor each column takes from the walkmesh.</summary>
    internal static void Follow(Vector3 feet)
    {
        GroundMistState s = _s;
        s.Player = new Vector2(feet.X, feet.Y);
        int ox = CornerFor(feet.X), oy = CornerFor(feet.Y);
        float top = feet.Z + Headroom;
        bool zCrossed = MathF.Abs(feet.Z - s.FeetZ) >= Relay && (top < s.SplitBelow || top >= s.SplitAbove);
        if (s.Laid && !s.Stale && ox == s.Ox && oy == s.Oy && !zCrossed) return;
        int oldX = s.Ox, oldY = s.Oy;
        bool had = s.Laid;
        s.Ox = ox; s.Oy = oy; s.FeetZ = feet.Z; s.Laid = true; s.Stale = false;
        LayFloors(s);
        Array.Clear(s.Spare);
        float area = s.AreaLevel;
        bool uniform = area == 0f || area >= Trace, any = false, over = false;
        int dx = ox - oldX, dy = oy - oldY;
        int mx0 = Side, mx1 = -1, my0 = Side, my1 = -1;
        if (s.Fx0 <= s.Fx1)
        {
            for (int y = s.Fy0; y <= s.Fy1; y++)
            {
                int row = y * Side;
                int py = y + dy;
                bool pyOk = had && (uint)py < Side;
                int pRow = py * Side;
                for (int x = s.Fx0; x <= s.Fx1; x++)
                {
                    int c = row + x;
                    if (float.IsNaN(s.Floor[c])) continue;
                    int px = x + dx;
                    float val = pyOk && (uint)px < Side ? s.Depth[pRow + px] : area;
                    s.Spare[c] = val;
                    if (val != area) uniform = false;
                    if (val > 0f)
                    {
                        any = true;
                        if (val > area + Trace) over = true;
                        if (x < mx0) mx0 = x;
                        if (x > mx1) mx1 = x;
                        if (y < my0) my0 = y;
                        if (y > my1) my1 = y;
                    }
                }
            }
        }
        (s.Depth, s.Spare) = (s.Spare, s.Depth);
        (s.Mx0, s.Mx1, s.My0, s.My1) = (mx0, mx1, my0, my1);
        s.Any = any;
        s.Over = over;
        s.UniformDepth = uniform;
        s.Gen++;
        s.Lays++;
    }

    /// <summary>Each column's floor: the highest face over its centre at or below the feet plus the headroom (or, when
    /// none lies that low, the lowest face above it), whether that face is water and the slope it climbs at; then the
    /// active floor bounds, link graph, and edge distances.</summary>
    private static void LayFloors(GroundMistState s)
    {
        Array.Fill(s.Floor, float.NaN);
        Array.Clear(s.Wet);
        Array.Clear(s.Gx);
        Array.Clear(s.Gy);
        Lay(s);
        UpdateFloorTopology(s);
        LayEdges(s);
    }

    /// <summary>Compute the floored bounding box, cardinal link bitmask, flat-floor flag, and full-open flag.</summary>
    private static void UpdateFloorTopology(GroundMistState s)
    {
        Array.Clear(s.Link);
        int fx0 = Side, fx1 = -1, fy0 = Side, fy1 = -1, floored = 0;
        for (int y = 0; y < Side; y++)
        {
            int row = y * Side;
            for (int x = 0; x < Side; x++)
            {
                if (float.IsNaN(s.Floor[row + x])) continue;
                floored++;
                if (x < fx0) fx0 = x;
                if (x > fx1) fx1 = x;
                if (y < fy0) fy0 = y;
                if (y > fy1) fy1 = y;
            }
        }
        (s.Fx0, s.Fx1, s.Fy0, s.Fy1) = (fx0, fx1, fy0, fy1);
        s.FlooredCount = floored;
        if (fx0 > fx1) { s.FlatFloor = true; s.FullOpen = false; return; }

        bool flat = true;
        int edges = 0;
        for (int y = fy0; y <= fy1; y++)
        {
            int row = y * Side;
            for (int x = fx0; x <= fx1; x++)
            {
                int c = row + x;
                float fa = s.Floor[c];
                if (float.IsNaN(fa)) continue;
                if (x + 1 < Side)
                {
                    float fb = s.Floor[c + 1];
                    if (!float.IsNaN(fb) && MathF.Abs(fa + 0.5f * s.Gx[c] - (fb - 0.5f * s.Gx[c + 1])) <= MaxStep)
                    {
                        s.Link[c] |= LinkPosX;
                        s.Link[c + 1] |= LinkNegX;
                        edges++;
                        if (fa != fb) flat = false;
                    }
                }
                if (y + 1 < Side)
                {
                    float fb = s.Floor[c + Side];
                    if (!float.IsNaN(fb) && MathF.Abs(fa + 0.5f * s.Gy[c] - (fb - 0.5f * s.Gy[c + Side])) <= MaxStep)
                    {
                        s.Link[c] |= LinkPosY;
                        s.Link[c + Side] |= LinkNegY;
                        edges++;
                        if (fa != fb) flat = false;
                    }
                }
            }
        }
        s.FlatFloor = flat;
        s.FullOpen = floored == Side * Side && edges == 2 * Side * (Side - 1);
    }

    /// <summary>The steepest a column's floor is taken to climb, metres a metre: a face past it is a wall's foot, not ground.</summary>
    private const float MaxSlope = 4f;

    /// <summary>Lay each column's floor, preferring the highest face over its centre at or below the feet plus the
    /// headroom and falling back to the lowest face above when no lower floor exists, with that face's slope, and
    /// over each of its four quarters' centres; then fit its plane to its quarters.</summary>
    private static void Lay(GroundMistState s)
    {
        Array.Fill(s.Fine, float.NaN);
        s.SplitBelow = float.NegativeInfinity;
        s.SplitAbove = float.PositiveInfinity;
        float top = s.FeetZ + Headroom;
        float ox = s.Ox, oxMax = s.Ox + Side, oy = s.Oy, oyMax = s.Oy + Side;
        ReadOnlySpan<MistFace> tris = CollectionsMarshal.AsSpan(s.Tri);
        for (int i = 0; i < tris.Length; i++)
        {
            ref readonly MistFace f = ref tris[i];
            if (f.MaxX < ox || f.MinX > oxMax || f.MaxY < oy || f.MinY > oyMax) continue;
            Raster(s, in f, 1, top, false);
            Raster(s, in f, 2, top, false);
        }
        ReadOnlySpan<MistFace> pools = CollectionsMarshal.AsSpan(s.Pool);
        for (int i = 0; i < pools.Length; i++)
        {
            ref readonly MistFace f = ref pools[i];
            if (f.MaxX < ox || f.MinX > oxMax || f.MaxY < oy || f.MinY > oyMax) continue;
            Raster(s, in f, 1, top, true);
            Raster(s, in f, 2, top, true);
        }
        for (int c = 0; c < Side * Side; c++) Fit(s, c);
        PruneFloating(s);
        ExtendBorder(s);
    }

    /// <summary>Drop walkmesh columns that sit over visual emptiness (for example, tileset chasms whose AABB leaves
    /// walkable stone floating in mid-air above a deep visual pit). No-op when no visual meshes were supplied.</summary>
    private static void PruneFloating(GroundMistState s)
    {
        if (!s.HasVis) return;
        Array.Clear(s.Backed);
        Dictionary<long, VisChunk> chunks = s.VisChunks;
        if (chunks.Count > 0)
        {
            int ox = s.Ox, oy = s.Oy;
            long lastKey = long.MinValue;
            VisChunk? lastChunk = null;
            for (int y = 0; y < Side; y++)
            {
                int wy = oy + y, cy = wy >> 4, ly = (wy & 15) << 4, row = y * Side;
                for (int x = 0; x < Side; x++)
                {
                    int c = row + x;
                    float floor = s.Floor[c];
                    if (float.IsNaN(floor)) continue;
                    int wx = ox + x;
                    long key = VisChunkKey(wx >> 4, cy);
                    if (key != lastKey)
                    {
                        lastKey = key;
                        chunks.TryGetValue(key, out lastChunk);
                    }
                    if (lastChunk != null && lastChunk.IsBacked(ly | (wx & 15), floor, s.Wet[c]))
                        s.Backed[c] = true;
                }
            }
        }

        if (++s.Stamp == int.MaxValue) { Array.Clear(s.Mark); s.Stamp = 1; }
        int stamp = s.Stamp;
        for (int start = 0; start < Side * Side; start++)
        {
            if (float.IsNaN(s.Floor[start]) || s.Mark[start] == stamp) continue;
            int n = 0, head = 0, backed = 0;
            s.Mark[start] = stamp;
            s.Queue[n++] = start;
            while (head < n)
            {
                int cur = s.Queue[head++], x = cur % Side, y = cur / Side;
                if (s.Backed[cur]) backed++;
                for (int k = 0; k < 4; k++)
                {
                    int nx = x + (k == 0 ? -1 : k == 1 ? 1 : 0), ny = y + (k == 2 ? -1 : k == 3 ? 1 : 0);
                    if ((uint)nx >= Side || (uint)ny >= Side) continue;
                    int to = ny * Side + nx;
                    if (s.Mark[to] == stamp || float.IsNaN(s.Floor[to]) || !Linked(s, cur, to)) continue;
                    s.Mark[to] = stamp;
                    s.Queue[n++] = to;
                }
            }
            bool dropWhole = backed * 4 < n;
            for (int i = 0; i < n; i++)
            {
                int col = s.Queue[i];
                if (!dropWhole && s.Backed[col]) continue;
                ClearColumn(s, col);
            }
        }
    }

    private static long VisChunkKey(int cx, int cy) => ((long)cx << 32) | (uint)cy;

    /// <summary>Rasterize one world-space visual triangle into <see cref="GroundMistState.VisChunks"/> once at intake.</summary>
    private static void BakeVisualTri(GroundMistState s, Vector3 a, Vector3 b, Vector3 c)
    {
        float e1x = b.X - a.X, e1y = b.Y - a.Y, e1z = b.Z - a.Z;
        float e2x = c.X - a.X, e2y = c.Y - a.Y, e2z = c.Z - a.Z;
        float upX = e1y * e2z - e1z * e2y;
        float upY = e1z * e2x - e1x * e2z;
        float upZ = e1x * e2y - e1y * e2x;
        float lenSq = upX * upX + upY * upY + upZ * upZ;
        if (lenSq < 1e-16f || upZ * upZ < VisMinUp * VisMinUp * lenSq) return;
        float det = upZ;
        if (MathF.Abs(det) < 1e-8f) return;
        float inv = 1f / det;
        int wx0 = (int)MathF.Floor(MathF.Min(a.X, MathF.Min(b.X, c.X)));
        int wx1 = (int)MathF.Ceiling(MathF.Max(a.X, MathF.Max(b.X, c.X)));
        int wy0 = (int)MathF.Floor(MathF.Min(a.Y, MathF.Min(b.Y, c.Y)));
        int wy1 = (int)MathF.Ceiling(MathF.Max(a.Y, MathF.Max(b.Y, c.Y)));
        if (wx1 - wx0 > VisMaxTriSpan || wy1 - wy0 > VisMaxTriSpan) return;

        float px0 = wx0 + 0.5f - a.X;
        float duDx = e2y * inv, dvDx = -e1y * inv;
        Dictionary<long, VisChunk> chunks = s.VisChunks;
        long lastKey = long.MinValue;
        VisChunk? lastChunk = null;
        const float Edge = -1e-4f;
        for (int wy = wy0; wy <= wy1; wy++)
        {
            float py = wy + 0.5f - a.Y;
            float u0 = (px0 * e2y - e2x * py) * inv;
            float v0 = (e1x * py - px0 * e1y) * inv;
            int cy = wy >> 4, ly = (wy & 15) << 4;
            for (int wx = wx0; wx <= wx1; wx++)
            {
                int k = wx - wx0;
                float u = u0 + k * duDx, v = v0 + k * dvDx;
                if (u < Edge || v < Edge || u + v > 1f - Edge) continue;
                float z = a.Z + u * e1z + v * e2z;
                long key = VisChunkKey(wx >> 4, cy);
                if (key != lastKey)
                {
                    lastKey = key;
                    if (!chunks.TryGetValue(key, out lastChunk))
                    {
                        lastChunk = new VisChunk();
                        chunks[key] = lastChunk;
                    }
                }
                lastChunk!.Add(ly | (wx & 15), z);
            }
        }
    }

    /// <summary>Clear one pruned column and its four half-metre quarters back to unfloored.</summary>
    private static void ClearColumn(GroundMistState s, int c)
    {
        s.Floor[c] = float.NaN;
        s.Wet[c] = false;
        s.Gx[c] = 0f;
        s.Gy[c] = 0f;
        int fx = (c % Side) * 2, fy = (c / Side) * 2, fRow = fy * FineSide + fx;
        s.Fine[fRow] = float.NaN;
        s.Fine[fRow + 1] = float.NaN;
        s.Fine[fRow + FineSide] = float.NaN;
        s.Fine[fRow + FineSide + 1] = float.NaN;
    }

    /// <summary>Extend open perimeter floor columns straight outward into non-blank border tiles beyond the area grid,
    /// mirroring the engine's strip-replayed border terrain while leaving walled edges and blank border cells unfloored.</summary>
    private static void ExtendBorder(GroundMistState s)
    {
        int aw = s.AreaW, ah = s.AreaH;
        if (aw <= 0 || ah <= 0) return;
        const int tileM = (int)TileBuild.TileSize;
        int gw = aw / tileM, gh = ah / tileM;
        for (int y = 0; y < Side; y++)
            for (int x = 0; x < Side; x++)
            {
                int wx = s.Ox + x, wy = s.Oy + y;
                bool outX = wx < 0 || wx >= aw, outY = wy < 0 || wy >= ah;
                if (!outX && !outY) continue;
                int c = y * Side + x;
                if (!float.IsNaN(s.Floor[c])) continue;
                int bx = wx < 0 ? -1 : wx >= aw ? gw : wx / tileM;
                int by = wy < 0 ? -1 : wy >= ah ? gh : wy / tileM;
                if ((uint)(by + 1) < (uint)s.BlankRing.Length && (uint)(bx + 1) < 64u
                    && ((s.BlankRing[by + 1] >> (bx + 1)) & 1UL) != 0) continue;
                int cx = outX ? (wx < 0 ? 0 : aw - 1) : wx;
                int cy = outY ? (wy < 0 ? 0 : ah - 1) : wy;
                int lx = cx - s.Ox, ly = cy - s.Oy;
                if ((uint)lx >= Side || (uint)ly >= Side) continue;
                int src = ly * Side + lx;
                float sf = s.Floor[src];
                if (float.IsNaN(sf)) continue;
                int dx = wx < 0 ? -1 : wx >= aw ? 1 : 0;
                int dy = wy < 0 ? -1 : wy >= ah ? 1 : 0;
                float z = sf + 0.5f * (dx * s.Gx[src] + dy * s.Gy[src]);
                float gx = outX ? 0f : s.Gx[src], gy = outY ? 0f : s.Gy[src];
                s.Floor[c] = z;
                s.Gx[c] = gx;
                s.Gy[c] = gy;
                s.Wet[c] = s.Wet[src];
                int fx = x * 2, fy = y * 2, fRow = fy * FineSide + fx;
                s.Fine[fRow] = z - 0.25f * gx - 0.25f * gy;
                s.Fine[fRow + 1] = z + 0.25f * gx - 0.25f * gy;
                s.Fine[fRow + FineSide] = z - 0.25f * gx + 0.25f * gy;
                s.Fine[fRow + FineSide + 1] = z + 0.25f * gx + 0.25f * gy;
            }
    }

    /// <summary>Raise each column (<paramref name="per"/> 1) or half-metre cell (2) whose centre <paramref name="f"/> lies over
    /// to its height there, taking water and slope on columns. A <paramref name="surface"/> only lifts a floored column beneath it.</summary>
    private static void Raster(GroundMistState s, in MistFace f, int per, float top, bool surface)
    {
        Vector3 a = f.A, b = f.B, c = f.C;
        float inv = f.Inv;
        int side = Side * per;
        float cell = 1f / per;
        int x0 = Math.Max((int)MathF.Floor((f.MinX - s.Ox) * per), 0);
        int x1 = Math.Min((int)MathF.Ceiling((f.MaxX - s.Ox) * per), side - 1);
        int y0 = Math.Max((int)MathF.Floor((f.MinY - s.Oy) * per), 0);
        int y1 = Math.Min((int)MathF.Ceiling((f.MaxY - s.Oy) * per), side - 1);
        if (x0 > x1 || y0 > y1) return;
        float e1x = b.X - a.X, e1y = b.Y - a.Y, e2x = c.X - a.X, e2y = c.Y - a.Y;
        float dz1 = b.Z - a.Z, dz2 = c.Z - a.Z;
        float px0 = s.Ox + (x0 + 0.5f) * cell - a.X;
        float duDx = e2y * inv * cell, dvDx = -e1y * inv * cell;
        for (int y = y0; y <= y1; y++)
        {
            float py = s.Oy + (y + 0.5f) * cell - a.Y;
            float u0 = (px0 * e2y - e2x * py) * inv;
            float v0 = (e1x * py - px0 * e1y) * inv;
            int row = y * side;
            for (int x = x0; x <= x1; x++)
            {
                int k = x - x0;
                float u = u0 + k * duDx, v = v0 + k * dvDx;
                const float Edge = -1e-4f;
                if (u < Edge || v < Edge || u + v > 1f - Edge) continue;
                float z = a.Z + u * dz1 + v * dz2;
                int at = row + x;
                if (per == 2)
                {
                    float prevFine = s.Fine[at];
                    if (surface && float.IsNaN(prevFine)) continue;
                    if (!float.IsNaN(prevFine) && MathF.Abs(z - prevFine) > OverlapSep)
                    {
                        RecordSplit(s, prevFine, top);
                        RecordSplit(s, z, top);
                    }
                    Raise(ref s.Fine[at], z, top, surface);
                    continue;
                }
                float prevFloor = s.Floor[at];
                if (surface && float.IsNaN(prevFloor)) continue;
                if (!float.IsNaN(prevFloor) && MathF.Abs(z - prevFloor) > OverlapSep)
                {
                    RecordSplit(s, prevFloor, top);
                    RecordSplit(s, z, top);
                }
                if (!Raise(ref s.Floor[at], z, top, surface)) continue;
                s.Wet[at] = f.Wet;
                (s.Gx[at], s.Gy[at]) = (f.Slope.X, f.Slope.Y);
            }
        }
    }

    /// <summary>Tighten the multi-level headroom bracket around <paramref name="top"/> for an overlapping face height
    /// <paramref name="h"/> so <see cref="Follow"/> skips vertical rebuilds until <c>feet.Z + Headroom</c> crosses a
    /// real multi-level threshold.</summary>
    private static void RecordSplit(GroundMistState s, float h, float top)
    {
        if (h <= top) { if (h > s.SplitBelow) s.SplitBelow = h; }
        else { if (h < s.SplitAbove) s.SplitAbove = h; }
    }

    /// <summary>Fit column <paramref name="c"/>'s plane to the floors over its four quarters when all four are ground
    /// within <see cref="MaxStep"/> of its own: a flight of steps narrower than a column then climbs as the ramp it
    /// walks as. Otherwise clamp the single-face slope to twice the largest surviving quarter deviation (at most
    /// <see cref="MaxStep"/>) so a cliff-edge sliver cannot shoot above the plateau.</summary>
    private static void Fit(GroundMistState s, int c)
    {
        float f = s.Floor[c];
        if (float.IsNaN(f)) return;
        int x = (c % Side) * 2, y = (c / Side) * 2, fRow = y * FineSide + x;
        float q00 = s.Fine[fRow], q10 = s.Fine[fRow + 1], q01 = s.Fine[fRow + FineSide], q11 = s.Fine[fRow + FineSide + 1];
        if (!(MathF.Abs(q00 - f) <= MaxStep && MathF.Abs(q10 - f) <= MaxStep && MathF.Abs(q01 - f) <= MaxStep && MathF.Abs(q11 - f) <= MaxStep))
        {
            float maxDev = 0f;
            if (MathF.Abs(q00 - f) <= MaxStep) maxDev = MathF.Max(maxDev, MathF.Abs(q00 - f));
            if (MathF.Abs(q10 - f) <= MaxStep) maxDev = MathF.Max(maxDev, MathF.Abs(q10 - f));
            if (MathF.Abs(q01 - f) <= MaxStep) maxDev = MathF.Max(maxDev, MathF.Abs(q01 - f));
            if (MathF.Abs(q11 - f) <= MaxStep) maxDev = MathF.Max(maxDev, MathF.Abs(q11 - f));
            float rise = 0.5f * (MathF.Abs(s.Gx[c]) + MathF.Abs(s.Gy[c]));
            float cap = MathF.Min(2f * maxDev, MaxStep);
            if (rise > cap)
            {
                float k = cap > 0f ? cap / rise : 0f;
                (s.Gx[c], s.Gy[c]) = (s.Gx[c] * k, s.Gy[c] * k);
            }
            return;
        }
        s.Floor[c] = 0.25f * (q00 + q10 + q01 + q11);
        var g = new Vector2(q10 + q11 - q00 - q01, q01 + q11 - q00 - q10);
        float len = g.Length();
        (s.Gx[c], s.Gy[c]) = len > MaxSlope ? (g.X * MaxSlope / len, g.Y * MaxSlope / len) : (g.X, g.Y);
    }

    /// <summary>How face a, b, c climbs along x and y, metres a metre; false when steeper than <see cref="MaxSlope"/>
    /// (or past the level limit on water/deep-water chasm banks). <paramref name="inv"/> is one over its doubled area across the ground.</summary>
    private static bool TrySlope(Vector3 a, Vector3 b, Vector3 c, float inv, bool water, out Vector2 slope)
    {
        slope = new Vector2(((b.Z - a.Z) * (c.Y - a.Y) - (c.Z - a.Z) * (b.Y - a.Y)) * inv,
                            ((c.Z - a.Z) * (b.X - a.X) - (b.Z - a.Z) * (c.X - a.X)) * inv);
        return slope.LengthSquared() <= (water ? WaterMaxSlopeSq : MaxSlope * MaxSlope);
    }

    /// <summary>The farthest from its floor's edge a column is told it lies, metres: past it the air shows whole.</summary>
    internal const float EdgeReach = 3f;

    /// <summary>How far each column's centre lies from the nearest edge of its floor -- a column with none, a drop
    /// past <see cref="MaxStep"/> or the field's own edge -- along the floor, metres up to <see cref="EdgeReach"/>; the
    /// dust stage fades the air out over the last of it.</summary>
    private static void LayEdges(GroundMistState s)
    {
        Array.Clear(s.Edge);
        int x0 = s.Fx0, x1 = s.Fx1, y0 = s.Fy0, y1 = s.Fy1;
        if (x0 > x1) return;
        for (int y = y0; y <= y1; y++)
        {
            int row = y * Side;
            for (int x = x0; x <= x1; x++)
            {
                int c = row + x;
                if (!float.IsNaN(s.Floor[c]))
                    s.Edge[c] = s.Link[c] == AllLinks ? EdgeReach : 0.5f;
            }
        }
        const float Diagonal = 1.41421356f;
        for (int y = y0; y <= y1; y++)
        {
            int row = y * Side;
            for (int x = x0; x <= x1; x++)
            {
                int c = row + x;
                if (s.Edge[c] <= 0.5f) continue;
                byte lk = s.Link[c];
                if ((lk & LinkNegX) != 0) s.Edge[c] = MathF.Min(s.Edge[c], s.Edge[c - 1] + 1f);
                if ((lk & LinkNegY) != 0) s.Edge[c] = MathF.Min(s.Edge[c], s.Edge[c - Side] + 1f);
                Nearer(s, c, x - 1, y - 1, Diagonal);
                Nearer(s, c, x + 1, y - 1, Diagonal);
            }
        }
        for (int y = y1; y >= y0; y--)
        {
            int row = y * Side;
            for (int x = x1; x >= x0; x--)
            {
                int c = row + x;
                if (s.Edge[c] <= 0.5f) continue;
                byte lk = s.Link[c];
                if ((lk & LinkPosX) != 0) s.Edge[c] = MathF.Min(s.Edge[c], s.Edge[c + 1] + 1f);
                if ((lk & LinkPosY) != 0) s.Edge[c] = MathF.Min(s.Edge[c], s.Edge[c + Side] + 1f);
                Nearer(s, c, x + 1, y + 1, Diagonal);
                Nearer(s, c, x - 1, y + 1, Diagonal);
            }
        }
    }

    /// <summary>Whether the air runs on from column <paramref name="c"/> into its neighbour at (<paramref name="x"/>, <paramref name="y"/>):
    /// one on the field whose floor joins its own.</summary>
    private static bool Open(GroundMistState s, int c, int x, int y)
        => (uint)x < Side && (uint)y < Side && Linked(s, c, y * Side + x);

    /// <summary>Take column <paramref name="c"/>'s distance from the edge through its neighbour at (<paramref name="x"/>,
    /// <paramref name="y"/>), <paramref name="step"/> off, when that is shorter and their floors join.</summary>
    private static void Nearer(GroundMistState s, int c, int x, int y, float step)
    {
        if (s.Edge[c] <= 0.5f || !Open(s, c, x, y)) return;
        int n = y * Side + x;
        s.Edge[c] = MathF.Min(s.Edge[c], s.Edge[n] + step);
    }

    /// <summary>Update <paramref name="floor"/> with face height <paramref name="z"/> against headroom ceiling
    /// <paramref name="top"/>: picks the highest floor at or below <paramref name="top"/> (preserving lower roads beneath
    /// overhead decks), or the lowest floor above <paramref name="top"/> when a column has no lower floor (preventing
    /// elevation pop-in on ramps and plateaus). A water <paramref name="surface"/> only lifts a submerged bed unless
    /// an overhead water plane would overwrite a road under headroom.</summary>
    private static bool Raise(ref float floor, float z, float top, bool surface = false)
    {
        if (surface)
        {
            if (floor <= top && z > top) return false;
            if (z <= floor) return false;
            floor = z;
            return true;
        }
        if (float.IsNaN(floor)) { floor = z; return true; }
        bool wasUnder = floor <= top, nowUnder = z <= top;
        if (wasUnder && !nowUnder) return false;
        if (!wasUnder && nowUnder) { floor = z; return true; }
        if (wasUnder ? z <= floor : z >= floor) return false;
        floor = z;
        return true;
    }

    /// <summary>Record the area's fog amount for <see cref="FogAmount"/> without seeding <see cref="GroundMistState.Depth"/>:
    /// live frames use this so area fog scales <see cref="AirScene"/> hold without leaking into emitter-placed mist via
    /// parting, slope flow, drift, or blasts, and without drowning out <see cref="SourceDepth"/> emitters.</summary>
    internal static void SetFogAmount(bool on, float amount)
    {
        GroundMistState s = _s;
        s.Amount = on ? amount : 0f;
    }

    /// <summary>The area's fog, as its current palette sets it: the even floor of mist it lays, filled whole until the
    /// field steps. With the mist off it is only remembered, so the off state does no work.</summary>
    internal static void AreaFog(bool on, float amount)
    {
        GroundMistState s = _s;
        float next = on ? Math.Clamp(amount * DepthPerAmount, 0f, MaxArea) : 0f;
        if (next != s.AreaLevel) s.UniformDepth = false;
        s.AreaLevel = next;
        s.Amount = on ? amount : 0f;
        if (s.Stepped || !AirScene.On()) return;
        if (next == 0f)
        {
            ClearBox(s.Depth, s.Mx0, s.Mx1, s.My0, s.My1);
            (s.Mx0, s.Mx1, s.My0, s.My1) = (Side, -1, Side, -1);
        }
        else if (s.Fx0 <= s.Fx1)
        {
            for (int y = s.Fy0; y <= s.Fy1; y++)
            {
                int row = y * Side;
                for (int x = s.Fx0; x <= s.Fx1; x++)
                    s.Depth[row + x] = float.IsNaN(s.Floor[row + x]) ? 0f : next;
            }
            (s.Mx0, s.Mx1, s.My0, s.My1) = (s.Fx0, s.Fx1, s.Fy0, s.Fy1);
        }
        s.Any = next > Trace && s.Fx0 <= s.Fx1;
        s.Over = false;
        s.UniformDepth = next == 0f || next >= Trace;
        s.Gen++;
    }

    /// <summary>Lay mist once: <paramref name="depth"/> metres over a disc of <paramref name="radius"/> at the
    /// floor below <paramref name="at"/>.</summary>
    internal static void Place(Vector3 at, float radius, float depth)
    {
        GroundMistState s = _s;
        if (!s.Laid || depth <= 0f || s.Fx0 > s.Fx1) return;
        int x0 = Math.Max((int)MathF.Floor(at.X - radius) - s.Ox, s.Fx0);
        int x1 = Math.Min((int)MathF.Ceiling(at.X + radius) - s.Ox, s.Fx1);
        int y0 = Math.Max((int)MathF.Floor(at.Y - radius) - s.Oy, s.Fy0);
        int y1 = Math.Min((int)MathF.Ceiling(at.Y + radius) - s.Oy, s.Fy1);
        if (x0 > x1 || y0 > y1) return;
        DiscBox(s, at, radius, x0, x1, y0, y1, s.Depth, depth, true);
        ExpandBox(ref s.Mx0, ref s.Mx1, ref s.My0, ref s.My1, x0, x1, y0, y1);
        s.Any = s.Over = true;
        s.UniformDepth = false;
        s.Gen++;
    }

    /// <summary>One frame of a mist emitter at <paramref name="at"/> reaching <paramref name="reach"/>: returns true
    /// when accepted into the ground-mist field (suppressing vanilla sprites), or false when the source budget is full
    /// or the laid walkmesh has no floor at or below <c>at.Z + 1</c> inside the emitter's disc (letting vanilla sprites
    /// draw instead of vanishing).</summary>
    internal static bool TrySource(Vector3 at, float reach)
    {
        GroundMistState s = _s;
        if (s.Sources >= MaxSources) return false;
        float r = Math.Clamp(reach, MinReach, MaxReach);
        if (s.Laid && !HasFloorInDisc(s, at, r)) return false;
        s.Source[s.Sources++] = new MistSource(at, r);
        return true;
    }

    /// <summary>One frame of a mist emitter at <paramref name="at"/> reaching <paramref name="reach"/>: it fills the
    /// disc below it toward <see cref="SourceDepth"/> while it goes on feeding.</summary>
    internal static void Source(Vector3 at, float reach) => TrySource(at, reach);

    /// <summary>True when at least one floored column in the disc of <paramref name="radius"/> around
    /// <paramref name="at"/> passes <see cref="DiscBox"/>'s height gate (<c>Floor &lt;= at.Z + 1</c>). Checks the
    /// emitter's centre column first so grounded emitters return in O(1).</summary>
    private static bool HasFloorInDisc(GroundMistState s, Vector3 at, float radius)
    {
        if (s.Fx0 > s.Fx1) return false;
        float zLim = at.Z + 1f;
        int cx = (int)MathF.Floor(at.X) - s.Ox;
        int cy = (int)MathF.Floor(at.Y) - s.Oy;
        if ((uint)cx < Side && (uint)cy < Side)
        {
            int c = cy * Side + cx;
            float cf = s.Floor[c];
            if (!float.IsNaN(cf) && cf <= zLim) return true;
        }
        int x0 = Math.Max((int)MathF.Floor(at.X - radius) - s.Ox, s.Fx0);
        int x1 = Math.Min((int)MathF.Ceiling(at.X + radius) - s.Ox, s.Fx1);
        int y0 = Math.Max((int)MathF.Floor(at.Y - radius) - s.Oy, s.Fy0);
        int y1 = Math.Min((int)MathF.Ceiling(at.Y + radius) - s.Oy, s.Fy1);
        if (x0 > x1 || y0 > y1) return false;
        float r2 = radius * radius;
        for (int y = y0; y <= y1; y++)
        {
            float dy = s.Oy + y + 0.5f - at.Y;
            float maxDx2 = r2 - dy * dy;
            if (maxDx2 < 0f) continue;
            int row = y * Side;
            for (int x = x0; x <= x1; x++)
            {
                float dx = s.Ox + x + 0.5f - at.X;
                if (dx * dx > maxDx2) continue;
                int c = row + x;
                float f = s.Floor[c];
                if (!float.IsNaN(f) && f <= zLim) return true;
            }
        }
        return false;
    }

    /// <summary>Into each floored column of the disc of <paramref name="radius"/> around <paramref name="at"/> inside
    /// [<paramref name="x0"/>..<paramref name="x1"/>, <paramref name="y0"/>..<paramref name="y1"/>] whose floor lies no
    /// higher than a metre over it: <paramref name="value"/> added to <paramref name="into"/>, or raised to.</summary>
    private static void DiscBox(GroundMistState s, Vector3 at, float radius, int x0, int x1, int y0, int y1,
                                float[] into, float value, bool add)
    {
        float r2 = radius * radius;
        for (int y = y0; y <= y1; y++)
        {
            float dy = s.Oy + y + 0.5f - at.Y;
            float maxDx2 = r2 - dy * dy;
            if (maxDx2 < 0f) continue;
            int row = y * Side;
            for (int x = x0; x <= x1; x++)
            {
                float dx = s.Ox + x + 0.5f - at.X;
                int c = row + x;
                if (dx * dx > maxDx2 || float.IsNaN(s.Floor[c]) || s.Floor[c] > at.Z + 1f) continue;
                into[c] = add ? into[c] + value : MathF.Max(into[c], value);
            }
        }
    }

    /// <summary>Clear the active rectangle [<paramref name="x0"/>..<paramref name="x1"/>, <paramref name="y0"/>..<paramref name="y1"/>] in <paramref name="a"/>.</summary>
    private static void ClearBox(float[] a, int x0, int x1, int y0, int y1)
    {
        if (x0 > x1 || y0 > y1) return;
        int w = x1 - x0 + 1;
        for (int y = y0; y <= y1; y++)
            Array.Clear(a, y * Side + x0, w);
    }

    /// <summary>Fill [<paramref name="x0"/>..<paramref name="x1"/>, <paramref name="y0"/>..<paramref name="y1"/>] in <paramref name="a"/> with <paramref name="value"/>.</summary>
    private static void FillBox(float[] a, int x0, int x1, int y0, int y1, float value)
    {
        if (x0 > x1 || y0 > y1) return;
        int w = x1 - x0 + 1;
        for (int y = y0; y <= y1; y++)
            Array.Fill(a, value, y * Side + x0, w);
    }

    /// <summary>Expand inclusive bounds (<paramref name="bx0"/>..<paramref name="by1"/>) to cover (<paramref name="x0"/>..<paramref name="y1"/>).</summary>
    private static void ExpandBox(ref int bx0, ref int bx1, ref int by0, ref int by1, int x0, int x1, int y0, int y1)
    {
        if (x0 > x1 || y0 > y1) return;
        if (x0 < bx0) bx0 = x0;
        if (x1 > bx1) bx1 = x1;
        if (y0 < by0) by0 = y0;
        if (y1 > by1) by1 = y1;
    }

    /// <summary>Clear any previously written region of <see cref="GroundMistState.Target"/> back to zero.</summary>
    private static void ClearTarget(GroundMistState s)
    {
        if (s.Tx0 > s.Tx1) return;
        ClearBox(s.Target, s.Tx0, s.Tx1, s.Ty0, s.Ty1);
        (s.Tx0, s.Tx1, s.Ty0, s.Ty1) = (Side, -1, Side, -1);
    }

    /// <summary>Advance the field by <paramref name="dt"/> seconds under the area's <paramref name="wind"/>. With the mist off
    /// it holds no step, so the area's fog lays the field afresh once the mist comes back on.</summary>
    internal static void Step(float dt, Vector2 wind)
    {
        GroundMistState s = _s;
        int sources = s.Sources;
        s.Sources = 0;
        if (!AirScene.On())
        {
            s.Stepped = false;
            return;
        }
        if (!s.Laid || dt <= 0f) return;
        s.Stepped = true;
        if (s.Fx0 > s.Fx1)
        {
            Air(s, dt);
            s.Any = s.Over = false;
            s.UniformDepth = true;
            return;
        }
        float area = s.AreaLevel;
        if (sources == 0 && s.Mx0 > s.Mx1 && area == 0f && !s.Air && !s.Lifted)
        {
            s.Any = s.Over = false;
            s.UniformDepth = true;
            return;
        }
        AirScene.BeginPack(s.Ox, s.Oy, out AirSceneState air, out _, out _);
        bool skipPureArea = air.Laid && air.Columns == AirLayer.None && !air.Wets
                         && sources == 0 && !s.Over && !s.Lifted && !s.Air;
        if (skipPureArea && s.UniformDepth)
            return;
        if (sources == 0 && s.UniformDepth && s.FlatFloor && (wind == Vector2.Zero || LiesStill() || s.FullOpen) && !s.Air && !s.Lifted)
            return;

        int sx0 = Side, sx1 = -1, sy0 = Side, sy1 = -1;
        for (int i = 0; i < sources; i++)
        {
            MistSource src = s.Source[i];
            int x0 = Math.Max((int)MathF.Floor(src.At.X - src.Reach) - s.Ox, s.Fx0);
            int x1 = Math.Min((int)MathF.Ceiling(src.At.X + src.Reach) - s.Ox, s.Fx1);
            int y0 = Math.Max((int)MathF.Floor(src.At.Y - src.Reach) - s.Oy, s.Fy0);
            int y1 = Math.Min((int)MathF.Ceiling(src.At.Y + src.Reach) - s.Oy, s.Fy1);
            ExpandBox(ref sx0, ref sx1, ref sy0, ref sy1, x0, x1, y0, y1);
        }
        bool hasSources = sx0 <= sx1;
        if (hasSources)
        {
            ClearTarget(s);
            if (area != 0f) FillBox(s.Target, sx0, sx1, sy0, sy1, area);
            for (int i = 0; i < sources; i++)
            {
                MistSource src = s.Source[i];
                int x0 = Math.Max((int)MathF.Floor(src.At.X - src.Reach) - s.Ox, s.Fx0);
                int x1 = Math.Min((int)MathF.Ceiling(src.At.X + src.Reach) - s.Ox, s.Fx1);
                int y0 = Math.Max((int)MathF.Floor(src.At.Y - src.Reach) - s.Oy, s.Fy0);
                int y1 = Math.Min((int)MathF.Ceiling(src.At.Y + src.Reach) - s.Oy, s.Fy1);
                if (x0 <= x1 && y0 <= y1) DiscBox(s, src.At, src.Reach, x0, x1, y0, y1, s.Target, SourceDepth, false);
            }
            (s.Tx0, s.Tx1, s.Ty0, s.Ty1) = (sx0, sx1, sy0, sy1);
        }

        int rx0, rx1, ry0, ry1;
        if (area > 0f)
        {
            if (s.UniformDepth) (rx0, rx1, ry0, ry1) = hasSources ? (sx0, sx1, sy0, sy1) : (Side, -1, Side, -1);
            else (rx0, rx1, ry0, ry1) = (s.Fx0, s.Fx1, s.Fy0, s.Fy1);
        }
        else
        {
            (rx0, rx1, ry0, ry1) = (s.Mx0, s.Mx1, s.My0, s.My1);
            if (hasSources) ExpandBox(ref rx0, ref rx1, ref ry0, ref ry1, sx0, sx1, sy0, sy1);
        }

        bool moved = false;
        if (rx0 <= rx1)
        {
            float up = 1f - MathF.Exp(-dt / RiseTau), down = 1f - MathF.Exp(-dt / SettleTau);
            for (int y = ry0; y <= ry1; y++)
            {
                bool inY = hasSources && y >= sy0 && y <= sy1;
                int row = y * Side;
                for (int x = rx0; x <= rx1; x++)
                {
                    int c = row + x;
                    float d = s.Depth[c];
                    if (float.IsNaN(s.Floor[c]))
                    {
                        if (d != 0f) { s.Depth[c] = 0f; moved = true; }
                        continue;
                    }
                    float t = inY && x >= sx0 && x <= sx1 ? s.Target[c] : area;
                    if (d == t && (d == 0f || d >= Trace)) continue;
                    float e = d + (t - d) * (d < t ? up : down);
                    if (e < Trace) e = 0f;
                    if (e == d) continue;
                    moved = true;
                    s.Depth[c] = e;
                }
            }
            if (area > 0f || hasSources) ExpandBox(ref s.Mx0, ref s.Mx1, ref s.My0, ref s.My1, rx0, rx1, ry0, ry1);
            s.UniformDepth = false;
        }
        else if (hasSources)
            s.UniformDepth = false;

        if (!skipPureArea)
        {
            moved |= Flow(s, dt);
            moved |= Drift(s, dt, wind);
        }
        bool liftMoved = s.Lifted;
        Air(s, dt);
        moved |= liftMoved;

        bool any = false, over = false, uniform = area == 0f || area >= Trace;
        int nx0 = Side, nx1 = -1, ny0 = Side, ny1 = -1, matched = 0;
        if (s.Mx0 <= s.Mx1)
        {
            for (int y = s.My0; y <= s.My1; y++)
            {
                int row = y * Side;
                for (int x = s.Mx0; x <= s.Mx1; x++)
                {
                    int c = row + x;
                    float d = s.Depth[c];
                    if (d == 0f) continue;
                    if (d < Trace) { s.Depth[c] = 0f; if (area != 0f) uniform = false; continue; }
                    any = true;
                    if (d > area + Trace) over = true;
                    if (d != area) uniform = false;
                    else if (!float.IsNaN(s.Floor[c])) matched++;
                    if (x < nx0) nx0 = x;
                    if (x > nx1) nx1 = x;
                    if (y < ny0) ny0 = y;
                    if (y > ny1) ny1 = y;
                }
            }
        }
        if (uniform && area > 0f) uniform = matched == s.FlooredCount;
        (s.Mx0, s.Mx1, s.My0, s.My1) = (nx0, nx1, ny0, ny1);
        (s.Any, s.Over) = (any, skipPureArea ? false : over);
        s.UniformDepth = uniform;
        if (moved) s.Gen++;
    }

    /// <summary>One step of mist running downhill: each column sends each linked neighbour it stands above a share of the
    /// difference, by its depth, every share scaled back so no column sends more than it holds. Mass is kept; true if any moved.</summary>
    private static bool Flow(GroundMistState s, float dt)
    {
        if (s.Mx0 > s.Mx1 || (s.FlatFloor && s.UniformDepth)) return false;
        ClearTarget(s);
        bool sent = false, flat = s.FlatFloor;
        float[] depth = s.Depth, floor = s.Floor, next = s.Target;
        byte[] link = s.Link;
        float rate = FlowRate * dt;
        int x0 = s.Mx0, x1 = s.Mx1, y0 = s.My0, y1 = s.My1;
        for (int y = y0; y <= y1; y++)
        {
            int row = y * Side;
            for (int x = x0; x <= x1; x++)
            {
                int c = row + x;
                float d = depth[c];
                if (d <= 0f) continue;
                byte lk = link[c];
                if (lk == 0) { next[c] += d; continue; }
                float f = flat ? 0f : floor[c];
                float gain = MathF.Min(rate * d, MaxShare);
                float d0 = (lk & LinkNegX) != 0 ? (flat ? 0f : SlopeGain * (f - floor[c - 1])) + d - depth[c - 1] : 0f;
                float d1 = (lk & LinkPosX) != 0 ? (flat ? 0f : SlopeGain * (f - floor[c + 1])) + d - depth[c + 1] : 0f;
                float d2 = (lk & LinkNegY) != 0 ? (flat ? 0f : SlopeGain * (f - floor[c - Side])) + d - depth[c - Side] : 0f;
                float d3 = (lk & LinkPosY) != 0 ? (flat ? 0f : SlopeGain * (f - floor[c + Side])) + d - depth[c + Side] : 0f;
                float s0 = d0 > 0f ? gain * d0 : 0f;
                float s1 = d1 > 0f ? gain * d1 : 0f;
                float s2 = d2 > 0f ? gain * d2 : 0f;
                float s3 = d3 > 0f ? gain * d3 : 0f;
                float send = s0 + s1 + s2 + s3;
                if (send <= 0f) { next[c] += d; continue; }
                sent = true;
                float sc = send > d ? d / send : 1f;
                if (send < d) next[c] += d - send;
                if (s0 > 0f) next[c - 1] += s0 * sc;
                if (s1 > 0f) next[c + 1] += s1 * sc;
                if (s2 > 0f) next[c - Side] += s2 * sc;
                if (s3 > 0f) next[c + Side] += s3 * sc;
            }
        }
        if (!sent)
        {
            (s.Tx0, s.Tx1, s.Ty0, s.Ty1) = (x0, x1, y0, y1);
            return false;
        }
        (s.Depth, s.Target) = (next, depth);
        (s.Tx0, s.Tx1, s.Ty0, s.Ty1) = (x0, x1, y0, y1);
        (s.Mx0, s.Mx1, s.My0, s.My1) = (Math.Max(x0 - 1, s.Fx0), Math.Min(x1 + 1, s.Fx1), Math.Max(y0 - 1, s.Fy0), Math.Min(y1 + 1, s.Fy1));
        return true;
    }

    /// <summary>One step of the area's wind carrying mist, in metres a second: each column sends its downwind neighbours a
    /// share by the wind's speed, none into a wall or across a step, and past the field's edge the area's floor blows in.</summary>
    private static bool Drift(GroundMistState s, float dt, Vector2 wind)
    {
        float area = s.AreaLevel;
        if (wind == Vector2.Zero || LiesStill() || (s.Mx0 > s.Mx1 && area == 0f) || (s.UniformDepth && s.FullOpen)) return false;
        int x0 = area > 0f ? s.Fx0 : Math.Max(s.Mx0 - 1, s.Fx0);
        int x1 = area > 0f ? s.Fx1 : Math.Min(s.Mx1 + 1, s.Fx1);
        int y0 = area > 0f ? s.Fy0 : Math.Max(s.My0 - 1, s.Fy0);
        int y1 = area > 0f ? s.Fy1 : Math.Min(s.My1 + 1, s.Fy1);
        if (x0 > x1 || y0 > y1) return false;
        ClearTarget(s);
        float fx = MathF.Min(MathF.Abs(wind.X) * dt, MaxShare), fy = MathF.Min(MathF.Abs(wind.Y) * dt, MaxShare);
        int sx = wind.X < 0f ? -1 : 1, sy = wind.Y < 0f ? -1 : 1, stepY = sy * Side;
        byte maskOutX = sx > 0 ? LinkPosX : LinkNegX, maskInX = sx > 0 ? LinkNegX : LinkPosX;
        byte maskOutY = sy > 0 ? LinkPosY : LinkNegY, maskInY = sy > 0 ? LinkNegY : LinkPosY;
        int edgeOutX = sx > 0 ? Side - 1 : 0, edgeInX = sx > 0 ? 0 : Side - 1;
        int edgeOutY = sy > 0 ? Side - 1 : 0, edgeInY = sy > 0 ? 0 : Side - 1;
        float[] depth = s.Depth, next = s.Target, floor = s.Floor;
        byte[] link = s.Link;
        bool hasX = fx > 0f, hasY = fy > 0f, sent = false;
        for (int y = y0; y <= y1; y++)
        {
            int row = y * Side;
            bool outY = y == edgeOutY, inY = y == edgeInY;
            for (int x = x0; x <= x1; x++)
            {
                int c = row + x;
                if (float.IsNaN(floor[c])) continue;
                float d = depth[c], e = d;
                byte lk = link[c];
                if (hasX)
                {
                    if (x == edgeOutX || (lk & maskOutX) != 0) e -= fx * d;
                    if (x == edgeInX) e += fx * area;
                    else if ((lk & maskInX) != 0) e += fx * depth[c - sx];
                }
                if (hasY)
                {
                    if (outY || (lk & maskOutY) != 0) e -= fy * d;
                    if (inY) e += fy * area;
                    else if ((lk & maskInY) != 0) e += fy * depth[c - stepY];
                }
                sent |= e != d;
                next[c] = e;
            }
        }
        if (!sent)
        {
            (s.Tx0, s.Tx1, s.Ty0, s.Ty1) = (x0, x1, y0, y1);
            return false;
        }
        (s.Depth, s.Target) = (next, depth);
        (s.Tx0, s.Tx1, s.Ty0, s.Ty1) = (s.Mx0, s.Mx1, s.My0, s.My1);
        (s.Mx0, s.Mx1, s.My0, s.My1) = (x0, x1, y0, y1);
        return true;
    }

    /// <summary>Whether mist crosses between columns <paramref name="a"/> and <paramref name="b"/>: both floored, and their
    /// floors, each run along its own slope to the point between them, a step of at most <see cref="MaxStep"/> apart.</summary>
    private static bool Linked(GroundMistState s, int a, int b)
    {
        int dx = b % Side - a % Side, dy = b / Side - a / Side;
        float half = 0.5f * (s.Gx[a] * dx + s.Gy[a] * dy), other = 0.5f * (s.Gx[b] * dx + s.Gy[b] * dy);
        return MathF.Abs(s.Floor[a] + half - (s.Floor[b] - other)) <= MaxStep;
    }

    /// <summary>The radius a walker clears at its feet, and the ring out to which the mist it pushes lands.</summary>
    private const float ClearRadius = 1f, WakeRadius = 2.5f;

    /// <summary>A walker clears its disc fully over this much of its own travel.</summary>
    private const float PartStride = 0.1f;

    /// <summary>A step longer than this in one frame is a teleport, not a walk, and parts nothing.</summary>
    internal const float MaxPartStep = 3f;

    /// <summary>Walkers part the mist only this far from the player along either axis: the air box.</summary>
    private const float PartBox = 32f;

    /// <summary>A walker that stepped from <paramref name="was"/> to <paramref name="now"/> pushes the mist at its feet
    /// out to its sides and ahead, never back onto its path, none onto a wall or across a step. Mass is kept; hot, allocates nothing.</summary>
    internal static void Part(Vector3 was, Vector3 now)
    {
        GroundMistState s = _s;
        float moved = Vector2.Distance(new Vector2(was.X, was.Y), new Vector2(now.X, now.Y));
        if (!AirScene.On() || LiesStill() || !s.Any || moved > MaxPartStep) return;
        if (MathF.Abs(now.X - s.Player.X) > PartBox || MathF.Abs(now.Y - s.Player.Y) > PartBox) return;
        float take = MathF.Min(moved / PartStride, 1f);
        var ahead = new Vector2(now.X - was.X, now.Y - was.Y);
        if (!Push(s, now, ClearRadius, WakeRadius, BowReach, take, ahead, default, 0f)) return;
        StirWalk(s, now, ahead, take);
    }

    /// <summary>A blast's mist lands on a ring this many metres wide outside its radius.</summary>
    private const float BlastRim = 2f;

    /// <summary>A detonation at <paramref name="at"/> blows all the mist inside <paramref name="radius"/> out onto a ragged
    /// ring just past it, thrown up tall, and gusts the air it reaches outward; none onto a wall or across a step.</summary>
    internal static void Blast(Vector3 at, float radius)
    {
        GroundMistState s = _s;
        if (!AirScene.On() || LiesStill() || !s.Any || !(radius > 0f)) return;
        radius = MathF.Min(radius, MaxBlast);
        var lobes = new Lobes(at);
        if (!Push(s, at, radius, radius + BlastRim, radius * BlastWind, 1f, Vector2.Zero, lobes, Ragged)) return;
        Gust(s, at, radius, lobes);
    }

    /// <summary>The widest blast the field throws, in metres: its gust reaches twice as far, well inside the field.</summary>
    private const float MaxBlast = 20f;

    /// <summary>Move <paramref name="take"/> of the mist within <paramref name="clear"/> of <paramref name="centre"/> onto the
    /// columns out to <paramref name="wake"/> not behind <paramref name="ahead"/>, weighted round by <paramref name="lobes"/>, over
    /// ground the air reaches from the centre without crossing a wall or a step. The reached columns, out to <paramref name="reach"/>,
    /// are left in the queue; false if none was. Mass is kept.</summary>
    private static bool Push(GroundMistState s, Vector3 centre, float clear, float wake, float reach, float take, Vector2 ahead, in Lobes lobes, float ragged)
    {
        s.Reached = 0;
        int at = Column(s, centre.X, centre.Y);
        if (at < 0 || float.IsNaN(s.Floor[at])) return false;
        Fill(s, at, centre, MathF.Max(reach, wake));
        float taken = 0f, weight = 0f;
        for (int i = 0; i < s.Reached; i++)
        {
            int c = s.Queue[i];
            float dx = s.Ox + c % Side + 0.5f - centre.X, dy = s.Oy + c / Side + 0.5f - centre.Y, r2 = dx * dx + dy * dy;
            if (r2 <= clear * clear) taken += s.Depth[c] * take;
            else if (r2 <= wake * wake && dx * ahead.X + dy * ahead.Y >= 0f) weight += 1f + ragged * lobes.Of(MathF.Atan2(dy, dx));
        }
        if (weight <= 0f || taken <= 0f) return true;
        float share = taken / weight;
        int mx0 = s.Mx0, mx1 = s.Mx1, my0 = s.My0, my1 = s.My1;
        for (int i = 0; i < s.Reached; i++)
        {
            int c = s.Queue[i], cx = c % Side, cy = c / Side;
            float dx = s.Ox + cx + 0.5f - centre.X, dy = s.Oy + cy + 0.5f - centre.Y, r2 = dx * dx + dy * dy;
            if (r2 <= clear * clear) s.Depth[c] -= s.Depth[c] * take;
            else if (r2 <= wake * wake && dx * ahead.X + dy * ahead.Y >= 0f)
            {
                s.Depth[c] += share * (1f + ragged * lobes.Of(MathF.Atan2(dy, dx)));
                if (cx < mx0) mx0 = cx;
                if (cx > mx1) mx1 = cx;
                if (cy < my0) my0 = cy;
                if (cy > my1) my1 = cy;
            }
        }
        (s.Mx0, s.Mx1, s.My0, s.My1) = (mx0, mx1, my0, my1);
        s.UniformDepth = false;
        return true;
    }

    /// <summary>Sample walkable/linked blast reach in 8 compass octants (0 = +X, CCW by 45 deg) up to
    /// <paramref name="maxDist"/> metres around <paramref name="at"/> so GPU shockwaves stop at walls and ledges.
    /// Hot: allocates nothing.</summary>
    internal static void SampleBlastReach(Vector3 at, float maxDist, Span<float> reach8)
    {
        if (reach8.Length < 8) return;
        GroundMistState s = _s;
        if (!s.Laid || !(maxDist > 0f))
        {
            reach8[..8].Fill(MathF.Max(maxDist, 0f));
            return;
        }
        int originCol = Column(s, at.X, at.Y);
        int c0 = originCol;
        if (c0 < 0 || float.IsNaN(s.Floor[c0]))
        {
            float bestD2 = float.MaxValue;
            int bx = (int)MathF.Floor(at.X) - s.Ox, by = (int)MathF.Floor(at.Y) - s.Oy;
            for (int dy = -1; dy <= 1; dy++)
                for (int dx = -1; dx <= 1; dx++)
                {
                    int nx = bx + dx, ny = by + dy;
                    if ((uint)nx >= Side || (uint)ny >= Side) continue;
                    int nc = ny * Side + nx;
                    if (float.IsNaN(s.Floor[nc])) continue;
                    float cx = s.Ox + nx + 0.5f - at.X, cy = s.Oy + ny + 0.5f - at.Y;
                    float d2 = cx * cx + cy * cy;
                    if (d2 < bestD2) { bestD2 = d2; c0 = nc; }
                }
            if (c0 < 0 || float.IsNaN(s.Floor[c0]))
            {
                reach8[..8].Fill(maxDist);
                return;
            }
        }
        const float Step = 0.5f, SubAngle = 0.21f;
        bool onOriginFloor = c0 == originCol;
        for (int k = 0; k < 8; k++)
        {
            float baseAng = k * (MathF.Tau / 8f);
            float sum = 0f;
            for (int sub = -1; sub <= 1; sub++)
            {
                (float sin, float cos) = MathF.SinCos(baseAng + sub * SubAngle);
                int prevCol = c0;
                float best = 0f;
                bool started = onOriginFloor;
                for (float d = Step; d <= maxDist + 1e-4f; d += Step)
                {
                    float dist = MathF.Min(d, maxDist);
                    int col = Column(s, at.X + cos * dist, at.Y + sin * dist);
                    if (col < 0 || float.IsNaN(s.Floor[col]))
                    {
                        if (!started && dist <= 1.5f) continue;
                        break;
                    }
                    if (!started)
                    {
                        if (MathF.Abs(s.Floor[col] - s.Floor[c0]) > MaxStep) break;
                        started = true;
                    }
                    else if (col != prevCol && !Linked(s, prevCol, col)) break;
                    prevCol = col;
                    best = dist;
                }
                sum += best;
            }
            reach8[k] = sum * (1f / 3f);
        }
    }

    /// <summary>Queue every column within <paramref name="radius"/> of <paramref name="centre"/> that the ground joins to
    /// <paramref name="from"/> edge by edge, with no wall or step between, nearest first.</summary>
    private static void Fill(GroundMistState s, int from, Vector3 centre, float radius)
    {
        if (++s.Stamp == int.MaxValue) { Array.Clear(s.Mark); s.Stamp = 1; }
        int stamp = s.Stamp, n = 0, head = 0;
        float r2 = radius * radius;
        s.Mark[from] = stamp;
        s.Queue[n++] = from;
        byte[] link = s.Link;
        while (head < n)
        {
            int c = s.Queue[head++], x = c % Side, y = c / Side;
            byte lk = link[c];
            for (int k = 0; k < 4; k++)
            {
                if ((lk & (1 << k)) == 0) continue;
                int nx = x + (k == 0 ? -1 : k == 1 ? 1 : 0), ny = y + (k == 2 ? -1 : k == 3 ? 1 : 0);
                int to = ny * Side + nx;
                if (s.Mark[to] == stamp) continue;
                float dx = s.Ox + nx + 0.5f - centre.X, dy = s.Oy + ny + 0.5f - centre.Y;
                if (dx * dx + dy * dy > r2) continue;
                s.Mark[to] = stamp;
                s.Queue[n++] = to;
            }
        }
        s.Reached = n;
    }

    /// <summary>The field's column for world (<paramref name="x"/>, <paramref name="y"/>), or -1 outside it.</summary>
    private static int Column(GroundMistState s, float x, float y)
    {
        if (!s.Laid) return -1;
        int cx = (int)MathF.Floor(x) - s.Ox, cy = (int)MathF.Floor(y) - s.Oy;
        return (uint)cx < Side && (uint)cy < Side ? cy * Side + cx : -1;
    }

    /// <summary>The depth of mist, in metres, over the world column at (<paramref name="x"/>, <paramref name="y"/>);
    /// past the field's edge, the area's own floor of it.</summary>
    internal static float At(float x, float y)
    {
        GroundMistState s = _s;
        int c = Column(s, x, y);
        return c < 0 ? s.AreaLevel : s.Depth[c];
    }

    /// <summary>How tall the mist stands, in metres, over the world column at (<paramref name="x"/>, <paramref name="y"/>).</summary>
    internal static float Height(float x, float y)
    {
        GroundMistState s = _s;
        int c = Column(s, x, y);
        return c < 0 ? s.AreaLevel : s.Depth[c] + s.Lift[c];
    }

    /// <summary>How fast the mist over the world column at (<paramref name="x"/>, <paramref name="y"/>) moves across the ground, in metres a second.</summary>
    internal static Vector2 Motion(float x, float y)
    {
        GroundMistState s = _s;
        int c = Column(s, x, y);
        return c < 0 ? Vector2.Zero : new Vector2(s.Vx[c], s.Vy[c]);
    }

    /// <summary>The mist an emitter or a placement laid over the world column at (<paramref name="x"/>, <paramref name="y"/>),
    /// metres over the area's own floor of it: the area's fog lays none the air shows.</summary>
    internal static float Laid(float x, float y)
    {
        GroundMistState s = _s;
        int c = Column(s, x, y);
        float over = c < 0 || !s.Over ? 0f : s.Depth[c] - s.AreaLevel;
        return over > Trace ? over : 0f;
    }

    /// <summary>Does any column hold mist an emitter or a placement laid?</summary>
    internal static bool Placed => _s.Over;

    /// <summary>Is the floor of the column at (<paramref name="x"/>, <paramref name="y"/>) open water?</summary>
    internal static bool WetAt(float x, float y)
    {
        GroundMistState s = _s;
        int c = Column(s, x, y);
        return c >= 0 && s.Wet[c];
    }

    /// <summary>The floor height the column at (<paramref name="x"/>, <paramref name="y"/>) lays its mist on; NaN for none.</summary>
    internal static float FloorAt(float x, float y)
    {
        GroundMistState s = _s;
        int c = Column(s, x, y);
        return c < 0 ? float.NaN : s.Floor[c];
    }

    /// <summary>The floor height of the half-metre cell holding (<paramref name="x"/>, <paramref name="y"/>); NaN for none.</summary>
    internal static float FineFloorAt(float x, float y)
    {
        GroundMistState s = _s;
        if (!s.Laid) return float.NaN;
        int fx = (int)MathF.Floor((x - s.Ox) * 2f), fy = (int)MathF.Floor((y - s.Oy) * 2f);
        if ((uint)fx >= FineSide || (uint)fy >= FineSide) return float.NaN;
        int row = fy * FineSide;
        return s.Fine[row + fx];
    }

    /// <summary>Copy all column floor heights into <paramref name="dst"/> and output the inclusive floored bounds.</summary>
    internal static void CopyFloors(float[] dst, out int fx0, out int fx1, out int fy0, out int fy1)
    {
        GroundMistState s = _s;
        Array.Copy(s.Floor, dst, s.Floor.Length);
        (fx0, fx1, fy0, fy1) = (s.Fx0, s.Fx1, s.Fy0, s.Fy1);
    }

    /// <summary>Read-only view of per-column open-water flags.</summary>
    internal static ReadOnlySpan<bool> WetSpan() => _s.Wet;

    /// <summary>The area's fog amount, 0 with its fog off.</summary>
    internal static float FogAmount => _s.Amount;

    /// <summary>The field's corner in whole metres and the player's feet across the ground; false while no floor is laid.</summary>
    internal static bool Corner(out int ox, out int oy, out Vector2 feet)
    {
        GroundMistState s = _s;
        (ox, oy, feet) = (s.Ox, s.Oy, s.Player);
        return s.Laid;
    }

    /// <summary>Interior area extent in whole metres when border floor extension is active; false when unextended.</summary>
    internal static bool AreaBounds(out int width, out int height)
    {
        GroundMistState s = _s;
        (width, height) = (s.AreaW, s.AreaH);
        return width > 0 && height > 0;
    }

    /// <summary>Does the field hold mist this frame: the air and mist on, and an area that lays some? It marks the packed
    /// field as showing and fills each column's mist depth there.</summary>
    internal static bool Shows() => AirScene.On() && CX.Alloy.Air.Mist.V && _s.Any;

    /// <summary>A fresh field: the old area's mist and walkmesh go, and its generation runs on, so the next upload always sends.</summary>
    internal static void Reset() => _s = new GroundMistState { Gen = _s.Gen + 1, Lays = _s.Lays + 1, ColGen = _s.ColGen + 1, LegacyGen = _s.LegacyGen + 1 };

    /// <summary>Whether the mist lies still: at the lowest fog detail, or at Low air detail, no wind, walker or blast moves it.</summary>
    private static bool LiesStill() => CX.Alloy.Air.Still || VolumetricFog.Quality.V == VolumetricFog.Levels[0];

    /// <summary>Runs on each time the field's floors are laid afresh: a re-centre, a climb or a new area's walk.</summary>
    internal static int Lays => _s.Lays;

    /// <summary>The field's corner along one axis for feet at <paramref name="feet"/>: the snap they stand in, less half the side.</summary>
    internal static int CornerFor(float feet) => (int)MathF.Floor(feet / Snap) * Snap - Side / 2;
}

/// <summary>One frame's mist emitter: where it stands and the radius of the disc it fills.</summary>
internal readonly record struct MistSource(Vector3 At, float Reach);

/// <summary>Everything the ground mist field holds for one area: its floor faces, the columns around the player and
/// this frame's emitters.</summary>
internal sealed class GroundMistState
{
    /// <summary>The area's floor faces and its water's surface faces, in world space.</summary>
    public readonly List<MistFace> Tri = new(1024), Pool = new(256);

    /// <summary>World-space 16x16 m visual-backing height chunks baked once at <see cref="GroundMist.TakeVisual"/>,
    /// plus whether any visual mesh has been taken in and a reusable transform scratch buffer.</summary>
    public readonly Dictionary<long, VisChunk> VisChunks = new(256);
    public Vector3[] VisScratch = Array.Empty<Vector3>();
    public bool HasVis;

    /// <summary>Tightest multi-level overlap bracket around the last laid headroom ceiling (<c>FeetZ + Headroom</c>);
    /// infinity when no overlapping multi-level faces exist in the window.</summary>
    public float SplitBelow = float.NegativeInfinity, SplitAbove = float.PositiveInfinity;

    /// <summary>Per column, whether a visual mesh backs its walkmesh floor.</summary>
    public readonly bool[] Backed = new bool[GroundMist.Side * GroundMist.Side];

    /// <summary>Per scene part, whether its water was taken in; and the frame the parts were last looked over for water.</summary>
    public readonly bool[] Watered = new bool[SceneDb.MaxParts];
    public int WaterSeq = int.MinValue;
    public int WaterHigh = -1, WaterLive = -1, WaterCovSerial = -1, WaterMtrSerial = -1,
               WaterContentSerial = -1, WaterRecipeHigh = -1, WaterReclassified = -1;
    public bool WaterBumpyWater;

    /// <summary>The field's corner in whole metres, the feet height its floors were laid for, whether they are, and
    /// whether faces came in since.</summary>
    public int Ox, Oy;
    public float FeetZ;

    /// <summary>The player's feet across the ground, the centre of the box walkers part the mist in.</summary>
    public Vector2 Player;
    public bool Laid, Stale;

    /// <summary>Bumped whenever a floor or a depth changes, so the upload sends the field only when it moved; and each
    /// time the floors are laid afresh, so the air knows to lay its own over them.</summary>
    public int Gen, Lays;

    /// <summary>The scene the live walk reads, how far into its parts table it has looked, and the frame it last stepped.</summary>
    public uint Scene;
    public int Walked, Seq = -1;

    /// <summary>Per column, row-major from the corner: its floor (NaN for none), its depth of mist and this step's target.</summary>
    public float[] Floor = new float[GroundMist.Side * GroundMist.Side];
    public float[] Depth = new float[GroundMist.Side * GroundMist.Side];
    public float[] Spare = new float[GroundMist.Side * GroundMist.Side];
    public float[] Target = new float[GroundMist.Side * GroundMist.Side];

    /// <summary>Per column, how its floor climbs along x and y, metres a metre, and how far its centre lies from the
    /// nearest edge of its floor, metres (0 for none); cardinal link bitmask (bits 1/2/4/8 for -X/+X/-Y/+Y).</summary>
    public readonly float[] Gx = new float[GroundMist.Side * GroundMist.Side];
    public readonly float[] Gy = new float[GroundMist.Side * GroundMist.Side];
    public readonly float[] Edge = new float[GroundMist.Side * GroundMist.Side];
    public readonly byte[] Link = new byte[GroundMist.Side * GroundMist.Side];

    /// <summary>Per half-metre cell, row-major from the corner, the floor over its centre (NaN for none): what
    /// each column's plane is fitted to.</summary>
    public readonly float[] Fine = new float[GroundMist.Side * 2 * GroundMist.Side * 2];

    /// <summary>Per column, whether its floor is open water.</summary>
    public readonly bool[] Wet = new bool[GroundMist.Side * GroundMist.Side];

    /// <summary>Inclusive floored column bounds, total floored column count, and whether linked floors are level or full.</summary>
    public int Fx0 = GroundMist.Side, Fx1 = -1, Fy0 = GroundMist.Side, Fy1 = -1, FlooredCount;
    public bool FlatFloor = true, FullOpen;

    /// <summary>Inclusive active bounds for nonzero <see cref="Depth"/> and dirty bounds for <see cref="Target"/>.</summary>
    public int Mx0 = GroundMist.Side, Mx1 = -1, My0 = GroundMist.Side, My1 = -1;
    public int Tx0 = GroundMist.Side, Tx1 = -1, Ty0 = GroundMist.Side, Ty1 = -1;

    /// <summary>True when every floored column holds <see cref="AreaLevel"/> and (<see cref="AreaLevel"/> is 0 or at least Trace).</summary>
    public bool UniformDepth = true;

    /// <summary>The depth the area's fog lays.</summary>
    public float AreaLevel;

    /// <summary>The area's fog amount as its palette sets it, 0 with the area's fog off.</summary>
    public float Amount;

    /// <summary>Monotonic pack generations folded from <see cref="Gen"/> and <see cref="AirScene"/>:
    /// <see cref="ColGen"/> tracks <see cref="AirScene.ColumnGen"/> for Vulkan partial uploads;
    /// <see cref="LegacyGen"/> tracks <see cref="AirScene.Gen"/> for full-field <see cref="GroundMist.Pack(ref int, Span{byte})"/>.</summary>
    public int LastGroundColGen = int.MinValue, LastAirColGen = int.MinValue, ColGen;
    public bool LastDustCol;
    public int LastGroundLegacyGen = int.MinValue, LastAirLegacyGen = int.MinValue, LegacyGen;
    public bool LastDustLegacy;

    /// <summary>Whether the field has stepped since the area began or the air came back on, and whether any column holds mist.</summary>
    public bool Stepped, Any;

    /// <summary>Whether any column holds mist over the area's floor of it.</summary>
    public bool Over;

    /// <summary>This frame's emitters.</summary>
    public MistSource[] Source = new MistSource[GroundMist.MaxSources];
    public int Sources;

    /// <summary>Per column: the air's velocity in metres a second, the next step's, and the height the mist was thrown up over its depth.</summary>
    public float[] Vx = new float[GroundMist.Side * GroundMist.Side];
    public float[] Vy = new float[GroundMist.Side * GroundMist.Side];
    public float[] Nx = new float[GroundMist.Side * GroundMist.Side];
    public float[] Ny = new float[GroundMist.Side * GroundMist.Side];
    public float[] Lift = new float[GroundMist.Side * GroundMist.Side];

    /// <summary>Whether any air moves, the columns it moves over, and its fastest speed; whether any mist stands thrown up.</summary>
    public bool Air, Lifted;
    public int Ax0, Ax1, Ay0, Ay1;
    public float AirTop;

    /// <summary>The columns a push reached, nearest first, how many, and the stamp marking them reached.</summary>
    public int[] Queue = new int[GroundMist.Side * GroundMist.Side];
    public int[] Mark = new int[GroundMist.Side * GroundMist.Side];
    public int Reached, Stamp;

    /// <summary>Interior area extent in whole metres (0 when no border extension applies), last tile table high-water
    /// and interior flag checked, and immediate border-ring blank tile mask (bit gx+1 of row gy+1).</summary>
    public int AreaW, AreaH;
    public int BorderTilesHigh = -1;
    public bool BorderInterior;
    public readonly ulong[] BlankRing = new ulong[FogVolume.MaskEdge + 2];
}

/// <summary>One floor face of the walkmesh, its three corners in world space, precomputed inverse determinant,
/// slope, world XY bounds, and whether it is open water.</summary>
internal readonly record struct MistFace(Vector3 A, Vector3 B, Vector3 C, float Inv, Vector2 Slope,
                                         float MinX, float MaxX, float MinY, float MaxY, bool Wet);

/// <summary>World-space 16x16 m chunk of pre-rasterized visual floor heights for O(1) column backing tests.</summary>
internal sealed class VisChunk
{
    private const int Cells = 16 * 16;
    private const float DupEps = 1e-3f;
    private const int MaxExtra = 16;
    private const float Tol = 1f;

    public readonly float[] Z0 = new float[Cells];
    public readonly float[] Z1 = new float[Cells];
    public readonly float[] MaxZ = new float[Cells];
    public Dictionary<int, List<float>>? Extra;

    public VisChunk()
    {
        Array.Fill(Z0, float.NaN);
        Array.Fill(Z1, float.NaN);
        Array.Fill(MaxZ, float.NaN);
    }

    public void Add(int ci, float z)
    {
        float m = MaxZ[ci];
        MaxZ[ci] = float.IsNaN(m) || z > m ? z : m;
        float z0 = Z0[ci];
        if (float.IsNaN(z0)) { Z0[ci] = z; return; }
        if (MathF.Abs(z - z0) <= DupEps) return;
        float z1 = Z1[ci];
        if (float.IsNaN(z1)) { Z1[ci] = z; return; }
        if (MathF.Abs(z - z1) <= DupEps) return;
        Dictionary<int, List<float>> extra = Extra ??= new Dictionary<int, List<float>>(4);
        if (!extra.TryGetValue(ci, out List<float>? list))
        {
            list = new List<float>(4) { z };
            extra[ci] = list;
            return;
        }
        if (list.Count >= MaxExtra) return;
        for (int i = 0; i < list.Count; i++)
            if (MathF.Abs(z - list[i]) <= DupEps) return;
        list.Add(z);
    }

    public bool IsBacked(int ci, float floor, bool wet)
    {
        if (wet)
        {
            float m = MaxZ[ci];
            if (!float.IsNaN(m) && m >= floor - Tol) return true;
        }
        float z0 = Z0[ci];
        if (!float.IsNaN(z0) && MathF.Abs(z0 - floor) <= Tol) return true;
        float z1 = Z1[ci];
        if (!float.IsNaN(z1) && MathF.Abs(z1 - floor) <= Tol) return true;
        if (Extra != null && Extra.TryGetValue(ci, out List<float>? list))
        {
            for (int i = 0; i < list.Count; i++)
                if (MathF.Abs(list[i] - floor) <= Tol) return true;
        }
        return false;
    }
}
