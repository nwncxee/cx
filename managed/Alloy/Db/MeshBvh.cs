using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Threading;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>One model-space BVH per distinct <see cref="MeshDef"/>, built once on the tree worker and shared by every
/// placement of that mesh. Immutable once built, so any thread may read it. A mesh that ships an <see cref="AabbDef"/>
/// keeps the file's own tree, because the engine walks exactly that; everything else gets a median-split tree.</summary>
public sealed unsafe partial class MeshBvh
{
    [DllImport("cxrs")]
    private static extern int cxrs_mesh_bvh_build(
        Vector3* positions, nuint posCount, int* faceVerts, nuint faceCount,
        Vector3* outBmin, Vector3* outBmax, int* outLeft, int* outStart, int* outCount, int* outOrder,
        nuint nodeCap, ulong* outDegraded);

    [DllImport("cxrs")]
    private static extern int cxrs_mesh_bvh_overlap(
        uint* bminRaw, uint* bmaxRaw, int* left, int* start, int* count, int* order,
        nuint nodes, nuint faceCount,
        float qloX, float qloY, float qloZ, float qhiX, float qhiY, float qhiZ,
        int* outFaces, nuint outCap, byte* outFull, ulong* outStackFull);

    /// <summary>Traversal stack depth for <see cref="Cast"/>; an overflow is counted (<see cref="StackFull"/>)
    /// rather than silently dropping a subtree.</summary>
    private const int MaxDepth = 128;
    /// <summary>A mesh past this face count is left untreed, and its cast walks every face after the box reject, as
    /// the engine's own linear walk does: past it a tree's arrays cost more memory than the walk costs time.</summary>
    public const int MaxFaces = 1 << 16;

    /// <summary>Node bounds, in the same model space as <see cref="MeshDef.Positions"/>.</summary>
    private Vector3[] _bmin = Array.Empty<Vector3>(), _bmax = Array.Empty<Vector3>();
    /// <summary>For an inner node, the left child's index (the right child is <c>left + 1</c>); -1 for a
    /// leaf, whose faces are <see cref="_order"/>[<c>start</c> .. <c>start + count</c>).</summary>
    private int[] _left = Array.Empty<int>(), _start = Array.Empty<int>(), _count = Array.Empty<int>();
    private int[] _order = Array.Empty<int>();
    private int _nodes;
    /// <summary>The managed thread id that built this tree.</summary>
    private int _builtBy;

    /// <summary>The mesh this tree indexes.</summary>
    public MeshDef Mesh { get; private set; } = null!;
    /// <summary>True when the tree is usable; false for a mesh with no faces or one past
    /// <see cref="MaxFaces"/>, which the caller tests linearly instead.</summary>
    public bool Usable => _nodes > 0;

    /// <summary>Filed trees, keyed on the <see cref="MeshDef"/> instance, which the model cache already keys on
    /// content: one tree per distinct mesh, shared by every placement. Read and written under the worker's gate.</summary>
    private static readonly Dictionary<MeshDef, MeshBvh> _cache = new(QueueCap);
    /// <summary>Usable trees filed this session, and faces across them: the census line that says whether the
    /// index is being shared or rebuilt.</summary>
    public static int Built => BuiltOnGame + BuiltOnWorker;
    /// <inheritdoc cref="Built"/>
    public static long BuiltFaces => Volatile.Read(ref _w.Faces);
    /// <summary>Meshes refused for <see cref="MaxFaces"/> -- a loud count, not a quiet hole.</summary>
    public static int Refused => Volatile.Read(ref _w.Refused);
    /// <summary>Nodes that became leaves because the node array was full, and traversals that could not push
    /// a child because the stack was. Both are "correct but slower" or "a missed face" respectively, so both
    /// are counted and reported rather than inferred.</summary>
    public static long Degraded, StackFull;

    /// <summary>Trees dropped by a model eviction.</summary>
    public static int Evicted => Volatile.Read(ref _w.Evicted);

    /// <summary>Faces plane-tested since boot -- the one unit the pick report counts, written on every arm
    /// (the BVH's leaves, the untreed linear walk and the MDL's own AABB tree alike).</summary>
    public static long FacesTested;

