using System.Collections.Generic;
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
        ExtenderLog? live = _log;
        var heard = new List<string>();
        nint objects = SceneDb.Objects.FreshForCheck(), parts = SceneDb.Parts.FreshForCheck();
        using (new DbLights.ForCheck())
        {
            _log = new ExtenderLog { Tap = heard.Add };
            _said.Remove(LightTableFull);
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

            // no room: said once, and no lamp until the tile is placed again
            for (DbId id; !(id = SceneDb.Lights.Alloc()).IsNull;) SceneDb.LitPart[id.Index] = -1;
            t = Place(default, room, at, 0, 0);
            Place(default, room, CellPos(2, 1, 0), 0, 0);
            check.Expect(SceneDb.TileLightCount[t] == 0 && heard.FindAll(static l => l.Contains(LightTableFull, System.StringComparison.Ordinal)).Count == 1, $"two tiles without room for their lamps are said once ({SceneDb.TileLightCount[t]} lamps, {string.Join(" | ", heard)})");
            for (int k = 1; k < SceneDb.Lights.High; k++) if (SceneDb.Lights.LiveAt(k)) SceneDb.Lights.Free(SceneDb.Lights.IdAt(k));
            SetTileLights(default, at, Vector3.One, Vector3.One);
            check.Expect(SceneDb.TileLightCount[t] == 0, "room alone does not bring them back");
            t = Place(default, room, at, 0, 0);
            check.Expect(SceneDb.TileLightCount[t] == 2, $"the tile placed again has them ({SceneDb.TileLightCount[t]})");
            _said.Remove(LightTableFull);
            ResetAll();
        }
        SceneDb.Parts.PutBackForCheck(parts);
        SceneDb.Objects.PutBackForCheck(objects);
        _log = live;
        log.Info(check.Ok ? "TileBuild.LightsSelfCheck: passed" : "TileBuild.LightsSelfCheck: FAILED");
    }
}
