using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;
using Fact = CX.Alloy.StageTable.Fact;

namespace CX.Alloy;

/// <summary>The scenes of <see cref="StageOracle.FactsSelfCheck"/>: nothing of them is recorded.</summary>
internal static partial class RecipeOracle
{
    internal static void StageFacts(Checker check, ExtenderLog log) => Script.StageFacts(check, log);

    private sealed partial class Script
    {
        internal static void StageFacts(Checker check, ExtenderLog log)
        {
            var s = new Script { _check = check, _log = log, _by = AlloyRenderer.StagedBy.Main, _asTheGame = true };
            RunSeats(() =>
            {
                s.Stages("what is said of a part", s.PartsSpokenOf);
                s.Stages("what is said of a pair", s.PairsSpokenOf);
                s.Stages("a pair in the dark", s.PairsInTheDark);
                s.Stages("what is said of a pass", s.PassesSpokenOf);
                s.Stages("what a pass leaves", s.PassesLeave);
                s.Stages("a name of the dead", s.DeadRenamed);
                s.Stages("who rides", s.Riders);
                s.Stages("another's picture on a part at rest", s.StalePicture);
                s.Stages("a hair's breadth", s.HairsBreadth);
                s.Stages("posed where nobody looks", s.PosedOffScreen);
                s.Stages("a picture that is not there", s.PictureNotThere);
            });
            var shared = new Script { _check = check, _log = log, _by = AlloyRenderer.StagedBy.Chunks, _asTheGame = true };
            RunSeats(() =>
            {
                shared.Stages("no room to wait", shared.NoRoomToWait);
                shared.Stages("no handle", shared.NoHandle);
                shared.Stages("a picture that is not there", shared.PictureNotThere);
                shared.Stages("a worker throws", shared.WorkerThrows);
                shared.Stages("a worker that hung is out", shared.LateWorker);
            });
        }

        /// <summary>The facts that say what a part is, not what became of its record.</summary>
        private const Fact OfThePart = Fact.Dissolves | Fact.Effect | Fact.Ground | Fact.Bare | Fact.Proxy | Fact.Deforms | Fact.Joins | Fact.Cuts | Fact.Casts;

        /// <summary>Those of them that are asked of a part ahead of a pass.</summary>
        private const Fact OfTheFold = Fact.Effect | Fact.Bare | Fact.Deforms | Fact.Casts;

        private void Says(string what, int part, Fact want, float slack = 0f)
        {
            StageTable.Todo t = _stage!.SaidOf(SlotOf(part));
            _check.Expect((t.Facts & OfThePart) == want && t.Slack == slack, $"{what}: {want} and a slack of {slack}, and C# says {t.Facts & OfThePart} and {t.Slack}");
            StageTable.Seated f = AlloyRenderer.StageForCheck.FoldSays(SlotOf(part));
            _check.Expect((f.Slot, f.Facts, f.Feat, f.Slack) == (SlotOf(part), want & OfTheFold, t.Feat, slack), $"{what}: the fold says {f.Facts} and {f.Slack} of seat {f.Slot} with feature {f.Feat}");
        }