    /// <summary>Optimised from its first call on, as in the game: there a local ends with its last use, so a check sees what keeps
    /// the mesh's arrays.</summary>
    [MethodImpl(MethodImplOptions.AggressiveOptimization)]
    private void Build(MeshDef mesh)
    {
        Mesh = mesh;
        _builtBy = Environment.CurrentManagedThreadId;
        Kept<FaceDef> facesOf = mesh.Faces;
        ReadOnlySpan<FaceDef> faces = facesOf;
        int n = faces.Length;
        if (n == 0) return;
        if (n > MaxFaces) { Interlocked.Increment(ref _w.Refused); return; }

        var faceVerts = new int[n * 3];
        for (int i = 0; i < n; i++)
        {
            ref readonly FaceDef f = ref faces[i];
            int k = i * 3;
            faceVerts[k] = f.V0;
            faceVerts[k + 1] = f.V1;
            faceVerts[k + 2] = f.V2;
        }
        int cap = 2 * n + 2;
        _bmin = new Vector3[cap]; _bmax = new Vector3[cap];
        _left = new int[cap]; _start = new int[cap]; _count = new int[cap];
        _order = new int[n];
        ulong degraded = 0;
        int nodes;
        Kept<Vector3> positionsOf = mesh.Positions;
        int vertices = positionsOf.Length;
        fixed (Vector3* posPtr = positionsOf)
        fixed (int* fvPtr = faceVerts)
        fixed (Vector3* bminPtr = _bmin)
        fixed (Vector3* bmaxPtr = _bmax)
        fixed (int* leftPtr = _left)
        fixed (int* startPtr = _start)
        fixed (int* countPtr = _count)
        fixed (int* orderPtr = _order)
        {
            if (_w.Held && _builtBy == _w.WorkerId) Park(_w);
            nodes = cxrs_mesh_bvh_build(
                posPtr, (nuint)vertices, fvPtr, (nuint)n,
                bminPtr, bmaxPtr, leftPtr, startPtr, countPtr, orderPtr,
                (nuint)cap, &degraded);
        }
        GC.KeepAlive(facesOf);         // the tree worker runs beside the game, which frees what nobody holds
        GC.KeepAlive(positionsOf);
        if (nodes < 0) throw new IndexOutOfRangeException("MeshBvh: face vertex index out of range");
        _nodes = nodes;
        if (degraded > 0) Interlocked.Add(ref Degraded, (long)degraded);
    }

    /// <summary>Nearest face hit on the part-space segment <paramref name="from"/>-&gt;<paramref name="to"/>,
    /// with <paramref name="to"/> SHORTENED to the hit (the engine's own nearest-wins mechanism: every test
    /// downstream sees the shorter segment). <paramref name="scale"/> multiplies the mesh, matching
    /// <c>PartTriMesh::HitCheckGeom</c>'s scaled-vertex arm rather than dividing the ray. -1 for no hit.</summary>
    public int Cast(Vector3 from, ref Vector3 to, float scale, ulong surfaceMask, out Vector3 normal)
    {
        normal = default;
        int best = -1;
        if (!Usable) return Walk(Mesh, from, ref to, scale, surfaceMask, out normal);
        (Kept<FaceDef> facesOf, Kept<Vector3> positionsOf) = (Mesh.Faces, Mesh.Positions);
        ReadOnlySpan<FaceDef> faces = facesOf;
        ReadOnlySpan<Vector3> positions = positionsOf;
        Span<int> stack = stackalloc int[MaxDepth];
        int sp = 0;
        stack[sp++] = 0;
        while (sp > 0)
        {
            int node = stack[--sp];
            Vector3 lo = _bmin[node] * scale, hi = _bmax[node] * scale;
            if (!HitTest.BoxHit(from, to, lo, hi)) continue;
            if (_left[node] < 0)
            {
                for (int k = _start[node]; k < _start[node] + _count[node]; k++)
                    if (Face(faces, positions, _order[k], from, ref to, scale, surfaceMask, out Vector3 nn)) { best = _order[k]; normal = nn; }
            }
            else if (sp + 2 <= stack.Length)
            {
                // Far child first so the near one pops first: the segment is shortened at every hit, so a
                // near-to-far order is what makes the far subtree's box test reject instead of recurse.
                int near = Near(node, from, to), far = _left[node] + _left[node] + 1 - near;
                stack[sp++] = far; stack[sp++] = near;
            }
            else StackFull++;
        }
        GC.KeepAlive(facesOf);
        GC.KeepAlive(positionsOf);
        return best;
    }

    /// <summary>The segment cast against <paramref name="mesh"/>: through its tree once one is filed or built here, by a
    /// walk over every face while the worker holds it mid-build, so a pick never waits on the worker.</summary>
    public static int CastMesh(MeshDef mesh, Vector3 from, ref Vector3 to, float scale, ulong surfaceMask, out Vector3 normal)
    {
        MeshBvh? tree = For(mesh);
        if (tree != null) return tree.Cast(from, ref to, scale, surfaceMask, out normal);
        return Walk(mesh, from, ref to, scale, surfaceMask, out normal);
    }

