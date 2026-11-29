using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>A part whose diffuse has soft alpha draws blended, as the engine draws it (approved-spec, CX775-1 to 4;
/// ADR-0065). Oracle: the coverage each stand-in texture is landed with, and the class the engine's
/// <c>CAurTexture::HasAlpha</c> rule gives it, written out by hand.</summary>
internal static partial class DbSelfCheck
{
    /// <summary>A stand-in GL name and handle for a landed see-through image, never dereferenced.</summary>
    private const uint StName = 7751u;
    private const ulong StHandle = 0xC0FFEE75UL;   // not-an-offset: a stand-in handle value, never dereferenced

    internal static bool SeeThroughApprovedExamplesSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbSelfCheck.SeeThroughApprovedExamples.SelfCheck");
        ExtenderLog? savedTreeLog = PartTree.Log, savedArenaLog = MeshArena.Log;
        TreeHooks savedHooks = TreeHooks.Save();
        PartTree.Log = null;
        MeshArena.Log = null;
        try
        {
            Cx775E1(check);
            Cx775E2(check);
            Cx775E3(check);
            Cx775E4(check);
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
        log.Info(check.Ok ? "DbSelfCheck.SeeThroughApprovedExamples.SelfCheck: passed"
                          : "DbSelfCheck.SeeThroughApprovedExamples.SelfCheck: FAILED (ADR-0065: a soft-alpha diffuse must blend)");
        return check.Ok;
    }

    // Given the runic pillar standing in a lit room
    // When Alloy draws it
    // Then its runes are faint grey marks with the stone showing through them, as with Alloy off, not solid black
    private static void Cx775E1(Checker check) => ExpectBlends(check, "CX775-1", "cx_st_pillar");

    // Given the small purple runic circle (row 7887) lying on a stone floor
    // When Alloy draws it
    // Then the floor shows through its runes and their glow, as with Alloy off, not a flat solid purple
    private static void Cx775E2(Checker check) => ExpectBlends(check, "CX775-2", "cx_st_smallcircle");

    // Given the large purple runic circle (row 7894) lying on a stone floor
    // When Alloy draws it
    // Then the floor shows through it as with Alloy off, and no solid green square covers the floor
    private static void Cx775E3(Checker check) => ExpectBlends(check, "CX775-3", "cx_st_largecircle");

    // Given the spell basin (row 6220)
    // When Alloy draws it
    // Then its water and smoke look as they do with Alloy off
    private static void Cx775E4(Checker check) => ExpectBlends(check, "CX775-4", "cx_st_basin");

    /// <summary>A placeable part on a soft-alpha diffuse with no env map: its recipe and its slot both blend.</summary>
    private static void ExpectBlends(Checker check, string code, string tex)
    {
        (ModelDef model, int p, int r) = SeeThroughPart(tex, TexCoverage.Blended);
        check.Expect(r >= 0 && DrawRecipe.Cls(r) == (int)AlloyClass.Blended,
                     $"{code}: a soft-alpha diffuse classified {(r >= 0 ? (AlloyClass)DrawRecipe.Cls(r) : "no recipe")}, not Blended (ADR-0065)");
        check.Expect(p >= 0 && r >= 0 && AlloyRenderer.SelfCheckSlotClass(p) == AlloyClass.Blended,
                     $"{code}: the part's slot does not draw blended (ADR-0065)");
        ForgetSeeThrough(model, p);
    }

    /// <summary>A one-quad placeable on <paramref name="tex"/>, landed with <paramref name="cov"/>, its recipe
    /// re-asked as the arrival re-asks it. <paramref name="objEnv"/> names an env map on the object, as
    /// <c>Gob::SetEnvironmentMap</c> does; <paramref name="txi"/> is the diffuse's <c>.txi</c> text.</summary>
    private static (ModelDef Model, int Part, int Recipe) SeeThroughPart(string tex, TexCoverage cov,
                                                                       bool texEnv = false, string? objEnv = null,
                                                                       string? txi = null)
    {
        Reset();
        var model = Model(tex + "_mdl", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad(tex) });
        DbId o = NewObject();
        if (!PartTree.Build(o, model)) return (model, -1, -1);
        int p = SceneDb.ObjPartFirst[o.Index] + 1;
        int r = DrawRecipe.Intern(model, 1, plan: false);
        if (r < 0) return (model, p, -1);
        DrawRecipe.Assign(p, r);
        SceneDb.ObjEnvMap[o.Index] = objEnv;
        TexRegistry.Land(DrawRecipe.Tex(r, 0), StName, 16, StHandle, cov, envMap: texEnv);
        if (txi != null) TexRegistry.TxiForCheck(DrawRecipe.Tex(r, 0), txi);
        DrawRecipe.Reclassify();
        return (model, p, r);
    }

    /// <summary>Put a see-through fixture back: no env map on its object, no recipe on its part.</summary>
    private static void ForgetSeeThrough(ModelDef model, int p)
    {
        if (p >= 0)
        {
            SceneDb.ObjEnvMap[SceneDb.PartObj[p].Index] = null;
            DrawRecipe.Assign(p, -1);
        }
        ForgetFixture(model);
    }
}