        private void PartsSpokenOf()
        {
            Picture("orc_o"); Picture("orc_b", TexCoverage.Blended);
            ModelDef m = Model("orc_plain", Quad("orc_o"), Quad("orc_b", 1f)), effect = Model("orc_effect", Quad("orc_o")), swings = Skinned("orc_swings");
            effect.Classification = HitTest.ClassEffect;
            (swings.Nodes[1].Kind, swings.Nodes[1].Rig, swings.Nodes[2].Kind) = (NodeKind.Dangly, new Physics.DanglyRig { Skin = Skin() }, NodeKind.TriMesh);
            DbId x = Thing(m, new Vector3(10, 10, 0)), y = Thing(m, new Vector3(20, 10, 0)), e = Thing(effect, new Vector3(30, 10, 0)), d = Thing(swings, new Vector3(40, 10, 0));
            Folds("four", 2);
            _stage!.Anew();
            Says("a plain part", PartOf(x), Fact.Joins); Says("a blended one", PartOf(x, 2), Fact.Joins); Says("an effect's", PartOf(e), Fact.Joins | Fact.Effect);
            TileHlod.ProxySlotForCheck(SlotOf(PartOf(x)), true);
            _stage.Anew();
            Says("one that stands for a block", PartOf(x), Fact.Joins | Fact.Proxy); Says("one that does not", PartOf(y), Fact.Joins);
            TileHlod.ProxySlotForCheck(SlotOf(PartOf(x)), false);
            _stage.Classed(SlotOf(PartOf(x)), AlloyClass.Water); _stage.Classed(SlotOf(PartOf(y)), AlloyClass.Water);
            SceneDb.PartDissolve[PartOf(x)] = 0.5f;
            _stage.Anew();
            Says("a pool the camera looks through", PartOf(x), 0); Says("water it does not", PartOf(y), 0);
            // the pass that reads a box writes it anew from the mesh, which lies flat
            void Boxed(Vector3 size) { ref Box b = ref AlloyRenderer._oBox[SlotOf(PartOf(x))]; b.Max = b.Min + size; _stage!.Anew(); }
            Boxed(new Vector3(10f, 1f, 5f)); Says("a fall the camera looks through", PartOf(x), Fact.Dissolves);
            Boxed(new Vector3(10f, 10f, 5f)); Says("a pool with the fall into it", PartOf(x), 0);
            SceneDb.PartDissolve[PartOf(x)] = 1f;
            // two that a rig poses, and one of them hangs
            int s = AlloyRenderer.DbAllocBone();
            Pose(s * AlloyRenderer.BoneCount, 1f, 64);
            foreach (int k in (int[])[1, 3]) { Stands(PartOf(d, k), s * AlloyRenderer.BoneCount); DbAnim.DanglyReachForCheck(PartOf(d, k), 16, 0.375f); }
            Fold("posed");
            _stage.Anew();
            Says("a rig that hangs", PartOf(d), Fact.Joins, slack: 0.375f); Says("one that does not", PartOf(d, 3), Fact.Joins); Says("one nobody poses", PartOf(d, 2), Fact.Joins);
            foreach (int k in (int[])[1, 3]) DbAnim.DanglyReachForCheck(PartOf(d, k), 0, 0f);
            _stage.Swings(SlotOf(PartOf(d, 2)));
            _check.Expect(AlloyRenderer.StageForCheck.RowOf(SlotOf(PartOf(d, 2))) is { Dangly: true, Moved: true }, "a mesh that swung this frame is a mover");
            _check.Expect(AlloyRenderer.StageForCheck.RowOf(SlotOf(PartOf(e))) is { Dangly: false, Moved: false }, "and one that did not is none");
            foreach (int p in PartsOf(d)) Stands(p, -1);
            AlloyRenderer.DbFreeBone(s);
            Fold("it is given back");
        }

        /// <summary>Parts of one class and light beside each other, each with a pair of its own.</summary>
        private void PairsSpokenOf()
        {
            Picture("orc_o"); Picture("orc_b", TexCoverage.Blended);
            string[] names = ["one", "two", "three"];
            foreach (string n in names) Pair($"orc_{n}", n);
            MeshDef[] all = [Quad("orc_o"), Quad("orc_o", 1f), Quad("orc_o", 2f), Quad("orc_o", 3f), Quad("orc_b", 4f), Quad("orc_b", 5f)];
            for (int k = 0; k < 3; k++) all[k + 1].MaterialName = $"orc_{names[k]}";
            (all[4].MaterialName, all[5].MaterialName) = ("orc_one", "orc_three");
            ModelDef m = Model("orc_pairs", all);
            foreach (int k in (int[])[5, 6]) (m.Nodes[k].Kind, m.Nodes[k].Skin) = (NodeKind.Skin, Skin());
            DbId x = Thing(m, new Vector3(10, 10, 0));
            Folds("a body with three pairs", 2);
            int[] feats = [.. Enumerable.Range(2, 3).Select(k => DrawRecipe.Feat(DrawRecipe.Intern(m, k, false)))];
            _check.Expect(feats.Distinct().Count() == 3 && feats.All(static f => f > 1), $"three pairs have a feature each: {string.Join(' ', feats)}");
            ContentPrograms.SelfCheckSettle(feats[0], vsStock: true, cuts: true, setsAlpha: false);
            ContentPrograms.SelfCheckSettle(feats[1], vsStock: false, cuts: false, setsAlpha: false);
            ContentPrograms.SelfCheckSettle(feats[2], vsStock: true, cuts: false, setsAlpha: false);
            Folds("the pairs are built", 2);
            _stage!.Anew();
            Says("no pair", PartOf(x), Fact.Joins); Says("a pair that cuts", PartOf(x, 2), Fact.Joins | Fact.Cuts);
            Says("one that moves its mesh", PartOf(x, 3), Fact.Deforms); Says("one that does neither", PartOf(x, 4), Fact.Joins);
            int s = AlloyRenderer.DbAllocBone();
            Pose(s * AlloyRenderer.BoneCount, 1f, 64);
            foreach (int k in (int[])[5, 6]) Stands(PartOf(x, k), s * AlloyRenderer.BoneCount);
            Fold("and is posed");
            _stage.Anew();
            Says("blended, posed, and its pair cuts", PartOf(x, 5), Fact.Joins | Fact.Cuts | Fact.Casts); Says("and one whose pair does not", PartOf(x, 6), Fact.Joins);
            foreach (int p in PartsOf(x)) Stands(p, -1);
            AlloyRenderer.DbFreeBone(s);
            Fold("it is given back");
        }

