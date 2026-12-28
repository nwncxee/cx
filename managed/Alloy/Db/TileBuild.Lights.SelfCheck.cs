using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>What the lights of a tile leave behind, on tables of their own.</summary>
public static partial class TileBuild
{
    /// <summary>A light that is let go is no part's any more, there and then, and the walk that looks through the lights names one that is. Oracle:
    /// counts of a tile with two lamps, written by hand.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void LightsSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "TileBuild.LightsSelfCheck");
        nint objects = SceneDb.Objects.FreshForCheck(), parts = SceneDb.Parts.FreshForCheck();
        using (new DbLights.ForCheck())
        {
            ModelDef room = TileBuildCheck.MakeModel("cxtest_lamps", TileBuildCheck.Light("cxtest_lampsml1", 1, new Vector3(1, 1, 3)), TileBuildCheck.Light("window", 2, new Vector3(2, 2, 2)));
            InitGrid(default, 4, 4, 0, 10f);
            SetTileset(5f);
            Vector3 at = CellPos(1, 1, 0);

            int t = Place(default, room, at, 0, 0);
            DbId obj = SceneDb.TileObj[t];
            check.Expect(SceneDb.TileLightCount[t] == 2 && DbInputs.LightCount == 2 && LightRig.AuditedNow().Length == 0, $"a tile's two lamps are filed ({SceneDb.TileLightCount[t]}, {DbInputs.LightCount}{LightRig.Audited()})");
            DbId row = SceneDb.TileLightIds[t * SceneDb.TileLightStride];
            SceneDb.Lights.Free(row);   // a row that goes while its part stays, as a lamp dropped without its part would leave it
            check.Expect(LightRig.AuditedNow() == " filed parts whose light is gone 1", $"a lamp left behind is named, not `{LightRig.Audited()}`");
            DbInputs.PartDestroyed(SceneDb.LitPart[row.Index]);
            FreeLights(obj, t);
            check.Expect(DbInputs.LightCount == 0 && LightRig.AuditedNow().Length == 0, $"the lamps of a tile go before its parts do ({DbInputs.LightCount} filed{LightRig.Audited()})");
            DeleteTile(default, at);
            ResetAll();
        }
        SceneDb.Parts.PutBackForCheck(parts);
        SceneDb.Objects.PutBackForCheck(objects);
        log.Info(check.Ok ? "TileBuild.LightsSelfCheck: passed" : "TileBuild.LightsSelfCheck: FAILED");
    }
}