    /// <summary>Nearest face hit by a walk over every face of <paramref name="mesh"/>, shortening the segment as
    /// <see cref="Cast"/> does; -1 for no hit.</summary>
    private static int Walk(MeshDef mesh, Vector3 from, ref Vector3 to, float scale, ulong surfaceMask, out Vector3 normal)
    {
        normal = default;
        int best = -1;
        (Kept<FaceDef> facesOf, Kept<Vector3> positionsOf) = (mesh.Faces, mesh.Positions);
        ReadOnlySpan<FaceDef> faces = facesOf;
        ReadOnlySpan<Vector3> positions = positionsOf;
        for (int i = 0; i < faces.Length; i++)
            if (Face(faces, positions, i, from, ref to, scale, surfaceMask, out Vector3 nn)) { best = i; normal = nn; }
        GC.KeepAlive(facesOf);
        GC.KeepAlive(positionsOf);
        return best;
    }

    /// <summary>Faces of <paramref name="mesh"/> whose boxes touch the mesh-space box <paramref name="lo"/>..
    /// <paramref name="hi"/>, into <paramref name="faces"/>: through its tree if one is already built, else by a walk
    /// over every face. Never builds one, so it is safe inside a frame. <paramref name="full"/> says faces were lost.</summary>
    public static int Overlap(MeshDef mesh, Vector3 lo, Vector3 hi, Span<int> faces, out bool full)
    {
        MeshBvh? tree;
        lock (_w.Gate) _cache.TryGetValue(mesh, out tree);
        if (tree != null && tree.Usable) return tree.Overlap(lo, hi, faces, out full);
        int n = 0;
        full = false;
        (Kept<FaceDef> facesOf, Kept<Vector3> positionsOf) = (mesh.Faces, mesh.Positions);
        ReadOnlySpan<FaceDef> all = facesOf;
        ReadOnlySpan<Vector3> positions = positionsOf;
        for (int i = 0; i < all.Length; i++)
        {
            ref readonly FaceDef f = ref all[i];
            if ((uint)f.V0 >= (uint)positions.Length || (uint)f.V1 >= (uint)positions.Length
                || (uint)f.V2 >= (uint)positions.Length) continue;
            Vector3 a = positions[f.V0], b = positions[f.V1], c = positions[f.V2];
            if (!Touch(Vector3.Min(a, Vector3.Min(b, c)), Vector3.Max(a, Vector3.Max(b, c)), lo, hi)) continue;
            if (n == faces.Length) { full = true; break; }
            faces[n++] = i;
        }
        GC.KeepAlive(facesOf);
        GC.KeepAlive(positionsOf);
        return n;
    }

    /// <summary>The tree's half of <see cref="Overlap(MeshDef, Vector3, Vector3, Span{int}, out bool)"/>: the faces
    /// of every leaf whose box touches the box, unfiltered.</summary>
    private int Overlap(Vector3 lo, Vector3 hi, Span<int> faces, out bool full)
    {
        byte fullByte = 0;
        ulong stackFull = 0;
        ReadOnlySpan<uint> bminRaw = MemoryMarshal.Cast<Vector3, uint>(_bmin.AsSpan(0, _nodes));
        ReadOnlySpan<uint> bmaxRaw = MemoryMarshal.Cast<Vector3, uint>(_bmax.AsSpan(0, _nodes));
        int n;
        fixed (uint* bminPtr = bminRaw)
        fixed (uint* bmaxPtr = bmaxRaw)
        fixed (int* leftPtr = _left)
        fixed (int* startPtr = _start)
        fixed (int* countPtr = _count)
        fixed (int* orderPtr = _order)
        fixed (int* outPtr = faces)
        {
            n = cxrs_mesh_bvh_overlap(
                bminPtr, bmaxPtr, leftPtr, startPtr, countPtr, orderPtr,
                (nuint)_nodes, (nuint)_order.Length,
                lo.X, lo.Y, lo.Z, hi.X, hi.Y, hi.Z,
                outPtr, (nuint)faces.Length, &fullByte, &stackFull);
        }
        if (stackFull > 0) StackFull += (long)stackFull;
        full = fullByte != 0;
        return n;
    }

    private static bool Touch(Vector3 alo, Vector3 ahi, Vector3 blo, Vector3 bhi)
        => alo.X <= bhi.X && ahi.X >= blo.X && alo.Y <= bhi.Y && ahi.Y >= blo.Y && alo.Z <= bhi.Z && ahi.Z >= blo.Z;

