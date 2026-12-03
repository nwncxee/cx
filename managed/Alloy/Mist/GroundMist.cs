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

    /// <summary>The columns along each side of the field, one metre each.</summary>
    internal const int Side = 256;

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

    /// <summary>How many emitters one frame may feed; the rest that frame add nothing.</summary>
    internal const int MaxSources = 64;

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
            s.Tri.Add(new MistFace(Vector3.Transform(walk.Positions[f.V0], world), Vector3.Transform(walk.Positions[f.V1], world),
                                    Vector3.Transform(walk.Positions[f.V2], world), TileBuild.Water(f.Surface)));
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
            s.Pool.Add(new MistFace(a, b, c, true));
        }
        s.Stale = true;
    }

    /// <summary>The minimum |Z| share of a visual triangle's normal to count as floor/slope rather than a sheer wall,
    /// and the vertical tolerance between a column's walkmesh floor and its backing visual mesh, metres.</summary>
    private const float VisMinUp = 0.35f, VisTol = 1f;

    /// <summary>Take in one tile or static part's rendered visual mesh under <paramref name="world"/> so
    /// <see cref="PruneFloating"/> can reject floating chasm walkmesh faces that have no visual floor beneath them.</summary>
    internal static void TakeVisual(MeshDef mesh, Matrix4x4 world)
    {
        Vector3[] pos = mesh.Positions;
        if (pos.Length == 0 || (mesh.Indices.Length < 3 && mesh.Faces.Length == 0)) return;
        float minX = float.MaxValue, minY = float.MaxValue, maxX = float.MinValue, maxY = float.MinValue;
        for (int i = 0; i < pos.Length; i++)
        {
            Vector3 w = Vector3.Transform(pos[i], world);
            minX = MathF.Min(minX, w.X);
            minY = MathF.Min(minY, w.Y);
            maxX = MathF.Max(maxX, w.X);
            maxY = MathF.Max(maxY, w.Y);
        }
        GroundMistState s = _s;
        s.Vis.Add(new VisPart(mesh, world, new Vector2(minX, minY), new Vector2(maxX, maxY)));
        s.Stale = true;
    }

    /// <summary>Centre the field on the player's feet, laying the floor each column takes from the walkmesh.</summary>
    internal static void Follow(Vector3 feet)
    {
        GroundMistState s = _s;
        s.Player = new Vector2(feet.X, feet.Y);
        int ox = CornerFor(feet.X), oy = CornerFor(feet.Y);
        if (s.Laid && !s.Stale && ox == s.Ox && oy == s.Oy && MathF.Abs(feet.Z - s.FeetZ) < Relay) return;
        int oldX = s.Ox, oldY = s.Oy;
        bool had = s.Laid;
        s.Ox = ox; s.Oy = oy; s.FeetZ = feet.Z; s.Laid = true; s.Stale = false;
        LayFloors(s);
        Array.Clear(s.Spare);
        float area = s.AreaLevel;
        for (int y = 0; y < Side; y++)
            for (int x = 0; x < Side; x++)
            {
                int c = y * Side + x;
                if (float.IsNaN(s.Floor[c])) continue;
                int px = x + ox - oldX, py = y + oy - oldY, from = py * Side + px;
                s.Spare[c] = had && (uint)px < Side && (uint)py < Side ? s.Depth[from] : area;
            }
        (s.Depth, s.Spare) = (s.Spare, s.Depth);
        s.Gen++;
        s.Lays++;
    }

    /// <summary>Each column's floor: the highest face over its centre at or below the feet plus the headroom (or, when
    /// none lies that low, the lowest face above it), whether that face is water and the slope it climbs at; then how
    /// far each lies from the edge of its floor.</summary>
    private static void LayFloors(GroundMistState s)
    {
        Array.Fill(s.Floor, float.NaN);
        Array.Clear(s.Wet);
        Array.Clear(s.Gx);
        Array.Clear(s.Gy);
        Lay(s);
        LayEdges(s);
    }

    /// <summary>The steepest a column's floor is taken to climb, metres a metre: a face past it is a wall's foot, not ground.</summary>
    private const float MaxSlope = 4f;

    /// <summary>Lay each column's floor, preferring the highest face over its centre at or below the feet plus the
    /// headroom and falling back to the lowest face above when no lower floor exists, with that face's slope, and
    /// over each of its four quarters' centres; then fit its plane to its quarters.</summary>
    private static void Lay(GroundMistState s)
    {
        MemoryMarshal.CreateSpan(ref s.Fine[0, 0], s.Fine.Length).Fill(float.NaN);
        float top = s.FeetZ + Headroom;
        foreach ((Vector3 a, Vector3 b, Vector3 c, bool water) in s.Tri)
        {
            float det = (b.X - a.X) * (c.Y - a.Y) - (c.X - a.X) * (b.Y - a.Y);
            if (MathF.Abs(det) < 1e-8f) continue;
            float inv = 1f / det;
            if (!TrySlope(a, b, c, inv, water, out Vector2 slope)) continue;
            Raster(s, a, b, c, inv, 1, top, water, slope);
            Raster(s, a, b, c, inv, 2, top, water, slope);
        }
        foreach ((Vector3 a, Vector3 b, Vector3 c, _) in s.Pool)
        {
            float det = (b.X - a.X) * (c.Y - a.Y) - (c.X - a.X) * (b.Y - a.Y);
            if (MathF.Abs(det) < 1e-8f) continue;
            Raster(s, a, b, c, 1f / det, 1, top, true, Vector2.Zero, true);
            Raster(s, a, b, c, 1f / det, 2, top, true, Vector2.Zero, true);
        }
        for (int c = 0; c < Side * Side; c++) Fit(s, c);
        PruneFloating(s);
        ExtendBorder(s);
    }

    /// <summary>Drop walkmesh columns that sit over visual emptiness (for example, tileset chasms whose AABB leaves
    /// walkable stone floating in mid-air above a deep visual pit). No-op when no visual meshes were supplied.</summary>
    private static void PruneFloating(GroundMistState s)
    {
        if (s.Vis.Count == 0) return;
        Array.Clear(s.Backed);
        foreach (VisPart vp in s.Vis)
            ScanVisualPart(s, vp);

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

    /// <summary>Rasterize one visual part's floor-facing triangles into <see cref="GroundMistState.Backed"/> when its
    /// world bounds overlap any unbacked floored column.</summary>
    private static void ScanVisualPart(GroundMistState s, in VisPart vp)
    {
        int bx0 = Math.Max((int)MathF.Floor(vp.Min.X) - s.Ox, 0);
        int bx1 = Math.Min((int)MathF.Ceiling(vp.Max.X) - s.Ox, Side - 1);
        int by0 = Math.Max((int)MathF.Floor(vp.Min.Y) - s.Oy, 0);
        int by1 = Math.Min((int)MathF.Ceiling(vp.Max.Y) - s.Oy, Side - 1);
        if (!NeedsBacking(s, bx0, bx1, by0, by1)) return;

        Vector3[] pos = vp.Mesh.Positions;
        uint[] ix = vp.Mesh.Indices;
        if (ix.Length >= 3)
        {
            for (int i = 0; i + 2 < ix.Length; i += 3)
            {
                uint i0 = ix[i], i1 = ix[i + 1], i2 = ix[i + 2];
                if (i0 >= (uint)pos.Length || i1 >= (uint)pos.Length || i2 >= (uint)pos.Length) continue;
                MarkVisualTri(s, Vector3.Transform(pos[i0], vp.World), Vector3.Transform(pos[i1], vp.World),
                              Vector3.Transform(pos[i2], vp.World));
            }
            return;
        }
        foreach (FaceDef f in vp.Mesh.Faces)
        {
            if ((uint)f.V0 >= (uint)pos.Length || (uint)f.V1 >= (uint)pos.Length || (uint)f.V2 >= (uint)pos.Length) continue;
            MarkVisualTri(s, Vector3.Transform(pos[f.V0], vp.World), Vector3.Transform(pos[f.V1], vp.World),
                          Vector3.Transform(pos[f.V2], vp.World));
        }
    }

    /// <summary>True when at least one floored column in the clamped rectangle is not yet visually backed.</summary>
    private static bool NeedsBacking(GroundMistState s, int bx0, int bx1, int by0, int by1)
    {
        for (int y = by0; y <= by1; y++)
            for (int x = bx0; x <= bx1; x++)
            {
                int c = y * Side + x;
                if (!s.Backed[c] && !float.IsNaN(s.Floor[c])) return true;
            }
        return false;
    }

    /// <summary>Mark every floored column under non-sheer visual triangle a, b, c whose floor lies within
    /// <see cref="VisTol"/> of the triangle (or below an overhead water surface when the column is wet).</summary>
    private static void MarkVisualTri(GroundMistState s, Vector3 a, Vector3 b, Vector3 c)
    {
        Vector3 up = Vector3.Cross(b - a, c - a);
        float len = up.Length();
        if (len < 1e-8f || MathF.Abs(up.Z) < VisMinUp * len) return;
        float det = (b.X - a.X) * (c.Y - a.Y) - (c.X - a.X) * (b.Y - a.Y);
        if (MathF.Abs(det) < 1e-8f) return;
        float inv = 1f / det;
        int x0 = Math.Max((int)MathF.Floor(MathF.Min(a.X, MathF.Min(b.X, c.X)) - s.Ox), 0);
        int x1 = Math.Min((int)MathF.Ceiling(MathF.Max(a.X, MathF.Max(b.X, c.X)) - s.Ox), Side - 1);
        int y0 = Math.Max((int)MathF.Floor(MathF.Min(a.Y, MathF.Min(b.Y, c.Y)) - s.Oy), 0);
        int y1 = Math.Min((int)MathF.Ceiling(MathF.Max(a.Y, MathF.Max(b.Y, c.Y)) - s.Oy), Side - 1);
        for (int y = y0; y <= y1; y++)
            for (int x = x0; x <= x1; x++)
            {
                int at = y * Side + x;
                if (s.Backed[at]) continue;
                float floor = s.Floor[at];
                if (float.IsNaN(floor)) continue;
                float px = s.Ox + x + 0.5f - a.X, py = s.Oy + y + 0.5f - a.Y;
                float u = (px * (c.Y - a.Y) - (c.X - a.X) * py) * inv;
                float v = ((b.X - a.X) * py - px * (b.Y - a.Y)) * inv;
                const float Edge = -1e-4f;
                if (u < Edge || v < Edge || u + v > 1f - Edge) continue;
                float z = a.Z + u * (b.Z - a.Z) + v * (c.Z - a.Z);
                if (MathF.Abs(z - floor) <= VisTol || (s.Wet[at] && z >= floor - VisTol)) s.Backed[at] = true;
            }
    }

    /// <summary>Clear one pruned column and its four half-metre quarters back to unfloored.</summary>
    private static void ClearColumn(GroundMistState s, int c)
    {
        s.Floor[c] = float.NaN;
        s.Wet[c] = false;
        s.Gx[c] = 0f;
        s.Gy[c] = 0f;
        int fx = c % Side * 2, fy = c / Side * 2;
        s.Fine[fy, fx] = float.NaN;
        s.Fine[fy, fx + 1] = float.NaN;
        s.Fine[fy + 1, fx] = float.NaN;
        s.Fine[fy + 1, fx + 1] = float.NaN;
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
                int fx = x * 2, fy = y * 2;
                s.Fine[fy, fx] = z - 0.25f * gx - 0.25f * gy;
                s.Fine[fy, fx + 1] = z + 0.25f * gx - 0.25f * gy;
                s.Fine[fy + 1, fx] = z - 0.25f * gx + 0.25f * gy;
                s.Fine[fy + 1, fx + 1] = z + 0.25f * gx + 0.25f * gy;
            }
    }

    /// <summary>Raise each column (<paramref name="per"/> 1) or half-metre cell (2) whose centre face a, b, c lies over
    /// to the face's height there, a column taking whether it is <paramref name="water"/> and its <paramref name="slope"/>
    /// too; <paramref name="inv"/> is one over the face's doubled area across the ground. A <paramref name="surface"/>
    /// (water's) raises only what already has a floor beneath it.</summary>
    private static void Raster(GroundMistState s, Vector3 a, Vector3 b, Vector3 c, float inv, int per, float top, bool water, Vector2 slope,
                               bool surface = false)
    {
        int side = Side * per;
        float cell = 1f / per;
        int x0 = Math.Max((int)MathF.Floor((MathF.Min(a.X, MathF.Min(b.X, c.X)) - s.Ox) * per), 0);
        int x1 = Math.Min((int)MathF.Ceiling((MathF.Max(a.X, MathF.Max(b.X, c.X)) - s.Ox) * per), side - 1);
        int y0 = Math.Max((int)MathF.Floor((MathF.Min(a.Y, MathF.Min(b.Y, c.Y)) - s.Oy) * per), 0);
        int y1 = Math.Min((int)MathF.Ceiling((MathF.Max(a.Y, MathF.Max(b.Y, c.Y)) - s.Oy) * per), side - 1);
        for (int y = y0; y <= y1; y++)
            for (int x = x0; x <= x1; x++)
            {
                float px = s.Ox + (x + 0.5f) * cell - a.X, py = s.Oy + (y + 0.5f) * cell - a.Y;
                float u = (px * (c.Y - a.Y) - (c.X - a.X) * py) * inv;
                float v = ((b.X - a.X) * py - px * (b.Y - a.Y)) * inv;
                const float Edge = -1e-4f;
                if (u < Edge || v < Edge || u + v > 1f - Edge) continue;
                float z = a.Z + u * (b.Z - a.Z) + v * (c.Z - a.Z);
                if (per == 2)
                {
                    if (!surface || !float.IsNaN(s.Fine[y, x])) Raise(ref s.Fine[y, x], z, top, surface);
                    continue;
                }
                int at = y * side + x;
                if (surface && float.IsNaN(s.Floor[at]) || !Raise(ref s.Floor[at], z, top, surface)) continue;
                s.Wet[at] = water;
                (s.Gx[at], s.Gy[at]) = (slope.X, slope.Y);
            }
    }

    /// <summary>Fit column <paramref name="c"/>'s plane to the floors over its four quarters when all four are ground
    /// within <see cref="MaxStep"/> of its own: a flight of steps narrower than a column then climbs as the ramp it
    /// walks as. Otherwise clamp the single-face slope to twice the largest surviving quarter deviation (at most
    /// <see cref="MaxStep"/>) so a cliff-edge sliver cannot shoot above the plateau.</summary>
    private static void Fit(GroundMistState s, int c)
    {
        float f = s.Floor[c];
        if (float.IsNaN(f)) return;
        int x = c % Side * 2, y = c / Side * 2;
        float q00 = s.Fine[y, x], q10 = s.Fine[y, x + 1], q01 = s.Fine[y + 1, x], q11 = s.Fine[y + 1, x + 1];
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
        for (int y = 0; y < Side; y++)
            for (int x = 0; x < Side; x++)
            {
                int c = y * Side + x;
                s.Edge[c] = float.IsNaN(s.Floor[c]) ? 0f
                          : Open(s, c, x - 1, y) && Open(s, c, x + 1, y) && Open(s, c, x, y - 1) && Open(s, c, x, y + 1) ? EdgeReach : 0.5f;
            }
        const float Diagonal = 1.41421356f;
        for (int y = 0; y < Side; y++)
            for (int x = 0; x < Side; x++)
            {
                int c = y * Side + x;
                Nearer(s, c, x - 1, y, 1f); Nearer(s, c, x, y - 1, 1f); Nearer(s, c, x - 1, y - 1, Diagonal); Nearer(s, c, x + 1, y - 1, Diagonal);
            }
        for (int y = Side - 1; y >= 0; y--)
            for (int x = Side - 1; x >= 0; x--)
            {
                int c = y * Side + x;
                Nearer(s, c, x + 1, y, 1f); Nearer(s, c, x, y + 1, 1f); Nearer(s, c, x + 1, y + 1, Diagonal); Nearer(s, c, x - 1, y + 1, Diagonal);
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

    /// <summary>The area's fog, as its current palette sets it: the even floor of mist it lays, filled whole until the
    /// field steps. With the mist off it is only remembered, so the off state does no work.</summary>
    internal static void AreaFog(bool on, float amount)
    {
        GroundMistState s = _s;
        s.AreaLevel = on ? Math.Clamp(amount * DepthPerAmount, 0f, MaxArea) : 0f;
        s.Amount = on ? amount : 0f;
        if (s.Stepped || !AirScene.On()) return;
        for (int c = 0; c < s.Depth.Length; c++) s.Depth[c] = float.IsNaN(s.Floor[c]) ? 0f : s.AreaLevel;
        s.Any = s.AreaLevel > Trace;
        s.Over = false;
        s.Gen++;
    }

    /// <summary>Lay mist once: <paramref name="depth"/> metres over a disc of <paramref name="radius"/> at the
    /// floor below <paramref name="at"/>.</summary>
    internal static void Place(Vector3 at, float radius, float depth)
    {
        GroundMistState s = _s;
        if (!s.Laid || depth <= 0f) return;
        Disc(s, at, radius, s.Depth, depth, true);
        s.Any = s.Over = true;
        s.Gen++;
    }

    /// <summary>One frame of a mist emitter at <paramref name="at"/> reaching <paramref name="reach"/>: it fills the
    /// disc below it toward <see cref="SourceDepth"/> while it goes on feeding.</summary>
    internal static void Source(Vector3 at, float reach)
    {
        GroundMistState s = _s;
        if (s.Sources >= MaxSources) return;
        s.Source[s.Sources++] = new MistSource(at, Math.Clamp(reach, MinReach, MaxReach));
    }

    /// <summary>Into each floored column of the disc of <paramref name="radius"/> around <paramref name="at"/>, whose floor
    /// lies no higher than a metre over it: <paramref name="value"/> added to <paramref name="into"/>, or raised to.</summary>
    private static void Disc(GroundMistState s, Vector3 at, float radius, float[] into, float value, bool add)
    {
        int x0 = Math.Max((int)MathF.Floor(at.X - radius) - s.Ox, 0), x1 = Math.Min((int)MathF.Ceiling(at.X + radius) - s.Ox, Side - 1);
        int y0 = Math.Max((int)MathF.Floor(at.Y - radius) - s.Oy, 0), y1 = Math.Min((int)MathF.Ceiling(at.Y + radius) - s.Oy, Side - 1);
        float r2 = radius * radius;
        for (int y = y0; y <= y1; y++)
            for (int x = x0; x <= x1; x++)
            {
                float dx = s.Ox + x + 0.5f - at.X, dy = s.Oy + y + 0.5f - at.Y;
                int c = y * Side + x;
                if (dx * dx + dy * dy > r2 || float.IsNaN(s.Floor[c]) || s.Floor[c] > at.Z + 1f) continue;
                into[c] = add ? into[c] + value : MathF.Max(into[c], value);
            }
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
        Array.Fill(s.Target, s.AreaLevel);
        for (int i = 0; i < sources; i++)
        {
            MistSource src = s.Source[i];
            Disc(s, src.At, src.Reach, s.Target, SourceDepth, false);
        }
        float up = 1f - MathF.Exp(-dt / RiseTau), down = 1f - MathF.Exp(-dt / SettleTau);
        bool moved = false;
        for (int c = 0; c < s.Depth.Length; c++)
        {
            float d = s.Depth[c], t = s.Target[c];
            float e = float.IsNaN(s.Floor[c]) ? 0f : d + (t - d) * (d < t ? up : down);
            if (e < Trace) e = 0f;
            moved |= e != d;
            s.Depth[c] = e;
        }
        moved |= Flow(s, dt);
        moved |= Drift(s, dt, wind);
        moved |= Air(s, dt);
        bool any = false, over = false;
        for (int c = 0; c < s.Depth.Length; c++)
        {
            if (s.Depth[c] < Trace) s.Depth[c] = 0f;
            any |= s.Depth[c] > 0f;
            over |= s.Depth[c] > s.AreaLevel + Trace;
        }
        (s.Any, s.Over) = (any, over);
        if (moved) s.Gen++;
    }

    /// <summary>One step of mist running downhill: each column sends each linked neighbour it stands above a share of the
    /// difference, by its depth, every share scaled back so no column sends more than it holds. Mass is kept; true if any moved.</summary>
    private static bool Flow(GroundMistState s, float dt)
    {
        bool sent = false;
        float[] depth = s.Depth, scale = s.Spare, next = s.Target;
        float rate = FlowRate * dt;
        for (int y = 0; y < Side; y++)
            for (int x = 0; x < Side; x++)
            {
                int c = y * Side + x;
                float d = depth[c];
                if (d <= 0f) continue;
                float send = Send(s, c, x - 1, y, rate) + Send(s, c, x + 1, y, rate) + Send(s, c, x, y - 1, rate) + Send(s, c, x, y + 1, rate);
                scale[c] = send > d ? d / send : 1f;
                sent |= send > 0f;
                next[c] = d - MathF.Min(send, d);
            }
        for (int y = 0; y < Side; y++)
            for (int x = 0; x < Side; x++)
            {
                int c = y * Side + x;
                if (depth[c] <= 0f) next[c] = 0f;
                next[c] += Take(s, c, x - 1, y, rate) + Take(s, c, x + 1, y, rate) + Take(s, c, x, y - 1, rate) + Take(s, c, x, y + 1, rate);
            }
        (s.Depth, s.Target) = (next, depth);
        return sent;
    }

    /// <summary>One step of the area's wind carrying mist, in metres a second: each column sends its downwind neighbours a
    /// share by the wind's speed, none into a wall or across a step, and past the field's edge the area's floor blows in.</summary>
    private static bool Drift(GroundMistState s, float dt, Vector2 wind)
    {
        if (wind == Vector2.Zero || LiesStill()) return false;
        float fx = MathF.Min(MathF.Abs(wind.X) * dt, MaxShare), fy = MathF.Min(MathF.Abs(wind.Y) * dt, MaxShare);
        int sx = wind.X < 0f ? -1 : 1, sy = wind.Y < 0f ? -1 : 1;
        float[] depth = s.Depth, next = s.Target;
        bool sent = false;
        for (int y = 0; y < Side; y++)
            for (int x = 0; x < Side; x++)
            {
                int c = y * Side + x;
                if (float.IsNaN(s.Floor[c])) { next[c] = 0f; continue; }
                float d = depth[c];
                float e = d - Blown(s, c, x + sx, y, fx * d) - Blown(s, c, x, y + sy, fy * d)
                            + BlownIn(s, c, x - sx, y, fx) + BlownIn(s, c, x, y - sy, fy);
                sent |= e != d;
                next[c] = e;
            }
        (s.Depth, s.Target) = (next, depth);
        return sent;
    }

    /// <summary>What column <paramref name="c"/> loses to its downwind neighbour at (<paramref name="x"/>, <paramref name="y"/>):
    /// <paramref name="share"/> past the field's edge or across a linked edge, none into a wall or over a step.</summary>
    private static float Blown(GroundMistState s, int c, int x, int y, float share)
        => (uint)x >= Side || (uint)y >= Side || Linked(s, c, y * Side + x) ? share : 0f;

    /// <summary>What column <paramref name="c"/> gains from its upwind neighbour at (<paramref name="x"/>, <paramref name="y"/>):
    /// <paramref name="share"/> of that neighbour's depth, or of the area's floor past the field's edge.</summary>
    private static float BlownIn(GroundMistState s, int c, int x, int y, float share)
    {
        if ((uint)x >= Side || (uint)y >= Side) return share * s.AreaLevel;
        int from = y * Side + x;
        return Linked(s, c, from) ? share * s.Depth[from] : 0f;
    }

    /// <summary>Whether mist crosses between columns <paramref name="a"/> and <paramref name="b"/>: both floored, and their
    /// floors, each run along its own slope to the point between them, a step of at most <see cref="MaxStep"/> apart.</summary>
    private static bool Linked(GroundMistState s, int a, int b)
    {
        int dx = b % Side - a % Side, dy = b / Side - a / Side;
        float half = 0.5f * (s.Gx[a] * dx + s.Gy[a] * dy), other = 0.5f * (s.Gx[b] * dx + s.Gy[b] * dy);
        return MathF.Abs(s.Floor[a] + half - (s.Floor[b] - other)) <= MaxStep;
    }

    /// <summary>The share column <paramref name="c"/> would send to its neighbour at (<paramref name="x"/>, <paramref name="y"/>):
    /// none past the field, to a column with no floor, across a step higher than <see cref="MaxStep"/>, or uphill.</summary>
    private static float Send(GroundMistState s, int c, int x, int y, float rate)
    {
        if ((uint)x >= Side || (uint)y >= Side) return 0f;
        int to = y * Side + x;
        if (!Linked(s, c, to)) return 0f;
        float drop = SlopeGain * (s.Floor[c] - s.Floor[to]) + s.Depth[c] - s.Depth[to];
        return drop > 0f ? MathF.Min(rate * s.Depth[c], MaxShare) * drop : 0f;
    }

    /// <summary>What column <paramref name="c"/> takes from its neighbour at (<paramref name="x"/>, <paramref name="y"/>): that
    /// neighbour's share toward it, scaled as the neighbour's own sending was.</summary>
    private static float Take(GroundMistState s, int c, int x, int y, float rate)
    {
        if ((uint)x >= Side || (uint)y >= Side) return 0f;
        int from = y * Side + x;
        return s.Depth[from] > 0f ? Send(s, from, c % Side, c / Side, rate) * s.Spare[from] : 0f;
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
        if (weight <= 0f) return true;
        float share = taken / weight;
        for (int i = 0; i < s.Reached; i++)
        {
            int c = s.Queue[i];
            float dx = s.Ox + c % Side + 0.5f - centre.X, dy = s.Oy + c / Side + 0.5f - centre.Y, r2 = dx * dx + dy * dy;
            if (r2 <= clear * clear) s.Depth[c] -= s.Depth[c] * take;
            else if (r2 <= wake * wake && dx * ahead.X + dy * ahead.Y >= 0f) s.Depth[c] += share * (1f + ragged * lobes.Of(MathF.Atan2(dy, dx)));
        }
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
        while (head < n)
        {
            int c = s.Queue[head++], x = c % Side, y = c / Side;
            for (int k = 0; k < 4; k++)
            {
                int nx = x + (k == 0 ? -1 : k == 1 ? 1 : 0), ny = y + (k == 2 ? -1 : k == 3 ? 1 : 0);
                if ((uint)nx >= Side || (uint)ny >= Side) continue;
                int to = ny * Side + nx;
                if (s.Mark[to] == stamp) continue;
                float dx = s.Ox + nx + 0.5f - centre.X, dy = s.Oy + ny + 0.5f - centre.Y;
                if (dx * dx + dy * dy > r2 || !Linked(s, c, to)) continue;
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
        return (uint)fx < Side * 2 && (uint)fy < Side * 2 ? s.Fine[fy, fx] : float.NaN;
    }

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

    /// <summary>Does the field hold mist this frame: the air on and an area that lays some? It marks the packed field as
    /// showing and fills each column's mist depth there.</summary>
    internal static bool Shows() => AirScene.On() && _s.Any;

    /// <summary>A fresh field: the old area's mist and walkmesh go, and its generation runs on, so the next upload always sends.</summary>
    internal static void Reset() => _s = new GroundMistState { Gen = _s.Gen + 1, Lays = _s.Lays + 1 };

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

    /// <summary>Rendered visual tile/static meshes with world-XY bounds, used to verify walkmesh floors.</summary>
    public readonly List<VisPart> Vis = new(256);

    /// <summary>Per column, whether a visual mesh backs its walkmesh floor.</summary>
    public readonly bool[] Backed = new bool[GroundMist.Side * GroundMist.Side];

    /// <summary>Per scene part, whether its water was taken in; and the frame the parts were last looked over for water.</summary>
    public readonly bool[] Watered = new bool[SceneDb.MaxParts];
    public int WaterSeq = int.MinValue;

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
    /// nearest edge of its floor, metres (0 for none).</summary>
    public readonly float[] Gx = new float[GroundMist.Side * GroundMist.Side];
    public readonly float[] Gy = new float[GroundMist.Side * GroundMist.Side];
    public readonly float[] Edge = new float[GroundMist.Side * GroundMist.Side];

    /// <summary>Per half-metre cell, by row then column from the corner, the floor over its centre (NaN for none): what
    /// each column's plane is fitted to.</summary>
    public readonly float[,] Fine = new float[GroundMist.Side * 2, GroundMist.Side * 2];

    /// <summary>Per column, whether its floor is open water.</summary>
    public readonly bool[] Wet = new bool[GroundMist.Side * GroundMist.Side];

    /// <summary>The depth the area's fog lays.</summary>
    public float AreaLevel;

    /// <summary>The area's fog amount as its palette sets it, 0 with the area's fog off.</summary>
    public float Amount;

    /// <summary>The air's upload generation the field last folded into its own.</summary>
    public int AirGen = int.MinValue;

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

/// <summary>One floor face of the walkmesh, its three corners in world space, and whether it is open water.</summary>
internal readonly record struct MistFace(Vector3 A, Vector3 B, Vector3 C, bool Wet);

/// <summary>One rendered visual mesh part and its cached world-space XY bounds.</summary>
internal readonly record struct VisPart(MeshDef Mesh, Matrix4x4 World, Vector2 Min, Vector2 Max);