        private void PassesSpokenOf()
        {
            Picture("orc_o");
            Thing(Model("orc_one", Quad("orc_o")), new Vector3(10, 10, 0));
            Folds("one", 2);
            foreach (bool on in (bool[])[true, false])
            {
                _stage!.Turn(Lod.Leaves, on); _stage.Dressed(new Unseen.Look(on ? 0.25f : 1f, on));
                _stage.Pass();
                ref readonly StageTable.Pass told = ref AlloyRenderer.StageForCheck.Told;
                _check.Expect(told.Leaves == on && told.UnseenGlow == on && told.UnseenOpacity == (on ? 0.25f : 1f),
                              $"leaves thin and silhouettes glow: {on}, and the pass is told {told.Leaves} and {told.UnseenGlow}, {told.UnseenOpacity}");
            }
        }

        /// <summary>The object is elsewhere, told to nobody but the pass: the fold would do the same first. Then the same of its shadow.</summary>
        private static void Push(DbId id, float by)
        {
            foreach (int p in PartsOf(id)) { SceneDb.PartWorld[p] = Matrix4x4.CreateTranslation(SceneDb.ObjPos[id.Index] + new Vector3(by, 0, 0)); SceneDb.Parts.Mark(p, Dirty.Xform); }
        }
        private static void Shades(DbId id, bool does)
        {
            SceneDb.ObjFlags[id.Index] = does ? TileOf : TileOf | ObjFlag.NoShadow;
            SceneDb.Touch(id, Dirty.Material);
        }

        private void PassesLeave()
        {
            Picture("orc_o");
            ModelDef m = Model("orc_two", Quad("orc_o"), Quad("orc_o", 1f));
            DbId tile = Thing(m, new Vector3(10, 10, 0), TileOf), still = Thing(m, new Vector3(20, 10, 0), Still), body = Thing(Model("orc_body", Quad("orc_o")), new Vector3(30, 10, 0), ObjFlag.Creature);
            Is("who stands", () => { }, []);
            Is("every record is asked again", AlloyRenderer.RecordsForgottenForCheck, [tile, still, body], tiles: 2, objects: 2, creatures: 1);
            Is("still scenery is pushed", () => Push(still, 1f), [still], boxes: 2);
            int[] batched = [SlotOf(PartOf(still)), SlotOf(PartOf(tile, 2))];
            foreach (int slot in batched) AlloyRenderer.StageForCheck.Batched(slot, true);
            Is("and again, of a batch", () => Push(still, 2f), [still], boxes: 2, ofBatches: 1);
            foreach (int slot in batched) AlloyRenderer.StageForCheck.Batched(slot, false);
            Is("a creature is", () => Push(body, 1f), [body]);
            Is("a tile throws no shadow", () => Shades(tile, false), []);
            Is("and does again", () => Shades(tile, true), [], admitted: [tile]);

            void Is(string what, Action change, DbId[] bounds, DbId[]? admitted = null, long boxes = 0, long ofBatches = 0, int tiles = 0, int objects = 0, int creatures = 0)
            {
                Folds($"before {what}", 3);
                FoldOnly();
                change();
                AlloyRenderer.StageForCheck.Left left = _stage!.Leaves();
                Step(what); FrameGoes();
                int[] moved = Slots(bounds);
                _check.Expect(left.Bounds.SequenceEqual(moved) && left.CastBounds.SequenceEqual(moved),
                              $"{what}: the bounds of {string.Join(' ', moved)} are sent, and it is {string.Join(' ', left.Bounds)}, for the casters {string.Join(' ', left.CastBounds)}");
                _check.Expect(left.Admitted.Order().SequenceEqual(Slots(admitted ?? [])), $"{what}: {string.Join(' ', Slots(admitted ?? []))} begin to cast, and it is {string.Join(' ', left.Admitted)}");
                _check.Expect((left.Still, left.StillBatched) == (boxes, ofBatches), $"{what}: {boxes} still boxes, {ofBatches} of a batch, and it is {left.Still} and {left.StillBatched}");
                _check.Expect((left.Tiles, left.Objects, left.Creatures) == (tiles, objects, creatures), $"{what}: {tiles} tile, {objects} object, {creatures} creature records anew, and it is {left.Tiles}, {left.Objects}, {left.Creatures}");
            }

            static int[] Slots(DbId[] of) => [.. of.SelectMany(PartsOf).Select(SlotOf).Where(static s => s >= 0).Order()];
        }

