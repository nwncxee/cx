using System;
using System.Buffers;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

public static partial class TileBuild
{
    private const float StitchBoundaryEps = 0.03f;
    private const float StitchCoinEps = 0.02f;
    private const float StitchCoinEpsSq = StitchCoinEps * StitchCoinEps;
    private const float StitchEdgeEps = 0.03f;
    private const float StitchEdgeEpsSq = StitchEdgeEps * StitchEdgeEps;
    private const float StitchCosCrease = 0.5f;
    private const float StitchNormalChangeEpsSq = 1e-5f;
    private const float StitchBucketCellSize = 0.025f;

    private struct StitchedPart
    {
        internal int Recipe;
        internal uint Gen;
    }

    private struct BoundaryVert
    {
        internal int TileSlot;
        internal Vector3 WorldPos;
        internal Vector3 OrigWorldNrm;
        internal Vector3 Pass1WorldNrm;
        internal Vector3 FinalWorldNrm;
        internal bool MatchedPass1, WeldReady;
    }

    private struct BoundaryEdge
    {
        internal int B0;
        internal int B1;
        internal Vector3 MinB;
        internal Vector3 MaxB;
    }

    private struct CandidatePart
    {
        internal int Part;
        internal int TileSlot;
        internal ModelDef Model;
        internal int Node;
        internal MeshDef Mesh;
        internal Matrix4x4 World;
        internal Matrix4x4 InvWorldTranspose;
        internal Matrix4x4 WorldTranspose;
        internal int[] BoundaryVertIndex;
    }

    private sealed class StitchState
    {
        internal readonly Dictionary<(DbId Scene, int Gx, int Gy), byte> DirtyCells = new();
        internal readonly List<(DbId Scene, int Gx, int Gy)> DirtyQueue = new();
        internal readonly Dictionary<int, StitchedPart> Active = new();

        // Reusable per-StitchCell scratch storage (cleared after every cell so no ModelDef/MeshDef stays pinned).
        internal readonly List<CandidatePart> Parts = new();
        internal readonly List<BoundaryVert> BVerts = new();
        internal readonly List<int> NextVert = new();
        internal readonly Dictionary<long, int> Buckets = new();
        internal readonly ulong[] Rows = new ulong[2048];
        internal bool Indexed;
        internal bool BoundsActive;
        internal int BoxCount;
        internal Vector4[] Boxes = Array.Empty<Vector4>();
        internal readonly Dictionary<int, (Kept<Vector3> Source, Matrix4x4 World, int First)> BoxStart = new();
        internal readonly List<BoundaryEdge> NEdges = new();
        internal readonly List<BoundaryEdge> EdgeBounds = new();
        internal readonly Vector3[] TileAccum = new Vector3[9];
        internal readonly bool[] TileSeen = new bool[9];

        internal int PartsStitched, PartsReverted, VertsWelded, VertsConformed;
    }

    private static readonly StitchState _stitch = new();

    /// <summary>Queue tile <c>(scene, gx, gy)</c> and its existing 8 immediate neighbors for boundary-normal
    /// welding on the next <see cref="StitchDue"/> pump.</summary>
    private static void StitchMarkNeighborhood(DbId scene, int gx, int gy)
    {
        for (int dy = -1; dy <= 1; dy++)
            for (int dx = -1; dx <= 1; dx++)
            {
                int nx = gx + dx, ny = gy + dy;
                if (At(scene, nx, ny) < 0) continue;
                var key = (scene, nx, ny);
                if (_stitch.DirtyCells.TryAdd(key, 1)) _stitch.DirtyQueue.Add(key);
            }
    }

    /// <summary>Tile <paramref name="t"/> is about to die: retire its active stitched recipes before the part
    /// tree frees, unqueue its own cell, and mark live 8-neighbors so they re-weld or revert.</summary>
    private static void StitchDropTile(int t)
    {
        DbId obj = SceneDb.TileObj[t];
        if (SceneDb.Objects.Valid(obj))
        {
            int first = SceneDb.ObjPartFirst[obj.Index], count = SceneDb.ObjPartCount[obj.Index];
            for (int p = first; p < first + count; p++)
            {
                if (!_stitch.Active.Remove(p, out StitchedPart had)) continue;
                if (SceneDb.PartRecipe[p] == had.Recipe) DrawRecipe.Assign(p, -1);
                DrawRecipe.RetireDynamic(had.Recipe, had.Gen);
            }
        }

        DbId scene = SceneDb.TileScene[t];
        int gx = SceneDb.TileGridX[t], gy = SceneDb.TileGridY[t];
        _stitch.DirtyCells.Remove((scene, gx, gy));
        for (int dy = -1; dy <= 1; dy++)
            for (int dx = -1; dx <= 1; dx++)
            {
                if (dx == 0 && dy == 0) continue;
                int nx = gx + dx, ny = gy + dy;
                if (At(scene, nx, ny) < 0) continue;
                var key = (scene, nx, ny);
                if (_stitch.DirtyCells.TryAdd(key, 1)) _stitch.DirtyQueue.Add(key);
            }
    }

