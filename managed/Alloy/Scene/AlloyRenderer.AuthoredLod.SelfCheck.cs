using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Off-device: a slot whose object ships <c>.lod</c> alternates draws no generated run, in colour or
    /// shadow, and the same slot without one still does. Oracles: hand arithmetic (a 1 u sphere 100 u off at 540 px
    /// per unit spans 10.8 px, under the 150 px floor: level 2) and the arena fixture's own 6 and 3 index counts.
    /// Likewise the ground of a tile whose model carries a road sheet, in colour. Scratch slot 0, restored.</summary>
    internal static void AuthoredLodSelfCheck(Checker check, int range)
    {
        const int i = 0;
        int recipe = DrawRecipe.FlagsForCheck(0);
        DbId obj = SceneDb.Objects.Alloc(), part = SceneDb.Parts.Alloc();
        check.Expect(recipe >= 0 && !obj.IsNull && !part.IsNull, "the authored-LOD check found no free recipe, object or part");
        if (recipe >= 0 && !obj.IsNull && !part.IsNull)
        {
            int wasPart = _oDbPart[i], wasRecipe = _oDbRecipe[i];
            Sphere wasSph = _dSph[i];
            Vector3 wasEye = _eyePos;
            float wasScale = _lodScale, px1 = Lod.Px1.V, px2 = Lod.Px2.V, bias = Lod.Bias.V;
            bool master = Lod.G.Master is { V: true };
            if (Lod.G.Master != null) Lod.G.Master.V = true;
            Lod.Px1.V = 500f; Lod.Px2.V = 150f; Lod.Bias.V = 1f;
            DrawRecipe.RangeForCheck(recipe, range);
            SceneDb.PartObj[part.Index] = obj;
            _oDbPart[i] = part.Index; _oDbRecipe[i] = recipe;
            _eyePos = Vector3.Zero; _lodScale = 540f;
            _dSph[i] = new Sphere { Center = new Vector3(100f, 0f, 0f), Radius = 1f };

            check.Expect(RowLevel(i) == 2, "a far slot with no .lod does not earn the coarsest generated level");
            check.Expect(DbCasterLevels(i, out uint c1, out _, out uint c2, out _) && c1 == 6 && c2 == 3,
                         "a caster with no .lod does not stage the fixture's two generated runs");
            SceneDb.ObjSeamLodModel1[obj.Index] = new ModelDef { Name = "cxtest_lod1" };
            check.Expect(RowLevel(i) == 0, "a slot whose model ships a .lod earns a generated level");
            DbCasterLevels(i, out uint a1, out _, out uint a2, out _);
            check.Expect(a1 == 0 && a2 == 0, "a caster whose model ships a .lod stages a generated run");

            SceneDb.ObjSeamLodModel1[obj.Index] = null;

            // Ground a road sheet lies on. The oracle is the rule: the tile's model carries an up-facing see-through
            // sheet, so the tile's ground keeps level 0 at the distance that earned level 2 above; the same model on
            // a placeable, and a tile whose model has no sheet, still thin.
            ObjFlag wasFlags = SceneDb.ObjFlags[obj.Index];
            ModelDef? wasObjModel = SceneDb.ObjModel[obj.Index], wasPartModel = SceneDb.PartModel[part.Index];
            var sheet = new MeshDef
            {
                Positions = new[] { new Vector3(-1f, -1f, 0.01f), new Vector3(1f, -1f, 0.01f), new Vector3(-1f, 1f, 0.01f), new Vector3(1f, 1f, 0.01f) },
                Normals = new[] { Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ, Vector3.UnitZ },
                Indices = new uint[] { 0, 1, 2, 1, 3, 2 },
                TransparencyHint = 1,
            };
            var road = new ModelDef { Name = "cxtest_road" };
            road.Nodes = new[]
            {
                new NodeDef { Name = "root", Index = 0, Kind = NodeKind.Dummy },
                new NodeDef { Name = "road", Index = 1, Parent = 0, Kind = NodeKind.TriMesh, Mesh = sheet },
            };
            var bare = new ModelDef { Name = "cxtest_bare" };
            SceneDb.PartModel[part.Index] = null;
            SceneDb.ObjModel[obj.Index] = road;
            SceneDb.ObjFlags[obj.Index] = ObjFlag.Tile | ObjFlag.Static;
            check.Expect(DrawRecipe.CarriesGroundSheet(road) && !DrawRecipe.CarriesGroundSheet(bare),
                         "a model with an up-facing transparencyhint sheet carries a ground sheet, and one with no mesh does not");
            check.Expect(DbDecalGround(i) && RowLevel(i) == 0,
                         "the ground of a tile whose model carries a road sheet earns a generated level under it");
            SceneDb.ObjFlags[obj.Index] = ObjFlag.Static;
            check.Expect(!DbDecalGround(i) && RowLevel(i) == 2, "a placeable's part is held at its base run for a sheet in its model");
            SceneDb.ObjFlags[obj.Index] = ObjFlag.Tile | ObjFlag.Static;
            SceneDb.ObjModel[obj.Index] = bare;
            check.Expect(!DbDecalGround(i) && RowLevel(i) == 2, "a tile with no ground sheet lost its generated levels");
            SceneDb.ObjFlags[obj.Index] = wasFlags;
            SceneDb.ObjModel[obj.Index] = wasObjModel;
            SceneDb.PartModel[part.Index] = wasPartModel;

            SceneDb.PartObj[part.Index] = default;
            _oDbPart[i] = wasPart; _oDbRecipe[i] = wasRecipe; _dSph[i] = wasSph;
            _eyePos = wasEye; _lodScale = wasScale;
            Lod.Px1.V = px1; Lod.Px2.V = px2; Lod.Bias.V = bias;
            if (Lod.G.Master != null) Lod.G.Master.V = master;
        }
        if (recipe >= 0) { DrawRecipe.RangeForCheck(recipe, -1); DrawRecipe.ReleaseForCheck(recipe); }
        if (!obj.IsNull) SceneDb.Objects.Free(obj);
        if (!part.IsNull) SceneDb.Parts.Free(part);
    }
}