    /// <summary>Which child of <paramref name="node"/> the segment reaches first, by the squared distance
    /// from its origin to each child's box.</summary>
    private int Near(int node, Vector3 from, Vector3 to)
    {
        int l = _left[node];
        return Dist2(_bmin[l], _bmax[l], from) <= Dist2(_bmin[l + 1], _bmax[l + 1], from) ? l : l + 1;
    }

    private static float Dist2(Vector3 lo, Vector3 hi, Vector3 p)
    {
        Vector3 d = Vector3.Max(Vector3.Zero, Vector3.Max(lo - p, p - hi));
        return Vector3.Dot(d, d);
    }

    private static float Dist2(in AabbNode n, Vector3 p) => Dist2(n.BMin, n.BMax, p);

    private static bool Face(ReadOnlySpan<FaceDef> faces, ReadOnlySpan<Vector3> positions, int i, Vector3 from, ref Vector3 to, float scale, ulong surfaceMask, out Vector3 normal)
    {
        normal = default;
        ref readonly FaceDef f = ref faces[i];
        if ((surfaceMask >> (f.Surface & 63) & 1) == 0) return false;
        FacesTested++;
        Vector3 a = positions[f.V0] * scale, b = positions[f.V1] * scale, c = positions[f.V2] * scale;
        // The face's STORED plane, which is what the 7-argument polyhit takes (face+0 and face+0xc); scaling
        // the vertices scales the plane distance with them and leaves the normal alone.
        if (!HitTest.PolyHit(a, b, c, f.PlaneNormal, f.PlaneDistance * scale, from, ref to)) return false;
        normal = f.PlaneNormal;
        return true;
    }

    /// <summary>Walk an <see cref="AabbDef"/> -- the file's own tree, which is what the engine's
    /// <c>HitCheckAABBnode</c> walks for a <c>PartAABB</c> part. Front-to-back by the ray's sign on the split
    /// axis, with the segment shortened at every hit.</summary>
    public static int CastAabb(AabbDef tree, MeshDef mesh, Vector3 from, ref Vector3 to, float scale,
                              ulong surfaceMask, out Vector3 normal)
    {
        normal = default;
        int best = -1;
        (Kept<AabbNode> nodesOf, Kept<FaceDef> facesOf, Kept<Vector3> positionsOf) = (tree.Tree, mesh.Faces, mesh.Positions);
        ReadOnlySpan<AabbNode> nodes = nodesOf;
        ReadOnlySpan<FaceDef> faces = facesOf;
        ReadOnlySpan<Vector3> positions = positionsOf;
        if (nodes.Length == 0) return -1;
        Span<int> stack = stackalloc int[64];
        int sp = 0;
        stack[sp++] = 0;
        while (sp > 0)
        {
            int ni = stack[--sp];
            ref readonly AabbNode nd = ref nodes[ni];
            if (!HitTest.BoxHit(from, to, nd.BMin * scale, nd.BMax * scale)) continue;
            if (nd.Face >= 0)
            {
                if (nd.Face >= faces.Length) continue;
                ref readonly FaceDef f = ref faces[nd.Face];
                if ((surfaceMask >> (f.Surface & 63) & 1) == 0) continue;
                FacesTested++;
                Vector3 a = positions[f.V0] * scale, b = positions[f.V1] * scale, c = positions[f.V2] * scale;
                if (HitTest.PolyHit(a, b, c, f.PlaneNormal, f.PlaneDistance * scale, from, ref to))
                { best = nd.Face; normal = f.PlaneNormal; }
            }
            else if (sp + 2 <= stack.Length)
            {
                // The engine's HitCheckAABBnode @0x43da50 visits the child the ray's SIGN on the node's split
                // axis points at first (its mask at node+0x2c against the per-axis sign bits). Same order
                // here, from the children's own boxes, so the nearer subtree shortens the segment first.
                int l = nd.Left, rr = nd.Right;
                if (l >= 0 && rr >= 0)
                {
                    bool lNear = Dist2(nodes[l], from) <= Dist2(nodes[rr], from);
                    stack[sp++] = lNear ? rr : l;
                    stack[sp++] = lNear ? l : rr;
                }
                else if (l >= 0) stack[sp++] = l;
                else if (rr >= 0) stack[sp++] = rr;
            }
            else StackFull++;
        }
        GC.KeepAlive(nodesOf);
        GC.KeepAlive(facesOf);
        GC.KeepAlive(positionsOf);
        return best;
    }
}
