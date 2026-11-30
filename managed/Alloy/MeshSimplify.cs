using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Quadric-error-metric edge collapse over one index range, implemented in the verified Rust core (<c>cxrs</c>).
/// Reindexes only -- borders and seams stay locked so attributes survive.
/// </summary>
internal static unsafe class MeshSimplify
{
    /// <summary>Indices are <c>GL_UNSIGNED_SHORT</c> everywhere in Alloy, so one part cannot address more.</summary>
    internal const int MaxVerts = 1 << 16;
    /// <summary>Corner ceiling per part: a part past it is left alone rather than allocating from content.</summary>
    internal const int MaxCorners = 1 << 18;
    /// <summary>The farthest (world units) a collapse may move a surface, whatever the mesh's size.</summary>
    internal const double MaxShift = 0.02;

    [DllImport("cxrs")]
    private static extern int cxrs_mesh_simplify(
        ushort* idx, nuint idxLen, Vector3* pos, nuint posLen,
        int targetTris, float errorLimit, ushort* outIdx, nuint outLen, double maxShift);

    /// <summary>Simplify <paramref name="idx"/> towards <paramref name="targetTris"/> triangles and write the
    /// survivors to <paramref name="outIdx"/>. 0 = no useful reduction.</summary>
    internal static int Run(ReadOnlySpan<ushort> idx, ReadOnlySpan<Vector3> pos,
                            int targetTris, float errorLimit, ushort[] outIdx, double maxShift = MaxShift)
    {
        if (outIdx == null) return 0;
        fixed (ushort* ip = idx, op = outIdx)
        fixed (Vector3* pp = pos)
            return cxrs_mesh_simplify(ip, (nuint)idx.Length, pp, (nuint)pos.Length,
                                      targetTris, errorLimit, op, (nuint)outIdx.Length, maxShift);
    }

    /// <summary>Off-device: a subdivided grid simplifies to fewer non-degenerate in-range triangles; an all-border
    /// grid and a zero error budget refuse collapses; a large wall keeps a 0.3-unit recess under <see cref="MaxShift"/>.</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        Quadric zPlane = default;
        zPlane.Add(new TriPlane(0d, 0d, 1d, -2d));
        double one = zPlane.At(5d, 7d, 3d);
        check.Expect(Math.Abs(one - 1d) < 1e-12d, $"a quadric crossed its lanes: {one} one unit from its plane");
        Quadric xPlane = default;
        xPlane.Add(new TriPlane(1d, 0d, 0d, -1d));
        double both = Quadric.Sum(in zPlane, in xPlane).At(3d, 0d, 4d);
        check.Expect(Math.Abs(both - 8d) < 1e-12d, $"two quadrics did not sum field by field: {both}, not 4 + 4");
        zPlane.Add(in xPlane);
        double folded = zPlane.At(3d, 0d, 4d);
        check.Expect(Math.Abs(folded - 8d) < 1e-12d,
                     $"folding a quadric in place scores {folded}, not the 4 + 4 the pair summed to");

        var run = new ushort[] { 10, 11, 12, 20, 21, 22, 30, 31, 32 };
        var runTris = MemoryMarshal.Cast<ushort, TriCorners>(run.AsSpan());
        check.Expect(runTris.Length == 3, $"a nine-index run read as {runTris.Length} triangles, not three");
        check.Expect(runTris[1].A == 20 && runTris[1].B == 21 && runTris[1].C == 22,
                     $"the second triangle of a run is {runTris[1]}, not its second three indices");

        const int N = 12;
        int verts = N * N, tris = (N - 1) * (N - 1) * 2;
        var pos = new Vector3[verts];
        for (int y = 0; y < N; y++)
            for (int x = 0; x < N; x++)
            {
                int v = y * N + x;
                pos[v] = new Vector3(x, y, 0.35f * MathF.Sin(x * 0.5f) * MathF.Cos(y * 0.5f));
            }
        var idx = new ushort[tris * 3];
        int n = 0;
        for (int y = 0; y < N - 1; y++)
            for (int x = 0; x < N - 1; x++)
            {
                int v = y * N + x;
                idx[n++] = (ushort)v; idx[n++] = (ushort)(v + 1); idx[n++] = (ushort)(v + N);
                idx[n++] = (ushort)(v + 1); idx[n++] = (ushort)(v + N + 1); idx[n++] = (ushort)(v + N);
            }
        var outIdx = new ushort[tris * 3];

        int got = Run(idx.AsSpan(0, n), pos, tris / 2, 1f, outIdx, double.MaxValue);
        check.Expect(got > 0 && got % 3 == 0, "the grid produced no simplified index run");
        check.Expect(got < n, $"the output is not smaller than the input ({got} of {n})");
        bool bad = false, degenerate = false;
        foreach (TriCorners tc in MemoryMarshal.Cast<ushort, TriCorners>(outIdx.AsSpan(0, got)))
        {
            if (tc.A >= verts || tc.B >= verts || tc.C >= verts) bad = true;
            if (tc.A == tc.B || tc.B == tc.C || tc.A == tc.C) degenerate = true;
        }
        check.Expect(!bad, "an output index is out of range");
        check.Expect(!degenerate, "an output triangle is degenerate");

        var sq = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY, new Vector3(1f, 1f, 0f) };
        var sqIdx = new ushort[] { 0, 1, 2, 1, 3, 2 };
        check.Expect(Run(sqIdx, sq, 1, 1f, outIdx) == 0, "an all-border mesh was collapsed anyway");
        check.Expect(Run(idx.AsSpan(0, n), pos, 1, 0f, outIdx) == 0, "a zero error budget still collapsed a curved mesh");

        var wall = new Vector3[verts];
        for (int v = 0; v < verts; v++)
        {
            int x = v % N, y = v / N;
            wall[v] = new Vector3(x * 2f, y * 2f, x >= 5 && x <= 6 && y >= 5 && y <= 6 ? -0.3f : 0f);
        }
        int wn = Run(idx.AsSpan(0, n), wall, tris / 5, MeshLod.Error2, outIdx);
        bool recess = false;
        for (int i = 0; i < wn; i++) if (wall[outIdx[i]].Z < -0.29f) recess = true;
        check.Expect(wn > 0 && wn < n, $"the flat part of a large wall still thins ({wn} of {n})");
        check.Expect(recess, "a large mesh keeps a 0.3-unit recess at level 2: no collapse moves a surface past MaxShift");
        int un = Run(idx.AsSpan(0, n), wall, tris / 5, MeshLod.Error2, outIdx, double.MaxValue);
        bool kept = false;
        for (int i = 0; i < un; i++) if (wall[outIdx[i]].Z < -0.29f) kept = true;
        check.Expect(un > 0 && !kept, "fixture: with no cap the same budget DOES flatten the recess (else the check above proves nothing)");

        log.Info(check.Ok ? "MeshSimplify.SelfCheck: passed" : "MeshSimplify.SelfCheck: FAILED");
        return check.Ok;
    }
}
