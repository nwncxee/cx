using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Quadric-error-metric edge collapse over one index range, implemented in the verified Rust core (<c>cxrs</c>).
/// Reindexes only: interior vertices may collapse onto borders/seams, open mesh borders stay locked so adjacent
/// tiles and multi-part meshes never crack or form T-junctions across LOD transitions, and 2-sided chart/UV seams
/// collapse in matched twin pairs so attributes stay crack-free.
/// </summary>
internal static unsafe class MeshSimplify
{
    /// <summary>Corner ceiling per part: a part past it is left alone rather than allocating from content.</summary>
    internal const int MaxCorners = 1 << 18;
    /// <summary>The farthest (world units) a collapse may move a surface, whatever the mesh's size.</summary>
    internal const double MaxShift = 0.02;
    /// <summary>Default maximum diffuse UV error (in UV units) an edge collapse may introduce.</summary>
    internal const double MaxUvErr = 0.05;

    [DllImport("cxrs")]
    private static extern int cxrs_mesh_simplify(
        ushort* idx, nuint idxLen, Vector3* pos, nuint posLen, Vector2* uv, nuint uvLen,
        int targetTris, float errorLimit, ushort* outIdx, nuint outLen, double maxShift, double maxUvErr);

    /// <summary>Simplify <paramref name="idx"/> towards <paramref name="targetTris"/> triangles and write the
    /// survivors to <paramref name="outIdx"/>. 0 = no useful reduction.</summary>
    internal static int Run(ReadOnlySpan<ushort> idx, ReadOnlySpan<Vector3> pos,
                            int targetTris, float errorLimit, Span<ushort> outIdx, double maxShift = MaxShift)
        => Run(idx, pos, ReadOnlySpan<Vector2>.Empty, targetTris, errorLimit, outIdx, maxShift, MaxUvErr);

    /// <summary>UV-aware overload: when <paramref name="uv"/> is non-empty and matches <paramref name="pos"/>,
    /// rejects collapses that flip UV winding or exceed <paramref name="maxUvErr"/> on any surviving triangle.</summary>
    internal static int Run(ReadOnlySpan<ushort> idx, ReadOnlySpan<Vector3> pos, ReadOnlySpan<Vector2> uv,
                            int targetTris, float errorLimit, Span<ushort> outIdx,
                            double maxShift = MaxShift, double maxUvErr = MaxUvErr)
    {
        if (outIdx.IsEmpty) return 0;
        ReadOnlySpan<Vector2> uvSpan = uv.Length == pos.Length ? uv : ReadOnlySpan<Vector2>.Empty;
        fixed (ushort* ip = idx, op = outIdx)
        fixed (Vector3* pp = pos)
        fixed (Vector2* up = uvSpan)
            return cxrs_mesh_simplify(ip, (nuint)idx.Length, pp, (nuint)pos.Length,
                                      uvSpan.IsEmpty ? null : up, (nuint)uvSpan.Length,
                                      targetTris, errorLimit, op, (nuint)outIdx.Length, maxShift, maxUvErr);
    }

    [DllImport("cxrs")]
    private static extern int cxrs_mesh_level(int level, ushort* idx, int idxLen, Vector3* pos, int verts,
                                              Vector2* uv, int uvLen, float* room, int roomLen, ushort* outIdx);
    [DllImport("cxrs")]
    private static extern int cxrs_mesh_level_bounds(int level, int idxLen, Vector3* pos, int verts, float* room, int roomLen, float* shift);

