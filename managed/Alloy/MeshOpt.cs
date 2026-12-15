using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// P/Invoke surface over vendored <c>meshoptimizer</c> (<c>native/cxmeshopt.cpp</c>, MIT):
/// post-transform vertex cache, pixel overdraw and vertex-fetch optimization, plus fast QEM and
/// spatial-grid sloppy LOD simplification with no 87k-triangle corner cap.
/// </summary>
internal static unsafe class MeshOpt
{
    /// <summary>Default overdraw optimizer threshold (5% max vertex-cache trade-off for better early-Z ordering).</summary>
    internal const float DefaultOverdrawThreshold = 1.05f;

    /// <summary>Minimum triangle count before LOD fallback tries topology-pruning / sloppy decimation.</summary>
    internal const int FoliageFallbackMinTris = 2000;

    /// <summary>Options bitmask matching <c>meshopt_Simplify*</c> in <c>meshoptimizer.h</c>.</summary>
    [Flags]
    internal enum SimplifyOptions : uint
    {
        None = 0,
        LockBorder = 1u << 0,
        Sparse = 1u << 1,
        ErrorAbsolute = 1u << 2,
        Prune = 1u << 3,
        Regularize = 1u << 4,
        Permissive = 1u << 5,
        RegularizeLight = 1u << 6,
        PreserveFolds = 1u << 7,
        ErrorClamped = 1u << 8,
    }

    [DllImport("cxmeshopt")]
    private static extern int cx_meshopt_optimize_indices(
        ushort* dst, ushort* src, uint idxCount, float* pos, uint vertCount, float overdrawThreshold);

    [DllImport("cxmeshopt")]
    private static extern int cx_meshopt_optimize_vertex_fetch(
        void* dstVerts,
        ushort* idx0, uint n0,
        ushort* idx1, uint n1,
        ushort* idx2, uint n2,
        void* srcVerts, uint vertCount, uint vertexStrideBytes);

    [DllImport("cxmeshopt")]
    private static extern uint cx_meshopt_simplify(
        ushort* idx, uint idxCount,
        float* pos, uint vertCount,
        float* uv,
        uint targetIdxCount, float targetError, uint options,
        ushort* outIdx, uint outCap, float* outError);

    [DllImport("cxmeshopt")]
    private static extern uint cx_meshopt_simplify_sloppy(
        ushort* idx, uint idxCount,
        float* pos, uint vertCount,
        uint targetIdxCount, float targetError,
        ushort* outIdx, uint outCap, float* outError);

    /// <summary>Optimize a 16-bit triangle index run in place for vertex cache and (when <paramref name="pos"/> is
    /// non-empty) pixel overdraw. Returns true on success; leaves <paramref name="indices"/> untouched on refusal.</summary>
    internal static bool OptimizeIndices(Span<ushort> indices, ReadOnlySpan<Vector3> pos,
                                         float overdrawThreshold = DefaultOverdrawThreshold)
    {
        if (indices.Length < 3 || (indices.Length % 3) != 0 || pos.IsEmpty || pos.Length > 65536)
            return false;
        fixed (ushort* ip = indices)
        fixed (Vector3* pp = pos)
            return cx_meshopt_optimize_indices(ip, ip, (uint)indices.Length,
                                               (float*)pp, (uint)pos.Length, overdrawThreshold) != 0;
    }