        /// <summary>What a creature holds has settled, and nobody marks it when something becomes of the creature.</summary>
        private void Riders()
        {
            Picture("orc_o");
            ModelDef m = Model("orc_one", Quad("orc_o"));
            DbId body = Thing(m, new Vector3(10, 10, 0), ObjFlag.Creature), sword = Thing(m, new Vector3(11, 10, 0));
            SceneDb.ObjRunRoot[sword.Index] = body;
            Folds("a creature and its sword", 4);
            int slot = SlotOf(PartOf(sword));
            (float Alpha, int Slots, Vector3 At) seen = AlloyRenderer.StageForCheck.Drawn(slot);
            SceneDb.ObjUnseen[body.Index] = new Unseen.Dim(0.5f, true);
            _stage!.Pass();
            (float Alpha, int Slots, Vector3 At) heard = AlloyRenderer.StageForCheck.Drawn(slot);
            _check.Expect(seen.Slots != heard.Slots && heard.Slots == Unseen.Slots(sword.Index, seen.Slots), $"what is held dims with who is heard and not seen: {seen.Slots:x} becomes {heard.Slots:x}");
            SceneDb.ObjUnseen[body.Index] = default;
            _stage.Pass();
            _check.Expect(AlloyRenderer.StageForCheck.Drawn(slot) == seen, "and is itself again");
            FluidWater.BobForCheck(body.Index, 0.25f, null);
            Folds("both ride a swell that holds still", 4);
            Vector3 up = AlloyRenderer.StageForCheck.Drawn(slot).At;
            FluidWater.BobForCheck(body.Index, 0f, null);
            _stage.Pass();
            _check.Expect(up == seen.At + new Vector3(0, 0, 0.25f) && AlloyRenderer.StageForCheck.Drawn(slot).At == seen.At, $"the water lets go of them: from {up} back to {AlloyRenderer.StageForCheck.Drawn(slot).At}");
            SceneDb.ObjRunRoot[sword.Index] = default;
        }

        /// <summary>A part at rest is asked its textures once in 512 frames, whether or not somebody said that they moved.</summary>
        private void StalePicture()
        {
            Picture("orc_o");
            DbId x = Thing(Model("orc_one", Quad("orc_o")), new Vector3(10, 10, 0), Still);
            Folds("one", 4);
            for (int k = 0; k < 512; k++) _stage!.Pass();
            _check.Expect(_stage!.Missed() == 0, "a sound part is not spoken of");
            int slot = SlotOf(PartOf(x));
            uint was = AlloyRenderer.StageForCheck.Spoil(slot);
            for (int k = 0; k < 512; k++) _stage.Pass();
            _check.Expect(AlloyRenderer.StageForCheck.HandleOf(slot, 0) == was && _stage.Missed() == 1, "one that shows another's picture gets its own back, and is counted");
        }

        /// <summary>Every record is asked for anew as a part goes less than a step: the fold leaves it where it stood, with the new place
        /// for its past. It does not settle with that: no settled part is found to have changed in the frames each is asked in once.</summary>
        private void HairsBreadth()
        {
            Picture("orc_o");
            DbId x = Thing(Model("orc_one", Quad("orc_o")), new Vector3(10, 10, 0), Still);
            Folds("one", 4);
            Push(x, 0.00005f);
            AlloyRenderer.RecordsForgottenForCheck();
            Fold("it goes a hair's breadth");
            for (int k = 0; k < 64; k++) _stage!.Pass();
            long missed = _stage!.Missed();
            _check.Expect(missed == 0, $"and {missed} settled parts had changed with no mark");
        }