    /// <summary>One of <see cref="MeshLod"/>'s two generated levels, 1 or 2, of a mesh whose vertices may move as far as
    /// <paramref name="room"/> says, if it is given (<see cref="CX.Alloy.Mdl.MeshDef.Room"/>). What a level aims at and how far it may be
    /// off is Rust's (<c>cx_core::alloy::assets::levels</c>). A mesh above <see cref="MaxCorners"/> goes to
    /// <see cref="MeshOpt"/>, which knows no room: all of it may move as far as its closest vertex.</summary>
    internal static int CutLevel(int level, ReadOnlySpan<ushort> idx, ReadOnlySpan<Vector3> pos, ReadOnlySpan<Vector2> uv,
                                 ReadOnlySpan<float> room, Span<ushort> outIdx)
    {
        if (outIdx.Length < idx.Length) return 0;
        if (uv.Length != pos.Length) uv = default;
        if (room.Length != pos.Length) room = default;
        int got;
        fixed (ushort* ip = idx, op = outIdx)
        fixed (Vector3* pp = pos)
        fixed (Vector2* up = uv)
        fixed (float* rp = room)
        {
            if (idx.Length > MaxCorners)
            {
                float shift;
                int target = cxrs_mesh_level_bounds(level - 1, idx.Length, pp, pos.Length, rp, room.Length, &shift);
                return MeshOpt.Simplify(idx, pos, uv, target, shift, outIdx,
                                        MeshOpt.SimplifyOptions.LockBorder | MeshOpt.SimplifyOptions.ErrorAbsolute);
            }
            got = cxrs_mesh_level(level - 1, ip, idx.Length, pp, pos.Length, up, uv.Length, rp, room.Length, op);
        }
        if (got > 0) MeshOpt.OptimizeIndices(outIdx[..got], pos);
        return got;
    }

    /// <summary>Cut <see cref="MeshLod"/>'s LOD1 and LOD2 runs for one mesh, each ordered for the vertex cache and overdraw;
    /// 0 for a level that would not save enough.</summary>
    internal static void CutLodPair(ReadOnlySpan<ushort> idx0, ReadOnlySpan<Vector3> pos, ReadOnlySpan<Vector2> uv, ReadOnlySpan<float> room,
                                    Span<ushort> out1, out int n1, Span<ushort> out2, out int n2)
    {
        n1 = 0; n2 = 0;
        int tris = idx0.Length / 3;
        if (tris < MeshLod.MinTris) return;
        int maxKeep = (int)(tris * 3 * (1f - MeshLod.MinSaving));
        n1 = CutLevel(1, idx0, pos, uv, room, out1);
        if (n1 > maxKeep) n1 = 0;
        n2 = CutLevel(2, idx0, pos, uv, room, out2);
        if (n2 > maxKeep || (n1 > 0 && n2 >= n1)) n2 = 0;
        // Leaf cards have no interior edge to collapse, so a crown of them comes out of every pass above whole:
        // its levels are a share of its cards instead, and LeafGain says what opacity the kept ones owe.
        if (n1 == 0 && n2 == 0) LeafCut(idx0, pos, out1, out n1, out2, out n2);
    }

    [DllImport("cxrs")]
    private static extern void cxrs_mesh_leaf_cut(ushort* idx, nuint idxLen, Vector3* pos, nuint posLen,
                                                  ushort* out1, ushort* out2, nuint outLen, int* n1, int* n2);
    [DllImport("cxrs")]
    private static extern byte cxrs_mesh_leaf_gain(ushort* idx, nuint idxLen, ushort* run, nuint runLen, Vector3* pos, nuint posLen);

    /// <summary>The high bit of a level's gain marks it a leaf-card level; the rest is the gain in <see cref="LeafGainSteps"/>ths.</summary>
    internal const int LeafGainFlag = 128, LeafGainSteps = 8;

    /// <summary>A leaf-card mesh's two levels: half and three tenths of its WHOLE cards, spread evenly through the
    /// crown, the far level's cards among the near level's. 0/0 for a mesh that is not many small separate pieces.</summary>
    internal static void LeafCut(ReadOnlySpan<ushort> idx0, ReadOnlySpan<Vector3> pos, Span<ushort> out1, out int n1, Span<ushort> out2, out int n2)
    {
        n1 = 0; n2 = 0;
        if (idx0.IsEmpty || pos.IsEmpty) return;
        int a, b;
        fixed (ushort* ip = idx0, o1 = out1, o2 = out2)
        fixed (Vector3* pp = pos)
            cxrs_mesh_leaf_cut(ip, (nuint)idx0.Length, pp, (nuint)pos.Length, o1, o2, (nuint)Math.Min(out1.Length, out2.Length), &a, &b);
        n1 = a; n2 = b;
    }