    private static void StitchClearScene(DbId scene)
    {
        for (int i = _stitch.DirtyQueue.Count - 1; i >= 0; i--)
        {
            var key = _stitch.DirtyQueue[i];
            if (key.Scene != scene) continue;
            _stitch.DirtyCells.Remove(key);
            _stitch.DirtyQueue.RemoveAt(i);
        }
    }

    private static void StitchClearAll()
    {
        _stitch.DirtyCells.Clear();
        _stitch.DirtyQueue.Clear();
        _stitch.Active.Clear();
    }

    private static void ResetStitchCounters()
    {
        _stitch.PartsStitched = 0;
        _stitch.PartsReverted = 0;
        _stitch.VertsWelded = 0;
        _stitch.VertsConformed = 0;
    }

    private static string StitchStats()
        => _stitch.PartsStitched == 0 && _stitch.PartsReverted == 0 && _stitch.Active.Count == 0
            ? ""
            : $", {_stitch.PartsStitched} stitched ({_stitch.Active.Count} live, {_stitch.PartsReverted} reverted, {_stitch.VertsWelded} welded, {_stitch.VertsConformed} T-joined)";

    internal static void DropForCheck(int t) => Drop(t);

    // Let successive rows share the weld while no world view can sample it.
    private static bool MissingNeighbor(DbId scene, int gx, int gy)
    {
        if ((uint)gx >= (uint)_gridW || (uint)gy >= (uint)_gridH) return false;
        for (int y = Math.Max(0, gy - 1); y <= Math.Min(gy + 1, _gridH - 1); y++)
            for (int x = Math.Max(0, gx - 1); x <= Math.Min(gx + 1, _gridW - 1); x++)
                if (At(scene, x, y) < 0) return true;
        return false;
    }

    /// <summary>Maximum number of viewless transition pumps a cell with missing neighbors may defer stitching.</summary>
    private const byte MaxNeighborDeferPumps = 7;

    internal static int PendingStitchesForCheck => _stitch.DirtyCells.Count;

    /// <summary>Only unobserved neighborhoods can wait. An auxiliary pass may still need its own tiles.</summary>
    internal static void StitchDue(bool waitForNeighbors = false, bool auxiliaryOnly = false)
    {
        if (_stitch.DirtyQueue.Count == 0) return;
        int kept = 0;
        _stitch.BoundsActive = _stitch.DirtyQueue.Count > 1;
        try
        {
            for (int i = 0; i < _stitch.DirtyQueue.Count; i++)
            {
                var key = _stitch.DirtyQueue[i];
                if (!_stitch.DirtyCells.Remove(key, out byte age)) continue;
                bool unseen = waitForNeighbors || (auxiliaryOnly && SceneDb.Scenes.Valid(key.Scene)
                    && SceneDb.SceneIsWorld[key.Scene.Index]);
                if (unseen && age < MaxNeighborDeferPumps && MissingNeighbor(key.Scene, key.Gx, key.Gy))
                {
                    _stitch.DirtyCells.Add(key, (byte)(age + 1));
                    _stitch.DirtyQueue[kept++] = key;
                    continue;
                }
                StitchCell(key.Scene, key.Gx, key.Gy);
            }
            _stitch.DirtyQueue.RemoveRange(kept, _stitch.DirtyQueue.Count - kept);
        }
        catch
        {
            _stitch.DirtyCells.Clear();
            _stitch.DirtyQueue.Clear();
            throw;
        }
        finally
        {
            _stitch.BoundsActive = false;
            ResetStitchBounds();
        }
    }

    private static void StitchCell(DbId scene, int gx, int gy)
    {
        int tCenter = At(scene, gx, gy);
        if (tCenter < 0) return;

        try
        {
            CollectCellNeighborhood(scene, gx, gy, tCenter, out int centerSlot, out int neighborTileCount,
                                    out float minX, out float maxX, out float minY, out float maxY);
            if (_stitch.Parts.Count == 0) return;

            if (neighborTileCount == 0)
            {
                RevertAllCenterParts(centerSlot);
                return;
            }

            if (_stitch.BVerts.Count == 0)
            {
                RevertAllCenterParts(centerSlot);
                return;
            }

            RunPass1CoincidentWeld(centerSlot);
            // Only unmatched centre vertices can consume a neighbour edge. A complete
            // weld needs no index walk, even on a dense nine-tile neighbourhood.
            for (int i = 0; i < _stitch.BVerts.Count; i++)
            {
                BoundaryVert v = _stitch.BVerts[i];
                if (v.TileSlot != centerSlot || v.MatchedPass1) continue;
                CollectNeighborBoundaryEdges(centerSlot, minX, maxX, minY, maxY);
                RunPass2TJunctionConform(centerSlot);
                break;
            }
            ApplyCenterPartNormals(centerSlot);
        }
        finally
        {
            foreach (CandidatePart part in _stitch.Parts)
                ReturnBoundaryIndex(part.BoundaryVertIndex);
            _stitch.Parts.Clear();
            _stitch.BVerts.Clear();
            _stitch.NextVert.Clear();
            _stitch.Buckets.Clear();
            _stitch.NEdges.Clear();
            _stitch.EdgeBounds.Clear();
        }
    }

