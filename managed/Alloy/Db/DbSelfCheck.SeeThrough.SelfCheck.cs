using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>What blending soft alpha must leave alone: an env-mapped blade and a hard cut-out keep the class they had
/// (CX775-5, CX775-6; ADR-0065). Regression tests for behaviour that held before the change. Oracle: the coverage
/// and env map each stand-in is landed with, and the class written out by hand.</summary>
internal static partial class DbSelfCheck
{
    internal static bool SeeThroughHoldsTodaySelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbSelfCheck.SeeThroughHoldsToday.SelfCheck");
        ExtenderLog? savedTreeLog = PartTree.Log, savedArenaLog = MeshArena.Log;
        TreeHooks savedHooks = TreeHooks.Save();
        PartTree.Log = null;
        MeshArena.Log = null;
        try
        {
            ReflectiveBladeStaysSolid(check);
            HardCutoutUnchanged(check);
            PunchthroughCuts(check);
        }
        finally
        {
            PartTree.Log = savedTreeLog;
            Drain();
            PartTree.ResetForCheck();
            MeshArena.ResetForCheck();
            MeshArena.Log = savedArenaLog;
            savedHooks.Restore();
        }
        log.Info(check.Ok ? "DbSelfCheck.SeeThroughHoldsToday.SelfCheck: passed"
                          : "DbSelfCheck.SeeThroughHoldsToday.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>CX775-5: a blade whose soft alpha is reflectivity, by its own <c>.txi</c> env map or by one the game
    /// names on the object, never blends: <c>Material::GetIsOpaque</c> answers opaque for an env-mapped gob.</summary>
    private static void ReflectiveBladeStaysSolid(Checker check)
    {
        (ModelDef model, int p, int r) = SeeThroughPart("cx_st_blade", TexCoverage.Blended, texEnv: true);
        check.Expect(p >= 0 && r >= 0 && AlloyRenderer.SelfCheckSlotClass(p) != AlloyClass.Blended,
                     "CX775-5: a blade whose .txi names an env map draws blended");
        ForgetSeeThrough(model, p);
        (model, p, r) = SeeThroughPart("cx_st_gobblade", TexCoverage.Blended, objEnv: "cx_st_chrome");
        check.Expect(p >= 0 && r >= 0 && AlloyRenderer.SelfCheckSlotClass(p) != AlloyClass.Blended,
                     "CX775-5: a blade the game gave an env map draws blended");
        ForgetSeeThrough(model, p);
    }

    /// <summary>CX775-6: a diffuse whose alpha is only clear or solid stays the depth-writing 0.2 cut-out.</summary>
    private static void HardCutoutUnchanged(Checker check)
    {
        (ModelDef model, int p, int r) = SeeThroughPart("cx_st_fence", TexCoverage.Cutout);
        check.Expect(r >= 0 && DrawRecipe.Cls(r) == (int)AlloyClass.Cutout
                     && AlloyRenderer.SelfCheckSlotClass(p) == AlloyClass.Cutout,
                     "CX775-6: a hard-edged cut-out no longer draws as a cut-out");
        ForgetSeeThrough(model, p);
    }

    /// <summary>A soft-alpha diffuse whose <c>.txi</c> says <c>blending punchthrough</c> (Golarion's <c>nwp_bush01</c>)
    /// is the depth-writing 0.2 cut-out, as the engine's (ONE, ZERO) material draws it, and is not soft alpha.</summary>
    private static void PunchthroughCuts(Checker check)
    {
        (ModelDef model, int p, int r) = SeeThroughPart("cx_st_bush", TexCoverage.Blended, txi: "blending punchthrough\n");
        check.Expect(r >= 0 && DrawRecipe.Cls(r) == (int)AlloyClass.Cutout && !DrawRecipe.Graded(r)
                     && (DrawRecipe.Flags(r) & RecipeFlag.SoftAlpha) == 0
                     && AlloyRenderer.SelfCheckSlotClass(p) == AlloyClass.Cutout,
                     "a soft-alpha diffuse with blending punchthrough does not draw as a cut-out");
        if (r >= 0) TexRegistry.TxiForCheck(DrawRecipe.Tex(r, 0), null);
        ForgetSeeThrough(model, p);
    }
}