        /// <summary>Creatures come and are posed where the camera does not look: the fold wrote their records before they were posed, no
        /// pass stages them, and the audit does not take that for another's bones. Then they are seen.</summary>
        private void PosedOffScreen()
        {
            const int Of = 128, Walk = 64;   // enough that every share of the seats has some; frames the audit takes to come round
            ModelDef m = Skinned("orc_skin");
            Thing(m, new Vector3(1, 1, 0));
            Fold("one stands there");
            var come = new HashSet<int>();
            _stage!.OffScreen = p => come.Contains(p);
            int[] bones = [.. Enumerable.Range(0, Of).Select(static _ => AlloyRenderer.DbAllocBone())];
            for (int k = 0; k < Of; k++)
            {
                DbId id = Thing(m, new Vector3(k, 5, 0), ObjFlag.Creature);
                come.UnionWith(PartsOf(id));
                Pose(bones[k] * AlloyRenderer.BoneCount, k, 64);
                foreach (int part in (int[])[1, 2]) Stands(PartOf(id, part), bones[k] * AlloyRenderer.BoneCount);
            }
            string said = "";
            for (int k = 0; k <= Walk && said == ""; k++) { Fold($"behind the camera, frame {k}"); said = StageTable.Audited(); }
            _check.Expect(said == "", $"{Of} posed creatures come behind the camera, and the audit says{said}");
            _stage.OffScreen = null;
            Fold("in view");
            _stage.Sound("seen at last");
            foreach (int p in come) Stands(p, -1);
            foreach (int b in bones) AlloyRenderer.DbFreeBone(b);
            Fold("every slot given back");
        }

        /// <summary>A worker gives a part one picture and finds no room to note that it waits for the next: the main thread, which does
        /// the part again, still sends what changed. Oracle: <c>Step</c> holds what was sent beside what is there.</summary>
        private void NoRoomToWait()
        {
            foreach (string t in (string[])["orc_a", "orc_b", "orc_n"]) Picture(t);
            _on.Tex.Files["orc_n"].Busy = 3;
            MeshDef two = Quad("orc_a"); two.RenderHintId = 2; two.Textures = ["orc_a", "orc_n", "", ""];
            DbId x = Thing(Model("orc_mapped", two), new Vector3(10, 10, 0));
            Thing(Model("orc_there", Quad("orc_b")), new Vector3(20, 10, 0));
            Folds("a part with a picture, and one it waits for", 2);
            uint name = AlloyRenderer.DiffuseForCheck(SlotOf(PartOf(x)));
            ObjectTex.Replace(x, "orc_a", "orc_b");
            AlloyRenderer.StageForCheck.NoRoomToWait();
            Fold("the one is another");
            _check.Expect(AlloyRenderer.DiffuseForCheck(SlotOf(PartOf(x))) != name, "the part draws the picture that is there");
            Waits("the other comes", 12);
            _check.Expect(AlloyRenderer.StageForCheck.HandleOf(SlotOf(PartOf(x)), 1) != 0, "and the other when it comes");
        }

