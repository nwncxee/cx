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
        // ---- the scenes: what a seat says of its part ----

        /// <summary>A mesh for each thing a seat's words hang on, wearing pictures of each coverage.</summary>
        private ModelDef Looks(string name)
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            Picture("orc_pt", TexCoverage.Blended, "blending punchthrough\n"); Picture("orc_add", TexCoverage.Opaque, "blending additive\n");
            (string, Action<MeshDef>)[] kinds =
            [
                ("orc_o", static _ => { }), ("orc_c", static _ => { }), ("orc_b", static _ => { }), ("orc_pt", static _ => { }), ("orc_add", static _ => { }),
                ("orc_b", static m => m.TransparencyHint = 1), ("orc_b", static m => { m.TransparencyHint = 1; m.TileFade = 1; }), ("orc_o", static m => m.TransparencyHint = 1),
                ("orc_o", static m => m.RenderHint = "additive"), ("orc_o", static m => m.Beaming = true), ("orc_o", static m => m.Shadow = false),
                ("orc_o", static m => m.RotateTexture = true), ("orc_o", static m => m.Render = false), ("", static _ => { }), ("orc_nosuch", static _ => { }),
                ("orc_b", static m => { m.Diffuse = new Vector3(0.5f); m.Ambient = new Vector3(0.25f); }), ("orc_b", static m => m.BMax = new Vector3(4f)),
                ("orc_o", static m => { m.BMin = m.BMax = new Vector3(2f); m.Positions = (Vector3[])[new(2f), new(2f), new(2f), new(2f)]; }),
            ];
            return Model(name, [.. kinds.Select((k, n) => { MeshDef m = Quad(k.Item1, n * 0.25f, 1f + n * 0.1f); k.Item2(m); return m; })]);
        }

        private void Kinds()
        {
            ModelDef m = Looks("orc_looks");
            DbId[] all = [Thing(m, new Vector3(10, 10, 0)), Thing(m, new Vector3(30, 10, 0), Still), Thing(m, new Vector3(50, 10, 1), TileOf),
                          Thing(m, new Vector3(70, 10, 0), ObjFlag.Static | ObjFlag.Sky), Thing(m, new Vector3(90, 10, 0), TileOf | ObjFlag.Border),
                          Thing(m, new Vector3(110, 10, 0), ObjFlag.Creature | ObjFlag.NoShadow)];
            foreach (DbId id in all) SceneDb.ObjTexRotate[id.Index] = (byte)(id.Index & 3);
            Folds("eighteen meshes on six kinds of object", 3);
            Fold("nothing moves");
            foreach (DbId id in all) Place(id, SceneDb.ObjPos[id.Index] + new Vector3(3, 0, 0));
            Fold("all move");
            SceneDb.ObjTexRotate[all[2].Index] = 2; SceneDb.Touch(all[2], Dirty.Texture | Dirty.Material);
            AlloyRenderer.DbReclassified();
            Fold("a tile's texture turned, every seat asked again");
            Renderer.Light.V = false; AlloyRenderer.DbReclassified(); Fold("no light");
            Renderer.Light.V = true; AlloyRenderer.DbReclassified(); Fold("light again");

            NodeKind[] kinds = [NodeKind.TriMesh, NodeKind.Skin, NodeKind.Dangly, NodeKind.AnimMesh, NodeKind.Dummy, NodeKind.Light, NodeKind.Emitter, NodeKind.Aabb];
            ModelDef n = Model("orc_nodes", [.. kinds.Select(static k => k is NodeKind.Dummy or NodeKind.Light or NodeKind.Emitter ? null : Quad("orc_o", (int)k))]);
            for (int k = 0; k < kinds.Length; k++)
            {
                n.Nodes[k + 1].Kind = kinds[k];
                if (kinds[k] == NodeKind.Skin) n.Nodes[k + 1].Skin = Skin();
                if (kinds[k] == NodeKind.Emitter) n.Nodes[k + 1].Emitter = new EmitterDef { Update = "Fountain", Render = "Normal", Blend = "Normal", XGrid = 1, YGrid = 1 };
            }
            Thing(n, new Vector3(10, 30, 0)); Thing(n, new Vector3(20, 30, 0), Still);
            Folds("a node of each kind", 2);
        }

        private void SeatOverrides()
        {
            ModelDef m = Looks("orc_laid"), plain = Model("orc_plain", Quad("orc_o"), Quad("orc_b"));
            DbId x = Thing(m, new Vector3(10, 10, 0), TileOf), y = Thing(plain, new Vector3(12, 10, 0));
            Folds("a tile and a thing", 2);
            foreach ((string name, string value, string filter) in ((string, string, string)[])
                [("Specularity", "0.5", ""), ("Roughness", "0.25", ""), ("cxsnowcover", "0", ""), ("cxsnowcover", "1", ""), ("cxrainwetness", "0", ""), ("cxfootprints", "0", ""),
                 ("cxfootprints", "1", ""), ("cxorm", "1", ""), ("nobody", "1", "")])
            {
                foreach (DbId id in (DbId[])[x, y]) MaterialParams.Set(id, name, value, filter, null);
                Fold($"{name} {value}");
            }
            MaterialParams.Set(x, "", "", "", null); MaterialParams.Forget(y);
            Fold("all reset");
            ObjectTex.SetEnvMap(y, "orc_shine"); Picture("orc_shine"); Folds("an environment map on the thing", 2);
            ObjectTex.SetEnvMap(y, null); Fold("and off");
            foreach (int p in PartsOf(x)) { SceneDb.PartSelfIllum[p] = new Vector3(0.5f, 0, 0); SceneDb.Parts.Mark(p, Dirty.Material); }
            Fold("the tile glows");
            foreach (int p in PartsOf(y)) AlloyRenderer.DbTexDirty(SceneDb.PartSlot[p] < 0 ? 0 : SceneDb.PartSlot[p]);
            Fold("a slot's textures asked again");
            MaterialParams.Set(y, "cxfootprints", "1", "", null); Fold("the thing keeps its footprints");
            Gone(y); MaterialParams.Forget(y); Fold("and goes with them");
        }

        // ---- the scenes: comings and goings ----

        private void OneFrame()
        {
            Picture("orc_o");
            ModelDef a = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f)), b = Model("orc_lit", Quad("orc_o", 2f), null);
            b.Nodes[2].Kind = NodeKind.Light;
            DbId x = Thing(a, new Vector3(10, 10, 0)), y = Thing(a, new Vector3(20, 10, 0), Still), z = Thing(b, new Vector3(30, 10, 0), Still);
            Fold("three");
            Gone(x); x = Thing(b, new Vector3(10, 10, 0));
            Fold("the first destroyed, another on its rows");
            Dropped(x); x = Thing(a, new Vector3(11, 10, 0));
            Fold("destroyed with its parts as they were, another on its rows");
            Dropped(y); Fold("a still one destroyed, nobody after it");
            DbId gone = Thing(a, new Vector3(40, 10, 0)); Gone(gone); Fold("made and destroyed between two folds");
            gone = Thing(a, new Vector3(40, 10, 0)); Dropped(gone); Fold("the same with its parts as they were");
            for (int k = 0; k < 4; k++) { Dropped(z); z = Thing(k % 2 == 0 ? a : b, new Vector3(30 + k, 10, 0), k % 2 == 0 ? ObjFlag.None : Still); }
            Fold("one row through four tenants");
            DbId[] row = [.. Enumerable.Range(0, 4).Select(k => Thing(a, new Vector3(50 + k * 10, 10, 0), k % 2 == 0 ? Still : ObjFlag.None))];
            Fold("four more");
            Dropped(row[1]); Gone(row[3]); row[1] = Thing(b, new Vector3(60, 12, 0)); Dropped(row[0]); row[3] = Thing(a, new Vector3(90, 12, 0), Still); row[0] = Thing(a, new Vector3(50, 12, 0));
            Fold("three go, three come, in turns");
            foreach (int p in PartsOf(row[0])) SceneDb.Parts.Free(SceneDb.Parts.IdAt(p));
            Fold("an object loses its parts and stays");
            foreach (DbId id in row) Gone(id);
            x = Thing(a, new Vector3(110, 10, 0)); y = Thing(a, new Vector3(120, 10, 0)); Fold("two more");
            int run = SceneDb.ObjPartFirst[x.Index], many = SceneDb.ObjPartCount[x.Index];
            SceneDb.Parts.FreeRange(run); Say($"the run is {(SceneDb.Parts.AllocRange(many, out int again) && again == run ? "taken again" : "left")}");
            Fold("a run freed and taken as it was, its object stays");
            int[] left = [.. PartsOf(y)];
            SceneDb.Objects.Free(y); DbId heir = Thing(b, new Vector3(130, 10, 0));
            Say($"on {(heir.Index == y.Index ? "its row" : "another row")}"); Fold("an object goes and leaves its parts, another comes");
            foreach (int p in left) { if (SceneDb.PartMesh[p] >= 0) { MeshArena.Release(SceneDb.PartMesh[p]); SceneDb.PartMesh[p] = -1; } DrawRecipe.Assign(p, -1); }
            SceneDb.Parts.FreeRange(left[0]); Fold("the parts go too");
        }

        private void RunsHandedOn()
        {
            Picture("orc_o");
            ModelDef three = Model("orc_three", Quad("orc_o"), Quad("orc_o", 1f), Quad("orc_o", 2f)), one = Model("orc_one", Quad("orc_o", 3f));
            DbId x = Thing(three, new Vector3(10, 10, 0)), y = Thing(one, new Vector3(20, 10, 0), Still);
            Fold("a tree of four parts and one of two");
            int first = SceneDb.ObjPartFirst[x.Index];
            PartTree.Build(x, one); DbId z = Thing(three, new Vector3(30, 10, 0), Still);
            Say($"the run at {first} is {(SceneDb.ObjPartFirst[z.Index] == first ? "the new one's" : "elsewhere")}");
            Fold("the first shrinks, a newcomer has its run");
            PartTree.Build(z, one); PartTree.Build(x, three);
            Place(x, new Vector3(11, 10, 0)); Place(z, new Vector3(31, 10, 0));
            Fold("and back again");
            PartTree.Build(x, one); PartTree.Build(x, three); PartTree.Build(x, one);
            Fold("built three times in a frame");
            SceneDb.ObjPartCount[z.Index]--; SceneDb.Touch(z, Dirty.Tree); Fold("a run that ends sooner, its parts still there");
            SceneDb.ObjPartCount[z.Index]++; SceneDb.Touch(z, Dirty.Tree); Fold("and as long as before");
            PartTree.Free(y); Fold("a tree given up, the object stays");
            PartTree.Build(y, three); Place(y, new Vector3(21, 10, 0)); Fold("and one built again");
        }

        private void ScenesMove()
        {
            Picture("orc_o");
            ModelDef a = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f));
            DbId x = Thing(a, new Vector3(10, 10, 0)), y = Thing(a, new Vector3(20, 10, 0), Still, _panel), z = Thing(a, new Vector3(30, 10, 0), scene: default(DbId));
            Fold("one in the world, one in a panel, one nowhere");
            void To(DbId id, DbId scene, Dirty mark = Dirty.Visible) { SceneDb.ObjScene[id.Index] = scene; SceneDb.Touch(id, mark); }
            To(x, _panel); To(y, _world); Fold("they change places");
            To(x, _world, Dirty.Xform); To(z, _panel, Dirty.Tree); Fold("back, and the third into the panel");
            To(x, _panel); To(x, _world); Fold("there and back in a frame");
            To(x, default); Fold("out of every scene");
            To(x, _world, Dirty.Anim); Fold("in again, told as a pose");
            To(x, _panel, Dirty.Anim); Fold("into the panel, told as a pose");
            To(x, _world, Dirty.Anim); Fold("and back");
            DbId second = MakeScene(true);
            To(x, second); Fold("into a second world");
            SceneDb.Scenes.Free(second); SceneDb.Touch(x, Dirty.Xform); Fold("which goes");
            DbId heir = MakeScene(false);
            Say($"the panel on its row is {heir.Index}.{heir.Gen}"); To(x, heir); Fold("a panel on its row takes it");
            Gone(x); x = Thing(a, new Vector3(12, 10, 0)); Fold("destroyed there, another in the world on its row");
            Dropped(y); y = Thing(a, new Vector3(20, 12, 0), scene: _panel); Fold("the same the other way");
        }

        // ---- the scenes: what a seat was written from, moving under it ----

        private void RecipesMove()
        {
            Picture("orc_o"); Picture("orc_c", TexCoverage.Cutout); Picture("orc_b", TexCoverage.Blended);
            Mtr("orc_soft", "texture0 orc_b\ntransparency 1\ntwosided 1\n"); Mtr("orc_hard", "texture0 orc_c\nparameter float Specularity 1\n");
            foreach (string s in (string[])["orc_soft", "orc_hard"]) MtrFeed.WarmOne(s);
            ModelDef m = Model("orc_worn", Quad("orc_o"), Quad("orc_o", 1f));
            DbId x = Thing(m, new Vector3(10, 10, 0)), y = Thing(m, new Vector3(20, 10, 0), Still), z = Thing(m, new Vector3(30, 10, 0), TileOf);
            Folds("three of one model", 2);
            void Wear(DbId id, string? mtr)
            {
                int p = PartOf(id);
                ObjectTex.ApplyPartMaterial(p, SceneDb.PartMeshDef[p]!, mtr != null, mtr == null ? null : MtrDef.Resolve(mtr));
                SceneDb.TouchPart(p, Dirty.Material);
            }
            Wear(x, "orc_soft"); Wear(z, "orc_hard"); Folds("two put another material on", 2);
            Wear(x, "orc_hard"); Wear(z, "orc_soft"); Wear(z, null); Fold("one changes again, one takes it off");
            int bone = AlloyRenderer.BoneForCheck(SceneDb.PartSlot[PartOf(y)]);
            SceneDb.Parts.Mark(PartOf(y), Dirty.Anim); Fold($"the still one stands on bones {bone}");
            Wear(y, "orc_soft"); Fold("and changes its recipe: the bones go back");
            Say($"the next bones are {AlloyRenderer.BoneForCheck(SceneDb.PartSlot[PartOf(x)])}"); SceneDb.Parts.Mark(PartOf(x), Dirty.Anim); Fold("on another seat");
            Mtr("orc_hard", "texture0 orc_b\ntransparency 1\n"); ResetNow("orc_hard"); PartTree.Refold(["orc_hard"]); Folds("the material's file is another", 3);
            int d = DrawRecipe.InternDynamic(m, 1, 1);
            DrawRecipe.Assign(PartOf(x), d); SceneDb.TouchPart(PartOf(x), Dirty.Material); Fold("a recipe of its own");
            Wear(x, "orc_soft"); Fold("written in place");
            DrawRecipe.Assign(PartOf(x), -1); DrawRecipe.RetireDynamic(DrawRecipe.IdOf(d)); SceneDb.TouchPart(PartOf(x), Dirty.Material); Fold("and given back");
            DrawRecipe.Forget(m); SceneDb.Touch(y, Dirty.Material | Dirty.Visible); Fold("the model's recipes go with seats on them");
            foreach (DbId id in (DbId[])[x, y, z]) foreach (int p in PartsOf(id)) { DrawRecipe.Assign(p, -1); SceneDb.TouchPart(p, Dirty.Material); }
            Folds("asked for anew", 2);
            SceneDb.PartModel[PartOf(z)] = null; DrawRecipe.Assign(PartOf(z), -1); SceneDb.TouchPart(PartOf(z), Dirty.Material); Fold("a part with no model any more");
        }

        private void TexturesMove()
        {
            Picture("orc_diff", TexCoverage.Blended); _on.Tex.Files["orc_diff"].Busy = 2;
            ModelDef m = Model("orc_dressed", Quad("orc_diff"), Quad("orc_none"));
            DbId x = Thing(m, new Vector3(10, 10, 0)), y = Thing(m, new Vector3(20, 10, 0), Still);
            Folds("a picture that comes late, a name with none", 5);
            _on.Tex.Put("orc_diff", new TexRegistry.OracleFile { Cov = TexCoverage.Opaque }); TexRegistry.QueueReset("orc_diff"); Folds("another picture under the name", 3);
            _on.Tex.Files["orc_none"] = new TexRegistry.OracleFile { Cov = TexCoverage.Cutout }; TexRegistry.QueueReset("orc_none"); Folds("a file for the name that had none", 3);
            Picture("orc_other", TexCoverage.Blended); Picture("orc_plt");
            Say($"{ObjectTex.Replace(x, "orc_diff", "orc_other")}"); Folds("one of them wears another", 3);
            Say($"{ObjectTex.Replace(y, "orc_diff", "orc_plt", rows: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], kind: TexKind.Plt)}"); Folds("the other a palette", 3);
            CX.Alloy.Db.PltColors.SetRows(y, [9, 8, 7]); Folds("and other rows of it", 2);
            AlloyRenderer.DbReclassifiedPlt(); Fold("the palettes asked again");
            Say($"{ObjectTex.Restore(x)} {ObjectTex.Restore(y)}"); Folds("both put back", 2);
            using (var table = new TexRegistry.FullTable())
            {
                Picture("orc_shut", TexCoverage.Blended); ModelDef shut = Model("orc_refused", Quad("orc_shut"));
                DbId z = Thing(shut, new Vector3(30, 10, 0)), z2 = Thing(shut, new Vector3(40, 10, 0));
                Folds("a picture the full table refuses", 2);
                Dropped(x); x = Thing(m, new Vector3(11, 10, 0)); Fold("a newcomer meanwhile");
                table.Open(1); Folds("a slot opens", 3);
                Gone(z); Gone(z2);
            }
        }

        private void PairsMove()
        {
            Picture("orc_diff", TexCoverage.Blended);
            Pair("orc_one", "one", Tint); Pair("orc_two", "two", Tint);
            MeshDef sheet = Quad("orc_diff"); sheet.TransparencyHint = 1; sheet.MaterialName = "orc_one";
            MeshDef other = Quad("orc_diff", 1f); other.MaterialName = "orc_two";
            ModelDef m = Model("orc_paired", sheet, other);
            DbId x = Thing(m, new Vector3(10, 10, 0), TileOf), y = Thing(m, new Vector3(20, 10, 0));
            Folds("two pairs nobody built yet, on a sheet and on a body", 2);
            int one = DrawRecipe.Feat(DrawRecipe.Intern(m, 1, false)), two = DrawRecipe.Feat(DrawRecipe.Intern(m, 2, false));
            foreach (int f in (int[])[one, two]) ContentPrograms.ParamsForCheck(f, Uniforms());
            void Settles(string what, int feat, bool stock, bool cuts, bool alpha, bool failed = false, bool surface = false)
            {
                ContentPrograms.SelfCheckSettle(feat, vsStock: stock, cuts: cuts, setsAlpha: alpha, failed: failed, surfaceOnly: surface);
                Fold(what);
            }
            Settles("the first leaves the sheet as it is", one, true, false, false);
            Settles("the second cuts", two, true, true, false);
            Settles("the first writes its alpha", one, true, false, true);
            Settles("as a surface only", one, true, true, true, surface: true);
            Settles("the first moves the mesh", one, false, false, false);
            Settles("the second failed", two, true, false, false, failed: true);
            MaterialParams.Set(y, "fScale", "5", "", null); Fold("an object's own value");
            MaterialParams.Set(y, "fScale", "6", "orc_two", null); Fold("another on one of its materials");
            MaterialParams.Set(y, "", "", "", null); Fold("both reset");
            Mtr("orc_one", "twosided 1\n"); ResetNow("orc_one"); PartTree.Refold(["orc_one"]); Folds("the first pair's material is plain now", 2);
        }

        // ---- the scenes: refusals and what is asked again ----

        private void MeshesLate()
        {
            Picture("orc_a");
            ModelDef[] all = [.. Enumerable.Range(0, 20).Select(k => Model($"orc_v{k}", Quad("orc_a", k)))];
            DbId[] who = [.. all.Select((m, k) => Thing(m, new Vector3(k * 5, 10, 0), k % 3 == 0 ? Still : ObjFlag.None))];
            Folds("fifteen meshes fit, twenty are asked for", 2);
            Place(who[18], new Vector3(91, 10, 0)); Fold("one that waits moves");
            Dropped(who[19]); Fold("one that waits goes");
            Dropped(who[17]); who[17] = Thing(all[17], new Vector3(86, 10, 0), Still); Fold("one that waits goes, its like on its rows");
            Gone(who[16]); who[16] = Thing(all[0], new Vector3(80, 10, 0)); Fold("one that waits goes, one that need not wait on its rows");
            SceneDb.ObjScene[who[15].Index] = _panel; SceneDb.Touch(who[15], Dirty.Visible | Dirty.Tree); Fold("one that waits leaves for a panel");
            void Leaves(int k) { Gone(who[k]); DrawRecipe.Forget(all[k]); }
            Leaves(1); Leaves(2); Folds("two that fitted go with their meshes", 5);
            foreach (int k in (int[])[3, 4, 5, 6]) Leaves(k);
            Folds("four more", 5);
        }

        private void RowsShort()
        {
            (ModelDef m, _) = Filled(2);
            ContentTable.CapOverride = 4;
            DbId[] who = [.. Enumerable.Range(0, 4).Select(k => Thing(m, new Vector3(10 + k * 10, 10, 0), k % 2 == 0 ? ObjFlag.None : Still))];
            Folds("two materials, four objects, four rows", 2);
            foreach (DbId id in who) MaterialParams.Set(id, "fScale", $"{id.Index}", "", null);
            Folds("each object wants two of its own", 2);
            MaterialParams.Forget(who[0]); Folds("one lets go", 2);
            Dropped(who[1]); Fold("one that has a row or waits for one goes");
            who[1] = Thing(m, new Vector3(20, 12, 0)); Fold("and comes back with nothing of its own");
            (ModelDef two, _) = Filled(1, "two"); DbId z = Thing(two, new Vector3(60, 10, 0)); Folds("a material comes with no row left", 2);
            ContentTable.CapOverride = null; Folds("the table is whole again", 2);
            foreach (DbId id in (DbId[])[.. who, z]) MaterialParams.Forget(id);
            Fold("nobody wants one of his own");
        }

        private void Casts()
        {
            Picture("orc_o"); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_shade", Quad("orc_o"), Quad("orc_b", 1f), Quad("orc_o", 2f));
            DbId x = Thing(m, new Vector3(10, 10, 0)), y = Thing(m, new Vector3(20, 10, 0), Still), z = Thing(m, new Vector3(30, 10, 0), Still | ObjFlag.NoShadow);
            Folds("three, one casts nothing", 2);
            void Told(string what, DbId id, Dirty mark, Action<int> write) { write(id.Index); SceneDb.Touch(id, mark); Fold(what); }
            void Part(string what, int p, Dirty mark, Action<int> write) { write(p); SceneDb.Parts.Mark(p, mark); Fold(what); }
            Told("hidden", x, Dirty.Visible, static o => SceneDb.ObjVisible[o] = false);
            Told("the still one hidden", y, Dirty.Visible, static o => SceneDb.ObjVisible[o] = false);
            Told("shown", x, Dirty.Visible, static o => SceneDb.ObjVisible[o] = true);
            Told("the still one shown and moved", y, Dirty.Visible | Dirty.Xform, static o => SceneDb.ObjVisible[o] = true);
            Told("half seen through", x, Dirty.Material, static o => SceneDb.ObjTint[o] = new Vector4(1, 1, 1, 0.5f));
            Told("not there at all", x, Dirty.Material, static o => SceneDb.ObjTint[o] = new Vector4(1, 0.5f, 1, 0f));
            Told("as it was", x, Dirty.Material, static o => SceneDb.ObjTint[o] = Vector4.One);
            Part("a part off", PartOf(x), Dirty.Visible, static p => SceneDb.PartEnabled[p] = false);
            Part("and on", PartOf(x), Dirty.Visible, static p => SceneDb.PartEnabled[p] = true);
            Part("a part fades", PartOf(y), Dirty.Material, static p => SceneDb.PartFade[p] = 0.5f);
            Part("a part half there", PartOf(y, 3), Dirty.Material, static p => SceneDb.PartAlpha[p] = 0.25f);
            Part("a part not found yet", PartOf(y), Dirty.Material, static p => { SceneDb.PartFade[p] = 1f; SceneDb.PartReveal[p] = 0f; });
            Part("a part of an alternate tree", PartOf(x, 2), Dirty.Tree, static p => SceneDb.PartLodTree[p] = 1);
            Told("the alternate shown", x, Dirty.Tree, static o => SceneDb.ObjLodShown[o] = 1);
            Part("a part deformed only", PartOf(x), Dirty.Deform, static _ => { });
            Part("a part of a dead object marked", PartOf(z), Dirty.Xform, static _ => { });
            Shadows.FlipCollect.V = true;
            Told("each flip collects: hidden", x, Dirty.Visible, static o => SceneDb.ObjVisible[o] = false);
            Told("each flip collects: shown", x, Dirty.Visible, static o => SceneDb.ObjVisible[o] = true);
        }

        private void LevelsAndBones()
        {
            Picture("orc_o");
            ModelDef m = Model("orc_level", Quad("orc_o"), Quad("orc_o", 1f, 3f));
            DbId x = Thing(m, new Vector3(10, 10, 0), Still), y = Thing(m, new Vector3(20, 10, 0), ObjFlag.Creature), z = Thing(m, new Vector3(30, 10, 0));
            Place(z, new Vector3(30, 10, 0), 0.5f);
            Fold("three");
            int Slot(DbId id, int k = 1) => SceneDb.PartSlot[PartOf(id, k)];
            AlloyRenderer.SetSlotHlod(Slot(x), 3f); AlloyRenderer.SetSlotHlod(Slot(x), 3f); AlloyRenderer.SetSlotHlod(Slot(y, 2), -2f); AlloyRenderer.SetSlotHlod(-1, 1f);
            Fold("two seats belong to a block of tiles");
            Place(x, new Vector3(12, 10, 0)); Fold("one of them moves");
            Gone(x); Fold("and goes"); x = Thing(m, new Vector3(10, 12, 0), Still); Fold("its seat has another tenant");
            foreach (DbId id in (DbId[])[x, y, z]) Say($"bones {AlloyRenderer.BoneForCheck(Slot(id))}");
            foreach (DbId id in (DbId[])[x, y, z]) SceneDb.Parts.Mark(PartOf(id), Dirty.Anim);
            Fold("three on bones");
            Dropped(y); Fold("the middle one goes"); y = Thing(m, new Vector3(20, 12, 0)); Fold("another on its seat stands on none");
            Say($"bones {AlloyRenderer.BoneForCheck(Slot(y))}"); Gone(z); Gone(y); Fold("two go");
            SceneDb.ObjSphere[x.Index] = default; SceneDb.Touch(x, Dirty.Xform); Fold("a still one with no size");
            Place(x, new Vector3(10, 14, 0)); Fold("and with one");
        }

        private void BadRanges()
        {
            Picture("orc_o");
            ModelDef m = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f));
            DbId x = Thing(m, new Vector3(10, 10, 0)), y = Thing(m, new Vector3(20, 10, 0));
            Fold("two");
            int o = x.Index, first = SceneDb.ObjPartFirst[o], n = SceneDb.ObjPartCount[o];
            foreach ((int f, int c) in ((int, int)[])[(SceneDb.MaxParts - 1, 8), (-5, 3), (first, -1), (int.MaxValue, 2), (first, int.MaxValue), (0, 0)])
            {
                (SceneDb.ObjPartFirst[o], SceneDb.ObjPartCount[o]) = (f, c);
                SceneDb.Touch(x, Dirty.Tree);
                Fold($"a run of {c} at {f}");
            }
            (SceneDb.ObjPartFirst[o], SceneDb.ObjPartCount[o]) = (first, n); SceneDb.Touch(x, Dirty.Tree); Fold("the run put right");
            foreach (int p in PartsOf(y)) SceneDb.PartObj[p] = DbId.Make(y.Index, y.Gen + 1);
            SceneDb.Touch(y, Dirty.Material); Fold("parts that name a dead object");
            foreach (int p in PartsOf(y)) SceneDb.PartObj[p] = y;
            SceneDb.Touch(y, Dirty.Material); Fold("and their own again");
        }

        private void SeatEdges()
        {
            Picture("orc_o"); Picture("orc_slow"); _on.Tex.Files["orc_slow"].Busy = 4;
            ModelDef m = Model("orc_two", Quad("orc_o"), Quad("orc_slow", 1f));
            for (int k = 0; k < 6; k++) Thing(m, new Vector3(k * 10, 10, 0), k % 2 == 0 ? TileOf : ObjFlag.None, k == 5 ? _panel : null);
            Fold("an area, its pictures on their way");
            Place(Everything().First(), new Vector3(1, 11, 0)); DbFeed.ContextLost(); Folds("the device lost with a move unread", 2);
            DbFeed.ContextLost(); foreach (DbId id in Everything().Take(3)) Dropped(id); Thing(m, new Vector3(3, 10, 0)); Fold("lost again while three go and one comes");
            DbId old = _world;
            foreach (DbId id in Everything()) if (SceneDb.ObjScene[id.Index].Value == old.Value) { if (id.Index % 2 == 0) Gone(id); else Dropped(id); }
            SceneDb.Scenes.Free(old); _world = MakeScene(true);
            for (int k = 0; k < 4; k++) Thing(m, new Vector3(k * 10, 20, 0), TileOf);
            Folds("the next area on the same rows in one frame", 2);
            DbFeed.ModuleEdge(null); Thing(m, new Vector3(50, 20, 0)); Folds("the module changes under it", 3);
            foreach (DbId id in Everything()) Gone(id);
            DrawRecipe.AreaEdge(); Thing(m, new Vector3(50, 20, 0), Still); Folds("all of it gone, the recipes swept, one more", 2);
        }

        // ---- the scenes: what is full ----

        /// <summary>Parts of one object with one recipe, their rows written by hand: a tree of that many nodes takes too long.</summary>
        private DbId Crowd(ModelDef m, int count, ObjFlag flags)
        {
            DbId id = SceneDb.Objects.Alloc();
            int o = id.Index, recipe = DrawRecipe.Intern(m, 1, plan: false);
            DbFeed.InitObject(o);
            (SceneDb.ObjModel[o], SceneDb.ObjScene[o], SceneDb.ObjFlags[o]) = (m, _world, flags);
            SceneDb.ObjSphere[o] = new Vector4(10, 10, 0, 1);
            if (!SceneDb.Parts.AllocRange(count, out int first)) throw new InvalidOperationException($"no run of {count} parts");
            (SceneDb.ObjPartFirst[o], SceneDb.ObjPartCount[o]) = (first, count);
            for (int p = first; p < first + count; p++)
            {
                DbFeed.InitPart(p);
                (SceneDb.PartObj[p], SceneDb.PartModel[p], SceneDb.PartNode[p]) = (id, m, 1);
                (SceneDb.PartWorld[p], SceneDb.PartEnabled[p]) = (Matrix4x4.Identity, true);
                DrawRecipe.Assign(p, recipe);
            }
            return id;
        }

        private void NoSeatLeft()
        {
            Picture("orc_o");
            ModelDef m = Model("orc_crowd", Quad("orc_o"));
            const int All = AlloyRenderer.MaxOwned, Run = 1 << 14;
            var held = new List<DbId>();
            for (int k = 0; k < All / Run; k++) held.Add(Crowd(m, Run, k % 2 == 0 ? Still : ObjFlag.None));
            for (int left = All - held.Count * Run, n = Run; n > 0; n >>= 1) if ((left & n) != 0) held.Add(Crowd(m, n, Still));
            DbId late = Thing(m, new Vector3(10, 10, 0)), later = Thing(m, new Vector3(20, 10, 0), Still);
            Fold("as many parts as there are seats, and two more");
            Say($"the late ones sit at {SceneDb.PartSlot[PartOf(late)]} and {SceneDb.PartSlot[PartOf(later)]}");
            Gone(held[^1]); held.RemoveAt(held.Count - 1); Fold("some go, nobody is asked again");
            SceneDb.Touch(late, Dirty.Material); Fold("one of the two asks");
            foreach (DbId id in held) Dropped(id);
            Say($"{SceneDb.PartSlot[PartOf(late)] >= 0} {SceneDb.PartSlot[PartOf(later)] >= 0}"); Fold("the crowd goes");
            Thing(m, new Vector3(30, 10, 0)); Fold("and one comes");
        }

        private void TooManyWaiting()
        {
            Picture("orc_o");
            ModelDef fits = Model("orc_fits", Quad("orc_o"), Quad("orc_o", 1f)), waits = Model("orc_waits", Quad("orc_o", 2f));
            DbId x = Thing(fits, new Vector3(5, 5, 0));
            Fold("a model that fills the arena");
            DbId many = Crowd(waits, DbFeed.MaxRetry, Still), more = Crowd(waits, 5, ObjFlag.None);
            Folds("as many wait as can, and five more", 2);
            Gone(x); DrawRecipe.Forget(fits); Folds("the arena has room", 5);
            int Unstaged(DbId id) => PartsOf(id).Count(static p => !AlloyRenderer.StagedForCheck(SceneDb.PartSlot[p]));
            Say($"of the many {Unstaged(many)} were never staged, of the five {Unstaged(more)}"); Fold("who is drawn");
            SceneDb.Touch(more, Dirty.Material); Say($"{Unstaged(more)}"); Fold("the five asked once more");
            Say($"{Unstaged(more)}");
            Dropped(many); Dropped(more); Fold("all go");
        }

        // ---- the scenes: the grids ----

        private void GridAlone()
        {
            var lines = new List<string>();
            ExtenderLog? wasLog = KnobGroup.Log;
            KnobGroup.Log = new ExtenderLog { Tap = lines.Add };
            try
            {
            using (var g = new UniformGrid("the check's", 8, movers: true))
            {
                int[] into = new int[16];
                string Ask(CullPlane[] planes, float slack) => AlloyRenderer.SeatsForCheck.List(into.AsSpan(0, g.Query(planes, slack, into, 0)));
                void Books(string what) { Say($"{g.Filed} filed {g.Movers} movers {g.Unboxed} unboxed {g.Occupied} cells {g.Refused} refused: {string.Join(" / ", AlloyRenderer.SeatsForCheck.Views.Select(v => Ask(v.Planes, v.Slack)))}"); foreach (string l in lines) Say($"\"{l}\""); lines.Clear(); Step(what); }
                Books("empty");
                g.File(0, 5, 5, 0, 1, true); g.File(1, 25, 5, 0, 2, true); g.File(2, 26, 6, 1, 3, true); g.File(3, 0, 0, 0, 0, true); g.File(4, 5, 5, 0, 1, false);
                Books("three filed, one with no size, one mover");
                g.File(1, 26, 7, 0, 30, true); Books("one grows in its cell, and the cell with it");
                g.File(1, 26, 7, 0, 1, true); Books("and shrinks: the cell keeps its size");
                g.Remove(1); g.Remove(2); g.File(2, 27, 7, 0, 1, true); Books("its cell empties and is filed anew");
                g.File(0, 5, 5, 0, 1, false); g.File(4, 5, 5, 0, 1, true); g.File(3, 400, -300, 0, 1, true); Books("a mover stands, a still one moves, the third has a size");
                g.File(5, -0.5f, -0.5f, 0, 0.25f, true); g.File(6, 640 + 5, 640 + 5, 0, 1, true); Books("left of the corner, and one lap on: a cell shared by strangers");
                foreach (float f in (float[])[float.NaN, float.PositiveInfinity, -1f]) g.File(7, 5, 5, 0, f, true);
                Books("sizes that are none");
                g.File(7, float.NaN, 5, 0, 1, true); Books("a place that is none"); g.File(7, 1e30f, -1e30f, 0, 1, true); Books("a place out of every number"); g.Remove(7); g.Remove(7); Books("taken out twice");
                for (int k = 0; k < 3; k++) { g.File(8 + k, 5, 5, 0, 1, true); g.File(-1, 5, 5, 0, 1, false); g.AddUnboxed(99); } g.Remove(8); g.Remove(-1); Books("ids past the end");
                var box = new Box { Min = new Vector3(4, 4, 0), Max = new Vector3(5, 5, 1) };
                foreach (int id in (int[])[4, 3, 0, 7, -1, 99]) Say($"{id}: {g.StillFiled(id, in box, out int filed, out int now, out bool covered)} {filed} {now} {covered}");
                Step("where each is filed");
                into = new int[3]; Say($"{g.Query(AlloyRenderer.SeatsForCheck.Six(), 0f, into, 0)}: {string.Join(' ', into)}, from the second on {g.Query(AlloyRenderer.SeatsForCheck.Six(), 0f, into, 1)}: {string.Join(' ', into)}, from the end {g.Query(AlloyRenderer.SeatsForCheck.Six(), 0f, into, 3)}");
                Step("more to say than there is room for");
                into = new int[16]; g.Begin(); Books("begun again");
            }
            }
            finally { KnobGroup.Log = wasLog; }
            using (var g = new UniformGrid("the check's", 4096))
            {
                var packed = new UniformGrid.PackedCells(4096);
                int[] into = new int[4096];
                var rng = new Lcg(77);
                g.File(5, 5, 5, 0, 1, false);
                Say($"a mover where there are none: {g.Refused} refused, {g.Movers}");
                void Ask(string what, int room = 4096)
                {
                    int[] to = room == 4096 ? into : new int[room];
                    foreach ((string name, CullPlane[] planes, float slack) in AlloyRenderer.SeatsForCheck.Views)
                    {
                        int from = 2, n = g.QueryPacked(packed, planes, slack, to, ref from);
                        Say($"{name} {n} from {from}: {AlloyRenderer.SeatsForCheck.List(to.AsSpan(2, n - 2))}");
                    }
                    Step(what);
                }
                void Put(int id) { float x = rng.Next(400) * 0.25f, y = rng.Next(400) * 0.25f, r = 0.25f + rng.Next(8) * 0.25f; var b = new Box { Min = new Vector3(x, y, 0), Max = new Vector3(x + r, y + r, r) }; g.Add(id, in b); }
                for (int id = 0; id < 2047; id++) Put(id);
                g.AddUnboxed(4000); g.AddUnboxed(4001);
                Ask("one short of the number that is packed");
                Put(2047); Ask("that number"); Ask("asked again");
                for (int id = 2048; id < 3000; id++) Put(id); Ask("more of them"); for (int id = 0; id < 900; id += 3) g.Remove(id); Ask("three hundred fewer");
                Ask("less room than there are", 2600);
                g.Begin(); Ask("none");
            }
        }

        /// <summary>Knuth's constants, so the script is the same wherever it runs.</summary>
        private struct Lcg(uint seed)
        {
            private uint _at = seed;
            internal int Next(int below) { _at = _at * 1664525u + 1013904223u; return (int)((_at >> 8) % (uint)below); }
        }

        // ---- the scenes: long ones ----

        private void LongSeats()
        {
            ModelDef[] all = [Looks("orc_l0"), Model("orc_l1", Quad("orc_o"), Quad("orc_b", 1f)), Model("orc_l2", Quad("orc_c", 1f)), Filled(2).Model];
            var rng = new Lcg(5);
            var live = new List<DbId>();
            for (int frame = 0; frame < 240; frame++)
            {
                for (int k = rng.Next(4); k > 0; k--)
                {
                    int what = rng.Next(12), at = live.Count == 0 ? 0 : rng.Next(live.Count);
                    if (live.Count == 0 || what < 3 && live.Count < 40)
                        live.Add(Thing(all[rng.Next(all.Length)], new Vector3(rng.Next(60), rng.Next(60), 0), (rng.Next(3) switch { 0 => TileOf, 1 => Still, _ => ObjFlag.None }), rng.Next(8) == 0 ? _panel : null));
                    else switch (what)
                    {
                        case < 5: MaterialParams.Forget(live[at]); if (what == 3) Gone(live[at]); else Dropped(live[at]); live.RemoveAt(at); break;
                        case 5: Place(live[at], new Vector3(rng.Next(60), rng.Next(60), 0)); break;
                        case 6: SceneDb.ObjScene[live[at].Index] = rng.Next(2) == 0 ? _world : _panel; SceneDb.Touch(live[at], Dirty.Visible); break;
                        case 7: SceneDb.ObjVisible[live[at].Index] ^= true; SceneDb.Touch(live[at], Dirty.Visible); break;
                        case 8: PartTree.Build(live[at], all[rng.Next(all.Length)]); Place(live[at], SceneDb.ObjPos[live[at].Index]); break;
                        case 9: MaterialParams.Set(live[at], "fScale", $"{rng.Next(9)}", "", null); break;
                        case 10: _on.Tex.Put("orc_b", new TexRegistry.OracleFile { Cov = rng.Next(2) == 0 ? TexCoverage.Blended : TexCoverage.Cutout }); TexRegistry.QueueReset("orc_b"); break;
                        default: { int p = PartOf(live[at]); DrawRecipe.Assign(p, -1); SceneDb.TouchPart(p, Dirty.Material); break; }
                    }
                }
                if (frame % 10 == 9) Fold($"frame {frame + 1}"); else { _on.Tex.Clock.Step(50); _on.Tex.Work(); TexRegistry.Drain(); TexRegistry.Tick(); MtrFeed.Pump(); FoldOnly(); AlloyRenderer.DbOrder(); FrameGoes(); _answers.Clear(); }
            }
            foreach (DbId id in live) MaterialParams.Forget(id);
        }

        /// <summary>The scene database's own script, whose calls are the game's: tiles, riders, pieces, panels, areas. Its folds
        /// are recorded here by what they make of the seats.</summary>
        private void EngineScript()
        {
            SceneDb.Scenes.Free(_world); SceneDb.Scenes.Free(_panel);   // it starts with no scene at all
            SceneFeedScript.Run(_check, _log, null, name => Step($"after `{name}`"));
            _answers.Clear();
        }
    }
}