    private static void CollectCellNeighborhood(DbId scene, int gx, int gy, int tCenter,
        out int centerSlot, out int neighborTileCount,
        out float minX, out float maxX, out float minY, out float maxY)
    {
        Vector3 cPos = SceneDb.TilePos[tCenter];
        minX = cPos.X - TileHalf;
        maxX = cPos.X + TileHalf;
        minY = cPos.Y - TileHalf;
        maxY = cPos.Y + TileHalf;

        centerSlot = -1;
        neighborTileCount = 0;

        // Walk the 3x3 grid in canonical (dy, dx) order so tileSlot ordering and float summation match across tiles.
        for (int dy = -1; dy <= 1; dy++)
        {
            for (int dx = -1; dx <= 1; dx++)
            {
                int slot = (dy + 1) * 3 + (dx + 1);
                int t;
                if (dx == 0 && dy == 0) t = tCenter;
                else if (!RustHost.P17DbStitchNeighborCoord(gx, gy, dx, dy, out int nx, out int ny)) continue;
                else t = At(scene, nx, ny);
                if (t < 0) continue;
                if (dx == 0 && dy == 0) centerSlot = slot;
                else neighborTileCount++;

                CollectTileCandidateParts(t, slot, minX, maxX, minY, maxY);
            }
        }
    }

    private static void CollectTileCandidateParts(int t, int tileSlot, float minX, float maxX, float minY, float maxY)
    {
        DbId obj = SceneDb.TileObj[t];
        if (!SceneDb.Objects.Valid(obj)) return;

        int first = SceneDb.ObjPartFirst[obj.Index], count = SceneDb.ObjPartCount[obj.Index];
        for (int p = first; p < first + count; p++)
        {
            if (!TryMakeCandidatePart(p, tileSlot, out CandidatePart cp)) continue;
            try
            {
                PopulateBoundaryVerts(ref cp, minX, maxX, minY, maxY);
                _stitch.Parts.Add(cp);
            }
            catch
            {
                ReturnBoundaryIndex(cp.BoundaryVertIndex);
                throw;
            }
        }
    }

    private static bool TryMakeCandidatePart(int p, int tileSlot, out CandidatePart cp)
    {
        cp = default;
        if (!SceneDb.Parts.LiveAt(p) || !SceneDb.PartEnabled[p] || SceneDb.PartMerged[p]) return false;
        if (SceneDb.PartKindOf[p] != PartKind.Mesh) return false;
        if (SceneDb.PartParent[p] >= 0 || SceneDb.PartAlpha[p] < 1f) return false;

        ModelDef? model = SceneDb.PartModel[p];
        int node = SceneDb.PartNode[p];
        if (model == null || (uint)node >= (uint)model.Nodes.Length) return false;
        NodeDef nd = model.Nodes[node];
        if (nd.Kind != NodeKind.TriMesh || nd.Skin != null || nd.Rig?.Skin != null) return false;

        MeshDef? mesh = SceneDb.PartMeshDef[p] ?? nd.Mesh;
        if (mesh == null || !mesh.Render || mesh.Positions.Length == 0 || mesh.Normals.Length != mesh.Positions.Length
            || mesh.Indices.Length < 3)
            return false;

        if (string.Equals(mesh.RenderHint, "water", StringComparison.OrdinalIgnoreCase)
            || string.Equals(mesh.RenderHint, "additive", StringComparison.OrdinalIgnoreCase))
            return false;

        Matrix4x4 world = SceneDb.PartWorld[p];
        if (MathF.Abs(world.GetDeterminant()) < 1e-8f || !Matrix4x4.Invert(world, out Matrix4x4 invWorld))
            return false;

        cp = new CandidatePart
        {
            Part = p,
            TileSlot = tileSlot,
            Model = model,
            Node = node,
            Mesh = mesh,
            World = world,
            InvWorldTranspose = Matrix4x4.Transpose(invWorld),
            WorldTranspose = Matrix4x4.Transpose(world),
            BoundaryVertIndex = Array.Empty<int>(),
        };
        return true;
    }

    private static void ReturnBoundaryIndex(int[] index)
    {
        if (index.Length != 0) ArrayPool<int>.Shared.Return(index);
    }

    // Neighbouring cells in a single pump inspect the same immutable parts.
    // These are exact world-coordinate bounds, not author-supplied MDL extents.
    // Drop all references before the pump returns, including on failure.
    private const int BoundRun = 64;
    private const int MaxBoxes = 32768;

