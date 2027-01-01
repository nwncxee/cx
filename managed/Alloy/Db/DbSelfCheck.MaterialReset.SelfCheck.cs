using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>What a server's override must leave alone: a texture with no <c>.mtr</c> keeps its material terms and
/// still reloads its image, and a part on another material is not touched. Regression tests for behaviour that held
/// before the material reset (E8, E9). Oracle: the hand-written <c>.mtr</c> text and resrefs below.</summary>
internal static partial class DbSelfCheck
{
    /// <summary>A stand-in GL name and handle for a landed image, never dereferenced.</summary>
    private const uint RsName = 4711u;
    private const ulong RsHandle = 0xC0FFEE07UL;   // not-an-offset: a stand-in handle value, never dereferenced

    internal static bool MaterialResetHoldsTodaySelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbSelfCheck.MaterialResetHoldsToday.SelfCheck");
        ExtenderLog? savedTreeLog = PartTree.Log, savedArenaLog = MeshArena.Log;
        TreeHooks savedHooks = TreeHooks.Save();
        PartTree.Log = null;
        MeshArena.Log = null;
        try
        {
            TextureOnlyOverride(check);
            OtherMaterialStill(check);
            DynamicDanglyKeepsItsSkin(check);
            ResetReleasesOldTextures(check);
            UnreadableMtrRetries(check);
            ResetRestagesShadowMasks(check);
            MaskLandingAndRetireRestageSameTick(check);
            UnreadableRetriesAreBudgeted(check);
            UnreadableRetriesTakeTurns(check);
            LateMaterialReachesRecipe(check);
            SnowCoverOverrideReachesSeatedRecord(check);
            WorkerPreReadMtrPopulatesCacheAndRespectsGen(check);
            MenuAnswersEndWithTheFirstArea(check);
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
        log.Info(check.Ok ? "DbSelfCheck.MaterialResetHoldsToday.SelfCheck: passed"
                          : "DbSelfCheck.MaterialResetHoldsToday.SelfCheck: FAILED");
        return check.Ok;
    }

    /// <summary>E8: a floor whose texture has no <c>.mtr</c> before or after keeps its terms and reloads its image.</summary>
    private static void TextureOnlyOverride(Checker check)
    {
        using var files = new StandInFiles();
        (ModelDef model, int p) = Floor();
        int r = SceneDb.PartRecipe[p];
        if (r >= 0) TexRegistry.Land(DrawRecipe.Tex(r, 0), RsName, 16, RsHandle);
        Override(RsFloor);
        check.Expect(r >= 0 && SceneDb.PartRecipe[p] == r && Draws(p) == RsFloor && SceneDb.PartMtr[p] == null,
                     $"E8: a texture-only override moved the floor off its own texture or recipe ({Draws(p)})");
        check.Expect(r >= 0 && TexRegistry.Handle(DrawRecipe.Tex(r, 0)) != RsHandle,
                     "E8: the floor still draws the image it had before the override");
        ForgetFixture(model);
    }