    /// <summary>Reorder interleaved static vertices into <paramref name="dstVerts"/> for vertex-fetch cache locality
    /// driven by <paramref name="idx0"/>, remapping <paramref name="idx0"/> (and optional LOD1/LOD2 runs) in place.</summary>
    internal static bool OptimizeVertexFetch(Span<float> dstVerts, ReadOnlySpan<float> srcVerts,
                                             int vertCount, int strideFloats,
                                             Span<ushort> idx0, Span<ushort> idx1 = default, Span<ushort> idx2 = default)
    {
        if (vertCount <= 0 || vertCount > 65536 || strideFloats <= 0 || idx0.Length < 3 || (idx0.Length % 3) != 0)
            return false;
        int need = vertCount * strideFloats;
        if (srcVerts.Length < need || dstVerts.Length < need)
            return false;
        fixed (float* dp = dstVerts, sp = srcVerts)
        fixed (ushort* p0 = idx0, p1 = idx1, p2 = idx2)
            return cx_meshopt_optimize_vertex_fetch(
                dp,
                p0, (uint)idx0.Length,
                idx1.IsEmpty ? null : p1, (uint)idx1.Length,
                idx2.IsEmpty ? null : p2, (uint)idx2.Length,
                sp, (uint)vertCount, (uint)(strideFloats * sizeof(float))) != 0;
    }

    /// <summary>Simplify <paramref name="idx"/> towards <paramref name="targetTris"/> using meshoptimizer QEM
    /// (attribute-aware when <paramref name="uv"/> matches <paramref name="pos"/>) and optimize the surviving
    /// indices for vertex cache + overdraw. Returns surviving index count (0 = failed or no reduction).</summary>
    internal static int Simplify(ReadOnlySpan<ushort> idx, ReadOnlySpan<Vector3> pos, ReadOnlySpan<Vector2> uv,
                                 int targetTris, float targetError, Span<ushort> outIdx,
                                 SimplifyOptions options = SimplifyOptions.ErrorClamped)
    {
        if (idx.Length < 6 || (idx.Length % 3) != 0 || pos.IsEmpty || pos.Length > 65536 || outIdx.Length < idx.Length)
            return 0;
        uint targetIdx = (uint)Math.Max(targetTris, 1) * 3u;
        ReadOnlySpan<Vector2> uvSpan = uv.Length == pos.Length ? uv : ReadOnlySpan<Vector2>.Empty;
        float err = 0f;
        fixed (ushort* ip = idx, op = outIdx)
        fixed (Vector3* pp = pos)
        fixed (Vector2* up = uvSpan)
        {
            uint got = cx_meshopt_simplify(ip, (uint)idx.Length, (float*)pp, (uint)pos.Length,
                                           uvSpan.IsEmpty ? null : (float*)up,
                                           targetIdx, targetError, (uint)options,
                                           op, (uint)outIdx.Length, &err);
            return got >= 3 && got < (uint)idx.Length && (got % 3u) == 0 ? (int)got : 0;
        }
    }

    /// <summary>Spatial-grid sloppy simplifier for disconnected leaf-card foliage soup at far LOD2 / shadow distance,
    /// followed by vertex-cache + overdraw optimization. Returns surviving index count (0 = failed or no reduction).</summary>
    internal static int SimplifySloppy(ReadOnlySpan<ushort> idx, ReadOnlySpan<Vector3> pos,
                                       int targetTris, float targetError, Span<ushort> outIdx)
    {
        if (idx.Length < 6 || (idx.Length % 3) != 0 || pos.IsEmpty || pos.Length > 65536 || outIdx.Length < idx.Length)
            return 0;
        uint targetIdx = (uint)Math.Max(targetTris, 1) * 3u;
        float err = 0f;
        fixed (ushort* ip = idx, op = outIdx)
        fixed (Vector3* pp = pos)
        {
            uint got = cx_meshopt_simplify_sloppy(ip, (uint)idx.Length, (float*)pp, (uint)pos.Length,
                                                  targetIdx, targetError,
                                                  op, (uint)outIdx.Length, &err);
            return got >= 3 && got < (uint)idx.Length && (got % 3u) == 0 ? (int)got : 0;
        }
    }