    private static void ResetStitchBounds()
    {
        _stitch.BoxStart.Clear();
        _stitch.BoxCount = 0;
    }

    private static int StitchBounds(ref CandidatePart cp, Kept<Vector3> source)
    {
        StitchState s = _stitch;
        if (s.BoxStart.TryGetValue(cp.Part, out var item) &&
            ReferenceEquals(item.Source, source) && item.World == cp.World) return item.First;

        int count = 1 + (source.Length - 1) / BoundRun;
        if (count > MaxBoxes) return -1;
        if (s.BoxCount + count > MaxBoxes || s.BoxStart.Count >= 4096) ResetStitchBounds();
        int first = s.BoxCount;
        int needed = first + count;
        if (s.Boxes.Length < needed)
            Array.Resize(ref s.Boxes, Math.Min(MaxBoxes, Math.Max(needed, Math.Max(256, s.Boxes.Length * 2))));

        Matrix4x4 world = cp.World;
        for (int k = 0; k < count; k++)
        {
            int from = k * BoundRun, end = Math.Min(from + BoundRun, source.Length);
            Vector3 lo = new(float.PositiveInfinity), hi = new(float.NegativeInfinity);
            for (int i = from; i < end; i++)
            {
                Vector3 p = Vector3.Transform(source[i], world);
                // Invalid positions must never hide valid vertices later in this run.
                if (!Vector3.EqualsAll(p, p))
                {
                    lo = new(float.NegativeInfinity);
                    hi = new(float.PositiveInfinity);
                    break;
                }
                lo = Vector3.MinNative(lo, p);
                hi = Vector3.MaxNative(hi, p);
            }
            s.Boxes[first + k] = new Vector4(lo.X, lo.Y, hi.X, hi.Y);
        }
        s.BoxCount = needed;
        s.BoxStart[cp.Part] = (source, world, first);
        return first;
    }

    private static void PopulateBoundaryVerts(ref CandidatePart cp, float minX, float maxX, float minY, float maxY)
    {
        ReadOnlySpan<Vector3> positions = cp.Mesh.Positions;
        int n = positions.Length;
        float cx = (minX + maxX) * 0.5f, cy = (minY + maxY) * 0.5f;
        int first = n >= 2 * BoundRun && _stitch.BoundsActive ? StitchBounds(ref cp, cp.Mesh.Positions) : -1;
        if (first < 0)
        {
            CollectPerimeterRun(ref cp, cx, cy, 0, n);
            return;
        }

        int start = -1;
        for (int from = 0; from < n; from += BoundRun)
        {
            ref readonly Vector4 box = ref _stitch.Boxes[first + from / BoundRun];
            float left = box.X - cx, bottom = box.Y - cy, right = box.Z - cx, top = box.W - cy;
            // Keep runs in vertex order, joining adjacent survivors into one scan.
            const float outer = TileHalf + 2f * StitchBoundaryEps;
            const float inner = TileHalf - 2f * StitchBoundaryEps;
            if (left > outer || bottom > outer || right < -outer || top < -outer ||
                (left > -inner && bottom > -inner && right < inner && top < inner))
            {
                if (start >= 0) CollectPerimeterRun(ref cp, cx, cy, start, from);
                start = -1;
            }
            else if (start < 0) start = from;
        }
        if (start >= 0) CollectPerimeterRun(ref cp, cx, cy, start, n);
    }

    private static void CollectPerimeterRun(ref CandidatePart cp, float cx, float cy, int from, int end)
    {
        ReadOnlySpan<Vector3> positions = cp.Mesh.Positions;
        ReadOnlySpan<Vector3> normals = cp.Mesh.Normals;
        int n = positions.Length;
        Matrix4x4 world = cp.World;
        for (int v = from; v < end; v++)
        {
            Vector3 worldPos = Vector3.Transform(positions[v], world);
            if (!OnTilePerimeter(worldPos.X - cx, worldPos.Y - cy)) continue;
            if (normals[v].LengthSquared() < 1e-8f) continue;

            Vector3 worldNrm = SafeNormalize(Vector3.TransformNormal(normals[v], cp.InvWorldTranspose), Vector3.UnitZ);
            int bi = _stitch.BVerts.Count;
            // Most parts in a nine-tile neighborhood never touch this cell's perimeter.
            if (cp.BoundaryVertIndex.Length == 0)
            {
                cp.BoundaryVertIndex = ArrayPool<int>.Shared.Rent(n);
                cp.BoundaryVertIndex.AsSpan(0, n).Fill(-1);
            }
            cp.BoundaryVertIndex[v] = bi;
            _stitch.BVerts.Add(new BoundaryVert
            {
                TileSlot = cp.TileSlot,
                WorldPos = worldPos,
                OrigWorldNrm = worldNrm,
                Pass1WorldNrm = worldNrm,
                FinalWorldNrm = worldNrm,
            });

            long cell = CellKey3D(worldPos);
            _stitch.NextVert.Add(_stitch.Buckets.TryGetValue(cell, out int head) ? head : -1);
            _stitch.Buckets[cell] = bi;
        }
    }