        /// <summary>A worker throws, and the main thread stages the pass alone: what stands then is what a pass from nothing leaves, and
        /// all of it is sent. Each kind of thing a share hands on happens to a part of every share. Oracle: a pass from nothing after it,
        /// and what <c>Step</c> holds the GPU to have.</summary>
        private void WorkerThrows()
        {
            const int Of = 4;   // of each kind, and as many shares
            Picture("orc_o"); Picture("orc_other");
            ModelDef skin = Skinned("orc_skin"), box = Model("orc_box", Quad("orc_o"));
            var kinds = new List<DbId>[6];
            for (int kind = 0; kind < kinds.Length; kind++) kinds[kind] = [];
            for (int k = 0, x = 0; k < Of; k++)
                for (int kind = 0; kind < kinds.Length; kind++)
                    kinds[kind].Add(Thing(kind == 0 ? skin : box, new Vector3(x += 5, 0, 0), kind switch { 0 => ObjFlag.Creature, 1 => Still, 2 => TileOf, _ => ObjFlag.None }));
            (List<DbId> poses, List<DbId> still, List<DbId> tile, List<DbId> named, List<DbId> fades, List<DbId> dead) = (kinds[0], kinds[1], kinds[2], kinds[3], kinds[4], kinds[5]);
            int[] bones = [.. poses.Select(static _ => AlloyRenderer.DbAllocBone())];
            for (int k = 0; k < Of; k++) Pose(bones[k] * AlloyRenderer.BoneCount, k, 64);
            int round = 0;
            foreach (AlloyRenderer.StageForCheck.Threw when in Enum.GetValues<AlloyRenderer.StageForCheck.Threw>())
                for (int who = 1; who < Of; who++)
                {
                    bool on = (round++ & 1) == 0;
                    string what = $"worker {who} throws, {when}", late = $"orc_late{round}";
                    foreach (DbId id in tile) Shades(id, !on);
                    Folds($"before {what}", 3);
                    Picture(late); _on.Tex.Files[late].Busy = 2;
                    ModelDef waits = Model($"orc_waits{round}", Quad(late));
                    DbId[] waiting = [.. Enumerable.Range(0, Of).Select(k => Thing(waits, new Vector3(5 * k, 10, 0)))];
                    foreach (DbId id in named.Concat(dead)) ObjectTex.Replace(id, on ? "orc_o" : "orc_other", on ? "orc_other" : "orc_o");
                    for (int k = 0; k < Of; k++) Stands(PartOf(poses[k]), on ? bones[k] * AlloyRenderer.BoneCount : -1);
                    FoldOnly();
                    foreach (DbId id in still) Push(id, round);
                    foreach (DbId id in tile) Shades(id, on);
                    foreach (DbId id in fades) { SceneDb.ObjTint[id.Index].W = on ? 0.5f : 1f; SceneDb.Touch(id, Dirty.Material); }
                    foreach (DbId id in dead) SceneDb.PartObj[PartOf(id)] = DbId.Make(id.Index, id.Gen + 1);
                    int[] kept = AlloyRenderer.StageForCheck.KeptBy();
                    _stage!.Breaks(who, when);
                    _stage.Pass();
                    Step(what);
                    _check.Expect(AlloyRenderer.StageForCheck.KeptBy().Zip(kept).All(static g => g.First != g.Second), $"{what}: whoever keeps something of the parts is told; {string.Join(' ', kept)} is now {string.Join(' ', AlloyRenderer.StageForCheck.KeptBy())}");
                    foreach (DbId id in dead) SceneDb.PartObj[PartOf(id)] = id;
                    int[] all = [.. Everything().Except(dead).SelectMany(PartsOf).Select(SlotOf).Where(static s => s >= 0)];
                    string[] stands = AlloyRenderer.StageForCheck.Standing(all);
                    _check.Expect(Renderer.Threads.V > 0, $"{what}: the player's own setting is as it was");
                    _stage.Whole();
                    _stage.Anew();
                    string[] anew = AlloyRenderer.StageForCheck.Standing(all);
                    _check.Expect(stands.SequenceEqual(anew), $"{what}: what is left is not what a pass from nothing leaves: {stands.Zip(anew).FirstOrDefault(static p => p.First != p.Second)}");
                    Step($"{what}, and a pass anew"); FrameGoes();
                    bool told = false;
                    for (int k = 0; k < 8 && !told; k++)
                    {
                        _on.Tex.Clock.Step(2000); _on.Tex.Work(); TexRegistry.Drain(); TexRegistry.Tick();
                        told = waiting.All(static id => (SceneDb.Parts.DirtyAt(PartOf(id)) & Dirty.Texture) != 0);
                        FoldOnly(); FrameGoes();
                    }
                    _check.Expect(told, $"{what}: who waits for a picture is told when it comes");
                    foreach (DbId id in waiting) Gone(id);
                }
            foreach (DbId id in poses) foreach (int p in PartsOf(id)) Stands(p, -1);
            foreach (int b in bones) AlloyRenderer.DbFreeBone(b);
            Fold("the poses are given back");
        }