    /// <summary>What a level owes in opacity for the cards it left out: 0 for any level that is not a share of a
    /// leaf-card mesh's own triangles, else <see cref="LeafGainFlag"/> over all the cards' area divided by the
    /// kept cards', in <see cref="LeafGainSteps"/>ths. Read off the runs themselves, so a level loaded from the
    /// chart cache answers as the one just cut does.</summary>
    internal static byte LeafGain(ReadOnlySpan<ushort> idx0, ReadOnlySpan<ushort> run, ReadOnlySpan<Vector3> pos)
    {
        if (run.IsEmpty || idx0.IsEmpty || pos.IsEmpty) return 0;
        fixed (ushort* ip = idx0, rp = run)
        fixed (Vector3* pp = pos)
            return cxrs_mesh_leaf_gain(ip, (nuint)idx0.Length, rp, (nuint)run.Length, pp, (nuint)pos.Length);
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

        // Open borders of the dome grid stay locked verbatim so adjacent tiles never open slits.
        bool borderKept = true;
        for (int y = 0; y < N && borderKept; y++)
            for (int x = 0; x < N && borderKept; x++)
                if (x == 0 || x == N - 1 || y == 0 || y == N - 1)
                    borderKept &= outIdx.AsSpan(0, got).IndexOf((ushort)(y * N + x)) >= 0;
        check.Expect(borderKept, "an open border vertex was dropped during simplification");

        var sq = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY, new Vector3(1f, 1f, 0f) };
        var sqIdx = new ushort[] { 0, 1, 2, 1, 3, 2 };
        check.Expect(Run(sqIdx, sq, 1, 1f, outIdx) == 0, "an all-border mesh was collapsed anyway");
        check.Expect(Run(idx.AsSpan(0, n), pos, 1, 0f, outIdx) == 0, "a zero error budget still collapsed a curved mesh");

        // Mirrored UV strip (u: 0.9 -> 0.0 -> 0.9 across a flat x in {-1, 0, 1} bench top): geometry-only collapses it,
        // UV-aware Run must refuse collapsing the mirror centerline.
        var mPos = new[]
        {
            new Vector3(-1f, 0f, 0f), new Vector3(0f, 0f, 0f), new Vector3(1f, 0f, 0f),
            new Vector3(-1f, 1f, 0f), new Vector3(0f, 1f, 0f), new Vector3(1f, 1f, 0f),
        };
        var mUv = new[]
        {
            new Vector2(0.9f, 0f), new Vector2(0f, 0f), new Vector2(0.9f, 0f),
            new Vector2(0.9f, 1f), new Vector2(0f, 1f), new Vector2(0.9f, 1f),
        };
        var mIdx = new ushort[] { 0, 1, 4, 0, 4, 3, 1, 2, 5, 1, 5, 4 };
        check.Expect(Run(mIdx, mPos, mUv, 2, 0.004f, outIdx, 0.35, 0.05) == 0,
                     "mirrored UV centerline collapsed into smeared stripes");

        var wall = new Vector3[verts];
        for (int v = 0; v < verts; v++)
        {
            int x = v % N, y = v / N;
            wall[v] = new Vector3(x * 10f, y * 10f, x >= 5 && x <= 6 && y >= 5 && y <= 6 ? -0.3f : 0f);
        }
        // Target 4 tris (well below the locked-border floor) so the uncapped run flattens the 0.3-unit
        // recess while MaxShift keeps it.
        int wn = Run(idx.AsSpan(0, n), wall, 4, 0.004f, outIdx);
        bool recess = false;
        for (int i = 0; i < wn; i++) if (wall[outIdx[i]].Z < -0.29f) recess = true;
        check.Expect(wn > 0 && wn < n, $"the flat part of a large wall still thins ({wn} of {n})");
        check.Expect(recess, "a large mesh keeps a 0.3-unit recess at level 2: no collapse moves a surface past MaxShift");
        int un = Run(idx.AsSpan(0, n), wall, 4, 0.004f, outIdx, double.MaxValue);
        bool kept = false;
        for (int i = 0; i < un; i++) if (wall[outIdx[i]].Z < -0.29f) kept = true;
        check.Expect(un > 0 && !kept, "fixture: with no cap the same budget DOES flatten the recess (else the check above proves nothing)");