    internal static bool OnTilePerimeter(float x, float y)
    {
        // A deliberately wider band than the exact Rust predicate keeps the rounding
        // boundary and all ambiguous/nonfinite inputs on the reference path.
        float outer = MathF.Max(MathF.Abs(x), MathF.Abs(y));
        if (outer < TileHalf - 2f * StitchBoundaryEps || outer > TileHalf + 2f * StitchBoundaryEps) return false;
        // Most border vertices sit exactly on the seam. An inner half-band
        // is strictly inside the reference tolerance on both axes.
        if (MathF.Abs(outer - TileHalf) <= 0.5f * StitchBoundaryEps) return true;
        return RustHost.P17DbStitchOnPerimeter(x, y, StitchBoundaryEps);
    }

    private static long CellKey3D(Vector3 p)
        => RustHost.P17DbStitchCellKey3D(p.X, p.Y, p.Z, StitchBucketCellSize);

    private static long QuantCellCoord(float v)
    {
        if (!float.IsFinite(v)) return 1L << 20;
        float biased = MathF.Floor(v / StitchBucketCellSize) + 1_048_576f;
        if (!float.IsFinite(biased)) return 1L << 20;
        if (biased < 0f) return 0L;
        if (biased > 2_097_151f) return 2_097_151L;
        return (long)biased;
    }

    // Same unsigned 21-bit lanes as stitch_cell_key_3d_i64. These 27 neighbour
    // lookups per boundary vertex only receive already quantized, biased coordinates.
    internal static long CellKey3DOffset(long baseIx, long baseIy, long baseIz)
        => (Math.Clamp(baseIx, 0L, 2_097_151L) << 42)
         | (Math.Clamp(baseIy, 0L, 2_097_151L) << 21)
         | Math.Clamp(baseIz, 0L, 2_097_151L);

    // A folded occupancy table can only add probes. The full key and all
    // geometric tests still decide matches in the original visit order.
    private static int RowKey(long cell)
        => ((int)((cell >> 21) & 2047) * 31 ^ (int)(cell & 2047)) & 2047;

    // The second pass reads neighbour normals only on edges that pass its distance tests.
    // Order is immaterial here: a weld reads the original normals, never another weld's output.
    private static void RunPass1CoincidentWeld(int centerSlot)
    {
        _stitch.Indexed = _stitch.BVerts.Count >= 96;
        if (_stitch.Indexed)
        {
            Array.Clear(_stitch.Rows);
            foreach (long cell in _stitch.Buckets.Keys)
                _stitch.Rows[RowKey(cell)] |= 1UL << (int)((cell >> 42) & 63);
        }
        List<BoundaryVert> bv = _stitch.BVerts;
        for (int bi = 0; bi < bv.Count; bi++)
            if (bv[bi].TileSlot == centerSlot) WeldBoundary(bi);
    }

    private static Vector3 WeldBoundary(int bi)
    {
        List<BoundaryVert> bv = _stitch.BVerts;
        BoundaryVert u = bv[bi];
        if (u.WeldReady) return u.Pass1WorldNrm;
        Vector3[] tileAccum = _stitch.TileAccum;
        bool[] tileSeen = _stitch.TileSeen;
        Array.Clear(tileSeen, 0, 9);
        tileAccum[u.TileSlot] = u.OrigWorldNrm;
        tileSeen[u.TileSlot] = true;
        bool matchedOtherTile = false;

        long baseIx = QuantCellCoord(u.WorldPos.X);
        long baseIy = QuantCellCoord(u.WorldPos.Y);
        long baseIz = QuantCellCoord(u.WorldPos.Z);

        for (long oz = -1; oz <= 1; oz++)
            for (long oy = -1; oy <= 1; oy++)
            {
                ulong occupied = _stitch.Indexed
                    ? _stitch.Rows[RowKey(CellKey3DOffset(0, baseIy + oy, baseIz + oz))]
                    : ulong.MaxValue;
                if (occupied == 0) continue;
                    for (long ox = -1; ox <= 1; ox++)
                    {
                        long cell = CellKey3DOffset(baseIx + ox, baseIy + oy, baseIz + oz);
                        if ((occupied & (1UL << (int)((cell >> 42) & 63))) == 0 ||
                            !_stitch.Buckets.TryGetValue(cell, out int bj))
                            continue;
                        for (; bj >= 0; bj = _stitch.NextVert[bj])
                        {
                            BoundaryVert v = bv[bj];
                            if (v.TileSlot == u.TileSlot) continue;
                            if (Vector3.DistanceSquared(u.WorldPos, v.WorldPos) > StitchCoinEpsSq) continue;
                            if (Vector3.Dot(u.OrigWorldNrm, v.OrigWorldNrm) < StitchCosCrease) continue;

                            if (!tileSeen[v.TileSlot])
                            {
                                tileAccum[v.TileSlot] = v.OrigWorldNrm;
                                tileSeen[v.TileSlot] = true;
                            }
                            else
                            {
                                tileAccum[v.TileSlot] += v.OrigWorldNrm;
                            }
                            matchedOtherTile = true;
                        }
                    }
            }

        if (matchedOtherTile)
        {
            Vector3 sum = Vector3.Zero;
            for (int s = 0; s < 9; s++)
                if (tileSeen[s]) sum += SafeNormalize(tileAccum[s], Vector3.Zero);
            u.Pass1WorldNrm = SafeNormalize(sum, u.OrigWorldNrm);
            u.FinalWorldNrm = u.Pass1WorldNrm;
            u.MatchedPass1 = true;
        }
        u.WeldReady = true;
        bv[bi] = u;
        return u.Pass1WorldNrm;
    }