        /// <summary>A worker that hung went on, and wrote another's word over that of a part at rest before it was out. The next pass is
        /// staged from nothing, and the one after it is like any other. Oracle: the word before, and that nothing puts it back when no
        /// worker hung.</summary>
        private void LateWorker()
        {
            Picture("orc_o");
            DbId x = Thing(Model("orc_one", Quad("orc_o")), new Vector3(10, 10, 0), Still);
            Folds("one", 4);
            int slot = SlotOf(PartOf(x));
            foreach (bool hung in (bool[])[false, true])
            {
                uint was = AlloyRenderer.StageForCheck.Spoil(slot);
                int[] kept = AlloyRenderer.StageForCheck.KeptBy();
                if (hung) StagePool.LeftForCheck();
                _stage!.Pass();
                uint now = AlloyRenderer.StageForCheck.HandleOf(slot, 0);
                int told = AlloyRenderer.StageForCheck.KeptBy().Zip(kept).Count(static g => g.First != g.Second);
                _check.Expect((now == was, told) == (hung, hung ? kept.Length : 0), $"a worker hung: {hung}, and the part has its own picture back: {now == was}, with {told} of {kept.Length} told");
                if (hung) Step("the worker is out");
                else AlloyRenderer.StageForCheck.Spoiled(slot, was);
            }
            int[] after = AlloyRenderer.StageForCheck.KeptBy();
            _stage!.Pass();
            _check.Expect(AlloyRenderer.StageForCheck.KeptBy().SequenceEqual(after), "the pass after it is staged as ever");
        }

        /// <summary>What a part draws in place of its picture has no handle: a worker leaves the part to the main thread, which finds
        /// none either. Its map is sent all the same, and it has the stand-in's once there is one. Oracle: the name of the stand-in, which
        /// is what the host makes a handle of, and <c>Step</c>.</summary>
        private void NoHandle()
        {
            Picture("orc_n"); Picture("orc_m");
            MeshDef two = Quad("orc_nowhere"); two.RenderHintId = 2; two.Textures = ["orc_nowhere", "orc_n", "", ""];
            DbId x = Thing(Model("orc_mapped", two), new Vector3(10, 10, 0));
            Thing(Model("orc_there", Quad("orc_m")), new Vector3(20, 10, 0));
            Waits("a part whose picture nobody has", 6);
            int slot = SlotOf(PartOf(x));
            (uint white, uint map) = (AlloyRenderer.StageForCheck.HandleOf(slot, 0), AlloyRenderer.StageForCheck.HandleOf(slot, 1));
            ObjectTex.Replace(x, "orc_n", "orc_m", slot: 1); FoldOnly();
            _stage!.NoWhiteHandle();
            Step("its map is another, and the stand-in has no handle"); FrameGoes();
            uint now = AlloyRenderer.StageForCheck.HandleOf(slot, 1);
            _check.Expect(white != 0 && AlloyRenderer.StageForCheck.HandleOf(slot, 0) == 0, $"it drew the stand-in by {white}, and draws nothing: {AlloyRenderer.StageForCheck.HandleOf(slot, 0)}");
            _check.Expect(map != 0 && now != 0 && now != map, $"its map was {map} and is the other: {now}");
            Fold("it has one");
            _check.Expect(AlloyRenderer.StageForCheck.HandleOf(slot, 0) == white - 1, $"it draws the stand-in by its name, and not by {AlloyRenderer.StageForCheck.HandleOf(slot, 0)}");
        }

