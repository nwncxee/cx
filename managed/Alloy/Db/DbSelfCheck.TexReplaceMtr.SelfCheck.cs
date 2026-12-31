using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>End-to-end 1:1 vanilla parity self-checks for GitHub Issue #516 (<c>Gob::ReplaceTexture</c>,
/// <c>Gob::RestoreTexture</c>, synchronous <c>.mtr</c> swaps, tangent gating on runtime material swaps, dynamic
/// recipes, and <c>OverrideReset</c> / <c>DrawRecipe.Forget</c> lifecycle). Oracle: hand-written <c>.mtr</c> fixtures
/// served via <see cref="StandInFiles"/> and expected vanilla outputs verified in <c>nwmain-linux</c> and
/// <c>nwmain.exe</c>.</summary>
internal static partial class DbSelfCheck
{
    private const string TrmMaps =
        "texture1 cx_trm_n\n"
      + "texture2 cx_trm_s\n"
      + "texture3 cx_trm_r\n"
      + "texture4 cx_trm_h\n"
      + "texture5 cx_trm_g\n";

    private const string TrmFullMtr =
        "texture0 cx_trm_full_d\n"
      + "texture1 cx_trm_full_n\n"
      + "texture2 cx_trm_full_s\n"
      + "texture3 cx_trm_full_r\n"
      + "texture4 cx_trm_full_h\n"
      + "texture5 cx_trm_full_g\n"
      + "parameter float CxRoughness 0.25\n"
      + "twosided 1\n"
      + "renderhint NormalAndSpecMapped\n";

    internal static bool TexReplaceMtrSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbSelfCheck.TexReplaceMtr.SelfCheck");
        ExtenderLog? savedTreeLog = PartTree.Log, savedArenaLog = MeshArena.Log;
        TreeHooks savedHooks = TreeHooks.Save();
        PartTree.Log = null;
        MeshArena.Log = null;
        try
        {
            TrmAllCards(check);
            TrmFullFeaturesAndIsolation(check);
            TrmMapsOnlyKeepsBitmap(check);
            TrmChainedSwapsAndRestore(check);
            TrmTangentlessGating(check);
            TrmStockBlackIsSaid(check);
            TrmMapReplaceAndVfxEmptyFrom(check);
            TrmDynamicRecipeSwap(check);
            TrmUnwarmedAndLifecycleHygiene(check);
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
        log.Info(check.Ok ? "DbSelfCheck.TexReplaceMtr.SelfCheck: passed"
                          : "DbSelfCheck.TexReplaceMtr.SelfCheck: FAILED");
        return check.Ok;
    }

    private readonly record struct CardCase(
        string Id,
        string Bitmap,
        string MaterialName,
        string From,
        string To,
        string ExpectTex0,
        string ExpectTex1,
        bool ExpectOverride,
        string? ExpectMtrName);

