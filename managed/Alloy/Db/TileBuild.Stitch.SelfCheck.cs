using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

public static partial class TileBuildCheck
{
    private static void BoundaryStitchCheck(Checker check)
    {
        bool same = true;
        ReadOnlySpan<float> edges = [-7f, -5.031f, -5.03f, -5f, -4.97f, 0f, 4.93f, 4.97f, 5f,
                                     5.03f, 5.031f, 9f, float.NaN, float.PositiveInfinity];
        foreach (float x in edges)
            foreach (float y in edges)
                same &= TileBuild.OnTilePerimeter(x, y) == RustHost.P17DbStitchOnPerimeter(x, y, 0.03f);
        check.Expect(same, "Tile perimeter broad phase agrees with Rust across both sides and invalid coordinates");
        ReadOnlySpan<int> coordinates = [-1, 0, 1, 683, 1048576, 2097150, 2097151, 2097152];
        foreach (int i in coordinates)
            foreach (int j in coordinates)
                foreach (int k in coordinates)
                    same &= TileBuild.CellKey3DOffset(i, j, k) == RustHost.P17DbStitchCellKey3DI64(
                        Math.Clamp(i, 0, 2097151), Math.Clamp(j, 0, 2097151), Math.Clamp(k, 0, 2097151));
        check.Expect(same, "All neighbour key lanes including quantizer saturation agree with Rust");
        TileBuild.ResetAll();
        TileBuild.BorderWindow(false);
        TileBuild.InitGrid(default, 8, 8, 0, cellSize: 10f);
        TileBuild.SetTileset(Height);

        var models = new List<ModelDef>();
        try
        {
            // 1. Two-tile sloped boundary welding + orient = 1 (90° CCW) + tangent orthogonalization (via HostMeshCopy).
            NodeDef nA = Quad("floor", 1, 0, "cxtest_stitch_a", -5f, -5f, 5f, 5f, 0f);
            MeshDef mA = nA.Mesh!;
            Vector3 nSlopeA = Vector3.Normalize(new Vector3(0.30f, 0f, 1f));
            mA.Normals = [Vector3.UnitZ, nSlopeA, nSlopeA, Vector3.UnitZ];
            mA.Tangents =
            [
                OrthogonalTangent(Vector3.UnitZ),
                OrthogonalTangent(nSlopeA),
                OrthogonalTangent(nSlopeA),
                OrthogonalTangent(Vector3.UnitZ),
            ];
            ModelDef modA = BuildStitchTile("cxtest_stitch_a", nA);
            models.Add(modA);

            // Tile B placed with orient = 1 (+90° CCW around Z): local +Y edge (+5) maps to world -X (-5).
            NodeDef nB = Quad("floor", 1, 0, "cxtest_stitch_b", -5f, -5f, 5f, 5f, 0f);
            MeshDef mB = nB.Mesh!;
            Vector3 nSlopeBLocal = Vector3.Normalize(new Vector3(0f, 0.12f, 1f));
            mB.Normals = [Vector3.UnitZ, Vector3.UnitZ, nSlopeBLocal, nSlopeBLocal];
            mB.Tangents =
            [
                OrthogonalTangent(Vector3.UnitZ),
                OrthogonalTangent(Vector3.UnitZ),
                OrthogonalTangent(nSlopeBLocal),
                OrthogonalTangent(nSlopeBLocal),
            ];
            ModelDef modB = BuildStitchTile("cxtest_stitch_b", nB);
            models.Add(modB);

            int tA = TileBuild.Place(default, modA, TileBuild.CellPos(1, 1, 0), orient: 0, border: 0);
            int tB = TileBuild.Place(default, modB, TileBuild.CellPos(2, 1, 0), orient: 1, border: 0);
            TileBuild.StitchDue(waitForNeighbors: true);
            check.Expect(TileBuild.PendingStitchesForCheck == 2, "Two incomplete cells wait during a viewless area load");
            TileBuild.StitchDue();
            check.Expect(TileBuild.PendingStitchesForCheck == 0, "The first view drains incomplete cells before drawing");

            int pA = FirstStitchMeshPart(tA);
            int pB = FirstStitchMeshPart(tB);
            int rA = pA >= 0 ? SceneDb.PartRecipe[pA] : -1;
            int rB = pB >= 0 ? SceneDb.PartRecipe[pB] : -1;
            check.Expect(rA >= 0 && DrawRecipe.IsDynamic(rA) && rB >= 0 && DrawRecipe.IsDynamic(rB),
                "sloped adjacent tiles (with orient=1 neighbor) allocate dynamic stitched recipes");

            Vector3 expectedWorld1 = Vector3.Normalize(nSlopeA + Vector3.Normalize(new Vector3(-0.12f, 0f, 1f)));
            bool okA = ReadArenaVertex(rA, 1, out Vector3 nArenaA1, out Vector4 tArenaA1)
                    & ReadArenaVertex(rA, 2, out Vector3 nArenaA2, out _);
            bool okB = ReadArenaVertex(rB, 2, out Vector3 nArenaB2, out Vector4 tArenaB2)
                    & ReadArenaVertex(rB, 3, out Vector3 nArenaB3, out _);

            Vector3 wA1 = TransformWorldNormal(pA, nArenaA1);
            Vector3 wA2 = TransformWorldNormal(pA, nArenaA2);
            Vector3 wB2 = TransformWorldNormal(pB, nArenaB2);
            Vector3 wB3 = TransformWorldNormal(pB, nArenaB3);
            check.Expect(okA && okB
                         && Vector3.Dot(wA1, expectedWorld1) > 0.9999f
                         && Vector3.Dot(wA2, expectedWorld1) > 0.9999f
                         && Vector3.Dot(wB2, expectedWorld1) > 0.9999f
                         && Vector3.Dot(wB3, expectedWorld1) > 0.9999f,
                "HostMeshCopy arena normals across shared edge agree in world space within tolerance");

            Vector3 t3A = new(tArenaA1.X, tArenaA1.Y, tArenaA1.Z);
            Vector3 t3B = new(tArenaB2.X, tArenaB2.Y, tArenaB2.Z);
            check.Expect(okA && okB
                         && MathF.Abs(t3A.Length() - 1f) < 0.01f && MathF.Abs(Vector3.Dot(nArenaA1, t3A)) < 0.01f
                         && MathF.Abs(t3B.Length() - 1f) < 0.01f && MathF.Abs(Vector3.Dot(nArenaB2, t3B)) < 0.01f,
                "re-stitched arena tangents stay unit length and orthogonal to welded normals");

            // 2. T-junction midpoint conformance: fine left tile midpoint at (x=5, y=0) vs coarse right edge y=-5..+5.
            NodeDef nFine = new()
            {
                Name = "floor",
                Index = 1,
                Parent = 0,
                Kind = NodeKind.TriMesh,
                Mesh = BuildFineEdgeMesh(),
            };
            ModelDef modFine = BuildStitchTile("cxtest_stitch_fine", nFine);
            models.Add(modFine);

            NodeDef nCoarse = Quad("floor", 1, 0, "cxtest_stitch_c", -5f, -5f, 5f, 5f, 0f);
            Vector3 cN0 = Vector3.Normalize(new Vector3(0.15f, -0.15f, 1f));
            Vector3 cN1 = Vector3.Normalize(new Vector3(0.15f, 0.25f, 1f));
            nCoarse.Mesh!.Normals = [cN0, Vector3.UnitZ, Vector3.UnitZ, cN1];
            ModelDef modCoarse = BuildStitchTile("cxtest_stitch_coarse", nCoarse);
            models.Add(modCoarse);

            int tFine = TileBuild.Place(default, modFine, TileBuild.CellPos(1, 3, 0), orient: 0, border: 0);
            int tCoarse = TileBuild.Place(default, modCoarse, TileBuild.CellPos(2, 3, 0), orient: 0, border: 0);
            TileBuild.StitchDue();

            int pFine = FirstStitchMeshPart(tFine);
            int pCoarse = FirstStitchMeshPart(tCoarse);
            int rFine = SceneDb.PartRecipe[pFine];
            int rCoarse = SceneDb.PartRecipe[pCoarse];
            MeshDef? fineOut = rFine >= 0 ? DrawRecipe.Mesh(rFine) : null;
            MeshDef? coarseOut = rCoarse >= 0 ? DrawRecipe.Mesh(rCoarse) : null;
            Vector3 wantMid = Vector3.Normalize(coarseOut!.Normals[0] + coarseOut.Normals[3]);
            check.Expect(fineOut != null
                         && Vector3.Dot(TransformWorldNormal(pFine, fineOut.Normals[1]), wantMid) > 0.9999f,
                "T-junction midpoint vertex conforms to linear interpolation of neighbor boundary edge endpoints");

            // 3. 90-degree crease preservation: floor (0,0,1) vs vertical cliff (1,0,0) at shared boundary.
            NodeDef nFloorCrease = Quad("floor", 1, 0, "cxtest_stitch_f", -5f, -5f, 5f, 5f, 0f);
            NodeDef nWallCrease = Quad("wall", 1, 0, "cxtest_stitch_w", -5f, -5f, 5f, 5f, 0f);
            nWallCrease.Mesh!.Normals = [Vector3.UnitX, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitX];
            ModelDef modFloorCrease = BuildStitchTile("cxtest_stitch_fc", nFloorCrease);
            ModelDef modWallCrease = BuildStitchTile("cxtest_stitch_wc", nWallCrease);
            models.Add(modFloorCrease);
            models.Add(modWallCrease);

            int tFC = TileBuild.Place(default, modFloorCrease, TileBuild.CellPos(3, 3, 0), orient: 0, border: 0);
            int tWC = TileBuild.Place(default, modWallCrease, TileBuild.CellPos(4, 3, 0), orient: 0, border: 0);
            TileBuild.StitchDue();

            int pFC = FirstStitchMeshPart(tFC);
            int pWC = FirstStitchMeshPart(tWC);
            check.Expect((SceneDb.PartRecipe[pFC] < 0 || !DrawRecipe.IsDynamic(SceneDb.PartRecipe[pFC]))
                         && (SceneDb.PartRecipe[pWC] < 0 || !DrawRecipe.IsDynamic(SceneDb.PartRecipe[pWC])),
                "90-degree boundary crease does not blend across sharp corner or create dynamic recipes");

            // 4. Flat-to-flat zero dynamic recipes, idempotent re-stitch, and neighbor-drop revert.
            NodeDef nFlat = Quad("floor", 1, 0, "cxtest_stitch_flat", -5f, -5f, 5f, 5f, 0f);
            ModelDef modFlat = BuildStitchTile("cxtest_stitch_flat", nFlat);
            models.Add(modFlat);

            int tFlatA = TileBuild.Place(default, modFlat, TileBuild.CellPos(5, 5, 0), orient: 0, border: 0);
            TileBuild.Place(default, modFlat, TileBuild.CellPos(6, 5, 0), orient: 0, border: 0);
            for (int pass = 0; pass < 7; pass++) TileBuild.StitchDue(waitForNeighbors: true);
            check.Expect(TileBuild.PendingStitchesForCheck == 0, "Sparse areas finish even without a view or further arrivals");

            int pFlatA = FirstStitchMeshPart(tFlatA);
            check.Expect(SceneDb.PartRecipe[pFlatA] < 0 || !DrawRecipe.IsDynamic(SceneDb.PartRecipe[pFlatA]),
                "flat-to-flat adjacent tiles create zero dynamic recipes");

            // Idempotency: adding an unrelated neighbor (0, 1) next to tile A (1, 1) keeps the exact same recipe when normals don't change.
            int rABefore = SceneDb.PartRecipe[pA];
            TileBuild.Place(default, modFlat, TileBuild.CellPos(0, 1, 0), orient: 0, border: 0);
            TileBuild.StitchDue();
            check.Expect(SceneDb.PartRecipe[pA] == rABefore,
                "re-stitching an already stitched tile with identical boundary normals keeps the existing dynamic recipe");

            // Neighbor-drop revert: dropping tile B reverts tile A from its dynamic recipe back to the shared recipe.
            TileBuild.DropForCheck(tB);
            TileBuild.StitchDue();
            int rAAfterDrop = SceneDb.PartRecipe[pA];
            MeshDef? revertedMesh = rAAfterDrop >= 0 ? DrawRecipe.Mesh(rAAfterDrop) : null;
            check.Expect(rAAfterDrop >= 0 && !DrawRecipe.IsDynamic(rAAfterDrop)
                         && revertedMesh != null && Vector3.Dot(revertedMesh.Normals[1], nSlopeA) > 0.9999f,
                "dropping the neighbor tile reverts the stitched tile back to its shared unstitched recipe");

            // 5. 4-tile corner symmetry with duplicate UV vertices on one tile (equal per-tile weight).
            Vector3 c00 = Vector3.Normalize(new Vector3(0.30f, 0.00f, 1f));
            Vector3 c10 = Vector3.Normalize(new Vector3(0.00f, 0.30f, 1f));
            Vector3 c01 = Vector3.Normalize(new Vector3(-0.12f, -0.12f, 1f));
            Vector3 c11 = Vector3.Normalize(new Vector3(0.20f, -0.20f, 1f));

            NodeDef nSW = new()
            {
                Name = "floor",
                Index = 1,
                Parent = 0,
                Kind = NodeKind.TriMesh,
                Mesh = BuildDuplicateCornerMesh(c00),
            };
            ModelDef modSW = BuildStitchTile("cxtest_stitch_c00", nSW);
            ModelDef modSE = MakeCornerTile("cxtest_stitch_c10", 3, c10);
            ModelDef modNW = MakeCornerTile("cxtest_stitch_c01", 1, c01);
            ModelDef modNE = MakeCornerTile("cxtest_stitch_c11", 0, c11);
            models.AddRange([modSW, modSE, modNW, modNE]);

            int tSW = TileBuild.Place(default, modSW, TileBuild.CellPos(3, 5, 0), orient: 0, border: 0);
            int tSE = TileBuild.Place(default, modSE, TileBuild.CellPos(4, 5, 0), orient: 0, border: 0);
            int tNW = TileBuild.Place(default, modNW, TileBuild.CellPos(3, 6, 0), orient: 0, border: 0);
            int tNE = TileBuild.Place(default, modNE, TileBuild.CellPos(4, 6, 0), orient: 0, border: 0);
            TileBuild.StitchDue();

            int pSW = FirstStitchMeshPart(tSW), pSE = FirstStitchMeshPart(tSE);
            int pNW = FirstStitchMeshPart(tNW), pNE = FirstStitchMeshPart(tNE);
            Vector3 wantCorner = Vector3.Normalize(c00 + c10 + c01 + c11);
            Vector3 gotSW = TransformWorldNormal(pSW, DrawRecipe.Mesh(SceneDb.PartRecipe[pSW])!.Normals[2]);
            Vector3 gotSWDup = TransformWorldNormal(pSW, DrawRecipe.Mesh(SceneDb.PartRecipe[pSW])!.Normals[4]);
            Vector3 gotSE = TransformWorldNormal(pSE, DrawRecipe.Mesh(SceneDb.PartRecipe[pSE])!.Normals[3]);
            Vector3 gotNW = TransformWorldNormal(pNW, DrawRecipe.Mesh(SceneDb.PartRecipe[pNW])!.Normals[1]);
            Vector3 gotNE = TransformWorldNormal(pNE, DrawRecipe.Mesh(SceneDb.PartRecipe[pNE])!.Normals[0]);
            check.Expect(Vector3.Dot(gotSW, wantCorner) > 0.9999f
                         && Vector3.Dot(gotSWDup, wantCorner) > 0.9999f
                         && Vector3.Dot(gotSE, wantCorner) > 0.9999f
                         && Vector3.Dot(gotNW, wantCorner) > 0.9999f
                         && Vector3.Dot(gotNE, wantCorner) > 0.9999f,
                "4-tile corner weld gives equal per-tile weight across all 4 corners even with duplicate vertices");
        }
        finally
        {
            TileBuild.ResetAll();
            foreach (ModelDef m in models)
            {
                DrawRecipe.Forget(m);
                TileBuild.Forget(m);
            }
            MeshArena.FrameEdgeForCheck();
            DbInputs.Reset();
            SceneDb.Parts.TakeDirty();
            SceneDb.Objects.TakeDirty();
            SceneDb.Tiles.TakeDirty();
        }
    }