        /// <summary>What a part draws for a picture that is loading, for one that failed and for none. No file has been read while one loads,
        /// so a leaf card is told from a wall by its mesh. Oracle: by hand; vanilla draws the last two alike.</summary>
        private void PictureNotThere()
        {
            const StandIn Own = (StandIn)(-1);   // its own picture
            static MeshDef Card(string of) { MeshDef m = Quad(of); m.TransparencyHint = 1; return m; }
            // Given a wall, a leaf card, and a wall that reflects by the alpha of its picture, for each kind; one nobody has fails as it is asked for
            Picture("orc_wall"); Picture("orc_leaf", TexCoverage.Cutout); Picture("orc_bad");
            foreach (string slow in (string[])["orc_wall", "orc_leaf"]) _on.Tex.Files[slow].Busy = 3;
            _on.Tex.Files["orc_bad"].Bad = "not a picture";
            (MeshDef Mesh, bool Shines, StandIn Loading, StandIn After)[] all =
            [
                (Quad("orc_wall"), false, StandIn.Grey, Own), (Card("orc_leaf"), false, StandIn.Clear, Own), (Quad("orc_wall"), true, StandIn.Grey, Own),
                (Quad("orc_bad"), false, StandIn.Grey, StandIn.White), (Card("orc_bad"), false, StandIn.Clear, StandIn.White), (Quad("orc_bad"), true, StandIn.Grey, StandIn.Clear),
                (Quad("null"), false, StandIn.White, StandIn.White), (Card("null"), false, StandIn.White, StandIn.White), (Quad("null"), true, StandIn.Clear, StandIn.Clear),
                (Quad("orc_nowhere"), false, StandIn.White, StandIn.White),
            ];
            int[] parts = new int[all.Length];
            for (int k = 0; k < all.Length; k++)
            {
                DbId id = Thing(Model($"orc_{k}", all[k].Mesh), new Vector3(10 * k, 10, 0));
                parts[k] = PartOf(id);
                if (!all[k].Shines) continue;
                ObjectTex.SetEnvMap(id, "orc_wall");
                _stage!.AtEnd(() => SceneDb.ObjEnvMap[id.Index] = null);
            }
            // When none has been read
            Fold("asked for");
            // Then what loads is grey, or nothing where it will be seen through, and white is for what has none
            Draws(static a => a.Loading);
            // When all have
            Waits("they come", 8);
            // Then each draws its own, and one that failed as one without
            Draws(static a => a.After);

            void Draws(Func<(MeshDef Mesh, bool Shines, StandIn Loading, StandIn After), StandIn> want)
            {
                for (int k = 0; k < all.Length; k++)
                {
                    uint has = AlloyRenderer.StageForCheck.HandleOf(SlotOf(parts[k]), 0);
                    StandIn drawn = Own;
                    for (StandIn s = StandIn.White; s <= StandIn.Clear; s++) if (has == AlloyRenderer.StageForCheck.HandleOf(s)) drawn = s;
                    _check.Expect(has != 0 && drawn == want(all[k]), $"{_by}: {all[k].Mesh.Textures[0]}, hint {all[k].Mesh.TransparencyHint}, shines {all[k].Shines}: draws {drawn} ({has}) for {want(all[k])}");
                }
            }
        }

        /// <summary>Two parts of one class and one pair beside each other, of which light falls on one: a pair is hosted in the lit
        /// stages alone, so the other is no mover of its own.</summary>
        private void PairsInTheDark()
        {
            Picture("orc_b", TexCoverage.Blended);
            Pair("orc_one", "one");
            MeshDef[] both = [Quad("orc_b"), Quad("orc_b", 1f)];
            foreach (MeshDef m in both) m.MaterialName = "orc_one";
            ModelDef model = Model("orc_two", both);
            DbId x = Thing(model, new Vector3(10, 10, 0));
            Folds("two of one pair", 2);
            ContentPrograms.SelfCheckSettle(DrawRecipe.Feat(DrawRecipe.Intern(model, 1, false)), vsStock: true, cuts: true, setsAlpha: false);
            Folds("the pair is built", 2);
            _stage!.Turn(Renderer.BlendDepth, false);
            foreach (int lit in (int[])[1, 2])
            {
                for (int k = 1; k <= 2; k++) _stage.LitAt(SlotOf(PartOf(x, k)), k == lit);
                _stage.Anew();
                for (int k = 1; k <= 2; k++) Says($"part {k} with light on {lit}", PartOf(x, k), k == lit ? Fact.Joins | Fact.Cuts : Fact.Cuts);
            }
        }

        /// <summary>A part whose object is gone draws nothing, but the name its record was given is sent like any other's.</summary>
        private void DeadRenamed()
        {
            Picture("orc_o"); Picture("orc_other");
            DbId x = Thing(Model("orc_one", Quad("orc_o")), new Vector3(10, 10, 0));
            Folds("one", 2);
            int part = PartOf(x);
            uint name = AlloyRenderer.DiffuseForCheck(SlotOf(part));
            ObjectTex.Replace(x, "orc_o", "orc_other"); FoldOnly();
            SceneDb.PartObj[part] = DbId.Make(x.Index, x.Gen + 1);
            _stage!.Pass();
            Step("its picture changes as its object goes");
            _check.Expect(AlloyRenderer.DiffuseForCheck(SlotOf(part)) != name, "the record was given another picture");
            SceneDb.PartObj[part] = x;
        }
    }
}
