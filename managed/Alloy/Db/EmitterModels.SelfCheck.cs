using System.Collections.Generic;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

internal static unsafe partial class EmitterModels
{
    /// <summary>Rows that are not named as often as parts and objects are of their model, by a count of all of them.</summary>
    private static int Miscounted()
    {
        var by = new Dictionary<uint, int>();
        int wrong = 0;
        foreach (ModelColumn models in new[] { SceneDb.PartModel, SceneDb.ObjModel })
        {
            for (int i = 0; i < models.Length; i++)
            {
                uint row = models.RowAt(i);
                if (models[i] is { } m ? row != m.EmitterRow || !Lives(row) : row != 0) wrong++;
                if (row != 0) by[row] = by.GetValueOrDefault(row) + 1;
            }
        }
        for (uint i = 0; i < _view.Rows; i++)
            if (_view.Users[i] != (_view.Ids[i] == 0 ? 0 : by.GetValueOrDefault(_view.Ids[i]))) wrong++;
        return wrong;
    }

    /// <summary>The rows of the models that parts and objects are of. Oracle: a count of both columns, and rows written here.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "EmitterModels.SelfCheck");
        check.Expect(Miscounted() == 0, "every row is named as often as whoever ran before left it");
        ModelDef a = new() { Name = "emr_a" }, b = new() { Name = "emr_b" };
        const int P = SceneDb.MaxParts - 1, O = SceneDb.MaxObjects - 1;
        ModelDef? part = SceneDb.PartModel[P], obj = SceneDb.ObjModel[O];
        SceneDb.PartModel[P] = a; SceneDb.PartModel[P - 1] = a; SceneDb.ObjModel[O] = b;
        uint of = a.EmitterRow, other = b.EmitterRow;
        check.Expect(Lives(of) && Lives(other) && of != other && Users(a) == 2 && Users(b) == 1, "two models have a row each, which all of a model share");
        SceneDb.PartModel[P] = b; SceneDb.PartModel[P] = b; SceneDb.PartModel[P - 1] = null;
        check.Expect(a.EmitterRow == of && Users(a) == 0 && Users(b) == 2 && Miscounted() == 0, "the column goes over to another model, and the count with it");
        for (int k = 0; k < 9000; k++) { SceneDb.PartModel[P - 1] = new ModelDef { Name = "emr_many" }; if (k % 1000 == 0) check.Expect(Lives(other), "a row somebody names stays"); }
        check.Expect(!Lives(of), "one nobody names goes when many have gathered");
        SceneDb.PartModel[P - 1] = a;
        check.Expect(Lives(a.EmitterRow) && a.EmitterRow != of && Miscounted() == 0, "and comes again under another id");
        SceneDb.PartModel[P] = part; SceneDb.PartModel[P - 1] = null; SceneDb.ObjModel[O] = obj;
        check.Expect(Miscounted() == 0, "nothing is left of it");
        log.Info(check.Ok ? "EmitterModels.SelfCheck: passed" : "EmitterModels.SelfCheck: FAILED");

        static int Users(ModelDef m) => _view.Users[m.EmitterRow & IndexMask];
    }
}
