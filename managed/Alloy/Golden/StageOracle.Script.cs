using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>The rows of <see cref="StageOracle"/>: its scenes on this oracle's host, staged by <paramref name="by"/>.</summary>
    internal static List<string> StageRows(Checker check, ExtenderLog log, StringBuilder? said, AlloyRenderer.StagedBy by = AlloyRenderer.StagedBy.Main, bool asTheGame = false)
        => Script.StageRows(check, log, said, by, asTheGame);

    private sealed partial class Script
    {
        internal static List<string> StageRows(Checker check, ExtenderLog log, StringBuilder? said, AlloyRenderer.StagedBy by, bool asTheGame)
        {
            var s = new Script { _check = check, _log = log, _said = said, _by = by, _asTheGame = asTheGame };
            RunSeats(s.PlayStages);
            return s._rows;
        }

        private AlloyRenderer.StagedBy _by;
        /// <summary>A frame begins before its fold, and what that wrote is of the frame that draws it. The recorded rows are of frames
        /// that began after it, in which the stage does alone what it shares with the fold else: a move, and what was before it.</summary>
        private bool _asTheGame;
        /// <summary>What the scene that runs has staged, when it is one of <see cref="StageOracle"/>'s.</summary>
        private AlloyRenderer.StageForCheck? _stage;

        private void PlayStages()
        {
            Stages("what a part is", StagedKinds);
            Stages("each way a part changes", Changes);
            Stages("two ways at once", ChangesInPairs);
            Stages("a body that glows", BodyThatGlows);
            Stages("textures come and go", TexturesStaged);
            Stages("awaited", Awaited);
            Stages("meshes, recipes and rows come late", LateStaged, verts: 60);
            Stages("content pairs", PairsStaged);
            Stages("poses", Poses);
            Stages("many poses", ManyPoses);
            Stages("colours", Colours);
            Stages("seats handed on", HandedOn);
            Stages("two passes a frame", TwoPasses);
            Stages("levels", Levels);
            Stages("an area ends", AreaEnds);
            Stages("many parts", ManyStaged);
            Stages("a long session", LongStages);
        }

        private void Stages(string name, Action play, int? verts = null)
            => Seats(name, play, verts, () => new AlloyRenderer.StageForCheck(_by, (ok, what) =>
            {
                if (!ok) _check.Expect(false, $"{_by}: {name}, after `{_rows.LastOrDefault()?.Split('\t')[1]}`: {what}");
            }));

        /// <summary>Frames two seconds apart, so that a file whose store was locked is read again.</summary>
        private void Waits(string name, int n) { for (int k = 1; k <= n; k++) { _on.Tex.Clock.Step(2000); Fold($"{name}, frame {k}"); } }

        private void StageRow(string key, string answers)
        {
            _rows.Add($"answers\t{key}\t{answers}");
            foreach ((string kind, string what) in _stage!.Rows(_said, key)) if (what != "-") _rows.Add($"{kind}\t{key}\t{what}");
        }

        /// <summary>What <paramref name="play"/> records, as one row: the scene is long and each step of it says little.</summary>
        private void AsOne(string name, Action play)
        {
            int from = _rows.Count;
            play();
            List<string> all = _rows[from..].FindAll(r => _draws != null || !r.StartsWith("order\t", StringComparison.Ordinal)), asks = all.FindAll(Asked);
            all.RemoveAll(Asked);
            _rows.RemoveRange(from, _rows.Count - from);
            _rows.Add($"digest\t{_scene}: {name}\t{TexRegistry.OracleHost.Digest(string.Join('\n', all))}");
            if (asks.Count != 0) _rows.Add($"asks\t{_scene}: {name}\t{TexRegistry.OracleHost.Digest(string.Join('\n', asks))}");
        }

        /// <summary>A row of a kind that came to the emitters' table after the others, whose digests and names it leaves alone.</summary>
        private static bool Asked(string row)
            => row.StartsWith("ask\t", StringComparison.Ordinal) || row.StartsWith("asks\t", StringComparison.Ordinal) || row.StartsWith("mist\t", StringComparison.Ordinal);

        // ---- the scenes ----

        private void StagedKinds()
        {
            ModelDef m = Looks("orc_looks");
            DbId[] all = [Thing(m, new Vector3(10, 10, 0)), Thing(m, new Vector3(30, 10, 0), Still), Thing(m, new Vector3(50, 10, 1), TileOf),
                          Thing(m, new Vector3(70, 10, 0), ObjFlag.Static | ObjFlag.Sky), Thing(m, new Vector3(110, 10, 0), ObjFlag.Creature | ObjFlag.NoShadow)];
            Folds("eighteen meshes on five kinds of object", 4);
            _stage!.Backwards = true; Fold("the same from the other end"); _stage.Backwards = false;
            foreach (DbId id in all) Place(id, SceneDb.ObjPos[id.Index] + new Vector3(3, 0, 0));
            Folds("all move and stand", 3);
            _stage.Lit = false; Fold("a frame without lights"); _stage.Lit = true; Fold("with them");
            AlloyRenderer.StageForCheck.Water = false; Fold("no water"); AlloyRenderer.StageForCheck.Water = true; Fold("water");
            AlloyRenderer.RecordsForgottenForCheck(); Folds("every record is asked again", 2);
            AlloyRenderer.StageForCheck.StandIns = false; foreach (int p in PartsOf(all[0])) AlloyRenderer.DbTexDirty(SlotOf(p)); Folds("no white picture for those without", 2);
            AlloyRenderer.StageForCheck.StandIns = true; Folds("and one again", 2);
            for (int k = 0; k < 64; k++) { FoldOnly(); _stage.Pass(); }
            _answers.Clear(); Fold("sixty-four frames later");
        }

        /// <summary>Everything that one part, its object or the frame can change under a record, with how it is marked and put back.</summary>
        private List<(string Name, Action Do, Action Undo)> Ways(DbId id)
        {
            int o = id.Index, p = PartOf(id), root = o;
            void Part(Dirty d) => SceneDb.Parts.Mark(p, d);
            void Obj(Dirty d) => SceneDb.Touch(id, d);
            (string, Action, Action) Way(string name, Action one, Action other) => (name, one, other);
            (string, Action, Action) Moves(string name, Func<Matrix4x4, Matrix4x4> to)
            {
                Matrix4x4 was = SceneDb.PartWorld[p];
                return Way(name, () => { SceneDb.PartWorld[p] = to(was); Part(Dirty.Xform); }, () => { SceneDb.PartWorld[p] = was; Part(Dirty.Xform); });
            }
            void Flag(SeamFlag f, bool on) { if (on) SceneDb.ObjSeamFlags[o] |= (uint)f; else SceneDb.ObjSeamFlags[o] &= ~(uint)f; Obj(Dirty.Material); }
            Vector4 tint = SceneDb.ObjTint[o];
            string highlight = Renderer.Highlight.V;
            return
            [
                Moves("a hair's breadth", static w => { w.M41 += 0.00005f; return w; }), Moves("a step", static w => { w.M41 += 0.005f; return w; }),
                Moves("a stride", static w => { w.M42 += 0.5f; return w; }), Moves("far away", static w => { w.M41 += 300f; return w; }),
                Moves("turned and grown", static w => Matrix4x4.CreateScale(1.5f) * Matrix4x4.CreateRotationZ(0.5f) * w), Moves("nowhere", static w => { w.M43 = float.NaN; return w; }),
                Way("half there", () => { SceneDb.PartAlpha[p] = 0.5f; Part(Dirty.Material); }, () => { SceneDb.PartAlpha[p] = 1f; Part(Dirty.Material); }),
                Way("faded", () => { SceneDb.PartFade[p] = 0.25f; Part(Dirty.Material); }, () => { SceneDb.PartFade[p] = 1f; Part(Dirty.Material); }),
                Way("not explored", () => { SceneDb.PartReveal[p] = 0.125f; Part(Dirty.Material); }, () => { SceneDb.PartReveal[p] = 1f; Part(Dirty.Material); }),
                Way("glows", () => { SceneDb.PartSelfIllum[p] = new Vector3(0.5f, 0.25f, 1f); Part(Dirty.Material); }, () => { SceneDb.PartSelfIllum[p] = default; Part(Dirty.Material); }),
                Way("dissolves", () => { SceneDb.PartDissolve[p] = 0.5f; Part(Dirty.Material); }, () => { SceneDb.PartDissolve[p] = 1f; Part(Dirty.Material); }),
                Way("dissolves unsaid", () => SceneDb.PartDissolve[p] = 0.5f, () => SceneDb.PartDissolve[p] = 1f),
                Way("tinted", () => { SceneDb.ObjTint[o] = new Vector4(0.5f, 0.75f, 1f, 1f); Obj(Dirty.Material); }, () => { SceneDb.ObjTint[o] = tint; Obj(Dirty.Material); }),
                Way("see-through", () => { SceneDb.ObjTint[o] = new Vector4(1f, 1f, 1f, 0.5f); Obj(Dirty.Material); }, () => { SceneDb.ObjTint[o] = tint; Obj(Dirty.Material); }),
                Way("lit up", () => { SceneDb.ObjEmissive[o] = new Vector3(0f, 0.5f, 0f); Obj(Dirty.Material); }, () => { SceneDb.ObjEmissive[o] = default; Obj(Dirty.Material); }),
                Way("highlighted", () => { Renderer.Highlight.V = Renderer.HighlightOutlineOnly; Flag(SeamFlag.HighlightShift | SeamFlag.HighlightIllum, true); },
                    () => { Renderer.Highlight.V = highlight; Flag(SeamFlag.HighlightShift | SeamFlag.HighlightIllum, false); }),
                Way("heard only", () => SceneDb.ObjUnseen[root] = new Unseen.Dim(0.5f, true), () => SceneDb.ObjUnseen[root] = default),
                Way("hidden", () => { SceneDb.ObjVisible[o] = false; Obj(Dirty.Visible); }, () => { SceneDb.ObjVisible[o] = true; Obj(Dirty.Visible); }),
                Way("off", () => { SceneDb.PartEnabled[p] = false; Part(Dirty.Visible); }, () => { SceneDb.PartEnabled[p] = true; Part(Dirty.Visible); }),
                Way("merged", () => { SceneDb.PartMerged[p] = true; Part(Dirty.Visible); }, () => { SceneDb.PartMerged[p] = false; Part(Dirty.Visible); }),
                Way("of another tree", () => { SceneDb.PartLodTree[p] = 1; Part(Dirty.Tree); }, () => { SceneDb.PartLodTree[p] = 0; Part(Dirty.Tree); }),
                Way("wet", () => FluidWater.WetForCheck(root, 0x2450u), () => FluidWater.WetForCheck(root, 0u)),
                Way("bobs", () => FluidWater.BobForCheck(root, 0.25f, null), () => FluidWater.BobForCheck(root, 0f, null)),
                Way("rocks", () => FluidWater.BobForCheck(root, 0f, Matrix4x4.CreateRotationX(0.25f)), () => FluidWater.BobForCheck(root, 0f, null)),
                Way("worn on another", () => { ObjectTex.Replace(id, "orc_o", "orc_other"); }, () => { ObjectTex.Restore(id); }),
                Way("shines", () => ObjectTex.SetEnvMap(id, "orc_shine"), () => ObjectTex.SetEnvMap(id, null)),
                Way("its own value", () => MaterialParams.Set(id, "Roughness", "0.25", "", null), () => MaterialParams.Set(id, "Roughness", "", "", null)),
                Way("another recipe", () => Wear(p, "orc_soft"), () => Wear(p, null)),
                Way("marked for nothing", () => Part(Dirty.Deform), static () => { }),
            ];
        }

        private static void Wear(int p, string? mtr)
        {
            ObjectTex.ApplyPartMaterial(p, SceneDb.PartMeshDef[p]!, mtr != null, mtr == null ? null : MtrDef.Resolve(mtr));
            SceneDb.TouchPart(p, Dirty.Material);
        }

        private DbId[] ThreeToChange()
        {
            foreach (string s in (string[])["orc_o", "orc_other", "orc_shine", "orc_n", "orc_s"]) Picture(s);
            Picture("orc_b", TexCoverage.Blended);
            Mtr("orc_soft", "texture0 orc_b\ntexture1 orc_n\ntransparency 1\ntwosided 1\n"); MtrFeed.WarmOne("orc_soft");
            MeshDef mapped = Quad("orc_o"); mapped.RenderHintId = 2; mapped.Textures = ["orc_o", "orc_n", "orc_s", ""];
            (mapped.Ambient, mapped.Diffuse) = (new Vector3(0.5f, 0.25f, 0.75f), new Vector3(0.875f, 0.625f, 0.5f));
            // a map keeps the see-through one off the foliage path, which a worker leaves as it was: `a body that glows` has that
            MeshDef seen = Quad("orc_b", 1f); seen.RenderHintId = 2; seen.Textures = ["orc_b", "", "orc_s", ""];
            ModelDef m = Model("orc_changes", mapped, seen);
            return [Thing(m, new Vector3(10, 10, 0)), Thing(m, new Vector3(20, 10, 0), Still), Thing(m, new Vector3(30, 10, 0), TileOf)];
        }

        private void Changes()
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

        private void ChangesInPairs()
        {
            DbId[] all = ThreeToChange();
            Folds("three to change", 4);
            List<(string Name, Action Do, Action Undo)>[] ways = [.. all.Select(Ways)];
            for (int a = 0; a < ways[0].Count; a++)
            {
                AsOne($"{ways[0][a].Name} and each other", () =>
                {
                    for (int b = 0; b < ways[0].Count; b++)
                    {
                        if (b == a) continue;
                        foreach (var w in ways) { w[a].Do(); w[b].Do(); }
                        Folds($"{a} and {b}", 2);
                        // the second goes in the frame the first comes back in
                        foreach (var w in ways) w[b].Undo();
                        Fold($"{a} alone, without {b}");
                        foreach (var w in ways) w[a].Undo();
                        Fold($"neither {a} nor {b}");
                    }
                });
            }
            foreach (DbId id in all) MaterialParams.Forget(id);
        }

        private void BodyThatGlows()
        {
            Picture("orc_b", TexCoverage.Blended);
            DbId x = Thing(Model("orc_leaf", Quad("orc_b")), new Vector3(10, 10, 0));
            Folds("a leaf", 3);
            SceneDb.ObjEmissive[x.Index] = new Vector3(0f, 0.5f, 0f); SceneDb.Touch(x, Dirty.Material); Folds("glows", 2);
            Picture("orc_o"); AlloyRenderer.DbTexDirty(SlotOf(PartOf(x))); Folds("and is asked its textures again", 2);
            SceneDb.ObjEmissive[x.Index] = default; SceneDb.Touch(x, Dirty.Material); AlloyRenderer.DbTexDirty(SlotOf(PartOf(x))); Folds("no more", 2);
        }

        private void TexturesStaged()
        {
            Picture("orc_diff", TexCoverage.Blended); _on.Tex.Files["orc_diff"].Busy = 2; Picture("orc_n"); _on.Tex.Files["orc_n"].Busy = 5;
            MeshDef mapped = Quad("orc_diff"); mapped.RenderHintId = 2; mapped.Textures = ["orc_diff", "orc_n", "orc_nosuch", ""];
            ModelDef m = Model("orc_dressed", mapped, Quad("orc_none"), Quad("", 1f));
            DbId x = Thing(m, new Vector3(10, 10, 0)), y = Thing(m, new Vector3(20, 10, 0), Still);
            Waits("a picture that comes late, one later, a name with none", 9);
            _on.Tex.Put("orc_diff", new TexRegistry.OracleFile { Cov = TexCoverage.Opaque }); TexRegistry.QueueReset("orc_diff"); Folds("another picture under the name", 3);
            _on.Tex.Files["orc_none"] = new TexRegistry.OracleFile { Cov = TexCoverage.Cutout }; TexRegistry.QueueReset("orc_none"); Folds("a file for the name that had none", 3);
            Picture("orc_other", TexCoverage.Blended);
            ObjectTex.Replace(x, "orc_diff", "orc_other"); Folds("one of them wears another", 3);
            uint name = AlloyRenderer.DiffuseForCheck(SlotOf(PartOf(y)));
            AlloyRenderer.NoteOwnedNameRetired(name); Folds("a name is retired under a record", 2);
            AlloyRenderer.ZeroHandle(name); Folds("and its handle dies", 2);
            AlloyRenderer.DbTexDirty(SlotOf(PartOf(x))); Folds("a seat's textures asked again", 2);
            ObjectTex.Restore(x); Dropped(y); y = Thing(m, new Vector3(21, 10, 0), Still); Folds("one restored, another on the other's seats", 3);
            using (var table = new TexRegistry.FullTable())
            {
                Picture("orc_shut", TexCoverage.Blended); ModelDef shut = Model("orc_refused", Quad("orc_shut"));
                DbId z = Thing(shut, new Vector3(30, 10, 0));
                Folds("a picture the full table refuses", 2);
                table.Open(1); Folds("a slot opens", 3);
                Gone(z);
            }
        }

        private void Awaited()
        {
            foreach (string t in (string[])["orc_1", "orc_2", "orc_3"]) { Picture(t); _on.Tex.Files[t].Busy = 1; }
            foreach (int k in (int[])[1, 2, 3]) Thing(Model($"orc_awaited{k}", Quad($"orc_{k}")), new Vector3(k * 10, 10, 0), k == 1 ? ObjFlag.None : Still);
            Folds("three that wait for a picture each", 2);
            _stage!.LooksAway = true; Waits("which come while nobody looks", 5); _stage.LooksAway = false; Folds("and are seen", 2);
        }

        private void LateStaged()
        {
            Picture("orc_a");
            ModelDef[] all = [.. Enumerable.Range(0, 17).Select(k => Model($"orc_v{k}", Quad("orc_a", k)))];
            DbId[] who = [.. all.Select((m, k) => Thing(m, new Vector3(k * 5, 10, 0), k % 3 == 0 ? Still : ObjFlag.None))];
            Folds("fifteen meshes fit, seventeen are asked for", 3);
            Gone(who[1]); DrawRecipe.Forget(all[1]); Gone(who[2]); DrawRecipe.Forget(all[2]); Folds("two go with their meshes", 5);
            Mtr("orc_late", "texture0 orc_a\nparameter float Specularity 1\n");
            Wear(PartOf(who[3]), "orc_late"); Folds("a material not read yet", 3);
            (ModelDef m2, _) = Filled(2);
            ContentTable.CapOverride = 4;
            Gone(who[4]); DrawRecipe.Forget(all[4]); Gone(who[5]); DrawRecipe.Forget(all[5]);
            DbId[] rows = [.. Enumerable.Range(0, 3).Select(k => Thing(m2, new Vector3(10 + k * 10, 20, 0)))];
            Folds("two materials with rows, three objects", 3);
            foreach (DbId id in rows) MaterialParams.Set(id, "fScale", $"{id.Index}", "", null);
            Folds("each wants a row of its own", 2);
            MaterialParams.Forget(rows[0]); ContentTable.CapOverride = null; Folds("the table is whole again", 2);
            foreach (DbId id in rows) MaterialParams.Forget(id);
        }

        private void PairsStaged()
        {
            Picture("orc_diff", TexCoverage.Blended); Picture("orc_o");
            Pair("orc_one", "one", Tint); Pair("orc_two", "two", Tint);
            MeshDef sheet = Quad("orc_diff"); sheet.TransparencyHint = 1; sheet.MaterialName = "orc_one";
            MeshDef other = Quad("orc_o", 1f); other.MaterialName = "orc_two";
            ModelDef m = Model("orc_paired", sheet, other);
            DbId x = Thing(m, new Vector3(10, 10, 0), TileOf), y = Thing(m, new Vector3(20, 10, 0));
            Folds("two pairs nobody built yet", 2);
            int one = DrawRecipe.Feat(DrawRecipe.Intern(m, 1, false)), two = DrawRecipe.Feat(DrawRecipe.Intern(m, 2, false));
            foreach (int f in (int[])[one, two]) ContentPrograms.ParamsForCheck(f, Uniforms());
            CX.Alloy.Db.PltColors.SetRows(y, [1, 2, 3, 4, 5, 6, 7, 8, 9, 10]);
            foreach ((string what, bool stock, bool cuts, bool alpha, bool fwd, bool plt) in ((string, bool, bool, bool, bool, bool)[])
                [("as they are", true, false, false, false, false), ("both cut", true, true, false, false, false), ("both write their alpha", true, false, true, false, false),
                 ("both move the mesh", false, false, false, false, false), ("both forward only", true, true, true, true, false), ("both read the colours", true, false, false, false, true), ("no more", true, false, false, false, false)])
            {
                foreach (int f in (int[])[one, two]) { ContentPrograms.SelfCheckSettle(f, vsStock: stock, cuts: cuts, setsAlpha: alpha, forwardOnly: fwd); ContentPrograms.ReadsPltForCheck(f, plt); }
                Fold(what);
                Place(x, SceneDb.ObjPos[x.Index] + new Vector3(1, 0, 0)); Place(y, SceneDb.ObjPos[y.Index] + new Vector3(1, 0, 0));
                SceneDb.PartAlpha[PartOf(y)] = 0.5f; Fold($"{what}, both move and one fades");
                SceneDb.PartAlpha[PartOf(y)] = 1f; SceneDb.Parts.Mark(PartOf(y), Dirty.Material); Fold($"{what}, and stand");
            }
        }

        // ---- the scenes: poses ----

        private ModelDef Skinned(string name)
        {
            Picture("orc_o"); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model(name, Quad("orc_o"), Quad("orc_b", 1f), Quad("orc_o", 2f));
            foreach (int k in (int[])[1, 2]) (m.Nodes[k].Kind, m.Nodes[k].Skin) = (NodeKind.Skin, Skin());
            return m;
        }

        /// <summary>The lanes from <paramref name="at"/> on, as a pose step writes them: what is not named keeps what it was.</summary>
        private static void Pose(int at, float how, int count = 8)
        {
            Span<Matrix4x4> to = AlloyRenderer.DbBoneCell(at, count);
            for (int k = 0; k < to.Length; k++) to[k] = Matrix4x4.CreateTranslation(how + k, how * k, 1f);
        }

        private static void Stands(int part, int at) { SceneDb.PartBoneBase[part] = at; SceneDb.Parts.Mark(part, Dirty.Anim); }

        private void Poses()
        {
            const int Bones = AlloyRenderer.BoneCount;
            ModelDef m = Skinned("orc_skin");
            DbId x = Thing(m, new Vector3(10, 10, 0), ObjFlag.Creature), y = Thing(m, new Vector3(20, 10, 0), ObjFlag.Creature);
            Folds("two that nobody posed", 2);
            int a = AlloyRenderer.DbAllocBone(), b = AlloyRenderer.DbAllocBone();
            Say($"slots {a} {b}");
            Pose(a * Bones, 1f, Bones); Stands(PartOf(x), a * Bones); Fold("one is posed");
            Pose(b * Bones, 2f, Bones); Stands(PartOf(y), b * Bones); Fold("the other too");
            Folds("both hold still", 4);
            Pose(a * Bones, 3f); Folds("a few bones of one move, and hold", 4);
            for (int k = 0; k < 3; k++) { Pose(a * Bones, 4f + k); Pose(b * Bones + 20, 1f + k, 2); Fold($"both move, frame {k + 1}"); }
            Pose(a * Bones, 9f); Fold("the first moves"); Pose(b * Bones, 9f); Fold("then the second"); Folds("and nobody", 3);
            Pose(a * Bones + 60, 5f, 8); Fold("lanes up to the slot's last"); Pose(a * Bones, 7f); Pose(a * Bones, 9f); Folds("moved and moved back in a frame", 3);
            Stands(PartOf(x, 2), a * Bones); Fold("a second part on the first's bones"); Pose(a * Bones, 11f); Folds("which move", 2);
            int c = AlloyRenderer.DbAllocBone();
            Pose(c * Bones, 1f, 16); Stands(PartOf(x, 2), c * Bones); Pose(c * Bones + 16, 2f, 16); AlloyRenderer.DbBoneSeedPrev(c * Bones + 16, 16); Folds("a cell of its own, seeded", 3);
            Pose(c * Bones + 32, 3f, 16); AlloyRenderer.DbBoneSeedPrev(c * Bones + 32, 16); Folds("another cell of it, later", 3);
            Pose(c * Bones, 5f, 4); Folds("the first cell moves", 3);
            Stands(PartOf(x), -1); AlloyRenderer.DbFreeBone(a); Folds("the first's pose ends", 3);
            a = AlloyRenderer.DbAllocBone(); Say($"slot {a}"); Pose(a * Bones, 20f, Bones); Stands(PartOf(x), a * Bones); Folds("and starts again", 3);
            Stands(PartOf(x), -1); AlloyRenderer.DbFreeBone(a); a = AlloyRenderer.DbAllocBone(); Say($"slot {a}"); Pose(a * Bones, 30f, Bones); Stands(PartOf(y), a * Bones); AlloyRenderer.DbFreeBone(b);
            Folds("its slot goes to the other within a frame", 4);
            _ = AlloyRenderer.SelfCheckSkinning(false); Pose(a * Bones, 31f); Folds("no skinning", 2); _ = AlloyRenderer.SelfCheckSkinning(true); Pose(a * Bones, 32f); Folds("and again", 3);
            // a posed part is staged every frame, so it shows what nobody marked
            int posed = PartOf(y), o = y.Index;
            foreach ((string what, Action on, Action off) in ((string, Action, Action)[])
                [("unexplored", () => SceneDb.PartReveal[posed] = 0.5f, () => SceneDb.PartReveal[posed] = 1f), ("faded", () => SceneDb.PartFade[posed] = 0.5f, () => SceneDb.PartFade[posed] = 1f),
                 ("glowing", () => SceneDb.PartSelfIllum[posed] = Vector3.One, () => SceneDb.PartSelfIllum[posed] = default), ("wet", () => FluidWater.WetForCheck(o, 0x2450u), () => FluidWater.WetForCheck(o, 0u)),
                 ("tinted", () => SceneDb.ObjTint[o] = new Vector4(0.5f, 1f, 1f, 1f), () => SceneDb.ObjTint[o] = Vector4.One), ("in the wrong place", () => SceneDb.PartWorld[posed] = Matrix4x4.CreateTranslation(9, 9, 9), () => SceneDb.PartWorld[posed] = Matrix4x4.CreateTranslation(20, 10, 0))])
            { on(); Folds($"{what}, and nobody said so", 2); off(); Folds($"not {what}, and nobody said so", 2); }
            Dropped(y); AlloyRenderer.DbFreeBone(a); y = Thing(m, new Vector3(20, 12, 0)); Folds("who was posed goes, another on its seat is not", 2);
            AlloyRenderer.DbFreeBone(c); Fold("every slot given back");
            _stage!.Widowed = 1;
        }

        private void ManyPoses()
        {
            const int Bones = AlloyRenderer.BoneCount;
            ModelDef m = Skinned("orc_skin");
            var who = new List<(DbId Id, int Slot)>();
            var rng = new Lcg(11);
            for (int frame = 0; frame < 60; frame++)
            {
                for (int k = frame < 30 ? 3 : 0; k > 0; k--)
                {
                    DbId id = Thing(m, new Vector3(rng.Next(60), rng.Next(60), 0), ObjFlag.Creature);
                    int s = AlloyRenderer.DbAllocBone();
                    Pose(s * Bones, who.Count, Bones); Stands(PartOf(id), s * Bones);
                    who.Add((id, s));
                }
                for (int k = frame < 30 ? 1 : 3; k > 0 && who.Count > 0; k--)
                {
                    int at = rng.Next(who.Count);
                    AlloyRenderer.DbFreeBone(who[at].Slot);
                    if (rng.Next(2) == 0) Gone(who[at].Id); else Dropped(who[at].Id);
                    who.RemoveAt(at);
                }
                foreach ((DbId _, int slot) in who) if (rng.Next(3) == 0) Pose(slot * Bones + rng.Next(40), rng.Next(100), 1 + rng.Next(24));
                Fold($"frame {frame + 1}");
            }
            foreach ((DbId _, int slot) in who) AlloyRenderer.DbFreeBone(slot);
        }

        // ---- the scenes: colours, tenants and passes ----

        private void Colours()
        {
            Picture("orc_o"); _on.Tex.Put("orc_plt", TexRegistry.OracleFile.Palette());
            ModelDef m = Model("orc_worn", Quad("orc_o"), Quad("orc_o", 1f));
            DbId x = Thing(m, new Vector3(10, 10, 0), ObjFlag.Creature), y = Thing(m, new Vector3(20, 10, 0), ObjFlag.Creature);
            Folds("two without colours", 3);
            foreach (DbId id in (DbId[])[x, y]) ObjectTex.Replace(id, "orc_o", "orc_plt", rows: [1, 2, 3, 4, 5, 6, 7, 8, 9, 10], kind: TexKind.Plt);
            Folds("both wear a palette", 4);
            foreach (DbId id in (DbId[])[x, y]) { CX.Alloy.Db.PltColors.SetRows(id, [10, 20, 30, 40, 50, 60, 70, 80, 90, 100]); foreach (int p in PartsOf(id)) CX.Alloy.Db.PltColors.ClearPart(p); }
            Folds("in their own colours", 2);
            CX.Alloy.Db.PltColors.SetRows(x, [9, 8, 7]); Folds("one has other rows", 3);
            CX.Alloy.Db.PltColors.SetRow(y, 4, 1791); CX.Alloy.Db.PltColors.SetRow(y, 5, 5000); CX.Alloy.Db.PltColors.SetRow(y, 6, -3); Folds("rows at and past the last", 2);
            CX.Alloy.Db.PltColors.SetPartRows(PartOf(x), (int[])[11, 12, 13]); Folds("a part has rows of its own", 2);
            CX.Alloy.Db.PltColors.SetRow(x, 0, 77); Folds("its object's change under them", 2);
            CX.Alloy.Db.PltColors.ClearPart(PartOf(x)); Folds("and are its own again", 2);
            foreach (int layer in (int[])[2, 5, 7, 9]) { CX.Alloy.Db.PltColors.SetRow(x, layer, 40 + layer); Fold($"only the row of layer {layer}"); }
            CX.Alloy.Db.PltColors.SetRow(x, 1, 5); CX.Alloy.Db.PltColors.SetRow(x, 1, 6); Place(x, new Vector3(11, 10, 0)); Folds("recoloured and moved", 2);
            ObjectTex.Restore(x); Folds("one takes it off", 3);
            Dropped(y); y = Thing(m, new Vector3(20, 12, 0)); Folds("the other goes, one without colours on its seats", 2);
            ObjectTex.Replace(y, "orc_o", "orc_plt", rows: [3, 1, 4], kind: TexKind.Plt); Fold("it puts one on"); CX.Alloy.Db.PltColors.SetRow(y, 2, 9); Gone(y); Fold("and goes with a change unread");
            y = Thing(m, new Vector3(20, 14, 0)); ObjectTex.Replace(y, "orc_o", "orc_plt", rows: [3, 1, 4], kind: TexKind.Plt); Folds("its like comes", 3);
            _on.Tex.Put("orc_other", TexRegistry.OracleFile.Palette(TexCoverage.Blended)); ObjectTex.Restore(y); ObjectTex.Replace(y, "orc_o", "orc_other", rows: [3, 1, 4], kind: TexKind.Plt); Folds("a palette with holes", 3);
            int[] worn = [.. PartsOf(y)];
            foreach (int p in worn) SceneDb.PartObj[p] = DbId.Make(y.Index, y.Gen + 1);
            AlloyRenderer.RecordsForgottenForCheck(); _stage!.Pass(); Step("its parts name a dead object");
            foreach (int p in worn) SceneDb.PartObj[p] = y;
            Folds("and it again", 3);
            CX.Alloy.Db.PltColors.ContextLost(); Fold("the device is lost"); CX.Alloy.Db.PltColors.SetRow(y, 2, 10); Folds("and a colour changes", 2);
        }

        private void HandedOn()
        {
            foreach (string s in (string[])["orc_o", "orc_n"]) Picture(s);
            _on.Tex.Put("orc_plt", TexRegistry.OracleFile.Palette());
            Picture("orc_b", TexCoverage.Blended); Picture("orc_c", TexCoverage.Cutout);
            MeshDef mapped = Quad("orc_o"); mapped.RenderHintId = 2; mapped.Textures = ["orc_o", "orc_n", "", ""];
            MeshDef glows = Quad("orc_b"); glows.RenderHint = "additive";
            MeshDef sets = Quad("orc_o"); sets.Uv[1] = sets.Uv[0];
            ModelDef[] all = [Model("orc_h0", mapped), Model("orc_h1", Quad("orc_c", 1f, 3f)), Model("orc_h2", glows), Skinned("orc_h3"), Model("orc_h4", Quad("orc_b", 2f)), Filled(1).Model, Model("orc_h6", sets), Model("orc_h7", Quad("orc_o"))];
            all[^1].Nodes[1].Kind = NodeKind.Dangly;
            DbId id = Thing(all[0], new Vector3(10, 10, 0));
            Folds("the first", 2);
            var rng = new Lcg(3);
            for (int from = 0; from < all.Length; from++)
                for (int to = 0; to < all.Length; to++)
                    AsOne($"{from} then {to}", () =>
                    {
                        for (int how = 0; how < 4; how++)
                        {
                            Gone(id); id = Thing(all[from], new Vector3(10 + from, 10, 0), how % 2 == 0 ? ObjFlag.None : TileOf);
                            int p = PartOf(id), bones = -1;
                            if (how >= 2) { SceneDb.PartAlpha[p] = 0.5f; FluidWater.WetForCheck(id.Index, 0x1110u); ObjectTex.Replace(id, "orc_o", "orc_plt", rows: [1, 2, 3], kind: TexKind.Plt); }
                            if (from == 3) { bones = AlloyRenderer.DbAllocBone(); Pose(bones * AlloyRenderer.BoneCount, how, 64); Stands(p, bones * AlloyRenderer.BoneCount); }
                            Folds($"{from} {how}", 2);
                            FluidWater.WetForCheck(id.Index, 0u);
                            AlloyRenderer.DbFreeBone(bones);
                            if (how == 1) Dropped(id); else Gone(id);
                            id = Thing(all[to], new Vector3(100 + to, 10, 0), rng.Next(2) == 0 ? ObjFlag.None : Still);
                            Folds($"{to} {how}", 2);
                        }
                    });
        }

        private void TwoPasses()
        {
            ModelDef m = Skinned("orc_twice");
            DbId x = Thing(m, new Vector3(10, 10, 0)), y = Thing(m, new Vector3(20, 10, 0), Still);
            int s = AlloyRenderer.DbAllocBone(); Pose(s * AlloyRenderer.BoneCount, 1f, 64); Stands(PartOf(x), s * AlloyRenderer.BoneCount);
            Folds("two", 2);
            void Again(string name) { _stage!.Pass(again: true); Step(name); }
            Again("staged again in the frame");
            Place(x, new Vector3(11, 10, 0)); Pose(s * AlloyRenderer.BoneCount, 2f); Fold("one moves"); Again("and is staged again");
            SceneDb.PartWorld[PartOf(x, 3)] = Matrix4x4.CreateTranslation(12, 10, 0); SceneDb.Parts.Mark(PartOf(x, 3), Dirty.Xform); Again("moved once more between the two, unfolded");
            Pose(s * AlloyRenderer.BoneCount, 3f); Again("and posed"); Folds("the frames after", 3);
            AlloyRenderer.RecordsForgottenForCheck(); Fold("every record asked again"); AlloyRenderer.RecordsForgottenForCheck(); Again("twice in a frame"); Folds("then stands", 2);
            _stage!.Eye = new Vector3(500, 500, 0); Again("from far away"); _stage.Eye = new Vector3(0, 0, 10); Again("and from where it was");
            AlloyRenderer.DbFreeBone(s);
            _stage!.Widowed = 1;
        }

        private void Levels()
        {
            Picture("orc_o"); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_level", Quad("orc_o"), Quad("orc_b", 1f, 3f)), tree = Skinned("orc_far");
            DbId x = Thing(m, new Vector3(10, 10, 0), Still), y = Thing(m, new Vector3(20, 10, 0), ObjFlag.Creature), z = Thing(tree, new Vector3(30, 10, 0));
            Folds("three", 3);
            foreach (float far in (float[])[20f, 60f, 200f, 900f]) { _stage!.Eye = new Vector3(0, -far, 10); Fold($"from {far}"); }
            AlloyRenderer.StageForCheck.LodScale = 0f; Fold("no levels"); AlloyRenderer.StageForCheck.LodScale = 4f; Fold("levels that come late");
            AlloyRenderer.SetPlayerRootForCheck(y.Index); SceneDb.Touch(y, Dirty.Xform); Folds("one of them is the player", 2); AlloyRenderer.ResetPlayerRoot();
            SceneDb.ObjSeamLodModel1[x.Index] = m; SceneDb.Touch(x, Dirty.Xform); Folds("one has levels of its own", 2); SceneDb.ObjSeamLodModel1[x.Index] = null;
            foreach (int p in PartsOf(z)) SceneDb.PartObj[p] = DbId.Make(z.Index, z.Gen + 1);
            _stage!.Pass(); Step("parts that name a dead object"); AlloyRenderer.RecordsForgottenForCheck(); _stage.Pass(); Step("and are staged from the start"); foreach (int p in PartsOf(z)) SceneDb.PartObj[p] = z; Folds("and their own again", 2);
            foreach (float near in (float[])[1f, 4f, 9f, 40f]) _stage.LevelsFollow(new Vector3(0, -near, 10), 600f);
        }

        private void AreaEnds()
        {
            Picture("orc_o"); Picture("orc_slow"); _on.Tex.Files["orc_slow"].Busy = 4;
            ModelDef m = Model("orc_two", Quad("orc_o"), Quad("orc_slow", 1f)), skin = Skinned("orc_skin");
            var bones = new List<int>();
            void Area(float at)
            {
                for (int k = 0; k < 5; k++) Thing(m, new Vector3(k * 10, at, 0), k % 2 == 0 ? TileOf : ObjFlag.None);
                DbId c = Thing(skin, new Vector3(5, at, 0), ObjFlag.Creature);
                int s = AlloyRenderer.DbAllocBone(); bones.Add(s); Pose(s * AlloyRenderer.BoneCount, at, 64); Stands(PartOf(c), s * AlloyRenderer.BoneCount);
            }
            Area(10); Fold("an area, its pictures on their way");
            Place(Everything().First(), new Vector3(1, 11, 0)); DbFeed.ContextLost(); CX.Alloy.Db.PltColors.ContextLost(); AlloyRenderer.RecordsForgottenForCheck(); Folds("the device lost with a move unread", 3);
            foreach (DbId id in Everything()) if (id.Index % 2 == 0) Gone(id); else Dropped(id);
            foreach (int s in bones) AlloyRenderer.DbFreeBone(s);
            bones.Clear(); SceneDb.Scenes.Free(_world); _world = MakeScene(true); Area(20);
            Waits("the next area on the same seats in one frame", 6);
            DbFeed.ContextLost(); foreach (DbId id in Everything().Take(3)) Dropped(id); Area(30); Folds("lost again while three go and more come", 3);
            foreach (int s in bones) AlloyRenderer.DbFreeBone(s);
            _stage!.Widowed = 1;
        }

        // ---- the scenes: many ----

        private void ManyStaged()
        {
            foreach (string s in (string[])["orc_o", "orc_m1", "orc_m2", "orc_m3"]) Picture(s);
            foreach (string s in (string[])["orc_m1", "orc_m2", "orc_m3"]) _on.Tex.Files[s].Busy = 3;
            MeshDef mapped = Quad("orc_o"); mapped.RenderHintId = 2; mapped.Textures = ["orc_o", "orc_m1", "orc_m2", "orc_m3"];
            ModelDef m = Model("orc_crowd", mapped);
            DbId still = Crowd(m, 2048, Still), moves = Crowd(m, 1024, ObjFlag.None);
            Waits("three thousand parts, more names awaited than are told at once", 7);
            void Move(int every, float by) { foreach (int p in PartsOf(moves)) if (p % every == 0) { SceneDb.PartWorld[p] = Matrix4x4.CreateTranslation(p % 97 + by, p % 89, 0); SceneDb.Parts.Mark(p, Dirty.Xform); } }
            Move(1, 0f); Folds("a thousand move", 3); Move(10, 1f); Folds("a hundred move", 3);
            foreach (int p in PartsOf(still)) if (p % 3 == 0) { SceneDb.PartFade[p] = 0.5f; SceneDb.Parts.Mark(p, Dirty.Material); }
            Folds("every third still one fades", 2);
            AlloyRenderer.RecordsForgottenForCheck(); Folds("every record asked again", 2);
            Dropped(moves); Dropped(still); Fold("all go");
        }

        private void LongStages()
        {
            ModelDef[] all = [Looks("orc_l0"), Model("orc_l1", Quad("orc_o"), Quad("orc_b", 1f)), Model("orc_l2", Quad("orc_c", 1f)), Filled(2).Model, Skinned("orc_l4")];
            _on.Tex.Put("orc_plt", TexRegistry.OracleFile.Palette());
            var rng = new Lcg(9);
            var live = new List<(DbId Id, int Bones)>();
            for (int frame = 0; frame < 300; frame++)
            {
                _on.Tex.Clock.Step(500);
                for (int k = rng.Next(5); k > 0; k--)
                {
                    int what = rng.Next(16), at = live.Count == 0 ? 0 : rng.Next(live.Count);
                    if (live.Count == 0 || what < 3 && live.Count < 40)
                    {
                        live.Add((Thing(all[rng.Next(all.Length)], new Vector3(rng.Next(60), rng.Next(60), 0), rng.Next(3) switch { 0 => TileOf, 1 => Still, _ => ObjFlag.Creature }), -1));
                        continue;
                    }
                    (DbId id, int bones) = live[at];
                    int p = PartOf(id);
                    switch (what)
                    {
                        case < 5: MaterialParams.Forget(id); AlloyRenderer.DbFreeBone(bones); FluidWater.WetForCheck(id.Index, 0u); if (what == 3) Gone(id); else Dropped(id); live.RemoveAt(at); break;
                        case 5 or 6: Place(id, new Vector3(rng.Next(60), rng.Next(60), 0)); break;
                        case 7: SceneDb.ObjTint[id.Index] = new Vector4(1, 1, 1, 0.25f * (1 + rng.Next(4))); SceneDb.Touch(id, Dirty.Material); break;
                        case 8: SceneDb.PartFade[p] = 0.25f * (1 + rng.Next(4)); SceneDb.Parts.Mark(p, Dirty.Material); break;
                        case 9: ObjectTex.Replace(id, "orc_o", "orc_plt", rows: [rng.Next(99), rng.Next(99)], kind: TexKind.Plt); break;
                        case 10: CX.Alloy.Db.PltColors.SetRow(id, rng.Next(10), rng.Next(1791)); break;
                        case 11: ObjectTex.Restore(id); break;
                        case 12: FluidWater.WetForCheck(id.Index, (uint)rng.Next(4) << 6); break;
                        case 13: _on.Tex.Put("orc_b", new TexRegistry.OracleFile { Cov = rng.Next(2) == 0 ? TexCoverage.Blended : TexCoverage.Cutout, Busy = rng.Next(3) }); TexRegistry.QueueReset("orc_b"); break;
                        case 14 when bones < 0: bones = AlloyRenderer.DbAllocBone(); live[at] = (id, bones); Pose(bones * AlloyRenderer.BoneCount, frame, 64); Stands(p, bones * AlloyRenderer.BoneCount); break;
                        case 14 when rng.Next(3) == 0: Stands(p, -1); AlloyRenderer.DbFreeBone(bones); live[at] = (id, -1); break;
                        case 14: Pose(bones * AlloyRenderer.BoneCount + rng.Next(50), frame, 1 + rng.Next(20)); break;
                        default: DrawRecipe.Assign(p, -1); SceneDb.TouchPart(p, Dirty.Material); break;
                    }
                }
                if (frame % 10 == 9) { int f = frame + 1; Fold($"frame {f}"); }
                else AsOne($"frame {frame + 1}", () => Fold("a frame"));
            }
            foreach ((DbId id, int bones) in live) { MaterialParams.Forget(id); AlloyRenderer.DbFreeBone(bones); FluidWater.WetForCheck(id.Index, 0u); }
        }
    }
}
