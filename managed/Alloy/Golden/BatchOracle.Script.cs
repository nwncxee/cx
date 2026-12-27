using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>The rows of <see cref="BatchOracle"/>: <see cref="OrderOracle"/>'s scenes and its own on this oracle's host, staged by
    /// <paramref name="by"/>.</summary>
    internal static List<string> BatchRows(Checker check, ExtenderLog log, StringBuilder? said, AlloyRenderer.StagedBy by = AlloyRenderer.StagedBy.Main)
        => Script.BatchRows(check, log, said, by);

    /// <summary>See <see cref="Script.AuditTurns(Checker, ExtenderLog)"/>.</summary>
    internal static void AuditTurns(Checker check, ExtenderLog log) => Script.AuditTurns(check, log);

    private sealed partial class Script
    {
        internal static List<string> BatchRows(Checker check, ExtenderLog log, StringBuilder? said, AlloyRenderer.StagedBy by)
        {
            var s = new Script { _check = check, _log = log, _said = said, _by = by, _asTheGame = true, _batching = true };
            RunSeats(() => { s.PlayBatches(); s.PlayOrders(); });
            return s._rows;
        }

        /// <summary>A frame looks at a share of one of the two passes that are kept, and finds in time what is wrong with either. Oracle: a slot said to be kept that nobody has.</summary>
        internal static void AuditTurns(Checker check, ExtenderLog log)
        {
            var s = new Script { _check = check, _log = log, _asTheGame = true, _batching = true };
            using var records = new LightmapBake.RecordsForCheck();
            RunSeats(() => s.Draws("the audit's turns", s.AuditTurns));
        }

        private void AuditTurns()
        {
            const int Walk = 256;
            ModelDef m = Looks("orc_looks");
            Sees(World, World with { Name = "again" });
            AlloyRenderer.OrderForCheck.AuditAsTheGame();
            // the first of them waits for its textures and is in no pass yet when both are taken down; those behind it have theirs
            for (int k = 0; k < 3; k++) { Thing(m, new Vector3(20 + 5 * k, 10, 0), Still); Play(4); }
            for (int k = 0; k < 2; k++)
            {
                _check.Expect(BatchTable.HeldBy(k) is { Valid: true, Watched: > 0 }, $"nobody is kept in pass {k}");
                BatchTable.Mask(k)[^1] ^= 1UL << 63;
            }
            // through both passes, and once more, for the first walk had begun
            Play(4 * Walk);
            _check.Expect(BatchTable.Audited() == " kept seats nobody watches 2", $"a seat too many in each of two kept passes, and the audit found{BatchTable.Audited()}");
            // both are put right and walked through again, so that the suites behind this one do not hear of it
            for (int k = 0; k < 2; k++) BatchTable.Mask(k)[^1] ^= 1UL << 63;
            Play(4 * Walk);
            _check.Expect(BatchTable.Audited() == "", $"both passes are as they were, and the audit found{BatchTable.Audited()}");
            void Play(int n) { for (; n > 0; n--) { FoldOnly(); _draws!.Pass(); FrameGoes(); } }
        }

        private void PlayBatches()
        {
            Draws("levels of a mesh", MeshLevels);
            Draws("a crown of leaves", LeafCrowns);
            Draws("charts", Charts);
            Draws("stand-ins", StandIns);
            Draws("what a kept pass is of", KeptKeys);
            Draws("movers of each kind", MoverKinds);
            Draws("each its own batch", OneEach);
        }

        /// <summary>A sheet of <paramref name="n"/> by <paramref name="n"/> quads that share their corners, bent a little.</summary>
        private static MeshDef Sheet(string texture, int n, float z = 0f, float size = 4f)
        {
            int side = n + 1;
            var m = new MeshDef
            {
                Positions = [.. Enumerable.Range(0, side * side).Select(k => new Vector3(k % side * size / n, k / side * size / n, z + (k % side * (k / side) % 3) * 0.01f))],
                Normals = [.. Enumerable.Repeat(Vector3.UnitZ, side * side)],
                Indices = [.. Enumerable.Range(0, n * n).SelectMany(k => { uint a = (uint)(k / n * side + k % n), b = a + (uint)side; return (uint[])[a, a + 1, b + 1, a, b + 1, b]; })],
                BMin = new Vector3(0, 0, z), BMax = new Vector3(size, size, z + 0.02f), Textures = [texture, "", "", ""],
            };
            m.Uv[0] = [.. Enumerable.Range(0, side * side).Select(k => new Vector2(k % side / (float)n, k / side / (float)n))];
            return m;
        }

        /// <summary>Cards that share nothing, which have no edge to collapse: their levels leave cards out.</summary>
        private static MeshDef Crown(string texture, int cards, float z = 2f)
        {
            Vector3 At(int k) => new(k % 7 * 0.6f, k / 7 * 0.6f, z + k % 3 * 0.4f);
            var m = new MeshDef
            {
                Positions = [.. Enumerable.Range(0, cards).SelectMany(k => (Vector3[])[At(k), At(k) + new Vector3(0.4f, 0, 0), At(k) + new Vector3(0.4f, 0, 0.4f), At(k) + new Vector3(0, 0, 0.4f)])],
                Normals = [.. Enumerable.Repeat(Vector3.UnitZ, cards * 4)],
                Indices = [.. Enumerable.Range(0, cards).SelectMany(k => { uint a = (uint)k * 4; return (uint[])[a, a + 1, a + 2, a, a + 2, a + 3]; })],
                BMin = new Vector3(0, 0, z), BMax = new Vector3(4.6f, cards / 7 * 0.6f + 0.4f, z + 1.2f), Textures = [texture, "", "", ""],
            };
            m.Uv[0] = [.. Enumerable.Range(0, cards).SelectMany(static _ => (Vector2[])[new(0, 0), new(1, 0), new(1, 1), new(0, 1)])];
            return m;
        }

        private static void CutAll() { while (MeshArena.CutLodForCheck(0)) { } }

        /// <summary>Seen from near and from far, culled on the card, which picks the level, and here, where the batch has it.</summary>
        private void NearAndFar(string what)
        {
            AlloyRenderer.OrderForCheck.View world = World;
            foreach (int cull in (int[])[2, 1, 0])
            {
                Renderer.Cull.SetTransient(cull);
                foreach (float far in (float[])[8f, 30f, 90f, 180f]) { Sees(world with { Eye = new Vector3(30, 10 - far, 8), At = new Vector3(30, 10, 0), Far = 400f }); Folds($"{what}, {far} off{(cull == 0 ? ", culled here" : cull == 1 ? ", by the frustum" : "")}", 3); }
            }
            Renderer.Cull.SetTransient(2); Sees(world);
        }

        private void MeshLevels()
        {
            AlloyRenderer.StageForCheck.LodScale = 600f;
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_dense", Sheet("orc_o", 10), Sheet("orc_c", 8, 1f), Sheet("orc_b", 8, 2f), Quad("orc_o", 3f));
            DbId[] all = [Thing(m, new Vector3(22, 10, 0), TileOf), Thing(m, new Vector3(27, 10, 0), Still), Thing(m, new Vector3(32, 10, 0), ObjFlag.Creature), Thing(m, new Vector3(37, 10, 0))];
            Folds("four of many triangles, their levels not cut yet", 4);
            CutAll(); Folds("their levels come", 4);
            NearAndFar("four");
            SceneDb.ObjSeamLodModel1[all[1].Index] = m; SceneDb.Touch(all[1], Dirty.Xform); NearAndFar("one with levels of its own"); SceneDb.ObjSeamLodModel1[all[1].Index] = null; SceneDb.Touch(all[1], Dirty.Xform);
            AlloyRenderer.SetPlayerRootForCheck(all[2].Index); SceneDb.Touch(all[2], Dirty.Xform); NearAndFar("one is the player"); AlloyRenderer.ResetPlayerRoot();
            AlloyRenderer.StageForCheck.LodScale = 0f; Folds("no lens", 3); AlloyRenderer.StageForCheck.LodScale = 600f;
            MeshDef road = Quad("orc_b", 0.01f); road.RenderHint = "decal"; road.TransparencyHint = 1;
            Thing(Model("orc_road", Sheet("orc_o", 9), road, Sheet("orc_b", 7, 3f)), new Vector3(28, 16, 0), TileOf); CutAll(); Folds("one more, and its ground under a sheet", 4);
        }

        private void LeafCrowns()
        {
            AlloyRenderer.StageForCheck.LodScale = 600f;
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            MeshDef glows = Crown("orc_b", 60); glows.RenderHint = "additive";
            ModelDef m = Model("orc_tree", Sheet("orc_o", 6), Crown("orc_b", 80), Crown("orc_c", 80, 4f), glows);
            DbId[] all = [Thing(m, new Vector3(22, 10, 0), TileOf), Thing(m, new Vector3(27, 10, 0), Still), Thing(m, new Vector3(32, 10, 0), ObjFlag.Creature), Thing(m, new Vector3(37, 10, 0))];
            CutAll(); Folds("four trees", 4);
            NearAndFar("trees");
            Lod.Leaves.SetTransient(false); NearAndFar("no cards left out"); Lod.Leaves.SetTransient(true);
            Renderer.Oit.SetTransient(0); NearAndFar("by distance"); Renderer.Oit.SetTransient(1);
            Renderer.Light.V = false; foreach (DbId id in all) SceneDb.Touch(id, Dirty.Material); Folds("without lights", 3); Renderer.Light.V = true; foreach (DbId id in all) SceneDb.Touch(id, Dirty.Material);
            SceneDb.ObjSeamLodModel1[all[1].Index] = m; SceneDb.Touch(all[1], Dirty.Xform); NearAndFar("one with levels of its own"); SceneDb.ObjSeamLodModel1[all[1].Index] = null; SceneDb.Touch(all[1], Dirty.Xform);
            MeshDef road = Quad("orc_b", 0.01f); road.RenderHint = "decal"; road.TransparencyHint = 1;
            Thing(Model("orc_grove", Sheet("orc_o", 9), road, Crown("orc_b", 70, 3f)), new Vector3(28, 16, 0), TileOf); CutAll(); NearAndFar("a crown over a road");
        }

        private void Charts()
        {
            using var hand = new MeshChart.ByHandForCheck();
            using var bake = new LightmapBake.ArmedForCheck();
            AlloyRenderer.StageForCheck.LodScale = 600f;
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            ModelDef[] kinds = [.. Enumerable.Range(0, 12).Select(k => Model($"orc_ch{k}", Sheet("orc_o", 5 + k, k), Quad("orc_c", 20f + k), Quad("orc_b", 40f + k)))];
            DbId[] all = [.. kinds.Select((m, k) => Thing(m, new Vector3(k * 5, 10, 0), k % 3 == 0 ? ObjFlag.None : k % 3 == 1 ? Still : TileOf))];
            CutAll(); Folds("a dozen, eight of them stand", 3);
            MeshChart.ByHandForCheck.Land(most: 9); Folds("some are charted", 3);
            MeshChart.ByHandForCheck.Land(MeshChart.Refusal.Size, 5); Folds("some are refused", 3);
            for (int k = 0; k < 8; k++) { MeshChart.ByHandForCheck.Land(most: 2); Fold($"and so on, {k}"); }
            Folds("all have an answer", 4);
            LightmapBake.ArmedForCheck.Enrolled(); Folds("one more enrolled somewhere", 3);
            LightmapBake.RecordForCheck(SlotOf(PartOf(all[1]))); LightmapBake.ArmedForCheck.Enrolled(); Folds("one is baked", 3);
            NearAndFar("charted");
            foreach (DbId id in all) Place(id, SceneDb.ObjPos[id.Index] + new Vector3(0, 1, 0)); Folds("all move", 4);
            LightmapBake.ArmedForCheck.NoLights = true; Folds("the area has no lights", 3); LightmapBake.ArmedForCheck.NoLights = false; Folds("or it may", 3);
            Lightmap.G.Master!.SetTransient(false); Folds("no charts are asked for", 3); Lightmap.G.Master!.SetTransient(true); Folds("and are again", 4);
            Gone(all[1]); DrawRecipe.Forget(kinds[1]); Folds("a mesh goes with its chart kept", 3);
            ModelDef on = Model("orc_ch_on", Sheet("orc_o", 9, 3f)); all[1] = Thing(on, new Vector3(5, 10, 0), Still); CutAll(); Folds("another mesh on its range's seat", 3);
            MeshChart.ByHandForCheck.Land(); Folds("which has its own chart", 4);
            LightmapBake.Vacate(SlotOf(PartOf(all[1]))); MeshChart.Revoke(); Folds("every chart is let go", 4);
            MeshChart.ByHandForCheck.Land(); Folds("and comes anew", 5);
            for (int k = 0; k < 24; k++) Thing(Model($"orc_many{k}", Sheet("orc_o", 5, 60f + k)), new Vector3(k * 2, 14, 0), Still);
            Folds("two dozen meshes at once", 5);
            Thing(Model("orc_cards", Crown("orc_o", 70, 5f)), new Vector3(30, 14, 0), Still); CutAll(); Folds("cards nothing blends", 3);
            for (int k = 0; k < 6; k++) { MeshChart.ByHandForCheck.Land(); Folds($"they are charted too, {k}", 2); }
            NearAndFar("cards and all");
        }

        private void StandIns()
        {
            AlloyRenderer.StageForCheck.LodScale = 600f;
            Picture("orc_o"); Picture("orc_two"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            ModelDef a = Model("orc_floor", Sheet("orc_o", 8, 0f, 10f), Quad("orc_c", 1f), Quad("orc_b", 2f)), b = Model("orc_floor2", Sheet("orc_two", 8, 0f, 10f));
            DbId[] all = [.. Enumerable.Range(0, 32).Select(k => Thing(k % 3 == 0 ? b : a, new Vector3(k % 8 * 10, k / 8 * 10, 0), TileOf))];
            DbId walker = Thing(Model("orc_walks", Quad("orc_o", 1f)), new Vector3(20, 5, 0), ObjFlag.Creature);
            CutAll(); Folds("two blocks of tiles", 4);
            Say(TileHlod.BuildImmediateForCheck(_world) ? "each has its stand-ins" : "nothing stands in"); Folds("their stand-ins", 4);
            NearAndFar("blocks");
            Place(walker, new Vector3(25, 5, 0)); Folds("somebody walks", 3);
            foreach (int p in PartsOf(all[5])) AlloyRenderer.OrderForCheck.Dissolve(p, 0.5f); Folds("a roof opens in one", 3);
            foreach (int p in PartsOf(all[5])) AlloyRenderer.OrderForCheck.Dissolve(p, 1f);
            Gone(all[9]); Folds("a tile goes", 3);
            TileHlod.Revoke(); Folds("the stand-ins go", 4);
            Say(TileHlod.BuildImmediateForCheck(_world) ? "each has its stand-ins" : "nothing stands in"); Folds("and come again", 3); TileHlod.Revoke();
        }

        private void KeptKeys()
        {
            AlloyRenderer.StageForCheck.LodScale = 600f;
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_m", Sheet("orc_o", 6), Quad("orc_c", 1f), Quad("orc_b", 2f));
            DbId[] all = [.. Enumerable.Range(0, 6).Select(k => Thing(m, new Vector3(10 + k * 8, 10, 0), k % 2 == 0 ? TileOf : Still))];
            DbId walks = Thing(m, new Vector3(20, 14, 0), ObjFlag.Creature), rides = Thing(m, new Vector3(20, 16, 0), Still);
            SceneDb.ObjRunRoot[rides.Index] = walks;
            CutAll();
            foreach (int cull in (int[])[2, 0])
            {
                string how = cull == 0 ? ", in view" : "";
                Renderer.Cull.SetTransient(cull); Folds($"six that stand and one that walks{how}", 5);
                foreach ((string what, Action on, Action off) in AlloyRenderer.OrderForCheck.Keys(600f))
                {
                    on(); Folds(what + how, 3);
                    off(); Folds($"{what}{how}, no more", 3);
                }
                AlloyRenderer.OrderForCheck.View world = World;
                Sees(world with { Unlit = true }); Folds($"no lights{how}", 3); Sees(world); Folds($"lights{how}", 3);
                foreach (float by in (float[])[5e-5f, 1e-3f, 0.1f]) { Sees(world with { Eye = world.Eye + new Vector3(by, 0, 0) }); Folds($"the eye moves by {by}{how}", 3); Sees(world with { At = world.At + new Vector3(by * 10, 0, 0) }); Folds($"it turns by {by * 10}{how}", 3); }
                Sees(world); Folds($"back{how}", 4);
                AlloyRenderer.SetPlayerRootForCheck(walks.Index); Folds($"one is the player{how}", 3); AlloyRenderer.ResetPlayerRoot(); Folds($"nobody is{how}", 3);
                FluidWater.WetForCheck(walks.Index, 0x1110u); Folds($"who one rides is wet{how}", 3); FluidWater.WetForCheck(walks.Index, 0u); Folds($"and dry{how}", 3);
                FluidWater.BobForCheck(walks.Index, 0.5f, null); Folds($"and bobs{how}", 3); FluidWater.BobForCheck(walks.Index, 0f, null); Folds($"and lies still{how}", 3);
                SceneDb.ObjUnseen[walks.Index] = new Unseen.Dim(0.5f, true); Folds($"and is hardly seen{how}", 3); SceneDb.ObjUnseen[walks.Index] = default; Folds($"and is seen{how}", 130);
            }
            Renderer.Cull.SetTransient(2);
        }

        private void MoverKinds()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended); Picture("orc_g");
            Pair("orc_one", "one");
            MeshDef own = Quad("orc_o", 1f), ownHoles = Quad("orc_c", 2f), ownGlass = Quad("orc_b", 3f), glows = Quad("orc_g", 4f), sets = Quad("orc_o", 5f);
            own.MaterialName = ownHoles.MaterialName = ownGlass.MaterialName = "orc_one"; glows.RenderHint = "additive"; sets.Uv[1] = sets.Uv[0];
            ModelDef m = Model("orc_kinds", Quad("orc_o"), own, Quad("orc_c", 1.5f), ownHoles, Quad("orc_b", 2.5f), ownGlass, glows, sets), skin = Skinned("orc_skin"), swings = Model("orc_swings", Quad("orc_o"), Quad("orc_c", 1f));
            swings.Nodes[1].Kind = swings.Nodes[2].Kind = NodeKind.Dangly;
            DbId x = Thing(m, new Vector3(20, 10, 0), ObjFlag.Creature), y = Thing(skin, new Vector3(25, 10, 0), ObjFlag.Creature), z = Thing(swings, new Vector3(30, 10, 0), ObjFlag.Creature), still = Thing(m, new Vector3(35, 10, 0), Still);
            Folds("three and one that stands", 3);
            int bones = AlloyRenderer.DbAllocBone();
            Pose(bones * AlloyRenderer.BoneCount, 1f, 64); Stands(PartOf(y), bones * AlloyRenderer.BoneCount);
            void Move(string what, int k) { foreach (DbId id in (DbId[])[x, y, z]) Place(id, SceneDb.ObjPos[id.Index] + new Vector3(0, 0.5f, 0)); Pose(bones * AlloyRenderer.BoneCount, 1f + k, 64); Fold($"{what}, {k}"); }
            foreach (bool depth in (bool[])[true, false])
                foreach (int cull in (int[])[2, 0])
                {
                    Renderer.BlendDepth.V = depth; Renderer.Cull.SetTransient(cull);
                    for (int k = 0; k < 3; k++) Move($"they move{(depth ? "" : ", what blends lays no depth")}{(cull == 0 ? ", culled here" : "")}", k);
                    Folds($"they stand{(depth ? "" : ", what blends lays no depth")}{(cull == 0 ? ", culled here" : "")}", 3);
                }
            Renderer.BlendDepth.V = true; Renderer.Cull.SetTransient(2);
            Pose(bones * AlloyRenderer.BoneCount, 9f, 64); Folds("only the pose moves", 3);
            foreach (int p in PartsOf(z)) AlloyRenderer.NoteDanglyPrev(p, [new Vector3(1, 2, 3), new Vector3(4, 5, 6)]); Folds("cloth swings", 3);
            Place(still, new Vector3(35, 11, 0)); Folds("the one that stands is moved", 3);
            Place(x, new Vector3(20, 12, 0)); Folds("before its pair is known to cut", 1);
            int one = ContentPrograms.Register(MtrDef.Parse("customshadervs vs_one\ncustomshaderfs fs_one\n"u8.ToArray(), "orc_one"));
            ContentPrograms.SelfCheckSettle(one, vsStock: true, cuts: true, setsAlpha: false);
            for (int k = 0; k < 3; k++) Move("they move, and a pair cuts its own holes", k);
            Folds("and stand", 2);
            Gone(y); AlloyRenderer.DbFreeBone(bones); Folds("the posed one goes", 2);
        }

        /// <summary>As many batches as there are draws, more than any area has.</summary>
        private void OneEach()
        {
            Picture("orc_o"); Picture("orc_two");
            MeshDef one = Quad("orc_o"), two = Quad("orc_two"); one.RenderHint = two.RenderHint = "additive";
            ModelDef m = Model("orc_ones", one, two);
            Renderer.Oit.SetTransient(0);
            DbId[] all = [.. Enumerable.Range(0, 1500).Select(k => Thing(m, new Vector3(k % 50, 5 + k / 50, 0), k % 4 == 0 ? Still : ObjFlag.None))];
            Folds("fifteen hundred, two pictures in turn", 3);
            for (int k = 0; k < all.Length; k += 2) SceneDb.PartFade[PartOf(all[k])] = 0.5f;
            foreach (DbId id in all) SceneDb.Parts.Mark(PartOf(id), Dirty.Material);
            Folds("half of them half there", 3);
            foreach (DbId id in all) Gone(id);
            Folds("nobody", 2); Renderer.Oit.SetTransient(1);
        }
    }
}