        // Seamed 4-chart curved dome: LOD1 and LOD2 simplify cleanly without crossing chart boundaries.
        const int Half = 10, Side = Half + 1;
        int dVerts = 4 * Side * Side, dTris = 4 * Half * Half * 2;
        var dPos = new Vector3[dVerts];
        var dChart = new byte[dVerts];
        var dIdx = new ushort[dTris * 3];
        int dv = 0, di = 0;
        float step = 10f / (Half * 2);
        for (int qy = 0; qy < 2; qy++)
            for (int qx = 0; qx < 2; qx++)
            {
                byte cid = (byte)(qy * 2 + qx);
                int b = dv;
                for (int ly = 0; ly < Side; ly++)
                    for (int lx = 0; lx < Side; lx++)
                    {
                        float px = -5f + step * (qx * Half + lx);
                        float py = -5f + step * (qy * Half + ly);
                        float pz = 1.2f * (1f - (px * px + py * py) / 50f);
                        dPos[dv] = new Vector3(px, py, pz);
                        dChart[dv] = cid;
                        dv++;
                    }
                for (int ly = 0; ly < Half; ly++)
                    for (int lx = 0; lx < Half; lx++)
                    {
                        int v = b + ly * Side + lx;
                        dIdx[di++] = (ushort)v; dIdx[di++] = (ushort)(v + 1); dIdx[di++] = (ushort)(v + Side);
                        dIdx[di++] = (ushort)(v + 1); dIdx[di++] = (ushort)(v + Side + 1); dIdx[di++] = (ushort)(v + Side);
                    }
            }
        var dOut = new ushort[dIdx.Length];
        int l1 = CutLevel(1, dIdx, dPos, default, default, dOut);
        check.Expect(l1 > 0 && l1 % 3 == 0 && l1 / 3 <= dTris * 55 / 100,
                     $"seamed dome LOD1 did not simplify enough ({l1 / 3} of {dTris} tris)");
        bool cross1 = false;
        foreach (TriCorners tc in MemoryMarshal.Cast<ushort, TriCorners>(dOut.AsSpan(0, l1)))
            if (tc.A >= dVerts || tc.B >= dVerts || tc.C >= dVerts || tc.A == tc.B || tc.B == tc.C || tc.A == tc.C
                || dChart[tc.A] != dChart[tc.B] || dChart[tc.B] != dChart[tc.C])
                cross1 = true;
        check.Expect(!cross1, "seamed dome LOD1 crossed a chart seam or emitted an invalid triangle");

        int l2 = CutLevel(2, dIdx, dPos, default, default, dOut);
        check.Expect(l2 > 0 && l2 % 3 == 0 && l2 / 3 <= dTris * 25 / 100,
                     $"seamed dome LOD2 did not simplify enough ({l2 / 3} of {dTris} tris)");
        bool cross2 = false;
        foreach (TriCorners tc in MemoryMarshal.Cast<ushort, TriCorners>(dOut.AsSpan(0, l2)))
            if (tc.A >= dVerts || tc.B >= dVerts || tc.C >= dVerts || tc.A == tc.B || tc.B == tc.C || tc.A == tc.C
                || dChart[tc.A] != dChart[tc.B] || dChart[tc.B] != dChart[tc.C])
                cross2 = true;
        check.Expect(!cross2, "seamed dome LOD2 crossed a chart seam or emitted an invalid triangle");

        // Given the same dome a tenth of a millimetre above another surface
        // When its far level is cut
        // Then it stays as it is, for no collapse of a curved surface fits in there
        var dRoom = new float[dVerts];
        Array.Fill(dRoom, 1e-4f);
        var dNear = new ushort[dIdx.Length];
        int held = CutLevel(2, dIdx, dPos, default, dRoom, dNear);
        check.Expect(held == 0 || held > dIdx.Length * 9 / 10, $"a dome with no room to move lost its triangles all the same ({held / 3} of {dTris} left)");