    /// <summary>Covers all 17 Issue #516 cards (a-q) via script replay (<c>Restore</c> then <c>Replace</c>) plus
    /// direct no-<c>Restore</c> calls on separate-name <c>materialname</c> parts.</summary>
    private static void TrmAllCards(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        DbFeed._inSelfCheck = true;
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_trm_grey", StandInFiles.Mtr, "texture0 cx_trm_grey_d\ntexture1 cx_trm_grey_n\n");
            files.Put("cx_trm_gmaps", StandInFiles.Mtr, "texture1 cx_trm_grey_n\n");
            files.Put("cx_trm_sep", StandInFiles.Mtr, "texture0 cx_trm_sep_d\ntexture1 cx_trm_sep_n\nrenderhint NormalAndSpecMapped\n");
            files.Put("cx_trm_smaps", StandInFiles.Mtr, "texture1 cx_trm_sep_n\nrenderhint NormalAndSpecMapped\n");
            files.Put("cx_trm_mred", StandInFiles.Mtr, "texture0 cx_trm_red_d\ntexture1 cx_trm_red_n\nrenderhint NormalAndSpecMapped\n");

            CardCase[] cards =
            [
                // Same-name .mtr with texture0 (a-d)
                new("a", "cx_trm_grey", "", "cx_trm_grey", "cx_trm_red", "cx_trm_grey_d", "cx_trm_grey_n", false, "cx_trm_grey"),
                new("b", "cx_trm_grey", "", "cx_trm_grey_d", "cx_trm_red", "cx_trm_grey_d", "cx_trm_grey_n", false, "cx_trm_grey"),
                new("c", "cx_trm_grey", "", "cx_trm_grey", "cx_trm_mred", "cx_trm_red_d", "cx_trm_red_n", true, "cx_trm_mred"),
                new("d", "cx_trm_grey", "", "cx_trm_grey_d", "cx_trm_mred", "cx_trm_grey_d", "cx_trm_grey_n", false, "cx_trm_grey"),
                // Same-name .mtr maps-only, no texture0 (e-f)
                new("e", "cx_trm_gmaps", "", "cx_trm_gmaps", "cx_trm_red", "cx_trm_red", "cx_trm_grey_n", false, "cx_trm_gmaps"),
                new("f", "cx_trm_gmaps", "", "cx_trm_gmaps", "cx_trm_mred", "cx_trm_red_d", "cx_trm_red_n", true, "cx_trm_mred"),
                // Separate-name .mtr with texture0: Restore drops cx_trm_sep before replaying (g-k, n, p)
                new("g", "cx_trm_bgrey", "cx_trm_sep", "cx_trm_bgrey", "cx_trm_red", "cx_trm_red", "", true, null),
                new("h", "cx_trm_bgrey", "cx_trm_sep", "cx_trm_sep", "cx_trm_red", "cx_trm_bgrey", "", true, null),
                new("i", "cx_trm_bgrey", "cx_trm_sep", "cx_trm_sep_d", "cx_trm_red", "cx_trm_bgrey", "", true, null),
                new("j/n", "cx_trm_bgrey", "cx_trm_sep", "cx_trm_bgrey", "cx_trm_mred", "cx_trm_red_d", "cx_trm_red_n", true, "cx_trm_mred"),
                new("k/p", "cx_trm_bgrey", "cx_trm_sep", "cx_trm_sep", "cx_trm_mred", "cx_trm_bgrey", "", true, null),
                new("k2", "cx_trm_bgrey", "cx_trm_sep", "cx_trm_sep_d", "cx_trm_mred", "cx_trm_bgrey", "", true, null),
                // Separate-name .mtr maps-only: Restore drops cx_trm_smaps before replaying (l, m, o, q)
                new("l", "cx_trm_bgrey", "cx_trm_smaps", "cx_trm_bgrey", "cx_trm_red", "cx_trm_red", "", true, null),
                new("m", "cx_trm_bgrey", "cx_trm_smaps", "cx_trm_smaps", "cx_trm_red", "cx_trm_bgrey", "", true, null),
                new("o", "cx_trm_bgrey", "cx_trm_smaps", "cx_trm_bgrey", "cx_trm_mred", "cx_trm_red_d", "cx_trm_red_n", true, "cx_trm_mred"),
                new("q", "cx_trm_bgrey", "cx_trm_smaps", "cx_trm_smaps", "cx_trm_mred", "cx_trm_bgrey", "", true, null),
            ];

            foreach (CardCase c in cards)
            {
                Reset();
                DbFeed.TakeFrame();
                ModelDef mdl = TrmModel("cx_trm_card_" + c.Id, c.Bitmap, c.MaterialName, tangents: true);
                MtrFeed.Warm(mdl);
                (DbId obj, int p) = SpawnDbObject(mdl);

                // CNWCObject::ApplyTextureReplaceList runs RestoreTexture before replaying each (from, to)
                ObjectTex.Restore(obj);
                ObjectTex.Replace(obj, c.From, c.To);
                DbFeed.TakeFrame();

                int r = SceneDb.PartRecipe[p];
                string got0 = EffectiveTex(p, 0);
                string got1 = r >= 0 ? DrawRecipe.TexName(r, 1) : "";
                string? gotMtr = SceneDb.PartMtr[p]?.Name;
                check.Expect(r >= 0
                             && string.Equals(got0, c.ExpectTex0, StringComparison.OrdinalIgnoreCase)
                             && string.Equals(got1, c.ExpectTex1, StringComparison.OrdinalIgnoreCase)
                             && SceneDb.PartMtrOverride[p] == c.ExpectOverride
                             && string.Equals(gotMtr, c.ExpectMtrName, StringComparison.OrdinalIgnoreCase),
                             $"card {c.Id}: ({c.From}->{c.To}) gave tex0='{got0}' (want '{c.ExpectTex0}'), "
                           + $"tex1='{got1}' (want '{c.ExpectTex1}'), ov={SceneDb.PartMtrOverride[p]} (want {c.ExpectOverride}), mtr='{gotMtr ?? "null"}'");

                CleanupDbObjects(mdl);
            }

            // Direct (no-Restore) Gob::ReplaceTexture on separate-name materialname
            Reset();
            DbFeed.TakeFrame();
            ModelDef sep = TrmModel("cx_trm_direct_sep", "cx_trm_bgrey", "cx_trm_sep", tangents: true);
            MtrFeed.Warm(sep);
            (DbId sepObj, int sepP) = SpawnDbObject(sep);
            check.Expect(ObjectTex.Replace(sepObj, "cx_trm_sep_d", "cx_trm_red") == 0,
                         "direct plain replace naming texture0 inside separate-name .mtr must be refused");
            check.Expect(ObjectTex.Replace(sepObj, "cx_trm_sep", "cx_trm_mred") == 1,
                         "direct swap naming current separate-name .mtr must swap to cx_trm_mred");
            DbFeed.TakeFrame();
            check.Expect(EffectiveTex(sepP, 0) == "cx_trm_red_d" && DrawRecipe.TexName(SceneDb.PartRecipe[sepP], 1) == "cx_trm_red_n",
                         "direct separate-name .mtr swap did not bind new texture0 and normal map");
            CleanupDbObjects(sep);

            // Direct plain replace on separate-name maps-only .mtr keeps sep_n and changes diffuse
            Reset();
            DbFeed.TakeFrame();
            ModelDef smaps = TrmModel("cx_trm_direct_smaps", "cx_trm_bgrey", "cx_trm_smaps", tangents: true);
            MtrFeed.Warm(smaps);
            (DbId smObj, int smP) = SpawnDbObject(smaps);
            check.Expect(ObjectTex.Replace(smObj, "cx_trm_bgrey", "cx_trm_red") == 1,
                         "direct plain replace on separate-name maps-only .mtr should take on bitmap");
            DbFeed.TakeFrame();
            check.Expect(EffectiveTex(smP, 0) == "cx_trm_red" && DrawRecipe.TexName(SceneDb.PartRecipe[smP], 1) == "cx_trm_sep_n",
                         "direct plain replace on separate-name maps-only .mtr lost its normal map");
            CleanupDbObjects(smaps);
        }
        finally
        {
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    /// <summary>Full <c>.mtr</c> swap (maps 0..5, PBR float params, <c>twosided</c>) and per-instance isolation
    /// across two objects sharing one <see cref="ModelDef"/>.</summary>
    private static void TrmFullFeaturesAndIsolation(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        DbFeed._inSelfCheck = true;
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_trm_full", StandInFiles.Mtr, TrmFullMtr);
            Reset();
            DbFeed.TakeFrame();
            ModelDef mdl = TrmModel("cx_trm_iso", "cx_trm_base", "", tangents: true);
            MtrFeed.Warm(mdl);
            (DbId objA, int pA) = SpawnDbObject(mdl);
            (DbId objB, int pB) = SpawnDbObject(mdl);
            int rOrig = SceneDb.PartRecipe[pB];

            check.Expect(ObjectTex.Replace(objA, "cx_trm_base", "cx_trm_full") == 1,
                         "swapping instance A to cx_trm_full did not report 1");
            DbFeed.TakeFrame();

            int rA = SceneDb.PartRecipe[pA], rB = SceneDb.PartRecipe[pB];
            check.Expect(rA >= 0 && rA != rOrig && rB == rOrig,
                         "swapped instance A must get an override recipe while untouched instance B keeps the shared recipe");
            string[] want = ["cx_trm_full_d", "cx_trm_full_n", "cx_trm_full_s", "cx_trm_full_r", "cx_trm_full_h", "cx_trm_full_g"];
            bool mapsOk = true;
            for (int s = 0; s < want.Length; s++)
                if (DrawRecipe.TexName(rA, s) != want[s]) mapsOk = false;
            check.Expect(mapsOk, "all 6 texture slots (diffuse + 5 maps) must follow the swapped .mtr");
            check.Expect((DrawRecipe.Flags(rA) & RecipeFlag.TwoSided) != 0 && (DrawRecipe.Flags(rB) & RecipeFlag.TwoSided) == 0,
                         "twosided 1 must land on swapped instance A alone");
            check.Expect(MathF.Abs(DrawRecipe.Params(rA).Ext.Ext0.Y - 0.25f) < 1e-5f
                         && DrawRecipe.Params(rB).Ext.Ext0.Y < 0f,
                         "parameter float CxRoughness 0.25 must land on swapped instance A alone");
            check.Expect(DrawRecipe.TexName(rB, 0) == "cx_trm_base" && DrawRecipe.TexName(rB, 1) == "",
                         "instance B's shared recipe must remain unmodified");

            CleanupDbObjects(mdl);
        }
        finally
        {
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    /// <summary>A swapped <c>.mtr</c> with maps only (no <c>texture0</c>) clears any prior plain diffuse override
    /// (matching <c>Material::ClearTextures</c>), keeps the mesh's bitmap in slot 0, and binds maps 1..5.</summary>
    private static void TrmMapsOnlyKeepsBitmap(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        DbFeed._inSelfCheck = true;
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_trm_mapsonly", StandInFiles.Mtr, TrmMaps);
            Reset();
            DbFeed.TakeFrame();
            ModelDef mdl = TrmModel("cx_trm_mapsonly_mdl", "cx_trm_base", "", tangents: true);
            MtrFeed.Warm(mdl);
            (DbId obj, int p) = SpawnDbObject(mdl);

            check.Expect(ObjectTex.Replace(obj, "cx_trm_base", "cx_trm_temp") == 1 && Shows(p) == "cx_trm_temp",
                         "precondition plain swap to cx_trm_temp failed");
            check.Expect(ObjectTex.Replace(obj, "cx_trm_base", "cx_trm_mapsonly") == 1,
                         "swap to maps-only .mtr failed");
            DbFeed.TakeFrame();

            int r = SceneDb.PartRecipe[p];
            check.Expect(Shows(p) == "" && SceneDb.PartTexId[p * PartSlots.Slots] == 0,
                         "material refresh did not clear prior plain PartTexId override");
            check.Expect(r >= 0 && EffectiveTex(p, 0) == "cx_trm_base" && DrawRecipe.TexName(r, 0) == "cx_trm_base",
                         "maps-only .mtr must keep the mesh bitmap as slot 0 diffuse");
            check.Expect(DrawRecipe.TexName(r, 1) == "cx_trm_n"
                         && DrawRecipe.TexName(r, 2) == "cx_trm_s"
                         && DrawRecipe.TexName(r, 3) == "cx_trm_r"
                         && DrawRecipe.TexName(r, 4) == "cx_trm_h"
                         && DrawRecipe.TexName(r, 5) == "cx_trm_g",
                         "maps-only .mtr did not bind slots 1..5");

            CleanupDbObjects(mdl);
        }
        finally
        {
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    /// <summary>Chained swaps (by original name, live current <c>.mtr</c> name, and script replay) plus
    /// <c>Restore</c> back to original bare mesh or original same-name <c>.mtr</c>.</summary>
    private static void TrmChainedSwapsAndRestore(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        DbFeed._inSelfCheck = true;
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_trm_ma", StandInFiles.Mtr, "texture0 cx_trm_a_d\n");
            files.Put("cx_trm_mb", StandInFiles.Mtr, "texture0 cx_trm_b_d\n");
            files.Put("cx_trm_orig", StandInFiles.Mtr, "texture0 cx_trm_orig_d\n");
            Reset();
            DbFeed.TakeFrame();

            // 1. Plain mesh: live chain orig -> mA -> mB, replay (orig, mA) + (mA, mB), Restore -> bare mesh
            ModelDef bareMdl = TrmModel("cx_trm_chain_bare", "cx_trm_base", "", tangents: false);
            MtrFeed.Warm(bareMdl);
            (DbId bObj, int bP) = SpawnDbObject(bareMdl);
            int bOrigRecipe = SceneDb.PartRecipe[bP];

            check.Expect(ObjectTex.Replace(bObj, "cx_trm_base", "cx_trm_ma") == 1, "step 1 base -> mA failed");
            check.Expect(ObjectTex.Replace(bObj, "cx_trm_ma", "cx_trm_mb") == 1, "step 2 current mA -> mB failed");
            DbFeed.TakeFrame();
            check.Expect(EffectiveTex(bP, 0) == "cx_trm_b_d" && SceneDb.PartMtr[bP]?.Name == "cx_trm_mb",
                         "live chain base -> mA -> mB did not land on mB");

            // Replay list: Restore + (base, mA) + (mA, mB)
            ObjectTex.Restore(bObj);
            ObjectTex.Replace(bObj, "cx_trm_base", "cx_trm_ma");
            ObjectTex.Replace(bObj, "cx_trm_ma", "cx_trm_mb");
            DbFeed.TakeFrame();
            check.Expect(EffectiveTex(bP, 0) == "cx_trm_b_d" && SceneDb.PartMtr[bP]?.Name == "cx_trm_mb",
                         "script replay (base,mA)+(mA,mB) did not land on mB");

            // Restore back to bare mesh (no .mtr) and shared recipe
            ObjectTex.Restore(bObj);
            DbFeed.TakeFrame();
            check.Expect(SceneDb.PartMtr[bP] == null && !SceneDb.PartMtrOverride[bP]
                         && EffectiveTex(bP, 0) == "cx_trm_base" && SceneDb.PartRecipe[bP] == bOrigRecipe,
                         "Restore after .mtr swap on bare mesh did not return to shared bare recipe");
            CleanupDbObjects(bareMdl);

            // 2. Same-name .mtr: swap orig -> mB, then Restore returns to cx_trm_orig shared recipe
            Reset();
            DbFeed.TakeFrame();
            ModelDef sameMdl = TrmModel("cx_trm_chain_same", "cx_trm_orig", "", tangents: false);
            MtrFeed.Warm(sameMdl);
            (DbId sObj, int sP) = SpawnDbObject(sameMdl);
            int sOrigRecipe = SceneDb.PartRecipe[sP];

            check.Expect(ObjectTex.Replace(sObj, "cx_trm_orig", "cx_trm_mb") == 1, "same-name orig -> mB failed");
            DbFeed.TakeFrame();
            check.Expect(EffectiveTex(sP, 0) == "cx_trm_b_d", "same-name orig -> mB diffuse mismatch");

            ObjectTex.Restore(sObj);
            DbFeed.TakeFrame();
            check.Expect(SceneDb.PartMtr[sP]?.Name == "cx_trm_orig" && !SceneDb.PartMtrOverride[sP]
                         && EffectiveTex(sP, 0) == "cx_trm_orig_d" && SceneDb.PartRecipe[sP] == sOrigRecipe,
                         "Restore after swap on same-name .mtr did not return to original cx_trm_orig shared recipe");
            CleanupDbObjects(sameMdl);
        }
        finally
        {
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    /// <summary>A mesh without tangents and without <c>renderhint</c> swapped at runtime to a stock-shader
    /// <c>.mtr</c> draws color only (slots 1..5 gated off), whereas a custom shader pair or a mesh with tangents
    /// reads all maps 1..5.</summary>
    private static void TrmTangentlessGating(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        DbFeed._inSelfCheck = true;
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_trm_stock_nm", StandInFiles.Mtr, "texture0 cx_trm_snm_d\nrenderhint NormalAndSpecMapped\n" + TrmMaps);
            files.Put("cx_trm_custom_nm", StandInFiles.Mtr,
                      "customshadervs cx_trm_vs\ncustomshaderfs cx_trm_fs\ntexture0 cx_trm_cnm_d\n" + TrmMaps);

            // 1. Tangentless, no renderhint swapped to stock-shader .mtr -> color only
            Reset();
            DbFeed.TakeFrame();
            ModelDef noTan = TrmModel("cx_trm_notan", "cx_trm_base", "", tangents: false);
            MtrFeed.Warm(noTan);
            (DbId ntObj, int ntP) = SpawnDbObject(noTan);
            ObjectTex.Replace(ntObj, "cx_trm_base", "cx_trm_stock_nm");
            DbFeed.TakeFrame();
            int rNoTan = SceneDb.PartRecipe[ntP];
            bool gatedOff = rNoTan >= 0 && DrawRecipe.TexName(rNoTan, 0) == "cx_trm_snm_d";
            for (int s = 1; s <= 5; s++)
                if (DrawRecipe.TexName(rNoTan, s) != "") gatedOff = false;
            check.Expect(gatedOff,
                         "tangentless mesh without renderhint swapped to stock-shader .mtr must draw color only (slots 1..5 empty)");

            // 2. Same tangentless mesh swapped to customShaderVS/FS .mtr -> maps 1..5 active
            ObjectTex.Replace(ntObj, "cx_trm_stock_nm", "cx_trm_custom_nm");
            DbFeed.TakeFrame();
            int rCustom = SceneDb.PartRecipe[ntP];
            bool customMaps = rCustom >= 0 && DrawRecipe.TexName(rCustom, 0) == "cx_trm_cnm_d"
                              && DrawRecipe.TexName(rCustom, 1) == "cx_trm_n" && DrawRecipe.TexName(rCustom, 5) == "cx_trm_g";
            check.Expect(customMaps,
                         "tangentless mesh swapped to customShaderVS/FS .mtr must still bind maps 1..5");
            CleanupDbObjects(noTan);

            // 3. Mesh built with tangents swapped to the same stock-shader .mtr -> maps 1..5 active
            Reset();
            DbFeed.TakeFrame();
            ModelDef tan = TrmModel("cx_trm_withtan", "cx_trm_base", "", tangents: true);
            MtrFeed.Warm(tan);
            (DbId tObj, int tP) = SpawnDbObject(tan);
            ObjectTex.Replace(tObj, "cx_trm_base", "cx_trm_stock_nm");
            DbFeed.TakeFrame();
            int rTan = SceneDb.PartRecipe[tP];
            check.Expect(rTan >= 0 && DrawRecipe.TexName(rTan, 0) == "cx_trm_snm_d"
                         && DrawRecipe.TexName(rTan, 1) == "cx_trm_n" && DrawRecipe.TexName(rTan, 5) == "cx_trm_g",
                         "mesh with tangents swapped to stock-shader .mtr must bind maps 1..5");
            CleanupDbObjects(tan);
        }
        finally
        {
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    /// <summary>A material that names a shader pair reading tangents, on a model without any, is black in the stock client:
    /// <c>cx.log</c> names the two, once. Oracle: the stock <c>fslit_nm</c>'s defines, and <c>inc_transform</c>'s
    /// normalize of a tangent the mesh does not have.</summary>
    private static void TrmStockBlackIsSaid(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        ExtenderLog? wasLog = DrawRecipe.Log;
        string[] had = MtrParams.TakePairsForCheck();
        DbFeed._inSelfCheck = true;
        try
        {
            const ushort shd = ShaderResource.ResTypeShd;
            const string pair = "customshadervs cx_trm_nmv\ncustomshaderfs cx_trm_nmf\n", hint = "renderhint NormalAndSpecMapped\n";
            using var files = new StandInFiles();
            files.Put("cx_trm_nmv", shd, "#define SHADER_TYPE 1\n#define NORMAL_MAP 1\n");
            files.Put("cx_trm_nmf", shd, "#define SHADER_TYPE 2\n#define NORMAL_MAP 1\n#define HEIGHT_MAP 1\n");
            files.Put("cx_trm_flatf", shd, "#define SHADER_TYPE 2\n#define SPECULAR_MAP 1\n");
            files.Put("cx_trm_bpair", StandInFiles.Mtr, pair + hint + "texture0 cx_trm_d\ntexture1 cx_trm_n\n");
            files.Put("cx_trm_bhigh", StandInFiles.Mtr, pair + hint + "texture0 cx_trm_d\ntexture4 cx_trm_h\n");
            files.Put("cx_trm_bspec", StandInFiles.Mtr, pair + hint + "texture0 cx_trm_d\ntexture1 null\ntexture2 cx_trm_s\n");
            files.Put("cx_trm_bhint", StandInFiles.Mtr, hint + "texture0 cx_trm_d\n" + TrmMaps);
            files.Put("cx_trm_bown", StandInFiles.Mtr, "customshadervs cx_trm_nmv\ncustomshaderfs cx_trm_flatf\ntexture0 cx_trm_d\n" + TrmMaps);
            var said = new List<string>();
            DrawRecipe.Log = new ExtenderLog { Tap = said.Add };

            int Warnings(string to, bool tangents, string model)
            {
                said.Clear();
                Reset();
                DbFeed.TakeFrame();
                ModelDef m = TrmModel(model, "cx_trm_base", "", tangents);
                MtrFeed.Warm(m);
                (DbId obj, _) = SpawnDbObject(m);
                ObjectTex.Replace(obj, "cx_trm_base", to);
                DbFeed.TakeFrame();
                CleanupDbObjects(m);
                return said.FindAll(l => l.Contains("draws it black") && l.Contains($"\"{to}\"") && l.Contains($"\"{model}\"")).Count;
            }

            check.Expect(Warnings("cx_trm_bpair", false, "cx_trm_bare") == 1, "a normal map under a named pair on a model with no tangents is not reported");
            check.Expect(Warnings("cx_trm_bpair", false, "cx_trm_bare") == 0, "the same material on the same model is reported twice");
            check.Expect(Warnings("cx_trm_bhigh", false, "cx_trm_bare") == 0, "a height map alone, which stock draws, is reported");
            check.Expect(Warnings("cx_trm_bpair", true, "cx_trm_tan") == 0, "a model with tangents is reported");
            check.Expect(Warnings("cx_trm_bspec", false, "cx_trm_bare") == 0, "a pair with no normal map bound is reported");
            check.Expect(Warnings("cx_trm_bhint", false, "cx_trm_bare") == 0, "a material naming no pair, which stock draws in color only, is reported");
            check.Expect(Warnings("cx_trm_bown", false, "cx_trm_bare") == 0, "a pair whose shader reads no tangent is reported");
        }
        finally
        {
            DrawRecipe.Log = wasLog;
            MtrParams.PutPairsForCheck(had);
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    /// <summary>Replacing a map texture inside an <c>.mtr</c> is a no-op; empty-<c>from</c> VFX <c>.mtr</c>
    /// replaces every mesh part and is cleanly undone by <c>Restore</c> or a PLT replace.</summary>
    private static void TrmMapReplaceAndVfxEmptyFrom(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        DbFeed._inSelfCheck = true;
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_trm_orig", StandInFiles.Mtr, "texture0 cx_trm_orig_d\ntexture1 cx_trm_orig_n\n");
            files.Put("cx_trm_vfx", StandInFiles.Mtr, "texture0 cx_trm_vfx_d\ntwosided 1\n");
            Reset();
            DbFeed.TakeFrame();

            ModelDef mdl = TrmModel("cx_trm_vfx_mdl", "cx_trm_orig", "", tangents: true);
            MtrFeed.Warm(mdl);
            (DbId obj, int p) = SpawnDbObject(mdl);
            int r0 = SceneDb.PartRecipe[p];

            check.Expect(ObjectTex.Replace(obj, "cx_trm_orig_n", "cx_trm_other_n") == 0,
                         "replacing a map inside an .mtr must be a no-op");
            DbFeed.TakeFrame();
            check.Expect(SceneDb.PartRecipe[p] == r0 && DrawRecipe.TexName(r0, 1) == "cx_trm_orig_n",
                         "map replace altered the recipe");

            // Empty from VFX .mtr replaces mesh part, skips dummy node
            check.Expect(ObjectTex.Replace(obj, "", "cx_trm_vfx") == 1,
                         "empty-from VFX .mtr replace should match 1 mesh part (skipping dummy)");
            DbFeed.TakeFrame();
            check.Expect(EffectiveTex(p, 0) == "cx_trm_vfx_d" && SceneDb.PartMtr[p]?.Name == "cx_trm_vfx",
                         "VFX .mtr did not apply");

            // PLT replace strips prior VFX .mtr override back to built-in cx_trm_orig (whose texture0 keeps PLT stood down)
            Span<int> rows = stackalloc int[SceneDb.PltLayers];
            for (int l = 0; l < SceneDb.PltLayers; l++) rows[l] = l + 1;
            check.Expect(ObjectTex.Replace(obj, "cx_trm_orig", "cx_trm_plt", rows: rows, kind: TexKind.Plt) == 1,
                         "PLT replace over VFX .mtr should refresh back to built-in material");
            DbFeed.TakeFrame();
            check.Expect(!SceneDb.PartMtrOverride[p] && SceneDb.PartMtr[p]?.Name == "cx_trm_orig"
                         && EffectiveTex(p, 0) == "cx_trm_orig_d" && Shows(p) == "" && SceneDb.PartPltOwn[p],
                         "PLT replace over VFX .mtr did not restore built-in material, keep texture0 and pin the rows");

            CleanupDbObjects(mdl);

            // Empty from VFX .mtr over plain PLT mesh followed by Restore + PLT overwrite on bare part
            Reset();
            DbFeed.TakeFrame();
            ModelDef bareMdl = TrmModel("cx_trm_chest003", "cx_trm_chest001", "", tangents: false);
            MtrFeed.Warm(bareMdl);
            (DbId bObj, int bP) = SpawnDbObject(bareMdl);
            check.Expect(ObjectTex.Replace(bObj, "", "cx_trm_vfx") == 1, "empty-from VFX on bare mesh failed");
            check.Expect(ObjectTex.Replace(bObj, "cx_trm_chest003", "cx_trm_plt42", rows: rows, kind: TexKind.Plt) == 1,
                         "PLT graft replace over VFX .mtr on bare mesh failed");
            DbFeed.TakeFrame();
            check.Expect(!SceneDb.PartMtrOverride[bP] && SceneDb.PartMtr[bP] == null
                         && Shows(bP) == "cx_trm_plt42" && SceneDb.PartPltOwn[bP],
                         "PLT graft replace did not strip VFX .mtr and apply PLT override + rows");
            CleanupDbObjects(bareMdl);
        }
        finally
        {
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    /// <summary>Seated dynamic dangly recipe (<see cref="DrawRecipe.InternDynamic"/>) updates in place on
    /// <see cref="ObjectTex.Replace"/> / <see cref="ObjectTex.Restore"/> without gaining <see cref="RecipeFlag.Skinned"/>
    /// or losing its private arena range.</summary>
    private static void TrmDynamicRecipeSwap(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        bool skinning = AlloyRenderer.SelfCheckSkinning(true);
        DbFeed._inSelfCheck = true;
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_trm_dyn_mtr", StandInFiles.Mtr, "texture0 cx_trm_dyn_d\ntexture1 cx_trm_dyn_n\nrenderhint NormalAndSpecMapped\n");
            Reset();
            DbFeed.TakeFrame();

            MeshDef mesh = Quad("cx_trm_dyn_base");
            mesh.Tangents = new[] { Vector4.UnitX, Vector4.UnitX, Vector4.UnitX, Vector4.UnitX };
            var model = Model("cx_trm_dynmdl", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.Dangly },
                              new MeshDef?[] { null, mesh });
            model.Nodes[1].Rig = new CX.Alloy.Physics.DanglyRig { Skin = new SkinDef() };
            MtrFeed.Warm(model);

            (DbId obj, int p) = SpawnDbObject(model);
            int dynRange = MeshArena.AcquireDynamic(mesh, 0x5E1F_C4EC_0000_0516UL);
            int dyn = dynRange >= 0 ? DrawRecipe.InternDynamic(model, 1, dynRange) : -1;
            check.Expect(dyn >= 0 && DrawRecipe.IsDynamic(dyn) && (DrawRecipe.Flags(dyn) & RecipeFlag.Skinned) == 0,
                         "dynamic dangly recipe must start unskinned and flagged Dynamic");
            if (dyn < 0)
            {
                if (dynRange >= 0) MeshArena.Release(dynRange);
                CleanupDbObjects(model);
                return;
            }
            DrawRecipe.Assign(p, dyn);
            SceneDb.TouchPart(p, Dirty.Anim);
            DbFeed.TakeFrame();
            int slot = SceneDb.PartSlot[p];
            int set0 = AlloyRenderer.DbSetGen;

            check.Expect(slot >= 0 && ObjectTex.Replace(obj, "cx_trm_dyn_base", "cx_trm_dyn_mtr") == 1,
                         "dynamic dangly .mtr swap failed");
            check.Expect(SceneDb.PartRecipe[p] == dyn && DrawRecipe.Range(dyn) == dynRange
                         && (DrawRecipe.Flags(dyn) & RecipeFlag.Skinned) == 0
                         && DrawRecipe.TexName(dyn, 0) == "cx_trm_dyn_d"
                         && DrawRecipe.TexName(dyn, 1) == "cx_trm_dyn_n"
                         && AlloyRenderer.DbSetGen != set0,
                         "dynamic swap must update maps in place, keep range and !Skinned, and notify DbRecipeChanged");

            // Stage handle lands on the updated diffuse slot (land slot 1 too so DbStageHandles(..., main: false) does not defer on the normal map)
            const uint DynHandle = 0xC0FFEE56u;   // not-an-offset: stand-in bindless handle
            TexRegistry.Land(DrawRecipe.Tex(dyn, 0), 4756u, 16, DynHandle);
            TexRegistry.Land(DrawRecipe.Tex(dyn, 1), 4757u, 16, 0xC0FFEE57u);
            check.Expect(AlloyRenderer.SelfCheckStagedDiffuse(p) == DynHandle,
                         "seated dynamic part did not re-stage new material diffuse handle");

            // Restore returns the same dynamic recipe to the mesh's base texture
            check.Expect(ObjectTex.Restore(obj) == 1 && SceneDb.PartRecipe[p] == dyn
                         && DrawRecipe.TexName(dyn, 0) == "cx_trm_dyn_base"
                         && DrawRecipe.TexName(dyn, 1) == ""
                         && !SceneDb.PartMtrOverride[p],
                         "Restore on dynamic recipe did not revert to base texture in place");

            // Retire the dynamic recipe before freeing the model
            DrawRecipe.Assign(p, -1);
            DrawRecipe.RetireDynamic(DrawRecipe.IdOf(dyn));
            CleanupDbObjects(model);
        }
        finally
        {
            AlloyRenderer.SelfCheckSkinning(skinning);
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    /// <summary>Synchronous warming of an unwarmed <c>.mtr</c>, <c>DrawRecipe.Forget</c> cleanup without double
    /// retires or leaks, and <c>OverrideReset</c> isolation on explicit-null and overridden parts.</summary>
    private static void TrmUnwarmedAndLifecycleHygiene(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        DbFeed._inSelfCheck = true;
        try
        {
            using var files = new StandInFiles();
            files.Put("cx_trm_sep", StandInFiles.Mtr, "texture0 cx_trm_sep_d\n");
            // Notice: cx_trm_unwarmed is NOT warmed via MtrFeed.Warm or MtrFeed.Pump before ObjectTex.Replace
            files.Put("cx_trm_unwarmed", StandInFiles.Mtr, "texture0 cx_trm_unw_d\n");
            Reset();
            DbFeed.TakeFrame();

            int dblBefore = DrawRecipe.DoubleRetire, inUseBefore = DrawRecipe.RetiredInUse;
            ModelDef mdl = TrmModel("cx_trm_hyg", "cx_trm_base", "cx_trm_sep", tangents: false);
            MtrFeed.Warm(mdl);
            (DbId obj1, int p1) = SpawnDbObject(mdl);
            (DbId obj2, int p2) = SpawnDbObject(mdl);

            // 1. Unwarmed .mtr resolves synchronously on obj1
            check.Expect(ObjectTex.Replace(obj1, "cx_trm_sep", "cx_trm_unwarmed") == 1,
                         "swap to unwarmed .mtr must resolve synchronously");
            DbFeed.TakeFrame();
            check.Expect(EffectiveTex(p1, 0) == "cx_trm_unw_d" && SceneDb.PartMtr[p1]?.Name == "cx_trm_unwarmed",
                         "unwarmed .mtr was not read synchronously during Replace");

            // 2. Restore on obj2 drops cx_trm_sep (explicit-null override); OverrideReset on cx_trm_sep must NOT revive obj2 or clobber obj1
            ObjectTex.Restore(obj2);
            DbFeed.TakeFrame();
            files.Put("cx_trm_sep", StandInFiles.Mtr, "texture0 cx_trm_sep_v2\n");
            Override("cx_trm_sep");
            DbFeed.TakeFrame();
            check.Expect(SceneDb.PartMtrOverride[p2] && SceneDb.PartMtr[p2] == null && EffectiveTex(p2, 0) == "cx_trm_base",
                         "OverrideReset revived a dropped separate-name materialname on explicit-null override");
            check.Expect(SceneDb.PartMtr[p1]?.Name == "cx_trm_unwarmed" && EffectiveTex(p1, 0) == "cx_trm_unw_d",
                         "OverrideReset on original materialname clobbered swapped cx_trm_unwarmed");

            // 3. OverrideReset on swapped cx_trm_unwarmed refreshes obj1
            files.Put("cx_trm_unwarmed", StandInFiles.Mtr, "texture0 cx_trm_unw_v2\n");
            Override("cx_trm_unwarmed");
            DbFeed.TakeFrame();
            check.Expect(EffectiveTex(p1, 0) == "cx_trm_unw_v2" && DrawRecipe.TexName(SceneDb.PartRecipe[p1], 0) == "cx_trm_unw_v2",
                         "OverrideReset on swapped .mtr did not refresh the swapped recipe and part");

            // 4. Clean Forget with no DoubleRetire or RetiredInUse, and re-interning override afterwards yields a live slot
            CleanupDbObjects(mdl);
            check.Expect(DrawRecipe.DoubleRetire == dblBefore && DrawRecipe.RetiredInUse == inUseBefore,
                         $"DrawRecipe.Forget leaked or double-retired override recipe (double {DrawRecipe.DoubleRetire}, inUse {DrawRecipe.RetiredInUse})");
            MtrDef? unw = MtrDef.Resolve("cx_trm_unwarmed");
            int reInterned = DrawRecipe.InternOverride(mdl, 1, unw, plan: false);
            check.Expect(reInterned >= 0 && DrawRecipe.Held(reInterned) && DrawRecipe.TexName(reInterned, 0) == "cx_trm_unw_v2",
                         "re-interning override after DrawRecipe.Forget did not allocate a clean recipe");
            ForgetFixture(mdl);
            TexRegistry.Tick();
        }
        finally
        {
            CleanupDbTableState(wasInCheck, snap);
        }
    }

    private static ModelDef TrmModel(string modelName, string bitmap, string materialName, bool tangents)
    {
        MeshDef mesh = Quad(bitmap);
        mesh.MaterialName = materialName;
        if (tangents)
            mesh.Tangents = new[] { Vector4.UnitX, Vector4.UnitX, Vector4.UnitX, Vector4.UnitX };
        return Model(modelName, new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                     new MeshDef?[] { null, mesh });
    }

    private static (DbId Obj, int Part) SpawnDbObject(ModelDef model)
    {
        DbId obj = NewObject();
        int o = obj.Index;
        DbFeed.InitObject(o);
        SceneDb.ObjKindOf[o] = ObjKind.Model;
        SceneDb.ObjModel[o] = model;
        SceneDb.ObjVisible[o] = true;
        SceneDb.ObjScene[o] = DbId.Make(1, 1);
        SceneDb.ObjSphere[o] = new Vector4(0f, 0f, 0f, 2f);
        SceneDb.ObjWorld[o] = Matrix4x4.Identity;
        PartTree.Build(obj, model);
        DbFeed.TakeFrame();
        return (obj, SceneDb.ObjPartFirst[o] + 1);
    }

    private static string EffectiveTex(int p, int slot)
    {
        TexId id = SceneDb.PartTex(p, slot);
        return id.IsNull ? "" : TexRegistry.ResrefOf(id);
    }

    private static void CleanupDbObjects(ModelDef model)
    {
        Drain();
        DbFeed.TakeFrame();
        ForgetFixture(model);
        TexRegistry.Tick();
    }

    private static void CleanupDbTableState(bool wasInCheck, AlloyRenderer.DbSnapshot snap)
    {
        Drain();
        DbFeed.TakeFrame();
        DbFeed.ResetForSelfCheck();
        DbGrid.Reset();
        DbInputs.Reset();
        AlloyRenderer.DbTableRestore(snap);
        DbFeed._inSelfCheck = wasInCheck;
    }
}