    private static ModelDef BuildStitchTile(string name, params NodeDef[] children)
    {
        var m = new ModelDef { Name = name, Classification = 2 };
        var nodes = new NodeDef[children.Length + 1];
        var kids = new int[children.Length];
        var lo = new Vector3(float.MaxValue);
        var hi = new Vector3(float.MinValue);
        for (int i = 0; i < children.Length; i++)
        {
            NodeDef c = children[i];
            c.Index = i + 1;
            c.Parent = 0;
            nodes[i + 1] = c;
            kids[i] = i + 1;
            if (c.Mesh != null) { lo = Vector3.Min(lo, c.Mesh.BMin); hi = Vector3.Max(hi, c.Mesh.BMax); }
        }
        if (lo.X > hi.X) lo = hi = Vector3.Zero;
        nodes[0] = new NodeDef { Name = name, Index = 0, Parent = -1, Kind = NodeKind.Dummy, Children = kids };
        m.Nodes = nodes;
        foreach (NodeDef n in nodes) m.NodeByName[n.Name] = n.Index;
        m.BMin = lo;
        m.BMax = hi;
        return m;
    }

    private static MeshDef BuildFineEdgeMesh()
    {
        var m = new MeshDef
        {
            Positions =
            [
                new Vector3(5f, -5f, 0f),  // 0: bottom-right
                new Vector3(5f,  0f, 0f),  // 1: right midpoint (T-junction)
                new Vector3(5f,  5f, 0f),  // 2: top-right
                new Vector3(-5f, -5f, 0f), // 3: bottom-left
                new Vector3(-5f,  5f, 0f), // 4: top-left
            ],
            Normals =
            [
                Vector3.UnitZ,
                Vector3.Normalize(new Vector3(0.40f, 0f, 1f)),
                Vector3.UnitZ,
                Vector3.UnitZ,
                Vector3.UnitZ,
            ],
            Indices = [3, 0, 1, 3, 1, 2, 3, 2, 4],
            Textures = ["cxtest_stitch_fine", "", "", ""],
        };
        m.Uv[0] = [Vector2.UnitX, new Vector2(1f, 0.5f), Vector2.One, Vector2.Zero, Vector2.UnitY];
        Rebound(m);
        return m;
    }

