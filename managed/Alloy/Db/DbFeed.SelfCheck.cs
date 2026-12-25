using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The three properties the feed lives by, over a SYNTHETIC database -- no engine, no GL, so
/// run-demo exercises them. Each failure is silent live and would be chased elsewhere: a build that writes
/// records on a still frame reads as a slow renderer, a visible-set query that drops a record as missing
/// geometry, a view list that reorders as the GUI drawing behind the world.</summary>
public static unsafe partial class DbFeed
{
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "DbFeed.SelfCheck");
        ResetForSelfCheck();
        // This check drives the REAL draw recipes, so it acquires real texture slots and arena ranges: its
        // fixtures (cx_white, cx_selfcheck_*) must be retired at the end or they report themselves as a
        // FAILED white stand-in on every [alloy] line. Its deliberate refusals are kept out of the log too.
        _inSelfCheck = true;
        try
        {
            ViewOrder(check);
            Records(check);
            Recycle(check);
            ObjectValues(check);
            ContentSpillRecovery(check);
            VisibleSet(check);
            DrawOrder(check, log);
            RankOnlyDynFastRoute(check, log);
            RecipeReuse(check);
            ContentDecalPromotion(check);
            GroundDecalCasterExclusion(check);
            ContentBlendedSkinnedCasterSettle(check);
        }
        finally
        {
            _inSelfCheck = false;
            ResetForSelfCheck();
            DbGrid.Reset();
            // the fixture parts let go of their recipes first, as a real part's InitPart does before its model goes
            for (int p = 0; p < SceneDb.MaxParts; p++)
                if (ReferenceEquals(SceneDb.PartModel[p], _fixtureModel)) DrawRecipe.Assign(p, -1);
            DrawRecipe.Forget(_fixtureModel!);
            _fixtureModel = null;
            DbInputs.Reset();
        }
        log.Info(check.Ok ? "DbFeed.SelfCheck: passed"
                          : "DbFeed.SelfCheck: FAILED -- the scene database's feed would lose records, "
                          + "rebuild a still frame, or draw the views out of order");
        return check.Ok;
    }

    /// <summary>The view list is the ORDER the game asked in, duplicates kept, and it empties at the present.
    /// The GUI draws over the world because the game asked for the world first; a list that sorted or deduped
    /// would put a panel behind it.</summary>
    private static void ViewOrder(Checker check)
    {
        ResetForSelfCheck();
        var a = DbId.Make(3, 1);
        var b = DbId.Make(7, 1);
        var c1 = DbId.Make(11, 2);
        var c2 = DbId.Make(12, 2);
        RequestView(a, c1);
        RequestView(b, c2);
        RequestView(a, c1);
        check.Expect(ViewCount == 3, "every view the game asked for is recorded, duplicates included");
        check.Expect(ViewScene(0).Value == a.Value && ViewScene(1).Value == b.Value
                     && ViewScene(2).Value == a.Value, "...in the order it asked");
        check.Expect(ViewCamera(1).Value == c2.Value, "each view keeps its own camera");
        // The fixture needs a present with no draw registered, to prove the list empties. It must NOT leave
        // the session's real draw unset: the order that makes that harmless today is luck, and the symptom
        // would be a client that folds and publishes every frame and draws nothing, with no line saying so.
        Action<DbId, DbId>? hadDraw = Draw;
        int drawn = 0;
        Draw = (_, _) => drawn++;
        Present();
        check.Expect(ViewCount == 0, "the present empties the list, so a view is never drawn twice");
        check.Expect(drawn == 3, "...after drawing every view it held, once each");
        Draw = hadDraw;
        // ...and the surplus past the cap is refused rather than overwriting the list's head.
        ResetForSelfCheck();
        for (int k = 0; k < MaxViews + 4; k++) RequestView(a, c1);
        check.Expect(ViewCount == MaxViews, "the view list refuses the surplus instead of wrapping");
        ResetForSelfCheck();
    }

    /// <summary>Create, move and destroy on a synthetic database: exactly the right record writes, and a
    /// still frame writes NOTHING.</summary>
    private static void Records(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        try
        {
            ModelDef m = TwoPartModel();
            DbId obj = SceneDb.Objects.Alloc();
            check.Expect(!obj.IsNull, "the synthetic object got a record");
            int o = obj.Index;
            InitObject(o);
            SceneDb.ObjModel[o] = m;
            SceneDb.ObjScene[o] = DbId.Make(1, 1);
            SceneDb.ObjFlags[o] = ObjFlag.Static | ObjFlag.Tile;
            SceneDb.ObjSphere[o] = new Vector4(5f, 5f, 0f, 2f);
            SceneDb.ObjWorld[o] = Matrix4x4.Identity;

            DbId h0 = SceneDb.Parts.Alloc(), h1 = SceneDb.Parts.Alloc();
            int p0 = h0.Index, p1 = h1.Index;
            for (int k = 0; k < 2; k++)
            {
                int p = k == 0 ? p0 : p1;
                InitPart(p);
                SceneDb.PartObj[p] = obj;
                SceneDb.PartModel[p] = m;
                SceneDb.PartParent[p] = -1;
                SceneDb.PartEnabled[p] = true;
                SceneDb.PartMerged[p] = false;
                SceneDb.PartWorld[p] = Matrix4x4.Identity;
                SceneDb.PartScale[p] = 1f;
            }
            SceneDb.PartNode[p0] = 1;
            SceneDb.PartNode[p1] = 2;
            SceneDb.ObjPartFirst[o] = Math.Min(p0, p1);
            SceneDb.ObjPartCount[o] = Math.Abs(p1 - p0) + 1;

            // CREATE: two parts seated, two records written, nothing released.
            int writes = TakeFrame();
            check.Expect(LastSeated == 2 && LastReleased == 0,
                         $"a created object seats one slot per drawable part (seated {LastSeated})");
            check.Expect(writes == 2, "...and writes exactly one record per seated part");
            check.Expect(SceneDb.PartSlot[p0] >= 0 && SceneDb.PartSlot[p1] >= 0
                         && SceneDb.PartSlot[p0] != SceneDb.PartSlot[p1],
                         "each part holds its own ownership slot");
            check.Expect(AlloyRenderer.DbSlot(SceneDb.PartSlot[p0]),
                         "the slot reads as the database's, not the engine's");

            // STILL: nothing dirty, nothing written. This is the property the whole build rests on.
            writes = TakeFrame();
            check.Expect(writes == 0 && LastSeated == 0 && LastRewritten == 0 && LastReleased == 0,
                         "a still frame writes no records at all");

            // MOVE: the object's transform marks its parts, and only its parts, for a rewrite.
            SceneDb.ObjPos[o] = new Vector3(3f, 0f, 0f);
            SceneDb.PartWorld[p0] = Matrix4x4.CreateTranslation(3f, 0f, 0f);
            SceneDb.PartWorld[p1] = Matrix4x4.CreateTranslation(3f, 0f, 0f);
            SceneDb.Touch(obj, Dirty.Xform);
            // A STATIC object's fold does not fan Xform out: the compose marks the parts whose world moved.
            SceneDb.Parts.Mark(p0, Dirty.Anim);
            SceneDb.Parts.Mark(p1, Dirty.Anim);
            writes = TakeFrame();
            check.Expect(LastRewritten == 2 && LastSeated == 0 && LastReleased == 0,
                         $"a moved object rewrites its own records and seats nothing (rewritten {LastRewritten})");
            check.Expect(writes == 2, "...and writes exactly two records");

            // ...and the move is in the index: the object's cell followed it.
            SceneDb.ObjSphere[o] = new Vector4(305f, 305f, 0f, 2f);
            SceneDb.Touch(obj, Dirty.Xform);
            TakeFrame();
            check.Expect(DbGrid.Filed == 1, "a static that moves is filed once, in its new cell");

            // DESTROY: both slots released, and the index forgets the object.
            int s0 = SceneDb.PartSlot[p0];
            SceneDb.Parts.Free(h0);
            SceneDb.Parts.Free(h1);
            SceneDb.Objects.Free(obj);
            writes = TakeFrame();
            check.Expect(LastReleased >= 2 && LastSeated == 0,
                         $"a destroyed object releases every slot it held (released {LastReleased})");
            check.Expect(SceneDb.PartSlot[p0] < 0 && SceneDb.PartSlot[p1] < 0,
                         "...and the parts no longer name a slot");
            check.Expect(!AlloyRenderer.DbSlot(s0), "the released slot is no longer the database's");
            check.Expect(DbGrid.Filed == 0, "...and the visible-set index has forgotten it");

            // A handle taken before the free is dead: the contract that deletes every death notice.
            check.Expect(!SceneDb.Objects.Valid(obj) && !SceneDb.Parts.Valid(h0),
                         "a handle to a freed record resolves to nothing");

            writes = TakeFrame();
            check.Expect(writes == 0, "and the frame after a destroy is still again");
        }
        finally
        {
            AlloyRenderer.DbTableRestore(snap);
        }
    }

    /// <summary>A record freed and re-allocated inside ONE frame. The table's dirty list holds one entry per
    /// slot, so both marks arrive OR'd together, and the old tenant must be released against the range it was
    /// seated over before the new one is seated, in both orders. Otherwise the new object is never seated and
    /// a stale range lets a later tree change walk across another object's parts.</summary>
    private static void Recycle(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        try
        {
            ModelDef m = TwoPartModel();
            // Round 1: an object with one drawable part, seated.
            DbId o1 = SceneDb.Objects.Alloc();
            DbId h1 = SceneDb.Parts.Alloc();
            int oi = o1.Index, p1 = h1.Index;
            SetUp(o1, h1, m, 1);
            TakeFrame();
            check.Expect(SceneDb.PartSlot[p1] >= 0, "the first tenant is seated");
            int slot1 = SceneDb.PartSlot[p1];

            // A column the first tenant lowered must not be inherited. The reveal is the measured one: an
            // interior tile part that is UNEXPLORED sits at 0, and a creature part that took its slot after
            // an area transition drew as a flat fog-coloured silhouette. Every column a recycled part starts
            // with is InitPart's business, so that is what this asks.
            SceneDb.PartReveal[p1] = 0f;
            SceneDb.PartFade[p1] = 0.25f;
            SceneDb.PartAlpha[p1] = 0.5f;
            SceneDb.PartLitAnim[p1] = 0xff;
            SceneDb.PartDetonate[p1] = 1;
            SceneDb.PartLitMul[p1] = 0f;
            SceneDb.ObjCrossScene[oi] = SceneDb.ObjScene[oi];
            SceneDb.ObjSceneKinds[oi] = Seam.SeamShell.InGui;
            SceneDb.PieceRingForCheck(o1, o1);

            // Round 2: free it and re-allocate the SAME slots in one frame, which is what the table does
            // when a destroy and a create land between two folds.
            SceneDb.Parts.Free(h1);
            SceneDb.Objects.Free(o1);
            DbId o2 = SceneDb.Objects.Alloc();
            DbId h2 = SceneDb.Parts.Alloc();
            check.Expect(o2.Index == oi && h2.Index == p1,
                         "the test really does recycle the same table slots");
            InitObject(o2.Index);
            check.Expect(SceneDb.ObjScene[oi].IsNull && SceneDb.ObjCrossScene[oi].IsNull,
                         "a recycled object starts in no scene -- not in the last tenant's");
            check.Expect(SceneDb.ObjSceneKinds[oi] == 0, "a recycled object has never been in any scene");
            check.Expect(SceneDb.PieceLinksCleared(oi),
                         "a recycled object owns nothing and is in no owner's list -- not the last tenant's children");
            SetUp(o2, h2, m, 2);
            check.Expect(SceneDb.PartReveal[p1] == 1f && SceneDb.PartFade[p1] == 1f
                         && SceneDb.PartAlpha[p1] == 1f,
                         "a recycled part starts EXPLORED, unfaded and opaque -- not on the last tenant's");
            check.Expect(DbAnim.LitMul1(p1, 1f) == 1f,
                         "a recycled light reads its own rest multiplier -- not the last tenant's animated 0");
            check.Expect(SceneDb.PartDetonate[p1] == 0,
                         "a recycled part holds no burst request -- the last tenant's detonate would fire the new one's emitter");
            int before = Recycled;
            TakeFrame();
            check.Expect(Recycled > before, "the fold noticed a record recycled inside one frame");
            check.Expect(SceneDb.PartSlot[p1] >= 0,
                         "the NEW tenant is seated -- a destroy in the same entry must not swallow it");
            check.Expect(AlloyRenderer.DbSlot(SceneDb.PartSlot[p1]),
                         "...in a slot that reads as the database's");

            // The old object's seated range must not survive: a later tree change has to walk the new one.
            SceneDb.ObjPartCount[oi] = 1;
            SceneDb.Touch(o2, Dirty.Tree);
            TakeFrame();
            check.Expect(SceneDb.PartSlot[p1] >= 0,
                         "a tree change after a recycle keeps the live part rather than releasing it");

            SceneDb.Parts.Free(h2);
            SceneDb.Objects.Free(o2);
            TakeFrame();
            check.Expect(SceneDb.PartSlot[p1] < 0, "...and the recycled tenant releases cleanly in the end");

            // R1-3: a DB slot is REUSED. Without the free-list fix the ownership table only ever grows.
            int high = AlloyRenderer.OwnHighForSelfCheck;
            for (int round = 0; round < 4; round++)
            {
                DbId o = SceneDb.Objects.Alloc();
                DbId h = SceneDb.Parts.Alloc();
                SetUp(o, h, m, 1);
                TakeFrame();
                SceneDb.Parts.Free(h);
                SceneDb.Objects.Free(o);
                TakeFrame();
            }
            check.Expect(AlloyRenderer.OwnHighForSelfCheck <= high + 1,
                         $"a released DB slot is handed back out (high water {high} -> {AlloyRenderer.OwnHighForSelfCheck})");
        }
        finally
        {
            AlloyRenderer.DbTableRestore(snap);
        }
    }

    /// <summary>The seats on a row that is not theirs, as a whole pass of the audit counts them now.</summary>
    private static int SeatRowsStale()
    {
        long begun = AlloyRenderer.AuditRecipes();
        while (AlloyRenderer.AuditRecipes() <= begun + 1) { }
        string found = DrawRecipe.Audited();
        int at = found.IndexOf("seat rows ", StringComparison.Ordinal);
        return at < 0 ? 0 : int.Parse(found.AsSpan(at + 10), System.Globalization.CultureInfo.InvariantCulture);
    }

    /// <summary>A part keeps its slot while its object's material values change, and a replay opens with a reset that
    /// frees the object's row for anyone to take. The seated part must follow, or it reads another row's lanes.</summary>
    private static void ObjectValues(Checker check)
    {
        const int MaterialRow = 7;
        const uint Other = uint.MaxValue;
        const uint Pad = uint.MaxValue - 1;
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        DbId o = SceneDb.Objects.Alloc(), h = SceneDb.Parts.Alloc();
        int recipe = -1;
        try
        {
            SetUp(o, h, TwoPartModel(), 1);
            TakeFrame();
            int slot = SceneDb.PartSlot[h.Index];
            recipe = SceneDb.PartRecipe[h.Index];
            check.Expect(slot >= 0 && recipe >= 0, "the fixture part is seated on a recipe");
            if (slot < 0 || recipe < 0) return;
            DrawRecipe.ContentForCheck(recipe, (int)ShaderFeature.Content0, MaterialRow);
            // row 0 is what a slot reads before it asked for any, so the object must not land on it
            Db.ContentTable.ObjectRow(recipe, Pad);

            Seam.MaterialParams.Set(o, "rgbC0", "1.0", "", null);
            TakeFrame();
            int own = AlloyRenderer.DbRowForSelfCheck(slot);
            check.Expect(own != MaterialRow && Db.ContentTable.ObjectRow(recipe, o.Value) == own,
                         $"a seated part did not take its object's row when values arrived (row {own})");
            check.Expect(DbGui.ContentRowForSelfCheck(h.Index, recipe) == own, "the same part on a GUI draw does not read its object's row");

            Seam.MaterialParams.Set(o, "", "", "", null);
            int stolen = Db.ContentTable.ObjectRow(recipe, Other);
            check.Expect(SeatRowsStale() == 1, "the audit finds the seat left on a row that went to another object");
            Seam.MaterialParams.Set(o, "rgbC0", "2.0", "", null);
            TakeFrame();
            int again = AlloyRenderer.DbRowForSelfCheck(slot);
            check.Expect(stolen == own && again != stolen && Db.ContentTable.ObjectRow(recipe, o.Value) == again,
                         $"after a replay the seated part reads row {again}, which its row {own} went to another object as {stolen}");
            check.Expect(AlloyRenderer.DbRecordRowCurrentForSelfCheck(slot),
                         "the seated part's record kept the row it held before the replay");
            check.Expect(SeatRowsStale() == 0, "and finds none once the part has followed");
            check.Expect(DbGui.ContentRowForSelfCheck(h.Index, recipe) == again, "a GUI draw kept the row its object held before the replay");

            Seam.MaterialParams.Set(o, "", "", "", null);
            TakeFrame();
            check.Expect(AlloyRenderer.DbRowForSelfCheck(slot) == MaterialRow,
                         "a part whose object has no values left did not go back to its material's row");
            check.Expect(DbGui.ContentRowForSelfCheck(h.Index, recipe) == MaterialRow, "a GUI draw with no values left did not read its material's row");

            Seam.MaterialParams.Set(o, "CxRoughness", "0.25", null, null);
            TakeFrame();
            check.Expect(AlloyRenderer.DbParamForSelfCheck(slot).Ext.Ext0.Y == 0.25f,
                         "a record's own parameter set on a seated part did not reach its slot");
            Seam.MaterialParams.Set(o, "CxSnowCover", "0", null, null);
            TakeFrame();
            check.Expect((AlloyRenderer.DbParamForSelfCheck(slot).SlotFlags & AlloyRenderer.NoSnowBit) != 0
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.NoSnowBit) != 0,
                         "CxSnowCover 0 set on a seated object did not reach its slot and staged record");
            Seam.MaterialParams.Set(o, "CxRainWetness", "0", null, null);
            TakeFrame();
            check.Expect((AlloyRenderer.DbParamForSelfCheck(slot).SlotFlags & AlloyRenderer.WeatherOptOutBits) == AlloyRenderer.WeatherOptOutBits
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.WeatherOptOutBits) == AlloyRenderer.WeatherOptOutBits,
                         "CxRainWetness 0 set on a seated object did not reach its slot and staged record alongside NoSnowBit");
            Seam.MaterialParams.Set(o, "", "", null, null);
            TakeFrame();
            check.Expect((AlloyRenderer.DbParamForSelfCheck(slot).SlotFlags & AlloyRenderer.WeatherOptOutBits) == 0
                         && (AlloyRenderer.DbRecordSlotsForSelfCheck(slot) & AlloyRenderer.WeatherOptOutBits) == 0,
                         "resetting CxSnowCover/CxRainWetness on a seated object did not clear NoSnowBit and NoWetBit");
        }
        finally
        {
            Seam.MaterialParams.Forget(o);
            Db.ContentTable.FreeObject(Other);
            Db.ContentTable.FreeObject(Pad);
            if (recipe >= 0) DrawRecipe.ContentForCheck(recipe, 0, 0);
            SceneDb.Parts.Free(h);
            SceneDb.Objects.Free(o);
            TakeFrame();
            AlloyRenderer.DbTableRestore(snap);
        }
    }

    /// <summary>A seated part whose <see cref="ContentTable"/> row spilled recovers automatically once room
    /// frees without a new <see cref="Dirty.Material"/> mark, siblings sharing a recovered material row all
    /// recover together, and retiring a recipe whose material row spilled still frees its object rows.</summary>
    private static void ContentSpillRecovery(Checker check)
    {
        const int MaterialRow = 7;
        const uint Pad0 = uint.MaxValue - 1;
        const uint Pad = uint.MaxValue - 2;
        const uint OrphanObj = uint.MaxValue - 3;
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        ModelDef m = OneMeshModel("cx_selfcheck_spill");
        ModelDef retireModel = OneMeshModel("cx_selfcheck_spill_retire");
        DbId o1 = SceneDb.Objects.Alloc(), h1 = SceneDb.Parts.Alloc();
        DbId o2 = SceneDb.Objects.Alloc(), h2 = SceneDb.Parts.Alloc();
        int recipe = -1;
        try
        {
            SetUp(o1, h1, m, 1);
            SetUp(o2, h2, m, 1);
            TakeFrame();
            int slot1 = SceneDb.PartSlot[h1.Index], slot2 = SceneDb.PartSlot[h2.Index];
            recipe = SceneDb.PartRecipe[h1.Index];
            check.Expect(slot1 >= 0 && slot2 >= 0 && recipe >= 0 && SceneDb.PartRecipe[h2.Index] == recipe,
                         "the spill fixture parts are seated on the same recipe");
            if (slot1 < 0 || slot2 < 0 || recipe < 0 || SceneDb.PartRecipe[h2.Index] != recipe) return;

            int floorRow = Db.ContentTable.ObjectRow(recipe, Pad0);
            DrawRecipe.ContentForCheck(recipe, (int)ShaderFeature.Content0, MaterialRow);
            Db.ContentTable.CapOverride = Db.ContentTable.Used + 1;
            int padRow = Db.ContentTable.ObjectRow(recipe, Pad);
            check.Expect(floorRow >= 0 && padRow > 0 && !Db.ContentTable.HasRoom, "the capped table filled up to capacity");

            Seam.MaterialParams.Set(o1, "rgbC0", "1.0", "", null);
            TakeFrame();
            check.Expect(AlloyRenderer.DbRowForSelfCheck(slot1) == MaterialRow,
                         "an overridden part that spilled did not keep its material's fallback row");

            Db.ContentTable.FreeObject(Pad);
            TakeFrame();
            int own = AlloyRenderer.DbRowForSelfCheck(slot1);
            check.Expect(own > 0 && own != MaterialRow && own == Db.ContentTable.TryObjectRow(recipe, o1.Value),
                         $"the spilled object part did not recover its own row once space freed (row {own})");
            check.Expect(AlloyRenderer.DbRecordRowCurrentForSelfCheck(slot1),
                         "the recovered object part's GPU record kept the stale fallback row");

            Seam.MaterialParams.Forget(o1);
            DrawRecipe.ContentForCheck(recipe, (int)ShaderFeature.Content0, -1);
            Db.ContentTable.CapOverride = Db.ContentTable.Used + 1;
            padRow = Db.ContentTable.ObjectRow(recipe, Pad);
            SceneDb.Parts.Mark(h1.Index, Dirty.Material);
            SceneDb.Parts.Mark(h2.Index, Dirty.Material);
            TakeFrame();
            int s1 = AlloyRenderer.DbRowForSelfCheck(slot1), s2 = AlloyRenderer.DbRowForSelfCheck(slot2);
            check.Expect(s1 == -1 && s2 == -1,
                         $"sibling parts on a spilled material row did not record -1 ({s1}, {s2})");

            Db.ContentTable.FreeObject(Pad);
            TakeFrame();
            int r1 = AlloyRenderer.DbRowForSelfCheck(slot1), r2 = AlloyRenderer.DbRowForSelfCheck(slot2);
            check.Expect(r1 > 0 && r2 == r1 && (int)DrawRecipe.FeatF(recipe, 2) == r1,
                         $"siblings did not both recover the shared material row when one row freed ({r1}, {r2})");
            check.Expect(AlloyRenderer.DbRecordRowCurrentForSelfCheck(slot1) && AlloyRenderer.DbRecordRowCurrentForSelfCheck(slot2),
                         "sibling records kept -1 after recovering the shared material row");

            Db.ContentTable.CapOverride = null;
            int retireRecipe = DrawRecipe.Intern(retireModel, 1, plan: false);
            check.Expect(retireRecipe >= 0, "the retire fixture interned a recipe");
            if (retireRecipe >= 0)
            {
                int orphanRow = Db.ContentTable.ObjectRow(retireRecipe, OrphanObj);
                check.Expect(orphanRow >= 0, "allocated an object row under a recipe with material row -1");
                DrawRecipe.Forget(retireModel);
                check.Expect(Db.ContentTable.TryObjectRow(retireRecipe, OrphanObj) == -1,
                             "retiring a recipe whose material row was -1 left its object row orphaned");
            }
        }
        finally
        {
            Db.ContentTable.FreeObject(Pad0);
            Db.ContentTable.FreeObject(Pad);
            Db.ContentTable.FreeObject(OrphanObj);
            Seam.MaterialParams.Forget(o1);
            Seam.MaterialParams.Forget(o2);
            Db.ContentTable.CapOverride = null;
            if (recipe >= 0) DrawRecipe.ContentForCheck(recipe, 0, 0);
            SceneDb.Parts.Free(h1);
            SceneDb.Parts.Free(h2);
            SceneDb.Objects.Free(o1);
            SceneDb.Objects.Free(o2);
            TakeFrame();
            DrawRecipe.Assign(h1.Index, -1);
            DrawRecipe.Assign(h2.Index, -1);
            DrawRecipe.Forget(m);
            DrawRecipe.Forget(retireModel);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            AlloyRenderer.DbTableRestore(snap);
        }
    }

    /// <summary>One object with one drawable part on node <paramref name="node"/>, ready to fold.</summary>
    private static void SetUp(DbId obj, DbId part, ModelDef m, int node)
    {
        int o = obj.Index, p = part.Index;
        InitObject(o);
        SceneDb.ObjModel[o] = m;
        SceneDb.ObjScene[o] = DbId.Make(1, 1);
        SceneDb.ObjFlags[o] = ObjFlag.Static;
        SceneDb.ObjSphere[o] = new Vector4(5f, 5f, 0f, 2f);
        SceneDb.ObjWorld[o] = Matrix4x4.Identity;
        SceneDb.ObjPartFirst[o] = p;
        SceneDb.ObjPartCount[o] = 1;
        InitPart(p);
        SceneDb.PartObj[p] = obj;
        SceneDb.PartModel[p] = m;
        SceneDb.PartNode[p] = node;
        SceneDb.PartParent[p] = -1;
        SceneDb.PartEnabled[p] = true;
        SceneDb.PartMerged[p] = false;
        SceneDb.PartMeshDef[p] = null;
        SceneDb.PartWorld[p] = Matrix4x4.Identity;
        SceneDb.PartScale[p] = 1f;
    }

    /// <summary>The visible-set query yields a visible static's slots, skips a part of an alternate the object
    /// is not showing, and skips an invisible object and another scene's.</summary>
    private static void VisibleSet(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        try
        {
            DbGrid.Reset();
            ModelDef m = TwoPartModel();
            DbId scene = DbId.Make(1, 1), other = DbId.Make(2, 1);
            DbId obj = SceneDb.Objects.Alloc();
            int o = obj.Index;
            InitObject(o);
            SceneDb.ObjModel[o] = m;
            SceneDb.ObjScene[o] = scene;
            SceneDb.ObjFlags[o] = ObjFlag.Static;
            SceneDb.ObjSphere[o] = new Vector4(305f, 305f, 0f, 2f);
            SceneDb.ObjLodShown[o] = 0;
            DbId h0 = SceneDb.Parts.Alloc(), h1 = SceneDb.Parts.Alloc();
            int p0 = h0.Index, p1 = h1.Index;
            for (int k = 0; k < 2; k++)
            {
                int p = k == 0 ? p0 : p1;
                InitPart(p);
                SceneDb.PartObj[p] = obj;
                SceneDb.PartModel[p] = m;
                SceneDb.PartParent[p] = -1;
                SceneDb.PartEnabled[p] = true;
                SceneDb.PartWorld[p] = Matrix4x4.Identity;
            }
            SceneDb.PartNode[p0] = 1; SceneDb.PartNode[p1] = 2;
            SceneDb.PartLodTree[p0] = 1;   // level 0's tree, the one the object shows
            SceneDb.PartLodTree[p1] = 2;   // ...and level 1's, which it does not
            SceneDb.ObjPartFirst[o] = Math.Min(p0, p1);
            SceneDb.ObjPartCount[o] = Math.Abs(p1 - p0) + 1;
            TakeFrame();

            Span<CullPlane> planes = stackalloc CullPlane[6];
            planes.Fill(CullPlane.KeepsEverything);
            planes[0] = new CullPlane(Vector3.UnitX, -100f);   // keep x >= 100; the object sits at 305

            int n = Visible(scene, planes, 0f);
            check.Expect(n == 1, $"only the part of the shown LOD alternate is visible (got {n})");
            check.Expect(n == 1 && VisibleSlot(0) == SceneDb.PartSlot[p0],
                         "...and it is the shown alternate's slot");
            check.Expect(Visible(other, planes, 0f) == 0, "another scene's view yields none of this scene");

            SceneDb.ObjVisible[o] = false;
            check.Expect(Visible(scene, planes, 0f) == 0, "an invisible object yields nothing");
            SceneDb.ObjVisible[o] = true;
            SceneDb.PartEnabled[p0] = false;
            check.Expect(Visible(scene, planes, 0f) == 0, "a disabled subtree yields nothing");
            SceneDb.PartEnabled[p0] = true;
            SceneDb.ObjLodShown[o] = 1;
            check.Expect(Visible(scene, planes, 0f) == 1 && VisibleSlot(0) == SceneDb.PartSlot[p1],
                         "switching the shown alternate switches which slot is visible, with no reseat");

            planes[0] = new CullPlane(Vector3.UnitX, -1e9f);
            check.Expect(Visible(scene, planes, 0f) == 0, "a frustum that reaches nothing yields nothing");

            SceneDb.Parts.Free(h0);
            SceneDb.Parts.Free(h1);
            SceneDb.Objects.Free(obj);
            TakeFrame();
        }
        finally
        {
            AlloyRenderer.DbTableRestore(snap);
        }
    }

    /// <summary>The draw order over seated DB slots: every slot once, grouped by class, class ranges exact.
    /// Runs the real <c>DbOrder</c> over a synthetic database, which is the only off-device way to exercise
    /// the radix and the area index on DB tenants at all.</summary>
    private static void DrawOrder(Checker check, ExtenderLog log)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        try
        {
            ModelDef m = TwoPartModel();
            var objs = new DbId[4];
            var parts = new DbId[4];
            var slots = new int[4];
            var cls = new int[4];
            for (int k = 0; k < 4; k++)
            {
                objs[k] = SceneDb.Objects.Alloc();
                parts[k] = SceneDb.Parts.Alloc();
                SetUp(objs[k], parts[k], m, 1 + (k & 1));
                SceneDb.ObjSphere[objs[k].Index] = new Vector4(k * 12f, 0f, 0f, 1f);
            }
            TakeFrame();
            int seated = 0;
            for (int k = 0; k < 4; k++)
            {
                slots[k] = SceneDb.PartSlot[parts[k].Index];
                if (slots[k] >= 0) seated++;
                cls[k] = slots[k] >= 0 ? AlloyRenderer.ClsOfForSelfCheck(slots[k]) : 0;
            }
            check.Expect(seated == 4, $"four synthetic parts seated ({seated})");
            check.Expect(AlloyRenderer.DbOrderSelfCheck(log, slots, cls),
                         "the DB draw order holds every seated slot once, grouped by class");
            for (int k = 0; k < 4; k++)
            {
                SceneDb.Parts.Free(parts[k]);
                SceneDb.Objects.Free(objs[k]);
            }
            TakeFrame();
        }
        finally
        {
            AlloyRenderer.DbTableRestore(snap);
        }
    }

    /// <summary>Reclassifying movers via <c>OrderIndexMode.RankOnly</c> (texture arrivals, PLT writes) must keep
    /// <c>_dynList</c> ordered by <c>_orderRank</c> so <c>RoutePartsFromCache</c>'s <c>UseDynFastRoute</c> never
    /// breaks early and drops or misroutes <c>Opaque</c>/<c>Cutout</c> movers.</summary>
    private static void RankOnlyDynFastRoute(Checker check, ExtenderLog log)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        try
        {
            ModelDef m = TwoPartModel();
            var objs = new DbId[6];
            var parts = new DbId[6];
            var moverSlots = new int[4];
            var staticSlots = new int[2];
            for (int k = 0; k < 6; k++)
            {
                objs[k] = SceneDb.Objects.Alloc();
                parts[k] = SceneDb.Parts.Alloc();
                SetUp(objs[k], parts[k], m, 1 + (k & 1));
                if (k < 4) SceneDb.ObjFlags[objs[k].Index] = ObjFlag.None;
                SceneDb.ObjSphere[objs[k].Index] = new Vector4(k * 12f, 0f, 0f, 1f);
            }
            TakeFrame();
            int seated = 0;
            for (int k = 0; k < 6; k++)
            {
                int s = SceneDb.PartSlot[parts[k].Index];
                if (s >= 0) seated++;
                if (k < 4) moverSlots[k] = s;
                else staticSlots[k - 4] = s;
            }
            check.Expect(seated == 6, $"four mover and two static parts seated ({seated})");
            check.Expect(AlloyRenderer.DbRankOnlyDynRouteSelfCheck(log, moverSlots, staticSlots),
                         "RankOnly reclassifications keep _dynList ordered and RoutePartsFromCache routes every Opaque/Cutout mover");
            for (int k = 0; k < 6; k++)
            {
                SceneDb.Parts.Free(parts[k]);
                SceneDb.Objects.Free(objs[k]);
            }
            TakeFrame();
        }
        finally
        {
            AlloyRenderer.DbTableRestore(snap);
        }
    }

    /// <summary>A retired recipe slot is held out for one <see cref="DrawRecipe.Pump"/> and handed out after the
    /// second; one a live part still names is not handed out at all; a late dynamic drop leaves the slot's next
    /// tenant alone; a per-instance range is never handed to another mesh. Oracle: the indices the first calls returned.</summary>
    private static void RecipeReuse(Checker check)
    {
        ModelDef a = OneMeshModel("cx_selfcheck_ra"), b = OneMeshModel("cx_selfcheck_rb"), c = OneMeshModel("cx_selfcheck_rc");
        int ra = DrawRecipe.Intern(a, 1, plan: false);
        check.Expect(ra >= 0, "the fixture node interned a recipe");
        DrawRecipe.Forget(a);
        DrawRecipe.Pump();
        int rb = DrawRecipe.Intern(b, 1, plan: false);
        check.Expect(rb >= 0 && rb != ra, "a retired slot is not reused before the fold that releases its draw slots");
        DrawRecipe.Pump();
        int rc = DrawRecipe.Intern(c, 1, plan: false);
        check.Expect(rc == ra, $"a retired slot is reused after it (got {rc}, retired {ra})");
        DrawRecipe.Forget(b);
        DrawRecipe.Forget(c);

        // the fixture's own eviction-in-use is on purpose: kept off the log
        var log = DrawRecipe.Log;
        DrawRecipe.Log = null;
        ModelDef d = OneMeshModel("cx_selfcheck_rd"), e = OneMeshModel("cx_selfcheck_re"), f = OneMeshModel("cx_selfcheck_rf");
        DbId h = SceneDb.Parts.Alloc();
        int rd = DrawRecipe.Intern(d, 1, plan: false);
        DrawRecipe.Assign(h.Index, rd);
        DrawRecipe.Forget(d);
        DrawRecipe.Pump(); DrawRecipe.Pump();
        int re = DrawRecipe.Intern(e, 1, plan: false);
        check.Expect(rd >= 0 && re != rd, "a recipe a live part still names is not handed to another model");
        DrawRecipe.Assign(h.Index, -1);
        DrawRecipe.Pump(); DrawRecipe.Pump();
        int rf = DrawRecipe.Intern(f, 1, plan: false);
        check.Expect(rf == rd, $"...and is once the part lets go (got {rf}, held {rd})");
        SceneDb.Parts.Free(h);
        DrawRecipe.Forget(e); DrawRecipe.Forget(f);
        DrawRecipe.Log = log;

        ModelDef g = OneMeshModel("cx_selfcheck_rg"), k = OneMeshModel("cx_selfcheck_rk");
        int range = MeshArena.AcquireDynamic(g.Nodes[1].Mesh!, 0x5E1F_C4EC_0000_0001UL);
        int rg = DrawRecipe.InternDynamic(g, 1, range);
        RecipeId id = DrawRecipe.IdOf(rg);
        DrawRecipe.Forget(g);   // the model goes first, and its eviction retires the private recipe
        DrawRecipe.Pump(); DrawRecipe.Pump();
        int rk = DrawRecipe.Intern(k, 1, plan: false);
        check.Expect(rg >= 0 && rk == rg, $"the evicted private recipe's slot is reused (got {rk}, retired {rg})");
        DrawRecipe.RetireDynamic(id);   // ...and then its part's drop arrives late
        check.Expect(DrawRecipe.Range(rk) >= 0, "a late dynamic drop leaves the slot's new tenant alone");
        DbId heir = SceneDb.Parts.Alloc();
        SceneDb.PartRecipe[heir.Index] = -1;
        DrawRecipe.Assign(heir.Index, rk);
        check.Expect(!DrawRecipe.Live(id) && !DrawRecipe.Draws(heir.Index, id) && DrawRecipe.Draws(heir.Index, DrawRecipe.IdOf(rk)),
                     "a part on the new tenant is not taken for one on the recipe the slot held before");
        DrawRecipe.Assign(heir.Index, -1);
        SceneDb.Parts.Free(heir);
        DrawRecipe.Forget(k);

        // A part index re-tenanted by another model asks for the same per-instance key with a different mesh.
        MeshDef mp = OneMeshModel("cx_selfcheck_rp").Nodes[1].Mesh!, mq = OneMeshModel("cx_selfcheck_rq").Nodes[1].Mesh!;
        const ulong key = 0x5E1F_C4EC_0000_0002UL;   // not-an-offset: a fixture key, distinct from the one above
        int rp = MeshArena.AcquireDynamic(mp, key), rq = MeshArena.AcquireDynamic(mq, key);
        check.Expect(rp >= 0 && rq >= 0 && rq != rp, $"a per-instance key asked for by another mesh gets a range of its own (got {rq}, held {rp})");
        int rq2 = MeshArena.AcquireDynamic(mq, key);
        check.Expect(rq2 == rq, $"...and the same mesh on that key keeps it (got {rq2}, held {rq})");
        MeshArena.Release(rp); MeshArena.Release(rq); MeshArena.Release(rq2);
    }

    /// <summary>Settling a content pair with no recipe class change triggers <see cref="AlloyRenderer.DbReclassified"/>
    /// from <see cref="FoldFrame"/>: shaders that alter alpha and the lit colour stay out of <see cref="DecalLayer"/> while
    /// the rest promote to ground decals cleanly.</summary>
    private static void ContentDecalPromotion(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        Func<string, byte[]?>? savedBytes = MtrDef.Bytes;
        DbId o = SceneDb.Objects.Alloc(), h = SceneDb.Parts.Alloc();
        ModelDef? m = null;
        try
        {
            MtrDef.Forget();
            MtrDef.Bytes = n => n == "cx_sc_feed_con"
                ? System.Text.Encoding.ASCII.GetBytes("customShaderVS cx_sc_fhd_vs\ncustomShaderFS cx_sc_fhd_fs\n")
                : null;
            var mesh = new MeshDef
            {
                Positions = new[] { Vector3.Zero, Vector3.UnitX, new Vector3(1f, 1f, 0f), Vector3.UnitY },
                Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
                Indices = new uint[] { 0, 1, 2, 0, 2, 3 },
                TransparencyHint = 1,
                MaterialName = "cx_sc_feed_con",
                Textures = new[] { "", "", "", "" },
            };
            mesh.Uv[0] = new[] { Vector2.Zero, Vector2.UnitX, Vector2.One, Vector2.UnitY };
            m = new ModelDef { Name = "cx_sc_feed_decal_mdl", ContentHash = 0xD3CA_1001UL };
            m.Nodes = new[] { new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy },
                              new NodeDef { Name = "sheet", Index = 1, Parent = 0, Kind = NodeKind.TriMesh, Mesh = mesh } };
            SetUp(o, h, m, 1);
            TakeFrame();
            int slot = SceneDb.PartSlot[h.Index];
            int recipe = SceneDb.PartRecipe[h.Index];
            int feat = recipe >= 0 ? DrawRecipe.Feat(recipe) : 0;
            check.Expect(slot >= 0 && ShaderFeatures.IsContent(feat) && AlloyRenderer.DbDecalForSelfCheck(slot) == 0,
                         "an unsettled content-pair sheet stays out of DecalLayer at initial seat");

            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: true, setsAlpha: true);
            FoldFrame();
            check.Expect(slot >= 0 && AlloyRenderer.DbDecalForSelfCheck(slot) == 0,
                         "a settled content pair with Cuts/SetsAlpha that edits the lit colour keeps _oDecal == 0 across FoldFrame");

            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: true, setsAlpha: true, surfaceOnly: true);
            FoldFrame();
            slot = SceneDb.PartSlot[h.Index];
            check.Expect(slot >= 0 && AlloyRenderer.DbDecalForSelfCheck(slot) == 1,
                         "a road whose pair only sets its alpha is not promoted to DecalLayer when the pair settles");

            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: false, setsAlpha: false);
            FoldFrame();
            check.Expect(slot >= 0 && AlloyRenderer.DbDecalForSelfCheck(slot) == 1
                         && AlloyRenderer.ClsOfForSelfCheck(slot) == (int)AlloyClass.Blended,
                         "settling a non-alpha-modifying content pair triggers FoldFrame -> DbReclassified promotion to DecalLayer");
        }
        finally
        {
            DrawRecipe.Assign(h.Index, -1);
            SceneDb.Parts.Free(h);
            SceneDb.Objects.Free(o);
            TakeFrame();
            if (m != null) DrawRecipe.Forget(m);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MtrDef.Forget();
            MtrDef.Bytes = savedBytes;
            MeshArena.FrameEdgeForCheck();
            AlloyRenderer.DbTableRestore(snap);
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
        }
    }

    /// <summary>Ground decals (<c>_oDecal == 1</c>) never cast shadows, so sloped road and splotch sheets cannot
    /// shadow the terrain beneath them; non-decal static blended sheets keep casting, and promoting a slot into
    /// <see cref="DecalLayer"/> through <see cref="FoldFrame"/> revokes cast admission.</summary>
    private static void GroundDecalCasterExclusion(Checker check)
    {
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        Func<string, byte[]?>? savedBytes = MtrDef.Bytes;
        DbId sc = SceneDb.Scenes.Alloc(), oDecal = SceneDb.Objects.Alloc(), hDecal = SceneDb.Parts.Alloc(),
             oWash = SceneDb.Objects.Alloc(), hWash = SceneDb.Parts.Alloc();
        ModelDef? mDecal = null, mWash = null;
        try
        {
            SceneDb.SceneIsWorld[sc.Index] = true;
            MtrDef.Forget();
            MtrDef.Bytes = n => n == "cx_sc_gdc_con"
                ? System.Text.Encoding.ASCII.GetBytes("customShaderVS cx_sc_gdc_vs\ncustomShaderFS cx_sc_gdc_fs\n")
                : null;
            static MeshDef FlatSheet(int th, string tex, string mtr = "")
            {
                var mesh = new MeshDef
                {
                    Positions = new[] { Vector3.Zero, Vector3.UnitX, new Vector3(1f, 1f, 0f), Vector3.UnitY },
                    Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
                    Indices = new uint[] { 0, 1, 2, 0, 2, 3 },
                    BMin = Vector3.Zero,
                    BMax = new Vector3(1f, 1f, 0.1f),
                    Radius = 1f,
                    TransparencyHint = th,
                    MaterialName = mtr,
                    Textures = new[] { tex, "", "", "" },
                };
                mesh.Uv[0] = new[] { Vector2.Zero, Vector2.UnitX, Vector2.One, Vector2.UnitY };
                return mesh;
            }
            mDecal = new ModelDef { Name = "cx_sc_gdc_decal_mdl", ContentHash = 0xD3CA_2001UL };
            mDecal.Nodes = new[] { new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy },
                                   new NodeDef { Name = "road", Index = 1, Parent = 0, Kind = NodeKind.TriMesh, Mesh = FlatSheet(1, "cx_selfcheck_gdc_road", "cx_sc_gdc_con") } };
            mWash = new ModelDef { Name = "cx_sc_gdc_wash_mdl", ContentHash = 0xD3CA_2002UL };
            mWash.Nodes = new[] { new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy },
                                  new NodeDef { Name = "sheet", Index = 1, Parent = 0, Kind = NodeKind.TriMesh, Mesh = FlatSheet(0, "cx_selfcheck_gdc_wash") } };

            void Wire(DbId o, DbId h, ModelDef m)
            {
                SetUp(o, h, m, 1);
                SceneDb.ObjScene[o.Index] = sc;
                SceneDb.ObjFlags[o.Index] = ObjFlag.Static | ObjFlag.Tile;
                SceneDb.ObjTint[o.Index] = Vector4.One;
                SceneDb.ObjVisible[o.Index] = true;
                SceneDb.PartEnabled[h.Index] = true;
                SceneDb.PartAlpha[h.Index] = 1f;
                SceneDb.PartFade[h.Index] = 1f;
            }
            Wire(oDecal, hDecal, mDecal);
            Wire(oWash, hWash, mWash);
            TakeFrame();
            int rDecal = SceneDb.PartRecipe[hDecal.Index], rWash = SceneDb.PartRecipe[hWash.Index];
            if (rDecal >= 0) TexRegistry.Land(DrawRecipe.Tex(rDecal, 0), 9992u, 16, 1ul, TexCoverage.Blended);
            if (rWash >= 0) TexRegistry.Land(DrawRecipe.Tex(rWash, 0), 9993u, 16, 1ul, TexCoverage.Blended);
            SceneDb.Parts.Mark(hDecal.Index, Dirty.Anim);
            SceneDb.Parts.Mark(hWash.Index, Dirty.Anim);
            FoldFrame();

            int sDecal = SceneDb.PartSlot[hDecal.Index], sWash = SceneDb.PartSlot[hWash.Index];
            int feat = rDecal >= 0 ? DrawRecipe.Feat(rDecal) : 0;
            check.Expect(sWash >= 0 && AlloyRenderer.DbDecalForSelfCheck(sWash) == 0 && AlloyRenderer.CastOk(sWash),
                         "a non-decal static blended sheet stays admitted to shadow casting");
            check.Expect(sDecal >= 0 && AlloyRenderer.DbDecalForSelfCheck(sDecal) == 0 && AlloyRenderer.CastOk(sDecal),
                         "a sheet not yet promoted to DecalLayer casts before settling");

            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: false, setsAlpha: false);
            FoldFrame();
            check.Expect(sDecal >= 0 && AlloyRenderer.DbDecalForSelfCheck(sDecal) == 1 && !AlloyRenderer.CastOk(sDecal),
                         "promoting a ground decal into DecalLayer revokes shadow-caster admission");
        }
        finally
        {
            DrawRecipe.Assign(hDecal.Index, -1);
            DrawRecipe.Assign(hWash.Index, -1);
            SceneDb.Parts.Free(hDecal);
            SceneDb.Parts.Free(hWash);
            SceneDb.Objects.Free(oDecal);
            SceneDb.Objects.Free(oWash);
            SceneDb.Scenes.Free(sc);
            TakeFrame();
            if (mDecal != null) DrawRecipe.Forget(mDecal);
            if (mWash != null) DrawRecipe.Forget(mWash);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MtrDef.Forget();
            MtrDef.Bytes = savedBytes;
            MeshArena.FrameEdgeForCheck();
            AlloyRenderer.DbTableRestore(snap);
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
        }
    }

    /// <summary>A blended skinned part with an alpha-altering custom shader stays excluded before its content pair
    /// settles, admits to shadows through <see cref="FoldFrame"/> once settled (even though its class stayed Blended),
    /// and revokes again if settled without own depth.</summary>
    private static void ContentBlendedSkinnedCasterSettle(Checker check)
    {
        bool wasSkinning = AlloyRenderer.SelfCheckSkinning(true);
        AlloyRenderer.DbSnapshot snap = AlloyRenderer.DbTableSnapshot();
        Func<string, byte[]?>? savedBytes = MtrDef.Bytes;
        DbId sc = SceneDb.Scenes.Alloc(), o = SceneDb.Objects.Alloc(), h = SceneDb.Parts.Alloc();
        ModelDef? m = null;
        try
        {
            SceneDb.SceneIsWorld[sc.Index] = true;
            MtrDef.Forget();
            MtrDef.Bytes = n => n == "cx_sc_cast_con"
                ? System.Text.Encoding.ASCII.GetBytes("transparency 1\ncustomShaderVS cx_sc_cast_vs\ncustomShaderFS cx_sc_cast_fs\n")
                : null;
            var mesh = new MeshDef
            {
                Positions = new[] { Vector3.Zero, Vector3.UnitX, new Vector3(1f, 1f, 0f), Vector3.UnitY },
                Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
                Indices = new uint[] { 0, 1, 2, 0, 2, 3 },
                BMin = Vector3.Zero,
                BMax = new Vector3(1f, 1f, 0.1f),
                Radius = 1f,
                TransparencyHint = 1,
                MaterialName = "cx_sc_cast_con",
                Textures = new[] { "cx_selfcheck_cast_dif", "", "", "" },
            };
            mesh.Uv[0] = new[] { Vector2.Zero, Vector2.UnitX, Vector2.One, Vector2.UnitY };
            var skin = new SkinDef
            {
                Bones = new uint[] { 0u, 0u, 0u, 0u },
                Weights = new[] { Vector4.UnitX, Vector4.UnitX, Vector4.UnitX, Vector4.UnitX },
            };
            m = new ModelDef { Name = "cx_sc_cast_skin_mdl", ContentHash = 0xCA57_5B12UL };
            m.Nodes = new[]
            {
                new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy },
                new NodeDef { Name = "hair", Index = 1, Parent = 0, Kind = NodeKind.Skin, Mesh = mesh, Skin = skin },
            };
            SetUp(o, h, m, 1);
            SceneDb.ObjScene[o.Index] = sc;
            SceneDb.ObjTint[o.Index] = Vector4.One;
            SceneDb.ObjVisible[o.Index] = true;
            SceneDb.PartEnabled[h.Index] = true;
            SceneDb.PartAlpha[h.Index] = 1f;
            SceneDb.PartFade[h.Index] = 1f;
            SceneDb.PartBoneBase[h.Index] = 16;
            TakeFrame();
            int recipe = SceneDb.PartRecipe[h.Index];
            if (recipe >= 0) TexRegistry.Land(DrawRecipe.Tex(recipe, 0), 9991u, 16, 1ul, TexCoverage.Blended);
            AlloyRenderer.DbOrder();
            AlloyRenderer.PoseSkinned();
            SceneDb.Parts.Mark(h.Index, Dirty.Anim);
            FoldFrame();

            int slot = SceneDb.PartSlot[h.Index];
            int feat = recipe >= 0 ? DrawRecipe.Feat(recipe) : 0;
            check.Expect(slot >= 0 && ShaderFeatures.IsContent(feat)
                         && AlloyRenderer.ClsOfForSelfCheck(slot) == (int)AlloyClass.Blended
                         && AlloyRenderer.SlotSkinned(slot) && !AlloyRenderer.CastOk(slot),
                         $"an unsettled blended skinned content part stays excluded from shadow casting (slot={slot} feat={feat} cls={(slot >= 0 ? AlloyRenderer.ClsOfForSelfCheck(slot) : -1)} skin={(slot >= 0 && AlloyRenderer.SlotSkinned(slot))} castOk={(slot >= 0 && AlloyRenderer.CastOk(slot))})");

            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: true, setsAlpha: true, forwardOnly: true);
            FoldFrame();
            bool admitted = slot >= 0 && AlloyRenderer.CastOk(slot)
                            && AlloyRenderer.TryCaster(slot, out AlloyRenderer.CasterFacts f)
                            && f.Blended && f.Skinned && f.Content == feat;
            check.Expect(admitted,
                         "settling a forward-only alpha-altering content pair admits the blended skinned caster through FoldFrame");

            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: false, setsAlpha: false, forwardOnly: false);
            FoldFrame();
            check.Expect(slot >= 0 && !AlloyRenderer.CastOk(slot),
                         "settling a content pair without own depth revokes blended skinned shadow admission");
        }
        finally
        {
            DrawRecipe.Assign(h.Index, -1);
            SceneDb.Parts.Free(h);
            SceneDb.Objects.Free(o);
            SceneDb.Scenes.Free(sc);
            TakeFrame();
            if (m != null) DrawRecipe.Forget(m);
            DrawRecipe.Pump();
            DrawRecipe.Pump();
            MtrDef.Forget();
            MtrDef.Bytes = savedBytes;
            MeshArena.FrameEdgeForCheck();
            AlloyRenderer.DbTableRestore(snap);
            AlloyRenderer.SelfCheckSkinning(wasSkinning);
            SceneDb.Objects.TakeDirty();
            SceneDb.Parts.TakeDirty();
        }
    }

    private static ModelDef OneMeshModel(string name)
    {
        var m = new ModelDef { Name = name };
        m.Nodes = new[] { new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy }, MeshNode("a", 1) };
        return m;
    }

    /// <summary>The one model every case here uses, so the teardown has exactly one thing to retire.</summary>
    private static ModelDef? _fixtureModel;

    /// <summary>A synthetic two-mesh model: a root dummy and two drawable nodes, each with a unit cube's worth
    /// of bounds and one triangle, which is all a recipe needs.</summary>
    private static ModelDef TwoPartModel()
    {
        if (_fixtureModel != null) return _fixtureModel;
        var m = new ModelDef { Name = "cx_selfcheck", ContentHash = 0xC0FFEEUL };
        var root = new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy };
        m.Nodes = new[] { root, MeshNode("a", 1), MeshNode("b", 2) };
        m.NodeByName["root"] = 0; m.NodeByName["a"] = 1; m.NodeByName["b"] = 2;
        _fixtureModel = m;
        return m;
    }

    private static NodeDef MeshNode(string name, int index) => new()
    {
        Name = name,
        Index = index,
        Parent = 0,
        Kind = NodeKind.TriMesh,
        Mesh = new MeshDef
        {
            Positions = new[] { Vector3.Zero, Vector3.UnitX, Vector3.UnitY },
            Indices = new uint[] { 0, 1, 2 },
            BMin = new Vector3(-0.5f, -0.5f, -0.5f),
            BMax = new Vector3(0.5f, 0.5f, 0.5f),
            Radius = 0.87f,
            // Deliberately textureless: a fixture that named one would ACQUIRE it, and a check's fixture has
            // no business in the resident set a live session reports on.
            Textures = new[] { "", "", "", "" },
        },
    };
}
