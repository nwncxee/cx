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
    /// <summary>The rows of <see cref="OrderOracle"/>: its scenes on this oracle's host, staged by <paramref name="by"/>.</summary>
    internal static List<string> OrderRows(Checker check, ExtenderLog log, StringBuilder? said, AlloyRenderer.StagedBy by = AlloyRenderer.StagedBy.Main)
        => Script.OrderRows(check, log, said, by);

    private sealed partial class Script
    {
        internal static List<string> OrderRows(Checker check, ExtenderLog log, StringBuilder? said, AlloyRenderer.StagedBy by)
        {
            var s = new Script { _check = check, _log = log, _said = said, _by = by, _asTheGame = true };
            RunSeats(s.PlayOrders);
            return s._rows;
        }

        private bool _batching;
        /// <summary>What draws the scene that runs, when it is one of <see cref="OrderOracle"/>'s.</summary>
        private AlloyRenderer.OrderForCheck? _draws;

        /// <summary>The scenes of <see cref="OrderOracle"/>, which <see cref="BatchOracle"/> plays too.</summary>
        private void PlayOrders()
        {
            Draws("what a part is", DrawnKinds);
            Draws("each key", EachKey);
            Draws("each way a part changes", DrawnWays);
            Draws("many ways at once", DrawnWaysAtOnce);
            Draws("glass", Glass);
            Draws("much glass", MuchGlass);
            Draws("water", Waters);
            Draws("silhouettes", Silhouettes);
            Draws("levels", LevelsDrawn);
            Draws("a roof opens", RoofOpens);
            Draws("a camera walks", CameraWalks);
            Draws("odd numbers", OddNumbers);
            Draws("handed on", DrawnHandedOn);
            Draws("many passes", ManyPasses);
            Draws("an area ends", DrawnAreaEnds);
            Draws("out and in again", OutAndIn);
            Draws("late", DrawnLate, verts: 60);
            Draws("many", ManyDrawn);
            Draws("many programs", ManyPrograms);
            Draws("a long session", LongDrawn);
            Draws("one thing apart", OneThingApart);
        }

        private void Draws(string name, Action play, int? verts = null)
        {
            void Expect(bool ok, string what) { if (!ok) _check.Expect(false, $"{_by}: {name}, after `{_rows.LastOrDefault()?.Split('\t')[1]}`: {what}"); }
            try
            {
                Seats(name, () => { From(new Vector3(30, -20, 15), new Vector3(30, 10, 0)); play(); }, verts, () =>
                {
                    var stage = new AlloyRenderer.StageForCheck(_by, Expect);
                    _draws = new AlloyRenderer.OrderForCheck(stage, _said != null, Expect) { Batching = _batching };
                    return stage;
                });
            }
            finally { _draws = null; }
        }

        private void DrawRow(string key, string answers)
        {
            if (answers != "-" && !_batching) _rows.Add($"answers\t{key}\t{answers}");
            foreach ((string kind, string at, string what) in _draws!.Rows(_said, key)) _rows.Add($"{kind}\t{at}\t{what}");
        }

        /// <summary>The world, seen from <paramref name="eye"/>, and nothing else.</summary>
        private void From(Vector3 eye, Vector3 at) => Sees(new AlloyRenderer.OrderForCheck.View("the world", _world, eye, at));

        private void Sees(params AlloyRenderer.OrderForCheck.View[] views) { _draws!.Views.Clear(); _draws.Views.AddRange(views); }

        private AlloyRenderer.OrderForCheck.View World => _draws!.Views[0];

        // ---- the scenes ----

        private void DrawnKinds()
        {
            PartTable.WaterForCheck(true);
            ModelDef m = Looks("orc_looks");
            MeshDef lake = Quad("orc_o"); lake.RenderHint = "Water";
            ModelDef wet = Model("orc_lake", lake, Quad("orc_c", 1f));
            DbId[] all = [Thing(m, new Vector3(10, 10, 0)), Thing(m, new Vector3(20, 10, 0), Still), Thing(m, new Vector3(30, 10, 1), TileOf), Thing(wet, new Vector3(35, 12, 0), TileOf),
                          Thing(m, new Vector3(40, 10, 0), ObjFlag.Static | ObjFlag.Sky), Thing(m, new Vector3(50, 10, 0), ObjFlag.Creature | ObjFlag.NoShadow), Thing(m, new Vector3(30, 12, 0), Still, _panel)];
            Folds("eighteen meshes on six kinds of object, one in a panel", 4);
            foreach (DbId id in all) Place(id, SceneDb.ObjPos[id.Index] + new Vector3(3, 0, 0));
            Folds("all move and stand", 4);
            AlloyRenderer.OrderForCheck.View world = World;
            From(world.Eye, new Vector3(30, -90, 0)); Folds("with their back to them", 3);
            Sees(world with { Unlit = true }); Folds("without lights", 2);
            Sees(world with { Flat = true }); Folds("with no depth", 2);
            Sees(world with { Scene = _panel }); Folds("the panel's own", 2);
            Sees(world); AlloyRenderer.StageForCheck.Water = false; Folds("no water", 2); AlloyRenderer.StageForCheck.Water = true;
            foreach ((string what, Action on, Action off) in ((string, Action, Action)[])
                [("blended by distance", static () => Renderer.Oit.SetTransient(0), static () => Renderer.Oit.SetTransient(1)), ("no culling on the card", static () => Renderer.Cull.SetTransient(0), static () => Renderer.Cull.SetTransient(2)),
                 ("no visible set", static () => Renderer.VisList.V = false, static () => Renderer.VisList.V = true), ("every seat asked", static () => Renderer.Poll.V = true, static () => Renderer.Poll.V = false),
                 ("the unlit by handle", static () => AlloyRenderer.OrderForCheck.ByHandle = true, static () => AlloyRenderer.OrderForCheck.ByHandle = false)])
            {
                on(); Folds(what, 3);
                From(world.Eye, new Vector3(0, 10, 0)); Folds($"{what}, looking aside", 2);
                off(); Sees(world); Folds($"{what} no more", 3);
            }
            Renderer.Oit.SetTransient(0); Renderer.Cull.SetTransient(0); Folds("by distance, and no culling on the card", 3);
        }

        /// <summary>Meshes that differ from the one before in one thing a batch is cut on, twice each, and a twin of each on another object.</summary>
        private void EachKey()
        {
            Picture("orc_o"); Picture("orc_two"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            Mtr("orc_two_sided", "texture0 orc_o\ntwosided 1\n"); Mtr("orc_leaves", "texture0 orc_c\nparameter int NWN_ALPHA_MODE 2\n"); Mtr("orc_leaves_both", "texture0 orc_c\nparameter int NWN_ALPHA_MODE 2\ntwosided 1\n");
            Mtr("orc_mapped", "texture0 orc_o\ntexture1 orc_two\n");
            foreach (string s in (string[])["orc_two_sided", "orc_leaves", "orc_leaves_both", "orc_mapped"]) MtrFeed.WarmOne(s);
            Pair("orc_one", "one"); Pair("orc_other", "other");
            (string Tex, string? Mtr)[] looks =
                [("orc_o", null), ("orc_two", null), ("orc_o", "orc_two_sided"), ("orc_o", "orc_one"), ("orc_o", "orc_other"), ("orc_o", "orc_mapped"),
                 ("orc_c", null), ("orc_c", "orc_leaves"), ("orc_c", "orc_leaves_both"), ("orc_c", "orc_one"), ("orc_b", null), ("orc_b", "orc_one"), ("orc_b", "orc_mapped")];
            ModelDef m = Model("orc_keys", [.. looks.SelectMany((l, k) => Enumerable.Range(0, 2).Select(n => { MeshDef q = Quad(l.Tex, k * 0.1f + n * 0.05f); if (l.Mtr != null) q.MaterialName = l.Mtr; return q; }))]);
            var all = new List<DbId> { Thing(m, new Vector3(20, 10, 0), Still), Thing(m, new Vector3(30, 10, 0), ObjFlag.Creature), Thing(m, new Vector3(40, 10, 0), Still) };
            void How(string what, int n)
            {
                Folds(what, n);
                Renderer.Oit.SetTransient(0); Folds($"{what}, by distance", 2); Renderer.Oit.SetTransient(1);
                AlloyRenderer.OrderForCheck.ByHandle = true; Folds($"{what}, the unlit by handle", 2); AlloyRenderer.OrderForCheck.ByHandle = false;
                Renderer.Cull.SetTransient(0); Folds($"{what}, in view alone", 2); Renderer.Cull.SetTransient(2);
            }
            How("each key", 4);
            // what takes a seat with the lights off is drawn unlit until it takes another
            Renderer.Light.V = false; all.Add(Thing(m, new Vector3(35, 14, 0), Still)); all.Add(Thing(m, new Vector3(25, 14, 0))); Folds("two that no light falls on", 2); Renderer.Light.V = true;
            How("and in the light again", 3);
            foreach (DbId id in all) foreach (int p in PartsOf(id)) if (p % 2 == 0) AlloyRenderer.OrderForCheck.Dissolve(p, 0.5f);
            How("every other part dissolves", 3);
            foreach (DbId id in all) { SceneDb.ObjTint[id.Index] = new Vector4(1, 1, 1, 0.5f); SceneDb.Touch(id, Dirty.Material); }
            How("all are half there", 3);
        }

        private void DrawnWays()
        {
            DbId[] all = ThreeToChange();
            Folds("three to change", 4);
            List<(string Name, Action Do, Action Undo)>[] ways = [.. all.Select(Ways)];
            for (int k = 0; k < ways[0].Count; k++)
            {
                foreach (var w in ways) w[k].Do();
                Folds(ways[0][k].Name, 3);
                foreach (var w in ways) w[k].Undo();
                Folds($"{ways[0][k].Name} no more", 2);
            }
            foreach (DbId id in all) MaterialParams.Forget(id);
        }

        /// <summary>Some of a dozen things change in some way each frame, by each of the ways a pass is routed.</summary>
        private void DrawnWaysAtOnce()
        {
            ThreeToChange();
            ModelDef m = SceneDb.ObjModel[Everything().First().Index]!;
            DbId[] all = [.. Enumerable.Range(0, 12).Select(k => Thing(m, new Vector3(k * 6, 12 + k % 3, k % 2), (k % 4) switch { 0 => TileOf, 1 => Still, 2 => ObjFlag.Creature, _ => ObjFlag.None }))];
            Folds("a dozen", 3);
            foreach ((string how, int oit, int cull, bool list) in ((string, int, int, bool)[])[("cached", 1, 2, true), ("by distance", 0, 2, true), ("in view alone", 1, 0, true), ("in view, by distance", 0, 0, true), ("every seat", 1, 0, false)])
            {
                Renderer.Oit.SetTransient(oit); Renderer.Cull.SetTransient(cull); Renderer.VisList.V = list;
                var rng = new Lcg(17);
                List<(string Name, Action Do, Action Undo)>[] ways = [.. all.Select(Ways)];
                var on = new Dictionary<int, int>();
                AsOne(how, () =>
                {
                    for (int f = 0; f < 60; f++)
                    {
                        for (int n = rng.Next(3); n > 0; n--)
                        {
                            int who = rng.Next(all.Length);
                            if (on.Remove(who, out int was)) { ways[who][was].Undo(); continue; }
                            int way = rng.Next(ways[who].Count);
                            on[who] = way; ways[who][way].Do();
                        }
                        Fold($"frame {f}");
                    }
                    foreach ((int who, int way) in on) ways[who][way].Undo();
                    Folds("all as they were", 3);
                });
            }
            Folds("the last of them", 2);
            foreach (DbId id in all) MaterialParams.Forget(id);
        }

        /// <summary>A sheet that blends, one that no layer takes, one on the ground and one that glows.</summary>
        private ModelDef Sheets(string name)
        {
            Picture("orc_b", TexCoverage.Blended); Picture("orc_o"); Picture("orc_leaf", TexCoverage.Blended);
            MeshDef hint = Quad("orc_b", 0.5f); hint.TransparencyHint = 3;
            MeshDef ground = Quad("orc_b", 0.1f, 4f); ground.TransparencyHint = 1; ground.TileFade = 1;
            MeshDef glow = Quad("orc_o", 1f); glow.RenderHint = "additive";
            return Model(name, Quad("orc_b"), hint, ground, glow, Quad("orc_leaf", 2f));
        }

        private void Glass()
        {
            ModelDef m = Sheets("orc_glass");
            void Both(string what, int n = 2)
            {
                Folds($"{what}, order-free", n);
                Renderer.Oit.SetTransient(0); Folds($"{what}, by distance", n); Renderer.Oit.SetTransient(1);
            }
            DbId one = Thing(m, new Vector3(30, 10, 0)); Both("one");
            DbId two = Thing(m, new Vector3(30, 30, 0)), tile = Thing(m, new Vector3(30, 20, 0), TileOf); Both("three, one behind the other");
            From(new Vector3(30, 50, 10), new Vector3(30, 20, 0)); Both("from behind");
            Place(two, new Vector3(30, 10, 0)); Both("two in one place");
            for (int k = 0; k < 6; k++) { Place(k % 2 == 0 ? one : two, new Vector3(30, 10, 0)); Both($"and touched in turn, {k}", 1); }
            Gone(one); one = Thing(m, new Vector3(30, 10, 0)); Both("the first comes again on its seats");
            // two that ride the third sort where it stands
            foreach (DbId id in (DbId[])[one, tile]) { SceneDb.ObjRunRoot[id.Index] = two; SceneDb.Touch(id, Dirty.Tree); }
            Both("they ride the second"); Place(two, new Vector3(30, 40, 0)); Both("which goes");
            foreach (DbId id in (DbId[])[one, two]) { SceneDb.ObjTint[id.Index] = new Vector4(1, 1, 1, 0.5f); SceneDb.Touch(id, Dirty.Material); }
            Both("two are half there");
            Gone(two); Both("it is gone under them");
            foreach (DbId id in (DbId[])[one, tile]) SceneDb.ObjRunRoot[id.Index] = default;
            SceneDb.PartAlpha[PartOf(one)] = 0f; SceneDb.PartAlpha[PartOf(tile)] = 0f; Both("a sheet of each is seen through");
            Renderer.BlendDepth.V = false; AlloyRenderer.RecordsForgottenForCheck(); Both("without the depth of what blends");
            Renderer.BlendDepth.V = true; AlloyRenderer.RecordsForgottenForCheck();
        }

        private void MuchGlass()
        {
            ModelDef m = Sheets("orc_glass");
            var rng = new Lcg(5);
            DbId[] all = [.. Enumerable.Range(0, 60).Select(k => Thing(m, new Vector3(rng.Next(8) * 8, rng.Next(6) * 8, 0), k % 5 == 0 ? TileOf : k % 5 == 1 ? Still : ObjFlag.None))];
            Folds("three hundred sheets, some in one place", 4);
            Renderer.Oit.SetTransient(0); Folds("by distance", 3);
            for (int k = 0; k < 6; k++) { From(new Vector3(30 + 9 * k, -20 + 11 * k, 15), new Vector3(30, 20, 0)); Fold($"by distance, from another place, {k}"); }
            Renderer.Oit.SetTransient(1); Folds("order-free from there", 3);
            foreach (DbId id in all) if (id.Index % 7 == 0) { SceneDb.PartFade[PartOf(id)] = 0.5f; SceneDb.Parts.Mark(PartOf(id), Dirty.Material); }
            Folds("some fade", 3);
            Renderer.Oit.SetTransient(0); Folds("some fade, by distance", 2);
            Renderer.Cull.SetTransient(0); Folds("in view alone", 2); Renderer.Oit.SetTransient(1); Folds("in view alone, order-free", 2);
        }

        private void Waters()
        {
            PartTable.WaterForCheck(true);
            bool fluid = Water.Fluid.V;
            Water.Fluid.V = true;
            Picture("orc_o"); Picture("orc_two"); Picture("orc_c", TexCoverage.Cutout);
            MeshDef Lake(string t, float z) { MeshDef q = Quad(t, z, 8f); q.RenderHint = "Water"; return q; }
            ModelDef m = Model("orc_pool", Lake("orc_o", 0f), Lake("orc_o", 0.5f), Lake("orc_two", 1f), Quad("orc_o", 2f), Quad("orc_c", 3f));
            DbId[] all = [.. Enumerable.Range(0, 4).Select(k => Thing(m, new Vector3(10 + k * 12, 10, 0), k < 3 ? TileOf : ObjFlag.None))];
            Folds("four pools", 4);
            int[] water = [.. all.Select(id => SlotOf(PartOf(id)))], stock = [.. all.Select(id => SlotOf(PartOf(id, 2)))], walls = [.. all.Select(id => SlotOf(PartOf(id, 4)))];
            FluidWater.SetFluidOwnedSlots(water); Folds("the first sheet of each is the fluid's", 3);
            FluidWater.SetFluidOwnedSlots([.. water[..2], .. stock[2..]]); Folds("others are", 3);
            FluidWater.SetWaterfalls([], walls); Folds("the walls are taken for falls", 3);
            Sees(World with { Probe = true, Name = "a probe" }); Folds("what a probe sees of it", 2);
            From(new Vector3(30, -20, 15), new Vector3(30, 10, 0));
            Water.Fluid.V = false; Folds("the fluid is off", 3); Water.Fluid.V = true;
            Renderer.Cull.SetTransient(0); Folds("in view alone", 2); Renderer.VisList.V = false; Folds("every seat", 2); Renderer.VisList.V = true; Renderer.Cull.SetTransient(2);
            Gone(all[0]); all[0] = Thing(m, new Vector3(10, 10, 0), TileOf); Folds("another pool on the seats of the first", 3);
            FluidWater.ClearFluidOwned(); FluidWater.ClearWaterfalls(); Folds("nothing is the fluid's", 3);
            SceneDb.PartFade[PartOf(all[1])] = 0f; SceneDb.Parts.Mark(PartOf(all[1]), Dirty.Material); SceneDb.PartFade[PartOf(all[2])] = 0.5f; SceneDb.Parts.Mark(PartOf(all[2]), Dirty.Material); Folds("one is not explored and one half", 3);
            Water.Fluid.V = fluid;
        }

        private void Silhouettes()
        {
            Picture("orc_o"); Picture("orc_b", TexCoverage.Blended); Picture("orc_c", TexCoverage.Cutout);
            MeshDef glow = Quad("orc_o", 1f); glow.RenderHint = "additive";
            ModelDef m = Model("orc_heard", Quad("orc_o"), Quad("orc_b", 0.5f), glow, Quad("orc_c", 2f));
            DbId x = Thing(m, new Vector3(20, 10, 0), ObjFlag.Creature), sword = Thing(m, new Vector3(21, 10, 0)), y = Thing(m, new Vector3(40, 10, 0), ObjFlag.Creature), still = Thing(m, new Vector3(30, 10, 0), Still);
            (SceneDb.ObjRunRoot[x.Index], SceneDb.ObjRunRoot[sword.Index], SceneDb.ObjRunRoot[y.Index], SceneDb.ObjRunRoot[still.Index]) = (x, x, y, still);
            Folds("two creatures, one with a sword", 3);
            void Fades(DbId id, float a) { SceneDb.ObjTint[id.Index] = new Vector4(1, 1, 1, a); SceneDb.Touch(id, Dirty.Material); }
            Fades(x, 0.5f); Fades(sword, 0.5f); Folds("one is invisible", 2);
            foreach ((string what, Unseen.Look look) in ((string, Unseen.Look)[])[("solid", new(1f, false)), ("glowing", new(1f, true)), ("thin", new(0.5f, false)), ("no look at all", new(0f, false)), ("an odd look", new(float.NaN, true))])
            {
                Unseen.DressForCheck(look);
                foreach ((float amount, bool heads) in ((float, bool)[])[(0.25f, true), (1f, true), (1f, false), (0.25f, false)])
                {
                    SceneDb.ObjUnseen[x.Index] = new Unseen.Dim(amount, heads); SceneDb.ObjUnseen[still.Index] = new Unseen.Dim(amount, heads);
                    Fold($"{what}, {amount} {(heads ? "in" : "out")}");
                }
            }
            Unseen.Undress();
            SceneDb.ObjUnseen[x.Index] = new Unseen.Dim(1f, true); Fades(x, 0.25f); Fades(sword, 0f); Folds("the game fades it out", 2);
            SceneDb.ObjVisible[y.Index] = false; SceneDb.Touch(y, Dirty.Visible); Folds("the other is hidden", 2);
            SceneDb.ObjVisible[y.Index] = true; SceneDb.Touch(y, Dirty.Visible); SceneDb.ObjUnseen[x.Index] = default; SceneDb.ObjUnseen[still.Index] = default; Fades(x, 1f); Fades(sword, 1f); Folds("both are seen", 2);
            Gone(x); Folds("it goes and its sword stays", 2);
        }

        private void LevelsDrawn()
        {
            Picture("orc_o"); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_level", Quad("orc_o"), Quad("orc_b", 1f), Quad("orc_o", 2f));
            DbId[] all = [Thing(m, new Vector3(20, 10, 0)), Thing(m, new Vector3(30, 10, 0), Still), Thing(m, new Vector3(40, 10, 0), TileOf)];
            void Trees(byte a, byte b, byte c) { foreach (DbId id in all) (SceneDb.PartLodTree[PartOf(id)], SceneDb.PartLodTree[PartOf(id, 2)], SceneDb.PartLodTree[PartOf(id, 3)]) = (a, b, c); }
            void Shown(byte level) { foreach (DbId id in all) { SceneDb.ObjLodShown[id.Index] = level; SceneDb.Touch(id, Dirty.Tree); } DbAnim.LodGen++; }
            Trees(1, 2, 3); Folds("each part is of another level", 3);
            foreach (byte level in (byte[])[1, 2, 3, 4, 0]) { Shown(level); Folds($"level {level} is shown", 3); }
            Trees(0, 0, 0); foreach (DbId id in all) SceneDb.Touch(id, Dirty.Tree); Folds("all are of every level", 2);
            TileHlod.StandInForCheck(PartOf(all[2]), true); Folds("one stands in for a block of tiles", 2); TileHlod.StandInForCheck(PartOf(all[2]), false);
            foreach (DbId id in all) { SceneDb.PartMerged[PartOf(id)] = true; SceneDb.Parts.Mark(PartOf(id), Dirty.Visible); } Folds("one of each is drawn by another", 3);
            foreach (DbId id in all) { SceneDb.PartMerged[PartOf(id)] = false; SceneDb.Parts.Mark(PartOf(id), Dirty.Visible); } Folds("and by itself again", 3);
            foreach (int p in PartsOf(all[0])) SceneDb.PartObj[p] = DbId.Make(all[0].Index, all[0].Gen + 1);
            foreach (int p in PartsOf(all[1])) SceneDb.PartObj[p] = DbId.Make(all[1].Index, all[1].Gen + 1);
            Fold("parts of two name an object that is gone");
            foreach (DbId id in all) foreach (int p in PartsOf(id)) SceneDb.PartObj[p] = id;
            Folds("and their own again", 2);
        }

        private void RoofOpens()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            MeshDef unlit = Quad("orc_o", 4f); unlit.RenderHint = "additive";
            ModelDef m = Model("orc_roof", Quad("orc_o", 3f, 9f), Quad("orc_c", 3.5f, 9f), Quad("orc_b", 3.75f, 9f), unlit);
            DbId[] all = [.. Enumerable.Range(0, 9).Select(k => Thing(m, new Vector3(10 + k % 3 * 10, 10 + k / 3 * 10, 0), k == 8 ? ObjFlag.None : k % 2 == 0 ? TileOf : Still))];
            Folds("nine roofs", 4);
            void Open(DbId id, float to) { foreach (int p in PartsOf(id)) AlloyRenderer.OrderForCheck.Dissolve(p, to); }
            Open(all[4], 0.5f); Folds("one opens", 3);
            Open(all[5], 0f); Open(all[8], 0f); Open(all[4], 0.25f); Folds("others do", 3);
            Open(all[4], 1f); Folds("it closes", 3);
            Renderer.Oit.SetTransient(0); Folds("by distance", 2); Renderer.Oit.SetTransient(1);
            Renderer.Cull.SetTransient(0); Folds("in view alone", 2); Renderer.Cull.SetTransient(2);
            foreach (DbId id in all) Open(id, 1f); Folds("all close", 3);
            for (int k = 0; k < 6; k++) { Place(all[0], new Vector3(10, 10, k % 2 * 0.5f)); Fold($"one that stands is moved, {k}"); }
            AsOne("two hundred frames, in which it is let in again", () => Folds("frame", 200));
            Folds("then", 2);
            Place(all[0], new Vector3(10, 10, 1f)); Folds("and it is moved again", 2);
            AsOne("two hundred more", () => { for (int k = 0; k < 200; k++) { if (k % 40 == 0) Place(all[2], new Vector3(30, 10, k % 80 / 80f)); Fold($"frame {k}"); } });
            Folds("then again", 2);
        }

        private void CameraWalks()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_tile", Quad("orc_o", 0f, 10f), Quad("orc_c", 1f, 3f), Quad("orc_b", 2f, 2f)), walker = Model("orc_walker", Quad("orc_o", 1f), Quad("orc_c", 2f));
            for (int k = 0; k < 144; k++) Thing(m, new Vector3(k % 12 * 10, k / 12 * 10, 0), TileOf);
            DbId[] walk = [.. Enumerable.Range(0, 12).Select(k => Thing(walker, new Vector3(k * 10, 55, 0), ObjFlag.Creature))];
            void Turn(string what, int n, float by)
            {
                float at = 0f;
                AsOne(what, () => { for (int k = 0; k < n; k++) { at += by; From(new Vector3(60, 60, 20), new Vector3(60 + 40 * MathF.Cos(at), 60 + 40 * MathF.Sin(at), 0)); Fold($"frame {k}"); } });
                Folds($"{what}, and it stands", 2);
            }
            foreach (int cull in (int[])[2, 0])
            {
                Renderer.Cull.SetTransient(cull);
                string how = cull == 0 ? ", in view alone" : "";
                From(new Vector3(60, -40, 40), new Vector3(60, 60, 0)); Folds($"twelve by twelve{how}", 3);
                From(new Vector3(60, -30, 40), new Vector3(60, 60, 0)); Fold($"ten units on{how}");
                From(new Vector3(60, -27, 40), new Vector3(60, 60, 0)); Fold($"three more{how}");
                From(new Vector3(60, 60, 200), new Vector3(60, 61, 0)); Folds($"from high above{how}", 2);
                From(new Vector3(5, 5, 0.5f), new Vector3(60, 60, 1)); Folds($"from inside a tile{how}", 2);
                Sees(World with { Far = 30f }); Folds($"and near things alone{how}", 2);
                Turn($"it turns slowly{how}", 80, 0.02f);
                Turn($"it turns fast{how}", 20, 0.9f);
            }
            AsOne("they walk", () => { for (int k = 0; k < 70; k++) { foreach (DbId id in walk) Place(id, new Vector3(id.Index % 12 * 10 + k, 55 - k * 0.5f, 0)); Fold($"frame {k}"); } });
            Folds("and stand", 2);
        }

        private void OddNumbers()
        {
            float[] odd = [float.NaN, float.PositiveInfinity, float.NegativeInfinity, -1f, -0f, 2f, 1e-40f, 3e30f];
            ModelDef m = Sheets("orc_odd");
            DbId[] all = [Thing(m, new Vector3(20, 10, 0)), Thing(m, new Vector3(30, 10, 0), Still), Thing(m, new Vector3(40, 10, 0), TileOf), Thing(m, new Vector3(30, 20, 0))];
            Picture("orc_c", TexCoverage.Cutout); ModelDef solid = Model("orc_plain", Quad("orc_o"), Quad("orc_c", 1f));
            DbId[] hard = [Thing(solid, new Vector3(22, 12, 0)), Thing(solid, new Vector3(32, 12, 0), Still), Thing(solid, new Vector3(42, 12, 0), TileOf)];
            Folds("seven", 3);
            void Both(string what) { Fold(what); Renderer.Oit.SetTransient(0); Fold($"{what}, by distance"); Renderer.Oit.SetTransient(1); }
            foreach (float f in odd)
            {
                void Of(string what, Action<int> to, Action<int> back, Dirty d)
                {
                    foreach (DbId id in all.Concat(hard)) { to(PartOf(id)); SceneDb.Parts.Mark(PartOf(id), d); }
                    Both($"{what} {f}");
                    foreach (DbId id in all.Concat(hard)) { back(PartOf(id)); SceneDb.Parts.Mark(PartOf(id), d); }
                }
                Of("alpha", p => SceneDb.PartAlpha[p] = f, static p => SceneDb.PartAlpha[p] = 1f, Dirty.Material);
                Of("fade", p => SceneDb.PartFade[p] = f, static p => SceneDb.PartFade[p] = 1f, Dirty.Material);
                Of("dissolve", p => AlloyRenderer.OrderForCheck.Dissolve(p, f), static p => AlloyRenderer.OrderForCheck.Dissolve(p, 1f), Dirty.Visible);
                foreach (DbId id in all) { SceneDb.ObjTint[id.Index] = new Vector4(1, 1, 1, f); SceneDb.Touch(id, Dirty.Material); } Both($"tint {f}");
                foreach (DbId id in all) { SceneDb.ObjTint[id.Index] = Vector4.One; SceneDb.Touch(id, Dirty.Material); }
                Matrix4x4 was = SceneDb.PartWorld[PartOf(all[0])], root = SceneDb.ObjWorld[all[3].Index], bent = was;
                bent.M41 = f; SceneDb.PartWorld[PartOf(all[0])] = bent; SceneDb.Parts.Mark(PartOf(all[0]), Dirty.Xform);
                SceneDb.ObjRunRoot[all[0].Index] = all[3]; SceneDb.ObjWorld[all[3].Index] = bent; Both($"place {f}");
                (SceneDb.PartWorld[PartOf(all[0])], SceneDb.ObjWorld[all[3].Index], SceneDb.ObjRunRoot[all[0].Index]) = (was, root, default); SceneDb.Parts.Mark(PartOf(all[0]), Dirty.Xform);
                Folds($"without {f}", 2);
                AlloyRenderer.OrderForCheck.View world = World;
                From(world.Eye with { X = f }, world.At); Both($"seen from {f}");
                Renderer.Cull.SetTransient(0); Both($"seen from {f}, in view alone"); Renderer.Cull.SetTransient(2);
                Sees(world); Folds($"seen from where it was after {f}", 2);
            }
        }

        private void DrawnHandedOn()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            ModelDef a = Model("orc_a", Quad("orc_o"), Quad("orc_b", 1f)), b = Model("orc_b2", Quad("orc_c"), Quad("orc_o", 1f)), c = Model("orc_c2", Quad("orc_b"));
            DbId x = Thing(a, new Vector3(20, 10, 0), Still), y = Thing(a, new Vector3(30, 10, 0)), z = Thing(a, new Vector3(40, 10, 0), TileOf);
            Folds("three", 4);
            Gone(x); x = Thing(b, new Vector3(22, 10, 0)); Folds("another kind on the seats of a still one", 3);
            Dropped(y); y = Thing(b, new Vector3(32, 10, 0), Still); Folds("and the other way about", 3);
            Gone(z); z = Thing(c, new Vector3(30, -90, 0), Still); Folds("one that is behind the camera", 3);
            // between the fold and the pass, as a call of the game's in the middle of a frame does it
            void Between(string what, Action act) { FoldOnly(); act(); _draws!.Pass(); Step(what); FrameGoes(); Folds($"{what}, after it", 3); }
            Between("one goes between the fold and the pass", () => Gone(x));
            x = Thing(a, new Vector3(20, 10, 0), Still); Folds("one is back", 3);
            Between("one goes and one comes", () => { Gone(x); x = Thing(b, new Vector3(24, 10, 0)); });
            int hand = SceneDb.ObjPartFirst[y.Index];
            Between("a seat is given by hand", () => { Gone(x); _ = AlloyRenderer.DbSeat(hand, SceneDb.PartRecipe[PartOf(y)]); });
            Between("and taken back", () => AlloyRenderer.DbRelease(hand));
            Between("one is dropped", () => Dropped(y));
            int all = AlloyRenderer.LiveForCheck(AlloyRenderer.MaxOwned - 1);
            y = Thing(a, new Vector3(34, 10, 0)); Folds("one seat is left for two", 2);
            _ = AlloyRenderer.LiveForCheck(all + 1); Thing(c, new Vector3(36, 10, 0)); foreach (int p in PartsOf(y)) SceneDb.TouchPart(p, Dirty.Material); Folds("and there is room again", 3);
        }

        private void ManyPasses()
        {
            ModelDef m = Looks("orc_looks");
            DbId[] all = [Thing(m, new Vector3(20, 10, 0)), Thing(m, new Vector3(30, 10, 0), Still), Thing(m, new Vector3(40, 10, 0), TileOf), Thing(m, new Vector3(0, 0, 0), ObjFlag.Creature, _panel), Thing(m, new Vector3(2, 0, 0), Still, _panel)];
            var world = World;
            Sees(world, new("a portrait", _panel, new Vector3(1, -6, 2), new Vector3(1, 0, 0)));
            Folds("the world and a portrait", 3);
            Sees(new("the mirror", _world, world.Eye with { Z = -15 }, world.At) { Mirror = true }, world); Folds("a mirror before it", 3);
            Sees([.. Enumerable.Range(0, 6).Select(k => new AlloyRenderer.OrderForCheck.View($"face {k}", _world, new Vector3(30, 10, 5), new Vector3(30, 10, 5) + (k switch { 0 => Vector3.UnitX, 1 => -Vector3.UnitX, 2 => Vector3.UnitY, 3 => -Vector3.UnitY, 4 => new Vector3(0, 0.01f, 1), _ => new Vector3(0, 0.01f, -1) })) { Probe = true }), world]);
            Folds("six faces of a probe", 2);
            Sees(world, world with { Name = "again" }, world with { Name = "and again", Eye = new Vector3(30, 40, 9) }); Folds("three of the world", 3);
            foreach (DbId id in all) Place(id, SceneDb.ObjPos[id.Index] + new Vector3(0, 1, 0));
            Folds("all move", 3);
            Sees(world); Folds("the world alone", 3);
        }

        private void DrawnAreaEnds()
        {
            Picture("orc_o"); Picture("orc_slow"); _on.Tex.Files["orc_slow"].Busy = 4; Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_two", Quad("orc_o"), Quad("orc_slow", 1f), Quad("orc_b", 2f)), skin = Skinned("orc_skin");
            var bones = new List<int>();
            void Area(float at)
            {
                for (int k = 0; k < 6; k++) Thing(m, new Vector3(k * 10, at, 0), k % 3 == 0 ? TileOf : k % 3 == 1 ? Still : ObjFlag.None);
                DbId c = Thing(skin, new Vector3(5, at, 0), ObjFlag.Creature);
                int s = AlloyRenderer.DbAllocBone(); bones.Add(s); Pose(s * AlloyRenderer.BoneCount, at, 64); Stands(PartOf(c), s * AlloyRenderer.BoneCount);
            }
            void Bones() { foreach (int s in bones) AlloyRenderer.DbFreeBone(s); bones.Clear(); }
            Area(10); Waits("an area, its pictures on their way", 7);
            Place(Everything().First(), new Vector3(1, 11, 0)); DbFeed.ContextLost(); CX.Alloy.Db.PltColors.ContextLost(); AlloyRenderer.RecordsForgottenForCheck(); Folds("the device lost with a move unread", 3);
            foreach (DbId id in Everything()) if (id.Index % 2 == 0) Gone(id); else Dropped(id);
            Bones(); SceneDb.Scenes.Free(_world); _world = MakeScene(true); From(new Vector3(30, -20, 15), new Vector3(30, 10, 0)); Area(20); AreaClock.Advance();
            Waits("the next area on the same seats in one frame", 6);
            foreach (DbId id in Everything()) Gone(id);
            Bones(); Folds("nothing is left", 2);
            Area(30); AreaClock.Advance(); Folds("and one more", 4);
            Bones(); foreach (DbId id in Everything()) Gone(id);
        }

        private void OutAndIn()
        {
            Picture("orc_o"); Picture("orc_late"); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_two", Quad("orc_o"), Quad("orc_late", 1f), Quad("orc_b", 2f));
            DbId[] all = [.. Enumerable.Range(0, 6).Select(k => Thing(m, new Vector3(k * 10, 10, 0), k % 2 == 0 ? TileOf : Still))];
            Folds("six that stand", 4);
            _on.Tex.Files["orc_late"].Busy = 3; TexRegistry.QueueReset("orc_late"); Waits("a picture is asked again", 6);
            _on.Tex.Put("orc_o", new TexRegistry.OracleFile { Cov = TexCoverage.Cutout }); TexRegistry.QueueReset("orc_o"); Folds("another picture under a name, with holes", 3);
            uint name = AlloyRenderer.DiffuseForCheck(SlotOf(PartOf(all[1])));
            From(World.Eye, new Vector3(30, -90, 0)); Folds("with its back to them", 2);
            AlloyRenderer.NoteOwnedNameRetired(name); Folds("a name is retired out of view", 2);
            From(World.Eye, new Vector3(30, 10, 0)); Folds("and they are seen again", 3);
            foreach (DbId id in all) { SceneDb.ObjFlags[id.Index] ^= ObjFlag.Static; SceneDb.Touch(id, Dirty.Tree); } Folds("they learn to move", 3);
            foreach (DbId id in all) { SceneDb.ObjFlags[id.Index] ^= ObjFlag.Static; SceneDb.Touch(id, Dirty.Tree); } Folds("and stand again", 3);
            foreach (DbId id in all) { SceneDb.ObjScene[id.Index] = _panel; SceneDb.Touch(id, Dirty.Tree); } Folds("they go to a panel", 2);
            foreach (DbId id in all) { SceneDb.ObjScene[id.Index] = _world; SceneDb.Touch(id, Dirty.Tree); } Folds("and come back", 3);
        }

        private void DrawnLate()
        {
            Picture("orc_a");
            ModelDef[] all = [.. Enumerable.Range(0, 17).Select(k => Model($"orc_v{k}", Quad("orc_a", k)))];
            DbId[] who = [.. all.Select((m, k) => Thing(m, new Vector3(k * 4, 10, 0), k % 3 == 0 ? Still : ObjFlag.None))];
            Folds("fifteen meshes fit, seventeen are asked for", 3);
            Gone(who[1]); DrawRecipe.Forget(all[1]); Gone(who[3]); DrawRecipe.Forget(all[3]); Folds("two go with their meshes", 5);
        }

        private void ManyDrawn()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_crowd", Quad("orc_o")), glass = Model("orc_panes", Quad("orc_b"));
            void Spread(DbId of, float y) { foreach (int p in PartsOf(of)) { SceneDb.PartWorld[p] = Matrix4x4.CreateTranslation(p % 60, y + p / 60 % 50, 0); SceneDb.Parts.Mark(p, Dirty.Xform); } }
            DbId still = Crowd(m, 1200, Still), panes = Crowd(glass, 300, Still), moves = Crowd(m, 1500, ObjFlag.None);
            foreach (DbId id in (DbId[])[still, panes, moves]) Spread(id, 0);
            Folds("three thousand", 4);
            From(new Vector3(30, 10, 4), new Vector3(30, 60, 0)); Folds("some behind", 2);
            Dropped(moves); moves = Crowd(m, 2100, ObjFlag.None); Spread(moves, 0); Folds("more movers than the card culls alone", 3);
            From(new Vector3(30, 10, 4), new Vector3(60, 60, 0)); Folds("and the camera turns", 2);
            Dropped(moves); moves = Crowd(m, 10, ObjFlag.None);
            foreach (int p in PartsOf(still)) AlloyRenderer.OrderForCheck.Dissolve(p, 0.5f);
            Folds("more roofs than are kept out for good", 5);
            foreach (int p in PartsOf(still)) AlloyRenderer.OrderForCheck.Dissolve(p, 1f);
            Folds("and closed", 5);
            Dropped(still); Dropped(panes); DbId sky = Crowd(m, 2100, ObjFlag.Static | ObjFlag.Sky), more = Crowd(glass, 2100 - 400, ObjFlag.Static | ObjFlag.Sky);
            Spread(sky, 0); Spread(more, 0); Folds("more still ones that no bucket takes than are listed", 4);
            foreach (DbId id in (DbId[])[sky, more, moves]) Dropped(id);
            Fold("all go");
        }

        /// <summary>Neighbours that nothing but one term tells apart, and still parts that something other than a mark of their own keeps from
        /// the buckets, or ought not to.</summary>
        private void OneThingApart()
        {
            const int Bones = AlloyRenderer.BoneCount;
            Picture("orc_o"); Picture("orc_two"); Picture("orc_c", TexCoverage.Cutout);
            Mtr("orc_leaves", "texture0 orc_c\nparameter int NWN_ALPHA_MODE 2\n"); MtrFeed.WarmOne("orc_leaves");
            MeshDef leaves = Quad("orc_c", 1f); leaves.MaterialName = "orc_leaves";
            ModelDef trunk = Model("orc_tree", Quad("orc_c"), leaves);
            DbId bush = Thing(trunk, new Vector3(22, 10, 0));
            Renderer.Cull.SetTransient(0); Folds("holes, and holes to coverage", 2);
            Renderer.Oit.SetTransient(0); Folds("the same by distance", 1); Renderer.Oit.SetTransient(1); Renderer.Cull.SetTransient(2);
            DbId tree = Thing(trunk, new Vector3(20, 10, 0), Still);
            MeshDef glow = Quad("orc_o", 1f); glow.RenderHint = "additive";
            Renderer.Light.V = false; DbId dark = Thing(Model("orc_dark", Quad("orc_o"), glow), new Vector3(30, 10, 0), TileOf); Folds("a roof without light", 4); Renderer.Light.V = true;
            foreach (float to in (float[])[0.5f, 0f, 1f]) { foreach (int p in PartsOf(dark)) AlloyRenderer.OrderForCheck.Dissolve(p, to); Folds($"which no keyhole cuts, {to}", 2); }
            AsOne("one is asked again, and its object is touched for a hundred and fifty frames", () =>
            {
                SceneDb.Parts.Mark(PartOf(tree), Dirty.Material);
                for (int k = 0; k < 150; k++) { SceneDb.Objects.Mark(tree.Index, Dirty.Text); Fold($"frame {k}"); }
            });
            DbId twig = Thing(trunk, new Vector3(24, 10, 0), Still); Folds("one comes that has all kept anew", 3);
            Gone(twig); Gone(bush); Folds("and goes", 3);
            ModelDef skin = Skinned("orc_skin"), other = Skinned("orc_other"); foreach (NodeDef n in other.Nodes) if (n.Mesh != null) n.Mesh.Textures = ["orc_two", "", "", ""];
            DbId x = Thing(skin, new Vector3(10, 10, 0), ObjFlag.Creature), y = Thing(other, new Vector3(12, 10, 0), ObjFlag.Creature), statue = Thing(skin, new Vector3(14, 10, 0), Still);
            Folds("two with skins and a statue", 3);
            int a = AlloyRenderer.DbAllocBone(), b = AlloyRenderer.DbAllocBone();
            Pose(a * Bones, 1f, Bones); Stands(PartOf(x, 2), a * Bones); Folds("one is posed", 2);
            Pose(b * Bones, 2f, Bones); Stands(PartOf(statue, 2), b * Bones); Folds("so is the statue", 4);
            DbId z = Thing(skin, new Vector3(16, 10, 0), ObjFlag.Creature); Folds("another comes", 2);
            foreach (DbId id in (DbId[])[x, y, z, statue]) Gone(id);
            AlloyRenderer.DbFreeBone(a); AlloyRenderer.DbFreeBone(b); Folds("they go", 2);
        }

        /// <summary>More programs than the packed key has room for, which are ordered digit by digit.</summary>
        private void ManyPrograms()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout);
            const int Pairs = 1200;
            var meshes = new List<MeshDef>();
            for (int k = 0; k < Pairs; k++)
            {
                Mtr($"orc_p{k}", $"customshadervs vs_{k}\ncustomshaderfs fs_{k}\n"); MtrFeed.WarmOne($"orc_p{k}");
                if (k % 100 != 0) { MeshDef unused = Quad("orc_o"); unused.MaterialName = $"orc_p{k}"; _ = DrawRecipe.Intern(Model($"orc_u{k}", unused), 1, false); continue; }
                MeshDef q = Quad(k % 200 == 0 ? "orc_o" : "orc_c", k * 0.01f); q.MaterialName = $"orc_p{k}"; meshes.Add(q);
            }
            Say($"{ContentPrograms.FeatureCount} programs");
            ModelDef m = Model("orc_programs", [.. meshes, Quad("orc_o"), Quad("orc_c", 1f)]);
            DbId x = Thing(m, new Vector3(20, 10, 0), Still), y = Thing(m, new Vector3(30, 10, 0)), z = Thing(m, new Vector3(30, 10, 0), TileOf);
            Folds("three with a dozen programs each", 4);
            Gone(y); Fold("a mover goes"); y = Thing(m, new Vector3(35, 10, 0)); Fold("and comes");
            SceneDb.ObjSeamFlags[z.Index] ^= 1u; SceneDb.Touch(z, Dirty.Material); SceneDb.Touch(x, Dirty.Material); Folds("two are asked again", 2);
        }

        private void LongDrawn()
        {
            PartTable.WaterForCheck(true);
            MeshDef lake = Quad("orc_o", 0f, 6f); lake.RenderHint = "Water";
            ModelDef[] all = [Looks("orc_l0"), Model("orc_l1", Quad("orc_o"), Quad("orc_b", 1f)), Model("orc_l2", Quad("orc_c", 1f), lake), Sheets("orc_l3"), Skinned("orc_l4")];
            var rng = new Lcg(23);
            var live = new List<DbId>();
            Vector3 eye = new(30, -20, 15);
            for (int frame = 0; frame < 700; frame++)
            {
                _on.Tex.Clock.Step(500);
                if (rng.Next(3) == 0) { eye += new Vector3(rng.Next(9) - 4, rng.Next(9) - 4, 0) * (rng.Next(20) == 0 ? 10 : 0.5f); From(eye, new Vector3(30, 30, 0)); }
                if (rng.Next(60) == 0) Renderer.Oit.SetTransient(rng.Next(3) == 0 ? 0 : 1);
                if (rng.Next(90) == 0) Renderer.Cull.SetTransient(rng.Next(3));
                // half of the session is quiet, so that what stands is kept and let go again
                for (int k = frame / 50 % 2 == 0 ? rng.Next(4) : rng.Next(12) == 0 ? 1 : 0; k > 0; k--)
                {
                    int what = rng.Next(16), at = live.Count == 0 ? 0 : rng.Next(live.Count);
                    if (live.Count == 0 || what < 3 && live.Count < 40)
                    {
                        live.Add(Thing(all[rng.Next(all.Length)], new Vector3(rng.Next(60), rng.Next(60), 0), rng.Next(3) switch { 0 => TileOf, 1 => Still, _ => ObjFlag.Creature }, rng.Next(9) == 0 ? _panel : null));
                        continue;
                    }
                    DbId id = live[at];
                    int o = id.Index, p = PartOf(id);
                    switch (what)
                    {
                        case < 5: FluidWater.WetForCheck(o, 0u); FluidWater.BobForCheck(o, 0f, null); if (what == 3) Gone(id); else Dropped(id); live.RemoveAt(at); break;
                        case 5: Place(id, new Vector3(rng.Next(60), rng.Next(60), 0)); break;
                        case 6: SceneDb.ObjTint[o] = new Vector4(1, 1, 1, 0.25f * rng.Next(5)); SceneDb.Touch(id, Dirty.Material); break;
                        case 7: SceneDb.PartFade[p] = 0.25f * rng.Next(5); SceneDb.Parts.Mark(p, Dirty.Material); break;
                        case 8: SceneDb.PartAlpha[p] = 0.25f * rng.Next(5); SceneDb.Parts.Mark(p, Dirty.Material); break;
                        case 9: foreach (int q in PartsOf(id)) AlloyRenderer.OrderForCheck.Dissolve(q, rng.Next(2)); break;
                        case 10: FluidWater.WetForCheck(o, (uint)rng.Next(4) << 6); break;
                        case 11: FluidWater.BobForCheck(o, rng.Next(2) * 0.5f, null); break;
                        case 12: _on.Tex.Put("orc_b", new TexRegistry.OracleFile { Cov = rng.Next(2) == 0 ? TexCoverage.Blended : TexCoverage.Cutout, Busy = rng.Next(3) }); TexRegistry.QueueReset("orc_b"); break;
                        case 13: SceneDb.PartLodTree[p] = (byte)rng.Next(3); SceneDb.ObjLodShown[o] = (byte)rng.Next(3); SceneDb.Touch(id, Dirty.Tree); DbAnim.LodGen++; break;
                        case 14: FluidWater.SetFluidOwnedSlots([.. live.Select(l => SlotOf(PartOf(l, PartsOf(l).Count() > 2 ? 2 : 1))).Where(s => s >= 0 && rng.Next(3) == 0)]); break;
                        default: DrawRecipe.Assign(p, -1); SceneDb.TouchPart(p, Dirty.Material); break;
                    }
                }
                if (frame % 25 == 24) { int f = frame + 1; Fold($"frame {f}"); }
                else AsOne($"frame {frame + 1}", () => Fold("a frame"));
            }
            FluidWater.ClearFluidOwned();
            foreach (DbId id in live) { FluidWater.WetForCheck(id.Index, 0u); FluidWater.BobForCheck(id.Index, 0f, null); }
        }
    }
}