    /// <summary>Off-device self-check: index/fetch optimization preserves triangle geometry across LODs,
    /// &gt;87,381-tri meshes simplify cleanly (no corner cap), and disconnected leaf-card soup reduces.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        // 1. OptimizeIndices + OptimizeVertexFetch preserve triangle positions and multi-LOD validity.
        const int GridN = 10;
        int gv = GridN * GridN, gt = (GridN - 1) * (GridN - 1) * 2;
        var gPos = new Vector3[gv];
        var gVerts = new float[gv * 12];
        for (int y = 0; y < GridN; y++)
            for (int x = 0; x < GridN; x++)
            {
                int v = y * GridN + x;
                gPos[v] = new Vector3(x, y, 0.25f * MathF.Sin(x * 0.6f) * MathF.Cos(y * 0.6f));
                int o = v * 12;
                gVerts[o] = gPos[v].X; gVerts[o + 1] = gPos[v].Y; gVerts[o + 2] = gPos[v].Z;
                gVerts[o + 3] = 0f; gVerts[o + 4] = 0f; gVerts[o + 5] = 1f;
                gVerts[o + 6] = x / (float)(GridN - 1); gVerts[o + 7] = y / (float)(GridN - 1);
            }
        var gIdx = new ushort[gt * 3];
        int gi = 0;
        for (int y = 0; y < GridN - 1; y++)
            for (int x = 0; x < GridN - 1; x++)
            {
                int v = y * GridN + x;
                gIdx[gi++] = (ushort)v; gIdx[gi++] = (ushort)(v + 1); gIdx[gi++] = (ushort)(v + GridN);
                gIdx[gi++] = (ushort)(v + 1); gIdx[gi++] = (ushort)(v + GridN + 1); gIdx[gi++] = (ushort)(v + GridN);
            }
        var optIdx = (ushort[])gIdx.Clone();
        check.Expect(OptimizeIndices(optIdx, gPos), "OptimizeIndices failed on a valid grid");
        double sumBefore = TriCentroidSum(gIdx, gVerts, 12);
        double sumAfterOpt = TriCentroidSum(optIdx, gVerts, 12);
        check.Expect(Math.Abs(sumBefore - sumAfterOpt) < 1e-4, "OptimizeIndices altered triangle set");

        var lod1 = new ushort[gIdx.Length];
        int lod1N = Simplify(optIdx, gPos, ReadOnlySpan<Vector2>.Empty, gt / 2, 0.05f, lod1);
        check.Expect(lod1N > 0 && lod1N < gIdx.Length, $"Simplify failed to thin grid ({lod1N} of {gIdx.Length})");
        double lod1SumBefore = TriCentroidSum(lod1.AsSpan(0, lod1N), gVerts, 12);

        var dstVerts = new float[gVerts.Length];
        check.Expect(OptimizeVertexFetch(dstVerts, gVerts, gv, 12, optIdx, lod1.AsSpan(0, lod1N)),
                     "OptimizeVertexFetch failed on static grid + LOD1");
        double sumAfterFetch = TriCentroidSum(optIdx, dstVerts, 12);
        double lod1SumAfter = TriCentroidSum(lod1.AsSpan(0, lod1N), dstVerts, 12);
        check.Expect(Math.Abs(sumBefore - sumAfterFetch) < 1e-4, "OptimizeVertexFetch altered LOD0 geometry");
        check.Expect(Math.Abs(lod1SumBefore - lod1SumAfter) < 1e-4, "OptimizeVertexFetch broke LOD1 remapping");

