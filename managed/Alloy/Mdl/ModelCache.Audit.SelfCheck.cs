using System;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy.Mdl;

public static partial class ModelCache
{
    /// <summary>A row that keeps a model the cache let go of is counted, in each of the five columns, until it lets go too.</summary>
    [SelfCheckSuite(SuitePhase.AfterServices)]
    private static void AuditSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "ModelCache.AuditSelfCheck");
        IModelSource? had = _source;
        long? budget = BudgetOverride;
        Action<ModelDef>? evicting = Evicting, after = EvictingAfter;
        (Evicting, EvictingAfter) = (null, null);
        DbId part = SceneDb.Parts.Alloc(), obj = SceneDb.Objects.Alloc(), tile = SceneDb.Tiles.Alloc();
        try
        {
            Clear();
            BudgetOverride = long.MaxValue;
            var src = new Fixture();
            src.Models["kept"] = new ModelDef { Name = "kept", Nodes = [new NodeDef { Name = "root" }] };
            SetSource(src);
            int before = Pass();
            ModelDef m = Acquire("kept")!;
            (string Column, Action<ModelDef?> Put)[] rows =
            [
                ("PartModel", d => SceneDb.PartModel[part.Index] = d), ("ObjModel", d => SceneDb.ObjModel[obj.Index] = d),
                ("ObjSeamLodModel1", d => SceneDb.ObjSeamLodModel1[obj.Index] = d), ("ObjSeamLodModel2", d => SceneDb.ObjSeamLodModel2[obj.Index] = d),
                ("TileModel", d => SceneDb.TileModel[tile.Index] = d),
            ];
            foreach (var row in rows) row.Put(m);
            check.Expect(Pass() == before, "a row may hold a model the cache has");
            check.Expect(Invalidate("kept") && Pass() == before, "and one that waits for its last holder");
            Release(m);
            check.Expect(Pass() == before + rows.Length, $"{rows.Length} rows hold a model that left, {GoneInRows - before} are counted");
            foreach (var row in rows)
            {
                int was = GoneInRows;
                row.Put(null);
                check.Expect(Pass() == was - 1, $"{row.Column} let go and is still counted");
            }
            SceneDb.PartModel[part.Index] = new ModelDef { Name = "made here" };
            check.Expect(Pass() == before, "a model that was never in the cache is nobody's loss");
            SceneDb.PartModel[part.Index] = null;
            AllocMark mark = AllocMark.Start();
            for (int i = 0; i < 1000; i++) Audit();
            check.Expect(mark.Delta() == 0, "the audit makes no garbage");
        }
        finally
        {
            SceneDb.Parts.Free(part);
            SceneDb.Objects.Free(obj);
            SceneDb.Tiles.Free(tile);
            Clear();
            SetSource(had);
            BudgetOverride = budget;
            (Evicting, EvictingAfter) = (evicting, after);
            ResetCounters();
        }
        if (check.Ok) log.Info("ModelCache.AuditSelfCheck: passed");

        static int Pass()
        {
            long passes = Audit();                       // the pass under way began before the change
            while (Audit() == passes) { }
            while (Audit() == passes + 1) { }
            return GoneInRows;
        }
    }
}