    private static void CollectNeighborBoundaryEdges(int centerSlot, float minX, float maxX, float minY, float maxY)
    {
        List<BoundaryVert> bv = _stitch.BVerts;
        Vector3 epsVec = new(StitchEdgeEps);

        for (int i = 0; i < _stitch.Parts.Count; i++)
        {
            CandidatePart np = _stitch.Parts[i];
            if (np.TileSlot == centerSlot) continue;

            ReadOnlySpan<uint> indices = np.Mesh.Indices;
            int[] bIdx = np.BoundaryVertIndex;
            if (bIdx.Length == 0) continue;
            int vertices = np.Mesh.Positions.Length; // the rental can be longer than the mesh
            for (int k = 0; k + 2 < indices.Length; k += 3)
            {
                uint u0 = indices[k], u1 = indices[k + 1], u2 = indices[k + 2];
                if (u0 >= vertices || u1 >= vertices || u2 >= vertices) continue;
                int i0 = (int)u0, i1 = (int)u1, i2 = (int)u2;
                if (bIdx[i0] < 0 && bIdx[i1] < 0) continue;
                if (bIdx[i2] < 0 && (bIdx[i0] < 0 || bIdx[i1] < 0)) continue;
                TryAddNeighborEdge(bv, bIdx[i0], bIdx[i1], minX, maxX, minY, maxY, epsVec);
                TryAddNeighborEdge(bv, bIdx[i1], bIdx[i2], minX, maxX, minY, maxY, epsVec);
                TryAddNeighborEdge(bv, bIdx[i2], bIdx[i0], minX, maxX, minY, maxY, epsVec);
            }
        }
    }

    private static void TryAddNeighborEdge(List<BoundaryVert> bv, int b0, int b1,
        float minX, float maxX, float minY, float maxY, Vector3 epsVec)
    {
        if (b0 < 0 || b1 < 0) return;
        Vector3 p0 = bv[b0].WorldPos, p1 = bv[b1].WorldPos;
        if (Vector3.DistanceSquared(p0, p1) <= StitchCoinEpsSq) return;

        bool sameBorderLine =
            (MathF.Abs(p0.X - minX) <= StitchBoundaryEps && MathF.Abs(p1.X - minX) <= StitchBoundaryEps)
         || (MathF.Abs(p0.X - maxX) <= StitchBoundaryEps && MathF.Abs(p1.X - maxX) <= StitchBoundaryEps)
         || (MathF.Abs(p0.Y - minY) <= StitchBoundaryEps && MathF.Abs(p1.Y - minY) <= StitchBoundaryEps)
         || (MathF.Abs(p0.Y - maxY) <= StitchBoundaryEps && MathF.Abs(p1.Y - maxY) <= StitchBoundaryEps);
        if (!sameBorderLine) return;

        _stitch.NEdges.Add(new BoundaryEdge
        {
            B0 = b0,
            B1 = b1,
            MinB = Vector3.Min(p0, p1) - epsVec,
            MaxB = Vector3.Max(p0, p1) + epsVec,
        });
    }

    // Consecutive triangle edges are usually local. Reuse one conservative bound per
    // run of edges for every unmatched vertex. Keep the original iteration/tie order.
    private const int EdgeRun = 16;
    private static void BoundEdges(List<BoundaryEdge> edges, List<BoundaryEdge> bounds)
    {
        bounds.Clear();
        if (edges.Count < EdgeRun * 4) return;
        for (int first = 0; first < edges.Count; first += EdgeRun)
        {
            int end = Math.Min(first + EdgeRun, edges.Count);
            Vector3 lo = edges[first].MinB, hi = edges[first].MaxB;
            for (int k = first + 1; k < end; k++)
            {
                lo = Vector3.Min(lo, edges[k].MinB);
                hi = Vector3.Max(hi, edges[k].MaxB);
            }
            if (!Vector3.EqualsAll(lo, lo) || !Vector3.EqualsAll(hi, hi)) { bounds.Clear(); return; }
            bounds.Add(new BoundaryEdge { MinB = lo, MaxB = hi });
        }
    }

