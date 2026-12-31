using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>The rows of <see cref="CasterOracle"/>: its scenes on this oracle's host, staged by <paramref name="by"/>; the seats a pass touched
    /// are told in their own order when <paramref name="inOrder"/>.</summary>
    internal static List<string> CasterRows(Checker check, ExtenderLog log, StringBuilder? said, AlloyRenderer.StagedBy by = AlloyRenderer.StagedBy.Main, bool inOrder = false)
        => Script.CasterRows(check, log, said, by, inOrder);

    /// <summary>The scene of <see cref="CasterOracle.GrowthSelfCheck"/>, which has no rows in the table.</summary>
    internal static void CasterGrowth(Checker check, ExtenderLog log) => Script.CasterGrowth(check, log);

    private sealed partial class Script
    {
        private CasterPass.ForCheck? _bakes;
        private bool _inOrder;
        private List<CasterPass.ForCheck.Lamp> Lamps => _bakes!.Lamps;

        internal static List<string> CasterRows(Checker check, ExtenderLog log, StringBuilder? said, AlloyRenderer.StagedBy by, bool inOrder)
        {
            var s = new Script { _inOrder = inOrder, _check = check, _log = log, _said = said, _by = by, _asTheGame = true, _batching = true };
            RunSeats(s.PlayCasters);
            return s._rows;
        }

        internal static void CasterGrowth(Checker check, ExtenderLog log)
        {
            // what is said is said whole, not by a digest
            var s = new Script { _check = check, _log = log, _said = new StringBuilder(), _by = AlloyRenderer.StagedBy.Main, _asTheGame = true, _batching = true };
            RunSeats(() => s.Casts("a map that grows", s.CastGrowth));
        }

        private void PlayCasters()
        {
            Casts("casters of each kind", CastKinds);
            Casts("who comes and goes", CastComings);
            Casts("levels, textures and recipes", CastChanges);
            Casts("a mask lands", CastMasks);
            Casts("poses and cloth", CastPoses);
            Casts("faded, dissolved and unseen", CastFades);
            Casts("lamps", CastLamps);
            Casts("a lamp that roams", CastRoams);
            Casts("more lamps than cubes", CastManyLamps);
            Casts("movers in many lamps", CastMoversInLamps);
            Casts("the sun turns", CastSun);
            Casts("the camera", CastCamera);
            Casts("content pairs", CastPairs);
            Casts("leaves and glass", CastLeaves);
            Casts("cover and sky", CastCover);
            Casts("grass", CastGrass);
            Casts("stand-ins", CastStandIns);
            Casts("not finite", CastNotFinite);
            Casts("handed on", CastHandedOn);
            Casts("a device lost", CastDeviceLost);
            Casts("refused", CastRefused);
            Casts("an area ends", CastAreaEnds);
            Casts("passes of a frame", CastPasses);
            Casts("switches", CastSwitches);
            Casts("sizes", CastSizes);
            Casts("more cubes than there were", CastMoreCubes);
            Casts("many", CastMany);
            Casts("more movers than a list of its own holds", CastCrowd);
            Casts("a long session", CastLong);
            Casts("between two bakes", CastBetween);
            Casts("glass that says so", CastGlass);
            Casts("close to a lamp", CastClose);
            Casts("another shadow where one stood", CastOtherwise);
        }

        private void Casts(string name, Action play, int? verts = null)
        {
            try
            {
                Draws(name, () =>
                {
                    _stage!.Baking = true;
                    _bakes = new CasterPass.ForCheck(_said != null, (ok, what) => { if (!ok) _check.Expect(false, $"{_by}: {name}, after `{_rows.LastOrDefault()?.Split('\t')[1]}`: {what}"); }) { InOrder = _inOrder };
                    _stage.AtEnd(_bakes.Dispose);
                    _draws!.BehindOrder = _bakes.Bake;
                    play();
                }, verts);
            }
            finally { _bakes = null; }
        }

        private void CastRows(string key)
        {
            foreach ((string kind, string what) in _bakes!.Rows(_said, key)) _rows.Add($"{kind}\t{key}\t{what}");
        }

        private void Lamp(int id, Vector3 at, float reach = 12f, bool carried = false)
        {
            int k = Lamps.FindIndex(l => l.Id == id);
            var l = new CasterPass.ForCheck.Lamp(id, at, reach, carried);
            if (k < 0) Lamps.Add(l); else Lamps[k] = l;
        }
        private void LampGoes(int id) => Lamps.RemoveAll(l => l.Id == id);

        /// <summary>Many frames in which little happens, as one row.</summary>
        private void Stays(string name, int frames) => AsOne(name, () => Folds(name, frames));

        private static void Moves(DbId id, Vector3 by) => Place(id, SceneDb.ObjPos[id.Index] + by);

        // ---- the scenes: the list ----

        private void CastKinds()
        {
            ModelDef m = Looks("orc_looks");
            DbId[] all = [Thing(m, new Vector3(20, 10, 0)), Thing(m, new Vector3(25, 10, 0), Still), Thing(m, new Vector3(30, 10, 0), TileOf), Thing(m, new Vector3(35, 10, 0), ObjFlag.Static | ObjFlag.Sky),
                          Thing(m, new Vector3(40, 10, 0), ObjFlag.Creature), Thing(m, new Vector3(45, 10, 0), ObjFlag.NoShadow), Thing(m, new Vector3(30, 12, 0), Still, _panel)];
            Lamp(1, new Vector3(28, 12, 4)); Lamp(2, new Vector3(42, 12, 4));
            Folds("meshes of every look on six kinds of object, one in a panel", 6);
            Stays("they stand", 32);
            Moves(all[0], new Vector3(1, 0, 0)); Folds("one moves", 3);
            foreach (DbId id in all) Moves(id, new Vector3(0, 1, 0));
            Folds("all move", 4);
            Stays("and stand again", 40);
            for (int k = 0; k < all.Length; k++) { Gone(all[k]); Folds($"number {k} goes", 2); }
        }

        private void CastComings()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout);
            ModelDef m = Model("orc_m", Quad("orc_o"), Quad("orc_c", 1f)), other = Model("orc_n", Quad("orc_o", 2f, 3f));
            Lamp(1, new Vector3(25, 12, 4));
            Folds("nobody", 2);
            DbId a = Thing(m, new Vector3(20, 10, 0), Still); Folds("the first", 4);
            DbId b = Thing(m, new Vector3(25, 10, 0), Still); Folds("a second", 4);
            DbId c = Thing(m, new Vector3(30, 10, 0), ObjFlag.Creature); Folds("somebody", 4);
            DbId d = Thing(other, new Vector3(32, 10, 0)); Folds("another mesh", 4);
            Stays("all stand", 34);
            foreach (float by in (float[])[1e-5f, 1e-3f, 0.02f, 0.5f, 20f]) { Moves(c, new Vector3(by, 0, 0)); Folds($"a step of {by}", 3); }
            for (int k = 0; k < 12; k++) { Moves(c, new Vector3(-0.3f, 0, 0)); Fold($"it walks, {k}"); }
            Folds("it stands", 9); Stays("and is held no more", 30);
            Gone(b); Folds("the second goes", 3);
            Gone(c); DbId e = Thing(other, new Vector3(30, 10, 0), ObjFlag.Creature); Folds("one goes and one comes", 4);
            SceneDb.ObjVisible[a.Index] = false; SceneDb.Touch(a, Dirty.Visible); Folds("one is hidden", 3);
            SceneDb.ObjVisible[a.Index] = true; SceneDb.Touch(a, Dirty.Visible); Folds("and shown", 3);
            SceneDb.ObjVisible[a.Index] = false; SceneDb.Touch(a, Dirty.Visible); FoldOnly(); SceneDb.ObjVisible[a.Index] = true; SceneDb.Touch(a, Dirty.Visible); Folds("hidden and shown between two frames", 3);
            foreach (DbId id in (DbId[])[a, d, e]) Gone(id); Folds("nobody any more", 3);
            for (int k = 0; k < 6; k++) { DbId id = Thing(k % 2 == 0 ? m : other, new Vector3(20 + k, 10, 0), k % 3 == 0 ? Still : ObjFlag.None); Fold($"one a frame, {k}"); if (k % 2 == 1) Gone(id); }
            Folds("three stay", 4);
        }

        private void CastChanges()
        {
            AlloyRenderer.StageForCheck.LodScale = 600f;
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended); Picture("orc_slow", TexCoverage.Cutout); _on.Tex.Files["orc_slow"].Busy = 3;
            ModelDef m = Model("orc_dense", Sheet("orc_o", 10), Sheet("orc_c", 8, 1f), Crown("orc_c", 80, 2f)), n = Model("orc_plain", Quad("orc_slow", 1f), Quad("orc_none", 2f), Quad("", 3f));
            DbId x = Thing(m, new Vector3(20, 10, 0), Still), y = Thing(m, new Vector3(28, 10, 0), ObjFlag.Creature), z = Thing(n, new Vector3(34, 10, 0), Still);
            Lamp(1, new Vector3(25, 12, 4), 20f);
            Folds("before their levels are cut", 3); CutAll(); Folds("their levels come", 4);
            foreach (float far in (float[])[15f, 60f, 160f]) { Looks(new Vector3(28, 10 - far, 8), new Vector3(28, 10, 0)); Folds($"seen from {far} off", 3); }
            Looks(new Vector3(28, -5, 8), new Vector3(28, 10, 0)); Folds("and from near again", 3);
            SceneDb.ObjSeamLodModel1[x.Index] = n; SceneDb.Touch(x, Dirty.Xform); Folds("one has levels of its own", 3); SceneDb.ObjSeamLodModel1[x.Index] = null; SceneDb.Touch(x, Dirty.Xform);
            Waits("a picture comes late", 5);
            _on.Tex.Files["orc_none"] = new TexRegistry.OracleFile { Cov = TexCoverage.Cutout }; TexRegistry.QueueReset("orc_none"); Folds("a file for the name that had none", 4);
            _on.Tex.Put("orc_o", new TexRegistry.OracleFile { Cov = TexCoverage.Cutout }); TexRegistry.QueueReset("orc_o"); Folds("a picture gets holes", 4);
            _on.Tex.Put("orc_c", new TexRegistry.OracleFile { Cov = TexCoverage.Opaque }); TexRegistry.QueueReset("orc_c"); Folds("and another loses its", 4);
            ObjectTex.Replace(y, "orc_o", "orc_b"); Folds("one wears another", 3);
            ObjectTex.Restore(y); Folds("and its own", 3);
            Wear(PartOf(x), "orc_mat"); Folds("a material nobody has", 3);
            Mtr("orc_cut", "texture0 orc_slow\ntransparency 1\n"); Wear(PartOf(x), "orc_cut"); Folds("another recipe", 4);
            AlloyRenderer.NoteOwnedNameRetired(AlloyRenderer.DiffuseForCheck(SlotOf(PartOf(y)))); Folds("a name is retired under a record", 3);
            Picture("orc_d", TexCoverage.Cutout); ObjectTex.Replace(x, "orc_c", "orc_d"); Folds("one that stands wears another", 4);
            ObjectTex.Restore(x); Folds("and its own too", 4);
            Gone(z); DrawRecipe.Forget(n); Folds("a mesh goes", 3);
        }

        /// <summary>A picture's holes are known only now, or are others: what stands is staged by them anew, each caster by itself or all.</summary>
        private void CastMasks()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended); Picture("orc_g", TexCoverage.Blended);
            ModelDef m = Model("orc_m", Quad("orc_o"), Quad("orc_b", 1f), Quad("orc_c", 2f)), g = Model("orc_glass", Quad("orc_g", 1f), Quad("orc_g", 2f, 2f));
            DbId[] all = [Thing(m, new Vector3(20, 10, 0), Still), Thing(g, new Vector3(25, 10, 0), Still), Thing(m, new Vector3(30, 10, 0), ObjFlag.Creature), Thing(g, new Vector3(35, 10, 0))];
            Lamp(1, new Vector3(28, 12, 4)); Folds("four, half of it glass", 5); Stays("they stand", 40);
            void Lands(int k, int part) => CasterPass.NotifyStreamMask(AlloyRenderer.DbCasterTexId(SlotOf(PartOf(all[k], part))));
            foreach ((string how, int dither, int mask) in ((string, int, int)[])[("casts nothing", 0, 2), ("casts again", 1, 2), ("is cut out nowhere", 1, 0), ("and everywhere", 1, 1), ("and what is cut casts nothing", 1, -1), ("as before", 1, 2)])
            {
                Shadows.MaskDither.SetTransient(dither); Shadows.Mask.SetTransient(mask);
                Lands(1, 1); Folds($"one picture lands: glass {how}", 3); Lands(0, 2); Lands(0, 3); Folds($"two more: glass {how}", 3); Moves(all[2], new Vector3(1, 0, 0)); Folds($"somebody walks: glass {how}", 2);
            }
            Lands(1, 1); Folds("it lands once more, as it was", 3);
            DbId[] many = [.. Enumerable.Range(0, 70).Select(k => Thing(g, new Vector3(k % 20 * 2, 20 + k / 20, 0), Still))]; Folds("seventy more", 4); Stays("those stand too", 34);
            foreach (int dither in (int[])[0, 1]) { Shadows.MaskDither.SetTransient(dither); Lands(1, 1); Folds($"more at once than are staged one by one, {dither}", 3); }
            foreach (DbId id in many.Take(50)) Gone(id); Folds("fifty go", 3); Shadows.MaskDither.SetTransient(0); Lands(1, 1); Thing(m, new Vector3(22, 14, 0), Still); Folds("it lands while one comes", 3); Shadows.MaskDither.SetTransient(1); CasterPass.ListChanged();
        }

        private void CastPoses()
        {
            ModelDef skin = Skinned("orc_skin"), swings = Model("orc_swings", Quad("orc_o"), Quad("orc_b", 1f));
            swings.Nodes[1].Kind = swings.Nodes[2].Kind = NodeKind.Dangly;
            DbId x = Thing(skin, new Vector3(25, 10, 0), ObjFlag.Creature), y = Thing(swings, new Vector3(30, 10, 0), ObjFlag.Creature), z = Thing(swings, new Vector3(33, 10, 0), Still);
            Lamp(1, new Vector3(27, 12, 4));
            Folds("a body nobody posed and two banners", 4);
            int bones = AlloyRenderer.DbAllocBone(), cell = bones * AlloyRenderer.BoneCount;
            Pose(cell, 1f, 64); foreach (int p in PartsOf(x).Skip(1)) Stands(p, cell); Folds("it is posed", 4);
            for (int k = 0; k < 5; k++) { Pose(cell, 1f + 0.2f * k, 64); SceneDb.Parts.Mark(PartOf(x), Dirty.Anim); Fold($"it breathes, {k}"); }
            Stays("it holds its breath", 34);
            foreach (float by in (float[])[1e-4f, 0.02f, 0.5f, float.PositiveInfinity])
            {
                foreach (int p in PartsOf(y)) AlloyRenderer.NoteDanglyMoved(p, by, 0.01f);
                Folds($"cloth moves by {by}", 4);
            }
            for (int k = 0; k < 8; k++) { foreach (int p in PartsOf(z)) AlloyRenderer.NoteDanglyMoved(p, 0.004f, 0.01f); Fold($"it leans slowly, {k}"); }
            Stays("no wind", 36);
            Moves(x, new Vector3(3, 0, 0)); Pose(cell, 4f, 64); Folds("the body walks", 3);
            Gone(x); AlloyRenderer.DbFreeBone(bones); Folds("and goes", 3);
        }

        private void CastFades()
        {
            ModelDef m = Looks("orc_looks"), blade = Model("orc_blade", Quad("orc_o", 3f));
            DbId walks = Thing(m, new Vector3(25, 10, 0), ObjFlag.Creature), sword = Thing(blade, new Vector3(25, 10, 0)), roof = Thing(m, new Vector3(30, 10, 3), TileOf), box = Thing(m, new Vector3(35, 10, 0), Still);
            SceneDb.ObjRunRoot[sword.Index] = walks;
            Lamp(1, new Vector3(28, 12, 2));
            Folds("somebody, a roof and a box", 6);
            foreach (float a in (float[])[0.9f, 0.5f, 0.1f, 0f, 0.6f, 1f]) { foreach (int p in PartsOf(roof)) AlloyRenderer.OrderForCheck.Dissolve(p, a); Folds($"the roof is there to {a}", 3); }
            foreach (float a in (float[])[0.5f, 0f, 1f])
            {
                foreach (DbId id in (DbId[])[walks, box]) { foreach (int p in PartsOf(id)) { SceneDb.PartAlpha[p] = a; SceneDb.Parts.Mark(p, Dirty.Material); } }
                Folds($"the game fades two to {a}", 4);
            }
            foreach (float a in (float[])[0.6f, 1f]) { foreach (int p in PartsOf(box)) { SceneDb.PartFade[p] = a; SceneDb.Parts.Mark(p, Dirty.Material); } Folds($"a tile fades to {a}", 4); }
            foreach ((float amount, bool heading) in ((float, bool)[])[(0.5f, true), (1f, true), (1f, false), (0.3f, false)])
            {
                SceneDb.ObjUnseen[walks.Index] = new Unseen.Dim(amount, heading); foreach (DbId id in (DbId[])[walks, sword]) SceneDb.Touch(id, Dirty.Material);
                Folds($"unseen by {amount}{(heading ? "" : ", and not for long")}", 4);
            }
            SceneDb.ObjUnseen[walks.Index] = default; foreach (DbId id in (DbId[])[walks, sword]) SceneDb.Touch(id, Dirty.Material); Folds("and seen", 4);
        }

        // ---- the scenes: lights ----

        /// <summary>A floor of tiles, boxes on it and somebody among them.</summary>
        private DbId Hall(int tiles = 4)
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout);
            ModelDef floor = Model("orc_room", Quad("orc_o", 0f, 10f)), box = Model("orc_box", Quad("orc_o", 1f), Quad("orc_c", 1.5f)), man = Model("orc_man", Quad("orc_o", 2f));
            for (int k = 0; k < tiles * tiles; k++)
            {
                Thing(floor, new Vector3(k % tiles * 10, k / tiles * 10, 0), TileOf);
                Thing(box, new Vector3(k % tiles * 10 + 3, k / tiles * 10 + 4, 0), Still);
            }
            return Thing(man, new Vector3(20, 10, 0), ObjFlag.Creature);
        }

        private void CastLamps()
        {
            DbId man = Hall();
            Folds("a room with no lamp", 4);
            Lamp(1, new Vector3(20, 12, 4)); Folds("a lamp comes", 4);
            Lamp(2, new Vector3(35, 25, 4), 8f); Folds("another", 4); Stays("both burn", 70);
            Lamp(1, new Vector3(20, 12, 4), 14f); Folds("one reaches farther", 4); Lamp(1, new Vector3(20, 12, 4), 14.2f); Folds("and a little farther", 3);
            Lamp(1, new Vector3(20, 12, 4), 5f); Folds("and half as far", 4); Lamp(1, new Vector3(20, 12, 4)); Folds("as before", 4);
            Lamp(1, new Vector3(23, 12, 4)); Folds("it is moved", 4); Stays("and stays", 12);
            (Lamps[0], Lamps[1]) = (Lamps[1], Lamps[0]); Folds("the other is recorded first", 4);
            for (int k = 0; k < 8; k++) { Moves(man, new Vector3(1f, 0.5f, 0)); Fold($"somebody walks by, {k}"); }
            Stays("and stands", 70);
            LampGoes(2); Folds("one goes out", 4); Lamp(3, new Vector3(35, 25, 4), 8f); Folds("a new one burns where it was", 5);
            LampGoes(1); LampGoes(3); Folds("all go out", 4);
            Lamp(1, new Vector3(20, 12, 4)); Folds("one again", 5);
            Lamp(9, new Vector3(20, 12, 40), 3f); Lamp(10, new Vector3(500, 12, 4)); Folds("one that reaches nothing and one far off", 4);
            Lamp(11, new Vector3(20, 14, 4), 0f); Folds("one of no reach", 3);
        }

        private void CastRoams()
        {
            DbId man = Hall();
            Lamp(1, new Vector3(20, 12, 4)); Lamp(2, new Vector3(12, 12, 4)); Folds("two lamps", 6);
            for (int k = 0; k < 14; k++) { Lamp(1, new Vector3(20 + 0.2f * k, 12, 4)); Fold($"one is carried, {k}"); }
            Stays("and put down", 40);
            for (int k = 0; k < 6; k++) { Lamp(1, new Vector3(22.6f + 0.2f * k, 12, 4)); Moves(man, new Vector3(0.2f, 0, 0)); Fold($"carried by somebody, {k}"); }
            Stays("who stands", 40);
            foreach (float by in (float[])[5e-4f, 2e-3f, 0.05f]) { Lamp(2, new Vector3(12 + by, 12, 4)); Folds($"one flickers by {by}", 3); Lamp(2, new Vector3(12, 12, 4)); Folds($"and back from {by}", 3); }
            for (int k = 0; k < 10; k++) { Lamp(1, new Vector3(23.6f, 12, 4 + 2 * k), 12f + k); Fold($"it rises and reaches farther, {k}"); }
            Stays("and hangs", 12);
        }

        private void CastManyLamps()
        {
            DbId man = Hall();
            for (int k = 0; k < 9; k++) Lamp(k + 1, new Vector3(5 + k * 4, 12, 4), 9f);
            Stays("nine lamps for six cubes", 12);
            for (int k = 0; k < 6; k++) { Looks(new Vector3(30 - k * 6, -20, 15), new Vector3(30 - k * 6, 10, 0)); Folds($"the camera goes by, {k}", 3); }
            Stays("and stands", 70);
            Moves(man, new Vector3(-12, 0, 0)); Folds("somebody walks to the first", 4);
            for (int k = 0; k < 9; k += 2) { LampGoes(k + 1); Folds($"number {k + 1} goes out", 2); }
            Folds("four are left", 6);
            for (int k = 0; k < 9; k += 2) Lamp(k + 20, new Vector3(5 + k * 4, 12, 4), 9f);
            Stays("five new ones where the others were", 14);
            Lamps.Reverse(); Folds("in another order", 6);
            for (int k = 0; k < Lamps.Count; k++) Lamps[k] = Lamps[k] with { Reach = 15f };
            Stays("all reach farther", 10);
            Shadows.FadeSlots.SetTransient(0); Lamps.Clear(); Looks(new Vector3(30, -20, 15), new Vector3(30, 10, 0)); Stays("none, seen from the middle", 64);
            (int X, int Y)[] five = [(5, 0), (0, 5), (-5, 0), (0, -5), (3, 4), (4, 3), (-3, 4), (3, -4)];
            for (int k = 0; k < five.Length; k++) Lamp(k + 50, new Vector3(30 + five[k].X, 10 + five[k].Y, 3), 9f);
            Folds("eight as far as each other", 6); Lamps.Reverse(); Folds("the same in another order", 6); Shadows.FadeSlots.SetTransient(4);
        }

        private void CastMoversInLamps()
        {
            _ = Hall();
            ModelDef man = Model("orc_walks", Quad("orc_o", 1f), Quad("orc_c", 2f)), flame = Model("orc_flame", Quad("orc_o", 2f, 0.2f));
            for (int k = 0; k < 6; k++) Lamp(k + 1, new Vector3(5 + k * 6, 12, 4), 10f);
            Folds("six lamps", 8);
            DbId small = Thing(flame, new Vector3(11, 12, 3)); DbId[] all = [.. Enumerable.Range(0, 20).Select(k => Thing(man, new Vector3(4 + k * 1.7f, 10 + k % 3, 0), ObjFlag.Creature))];
            Folds("twenty people and a flame", 4);
            for (int k = 0; k < 12; k++)
            {
                for (int n = 0; n < all.Length; n++) if (k % 3 == 0 || n % 4 == k % 4) Moves(all[n], new Vector3(MathF.Sin(n), MathF.Cos(n), 0) * 0.3f);
                Moves(small, new Vector3(0.01f, 0, 0)); Fold($"they walk, {k}");
            }
            Folds("they stand", 8); Stays("for long", 34);
            Moves(small, new Vector3(0.2f, 0, 0)); Folds("only the flame moves", 4);
            for (int k = 0; k < 5; k++) { Moves(all[0], new Vector3(6, 0, 0)); Folds($"one runs from lamp to lamp, {k}", 2); }
            foreach (DbId id in all.Take(17)) Gone(id); Folds("three are left", 5);
        }

        // ---- the scenes: the sun, the camera ----

        private void CastSun()
        {
            DbId man = Hall();
            Folds("day", 5);
            for (int k = 0; k < 10; k++) { CasterPass.ForCheck.Day(new Vector3(0.25f + 0.002f * k, 0.5f, -1f)); Fold($"it turns slowly, {k}"); }
            for (int k = 0; k < 4; k++) { CasterPass.ForCheck.Day(new Vector3(0.3f + 0.2f * k, 0.5f, -1f)); Folds($"and fast, {k}", 2); }
            for (int k = 0; k < 4; k++) { CasterPass.ForCheck.Day(new Vector3(0.9f + 0.05f * k, 0.5f, -1f)); Moves(man, new Vector3(0.5f, 0, 0)); Fold($"while somebody walks, {k}"); }
            CasterPass.ForCheck.Day(new Vector3(0.1f, 0f, -1f)); Folds("right above", 3); CasterPass.ForCheck.Day(-Vector3.UnitZ); Folds("straight down", 3);
            CasterPass.ForCheck.Day(new Vector3(1f, 0.2f, -0.02f)); Folds("on the horizon", 3); CasterPass.ForCheck.Day(new Vector3(0.3f, 0.2f, 1f)); Folds("under it", 3);
            CasterPass.ForCheck.Day(new Vector3(-0.4f, 0.3f, -0.8f)); Folds("the moon", 4);
            CasterPass.ForCheck.Dark(); Folds("no light at all", 3); Moves(man, new Vector3(2, 0, 0)); Folds("somebody walks in it", 3); CasterPass.ForCheck.Day(new Vector3(-0.4f, 0.3f, -0.8f)); Folds("and again", 4);
            CasterPass.ForCheck.Interior = true; Folds("under a roof", 3); CasterPass.ForCheck.Interior = false; Folds("in the open", 3);
            FrameInputs.HasSun = false; Folds("no sun is told of", 3); FrameInputs.HasSun = true; Folds("it is", 3);
            CasterPass.ForCheck.Day(new Vector3(float.NaN, 0, -1)); Folds("one that is no direction", 2); CasterPass.ForCheck.Day(new Vector3(0.25f, 0.5f, -1f)); Folds("and one that is", 4);
        }

        private void CastCamera()
        {
            DbId man = Hall(6);
            Lamp(1, new Vector3(20, 12, 4)); Lamp(2, new Vector3(45, 45, 4));
            Folds("a camera that stands", 5);
            foreach (float by in (float[])[1e-4f, 0.05f, 1f, 5f, 40f]) { Looks(new Vector3(30 + by, -20, 15), new Vector3(30 + by, 10, 0)); Folds($"a step of {by}", 3); }
            for (int k = 0; k < 12; k++) { float a = k * MathF.PI / 6; Looks(new Vector3(30 + 25 * MathF.Sin(a), 10 - 25 * MathF.Cos(a), 12), new Vector3(30, 10, 0)); Fold($"it turns, {k}"); }
            for (int k = 0; k < 10; k++) { Looks(new Vector3(30 + k, -20 + 2 * k, 15), new Vector3(30 + k, 10 + 2 * k, 0)); Moves(man, new Vector3(1, 2, 0)); Fold($"it follows somebody, {k}"); }
            Stays("both stand", 70);
            Looks(new Vector3(20, 10, 300), new Vector3(20, 11, 0)); Folds("from high above", 3);
            FrameInputs.CamFar = 60f; Folds("a near end of the world", 3); FrameInputs.CamFar = 200f; FrameInputs.CamFovy = 90f; Folds("a wide lens", 3); FrameInputs.CamFovy = 60f;
            FrameInputs.HasPerspective = false; Folds("no lens", 3); FrameInputs.HasPerspective = true; FrameInputs.HasSceneCam = false; Folds("no camera of the scene", 3);
            FrameInputs.HasCamera = false; Folds("no camera", 3); FrameInputs.HasFocus = false; Folds("nobody to look at", 3);
            Looks(new Vector3(30, -20, 15), new Vector3(30, 10, 0)); Folds("as at first", 5);
        }

        // ---- the scenes: programs, covers ----

        private void CastPairs()
        {
            Picture("orc_diff", TexCoverage.Blended); Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout);
            Pair("orc_one", "one", Tint); Pair("orc_two", "two", Tint); Pair("orc_three", "three", Tint);
            MeshDef sheet = Quad("orc_diff"), other = Quad("orc_o", 1f), holes = Quad("orc_c", 2f);
            sheet.TransparencyHint = 1; (sheet.MaterialName, other.MaterialName, holes.MaterialName) = ("orc_one", "orc_two", "orc_three");
            ModelDef m = Model("orc_paired", sheet, other, holes);
            DbId x = Thing(m, new Vector3(20, 10, 0), TileOf), y = Thing(m, new Vector3(25, 10, 0), ObjFlag.Creature);
            Lamp(1, new Vector3(22, 12, 4));
            Folds("three pairs nobody built yet", 4);
            int[] all = [.. Enumerable.Range(1, 3).Select(k => DrawRecipe.Feat(DrawRecipe.Intern(m, k, false)))];
            foreach (int f in all) ContentPrograms.ParamsForCheck(f, Uniforms());
            foreach ((string what, bool stock, bool cuts, bool alpha, bool failed) in ((string, bool, bool, bool, bool)[])
                [("draw as they are", true, false, false, false), ("cut", true, true, false, false), ("write their alpha", true, false, true, false), ("move the mesh", false, false, false, false), ("cut and move it", false, true, true, false), ("failed", true, false, false, true)])
            {
                foreach (int f in all) ContentPrograms.SelfCheckSettle(f, vsStock: stock, cuts: cuts, setsAlpha: alpha, failed: failed);
                CasterPass.ListChanged(); foreach (DbId id in (DbId[])[x, y]) SceneDb.Touch(id, Dirty.Material); Folds($"they {what}", 4);
            }
            foreach (int f in all) ContentPrograms.SelfCheckSettle(f, vsStock: false, cuts: true, setsAlpha: false);
            foreach (bool? twins in (bool?[])[null, false, true])
            {
                _bakes!.Twins = twins; CasterPass.ListChanged(); CasterPass.ShadowInvalidate(); Moves(y, new Vector3(0.5f, 0, 0)); Folds($"their shadows' programs {(twins == null ? "compile" : twins.Value ? "are there" : "are refused")}", 4);
            }
            Gone(x); Folds("the sheet goes", 3);
        }

        /// <summary>What an alpha is to a shadow: a leaf's says where its holes are, and glass, a blended body and a graded diffuse are as thick as
        /// it, each by the engine's program and by one of its own, whole and faded, with the dither and without.</summary>
        private void CastLeaves()
        {
            float holes = Shadows.MaskHoles.V, thick = Shadows.MaskGraded.V; Shadows.MaskHoles.SetTransient(0.3f);
            Picture("orc_o"); Picture("orc_sky"); Picture("orc_leaf", TexCoverage.Cutout); Picture("orc_glass", TexCoverage.Blended); Picture("orc_edge", TexCoverage.Blended, "blending punchthrough\n");
            Pair("orc_own", "own", Tint); Mtr("orc_layer", "parameter int NWN_ALPHA_MODE 2\n"); MtrFeed.WarmOne("orc_layer"); Pair("orc_ownlayer", "ownlayer", "parameter int NWN_ALPHA_MODE 2\n");
            (string Of, bool Blended, bool Layer)[] looks = [("orc_o", false, false), ("orc_leaf", false, false), ("orc_glass", false, false), ("orc_edge", false, false),
                                                             ("orc_o", true, false), ("orc_leaf", true, false), ("orc_glass", true, false), ("orc_leaf", false, true)];
            ModelDef Of(string name, bool own) => Model(name, [.. looks.Select((l, k) =>
            {
                MeshDef m = Quad(l.Of, k * 0.5f); m.TransparencyHint = l.Blended ? 1 : 0;
                if (own || l.Layer) m.MaterialName = !own ? "orc_layer" : l.Layer ? "orc_ownlayer" : "orc_own";
                return m;
            })]);
            ModelDef engine = Of("orc_engine", false), content = Of("orc_content", true);
            DbId[] all = [Thing(engine, new Vector3(22, 10, 0), Still), Thing(content, new Vector3(28, 10, 0), Still), Thing(engine, new Vector3(22, 14, 0), Still), Thing(content, new Vector3(28, 14, 0), Still)];
            foreach (DbId id in all[2..]) SceneDb.ObjEnvMap[id.Index] = "orc_sky";
            _stage!.AtEnd(() => { foreach (DbId id in all[2..]) SceneDb.ObjEnvMap[id.Index] = null; });
            Lamp(1, new Vector3(25, 12, 6)); Folds("a tree, a window and a banner, the same by programs of their own, and all of it as mirrors", 4);
            int[] feats = [.. Enumerable.Range(1, looks.Length).Select(k => DrawRecipe.Feat(DrawRecipe.Intern(content, k, false))).Where(static f => f != 0).Distinct()];
            foreach (int f in feats) ContentPrograms.ParamsForCheck(f, Uniforms());
            foreach ((string how, bool cuts, bool alpha) in ((string, bool, bool)[])[("move the mesh", false, false), ("cut", true, false), ("write their alpha", false, true)])
            {
                foreach (int f in feats) ContentPrograms.SelfCheckSettle(f, vsStock: false, cuts: cuts, setsAlpha: alpha);
                CasterPass.ListChanged(); foreach (DbId id in all) SceneDb.Touch(id, Dirty.Material);
                foreach (int dither in (int[])[1, 0, 4])
                {
                    Shadows.MaskDither.SetTransient(dither); CasterPass.ShadowInvalidate(); CasterPass.ListChanged(); Folds($"they {how}, dither {dither}", 3);
                    foreach (float a in (float[])[0.5f, 1f]) { foreach (int p in all.SelectMany(PartsOf)) { SceneDb.PartAlpha[p] = a; SceneDb.Parts.Mark(p, Dirty.Material); } Folds($"they {how}, dither {dither}, there to {a}", 3); }
                }
            }
            Shadows.MaskDither.SetTransient(1); CasterPass.ListChanged();
            foreach (int mask in (int[])[1, 0, -1, 2]) { Shadows.Mask.SetTransient(mask); CasterPass.ShadowInvalidate(); CasterPass.ListChanged(); Folds($"cut out by rule {mask}", 3); }
            foreach (float graded in (float[])[0f, 1f, thick]) { Shadows.MaskGraded.SetTransient(graded); CasterPass.ShadowInvalidate(); CasterPass.ListChanged(); Folds($"glass from {graded} on", 3); }
            Shadows.MaskHoles.SetTransient(holes); CasterPass.ListChanged(); Folds("a leaf with few holes", 3);
        }

        private void CastCover()
        {
            DbId man = Hall();
            Folds("dry", 4); CasterPass.ForCheck.Wet = true; Folds("wet", 5); Moves(man, new Vector3(1, 0, 0)); Folds("somebody walks in it", 4);
            for (int k = 0; k < 6; k++) { Looks(new Vector3(30 + 4 * k, -20, 15), new Vector3(30 + 4 * k, 10, 0)); Folds($"the camera goes, {k}", 2); }
            DbId box = Thing(Model("orc_new", Quad("orc_o", 4f, 3f)), new Vector3(22, 12, 0), Still); Stays("a roof is built", 40); Gone(box); Stays("and torn down", 40);
            CasterPass.ForCheck.Day(new Vector3(0.5f, 0.1f, -1f)); Folds("the sun turns", 3);
            FrameInputs.AreaExtent = new Vector2(80, 240); Stays("another extent", 34); FrameInputs.AreaExtent = default; Folds("none", 4); FrameInputs.AreaExtent = new Vector2(160, 160); Stays("as before", 34);
            CasterPass.ForCheck.Interior = true; Folds("under a roof", 3); CasterPass.ForCheck.Interior = false; CasterPass.ForCheck.Wet = false; Folds("dry again", 4); CasterPass.ForCheck.Wet = true; Folds("rain again", 4);
        }

        private void CastGrass()
        {
            DbId man = Hall();
            foreach (int cascades in (int[])[1, 2, 4, 0]) { CasterPass.ForCheck.Grass = cascades; Folds($"grass casts into {cascades}", 4); Moves(man, new Vector3(1, 0, 0)); Folds($"somebody walks in grass that casts into {cascades}", 5); }
            Shadows.Split.SetTransient(false); CasterPass.ShadowInvalidate(); CasterPass.ForCheck.Grass = 2; Folds("grass, and what moves lies with what stands", 5); Shadows.Split.SetTransient(true); CasterPass.ShadowInvalidate(); Folds("and by itself again", 3);
        }

        private void CastStandIns()
        {
            AlloyRenderer.StageForCheck.LodScale = 600f;
            Picture("orc_o"); Picture("orc_two"); Picture("orc_c", TexCoverage.Cutout);
            ModelDef a = Model("orc_floor", Sheet("orc_o", 8, 0f, 10f), Quad("orc_c", 1f)), b = Model("orc_floor2", Sheet("orc_two", 8, 0f, 10f));
            DbId[] all = [.. Enumerable.Range(0, 32).Select(k => Thing(k % 3 == 0 ? b : a, new Vector3(k % 8 * 10, k / 8 * 10, 0), TileOf))];
            Lamp(1, new Vector3(25, 12, 4)); CutAll(); Folds("two blocks of tiles", 4);
            Say(TileHlod.BuildImmediateForCheck(_world) ? "each has its stand-ins" : "nothing stands in"); Folds("their stand-ins", 4);
            foreach (float far in (float[])[30f, 180f]) { Looks(new Vector3(30, 10 - far, 8), new Vector3(30, 10, 0)); Folds($"seen from {far} off", 3); }
            foreach (int p in PartsOf(all[5])) AlloyRenderer.OrderForCheck.Dissolve(p, 0.5f); Folds("a roof opens in one", 3); foreach (int p in PartsOf(all[5])) AlloyRenderer.OrderForCheck.Dissolve(p, 1f);
            Gone(all[9]); Folds("a tile goes", 3); TileHlod.Revoke(); Folds("the stand-ins go", 4);
        }

        // ---- the scenes: what goes wrong ----

        private void CastNotFinite()
        {
            DbId man = Hall(2);
            Lamp(1, new Vector3(20, 12, 4)); Folds("all is well", 4);
            foreach (float bad in (float[])[float.NaN, float.PositiveInfinity, 1e30f]) { Place(man, new Vector3(bad, 10, 0)); Folds($"somebody is at {bad}", 3); Place(man, new Vector3(20, 10, 0)); Folds($"and back from {bad}", 4); }
            Place(man, new Vector3(20, 10, 0), float.NaN); Folds("of no size", 3); Place(man, new Vector3(20, 10, 0)); Folds("of its own", 3);
            foreach (float bad in (float[])[float.NaN, float.PositiveInfinity, -3f])
            {
                Lamp(1, new Vector3(20, 12, 4), bad); Folds($"a lamp reaches {bad}", 3); Lamp(1, new Vector3(bad, 12, 4)); Folds($"a lamp is at {bad}", 3); Lamp(1, new Vector3(20, 12, 4)); Folds($"and well after {bad}", 4);
                Looks(new Vector3(30, -20, bad), new Vector3(30, 10, 0)); Folds($"the eye is at {bad}", 3); Looks(new Vector3(30, -20, 15), new Vector3(30, 10, 0)); Folds($"it is well after {bad}", 4);
            }
        }

        private void CastHandedOn()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_x", TexCoverage.Cutout);
            Lamp(1, new Vector3(25, 12, 4)); Lamp(2, new Vector3(40, 12, 4));
            ModelDef[] all = [Model("orc_h0", Quad("orc_o")), Model("orc_h1", Quad("orc_c", 1f, 3f)), Model("orc_h2", Quad("orc_x", 2f)), Skinned("orc_h3")];
            DbId stays = Thing(all[0], new Vector3(24, 11, 0), Still), id = Thing(all[0], new Vector3(25, 10, 0), Still);
            Folds("one that stays and one that goes", 4);
            for (int from = 0; from < all.Length; from++)
                for (int to = 0; to < all.Length; to++)
                    AsOne($"{from} then {to}", () =>
                    {
                      for (int how = 0; how < 4; how++)
                      {
                        Gone(id); id = Thing(all[from], new Vector3(25, 10, 0), how < 2 ? Still : ObjFlag.Creature); Folds($"{from} for {to}, {how}", 3);
                        if (how % 2 == 0) Gone(id); else Dropped(id);
                        id = Thing(all[to], new Vector3(38, 10, 0), how % 2 == 0 ? Still : ObjFlag.None); Folds($"{to} on the seat of {from}, {how}", 3);
                      }
                    });
            for (int k = 0; k < 6; k++)
            {
                Gone(id); ModelDef made = Model($"orc_new{k}", Quad(k % 2 == 0 ? "orc_o" : "orc_c", k, 1f + k)); id = Thing(made, new Vector3(25, 10, 0), Still); Folds($"a mesh nobody had, {k}", 3);
                Gone(id); DrawRecipe.Forget(made); id = Thing(Model($"orc_next{k}", Quad("orc_x", k, 2f + k)), new Vector3(25, 10, 0), Still); Folds($"another on its range, {k}", 3);
            }
            _on.Tex.Put("orc_x", new TexRegistry.OracleFile { Cov = TexCoverage.Opaque }); TexRegistry.QueueReset("orc_x"); Folds("another picture under the name", 5);
            LampGoes(1); Lamp(5, new Vector3(25, 12, 4)); Folds("a new lamp where one was", 6); LampGoes(5); Lamp(5, new Vector3(45, 12, 4)); Folds("the same lamp somewhere else", 6);
        }

        private void CastDeviceLost()
        {
            DbId man = Hall(3);
            Lamp(1, new Vector3(20, 12, 4)); Folds("before", 6); Moves(man, new Vector3(1, 0, 0)); Folds("somebody walks", 2);
            _bakes!.LoseDevice(); Folds("the device is lost and made anew", 5);
            DbFeed.ContextLost(); _bakes.LoseDevice(); Folds("the renderer hears of it too", 5);
            _bakes.LoseDevice(); _bakes.LoseDevice(); Folds("twice", 4);
            GameGate.InModule = false; Folds("no module", 3); GameGate.InModule = true; Folds("a module", 5);
            GameGate.InModule = false; Fold("no module again"); GameGate.InModule = true; Moves(man, new Vector3(1, 0, 0)); Stays("one with somebody who walks", 40);
        }

        private void CastRefused()
        {
            DbId man = Hall(3);
            Lamp(1, new Vector3(20, 12, 4)); Folds("before", 6);
            _bakes!.GatherRefuses = true; Moves(man, new Vector3(1, 0, 0)); Folds("the gather refuses", 4); _bakes.GatherRefuses = false; Folds("and no longer", 5);
            _bakes.RecordRefuses = true; Moves(man, new Vector3(1, 0, 0)); CasterPass.ShadowInvalidate(); Folds("the recorder refuses", 4); _bakes.RecordRefuses = false; Folds("and no longer does", 5);
            _bakes.ImagesMove(); Folds("the images are moved", 5);
            foreach (int bakes in (int[])[1, 12, 200]) { _bakes.Bakes = bakes; Folds($"the lightmap asks for {bakes} cubes", 2); }
            _bakes.Bakes = 0; Folds("and for none", 3);
        }

        private void CastAreaEnds()
        {
            DbId man = Hall(3); Lamp(1, new Vector3(20, 12, 4)); Lamp(2, new Vector3(8, 22, 4)); Folds("an area", 8);
            void Leaves(string what, Action<DbId> how, bool frame)
            {
                foreach (DbId id in Everything()) how(id);
                Lamps.Clear(); SceneDb.Scenes.Free(_world); _world = MakeScene(true); FrameInputs.AreaPtr++; FrameInputs.AreaExtent += new Vector2(10, 0); From(new Vector3(30, -20, 15), new Vector3(30, 10, 0));
                if (frame) Folds($"{what}, nobody", 2);
                man = Hall(3); Lamp(1, new Vector3(10, 12, 4)); Folds($"{what}, the next area", 6); Moves(man, new Vector3(1, 0, 0)); Folds($"{what}, somebody walks there", 4);
            }
            Leaves("on the same seats at once", static id => Gone(id), false); Leaves("a frame between", static id => Gone(id), true); Leaves("rows given up as they are", static id => Dropped(id), false);
            CasterPass.ForCheck.Interior = true; Leaves("into a house", static id => Gone(id), true); CasterPass.ForCheck.Interior = false; Leaves("and out", static id => Dropped(id), false);
        }

        private void CastPasses()
        {
            DbId man = Hall(3); Lamp(1, new Vector3(20, 12, 4)); AlloyRenderer.OrderForCheck.View world = World;
            Folds("one pass", 5); Sees(world, world with { Name = "again" }); Folds("two passes", 5); Moves(man, new Vector3(1, 0, 0)); Folds("somebody walks before two", 4);
            Sees(world with { Name = "a mirror", Mirror = true }, world); Moves(man, new Vector3(1, 0, 0)); Folds("a mirror first", 4); Sees(world, world with { Scene = _panel, Name = "a portrait" }); Folds("a portrait behind", 4);
            Sees(world); _bakes!.Skipped = true; Moves(man, new Vector3(1, 0, 0)); Folds("the slot is not reached", 3); _bakes.Skipped = false; Folds("and is", 5);
            Moves(man, new Vector3(1, 0, 0)); FoldOnly(); Moves(man, new Vector3(1, 0, 0)); Folds("folded twice", 4);
        }

        private void CastSwitches()
        {
            DbId man = Hall(3); Lamp(1, new Vector3(20, 12, 4)); Lamp(2, new Vector3(8, 22, 4)); Folds("as it is", 6);
            void Walks(string what) => AsOne(what, () => { Folds(what, 3); for (int k = 0; k < 4; k++) { Moves(man, new Vector3(0.5f, 0, 0)); Fold($"{what}, somebody walks, {k}"); } Folds($"{what}, and stands", 3); });
            void Told() { CasterPass.ListChanged(); CasterPass.ShadowInvalidate(); }
            foreach (Knob<bool> k in (Knob<bool>[])[Shadows.Gather, Shadows.Receiver, Shadows.Rebake, Shadows.Split, Shadows.RefreshAll, Shadows.DynSrc, Shadows.DynEvents, Shadows.FlipCollect, Shadows.Detail])
            {
                bool was = k.V; k.SetTransient(!was); Told(); Walks($"{k.Key} {(was ? "off" : "on")}"); k.SetTransient(was); Told(); Stays($"{k.Key} as before", 4);
            }
            foreach ((Knob<int> k, int[] to) in ((Knob<int>, int[])[])[(Shadows.Mask, [-1, 0, 1]), (Shadows.MaskDither, [0, 16]), (Shadows.StaticCap, [0, 1]), (Shadows.DynHold, [0, 2]), (Shadows.DynFull, [0]), (Shadows.SunFull, [0, 4]), (Shadows.SunLatch, [1]), (Shadows.DynRanks, [0, 1]), (Shadows.Fade, [0, 3]), (Shadows.FadeSlots, [0, 16])])
            {
                int was = k.V;
                foreach (int v in to) { k.SetTransient(v); Told(); Walks($"{k.Key} {v}"); }
                k.SetTransient(was); Told(); Stays($"{k.Key} as before", 4);
            }
            foreach ((Knob<float> k, float[] to) in ((Knob<float>, float[])[])[(Shadows.Dist, [40f, 300f]), (Shadows.MaskHoles, [0f, 1f]), (Shadows.MaskGraded, [0f, 1f]), (Shadows.FocusDist, [0f, 80f]), (Shadows.DynMin, [0f, 3f]), (Shadows.CubeDist, [0f, 5f]), (Shadows.Near, [0f, 4f])])
            {
                float was = k.V;
                foreach (float v in to) { k.SetTransient(v); Told(); Walks($"{k.Key} {v}"); }
                k.SetTransient(was); Told(); Stays($"{k.Key} as before", 4);
            }
        }

        private void CastSizes()
        {
            DbId man = Hall(3); for (int k = 0; k < 4; k++) Lamp(k + 1, new Vector3(5 + 8 * k, 12, 4));
            foreach ((int cascades, int cubes, int pages, bool split) in ((int, int, int, bool)[])[(1, 1, 1, true), (2, 2, 0, true), (3, 4, 4, false), (4, 0, 0, false), (4, 12, 12, true)])
            {
                _bakes!.Sizes(cascades, cubes, pages, split); string what = $"{cascades} cascades, {cubes} cubes, {pages} pages{(split ? "" : ", the sun's movers with the rest")}";
                Folds(what, 5); for (int k = 0; k < 4; k++) { Moves(man, new Vector3(0.5f, 0, 0)); Fold($"{what}, somebody walks, {k}"); } Folds($"{what}, and stands", 4);
            }
        }

        /// <summary>The arrays grow, and the shadows that stand go with them; the pages of movers are taken in turns.</summary>
        private void CastMoreCubes()
        {
            _ = Hall(); _bakes!.Sizes(2, 20, 20, true);
            ModelDef man = Model("orc_walks", Quad("orc_o", 1f)); DbId[] all = [.. Enumerable.Range(0, 20).Select(k => Thing(man, new Vector3(2 + k % 10 * 4, 5 + k / 10 * 20, 0), ObjFlag.Creature))];
            foreach (int lamps in (int[])[1, 5, 9, 14, 20])
            {
                for (int k = Lamps.Count; k < lamps; k++) Lamp(k + 1, new Vector3(2 + k % 10 * 4, 5 + k / 10 * 20, 4), 6f);
                Folds($"{lamps} lamps", 5);
                AsOne($"{lamps} lamps, somebody walks in each", () => { for (int k = 0; k < 8; k++) { foreach (DbId id in all) Moves(id, new Vector3(0.1f, 0, 0)); Fold($"{k}"); } });
                Folds($"{lamps} lamps, and they stand", 5);
            }
            Lamps.RemoveRange(3, 17); Folds("three are left", 6);
        }

        /// <summary>Eight lamps, one of them carried, fill the first map; a ninth makes it grow in the middle of a step.</summary>
        private void CastGrowth()
        {
            _ = Hall(); _bakes!.Sizes(2, 20, 20, true);
            for (int k = 1; k < 8; k++) Lamp(k + 1, new Vector3(2 + 4 * k, 5, 4), 6f);
            void Carries(int k) { Lamp(1, new Vector3(20 + 0.2f * k, 12, 4)); Fold($"one is carried, {k}"); }
            for (int k = 0; k < 6; k++) Carries(k);
            int slot = Enumerable.Range(0, CasterBakes.Cubes).FirstOrDefault(static j => CasterBakes.CubeOf[j].Id == 1 && CasterBakes.CubeOf[j].Roams, -1);
            Lamp(9, new Vector3(34, 5, 4), 6f); Carries(6);
            string told = _rows.FindLast(static r => r.StartsWith("bracket\t", StringComparison.Ordinal)) ?? "";
            _check.Expect(slot >= 0 && told.Contains("copy light cubes ", StringComparison.Ordinal), $"no map grew under a lamp that is carried (slot {slot}): {told}");
            string[] missing = [.. Enumerable.Range(slot * 6, 6).Select(static l => $"clear light cubes {l}+1").Where(c => !told.Contains(c, StringComparison.Ordinal))];
            _check.Expect(missing.Length == 0, $"the carried lamp's cube is not empty in the larger map, for want of: {string.Join(", ", missing)}");
        }

        // ---- the scenes: many ----

        private void CastCrowd()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout);
            ModelDef m = Model("orc_eight", [.. Enumerable.Range(0, 8).Select(k => Quad(k % 4 == 0 ? "orc_c" : "orc_o", k * 0.3f))]);
            Lamp(1, new Vector3(20, 15, 4)); for (int k = 0; k < 1100; k++) Thing(m, new Vector3(k % 50, 5 + k / 50, 0), ObjFlag.Creature);
            Folds("eleven hundred bodies of eight meshes", 4);
            for (int n = 0; n < 2; n++) { foreach (DbId id in Everything()) Moves(id, new Vector3(0.3f, 0, 0)); Fold($"all move, {n}"); }
            foreach (DbId id in Everything().Take(1000)) Gone(id); Folds("a hundred are left", 3);
        }

        private void CastMany()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_x", TexCoverage.Cutout);
            ModelDef[] all = [Model("orc_m0", Quad("orc_o")), Model("orc_m1", Quad("orc_c", 1f)), Model("orc_m2", Quad("orc_x", 2f), Quad("orc_o", 3f))];
            for (int k = 0; k < 5; k++) Lamp(k + 1, new Vector3(10 + 10 * k, 15, 4));
            DbId[] who = [.. Enumerable.Range(0, 1500).Select(k => Thing(all[k % 3], new Vector3(k % 50, 5 + k / 50, 0), k % 4 == 0 ? Still : ObjFlag.None))];
            Folds("fifteen hundred", 4);
            for (int n = 0; n < 3; n++) { for (int k = n; k < who.Length; k += 100) Moves(who[k], new Vector3(0.3f, 0, 0)); Fold($"a hundredth moves, {n}"); }
            for (int n = 0; n < 3; n++) { for (int k = n; k < who.Length; k += 10) Moves(who[k], new Vector3(0.3f, 0, 0)); Fold($"a tenth moves, {n}"); }
            for (int n = 0; n < 3; n++) { foreach (DbId id in who) Moves(id, new Vector3(0.3f, 0, 0)); Fold($"all move, {n}"); }
            Stays("all stand", 34);
            for (int k = 0; k < 1100; k++) Gone(who[k]); Folds("more go at once than leave a trace", 4);
            for (int k = 0; k < 700; k++) who[k] = Thing(all[(k + 1) % 3], new Vector3(k % 50, 5 + k / 50, 0), k % 2 == 0 ? Still : ObjFlag.None); Folds("seven hundred come", 4);
        }

        private void CastLong()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            ModelDef[] all = [Model("orc_l0", Quad("orc_o")), Model("orc_l1", Quad("orc_c", 1f), Quad("orc_o", 2f)), Skinned("orc_l2"), Model("orc_l3", Quad("orc_b", 1f, 2f))];
            var who = new List<DbId>(); var rng = new Lcg(11); int lamp = 0;
            for (int k = 0; k < 12; k++) who.Add(Thing(all[k % 4], new Vector3(k * 3, 10, 0), k % 2 == 0 ? Still : ObjFlag.None));
            Folds("a dozen", 3);
            for (int frame = 0; frame < 900; frame += 10) AsOne($"frames from {frame + 1}", () => { for (int k = 0; k < 10; k++) Frame(frame + k); });
            void Frame(int frame)
            {
                for (int n = rng.Next(4); n > 0; n--)
                {
                    int k = rng.Next(who.Count); Vector3 at = new(rng.Next(50), rng.Next(30), 0);
                    switch (rng.Next(12))
                    {
                        case 0: Gone(who[k]); who[k] = Thing(all[rng.Next(4)], at, rng.Next(2) == 0 ? Still : ObjFlag.None); break;
                        case 1: Dropped(who[k]); who[k] = Thing(all[rng.Next(4)], at, TileOf); break;
                        case 2: if (who.Count < 40) who.Add(Thing(all[rng.Next(4)], at, ObjFlag.Creature)); break;
                        case 3: if (who.Count > 6) { Gone(who[k]); who.RemoveAt(k); } break;
                        case 4: foreach (int p in PartsOf(who[k])) AlloyRenderer.OrderForCheck.Dissolve(p, rng.Next(3) / 2f); break;
                        case 5: Lamp(++lamp, at with { Z = 4 }, 6f + rng.Next(8)); break;
                        case 6: if (Lamps.Count > 0) Lamps.RemoveAt(rng.Next(Lamps.Count)); break;
                        case 7: if (Lamps.Count > 0) { int l = rng.Next(Lamps.Count); Lamps[l] = Lamps[l] with { At = Lamps[l].At + new Vector3(0.3f, 0, 0) }; } break;
                        case 8: CasterPass.ForCheck.Day(new Vector3(0.1f * rng.Next(5), 0.5f, -1f)); break;
                        case 9: Looks(at + new Vector3(0, -30, 15), at); break;
                        case 10: if (rng.Next(20) == 0) _bakes!.LoseDevice(); break;
                        default: Moves(who[k], new Vector3(0.4f, 0, 0)); break;
                    }
                }
                Fold($"frame {frame + 1}");
            }
        }

        /// <summary>What happens where no bake looks: to who is hidden, to a lamp that is out, to a list that is just made anew.</summary>
        private void CastBetween()
        {
            _ = Hall(3); Picture("orc_late"); ModelDef crate = Model("orc_crate", Quad("orc_o", 1f), Quad("orc_late", 2f));
            DbId[] all = [.. Enumerable.Range(0, 7).Select(k => Thing(crate, new Vector3(6 + 3 * k, 11, 0), Still))];
            void Lit() { Lamp(1, new Vector3(9, 13, 4)); Lamp(2, new Vector3(24, 13, 4)); }
            void Shown(DbId id, bool on) { SceneDb.ObjVisible[id.Index] = on; SceneDb.Touch(id, Dirty.Visible); }
            Lit(); Folds("a row of crates", 5); Stays("they stand", 36);
            LampGoes(1); LampGoes(2); Gone(all[0]); Fold("one goes while no lamp burns"); Lit(); Folds("both burn again", 3);
            LampGoes(1); Fold("a lamp goes out"); Gone(all[1]); Fold("one goes while it fades"); Lit(); Folds("it burns again", 4);
            Moves(all[2], new Vector3(0, 14, 0)); Folds("one is put elsewhere", 4);
            DbId[] two = [Thing(crate, new Vector3(22, 9, 0), ObjFlag.Creature), Thing(crate, new Vector3(24, 9, 0), ObjFlag.Creature)]; Folds("two bodies", 5); Gone(two[0]); Folds("one of the two goes", 4);
            Shown(all[3], false); Folds("one is hidden", 3); Shown(all[3], true); CasterPass.ListChanged(); Folds("and shown as the list is made anew", 4);
            Shown(all[4], false); Folds("another is hidden", 3); _on.Tex.Put("orc_late", new TexRegistry.OracleFile { Cov = TexCoverage.Cutout }); TexRegistry.QueueReset("orc_late"); Folds("its picture gets holes", 4);
            Shown(all[4], true); Folds("it is shown", 4);
            Gone(all[5]); all[5] = Thing(crate, new Vector3(9, 10, 0), Still); CasterPass.ListChanged(); Folds("a seat is given on as the list is made anew", 4);
            Shadows.FlipCollect.SetTransient(true);
            Gone(all[6]); all[6] = Thing(crate, new Vector3(9, 14, 0), Still); Folds("a seat is given on as all are looked at", 4);
            Dropped(all[6]); all[6] = Thing(crate, new Vector3(24, 14, 0), Still); Folds("and again, of one whose rows were given up", 4);
            Shown(all[3], false); Folds("one is hidden while a flip looks at all", 3); Shown(all[3], true); Folds("and shown", 4);
            Shadows.FlipCollect.SetTransient(false); Shown(all[3], false); Folds("one is hidden from a list that stands", 3);
            Shadows.FlipCollect.SetTransient(true); Shown(all[3], true); Folds("and shown as all are looked at", 4); Shadows.FlipCollect.SetTransient(false);
            for (int k = 0; k < 4; k++) { Lamp(1, new Vector3(9 + 0.3f * k, 13, 4)); Fold($"a lamp is carried, {k}"); }
            _bakes!.ImagesMove(); for (int k = 4; k < 7; k++) { Lamp(1, new Vector3(9 + 0.3f * k, 13, 4)); Fold($"and the images are moved, {k}"); }
            _bakes.Skipped = true; DbId late = Thing(crate, new Vector3(18, 14, 0), Still); Folds("one comes unseen by the slot", 2); Shown(late, false); Fold("it is hidden"); Shown(late, true); Fold("and shown"); _bakes.Skipped = false;
            Folds("and the slot is reached", 3); Gone(late); Folds("it goes", 3);
        }

        /// <summary>One that stands casts otherwise from one frame to the next, or bit by bit; and one that is large is put just out of a lamp's reach.</summary>
        private void CastOtherwise()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_d", TexCoverage.Blended); Mtr("orc_cut", "texture0 orc_d\ntransparency 1\n");
            DbId man = Hall(3); Lamp(1, new Vector3(9, 13, 4)); Lamp(2, new Vector3(24, 13, 4));
            ModelDef m = Model("orc_door", Quad("orc_o", 1f)); DbId door = Thing(m, new Vector3(9, 11, 0)), next = Thing(m, new Vector3(24, 11, 0)), tent = Thing(Model("orc_tent", Quad("orc_o", 1f, 9f)), new Vector3(30, 14, 0));
            void Fades(DbId id, float to) { foreach (int p in PartsOf(id)) { SceneDb.PartAlpha[p] = to; SceneDb.Parts.Mark(p, Dirty.Material); } }
            MeshDef pane = Sheet("orc_o", 3, 1f, 1f); pane.BMax = new Vector3(1, 1, 1); DbId ajar = Thing(Model("orc_ajar", pane), new Vector3(60, 60, 0));   // as large as the door
            void Meshes(int recipe) { DrawRecipe.Assign(PartOf(door), recipe); SceneDb.TouchPart(PartOf(door), Dirty.Material); }
            Folds("a hall with a door", 5); Stays("all stand", 40);
            AsOne("the door fades over 60 frames", () => { for (int k = 1; k <= 60; k++) { Fades(door, 1f - k / 120f); Fold($"{k}"); } }); Stays("it is half there", 40);
            Fades(door, 1f); Folds("it is whole at once", 4); Stays("and stands", 40);
            foreach ((string how, Action told) in ((string, Action)[])[("", () => { }), (", as somebody walks", () => Moves(man, new Vector3(0.5f, 0, 0))), (", as the list is made anew", CasterPass.ListChanged)])
            {
                told(); Fold($"nothing changes{how}");
                told(); Fold($"nothing changes again{how}"); Wear(PartOf(door), "orc_cut"); Folds($"the door is of another recipe{how}", 4);
                told(); Fold($"nothing changes any more{how}"); ObjectTex.Replace(next, "orc_o", "orc_c"); Folds($"another wears a picture with holes{how}", 4);
                told(); Fold($"nor here{how}"); ObjectTex.Replace(next, "orc_o", "orc_d"); Folds($"and one that is seen through{how}", 4); ObjectTex.Restore(next); Wear(PartOf(door), null); Folds($"both as before{how}", 4); Stays($"and they stand{how}", 40);
                told(); Meshes(SceneDb.PartRecipe[PartOf(ajar)]); Folds($"the door is of another mesh{how}", 4); told(); Meshes(-1); Folds($"and of its own{how}", 4); Stays($"which stands{how}", 40);
            }
            Moves(tent, new Vector3(9, 0, 0)); Folds("a tent is put just out of the light", 4); Stays("where it stands", 40);
            void Turned<T>(Knob<T> k, params T[] all) where T : struct { T was = k.V; foreach (T to in all.Append(was)) { k.SetTransient(to); k.Changed?.Invoke(); Folds($"{k.Key} {to}", 3); } }
            Turned(Shadows.MaskHoles, 0f, 1f); Turned(Shadows.MaskGraded, 0f, 1f); Turned(Shadows.Mask, 0, 1, -1);
        }

        /// <summary>Panes of a material that is glass, of a see-through picture, a cut-out one and a whole one: they cast by none while glass is drawn,
        /// and by their picture while it is not.</summary>
        private void CastGlass()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            foreach (string of in (string[])["orc_o", "orc_c", "orc_b"]) { Mtr($"{of}_glass", $"texture0 {of}\nparameter float CxTransmission 0.9\n"); MtrFeed.WarmOne($"{of}_glass"); }
            ModelDef m = Model("orc_panes", Quad("orc_o"), Quad("orc_c", 1f), Quad("orc_b", 2f));
            DbId[] all = [Thing(m, new Vector3(20, 10, 0), Still), Thing(m, new Vector3(25, 10, 0), Still), Thing(m, new Vector3(30, 10, 0), ObjFlag.Creature)];
            string[] glass = ["orc_o_glass", "orc_c_glass", "orc_b_glass"];
            Lamp(1, new Vector3(25, 12, 4)); Folds("three, and none of glass", 4);
            foreach (int k in (int[])[1, 2]) { for (int n = 0; n < 3; n++) Wear(PartOf(all[k], n + 1), glass[n]); Folds($"number {k} is of glass", 4); }
            Moves(all[2], new Vector3(0.5f, 0, 0)); Folds("glass that moves", 3);
            CX.Alloy.Glass.Enabled.SetTransient(false); Folds("no glass is drawn", 4); Moves(all[2], new Vector3(0.5f, 0, 0)); Folds("it moves as what it is", 3);
            CX.Alloy.Glass.Enabled.SetTransient(true); Folds("and is again", 4); Gone(all[1]); Folds("one goes", 3);
        }

        /// <summary>From how near a lamp its movers' page is drawn: a lamp that stands, one that is carried, and one that changes from the one to the
        /// other in every state its page can be in.</summary>
        private void CastClose()
        {
            _bakes!.Sizes(4, 16, 16, true);
            DbId man = Hall(3); ModelDef walks = Model("orc_near", Quad("orc_o", 1f));
            void Burns(int id, Vector3 at, bool carried) => Lamp(id, at, 6f, carried);
            Vector3 one = new(6, 6, 3), two = new(24, 6, 3);
            DbId a = Thing(walks, new Vector3(5, 6, 1), ObjFlag.Creature), b = Thing(walks, new Vector3(23, 6, 1), ObjFlag.Creature);
            void Walk() { Moves(a, new Vector3(0, 0.2f, 0)); Moves(b, new Vector3(0, 0.2f, 0)); }
            Burns(1, one, false); Burns(2, two, true); Folds("one stands and one is carried", 5);
            for (int k = 0; k < 3; k++) { Walk(); Fold($"somebody walks by each, {k}"); }
            Folds("they stand", 3);
            foreach (bool carried in (bool[])[true, false])
            {
                string to = carried ? "picked up and put down" : "back in their places";
                Burns(1, one, carried); Burns(2, two, !carried); Folds($"{to} while nobody moves", 3);
                Burns(1, one, !carried); Burns(2, two, carried); Walk(); Folds($"{to} as somebody walks", 3);
            }
            foreach (float skip in (float[])[2f, 0.1f, 0.5f]) { Shadows.Near.SetTransient(skip); Fold($"lamps skip {skip}"); Walk(); Folds($"and somebody walks, skipping {skip}", 3); }
            Shadows.Near.SetTransient(1f); Folds("as before", 4);
            Shadows.DynFull.SetTransient(0);
            for (int k = 0; k < 8; k++) { Burns(2, two, k is 2 or 3 or 6); Burns(1, one, k is 3 or 4); Walk(); Fold($"pages wait for their turn, {k}"); }
            Shadows.DynFull.SetTransient(12);
            for (int k = 0; k < 5; k++) { Burns(1, one + new Vector3(0.3f * k, 0, 0), false); Fold($"it is moved by hand, {k}"); }
            Burns(1, one, false); Folds("and put back", 6);
            Gone(a); Gone(b); Lamps.Clear(); Folds("none", 3);
            DbId[] many = [.. Enumerable.Range(0, 14).Select(k => Thing(walks, new Vector3(k % 7 * 9, k / 7 * 14, 1), ObjFlag.Creature))];
            for (int k = 0; k < 14; k++) Burns(20 + k, new Vector3(1 + k % 7 * 9, 1 + k / 7 * 14, 3), false);
            Folds("fourteen lamps", 5);
            for (int f = 0; f < 10; f++)
            {
                foreach (DbId id in many) Moves(id, new Vector3(0, 0.1f, 0));
                for (int k = 0; k < 14; k++) Burns(20 + k, new Vector3(1 + k % 7 * 9, 1 + k / 7 * 14, 3), (k + f) % 5 == 0);
                Fold($"more pages than a frame bakes, {f}");
            }
            foreach (DbId id in many) Gone(id); Lamps.Clear(); Folds("none again", 3);
            _bakes.Sizes(4, 16, 1, true); Shadows.DynHold.SetTransient(2);
            Burns(1, one, false); Burns(2, two, true); DbId c = Thing(walks, new Vector3(5, 6, 1), ObjFlag.Creature); Folds("one page, by the lamp that stands", 5);
            for (int k = 0; k < 2; k++) { Place(c, new Vector3(23, 6, 1)); Folds($"it goes to the carried one, {k}", 5); Place(c, new Vector3(5, 6, 1)); Folds($"and back, {k}", 5); }
            LampGoes(1); Burns(9, one, true); Folds("another burns there, and is carried", 5);
            Shadows.DynHold.SetTransient(30); Moves(man, new Vector3(0.2f, 0, 0)); Folds("as it was", 3);
        }

        /// <summary>The camera of the shadow slot and of the colour pass.</summary>
        private void Looks(Vector3 eye, Vector3 at) { CasterPass.ForCheck.Sees(eye, at); From(eye, at); }
    }
}
