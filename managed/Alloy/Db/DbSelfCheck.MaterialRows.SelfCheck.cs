using System;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><c>cx_materials.2da</c> on a tile and on a placeable. Oracle: the hand-written table and <c>.mtr</c> texts below.</summary>
internal static partial class DbSelfCheck
{
    private const string PaneMtr = "parameter float CxTransmission 0.75\nparameter float CxIor 1.4\ntransparency 1\ncustomshaderfs cx_mr_own\n";
    private const string WallMtr = "texture0 cx_mr_paint\ntwosided 1\nparameter float CxTransmission 0.5\nparameter float Specularity 0.25\n";

    internal static bool MaterialRowsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbSelfCheck.MaterialRows.SelfCheck");
        ExtenderLog? savedTreeLog = PartTree.Log, savedArenaLog = MeshArena.Log, savedRecipeLog = DrawRecipe.Log;
        TreeHooks savedHooks = TreeHooks.Save();
        object rows = MaterialRows.TakeForCheck();
        (PartTree.Log, MeshArena.Log, DrawRecipe.Log) = (null, null, null);
        try
        {
            RowsSplitATile(check);
            RowsReachAPlaceable(check);
        }
        finally
        {
            MaterialRows.PutBackForCheck(rows);
            PartTree.Log = savedTreeLog;
            Drain();
            PartTree.ResetForCheck();
            MeshArena.ResetForCheck();
            (MeshArena.Log, DrawRecipe.Log) = (savedArenaLog, savedRecipeLog);
            savedHooks.Restore();
        }
        log.Info(check.Ok ? "DbSelfCheck.MaterialRows.SelfCheck: passed" : "DbSelfCheck.MaterialRows.SelfCheck: FAILED");
        return check.Ok;
    }

    private static void PutRows(StandInFiles files, string rows)
        => files.Put(MaterialRows.ResRef, ResTypes.TwoDa, "2DA V2.0\n\nModel Part Texture Material\n" + rows);

    /// <summary>What recipe <paramref name="r"/> lets through, as its row carries it; -1 for no recipe.</summary>
    private static float Through(int r) => r < 0 ? -1f : DrawRecipe.Params(r).Glass.X;

    /// <summary>Four nodes of one texture: with no table one mesh. A row on one of them, by its name, takes that one out, and the merged
    /// rest draws as before.</summary>
    private static void RowsSplitATile(Checker check)
    {
        using var files = new StandInFiles();
        files.Put("cx_mr_pane", StandInFiles.Mtr, PaneMtr);
        Reset();
        ModelDef Tile() => Model("cx_mr_tile", [-1, 0, 0, 0, 0], [NodeKind.Dummy, NodeKind.TriMesh, NodeKind.TriMesh, NodeKind.TriMesh, NodeKind.TriMesh],
                                 [null, Quad("cx_mr_tex"), Quad("cx_mr_tex", 1f), Quad("cx_mr_tex", 2f), Quad("cx_mr_tex", 3f)],
                                 ["cx_mr_tile", "wall1", "Pane1", "pane2", "wall2"]);
        ModelDef plain = Tile();
        MtrFeed.Warm(plain);
        TileBuild.MergePlan whole = TileBuild.Plan(plain);
        check.Expect(whole.Members.Length == 1 && whole.Members[0].Length == 4, "a tile of one material is not one mesh without a table");
        check.Expect(Through(DrawRecipe.Intern(plain, 1)) == 0f, "a tile lets light through without a table");

        PutRows(files, "0 cx_mr_t* pane* **** cx_mr_pane\n");
        MaterialRows.Sync(1);
        ModelDef split = Tile();
        MtrFeed.Warm(split);
        TileBuild.MergePlan plan = TileBuild.Plan(split);
        check.Expect(plan.Members.Length == 2 && plan.Members[0] is [1, 4] && plan.Members[1] is [2, 3],
                     "the panes a row names are not one mesh and the walls another");
        int wall = DrawRecipe.Intern(split, 1), pane = DrawRecipe.Intern(split, 2);
        check.Expect(Through(wall) == 0f && Through(pane) == 0.75f, $"the walls let {Through(wall)} through and the panes {Through(pane)}");
        check.Expect(pane >= 0 && DrawRecipe.TexName(pane, 0) == "cx_mr_tex", "a pane lost its own texture to a material that names none");
        foreach (ModelDef m in (ModelDef[])[plain, split]) { ForgetFixture(m); TileBuild.Forget(m); }
    }

    /// <summary>A placeable that stands while the table changes: the material laid over its own, the exemption, a script's swap by the name it
    /// swaps in, a new file of the material, and no table.</summary>
    private static void RowsReachAPlaceable(Checker check)
    {
        using var files = new StandInFiles();
        files.Put("cx_mr_pane", StandInFiles.Mtr, PaneMtr);
        files.Put("cx_mr_wall", StandInFiles.Mtr, WallMtr);
        files.Remove(MaterialRows.ResRef, ResTypes.TwoDa);
        MaterialRows.Sync(2);
        Reset();
        ModelDef model = Model("cx_mr_plc", [-1, 0], [NodeKind.Dummy, NodeKind.TriMesh], [null, Quad("cx_mr_wall")]);
        MtrFeed.Warm(model);
        int p = Place(model), r = p >= 0 ? SceneDb.PartRecipe[p] : -1;
        check.Expect(Through(r) == 0.5f, "the placeable does not draw its own material");

        PutRows(files, "0 cx_mr_plc **** cx_mr_wall cx_mr_pane\n");
        MaterialRows.Sync(3);
        MtrDef? laid = r < 0 ? null : DrawRecipe.Mtr(r);
        check.Expect(p >= 0 && SceneDb.PartRecipe[p] == r && Through(r) == 0.75f, $"a table read while it stands reaches the placeable as {Through(r)}");
        check.Expect(laid is { Name: "cx_mr_wall", TwoSided: true, Transparency: true, ShaderFs.Length: 0 } && DrawRecipe.TexName(r, 0) == "cx_mr_paint"
                     && DrawRecipe.Params(r).Specularity == 0.25f, "what the row's material leaves out is not the placeable's own any more");
        check.Expect(p >= 0 && SceneDb.PartMtr[p] is { Transparency: false }, "the part's own material, which scripts name, was changed");

        files.Put("cx_mr_pane", StandInFiles.Mtr, "parameter float CxTransmission 0.125\n");
        Override("cx_mr_pane");
        check.Expect(Through(r) == 0.125f, $"a new file of the row's material reaches the placeable as {Through(r)}");

        int swapped = DrawRecipe.InternOverride(model, 1, MtrDef.ResolveImmediate("cx_mr_pane"), plan: false);
        check.Expect(DrawRecipe.TexName(swapped, 0) == "cx_mr_wall" && swapped != r, "a swapped-in material does not draw as it would by itself");
        PutRows(files, "0 cx_mr_plc **** cx_mr_wall cx_mr_pane\n1 cx_mr_plc **** cx_mr_* ****\n");
        MaterialRows.Sync(4);
        check.Expect(Through(r) == 0f && Through(swapped) == 0f && DrawRecipe.Mtr(r) is { TwoSided: true },
                     $"a later row that keeps them off glass leaves {Through(r)} and, on the swapped one, {Through(swapped)}");

        files.Remove(MaterialRows.ResRef, ResTypes.TwoDa);
        MaterialRows.Sync(5);
        check.Expect(Through(r) == 0.5f && Through(swapped) == 0.125f, "without the table they do not draw as they did before it");
        ForgetFixture(model);
    }
}