    private static void RunPass2TJunctionConform(int centerSlot)
    {
        if (_stitch.NEdges.Count == 0) return;
        List<BoundaryVert> bv = _stitch.BVerts;
        List<BoundaryEdge> edges = _stitch.NEdges;
        List<BoundaryEdge> bounds = _stitch.EdgeBounds;
        BoundEdges(edges, bounds);

        for (int bi = 0; bi < bv.Count; bi++)
        {
            BoundaryVert u = bv[bi];
            if (u.TileSlot != centerSlot || u.MatchedPass1) continue;

            float bestDistSq = StitchEdgeEpsSq;
            float bestDot = -2f;
            Vector3 bestN = u.FinalWorldNrm;
            bool conformed = false;

            Vector3 p = u.WorldPos;
            for (int ei = 0; ei < edges.Count; ei++)
            {
                if (bounds.Count != 0 && (ei & (EdgeRun - 1)) == 0)
                {
                    BoundaryEdge block = bounds[ei / EdgeRun];
                    if (p.X < block.MinB.X || p.X > block.MaxB.X || p.Y < block.MinB.Y || p.Y > block.MaxB.Y
                        || p.Z < block.MinB.Z || p.Z > block.MaxB.Z)
                    { ei += EdgeRun - 1; continue; }
                }
                BoundaryEdge e = edges[ei];
                if (p.X < e.MinB.X || p.X > e.MaxB.X || p.Y < e.MinB.Y || p.Y > e.MaxB.Y || p.Z < e.MinB.Z || p.Z > e.MaxB.Z)
                    continue;

                Vector3 a = bv[e.B0].WorldPos, b = bv[e.B1].WorldPos;
                if (Vector3.DistanceSquared(p, a) <= StitchCoinEpsSq || Vector3.DistanceSquared(p, b) <= StitchCoinEpsSq)
                    continue;

                Vector3 ab = b - a;
                float abLenSq = ab.LengthSquared();
                if (abLenSq < 1e-6f) continue;

                float s = Vector3.Dot(p - a, ab) / abLenSq;
                if (s <= 0f || s >= 1f) continue;

                float distSq = Vector3.DistanceSquared(p, a + ab * s);
                if (distSq > StitchEdgeEpsSq) continue;

                Vector3 nA = WeldBoundary(e.B0), nB = WeldBoundary(e.B1);
                if (Vector3.Dot(u.OrigWorldNrm, nA) < StitchCosCrease || Vector3.Dot(u.OrigWorldNrm, nB) < StitchCosCrease)
                    continue;

                Vector3 interpN = SafeNormalize(Vector3.Lerp(nA, nB, s), Vector3.UnitZ);
                float dot = Vector3.Dot(u.OrigWorldNrm, interpN);
                if (dot < StitchCosCrease) continue;

                if (distSq < bestDistSq - 1e-7f || (MathF.Abs(distSq - bestDistSq) <= 1e-7f && dot > bestDot))
                {
                    bestDistSq = distSq;
                    bestDot = dot;
                    bestN = interpN;
                    conformed = true;
                }
            }

            if (conformed)
            {
                u.FinalWorldNrm = bestN;
                bv[bi] = u;
            }
        }
    }

    private static void ApplyCenterPartNormals(int centerSlot)
    {
        List<BoundaryVert> bv = _stitch.BVerts;
        for (int i = 0; i < _stitch.Parts.Count; i++)
        {
            CandidatePart cp = _stitch.Parts[i];
            if (cp.TileSlot != centerSlot) continue;

            ReadOnlySpan<Vector3> origNormals = cp.Mesh.Normals;
            int[] bIdx = cp.BoundaryVertIndex;
            if (bIdx.Length == 0) { RevertPartIfActive(cp); continue; }
            Vector3[]? newNormals = null;
            int weldedHere = 0, conformedHere = 0;

            for (int v = 0; v < origNormals.Length; v++)
            {
                int bi = bIdx[v];
                if (bi < 0) continue;

                BoundaryVert u = bv[bi];
                Vector3 localN = SafeNormalize(Vector3.TransformNormal(u.FinalWorldNrm, cp.WorldTranspose), origNormals[v]);
                if (Vector3.DistanceSquared(localN, origNormals[v]) <= StitchNormalChangeEpsSq) continue;

                newNormals ??= origNormals.ToArray();
                newNormals[v] = localN;
                if (u.MatchedPass1) weldedHere++;
                else conformedHere++;
            }

            if (newNormals == null)
            {
                RevertPartIfActive(cp);
                continue;
            }

            bool hadActive = _stitch.Active.TryGetValue(cp.Part, out StitchedPart had);
            if (hadActive && SceneDb.PartRecipe[cp.Part] == had.Recipe
                && DrawRecipe.Mesh(had.Recipe) is MeshDef prevMesh && NormalsMatch(prevMesh.Normals, newNormals))
                continue;

            MeshDef stitched = cp.Mesh.Copy();
            stitched.Normals = newNormals;
            if (cp.Mesh.Tangents.Length == cp.Mesh.Positions.Length)
                stitched.Tangents = OrthogonalizeChangedTangents(cp.Mesh.Tangents, origNormals, newNormals, bIdx);

            int range = MeshArena.Acquire(stitched, null);
            if (range < 0) continue;

            if (hadActive
                && SceneDb.PartRecipe[cp.Part] == had.Recipe
                && DrawRecipe.Range(had.Recipe) == range)
            {
                // Identical stitched mesh to what this part already draws: drop extra ref and skip churn.
                MeshArena.Release(range);
                continue;
            }

            int dyn = DrawRecipe.InternDynamic(cp.Model, cp.Node, range,
                SceneDb.PartMtrOverride[cp.Part], SceneDb.PartMtr[cp.Part], meshOverride: stitched);
            if (dyn < 0)
            {
                MeshArena.Release(range);
                continue;
            }

            DrawRecipe.Assign(cp.Part, dyn);
            if (hadActive) DrawRecipe.RetireDynamic(had.Recipe, had.Gen);

            _stitch.Active[cp.Part] = new StitchedPart { Recipe = dyn, Gen = DrawRecipe.Gen(dyn) };
            MarkPartRecipeChanged(cp.Part);
            _stitch.PartsStitched++;
            _stitch.VertsWelded += weldedHere;
            _stitch.VertsConformed += conformedHere;
        }
    }