        // 2. Regression fixture for the 87,381-tri corner ceiling: 216x216 grid = 46,656 verts, 92,450 tris (277,350 corners).
        const int BigN = 216;
        int bv = BigN * BigN, bt = (BigN - 1) * (BigN - 1) * 2;
        var bPos = new Vector3[bv];
        for (int y = 0; y < BigN; y++)
            for (int x = 0; x < BigN; x++)
            {
                int v = y * BigN + x;
                bPos[v] = new Vector3(x * 0.05f, y * 0.05f, 0.2f * MathF.Sin(x * 0.1f) * MathF.Cos(y * 0.1f));
            }
        var bIdx = new ushort[bt * 3];
        int bi = 0;
        for (int y = 0; y < BigN - 1; y++)
            for (int x = 0; x < BigN - 1; x++)
            {
                int v = y * BigN + x;
                bIdx[bi++] = (ushort)v; bIdx[bi++] = (ushort)(v + 1); bIdx[bi++] = (ushort)(v + BigN);
                bIdx[bi++] = (ushort)(v + 1); bIdx[bi++] = (ushort)(v + BigN + 1); bIdx[bi++] = (ushort)(v + BigN);
            }
        var bOut = new ushort[bIdx.Length];
        int bGot = MeshSimplify.Run(bIdx, bPos, bt / 2, MeshLod.Error1, bOut, MeshLod.MaxShift1);
        check.Expect(bIdx.Length > MeshSimplify.MaxCorners, "fixture must exceed legacy 87,381-tri MaxCorners ceiling");
        check.Expect(bGot > 0 && bGot <= bIdx.Length * 3 / 4,
                     $"92k-tri mesh was not simplified past legacy MaxCorners ceiling ({bGot / 3} of {bt} tris)");

        // 3. Disconnected leaf-card foliage soup: 1,500 isolated 2-tri quads (3,000 tris, every vertex an open corner).
        const int Cards = 1500;
        var cPos = new Vector3[Cards * 4];
        var cIdx = new ushort[Cards * 6];
        for (int c = 0; c < Cards; c++)
        {
            float cx = (c % 25) * 0.18f;
            float cy = ((c / 25) % 25) * 0.18f;
            float cz = (c / 625) * 0.25f;
            int v = c * 4;
            cPos[v] = new Vector3(cx, cy, cz);
            cPos[v + 1] = new Vector3(cx + 0.14f, cy, cz + 0.03f);
            cPos[v + 2] = new Vector3(cx, cy + 0.14f, cz + 0.05f);
            cPos[v + 3] = new Vector3(cx + 0.14f, cy + 0.14f, cz + 0.08f);
            int k = c * 6;
            cIdx[k] = (ushort)v; cIdx[k + 1] = (ushort)(v + 1); cIdx[k + 2] = (ushort)(v + 2);
            cIdx[k + 3] = (ushort)(v + 1); cIdx[k + 4] = (ushort)(v + 3); cIdx[k + 5] = (ushort)(v + 2);
        }
        var cOut = new ushort[cIdx.Length];
        int cPrune = Simplify(cIdx, cPos, ReadOnlySpan<Vector2>.Empty, Cards, 0.2f, cOut,
                              SimplifyOptions.Prune | SimplifyOptions.ErrorClamped);
        int cSloppy = SimplifySloppy(cIdx, cPos, Cards / 2, 0.3f, cOut);
        check.Expect((cPrune > 0 && cPrune < cIdx.Length) || (cSloppy > 0 && cSloppy < cIdx.Length),
                     $"disconnected leaf cards failed both Prune ({cPrune / 3}) and Sloppy ({cSloppy / 3})");

        log.Info(check.Ok ? "MeshOpt.SelfCheck: passed" : "MeshOpt.SelfCheck: FAILED");
        return check.Ok;
    }

    private static double TriCentroidSum(ReadOnlySpan<ushort> idx, ReadOnlySpan<float> verts, int stride)
    {
        double sum = 0.0;
        for (int i = 0; i + 2 < idx.Length; i += 3)
        {
            int a = idx[i] * stride, b = idx[i + 1] * stride, c = idx[i + 2] * stride;
            sum += (verts[a] + verts[b] + verts[c]) * 0.1
                 + (verts[a + 1] + verts[b + 1] + verts[c + 1]) * 0.3
                 + (verts[a + 2] + verts[b + 2] + verts[c + 2]) * 0.7;
        }
        return sum;
    }
}
