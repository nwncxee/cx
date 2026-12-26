using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Threading;

namespace CX.Alloy.Db;

/// <summary>The arena read back on the HOST, for consumers that want triangles rather than a draw -- the acoustic scene,
/// the tile proxies and the lightmap charter. It reads the arena's own mirrors, so it costs no readback, which the driver
/// would answer by waiting out the whole queued frame.</summary>
public static unsafe partial class MeshArena
{
    /// <summary>Copy one live range's CPU vertex mirror and index run (LOD-0, or coarsest available LOD when
    /// <paramref name="coarsestLod"/> is true) into caller-owned scratch arrays for geometry subdivision or slicing.
    /// When <paramref name="positionsOnly"/> is true, packs only XYZ positions (stride 3 floats) instead of full vertices.
    /// Returns false if the range is dead or empty.</summary>
    internal static bool CopyRangeMirror(int range, ref float[] verts, out int strideFloats, out int vertCount,
                                         ref ushort[] indices, out int idxCount, bool coarsestLod = false,
                                         bool positionsOnly = false)
    {
        strideFloats = vertCount = idxCount = 0;
        while (true)
        {
            Shape s;
            fixed (float* v = verts)
            fixed (ushort* i = indices)
                if (cxrs_arena_read(range, coarsestLod ? 1 : 0, positionsOnly ? 1 : 0, v, verts.Length, i, indices.Length, &s) == 0) return false;
            int floats = s.Verts * s.Stride;
            if (verts.Length >= floats && indices.Length >= s.Indices)
            {
                strideFloats = s.Stride; vertCount = s.Verts; idxCount = s.Indices;
                return true;
            }
            if (verts.Length < floats) verts = new float[Math.Max(floats, verts.Length * 2)];
            if (indices.Length < s.Indices) indices = new ushort[Math.Max(s.Indices, indices.Length * 2)];
        }
    }

    /// <summary>Snapshot one fine mesh into reusable local-space buffers. The caller validates
    /// individual triangle indices, transforms the vertices and filters outside the arena lock.</summary>
    internal static bool HostTriangles(int range, List<Vector3> positions, List<ushort> indices)
    {
        while (true)
        {
            Span<Vector3> xyz = CollectionsMarshal.AsSpan(positions);
            Span<ushort> idx = CollectionsMarshal.AsSpan(indices);
            Shape s;
            fixed (Vector3* v = xyz)
            fixed (ushort* i = idx)
                if (cxrs_arena_read(range, 0, 1, (float*)v, xyz.Length * 3, i, idx.Length, &s) == 0) return false;
            bool fits = xyz.Length >= s.Verts && idx.Length >= s.Indices;
            CollectionsMarshal.SetCount(positions, s.Verts);
            CollectionsMarshal.SetCount(indices, s.Indices);
            if (fits) return true;
        }
    }

    /// <summary>The shape of <paramref name="range"/>'s finest run, for a consumer that must size its
    /// own buffers before it copies -- <see cref="CX.Alloy.MeshChart"/>'s DB offer. False = nothing to chart
    /// (gone, charted already, skinned, or under a triangle).</summary>
    internal static bool HostMeshSize(int range, out int nv, out int ni, out ulong content, out uint gen, out Fmt fmt)
    {
        Shape s;
        Words w = default;
        bool there = cxrs_arena_chartable(range, &s) != 0 && cxrs_arena_words(range, &w) != 0;
        if (!there) { s = default; w = default; }
        nv = s.Verts; ni = s.Indices; content = w.Content; gen = w.Gen; fmt = s.Format;
        return there;
    }

    /// <summary>Copy that run's attributes out, densely: the arena's vertices are already range-local, so the
    /// indices come back as they are and the caller needs no remap. Spans must be at least the sizes
    /// <see cref="HostMeshSize"/> gave (<paramref name="uvSets"/> six floats a vertex, for a format that carries
    /// UV sets 1..3). <paramref name="room"/> takes how far each vertex may move, infinite where nothing is near, for who asks. A range that died between the calls answers false. Cold.</summary>
    internal static bool HostMeshCopy(int range, Span<float> pos, Span<float> nrm, Span<float> uv,
                                      Span<uint> tangent, Span<uint> paint, Span<ushort> idx, Span<float> uvSets, Span<float> room = default)
    {
        int verts = Math.Min(Math.Min(Math.Min(pos.Length, nrm.Length) / 3, uv.Length / 2), Math.Min(tangent.Length, paint.Length));
        fixed (float* p = pos, n = nrm, t = uv, sets = uvSets, far = room)
        fixed (uint* tan = tangent, col = paint)
        fixed (ushort* i = idx)
        {
            var to = new PartsOut
            {
                Positions = p, Normals = n, Uv = t, Tangents = tan, Paint = col, Sets = sets, Room = far, Indices = i,
                Verts = verts, SetVerts = uvSets.Length / 6, RoomVerts = room.Length, IndexCount = idx.Length,
            };
            return cxrs_arena_take_apart(range, &to) != 0;
        }
    }

    /// <summary>A bakeable part was seated on this range; <see cref="NextOfferable"/> hands it to the charter.</summary>
    internal static void WantBake(int range) => cxrs_arena_want_bake(range);

    /// <summary>The offer was made: this range is the charter's now, and no later frame re-offers it.
    /// <see cref="HostMeshSize"/> refuses a marked range, which is what keeps the DB offer once per mesh.</summary>
    internal static void MarkOffered(int range) => cxrs_arena_mark_offered(range);

    /// <summary>Let a later light census re-offer a mesh whose chart became unnecessary.
    /// A recycled range or a chart's own output must keep its current owner's marks.</summary>
    internal static void ReturnBakeOffer(int range, ulong signature) => cxrs_arena_return_offer(range, signature);

    /// <summary>Every offer mark goes back. The mark means "this range is the charter's already", which a world
    /// edge undoes: <see cref="CX.Alloy.MeshChart.Revoke"/> drops every chart entry, so a range that kept its mark
    /// would never be offered again and the next area would never chart. A CHARTED range keeps its mark -- it is
    /// the charter's own output, not an input to anything.</summary>
    internal static void ClearOfferMarks() => cxrs_arena_clear_offers();

    /// <summary>The next range the charter has not been offered, from <paramref name="cursor"/> onwards (the
    /// cursor advances past it and wraps to 0 when it runs out). -1 = none left this sweep. Offers run on the
    /// arena's creation edge, not the first draw: an area's geometry is in the arena while the loading screen is
    /// up, and the bake's hold is waiting for exactly those charts.</summary>
    internal static int NextOfferable(ref int cursor)
    {
        if (Volatile.Read(ref _head->Unoffered) <= 0) { cursor = 0; return -1; }
        fixed (int* c = &cursor) return cxrs_arena_next_offer(c);
    }
}