    /// <summary>A dynamic dangly recipe draws solved vertices with no palette, and a reset of its material keeps it so,
    /// on its own mesh range, while the shared recipe of the same node keeps its palette.</summary>
    private static void DynamicDanglyKeepsItsSkin(Checker check)
    {
        using var files = new StandInFiles();
        bool skinning = AlloyRenderer.SelfCheckSkinning(true);
        files.Put("cx_rs_cloth", StandInFiles.Mtr, GravelMtr);
        Reset();
        var model = Model("cx_rs_clothmdl", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.Dangly },
                          new MeshDef?[] { null, Quad("cx_rs_cloth") });
        model.Nodes[1].Rig = new CX.Alloy.Physics.DanglyRig { Skin = new SkinDef() };
        MtrFeed.Warm(model);
        int shared = DrawRecipe.Intern(model, 1, plan: false);
        int range = MeshArena.AcquireDynamic(model.Nodes[1].Mesh!, RsDynKey);
        int dyn = DrawRecipe.InternDynamic(model, 1, range);
        bool before = shared >= 0 && dyn >= 0 && (DrawRecipe.Flags(shared) & RecipeFlag.Skinned) != 0
                      && (DrawRecipe.Flags(dyn) & RecipeFlag.Skinned) == 0;
        check.Expect(before, "a dangly node's shared recipe does not carry a palette, or its dynamic one does");
        files.Put("cx_rs_cloth", StandInFiles.Mtr, PavingMtr);
        Override("cx_rs_cloth");
        check.Expect(dyn >= 0 && (DrawRecipe.Flags(dyn) & RecipeFlag.Skinned) == 0 && DrawRecipe.Range(dyn) == range
                     && DrawRecipe.TexName(dyn, 0) == "cx_rs_paving",
                     "a reset gave the dynamic dangly recipe a palette, moved its range, or left its old material");
        check.Expect(shared >= 0 && (DrawRecipe.Flags(shared) & RecipeFlag.Skinned) != 0,
                     "a reset took the shared dangly recipe's palette away");
        AlloyRenderer.SelfCheckSkinning(skinning);
        ForgetFixture(model);
    }

    /// <summary>A reset that moves a floor to another material lets go of the old material's texture, so it can be evicted.</summary>
    private static void ResetReleasesOldTextures(Checker check)
    {
        using var files = new StandInFiles();
        files.Put(RsFloor, StandInFiles.Mtr, GravelMtr);
        var (model, p) = Floor();
        int r = p >= 0 ? SceneDb.PartRecipe[p] : -1;
        TexId gravel = r >= 0 ? DrawRecipe.Tex(r, 0) : default;
        files.Put(RsFloor, StandInFiles.Mtr, PavingMtr);
        Override(RsFloor);
        TexState st = TexRegistry.StateOf(gravel);
        check.Expect(!gravel.IsNull && (st == TexState.Idle || st == TexState.Free),
                     $"the gravel texture is still held after the floor moved to the paving ({st})");
        ForgetFixture(model);
    }

    /// <summary>Frames a check waits for a retried read: two seconds at sixty.</summary>
    private const int RetryTicks = 120;

    /// <summary>An override whose <c>.mtr</c> exists but cannot be read for a moment keeps the floor on the material it
    /// had, and the floor takes the override's once the file reads again, with no second override.</summary>
    private static void UnreadableMtrRetries(Checker check)
    {
        using var files = new StandInFiles();
        files.Put(RsFloor, StandInFiles.Mtr, GravelMtr);
        var (model, p) = Floor();
        files.Put(RsFloor, StandInFiles.Mtr, PavingMtr);
        files.Lock(RsFloor, StandInFiles.Mtr, true);
        Override(RsFloor);
        check.Expect(Draws(p) == "cx_rs_gravel", $"an unreadable .mtr moved the floor off its material, to {Draws(p)}");
        files.Lock(RsFloor, StandInFiles.Mtr, false);
        int t = 0;
        for (; t < RetryTicks && Draws(p) != "cx_rs_paving"; t++) TexRegistry.Tick();
        check.Expect(Draws(p) == "cx_rs_paving",
                     $"the floor still draws {Draws(p)} {RetryTicks} frames after its .mtr read again: the read was not retried");
        ForgetFixture(model);
    }

    /// <summary>Materials whose <c>.mtr</c> could not be read are read again eight to a frame, so a burst of them costs
    /// a bounded share of one: of nine, eight take their new file at the first retry and the ninth at the next.</summary>
    private static void UnreadableRetriesAreBudgeted(Checker check)
    {
        const int Names = 9, Budget = 8;
        using var files = new StandInFiles();
        var names = new string[Names];
        for (int k = 0; k < Names; k++)
        {
            names[k] = "cx_rs_burst" + k;
            files.Put(names[k], StandInFiles.Mtr, GravelMtr);
            MtrFeed.Pump();
            MtrDef.Resolve(names[k]);
        }
        MtrFeed.Pump(Names);
        for (int k = 0; k < Names; k++)
        {
            files.Put(names[k], StandInFiles.Mtr, PavingMtr);
            files.Lock(names[k], StandInFiles.Mtr, true);
            TexRegistry.QueueReset(names[k]);
        }
        TexRegistry.Tick();
        for (int k = 0; k < Names; k++) files.Lock(names[k], StandInFiles.Mtr, false);
        int first = 0, after = 0;
        for (int t = 0; t < RetryTicks && first == 0; t++)
        {
            TexRegistry.Tick();
            first = Took(names);
        }
        for (int t = 0; t < RetryTicks && after < Names; t++)
        {
            TexRegistry.Tick();
            after = Took(names);
        }
        check.Expect(first == Budget && after == Names,
                     $"of {Names} unreadable .mtr files, {first} were read again at the first retry (not {Budget}) and {after} in all");
    }

    /// <summary>Frames a check waits for a name the first retry left out: two retries of fifteen frames, and slack.</summary>
    private const int SecondRetryTicks = 40;

    /// <summary>A name that fails its retry goes behind the names not yet tried: of nine unreadable files, the ninth, made
    /// readable, takes its file at the next retry and not after the eight give up; one an override reads meanwhile is
    /// not read again when its turn comes. Oracle: the stand-in's own count of the reads it answered, and the paving text.</summary>
    private static void UnreadableRetriesTakeTurns(Checker check)
    {
        const int Names = 9;
        using var files = new StandInFiles();
        var names = new string[Names];
        for (int k = 0; k < Names; k++)
        {
            names[k] = "cx_rs_turn" + k;
            files.Put(names[k], StandInFiles.Mtr, GravelMtr);
            MtrFeed.Pump();
            MtrDef.Resolve(names[k]);
        }
        MtrFeed.Pump(Names);
        for (int k = 0; k < Names; k++)
        {
            files.Put(names[k], StandInFiles.Mtr, PavingMtr);
            files.Lock(names[k], StandInFiles.Mtr, true);
            TexRegistry.QueueReset(names[k]);
        }
        TexRegistry.Tick();
        var before = new int[Names];
        for (int k = 0; k < Names; k++) before[k] = files.Reads(names[k], StandInFiles.Mtr);
        int left = -1, retried = 0;
        for (int t = 0; t < RetryTicks && retried == 0; t++)
        {
            TexRegistry.Tick();
            retried = 0;
            for (int k = 0; k < Names; k++)
                if (files.Reads(names[k], StandInFiles.Mtr) > before[k]) retried++;
                else left = k;
        }
        check.Expect(retried == Names - 1 && left >= 0,
                     $"the first retry of {Names} unreadable .mtr files read {retried} of them, not {Names - 1}");
        if (left < 0) return;
        files.Lock(names[left], StandInFiles.Mtr, false);
        int ticks = 0;
        for (; ticks < SecondRetryTicks && Took(new[] { names[left] }) == 0; ticks++) TexRegistry.Tick();
        check.Expect(Took(new[] { names[left] }) == 1,
                     $"'{names[left]}', left out of the first retry and readable again, still had not taken its file "
                     + $"{SecondRetryTicks} frames later: the names that failed again went ahead of it");
        string done = names[(left + 1) % Names];
        files.Lock(done, StandInFiles.Mtr, false);
        TexRegistry.QueueReset(done);
        TexRegistry.Tick();
        int reads = files.Reads(done, StandInFiles.Mtr);
        for (int t = 0; t < SecondRetryTicks; t++) TexRegistry.Tick();
        check.Expect(Took(new[] { done }) == 1 && files.Reads(done, StandInFiles.Mtr) == reads,
                     $"'{done}', read by an override while its retry turn was still queued, was read again when the turn came");
        for (int k = 0; k < Names; k++) files.Lock(names[k], StandInFiles.Mtr, false);
        for (int t = 0; t < RetryTicks && Took(names) < Names; t++) TexRegistry.Tick();
    }

    /// <summary>A floor built while its <c>.mtr</c> had only been asked for draws its mesh's texture; once the file lands,
    /// with no override, the next frame moves its recipe, its part and the shadow staging to the material, and it draws
    /// what a floor built after the landing draws. Oracle: the hand-written paving text and the second model's recipe.</summary>
    private static void LateMaterialReachesRecipe(Checker check)
    {
        bool inv0 = CasterPass.InvalidateForCheck(false);
        using var files = new StandInFiles();
        files.Put(RsFloor, StandInFiles.Mtr, PavingMtr);
        Reset();
        var model = Model("cx_rs_latemdl", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad(RsFloor) });
        int p = Place(model);
        int r = p >= 0 ? SceneDb.PartRecipe[p] : -1;
        check.Expect(r >= 0 && Draws(p) == RsFloor && MtrDef.Pending(RsFloor),
                     $"the floor built before its .mtr was read does not draw its mesh's texture while it waits ({Draws(p)})");
        int v0 = CasterPass.ListVersionForCheck;
        MtrFeed.Pump(4);
        TexRegistry.Tick();
        var fresh = Model("cx_rs_freshmdl", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad(RsFloor) });
        int q = Place(fresh);
        int fr = q >= 0 ? SceneDb.PartRecipe[q] : -1;
        check.Expect(fr >= 0 && fr != r && Draws(q) == "cx_rs_paving",
                     $"a floor built after the .mtr landed does not draw its paving ({Draws(q)})");
        check.Expect(r >= 0 && fr >= 0 && Draws(p) == Draws(q) && DrawRecipe.Tex(r, 0).Value == DrawRecipe.Tex(fr, 0).Value,
                     $"the floor built before its .mtr landed draws {Draws(p)}, the one built after it {Draws(q)}");
        check.Expect(r >= 0 && (DrawRecipe.Flags(r) & RecipeFlag.TwoSided) != 0,
                     "the late .mtr's twosided term did not reach the recipe built before it landed");
        check.Expect(CasterPass.ListVersionForCheck != v0 && CasterPass.InvalidateForCheck(false),
                     "the late .mtr moved the floor's mask and the shadow staging and its bakes stood on the old one");
        CasterPass.InvalidateForCheck(inv0);
        ForgetFixture(model);
        ForgetFixture(fresh);
    }

    /// <summary>How many of <paramref name="names"/> resolve to the paving material now.</summary>
    private static int Took(string[] names)
    {
        int n = 0;
        foreach (string name in names) if (MtrDef.Resolve(name)?.Textures[0] == "cx_rs_paving") n++;
        return n;
    }

    /// <summary>A reset that changes what a caster masks with re-stages every caster and rebakes the shadows, and so does
    /// the reloaded mask landing: a standing staging keeps the mask it resolved, and a cached shadow the mask it baked.</summary>
    private static void ResetRestagesShadowMasks(Checker check)
    {
        bool inv0 = CasterPass.InvalidateForCheck(false);
        using (var files = new StandInFiles())
        {
            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr);
            var (model, p) = Floor();
            int v0 = CasterPass.ListVersionForCheck;
            files.Put(RsFloor, StandInFiles.Mtr, PavingMtr);
            Override(RsFloor);
            check.Expect(CasterPass.ListVersionForCheck != v0 && CasterPass.InvalidateForCheck(false),
                         "a reset that gave the floor a new mask left the shadow staging and its bakes standing");
            int r = SceneDb.PartRecipe[p];
            int v1 = CasterPass.ListVersionForCheck;
            if (r >= 0) TexRegistry.Land(DrawRecipe.Tex(r, 0), RsName, 16, RsHandle);
            TexRegistry.Tick();
            check.Expect(CasterPass.ListVersionForCheck != v1 && CasterPass.InvalidateForCheck(false),
                         "the floor's new mask landed and the shadow staging and its bakes stood on the old one");
            ForgetFixture(model);
        }
        using (var files = new StandInFiles())
        {
            var (model, p) = Floor();
            int r = SceneDb.PartRecipe[p];
            if (r >= 0) TexRegistry.Land(DrawRecipe.Tex(r, 0), RsName, 16, RsHandle);
            int vReset = CasterPass.ListVersionForCheck;
            Override(RsFloor);
            check.Expect(CasterPass.ListVersionForCheck != vReset && CasterPass.InvalidateForCheck(false),
                         "a texture-only override retired the floor's image and the shadow staging went on masking with it");
            int v2 = CasterPass.ListVersionForCheck;
            if (r >= 0) TexRegistry.Land(DrawRecipe.Tex(r, 0), RsName + 1, 16, RsHandle + 1);
            TexRegistry.Tick();
            check.Expect(CasterPass.ListVersionForCheck != v2 && CasterPass.InvalidateForCheck(false),
                         "a texture-only override's image landed and the shadow staging stood on the image it replaced");
            ForgetFixture(model);
        }
        CasterPass.InvalidateForCheck(inv0);
    }

    /// <summary>#406: a watched mask landing via <c>_landed</c>, stepping preview -> full, or retiring notifies
    /// <see cref="CasterPass"/> on that same tick, and masked batch draw resolution reads the live slot instead of a
    /// stale staged GL texture name.</summary>
    private static void MaskLandingAndRetireRestageSameTick(Checker check)
    {
        bool inv0 = CasterPass.InvalidateForCheck(false);
        TexId sameTick = TexRegistry.AllocForCheck("cx_rs_same_tick");
        TexId preview = TexRegistry.AllocForCheck("cx_rs_preview_watch");
        TexId retire = TexRegistry.AllocForCheck("cx_rs_retire_watch");
        TexId batch = TexRegistry.AllocForCheck("cx_rs_batch_live");
        try
        {
            TexRegistry.Tick();

            // 1. Arrival queued in _landed must restage CasterPass on the very tick TexRegistry.Tick drains it.
            TexRegistry.WatchMask(sameTick);
            TexRegistry.QueueLandForCheck(sameTick, RsName + 10, 16, RsHandle + 10, TexCoverage.Cutout);
            int v0 = CasterPass.ListVersionForCheck;
            CasterPass.InvalidateForCheck(false);
            TexRegistry.Tick();
            check.Expect(CasterPass.ListVersionForCheck != v0 && CasterPass.InvalidateForCheck(false),
                         "#406: a mask landing via _landed did not restage CasterPass on that same tick");

            // 2. LandPreview notifies CasterPass and keeps the watch armed so full Land notifies it again.
            TexRegistry.WatchMask(preview);
            int v1 = CasterPass.ListVersionForCheck;
            CasterPass.InvalidateForCheck(false);
            TexRegistry.LandPreview(preview, RsName + 20, RsHandle + 20, TexCoverage.Cutout);
            TexRegistry.Tick();
            check.Expect(CasterPass.ListVersionForCheck != v1 && CasterPass.InvalidateForCheck(false),
                         "#406: a preview mask arrival did not restage CasterPass");
            int v2 = CasterPass.ListVersionForCheck;
            CasterPass.InvalidateForCheck(false);
            TexRegistry.Land(preview, RsName + 21, 16, RsHandle + 21, TexCoverage.Cutout);
            TexRegistry.Tick();
            check.Expect(CasterPass.ListVersionForCheck != v2 && CasterPass.InvalidateForCheck(false),
                         "#406: LandPreview cleared the mask watch before the full image arrived");

            // 3. Retiring a watched slot must still notify CasterPass rather than clearing the watch silently.
            TexRegistry.WatchMask(retire);
            int v3 = CasterPass.ListVersionForCheck;
            CasterPass.InvalidateForCheck(false);
            TexRegistry.Release(retire);
            TexRegistry.Forget("cx_rs_retire_watch");
            TexRegistry.Tick();
            check.Expect(CasterPass.ListVersionForCheck != v3 && CasterPass.InvalidateForCheck(false),
                         "#406: retiring a watched mask slot did not restage CasterPass");

            // 4. ResolveBatchTex follows the live slot across reloads/retires instead of returning the staged name.
            TexRegistry.Land(batch, RsName + 30, 16, RsHandle + 30, TexCoverage.Cutout);
            check.Expect(CasterPass.ResolveBatchTex(batch, (int)(RsName + 30)) == (int)(RsName + 30),
                         "#406: ResolveBatchTex did not return the live landed mask texture");
            TexRegistry.QueueReset("cx_rs_batch_live");
            TexRegistry.Tick();
            TexRegistry.Land(batch, RsName + 31, 16, RsHandle + 31, TexCoverage.Cutout);
            check.Expect(CasterPass.ResolveBatchTex(batch, (int)(RsName + 30)) == (int)(RsName + 31),
                         "#406: ResolveBatchTex returned the stale staged texture instead of the reloaded slot texture");
            TexRegistry.Release(batch);
            TexRegistry.Forget("cx_rs_batch_live");
            check.Expect(CasterPass.ResolveBatchTex(batch, (int)(RsName + 31)) == 0,
                         "#406: ResolveBatchTex returned a retired texture name instead of falling back to stand-in 0");
            check.Expect(CasterPass.ResolveBatchTex(default, 777) == 777,
                         "#406: ResolveBatchTex did not preserve non-DB batch texture ids");
        }
        finally
        {
            TexRegistry.Release(sameTick); TexRegistry.Forget("cx_rs_same_tick");
            TexRegistry.Release(preview); TexRegistry.Forget("cx_rs_preview_watch");
            TexRegistry.Release(retire); TexRegistry.Forget("cx_rs_retire_watch");
            TexRegistry.Release(batch); TexRegistry.Forget("cx_rs_batch_live");
            TexRegistry.TakeMaskLanded();
            TexRegistry.Tick();
            CasterPass.InvalidateForCheck(inv0);
        }
    }

    /// <summary>The per-instance key of the dynamic dangly fixture's range.</summary>
    private const ulong RsDynKey = 0x5E1F_C4EC_0000_0616UL;   // not-an-offset: a fixture key

    /// <summary>E9: a wall on another material keeps what it draws when the floor's name is overridden.</summary>
    private static void OtherMaterialStill(Checker check)
    {
        using var files = new StandInFiles();
        files.Put(RsFloor, StandInFiles.Mtr, GravelMtr);
        files.Put("cx_rs_wall", StandInFiles.Mtr, "texture0 cx_rs_bar\n");
        var (floor, floorPart) = Floor();
        var wallMdl = Model("cx_rs_wallmdl", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                            new MeshDef?[] { null, Quad("cx_rs_wall") });
        MtrFeed.Warm(wallMdl);
        int wall = Place(wallMdl);
        int wr = wall >= 0 ? SceneDb.PartRecipe[wall] : -1;
        uint tex = wr >= 0 ? DrawRecipe.Tex(wr, 0).Value : 0;
        files.Put(RsFloor, StandInFiles.Mtr, PavingMtr);
        Override(RsFloor);
        check.Expect(wall >= 0 && Draws(wall) == "cx_rs_bar" && DrawRecipe.Tex(wr, 0).Value == tex,
                     $"E9: the wall on another material changed with the floor's override ({(wall >= 0 ? Draws(wall) : "no wall")})");
        check.Expect(wall >= 0 && (SceneDb.Parts.DirtyAt(wall) & Dirty.Material) == 0,
                     "E9: the floor's override rewrote the wall's record");
        SceneDb.Parts.TakeDirty();
        Override("cx_rs_wall");
        check.Expect((SceneDb.Parts.DirtyAt(floorPart) & Dirty.Material) == 0,
                     "an override of the wall rewrote the floor again, from the floor's earlier reset");
        ForgetFixture(floor);
        ForgetFixture(wallMdl);
    }

    /// <summary>An override adding <c>parameter int CxSnowCover 0</c> reaches both the draw recipe's
    /// <see cref="ParamRow.SlotFlags"/> and the seated record's packed slot flags on the next fold, and
    /// clearing the override restores them. Oracle: the hand-written <c>.mtr</c> text below.</summary>
    private static void SnowCoverOverrideReachesSeatedRecord(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        bool wasInCheck = DbFeed._inSelfCheck;
        DbFeed._inSelfCheck = true;
        ModelDef? model = null;
        try
        {
            using var files = new StandInFiles();
            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr);
            Reset();
            DbFeed.TakeFrame();
            model = Model("cx_rs_snowmdl", new[] { -1, 0 }, new[] { NodeKind.Dummy, NodeKind.TriMesh },
                          new MeshDef?[] { null, Quad(RsFloor) });
            MtrFeed.Warm(model);
            DbId obj = NewObject();
            int o = obj.Index;
            DbFeed.InitObject(o);
            SceneDb.ObjKindOf[o] = ObjKind.Model;
            SceneDb.ObjModel[o] = model;
            SceneDb.ObjFlags[o] = ObjFlag.Static;
            SceneDb.ObjVisible[o] = true;
            SceneDb.ObjScene[o] = DbId.Make(1, 1);
            SceneDb.ObjSphere[o] = new Vector4(0f, 0f, 0f, 2f);
            SceneDb.ObjWorld[o] = Matrix4x4.Identity;
            bool built = PartTree.Build(obj, model);
            DbFeed.TakeFrame();
            int p = built ? SceneDb.ObjPartFirst[o] + 1 : -1;
            int slot = p >= 0 ? SceneDb.PartSlot[p] : -1;
            int r = p >= 0 ? SceneDb.PartRecipe[p] : -1;
            check.Expect(built && slot >= 0 && r >= 0,
                         "snow cover fixture built and seated on a live recipe");
            if (slot < 0 || r < 0) return;

            check.Expect((DrawRecipe.Params(r).SlotFlags & AlloyRenderer.WeatherOptOutBits) == 0
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.WeatherOptOutBits) == 0,
                         "a material without CxSnowCover or CxRainWetness leaves weather opt-out bits clear on its recipe and seated record");

            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr + "parameter int CxSnowCover 0\n");
            Override(RsFloor);
            DbFeed.TakeFrame();
            check.Expect((DrawRecipe.Params(r).SlotFlags & AlloyRenderer.WeatherOptOutBits) == AlloyRenderer.NoSnowBit
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.WeatherOptOutBits) == AlloyRenderer.NoSnowBit,
                         "overriding with parameter int CxSnowCover 0 sets NoSnowBit alone on both the recipe and seated record");

            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr + "parameter float CxSnowCover 0.5\n");
            Override(RsFloor);
            DbFeed.TakeFrame();
            check.Expect(DrawRecipe.Params(r).SlotFlags == 4 << AlloyRenderer.SnowLessShift
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.WeatherOptOutBits) == 0,
                         "overriding with parameter float CxSnowCover 0.5 leaves the material half its snow, and its record open to the weather");

            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr + "parameter int CxRainWetness 0\n");
            Override(RsFloor);
            DbFeed.TakeFrame();
            check.Expect((DrawRecipe.Params(r).SlotFlags & AlloyRenderer.WeatherOptOutBits) == AlloyRenderer.NoWetBit
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.WeatherOptOutBits) == AlloyRenderer.NoWetBit,
                         "overriding with parameter int CxRainWetness 0 sets NoWetBit alone on both the recipe and seated record");

            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr + "parameter int CxSnowCover 0\nparameter int CxRainWetness 0\n");
            Override(RsFloor);
            DbFeed.TakeFrame();
            check.Expect((DrawRecipe.Params(r).SlotFlags & AlloyRenderer.WeatherOptOutBits) == AlloyRenderer.WeatherOptOutBits
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.WeatherOptOutBits) == AlloyRenderer.WeatherOptOutBits,
                         "overriding with both CxSnowCover 0 and CxRainWetness 0 sets both bits on both the recipe and seated record");

            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr + "parameter int CxFootprints 3\n");
            Override(RsFloor);
            DbFeed.TakeFrame();
            check.Expect(DrawRecipe.Params(r).Footprints == FootprintMode.Sand
                         && AlloyRenderer.DbParamForSelfCheck(slot).Footprints == FootprintMode.Sand
                         && AlloyRenderer.FootprintOverrideAt(new Vector3(0.5f, 0.5f, 0f)) == FootprintMode.Sand
                         && AlloyRenderer.FootprintOverrideAt(new Vector3(2.5f, 0.5f, 0f)) == FootprintMode.Auto
                         && AlloyRenderer.FootprintOverrideAt(new Vector3(0.5f, 0.5f, 2.5f)) == FootprintMode.Auto,
                         "overriding with parameter int CxFootprints 3 reaches the seated slot and hits only directly on the floor");

            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr + "parameter int CxFootprints 0\n");
            Override(RsFloor);
            DbFeed.TakeFrame();
            check.Expect(AlloyRenderer.FootprintOverrideAt(new Vector3(0.5f, 0.5f, 0f)) == FootprintMode.Off,
                         "overriding with parameter int CxFootprints 0 reports Off under the foot");

            files.Put(RsFloor, StandInFiles.Mtr, GravelMtr);
            Override(RsFloor);
            DbFeed.TakeFrame();
            check.Expect((DrawRecipe.Params(r).SlotFlags & AlloyRenderer.WeatherOptOutBits) == 0
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.WeatherOptOutBits) == 0
                         && AlloyRenderer.FootprintOverrideAt(new Vector3(0.5f, 0.5f, 0f)) == FootprintMode.Auto,
                         "clearing the weather opt-out and footprint overrides restores defaults on both the recipe and seated record");
        }
        finally
        {
            Drain();
            DbFeed.TakeFrame();
            if (model != null) ForgetFixture(model);
            DbFeed.ResetForSelfCheck();
            DbGrid.Reset();
            DbInputs.Reset();
            AlloyRenderer.DbTableRestore(snap);
            DbFeed._inSelfCheck = wasInCheck;
        }
    }

    /// <summary>Worker-thread <see cref="MtrFeed.AcceptWorkerBytes"/> caches plain materials with their render hint
    /// so <see cref="MtrFeed.Warm"/> needs no main-thread read, drops stale-generation reads after
    /// <see cref="MtrFeed.ModuleEdge"/>, and defers custom-shader materials to game-thread <see cref="MtrFeed.Warm"/>.</summary>
    private static void WorkerPreReadMtrPopulatesCacheAndRespectsGen(Checker check)
    {
        using var files = new StandInFiles();
        int gen = MtrFeed.Generation;
        byte[] plainMtr = System.Text.Encoding.ASCII.GetBytes("renderhint NormalAndSpecMapped\ntexture0 cx_wk_tex\n");
        MtrFeed.AcceptWorkerBytes("cx_wk_plain", plainMtr, gen);
        check.Expect(MtrFeed.IsKnown("cx_wk_plain") && MtrDef.Bytes("cx_wk_plain") != null,
                     "AcceptWorkerBytes caches plain .mtr bytes off-thread");

        // Stale generation (module edge raced the worker): must be dropped rather than polluting the new module.
        MtrFeed.AcceptWorkerBytes("cx_wk_stale", plainMtr, gen - 1);
        check.Expect(!MtrFeed.IsKnown("cx_wk_stale"),
                     "AcceptWorkerBytes drops stale-generation material bytes");

        // Custom shader material: hint may be known, but _bytes stays unset until game-thread Warm reads shaders in order.
        byte[] shdMtr = System.Text.Encoding.ASCII.GetBytes(
            "renderhint NormalAndSpecMapped\ncustomshadervs vs_wk_test\ncustomshaderfs fs_wk_test\ntexture0 cx_wk_shd\n");
        MtrFeed.AcceptWorkerBytes("cx_wk_shdmat", shdMtr, gen);
        check.Expect(!MtrFeed.IsKnown("cx_wk_shdmat"),
                     "AcceptWorkerBytes defers custom-shader .mtr caching to game-thread Warm");

        // NoteAbsent marks missing .mtr once so Warm skips re-probing.
        MtrFeed.NoteAbsent("cx_wk_none");
        check.Expect(MtrFeed.IsKnown("cx_wk_none") && MtrDef.Bytes("cx_wk_none") == null,
                     "NoteAbsent marks absent .mtr known with null bytes");
    }

    /// <summary>A mod turned off at the main menu has its materials read again there, where a server's are not mounted: "no
    /// such file" ends with the first area that loads, and with a content edge, but not with the areas after it.</summary>
    private static void MenuAnswersEndWithTheFirstArea(Checker check)
    {
        const string Fence = "cx_menu_fence";
        using var files = new StandInFiles();
        MtrDef.Reset(Fence, out _);
        check.Expect(MtrFeed.IsKnown(Fence) && MtrDef.ResolveImmediate(Fence) == null, "a reset at the menu finds no such material");

        files.Put(Fence, StandInFiles.Mtr, "transparency 1\ntwosided 1\n");
        MtrFeed.AreaLoads(7);
        check.Expect(MtrDef.ResolveImmediate(Fence) is { TwoSided: true, Transparency: true },
                     "the first area to load draws with the server's material");

        int reads = files.Reads(Fence, StandInFiles.Mtr);
        MtrFeed.AreaLoads(7);
        check.Expect(MtrDef.ResolveImmediate(Fence) != null && files.Reads(Fence, StandInFiles.Mtr) == reads,
                     "the next area of the same content reads nothing again");

        files.Put(Fence, StandInFiles.Mtr, "twosided 0\n");
        MtrFeed.AreaLoads(8);
        check.Expect(MtrDef.ResolveImmediate(Fence) is { TwoSided: false }, "other content is read again");
    }
}