    private static bool NormalsMatch(ReadOnlySpan<Vector3> a, ReadOnlySpan<Vector3> b)
    {
        if (a.Length != b.Length) return false;
        for (int i = 0; i < a.Length; i++)
            if (Vector3.DistanceSquared(a[i], b[i]) > StitchNormalChangeEpsSq) return false;
        return true;
    }

    private static void MarkPartRecipeChanged(int part)
    {
        DbId obj = SceneDb.PartObj[part];
        if (SceneDb.PartSlot[part] >= 0
            || !SceneDb.Objects.Valid(obj)
            || (SceneDb.Objects.DirtyAt(obj.Index) & Dirty.Created) == 0)
            SceneDb.TouchPart(part, Dirty.Material);
    }

    private static Vector4[] OrthogonalizeChangedTangents(ReadOnlySpan<Vector4> origTangents, ReadOnlySpan<Vector3> origNormals,
        ReadOnlySpan<Vector3> newNormals, int[] bIdx)
    {
        Vector4[] tangents = origTangents.ToArray();
        for (int v = 0; v < origNormals.Length; v++)
        {
            if (bIdx[v] < 0 || newNormals[v] == origNormals[v]) continue;
            Vector4 t = origTangents[v];
            Vector3 n = newNormals[v];
            Vector3 tv = new(t.X, t.Y, t.Z);
            Vector3 ortho = tv - n * Vector3.Dot(n, tv);
            float lenSq = ortho.LengthSquared();
            if (lenSq > 1e-8f) ortho /= MathF.Sqrt(lenSq);
            else
            {
                Vector3 axis = MathF.Abs(n.Z) < 0.999f ? Vector3.UnitZ : Vector3.UnitX;
                ortho = Vector3.Normalize(Vector3.Cross(axis, n));
            }
            tangents[v] = new Vector4(ortho, t.W >= 0f ? 1f : -1f);
        }
        return tangents;
    }

    private static void RevertAllCenterParts(int centerSlot)
    {
        for (int i = 0; i < _stitch.Parts.Count; i++)
        {
            CandidatePart cp = _stitch.Parts[i];
            if (cp.TileSlot == centerSlot) RevertPartIfActive(cp);
        }
    }

    private static void RevertPartIfActive(CandidatePart cp)
    {
        if (!_stitch.Active.Remove(cp.Part, out StitchedPart had)) return;
        bool plan = SceneDb.PartMerged[cp.Part]
            || ((uint)cp.Node < (uint)cp.Model.Nodes.Length && !ReferenceEquals(cp.Mesh, cp.Model.Nodes[cp.Node].Mesh));
        int shared = SceneDb.PartMtrOverride[cp.Part]
            ? DrawRecipe.InternOverride(cp.Model, cp.Node, SceneDb.PartMtr[cp.Part], plan)
            : DrawRecipe.Intern(cp.Model, cp.Node, plan);
        DrawRecipe.Assign(cp.Part, shared);
        DrawRecipe.RetireDynamic(had.Recipe, had.Gen);
        MarkPartRecipeChanged(cp.Part);
        _stitch.PartsReverted++;
    }

    private static Vector3 SafeNormalize(Vector3 v, Vector3 fallback)
    {
        float lenSq = v.LengthSquared();
        return lenSq > 1e-8f ? v / MathF.Sqrt(lenSq) : fallback;
    }
}
