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

    /// <summary>Off-device: verifies character/player classification, <c>CullBoxFlags</c> mutual exclusion with
    /// small-prop culling, <c>RowLevel</c>, and <c>DbCasterLevels</c> across NPCs, rigid attachments (backpacks),
    /// <c>SeamFlag.Character</c>-only objects, and the player character.</summary>
    internal static void CharacterLodSelfCheck(Checker check, int range)
    {
        const int i = 0;
        int recipe = DrawRecipe.FlagsForCheck(0);
        DbId npc = SceneDb.Objects.Alloc(), backpack = SceneDb.Objects.Alloc(),
             player = SceneDb.Objects.Alloc(), ppack = SceneDb.Objects.Alloc(),
             part = SceneDb.Parts.Alloc();
        check.Expect(recipe >= 0 && !npc.IsNull && !backpack.IsNull && !player.IsNull && !ppack.IsNull && !part.IsNull,
          "the character-LOD check found no free recipe, objects, or part");
        if (recipe < 0 || npc.IsNull || backpack.IsNull || player.IsNull || ppack.IsNull || part.IsNull)
        {
            if (recipe >= 0) DrawRecipe.ReleaseForCheck(recipe);
            if (!npc.IsNull) SceneDb.Objects.Free(npc);
            if (!backpack.IsNull) SceneDb.Objects.Free(backpack);
            if (!player.IsNull) SceneDb.Objects.Free(player);
            if (!ppack.IsNull) SceneDb.Objects.Free(ppack);
            if (!part.IsNull) SceneDb.Parts.Free(part);
            return;
        }

        int wasPart = _oDbPart[i], wasRecipe = _oDbRecipe[i], wasPlayerRoot = _playerLod.PlayerRoot;
        Sphere wasSph = _dSph[i];
        Vector3 wasEye = _eyePos;
        float wasScale = _lodScale, px1 = Lod.Px1.V, px2 = Lod.Px2.V, bias = Lod.Bias.V,
              cpx1 = Lod.CharPx1.V, cpx2 = Lod.CharPx2.V;
        bool master = Lod.G.Master is { V: true }, chars = Lod.Chars.V, pfull = Lod.PlayerFull.V;
        DbId wasPartObj = SceneDb.PartObj[part.Index];
        ObjFlag wasNpcF = SceneDb.ObjFlags[npc.Index], wasBpF = SceneDb.ObjFlags[backpack.Index],
                wasPlF = SceneDb.ObjFlags[player.Index], wasPpF = SceneDb.ObjFlags[ppack.Index];
        uint wasNpcS = SceneDb.ObjSeamFlags[npc.Index], wasBpS = SceneDb.ObjSeamFlags[backpack.Index],
             wasPlS = SceneDb.ObjSeamFlags[player.Index], wasPpS = SceneDb.ObjSeamFlags[ppack.Index];
        DbId wasBpAt = SceneDb.ObjAttachTo[backpack.Index], wasPpAt = SceneDb.ObjAttachTo[ppack.Index];
        DbId wasNpcRoot = SceneDb.ObjRunRoot[npc.Index], wasBpRoot = SceneDb.ObjRunRoot[backpack.Index],
             wasPlRoot = SceneDb.ObjRunRoot[player.Index], wasPpRoot = SceneDb.ObjRunRoot[ppack.Index];
        Vector4 wasNpcSph = SceneDb.ObjSphere[npc.Index], wasBpSph = SceneDb.ObjSphere[backpack.Index],
                wasPlSph = SceneDb.ObjSphere[player.Index], wasPpSph = SceneDb.ObjSphere[ppack.Index];

        try
        {
            if (Lod.G.Master != null) Lod.G.Master.V = true;
            Lod.Px1.V = 550f; Lod.Px2.V = 240f; Lod.Bias.V = 1f;
            Lod.Chars.V = true; Lod.PlayerFull.V = true; Lod.CharPx1.V = 60f; Lod.CharPx2.V = 25f;
            DrawRecipe.RangeForCheck(recipe, range);
            _oDbPart[i] = part.Index; _oDbRecipe[i] = recipe;
            _eyePos = Vector3.Zero; _lodScale = 540f;
            // r=1 at dist=20 -> px=54 (world: LOD2, character: LOD1, player: LOD0)
            _dSph[i] = new Sphere { Center = new Vector3(20f, 0f, 0f), Radius = 1f };

            SceneDb.ObjFlags[npc.Index] = ObjFlag.Creature; SceneDb.ObjSeamFlags[npc.Index] = 0;
            SceneDb.ObjRunRoot[npc.Index] = npc; SceneDb.ObjSphere[npc.Index] = new Vector4(20f, 0f, 0f, 1f);
            SceneDb.ObjFlags[backpack.Index] = ObjFlag.None; SceneDb.ObjSeamFlags[backpack.Index] = 0;
            SceneDb.ObjAttachTo[backpack.Index] = npc; SceneDb.ObjRunRoot[backpack.Index] = backpack;
            SceneDb.ObjSphere[backpack.Index] = new Vector4(20f, 0f, 0f, 0.5f);
            SceneDb.ObjFlags[player.Index] = ObjFlag.Creature; SceneDb.ObjSeamFlags[player.Index] = 0;
            SceneDb.ObjRunRoot[player.Index] = player; SceneDb.ObjSphere[player.Index] = new Vector4(20f, 0f, 0f, 1f);
            SceneDb.ObjFlags[ppack.Index] = ObjFlag.None; SceneDb.ObjSeamFlags[ppack.Index] = 0;
            SceneDb.ObjAttachTo[ppack.Index] = player; SceneDb.ObjRunRoot[ppack.Index] = player;
            SceneDb.ObjSphere[ppack.Index] = new Vector4(20f, 0f, 0f, 0.5f);

            // Plain small world prop (backpack unattached): SmallProp flag 1, world LOD2.
            SceneDb.ObjAttachTo[backpack.Index] = default;
            SceneDb.PartObj[part.Index] = backpack;
            SetPlayerRootForCheck(player.Index);
            check.Expect(CullBoxFlags(i, 0.5f) == (float)CullPass.BoxFlagSmallProp && RowLevel(i) == 2,
              "an unattached small prop carries BoxFlagSmallProp and uses world LOD thresholds");

            // NPC and its rigid attachment (even with stale ObjRunRoot): Character flag 2 (no SmallProp), LOD1, shadows staged.
            SceneDb.ObjAttachTo[backpack.Index] = npc;
            SceneDb.PartObj[part.Index] = npc;
            check.Expect(CullBoxFlags(i, 0.5f) == (float)CullPass.BoxFlagCharacter && RowLevel(i) == 1
                         && DbCasterLevels(i, out uint nc1, out _, out uint nc2, out _) && nc1 == 6 && nc2 == 3,
              "an NPC uses BoxFlagCharacter, character LOD thresholds, and stages shadow LODs when lod.chars=1");
            SceneDb.PartObj[part.Index] = backpack;
            check.Expect(CullBoxFlags(i, 0.5f) == (float)CullPass.BoxFlagCharacter && RowLevel(i) == 1,
              "an NPC's rigid attachment inherits BoxFlagCharacter and never gets BoxFlagSmallProp");

            // SeamFlag.Character-only creature (without ObjFlag.Creature): still classified as character.
            SceneDb.ObjFlags[npc.Index] = ObjFlag.None;
            SceneDb.ObjSeamFlags[npc.Index] = (uint)SeamFlag.Character;
            SceneDb.PartObj[part.Index] = npc;
            check.Expect(CullBoxFlags(i, 0.5f) == (float)CullPass.BoxFlagCharacter && RowLevel(i) == 1,
              "a SeamFlag.Character-only object uses character LOD thresholds");
            SceneDb.ObjFlags[npc.Index] = ObjFlag.Creature;
            SceneDb.ObjSeamFlags[npc.Index] = 0;

            // Player and player's backpack with PlayerFull=true: flags 6, LOD0, shadow LODs suppressed.
            SceneDb.PartObj[part.Index] = player;
            float wantPlayer = (float)(CullPass.BoxFlagCharacter | CullPass.BoxFlagPlayer);
            check.Expect(CullBoxFlags(i, 0.5f) == wantPlayer && RowLevel(i) == 0
                         && !DbCasterLevels(i, out uint pc1, out _, out uint pc2, out _) && pc1 == 0 && pc2 == 0,
              "the player keeps full detail and skips coarse shadow LODs when lod.playerfull=1");
            SceneDb.PartObj[part.Index] = ppack;
            check.Expect(CullBoxFlags(i, 0.5f) == wantPlayer && RowLevel(i) == 0
                         && !DbCasterLevels(i, out uint ppc1, out _, out uint ppc2, out _) && ppc1 == 0 && ppc2 == 0,
              "the player's attached backpack inherits player flags and stays at full detail");

            // PlayerFull=false: player uses character thresholds and stages shadow LODs.
            Lod.PlayerFull.V = false;
            check.Expect(RowLevel(i) == 1 && DbCasterLevels(i, out uint pf1, out _, out uint pf2, out _) && pf1 == 6 && pf2 == 3,
              "lod.playerfull=0 lets the player's gear follow character LOD thresholds");

            // Chars=false: both NPC and player stay at full detail and skip shadow LODs.
            Lod.Chars.V = false;
            SceneDb.PartObj[part.Index] = npc;
            check.Expect(RowLevel(i) == 0 && !DbCasterLevels(i, out uint oc1, out _, out uint oc2, out _) && oc1 == 0 && oc2 == 0,
              "lod.chars=0 holds NPCs at full detail in both colour and shadow");
        }
        finally
        {
            SetPlayerRootForCheck(wasPlayerRoot);
            SceneDb.PartObj[part.Index] = wasPartObj;
            SceneDb.ObjFlags[npc.Index] = wasNpcF; SceneDb.ObjFlags[backpack.Index] = wasBpF;
            SceneDb.ObjFlags[player.Index] = wasPlF; SceneDb.ObjFlags[ppack.Index] = wasPpF;
            SceneDb.ObjSeamFlags[npc.Index] = wasNpcS; SceneDb.ObjSeamFlags[backpack.Index] = wasBpS;
            SceneDb.ObjSeamFlags[player.Index] = wasPlS; SceneDb.ObjSeamFlags[ppack.Index] = wasPpS;
            SceneDb.ObjAttachTo[backpack.Index] = wasBpAt; SceneDb.ObjAttachTo[ppack.Index] = wasPpAt;
            SceneDb.ObjRunRoot[npc.Index] = wasNpcRoot; SceneDb.ObjRunRoot[backpack.Index] = wasBpRoot;
            SceneDb.ObjRunRoot[player.Index] = wasPlRoot; SceneDb.ObjRunRoot[ppack.Index] = wasPpRoot;
            SceneDb.ObjSphere[npc.Index] = wasNpcSph; SceneDb.ObjSphere[backpack.Index] = wasBpSph;
            SceneDb.ObjSphere[player.Index] = wasPlSph; SceneDb.ObjSphere[ppack.Index] = wasPpSph;
            _oDbPart[i] = wasPart; _oDbRecipe[i] = wasRecipe; _dSph[i] = wasSph;
            _eyePos = wasEye; _lodScale = wasScale;
            Lod.Px1.V = px1; Lod.Px2.V = px2; Lod.Bias.V = bias;
            Lod.CharPx1.V = cpx1; Lod.CharPx2.V = cpx2;
            Lod.Chars.V = chars; Lod.PlayerFull.V = pfull;
            if (Lod.G.Master != null) Lod.G.Master.V = master;
            DrawRecipe.RangeForCheck(recipe, -1); DrawRecipe.ReleaseForCheck(recipe);
            SceneDb.Objects.Free(npc); SceneDb.Objects.Free(backpack);
            SceneDb.Objects.Free(player); SceneDb.Objects.Free(ppack);
            SceneDb.Parts.Free(part);
        }
    }
}