    private static MeshDef BuildDuplicateCornerMesh(Vector3 neCornerNormal)
    {
        var m = new MeshDef
        {
            Positions =
            [
                new Vector3(-5f, -5f, 0f), // 0
                new Vector3( 5f, -5f, 0f), // 1
                new Vector3( 5f,  5f, 0f), // 2: NE corner
                new Vector3(-5f,  5f, 0f), // 3
                new Vector3( 5f,  5f, 0f), // 4: duplicate NE corner vertex (different UV)
            ],
            Normals =
            [
                Vector3.UnitZ,
                Vector3.UnitZ,
                neCornerNormal,
                Vector3.UnitZ,
                neCornerNormal,
            ],
            Indices = [0, 1, 2, 0, 4, 3],
            Textures = ["cxtest_stitch_c", "", "", ""],
        };
        m.Uv[0] = [Vector2.Zero, Vector2.UnitX, Vector2.One, Vector2.UnitY, new Vector2(0.5f, 0.5f)];
        Rebound(m);
        return m;
    }

    private static ModelDef MakeCornerTile(string name, int cornerVertIdx, Vector3 cornerNormal)
    {
        NodeDef q = Quad("floor", 1, 0, "cxtest_stitch_c", -5f, -5f, 5f, 5f, 0f);
        q.Mesh!.Normals.Own[cornerVertIdx] = cornerNormal;
        return BuildStitchTile(name, q);
    }

