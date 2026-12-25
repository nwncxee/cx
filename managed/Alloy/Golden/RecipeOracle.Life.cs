using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    private sealed partial class Script
    {
        // ---- the scenes: textures and materials that come late, never, or again ----

        private void TextureLate()
        {
            Picture("orc_diff", TexCoverage.Blended); Picture("orc_n"); Picture("orc_bad"); _on.Tex.Files["orc_bad"].Bad = "not a picture";
            Picture("orc_slow"); _on.Tex.Files["orc_slow"].Busy = 3;
            MeshDef maps = Quad("orc_diff"); maps.RenderHintId = 2; maps.Textures[1] = "orc_n"; maps.Textures[2] = "orc_none";
            ModelDef m = Model("orc_late", maps, Quad("orc_bad"), Quad("orc_none"), Quad("orc_slow"));
            AskAll(m);
            Step("asked for");
            DrawRecipe.Pump(); DrawRecipe.Reclassify();
            Step("a frame in which no worker ran");
            for (int k = 0; k < 4; k++) Frame($"frame {k}");
            Frames(40);
            Step("two seconds later");
            _on.Tex.Put("orc_diff", new TexRegistry.OracleFile { Cov = TexCoverage.Opaque });
            TexRegistry.QueueReset("orc_diff");
            for (int k = 0; k < 3; k++) Frame($"another picture under the name, frame {k}");
            _on.Tex.Files["orc_none"] = new TexRegistry.OracleFile();
            TexRegistry.QueueReset("orc_none");
            Frames(3);
            Step("a file for the name that had none");
        }

        private void TextureRefused()
        {
            Pair("orc_pal", "pal", "texture7 orc_p0\ntexture8 orc_p1\ntexture0 orc_diff\n");
            foreach (string t in (string[])["orc_diff", "orc_p0", "orc_p1", "orc_solid"]) Picture(t, t == "orc_solid" ? TexCoverage.Opaque : TexCoverage.Blended);
            for (int k = 0; k < 70; k++) Picture($"orc_r{k:d2}");
            ModelDef m = Named("orc_refused", "orc_pal"), solid = Model("orc_solid", Quad("orc_solid")), lots = Model("orc_lots", [.. Enumerable.Range(0, 70).Select(static k => Quad($"orc_r{k:d2}", k))]);
            using (var table = new TexRegistry.FullTable())
            {
                AskAll(m); Ask(solid); Seat(DrawRecipe.Intern(solid, 1, false));
                Step("the texture table is full");
                Frames(5);
                Step("and stays full");
                table.Open(1); Frame("one slot opens"); Frame("nothing opens");
                table.Open(2); Frame("two more"); Frame("a frame later");
                table.Open(1); Frame("one more"); Frames(2);
                Step("they are there");
                foreach (NodeDef n in lots.Nodes) if (n.Mesh != null) DrawRecipe.Intern(lots, n.Index, plan: false);
                Step("seventy refused at once");
                ModelDef first = Model("orc_first", Quad("orc_new1")), last = Model("orc_last", Quad("orc_new2"));
                Ask(first); Ask(last); DrawRecipe.Forget(first); Step("one of them goes"); DrawRecipe.Forget(last); Step("and the one that took its place in the list");
                DrawRecipe.Forget(solid);
                table.Open(100); Frame("a hundred open: a frame takes sixty-four"); Frame("the rest");
                Say($"{DrawRecipe.RefusedWorkForCheck}");
                Frames(3);
            }
            Step("the table empty again");
        }

        private void MaterialLate()
        {
            foreach (string t in (string[])["orc_diff", "orc_red"]) Picture(t);
            Mtr("orc_later", "texture0 orc_red\ntwosided 1\nparameter int NWN_ALPHA_MODE 2\nparameter float Roughness 0.5\nsample_framebuffer 2\n");
            Mtr("orc_laterp", "customshadervs vs_l\ncustomshaderfs fs_l\n" + Tint);
            ModelDef m = Named("orc_early", "orc_later", "orc_laterp", "orc_nomtr", "orc_later");
            AskAll(m);
            int p = Seat(DrawRecipe.Intern(m, 1, false));
            Say($"pending {MtrDef.Pending("orc_later")} {MtrDef.Pending("")}");
            Step("asked for before any material was read");
            Frame("the feed reads them"); Frame("they are worked in"); Frame("and stay");
            Say($"pending {MtrDef.Pending("orc_later")} {MtrDef.Pending("orc_nomtr")}");
            DrawRecipe.Assign(p, -1);
            Step("its part goes");
        }

        private void MaterialLocked()
        {
            Picture("orc_diff"); Picture("orc_red");
            Mtr("orc_shut", "texture0 orc_diff\n"); MtrFeed.WarmOne("orc_shut");
            Mtr("orc_shut2", "texture0 orc_diff\n"); MtrFeed.WarmOne("orc_shut2");
            ModelDef m = Named("orc_locked", "orc_shut", "orc_shut2");
            AskAll(m); Frames(2);
            Step("two materials");
            Mtr("orc_shut", "texture0 orc_red\n"); _on.Files.Lock("orc_shut", StandInFiles.Mtr, true); _on.Files.Lock("orc_shut2", StandInFiles.Mtr, true);
            OverrideReset.Apply(new HashSet<string>(StringComparer.OrdinalIgnoreCase) { "orc_shut", "orc_shut2" }, false);
            Say($"{_on.Files.Reads("orc_shut", StandInFiles.Mtr)} reads");
            Step("both reset while their file is locked");
            for (int k = 0; k < 14; k++) Frame();
            Say($"{_on.Files.Reads("orc_shut", StandInFiles.Mtr)} reads"); Step("14 frames");
            Frame(); Say($"{_on.Files.Reads("orc_shut", StandInFiles.Mtr)} reads"); Step("one more");
            _on.Files.Lock("orc_shut", StandInFiles.Mtr, false);
            Frames(16); Say($"{_on.Files.Reads("orc_shut", StandInFiles.Mtr)} reads"); Step("the first is free");
            for (int k = 0; k < 15 * 245; k++) OverrideReset.Tick();
            Say($"{_on.Files.Reads("orc_shut2", StandInFiles.Mtr)} reads"); Step("the second never is");
            _on.Files.Lock("orc_shut2", StandInFiles.Mtr, false);
            for (int k = 0; k < 40; k++) OverrideReset.Tick();
            Say($"{_on.Files.Reads("orc_shut2", StandInFiles.Mtr)} reads"); Step("free after it was given up");
            OverrideReset.Apply(new HashSet<string> { "orc_shut2" }, true);
            Step("and reset again");
        }

        private void ManyLanded()
        {
            Picture("orc_diff", TexCoverage.Cutout);
            Mtr("orc_deep", "twosided 1\n");
            ModelDef m = Named("orc_many", "orc_deep", "orc_other");
            AskAll(m); Frames(3);
            Step("a recipe with a material");
            for (int k = 0; k < 128; k++) DrawRecipe.MaterialLanded($"orc_n{k}");
            Say($"{DrawRecipe.Reclassify()}"); Step("128 names land");
            for (int k = 0; k < 129; k++) DrawRecipe.MaterialLanded($"orc_n{k}");
            Say($"{DrawRecipe.Reclassify()}"); Step("129 names");
            DrawRecipe.MaterialLanded("ORC_DEEP"); DrawRecipe.MaterialLanded("orc_deep"); Say($"{DrawRecipe.Reclassify()}"); Step("its own, twice");
            DrawRecipe.MaterialLanded(null); DrawRecipe.MaterialLanded("orc_deep"); Say($"{DrawRecipe.Reclassify()} {DrawRecipe.Reclassify()}"); Step("no name: all of them");
            Mtr("orc_deep2", "twosided 0\n"); MtrFeed.WarmOne("orc_deep2"); Frame();
            m.Nodes[1].Mesh!.MaterialName = "orc_deep2";
            for (int k = 0; k < 128; k++) DrawRecipe.MaterialLanded($"orc_n{k}");
            Say($"{DrawRecipe.Reclassify()}"); Step("128 names, none of them its own new one");
            for (int k = 0; k < 129; k++) DrawRecipe.MaterialLanded($"orc_n{k}");
            Say($"{DrawRecipe.Reclassify()}"); Step("129 names are all of them");
            var brood = new MeshDef[300];
            for (int k = 0; k < brood.Length; k++) brood[k] = Quad("orc_diff2", k);
            Picture("orc_diff2", TexCoverage.Blended);
            ModelDef lots = Model("orc_brood", brood);
            for (int n = 1; n < lots.Nodes.Length; n++) DrawRecipe.Intern(lots, n, plan: false);
            Frame("300 on one picture"); Frame("it lands and all of them move");
        }

        private void ResetNow(params string[] names) => OverrideReset.Apply(new HashSet<string>(names, StringComparer.OrdinalIgnoreCase), false);

        private void Reset()
        {
            foreach (string t in (string[])["orc_diff", "orc_red", "orc_blue"]) Picture(t, t == "orc_blue" ? TexCoverage.Blended : TexCoverage.Opaque);
            Mtr("orc_skin", "texture0 orc_red\nparameter float Specularity 1\n"); MtrFeed.WarmOne("orc_skin");
            ModelDef m = Named("orc_reset", "orc_skin", "orc_plain", "ORC_SKIN");
            AskAll(m); Over(m, 2, MtrDef.Resolve("orc_skin")); Over(m, 1, null);
            for (int n = 1; n <= 3; n++) Seat(DrawRecipe.Intern(m, n, false));
            Frames(3);
            Step("a material on three recipes");
            Mtr("orc_skin", "texture0 orc_blue\ntransparency 1\ntwosided 1\n"); ResetNow("orc_SKIN"); Step("set to another file");
            Frames(3); Step("its picture lands");
            Mtr("orc_skin", ""); ResetNow("orc_skin"); Step("set to an empty file");
            Mtr("orc_skin", "texture0 orc_red\n"); ResetNow("orc_skin"); Frames(3); Step("set again");
            _on.Files.Remove("orc_skin", StandInFiles.Mtr); ResetNow("orc_skin"); Step("cleared, and there is no such file");
            ResetNow("orc_skin"); Step("cleared twice");
            Mtr("orc_plain", "texture0 orc_blue\n"); ResetNow("orc_plain", "orc_nobody", ""); Frames(3); Step("a file for a name that had none");
            DrawRecipe.Forget(m); Step("the model goes with its parts still there");
            ResetNow("orc_skin", "orc_plain"); Step("reset for nobody");
        }

        private void ResetContent()
        {
            Picture("orc_diff"); Pair("orc_one", "one", Tint);
            ModelDef m = Named("orc_rc", "orc_one", "orc_one");
            AskAll(m); Frames(2);
            int one = DrawRecipe.Feat(DrawRecipe.Intern(m, 1, false));
            ContentPrograms.ParamsForCheck(one, Uniforms());
            ContentPrograms.SelfCheckSettle(one, vsStock: true, cuts: false, setsAlpha: false);
            Frame("a pair with its lanes");
            Mtr("orc_one", "customshadervs vs_one\ncustomshaderfs fs_one\nparameter float fScale 7\n"); ResetNow("orc_one"); Step("other values"); Frame("filled");
            Pair("orc_one", "three", Tint); ResetNow("orc_one"); Step("another pair"); Frame("filled again");
            Mtr("orc_one", "twosided 1\n"); ResetNow("orc_one"); Frame("no pair");
            Pair("orc_one", "one", Tint); ResetNow("orc_one"); Frame("the first pair again");
        }

        // ---- the scenes: slots ----

        private void Eviction()
        {
            Picture("orc_a"); Picture("orc_b");
            ModelDef m = Model("orc_go", Quad("orc_a"), Quad("orc_b")), n = Model("orc_stay", Quad("orc_a"));
            AskAll(m); AskAll(n); Ask(m, 1, plan: true); Over(m, 1, null);
            Frames(3); Step("two models");
            DrawRecipe.Forget(m); Step("one goes");
            DrawRecipe.Forget(m); Step("and goes again");
            AskAll(m); Step("asked for at once");
            Frames(1); Step("a frame"); Frames(1); AskAll(n); Step("two frames");
            DrawRecipe.Forget(n); Frames(3); AskAll(n); Step("gone, three frames, and back on another's slot");
        }

        private void EvictionInUse()
        {
            Picture("orc_a"); Pair("orc_one", "one", Tint);
            ModelDef m = Named("orc_held", "orc_one", "orc_plain");
            AskAll(m);
            int a = DrawRecipe.Intern(m, 1, false), p = Seat(a), q = Seat(a); Frames(2);
            Step("two parts on one recipe");
            DrawRecipe.Forget(m); Step("its model goes");
            DrawRecipe.Forget(m); Step("and goes again");
            Say($"row {DrawRecipe.ContentRowFor(a, default)}");
            DrawRecipe.Assign(p, -1); Step("one lets go");
            AskAll(m); Step("the model is asked for anew");
            ResetNow("orc_one"); Step("a reset reaches the old one too");
            DrawRecipe.Assign(q, DrawRecipe.Intern(m, 1, false)); Step("the other moves over");
            DrawRecipe.Assign(q, DrawRecipe.Intern(m, 2, false)); DrawRecipe.Assign(q, DrawRecipe.Intern(m, 2, false)); Frames(3); Step("and on");
            for (int k = 0; k < 10; k++)
            {
                ModelDef x = Model($"orc_held{k}", Quad("orc_a")); int xp = Seat(Ask(x));
                DrawRecipe.Forget(x); DrawRecipe.Assign(xp, -1);
            }
            Step("ten more, of which the log names some");
        }

        private void Quarantine()
        {
            ModelDef[] all = [.. Enumerable.Range(0, 3).Select(k => Model($"orc_q{k}", Quad("orc_a", k)))];
            foreach (ModelDef m in all) Ask(m);
            for (int k = 0; k < 6; k++)
            {
                DrawRecipe.Forget(all[k % 3]);
                Say($"free {DrawRecipe.Count}"); Ask(all[k % 3]);
                DrawRecipe.Pump();
                Step($"round {k}");
            }
            int f = DrawRecipe.FlagsForCheck(RecipeFlag.Dangly | RecipeFlag.Fades);
            Say($"a slot for a check {f}"); Step("a slot with no model");
            DrawRecipe.ReleaseForCheck(f); DrawRecipe.ReleaseForCheck(f); DrawRecipe.ReleaseForCheck(-1); Step("given back twice");
        }

        private void Full()
        {
            DrawRecipe.CapOverride = 4;
            ModelDef m = Model("orc_six", [.. Enumerable.Range(0, 6).Select(static k => Quad("orc_a", k))]);
            AskAll(m); Say($"{DrawRecipe.InternDynamic(m, 1, 1)} {DrawRecipe.InternHlod(0, 1, default, default)}"); Step("six want four slots");
            Frames(2); Step("nothing is idle");
            DrawRecipe.Forget(m); AskAll(m); Step("gone and asked for at once: all cooling");
            Frames(2); AskAll(m); Step("two frames later");
            DrawRecipe.CapOverride = null; AskAll(m); Step("the table is whole again");
            DrawRecipe.SessionBegins(); DrawRecipe.ResetPeriod(); Step("a session begins");
        }

        private void Cache(string name, int meshes) => _on.Cached.Models[name] = () => Made(name, [.. Enumerable.Range(0, meshes).Select(k => Quad($"{name}_t{k}", k))]);

        private ModelDef Load(string name)
        {
            ModelDef m = ModelCache.Acquire(name, out string? why) ?? throw new InvalidOperationException($"{name}: {why}");
            AskAll(m);
            return m;
        }

        private void Room()
        {
            for (int k = 0; k < 6; k++) Cache($"orc_m{k}", 4);
            DrawRecipe.CapOverride = 16;
            var held = new List<ModelDef>();
            for (int k = 0; k < 3; k++) held.Add(Load($"orc_m{k}"));
            Step("three models of four");
            ModelCache.Release(held[1]); ModelCache.Release(held[0]); Frames(2); Step("two are idle, and there is room");
            held[1] = Load("orc_m3"); Step("a fourth fills the table");
            Frame("the one idle longest makes room"); Frames(2);
            held[0] = Load("orc_m4"); Frame("a fifth"); Frames(2);
            Say($"idle textures {DrawRecipe.IdleModelTextureBytes()}");
            foreach (ModelDef m in held) ModelCache.Release(m);
            Step("all idle");
            Say($"idle textures {DrawRecipe.IdleModelTextureBytes()}");
            DrawRecipe.AreaEdge(); Step("an area's edge");
        }

        private void Area()
        {
            for (int k = 0; k < 4; k++) Cache($"orc_n{k}", 2);
            ContentTable.CapOverride = 8;
            for (int k = 0; k < 4; k++) ModelCache.Release(Load($"orc_n{k}"));
            DrawRecipe.AreaEdge(); Step("an area changes with room everywhere");
            Pair("orc_n3_t0", "np", Tint); Pair("orc_n3_t1", "np", Tint); Pair("orc_n2_t0", "np", Tint); ResetNow("orc_n3_t0", "orc_n3_t1", "orc_n2_t0");
            Step("three of its recipes take rows");
            DrawRecipe.AreaEdge(); Step("too many rows for a quarter of eight");
            ContentTable.CapOverride = null;
        }

        private void MeshLate()
        {
            ModelDef[] all = [.. Enumerable.Range(0, 20).Select(k => Model($"orc_v{k}", Quad("orc_a", k)))];
            foreach (ModelDef m in all) Ask(m);
            Step("fifteen meshes fit, twenty are asked for");
            Frames(2); Step("nothing left the arena");
            DrawRecipe.Forget(all[0]); DrawRecipe.Forget(all[17]);
            for (int k = 0; k < 6; k++) { MeshArena.Pump(); Frame(); }
            Step("one that fitted goes, and one that waited");
            foreach (int k in (int[])[1, 2, 3, 4]) DrawRecipe.Forget(all[k]);
            for (int k = 0; k < 6; k++) { MeshArena.Pump(); Frame(); }
            Step("four more go");
        }

        private void ManyMeshesLate()
        {
            ModelDef[] all = [.. Enumerable.Range(0, 180).Select(k => Model($"orc_w{k}", Quad("orc_a", k)))];
            foreach (ModelDef m in all) Ask(m);
            Step("a hundred meshes fit, eighty wait");
            foreach (ModelDef m in all[..100]) DrawRecipe.Forget(m);
            for (int k = 0; k < 6; k++) { MeshArena.Pump(); Frame($"the hundred go, frame {k}"); }
        }

        private void ModelReload()
        {
            Cache("orc_tree", 2);
            ModelDef old = Load("orc_tree"); int p = Seat(DrawRecipe.Intern(old, 1, false)); Frames(2); Step("a model with a part on it");
            _on.Cached.Models["orc_tree"] = static () => Made("orc_tree", Quad("orc_tree_new"));
            ModelCache.Invalidate("orc_tree"); Step("its file changes");
            ModelDef now = Load("orc_tree"); Say(ReferenceEquals(old, now) ? "the same" : "another"); Step("asked for again");
            DrawRecipe.Assign(p, DrawRecipe.Intern(now, 1, false)); ModelCache.Release(old); Frames(3); Step("the part moves over and the old one goes");
            ModelCache.Release(now);
        }

        // ---- the scenes: rows ----

        /// <summary>A pair whose lanes are known, on <paramref name="n"/> recipes of one model.</summary>
        private (ModelDef Model, int Feat) Filled(int n, string stem = "one", string text = Tint)
        {
            Picture("orc_diff");
            for (int k = 0; k < n; k++) Pair($"orc_{stem}{k}", stem, text);
            ModelDef m = Named($"orc_f{stem}", [.. Enumerable.Range(0, n).Select(k => $"orc_{stem}{k}")]);
            for (int k = 1; k <= n; k++) DrawRecipe.Intern(m, k, plan: false);
            int feat = DrawRecipe.Feat(DrawRecipe.Intern(m, 1, false));
            ContentPrograms.ParamsForCheck(feat, Uniforms());
            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: false, setsAlpha: false);
            return (m, feat);
        }

        private string Snapshot()
        {
            byte[] into = [];
            int n = ContentTable.Snapshot(ref into, out int rows);
            // a palette slot with no picture holds the host's stand-in, which is nobody's to record
            return $"{rows} rows, {n} bytes, {(AlloyRenderer.HandleFor(OwnedTextures.NullTid()) == 0 ? TexRegistry.OracleHost.Digest(Convert.ToHexString(into, 0, n)) : "with a stand-in")}";
        }

        private void MaterialRows()
        {
            (ModelDef m, _) = Filled(3);
            Step("three rows, not filled yet"); Frame("filled"); Say(Snapshot());
            DrawRecipe.Forget(m); Step("all go"); Say(Snapshot());
            Frame("a frame with none");
            (ModelDef two, _) = Filled(2, "two"); Frame("two others"); Say(Snapshot());
            ContentTable.Free(0, DrawRecipe.Intern(two, 2, false)); ContentTable.Free(-1, 77); ContentTable.Free(99999, 0); Step("rows given back by who does not own them");
            Say($"{ContentTable.ObjectRow(DrawRecipe.Intern(two, 1, false), 0)} {ContentTable.TryObjectRow(DrawRecipe.Intern(two, 1, false), 0)}"); Step("the material's own row asked for as an object's");
        }

        private static readonly (string? Name, string? Value, string? Filter)[] Sets =
        [
            ("fScale", "5.000000 1 1 1", ""), ("VTINT", "0.1 0.2 0.3 1", "orc_one0"), ("iMode", "8 9", "ORC_ONE1"), ("nobody", "1", ""), ("fScale", "6", "orc_one1"), ("fScale", "x", ""),
        ];

        /// <summary>An object with no parts: its seat's columns still say what an earlier suite's object had.</summary>
        private DbId Object()
        {
            DbId o = SceneDb.Objects.Alloc();
            SceneDb.ObjPartFirst[o.Index] = SceneDb.ObjPartCount[o.Index] = 0;
            return o;
        }

        private void ObjectRows()
        {
            (ModelDef m, _) = Filled(2);
            int a = DrawRecipe.Intern(m, 1, false), b = DrawRecipe.Intern(m, 2, false);
            DbId x = Object(), y = Object();
            Frame("two materials and two objects");
            void Rows(string step)
            {
                foreach (int r in (int[])[a, b]) foreach (DbId o in (DbId[])[x, y]) Say($"{r},{o.Index}: {DrawRecipe.ContentRowFor(r, o, out bool spilled)}{(spilled ? " spilled" : "")}");
                Frame(step);
            }
            Rows("nothing set");
            foreach ((string? name, string? value, string? filter) in Sets) { MaterialParams.Set(x, name, value, filter, null); Rows($"{name} {value} on {(filter == "" ? "all" : filter)}"); }
            MaterialParams.Set(y, "fScale", "1", "", null);
            Say($"{DrawRecipe.ContentRowFor(a, y, out bool s, allowAlloc: false)}{(s ? " spilled" : "")}"); Rows("the other object too");
            MaterialParams.Set(x, "", "", "orc_one1", null); Rows("one material's values reset");
            MaterialParams.Set(x, "", "", "", null); Rows("all of them");
            MaterialParams.Forget(y); ContentTable.FreeObject(y.Value); ContentTable.FreeObject(0); ContentTable.TouchObject(0); Rows("the other object goes");
            MaterialParams.Set(x, "fScale", "4", "", null); Rows("set once more");
            ResetNow("orc_one0"); Rows("the material is read again under it");
            DrawRecipe.Forget(m); Step("the model goes, its object rows with it");
            MaterialParams.Forget(x); SceneDb.Objects.Free(x); SceneDb.Objects.Free(y);
        }

        private void OddOverrides()
        {
            (ModelDef m, _) = Filled(1, "odd", "parameter float fScale 6\nparameter float fScale 1\nparameter float vTint 1 2 3 4\nparameter int iMode 3\nparameter float fscale 8\nparameter float fFar\n");
            int r = DrawRecipe.Intern(m, 1, false);
            DbId x = Object();
            foreach (string v in (string[])["1 2 3 4 5", "  7\t8  ", "1e3", "0x10", "+5", "-0", ".5", "5.", "1,5", "nan", "inf 1", "3 nan 4", "1e99", "9999999999", "2147483647", "-2147483649", "1 2 x 4", "\u00a03", "٣", "1\u20032", "1f", "--1", "1 2 3", "\v4", "1e-46"])
            {
                foreach (string n in (string[])["fScale", "vTint", "iMode"]) MaterialParams.Set(x, n, v, "", null);
                DrawRecipe.ContentRowFor(r, x);
                Frame($"every uniform set to `{v.Replace("\t", "\\t", StringComparison.Ordinal).Replace("\v", "\\v", StringComparison.Ordinal)}`");
            }
            string longName = new('n', 70), cut = new string('n', 64) + "zz";
            Pair("orc_long", "lng", $"parameter float {longName} 1\n");
            ModelDef l = Named("orc_long", "orc_long"); Ask(l);
            int feat = DrawRecipe.Feat(DrawRecipe.Intern(l, 1, false));
            ContentPrograms.ParamsForCheck(feat, [new(longName, ContentStage.ParamKind.Float, 0)]);
            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: false, setsAlpha: false);
            MaterialParams.Set(x, cut, "2", "", null);
            DrawRecipe.ContentRowFor(DrawRecipe.Intern(l, 1, false), x);
            Frame("a name of 70 characters, matched over 64");
            MaterialParams.Set(x, cut, "3", "orc_longorc_longX", null); DrawRecipe.ContentRowFor(DrawRecipe.Intern(l, 1, false), x); Frame("a filter that differs past 16");
            MaterialParams.Forget(x); SceneDb.Objects.Free(x);
        }

        private void RowsFull()
        {
            (ModelDef m, _) = Filled(3);
            ContentTable.CapOverride = 5;
            DbId[] who = [.. Enumerable.Range(0, 5).Select(_ => Object())];
            foreach (DbId o in who) MaterialParams.Set(o, "fScale", $"{o.Index}", "", null);
            int a = DrawRecipe.Intern(m, 1, false);
            foreach (DbId o in who) Say($"{DrawRecipe.ContentRowFor(a, o, out bool s)}{(s ? " spilled" : "")}");
            Frame("five rows, eight wanted");
            Pair("orc_more", "one", Tint); ModelDef more = Named("orc_more", "orc_more"); int b = Ask(more);
            Say($"{DrawRecipe.ContentRowFor(b, default, out bool sp)}{(sp ? " spilled" : "")} {DrawRecipe.ContentRowFor(b, who[0], out sp)}{(sp ? " spilled" : "")}");
            Say($"room {ContentTable.HasRoom} short {ContentTable.Short(16)}");
            Frame("a material with no row");
            ContentTable.FreeObject(who[0].Value); MaterialParams.Forget(who[0]);
            Say($"{DrawRecipe.ContentRowFor(b, default, out sp, allowAlloc: false)}{(sp ? " spilled" : "")} {DrawRecipe.ContentRowFor(b, default, out sp)}{(sp ? " spilled" : "")}");
            Say($"room {ContentTable.HasRoom} short {ContentTable.Short(16)} {ContentTable.Short(0)}");
            Frame("an object goes and the material has its row");
            ContentTable.CapOverride = 0; Say($"cap {ContentTable.Cap}"); ContentTable.CapOverride = null; Say($"cap {ContentTable.Cap}"); Step("the table is whole again");
            foreach (DbId o in who) { MaterialParams.Forget(o); ContentTable.FreeObject(o.Value); SceneDb.Objects.Free(o); }
        }

        private void RowsGrow()
        {
            (ModelDef m, _) = Filled(1);
            int a = DrawRecipe.Intern(m, 1, false);
            DbId x = Object(); MaterialParams.Set(x, "fScale", "3", "", null);
            for (uint k = 1; k <= 600; k++) ContentTable.ObjectRow(a, 0x7000_0000u + k);
            Frame("600 objects on one material"); Say(Snapshot());
            for (uint k = 1; k <= 600; k += 2) ContentTable.FreeObject(0x7000_0000u + k);
            Step("every other one goes"); Say(Snapshot());
            for (uint k = 1; k <= 100; k++) ContentTable.ObjectRow(a, 0x7100_0000u + k);
            Frame("a hundred more"); Say(Snapshot());
            MaterialParams.Forget(x); SceneDb.Objects.Free(x);
        }

        private void RowInFlight()
        {
            (ModelDef m, _) = Filled(2); Frame("two rows"); Say(Snapshot());
            long version = ContentTable.Version, freed = ContentTable.FreeSerial;
            DrawRecipe.Forget(m); Say($"version +{ContentTable.Version - version} freed +{ContentTable.FreeSerial - freed}"); Say(Snapshot());
            Step("both go after a frame drew them");
            (ModelDef n, _) = Filled(1, "two", "parameter float fScale 77\n"); Say(Snapshot()); Step("another material at once"); Frame("filled"); Say(Snapshot());
        }

        private void Palette()
        {
            foreach (string t in (string[])["orc_p0", "orc_p3", "orc_p3b"]) Picture(t);
            _on.Tex.Files["orc_p3"].Busy = 2;
            Pair("orc_pal", "pal", "texture7 orc_p0\ntexture8 orc_none\ntexture10 orc_p3\n");
            ModelDef m = Named("orc_palette", "orc_pal"); int a = Ask(m);
            DbId x = Object(); MaterialParams.Set(x, "fScale", "3", "", null); DrawRecipe.ContentRowFor(a, x);
            for (int k = 0; k < 4; k++) Frame($"frame {k}");
            Frames(30); Step("the locked one is there");
            Say($"handles {DrawRecipe.PalHandle(a, 0) != 0} {DrawRecipe.PalHandle(a, 1) != 0} {DrawRecipe.PalHandle(a, 3) != 0} {DrawRecipe.PalHandle(a, 4)} {DrawRecipe.PalHandle(-1, 0)}");
            Mtr("orc_pal", "customshadervs vs_pal\ncustomshaderfs fs_pal\ntexture7 orc_p3b\n"); ResetNow("orc_pal"); Frames(3); Step("another palette");
            ContentTable.PalettesMoved(); Frame("told to read them again");
            MaterialParams.Forget(x); ContentTable.FreeObject(x.Value); SceneDb.Objects.Free(x);
        }

        private void DeviceLost()
        {
            (ModelDef m, int feat) = Filled(2); Frames(2); Step("two rows");
            ContentTable.ContextLost(); Step("the device goes"); Frame("another is there");
            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: false, setsAlpha: false); Frame("the pair is built again"); Frame("nothing new");
            ContentTable.FillDue(); Step("the panel's fill has nothing to do");
            ContentPrograms.SelfCheckSettle(feat, vsStock: true, cuts: false, setsAlpha: false); ContentTable.FillDue(); Step("the panel fills first"); Frame("the world after it");
        }

        private void Lanes()
        {
            var text = new System.Text.StringBuilder();
            for (int k = 0; k < 1100; k++) text.Append($"parameter float p{k} {k}\n");
            Pair("orc_wide", "wide", text.ToString()); Pair("orc_none", "none");
            ModelDef m = Named("orc_lanes", "orc_wide", "orc_none"); AskAll(m);
            int wide = DrawRecipe.Feat(DrawRecipe.Intern(m, 1, false)), none = DrawRecipe.Feat(DrawRecipe.Intern(m, 2, false));
            foreach (int n in (int[])[0, 1, 127, 128, 129, 1023, 1024, 1100])
            {
                ContentPrograms.ParamsForCheck(wide, [.. Enumerable.Range(0, n).Select(static k => new ContentStage.Param($"p{k}", ContentStage.ParamKind.Float, k))]);
                ContentPrograms.SelfCheckSettle(wide, vsStock: true, cuts: false, setsAlpha: false);
                ContentPrograms.SelfCheckSettle(none, vsStock: true, cuts: false, setsAlpha: false);
                Frame($"{n} lanes"); Say(Snapshot());
            }
            ContentPrograms.ParamsForCheck(wide, [new("p3", ContentStage.ParamKind.Float, -1), new("p4", ContentStage.ParamKind.Float, 2), new("p5", ContentStage.ParamKind.Float, 2)]);
            ContentPrograms.SelfCheckSettle(wide, vsStock: true, cuts: false, setsAlpha: false);
            Frame("a lane below 0, and two on one lane");
        }

        /// <summary>Eight hundred steps of a small generator over everything above.</summary>
        private void LongSession()
        {
            uint seed = 20241225;
            int Next(int n) { seed = seed * 1664525 + 1013904223; return (int)((seed >> 8) % (uint)n); }
            string[] mtrs = ["orc_s0", "orc_s1", "orc_s2", "orc_s3", "orc_s4", "orc_s5"];
            string[] texts = ["", "twosided 1\n", "transparency 1\ntexture0 orc_ta\n", "texture0 orc_tb\ntexture7 orc_tc\n", "customshadervs vs_a\ncustomshaderfs fs_a\n" + Tint, "customshadervs vs_b\ncustomshaderfs fs_b\ntexture7 orc_tc\n" + Tint];
            foreach (string t in (string[])["orc_ta", "orc_tb", "orc_tc", "orc_diff"]) Picture(t, t == "orc_tb" ? TexCoverage.Blended : TexCoverage.Opaque);
            for (int k = 0; k < mtrs.Length; k++) { Mtr(mtrs[k], texts[k]); MtrFeed.WarmOne(mtrs[k]); }
            var models = new ModelDef[12];
            for (int k = 0; k < models.Length; k++) { MeshDef a = Quad("orc_diff", k), b = Quad("orc_ta", k); a.MaterialName = mtrs[k % 6]; b.MaterialName = mtrs[(k + 1) % 6]; models[k] = Model($"orc_l{k}", a, b); }
            DbId[] who = [.. Enumerable.Range(0, 6).Select(_ => Object())];
            var parts = new List<int>();
            for (int k = 0; k < 24; k++) parts.Add(_on.Part());
            for (int step = 0; step < 800; step++)
            {
                ModelDef m = models[Next(models.Length)]; int node = 1 + Next(2), p = parts[Next(parts.Count)];
                switch (Next(12))
                {
                    case 0 or 1 or 2: DrawRecipe.Assign(p, DrawRecipe.Intern(m, node, false)); break;
                    case 3: DrawRecipe.Assign(p, DrawRecipe.InternOverride(m, node, MtrDef.Resolve(mtrs[Next(6)]), false)); break;
                    case 4: DrawRecipe.Assign(p, -1); break;
                    case 5: DrawRecipe.Forget(m); break;
                    case 6: { int k = Next(6); Mtr(mtrs[k], texts[Next(6)]); ResetNow(mtrs[k]); break; }
                    case 7: MaterialParams.Set(who[Next(6)], "fScale", $"{Next(9)}", "", null); break;
                    case 8: { DbId o = who[Next(6)]; MaterialParams.Forget(o); ContentTable.FreeObject(o.Value); break; }
                    case 9: if (SceneDb.PartRecipe[p] is var r and >= 0) DrawRecipe.ContentRowFor(r, who[Next(6)]); break;
                    default: Frame(); break;
                }
                if (step % 40 == 39) { Say(Snapshot()); Step($"step {step + 1}"); }
            }
            foreach (int p in parts) DrawRecipe.Assign(p, -1);
            foreach (ModelDef m in models) DrawRecipe.Forget(m);
            foreach (DbId o in who) { MaterialParams.Forget(o); ContentTable.FreeObject(o.Value); SceneDb.Objects.Free(o); }
            Frames(4); Say(Snapshot());
        }
    }
}