        // Given a tile tree's crown: 150 separate leaf quads, which no edge collapse can thin
        // When its two levels are cut
        // Then they are whole cards of the crown -- about half and about three tenths -- and each says what its cards owe
        const int Leaves = 150;
        var lPos = new Vector3[Leaves * 4];
        var lIdx = new ushort[Leaves * 6];
        for (int c = 0; c < Leaves; c++)
        {
            var at = new Vector3(c % 6 * 0.7f, c / 6 % 5 * 0.8f, c / 30 * 0.9f + c % 7 * 0.04f);
            int v = c * 4, k = c * 6;
            lPos[v] = at;
            lPos[v + 1] = at + new Vector3(0.5f, 0f, 0.1f);
            lPos[v + 2] = at + new Vector3(0f, 0.5f, 0.1f);
            lPos[v + 3] = at + new Vector3(0.5f, 0.5f, 0.2f);
            lIdx[k] = (ushort)v; lIdx[k + 1] = (ushort)(v + 1); lIdx[k + 2] = (ushort)(v + 2);
            lIdx[k + 3] = (ushort)(v + 1); lIdx[k + 4] = (ushort)(v + 3); lIdx[k + 5] = (ushort)(v + 2);
        }
        var l1Out = new ushort[lIdx.Length];
        var l2Out = new ushort[lIdx.Length];
        CutLodPair(lIdx, lPos, ReadOnlySpan<Vector2>.Empty, default, l1Out, out int lN1, l2Out, out int lN2);
        check.Expect(lN1 > 0 && lN1 % 6 == 0 && Math.Abs(lN1 - lIdx.Length / 2) <= lIdx.Length / 20,
                     $"a leaf-card crown's near level kept {lN1 / 6} of {Leaves} cards, not about half");
        check.Expect(lN2 > 0 && lN2 % 6 == 0 && lN2 < lN1 && Math.Abs(lN2 - lIdx.Length * 3 / 10) <= lIdx.Length / 20,
                     $"a leaf-card crown's far level kept {lN2 / 6} of {Leaves} cards, not about three tenths");
        bool whole = true;
        for (int k = 0; k + 5 < lN2; k += 6)
            whole &= l2Out[k] % 4 == 0 && l2Out[k + 4] == l2Out[k] + 3 && l1Out.AsSpan(0, lN1).IndexOf(l2Out[k]) >= 0;
        check.Expect(whole, "a leaf-card crown's far level holds half a card, or a card its near level dropped");
        byte lG1 = LeafGain(lIdx, l1Out.AsSpan(0, lN1), lPos), lG2 = LeafGain(lIdx, l2Out.AsSpan(0, lN2), lPos);
        check.Expect(lN1 > 0 && lG1 == (LeafGainFlag | (int)MathF.Round((float)lIdx.Length / lN1 * LeafGainSteps))
                     && lN2 > 0 && lG2 == (LeafGainFlag | (int)MathF.Round((float)lIdx.Length / lN2 * LeafGainSteps)),
                     $"a leaf-card crown's levels owe gains {lG1:x2}/{lG2:x2}, not the cards each kept one stands for");
        check.Expect(l2 > 0 && LeafGain(dIdx, dOut.AsSpan(0, l2), dPos) == 0, "a simplified dome's level reads as a leaf-card level");
        string cullCs = ShaderSource.Get("cx_cull_c.glsl"), litVs = ShaderSource.Get("cx_ownlit_v.glsl");
        check.Expect(cullCs.Contains(FormattableString.Invariant($"const float CX_LEAF_RADIUS = {MeshLod.LeafRadius};"))
                     && cullCs.Contains($"uSrc[b + 6u] >> {CullPass.LodGainShift}u") && cullCs.Contains("uCmd[c + 4u] = gain;"),
                     "cx_cull_c.glsl does not pick a leaf-card level as a sphere of MeshLod.LeafRadius, or does not hand its gain to the draw");
        check.Expect(litVs.Contains(FormattableString.Invariant($"vLodGain = float(gl_BaseInstance & 0x{LeafGainFlag - 1:x}) * {1f / LeafGainSteps};")),
                     "cx_ownlit_v.glsl does not read the gain the cull wrote in LeafGainSteps-ths under LeafGainFlag");

        log.Info(check.Ok ? "MeshSimplify.SelfCheck: passed" : "MeshSimplify.SelfCheck: FAILED");
        return check.Ok;
    }
}