    private static Vector4 OrthogonalTangent(Vector3 n)
    {
        Vector3 tv = new(0.70710677f, 0.70710677f, 0f);
        Vector3 ortho = Vector3.Normalize(tv - n * Vector3.Dot(n, tv));
        return new Vector4(ortho, 1f);
    }

    private static int FirstStitchMeshPart(int tile)
    {
        DbId obj = SceneDb.TileObj[tile];
        if (!SceneDb.Objects.Valid(obj)) return -1;
        int first = SceneDb.ObjPartFirst[obj.Index], count = SceneDb.ObjPartCount[obj.Index];
        for (int p = first; p < first + count; p++)
            if (SceneDb.Parts.LiveAt(p) && SceneDb.PartEnabled[p] && !SceneDb.PartMerged[p]
                && SceneDb.PartKindOf[p] == PartKind.Mesh && SceneDb.PartParent[p] < 0)
                return p;
        return -1;
    }

    private static Vector3 TransformWorldNormal(int part, Vector3 localN)
    {
        Matrix4x4.Invert(SceneDb.PartWorld[part], out Matrix4x4 inv);
        return Vector3.Normalize(Vector3.TransformNormal(localN, Matrix4x4.Transpose(inv)));
    }

    private static bool ReadArenaVertex(int recipe, int vertexIndex, out Vector3 nrm, out Vector4 tangent)
    {
        nrm = default;
        tangent = default;
        int range = DrawRecipe.Range(recipe);
        if (range < 0 || !MeshArena.HostMeshSize(range, out int nv, out int ni, out _, out _, out _))
            return false;
        if ((uint)vertexIndex >= (uint)nv) return false;

        var pos = new float[nv * 3];
        var nrms = new float[nv * 3];
        var uv = new float[nv * 2];
        var tan = new uint[nv];
        var paint = new uint[nv];
        var idx = new ushort[ni];
        var uvSets = new float[nv * 6];
        if (!MeshArena.HostMeshCopy(range, pos, nrms, uv, tan, paint, idx, uvSets))
            return false;

        nrm = MemoryMarshal.Cast<float, Vector3>(nrms.AsSpan())[vertexIndex];
        tangent = MeshArena.UnpackTangent(tan[vertexIndex]);
        return true;
    }
}
