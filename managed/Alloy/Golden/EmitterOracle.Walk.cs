using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>The scenes of <see cref="EmitterOracle"/> about the walk: whom it asks for what, whom it lets sleep and what wakes them.</summary>
    private sealed partial class Script
    {
        /// <summary>Every way to emit, of everything that can be emitted, on everything that can hold it, with each number an animation may drive.</summary>
        private void EmAsks()
        {
            Shard();
            PostChain.ArmedForCheck(true);
            Mtr("orp_fire", "parameter int CxEffect 1\nparameter float CxEffectVolume 12 2.5 0.6 6\nparameter float CxEffectSize 1 1.5\n");
            Picture("orp_fire");
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 12, 4), turn: About(Vector3.UnitX, 0.4f), scale: 2f);
            int[] driven =
            [
                Ctl.EmAlphaEnd, Ctl.EmAlphaStart, Ctl.EmBirthRate, Ctl.EmBounceCo, Ctl.EmColorEnd, Ctl.EmColorStart, Ctl.EmCombineTime, Ctl.EmDrag, Ctl.EmFps, Ctl.EmFrameEnd, Ctl.EmFrameStart, Ctl.EmGrav, Ctl.EmLifeExp, Ctl.EmMass, Ctl.EmP2PBezier2,
                Ctl.EmP2PBezier3, Ctl.EmParticleRot, Ctl.EmRandVel, Ctl.EmSizeStart, Ctl.EmSizeEnd, Ctl.EmSizeStartY, Ctl.EmSizeEndY, Ctl.EmSpread, Ctl.EmThreshold, Ctl.EmVelocity, Ctl.EmXSize, Ctl.EmYSize, Ctl.EmBlurLength, Ctl.EmLightningDelay,
                Ctl.EmLightningRadius, Ctl.EmLightningScale, Ctl.EmDetonate,
            ];
            foreach (string way in Manners)
                foreach (string what in (string[])["sprites", "stones", "gas", "mist", "dust"])
                    foreach (string where in (string[])["standing", "worn", "in a hand", "flying"])
                    {
                        string who = $"{way}, {what}, {where}", name = what == "mist" ? "tnp_gmist" : what == "dust" ? "fx_step_dust" : where == "flying" ? "vpr_asked" : "orp_asked";
                        NodeDef Asked(uint flags, string render) => Puff(way, flags, d =>
                        {
                            (d.Render, d.RenderOrder, d.Loop, d.BlastRadius, d.BlastLength, d.DeadSpace, d.XGrid, d.YGrid) = (render, 3, true, 3f, 0.5f, 0.25f, 4, 4);
                            if (what == "stones") d.ChunkName = "orp_shard";
                            if (what == "gas") d.Texture = "orp_fire";
                        }, Says(Ctl.EmFrameStart, 1f), Says(Ctl.EmFrameEnd, 7f), Says(Ctl.EmBirthRate, way == "Single" ? 1f : 5f));
                        ModelDef m = Fx(name, Asked(Bounces | Any | Windy, "Motion_Blur"), Asked(Bezier | WithSpeed | OfPart, "Linked"), Asked(P2p | Inherits | OfOwner, "Normal"));
                        DbId man = where is "worn" or "in a hand" ? Puffs(Fx("orp_man"), new Vector3(0, 6, 0), ObjFlag.Creature) : default;
                        DbId a = Puffs(m, new Vector3(0, 6, 1), where == "worn" ? ObjFlag.Creature : ObjFlag.None, About(Vector3.UnitY, 0.3f), 1.5f);
                        if (where == "worn") SceneDb.SetAttachTo(a.Index, man);
                        if (where == "in a hand") { SceneDb.ObjAttachPart[a.Index] = PartOf(man, 0); SceneDb.SetAttachTo(a.Index, man); SceneDb.Touch(a, Dirty.Tree | Dirty.Xform); }
                        int[] emit = [.. Enumerable.Range(0, m.Nodes.Length).Where(k => m.Nodes[k].Kind == NodeKind.Emitter)];
                        foreach (int k in emit) if (k + 1 < m.Nodes.Length && m.Nodes[k + 1].Kind == NodeKind.Reference) Aims(a, goal, k);
                        SceneDb.PartScale[PartOf(a, emit[0])] = 0.5f;
                        Fold($"{who}, first");
                        AsOne($"{who}, second", () => Fold("on"));
                        foreach (int k in emit) Asks(a, k);
                        Fold($"{who}, asked");
                        AsOne($"{who}, each number", () =>
                        {
                            foreach (int type in driven)
                            {
                                foreach (int k in emit) Drives(a, type, 1.25f, 0.5f, 0.75f, k: k);
                                foreach (int k in emit) Asks(a, k);
                                if (where == "flying") Moved(a, SceneDb.ObjPos[a.Index] + new Vector3(0.375f, 0, 0));
                                Fold($"{type}");
                            }
                        });
                        Folds($"{who}, all of them driven", 2);
                        foreach (int k in emit) DbEmitterChannels.Forget(PartOf(a, k));
                        AsOne($"{who}, let go", () => Folds("on", 2));
                        Ends(a); if (!man.IsNull) Ends(man);
                        AsOne($"{who}, gone", () => Fold("gone"));
                    }
            PostChain.ArmedForCheck(false);
        }

        /// <summary>Emitters on every side of the eye, near enough that each plane of what it sees is the one that shuts them out.</summary>
        private void EmPlanes()
        {
            ModelDef m = Fx("orp_planes", Puff("Single", 0, static d => d.Loop = true, Says(Ctl.EmVelocity, 0f), Says(Ctl.EmRandVel, 0f), Says(Ctl.EmMass, 0f), Says(Ctl.EmLifeExp, 1f)));
            _puffs!.Look(Vector3.Zero, Vector3.UnitY, 40f);
            DbId a = Puffs(m, new Vector3(0, 5, 0));
            Folds("one before the eye", 3);
            (string, Vector3)[] ways = [("behind", -Vector3.UnitY), ("far", Vector3.UnitY), ("to the left", new Vector3(-1, 0.5f, 0)), ("to the right", new Vector3(1, 0.5f, 0)), ("above", new Vector3(0, 0.5f, 1)), ("below", new Vector3(0, 0.5f, -1))];
            foreach ((string name, Vector3 way) in ways)
                AsOne(name, () =>
                {
                    float from = name == "far" ? 36f : 0f, step = name == "far" ? 0.25f : 0.0625f;
                    for (int k = 0; k < 48; k++) { Moved(a, way * (from + k * step)); Fold($"{k} out"); }
                    for (int k = 47; k >= 0; k -= 3) { Moved(a, way * (from + k * step)); Fold($"{k} back"); }
                });
            Moved(a, new Vector3(0, -0.8f, 0)); Folds("a little behind", 4);
            foreach (float far in (float[])[3f, 0.5f, 40f]) { Moved(a, new Vector3(0, 4, 0)); _puffs.Look(Vector3.Zero, Vector3.UnitY, far); Folds($"it sees as far as {far.ToString(CultureInfo.InvariantCulture)}", 3); }
        }

        /// <summary>The first living object among an emitter's own references is what it is aimed by, and no other.</summary>
        private void EmAimedBy()
        {
            DbId one = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3)), two = Puffs(Fx("orp_goal"), new Vector3(-6, 12, 1));
            foreach (string way in (string[])["Fountain", "Lightning"])
            {
                ModelDef m = Fx("orp_kin", Puff(way, way == "Fountain" ? P2p : 0));   // 0 the root, 1 the emitter, 2 its reference
                NodeDef Node(string name, int index, int parent, NodeKind kind) => new() { Name = name, Index = index, Parent = parent, Kind = kind };
                m.Nodes[1].Children = [2, 3, 5];
                m.Nodes = [m.Nodes[0], m.Nodes[1], Node("dummy", 2, 1, NodeKind.Dummy), Node("under", 3, 2, NodeKind.Reference), Node("first", 4, 1, NodeKind.Reference), Node("second", 5, 1, NodeKind.Reference), Node("beside", 6, 0, NodeKind.Reference)];
                (m.Nodes[1].Children, m.Nodes[2].Children, m.Nodes[0].Children) = ([2, 4, 5], [3], [1, 6]);
                m.NodeByName.Clear();
                foreach (NodeDef n in m.Nodes) m.NodeByName[n.Name] = n.Index;
                DbId a = Puffs(m, new Vector3(0, 5, 1));
                void Refers(int k, DbId to, string what) { SceneDb.PartRefObj[PartOf(a, k)] = to; Folds($"{way}: {what}", 3); }
                Folds($"{way}: at nothing", 3);
                Refers(3, one, "what is below another node is not its own"); Refers(6, one, "nor what is beside it");
                Refers(5, two, "the second alone"); Refers(4, one, "the first goes before it"); Refers(5, default, "the first alone");
                Refers(5, two, "both again");
                DbId dead = Puffs(Fx("orp_goal"), new Vector3(0, 20, 0));
                Refers(4, dead, "the first is a third"); Ends(dead); Folds($"{way}: which goes, and the second is left", 3);
                Moved(a, new Vector3(0, -60, 1)); Folds($"{way}: behind the camera and aimed", 3); Refers(5, default, "there at nothing"); Refers(5, two, "and there aimed again");
                Moved(a, new Vector3(0, 5, 1)); Folds($"{way}: back", 2);
                Ends(a); Fold($"{way}: gone");
            }
        }

        /// <summary>An event of an object sets off its own explosions and those of what was appended to it, however deep, and of nothing else.</summary>
        private void EmSetsOff()
        {
            ModelDef sub = Fx("orp_sub", Puff("Explosion"), Puff()), deep = Fx("orp_deep", Puff("Explosion"));
            var turns = new NodeDef { Name = "deeper", Index = 3, Parent = 0, Kind = NodeKind.Reference, Reference = new ReferenceDef { Model = "orp_deep" } };
            sub.Nodes[0].Children = [1, 2, 3]; sub.Nodes = [.. sub.Nodes, turns]; sub.NodeByName["deeper"] = 3;
            ModelDef host = Fx("orp_host", Puff("Explosion"), Puff("Single"), Puff("Lightning"), Puff("Explosion", 0, static d => d.Update = "eXPLOSION"));
            var at = new NodeDef { Name = "at", Index = host.Nodes.Length, Parent = 0, Kind = NodeKind.Reference, Reference = new ReferenceDef { Model = "orp_sub" } };
            var kid = Puff("Explosion"); (kid.Name, kid.Index, kid.Parent) = ("kid", at.Index + 1, at.Index);
            at.Children = [kid.Index]; host.Nodes[0].Children = [.. host.Nodes[0].Children, at.Index]; host.Nodes = [.. host.Nodes, at, kid]; host.NodeByName["at"] = at.Index; host.NodeByName["kid"] = kid.Index;
            Func<string, ModelDef?> was = PartTree.ResolveModel;
            Action<DbId, int, string>? told = PartTree.OnReference;
            (PartTree.ResolveModel, PartTree.OnReference) = (n => n == "orp_sub" ? sub : n == "orp_deep" ? deep : null, null);
            try
            {
                DbId tree = Puffs(host, new Vector3(0, 6, 1)); Burst(tree, "detonate"); Folds("its own and its reference node's child", 3);
                PartTree.Build(tree, host, new PartTree.TreeOptions { ExpandReferences = true }); SceneDb.Touch(tree, Dirty.Tree | Dirty.Xform);
                Folds("grown by two models that were put in their places", 2);
                Burst(tree, "DETONATE"); Folds("which are nobody's to set off", 3);
                Ends(tree); Fold("it is gone");
                DbId top = Puffs(Fx("orp_top", Puff("Explosion")), new Vector3(0, 6, 1));
                var chain = new List<DbId> { top };
                for (int k = 1; k <= 10; k++) { DbId next = Puffs(deep, new Vector3(k * 0.5f, 6, 1)); SceneDb.PieceLink(chain[^1], next); SceneDb.SetAttachTo(next.Index, chain[^1]); chain.Add(next); }
                Burst(top, "detonate"); Folds("ten pieces, each of the one before", 3);
                Burst(chain[5], "detonate"); Folds("from the middle on", 3);
                DbId side = Puffs(deep, new Vector3(-1, 6, 1)), refers = Puffs(host, new Vector3(-2, 6, 1)), instance = Puffs(deep, new Vector3(-3, 6, 1));
                SceneDb.PieceLink(top, side); SceneDb.PieceLink(refers, instance); SceneDb.SetAttachPart(instance.Index, PartOf(refers, at.Index)); SceneDb.PartRefObj[PartOf(refers, at.Index)] = instance;
                Burst(top, "detonate"); Folds("a second piece of the first", 2);
                Burst(refers, "detonate"); Folds("what a reference holds is an object of its own", 3);
                SceneDb.PartRefObj[PartOf(refers, at.Index)] = default; Burst(refers, "detonate"); Folds("and a piece once it does not", 3);
                Ends(chain[2]); Folds("a piece goes", 2); Burst(top, "detonate"); Folds("and what hung from it with it", 3);
                Burst(default, "detonate"); Burst(side, ""); Folds("nobody, and no name", 2);
            }
            finally { (PartTree.ResolveModel, PartTree.OnReference) = (was, told); }
        }

        /// <summary>The model or the node of an emitter that lives, sleeps or is behind the camera is another one, and its row goes to one like it.</summary>
        private void EmReplaced()
        {
            (string Name, NodeDef N)[] kinds = [("one without a rate", Puff(more: Says(Ctl.EmBirthRate, 0f))), ("a slow one", Puff(more: [Says(Ctl.EmBirthRate, 2f), Says(Ctl.EmLifeExp, 0.1f)])), ("a burst", Puff("Explosion")), ("a flame", Puff())];
            foreach ((string name, NodeDef n) in kinds)
                foreach (bool behind in (bool[])[false, true])
                {
                    string who = $"{name}{(behind ? " behind the camera" : "")}";
                    ModelDef m = Fx("orp_old", n, Puff(more: Says(Ctl.EmBirthRate, 25f))), other = Fx("orp_new", Puff(more: Says(Ctl.EmBirthRate, 50f)), Puff("Single"));
                    DbId a = Puffs(m, behind ? new Vector3(0, -90, 1) : new Vector3(0, 5, 1));
                    Folds($"{who}: rests", 5);
                    SceneDb.PartModel[PartOf(a)] = other; Folds($"{who}: its part is of another model", 3);
                    SceneDb.PartModel[PartOf(a)] = m; Folds($"{who}: and of its own", 3);
                    SceneDb.PartNode[PartOf(a)] = 2; Folds($"{who}: its node is the next", 3);
                    SceneDb.PartNode[PartOf(a)] = 99; Folds($"{who}: and none", 2);
                    SceneDb.PartNode[PartOf(a)] = 1; Folds($"{who}: and its own", 3);
                    SceneDb.PartModel[PartOf(a)] = null; Folds($"{who}: it is of no model", 2);
                    SceneDb.PartModel[PartOf(a)] = m; Folds($"{who}: it is again", 3);
                    SceneDb.ObjModel[a.Index] = other; Folds($"{who}: its object is of another model", 3);
                    other.Classification = HitTest.ClassEffect; EmitterModels.Restate(other); Folds($"{who}: which becomes an effect", 3);
                    SceneDb.ObjModel[a.Index] = m; Folds($"{who}: and of the first", 3);
                    SceneDb.ObjModel[a.Index] = other; Folds($"{who}: an effect's from now on", 3);
                    SceneDb.ObjModel[a.Index] = null; Folds($"{who}: of none", 3);
                    other.Classification = 0; EmitterModels.Restate(other); SceneDb.ObjModel[a.Index] = m;
                    PartTree.Build(a, m); SceneDb.Touch(a, Dirty.Tree | Dirty.Xform); Folds($"{who}: its tree is grown anew", 4);
                    n.Emitter!.Update = n.Emitter.Update == "Single" ? "Fountain" : "Single"; EmitterModels.Restate(m); Folds($"{who}: its model says something else", 3); n.Emitter.Update = name == "a burst" ? "Explosion" : "Fountain"; EmitterModels.Restate(m);
                    Ends(a); Fold($"{who}: gone");
                }
        }

        /// <summary>An emitter that stays where it is while its owner moves, and one that moves while its owner stays.</summary>
        private void EmAgainst()
        {
            foreach ((string name, NodeDef n) in ((string, NodeDef)[])[("a trail", Puff("Fountain", OfOwner, static d => d.SpawnType = 1)), ("a trail by its part", Puff("Fountain", OfPart, static d => d.SpawnType = 1)), ("a trail with its speed", Puff("Fountain", OfOwner | WithSpeed, static d => d.SpawnType = 1)),
                                                                       ("a slow one", Puff("Fountain", OfOwner, null, Says(Ctl.EmBirthRate, 1.5f), Says(Ctl.EmLifeExp, 0.1f))), ("a slow one by its part", Puff("Fountain", OfPart, null, Says(Ctl.EmBirthRate, 1.5f), Says(Ctl.EmLifeExp, 0.1f)))])
            {
                DbId a = Puffs(Fx("orp_against", n), new Vector3(0, 5, 1));
                Folds($"{name}: rests", 4);
                for (int k = 1; k <= 24; k++)
                {
                    float by = k * 0.03125f;
                    if (k <= 12) { SceneDb.PartPos[PartOf(a)] = new Vector3(-by, 0, 0); SceneDb.TouchPart(PartOf(a), Dirty.Xform); Moved(a, new Vector3(by, 5, 1)); }
                    else { SceneDb.PartPos[PartOf(a)] = new Vector3(-0.375f, by - 0.375f, 0); SceneDb.TouchPart(PartOf(a), Dirty.Xform); SceneDb.Touch(a, Dirty.Xform); }
                    if (k % 4 == 1) Fold($"{name}: {(k <= 12 ? "its owner" : "it")} moves, frame {k}"); else AsOne($"{name}: {(k <= 12 ? "its owner" : "it")} moves, frame {k}", () => Fold("on"));
                }
                Runs($"{name}: rests again", 40, 2);
                Ends(a); Fold($"{name}: gone");
            }
        }

        /// <summary>More asleep than there is room for at first, half of whom go: their places are taken again.</summary>
        private void EmManyAsleep()
        {
            ModelDef mute = Fx("orp_mute", Puff(more: Says(Ctl.EmBirthRate, 0f)), Puff("Explosion")), slow = Fx("orp_slowly", Puff(more: [Says(Ctl.EmBirthRate, 1f), Says(Ctl.EmLifeExp, 0.1f)]));
            List<DbId> all = [.. Enumerable.Range(0, 180).Select(k => Puffs(k % 3 == 2 ? slow : mute, new Vector3(k % 20 - 10, 5 + k / 20, 1)))];
            Folds("they fall asleep", 5);
            for (int round = 0; round < 4; round++)
            {
                foreach (DbId id in all.Where((_, k) => k % 4 == round).ToArray()) Ends(id);
                all.RemoveAll(static id => !SceneDb.Objects.Valid(id));
                Folds($"round {round}: some go", 2);
                all.AddRange(Enumerable.Range(0, 60).Select(k => Puffs(k % 2 == 0 ? slow : mute, new Vector3(k % 20 - 10, 20 + k / 20, 1))));
                Folds($"round {round}: others come", 4);
                foreach (DbId id in all.Where((_, k) => k % 5 == round)) Drives(id, Ctl.EmBirthRate, 30f);
                Folds($"round {round}: some wake", 3);
                _puffs!.Look(new Vector3(0, -20, 6), round % 2 == 0 ? -Vector3.UnitY : Vector3.UnitY); Folds($"round {round}: the camera turns", 3);
            }
        }

        /// <summary>The camera leaves everybody for longer than a slot is kept, comes back between, jumps, and sees two scenes in turn.</summary>
        private void EmLookAway()
        {
            ModelDef m = Fx("orp_away", Puff(), Puff("Explosion", def: static d => d.BlastRadius = 2f), Puff("Fountain", OfOwner, static d => d.SpawnType = 1), Puff(more: [Says(Ctl.EmBirthRate, 1f), Says(Ctl.EmLifeExp, 0.1f)]), Puff(more: Says(Ctl.EmBirthRate, 0f)), Puff("Lightning"));
            Shard();
            ModelDef stones = Fx("orp_awayc", Puff(def: static d => d.ChunkName = "orp_shard", more: Says(Ctl.EmLifeExp, 0.5f)));
            DbId[] all = [Puffs(m, new Vector3(0, 5, 1)), Puffs(m, new Vector3(3, 9, 1), scale: 2f), Puffs(stones, new Vector3(-3, 6, 1))];
            Folds("before", 6);
            foreach (int away in (int[])[1, 31, 33, 118, 130, 400])
            {
                _puffs!.Look(new Vector3(0, -20, 6), -Vector3.UnitY); Runs($"away for {away}", away, 1);
                if (away == 130) { Moved(all[0], new Vector3(1, 5, 1)); Drives(all[1], Ctl.EmLifeExp, 1f); }
                _puffs.Look(new Vector3(0, -20, 6), Vector3.UnitY); Folds($"back after {away}", 3); Runs($"and on after {away}", 12);
            }
            for (int k = 0; k < 8; k++) { _puffs!.Look(k % 2 == 0 ? new Vector3(500, 500, 6) : new Vector3(0, -20, 6), Vector3.UnitY); Folds($"it jumps, {k}", 2); }
            foreach (float dt in (float[])[1f / 240f, 0.25f]) { _puffs!.Dt = dt; Runs($"frames of {dt.ToString(CultureInfo.InvariantCulture)}", 70); }
        }

        /// <summary>A blast in mist: the mist takes some of its emitters, and what goes off parts it.</summary>
        private void EmMistBlast()
        {
            ModelDef mist = Fx("tnp_gmist", Puff()), boom = Fx("orp_mboom", Puff("Explosion", def: static d => d.BlastRadius = 4f, more: Says(Ctl.EmBirthRate, 6f))), bolt = Fx("vpr_mboom", Puff("Explosion", def: static d => d.BlastRadius = 4f, more: Says(Ctl.EmBirthRate, 6f)));
            using (MistFixture.Switches.Force())
            {
                MistFixture.Fogged(MistFixture.Flat(), Vector3.Zero);
                DbId[] fog = [.. Enumerable.Range(0, 12).Select(k => Puffs(mist, new Vector3(k % 4 * 3 - 5, 4 + k / 4 * 3, 0.5f)))];
                DbId a = Puffs(boom, new Vector3(0, 6, 1)), b = Puffs(bolt, new Vector3(4, 6, 1));
                Folds("fog", 4);
                Asks(a); Folds("it goes off in it", 3);
                Asks(b); Folds("so does a bolt that rests", 2);
                for (int k = 1; k <= 5; k++) { Moved(b, new Vector3(4 - k * 0.75f, 6, 1)); if (k == 3) Asks(b); Fold($"and one that flies, frame {k}"); }
                foreach (DbId id in fog.Take(6)) Ends(id); Folds("half of the fog goes", 2);
                _puffs!.Look(new Vector3(0, -20, 6), -Vector3.UnitY); Folds("nobody looks", 3); _puffs.Look(new Vector3(0, -20, 6), Vector3.UnitY); Folds("one looks", 2);
                SceneDb.PartFade[PartOf(fog[8])] = 0.5f; Folds("some of it under a roof", 2);
            }
            Folds("no mist of ours", 3);
        }

        /// <summary>What one emitter by itself is told while it sleeps: with nobody beside it the least and the largest reach are its own.</summary>
        private void EmTouched()
        {
            ModelDef plain = Fx("orp_touched", Puff());
            DbId a = Puffs(plain, new Vector3(0, -90, 1)); Folds("behind the camera", 4);
            SceneDb.PartPos[PartOf(a)] = new Vector3(0, 95, 0); SceneDb.TouchPart(PartOf(a), Dirty.Xform); Folds("its part alone comes before it", 4);
            SceneDb.PartPos[PartOf(a)] = default; SceneDb.TouchPart(PartOf(a), Dirty.Xform); Folds("and goes back", 4);
            Ends(a); Fold("gone");
            a = Puffs(plain, new Vector3(0, -90, 1), scale: 2f); Drives(a, Ctl.EmLifeExp, 1f); Folds("driven behind the camera, twice as large", 4);
            Seam.ObjectSlots.ApplyScale(a, 0, 1f, 0); SceneDb.Touch(a, Dirty.Xform); Folds("it shrinks", 3); Drives(a, Ctl.EmLifeExp, 1.5f); Folds("and is driven", 3);
            Ends(a); Fold("gone too");
            foreach (string way in Manners)
            {
                a = Puffs(Fx("orp_touched_w", Puff(way, Windy, more: Says(Ctl.EmBirthRate, 0f))), new Vector3(0, 5, 1)); Folds($"{way}: rests", 4);
                AlloyWind.ForCheck.Blows(new Vector3(2, 1, 0)); Folds($"{way}: the wind rises", 3); AlloyWind.ForCheck.Blows(default); Folds($"{way}: and falls", 3);
                Drives(a, Ctl.EmBirthRate, 4f); Folds($"{way}: it has a rate", 3); Drives(a, Ctl.EmBirthRate, 0f); Folds($"{way}: and none", 3); Ends(a); Fold($"{way}: gone");
            }
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3));
            a = Puffs(Fx("orp_touched_b", Puff("Lightning", more: Says(Ctl.EmBirthRate, 0f))), new Vector3(0, 5, 1)); Aims(a, goal); Folds("a bolt of no links", 4);
            Drives(a, Ctl.EmBirthRate, 6f); Folds("of six", 3); Drives(a, Ctl.EmBirthRate, 0f); Folds("and none", 4); Aims(a, default); Folds("at nothing", 3); Drives(a, Ctl.EmBirthRate, 6f); Folds("six at nothing", 3); Aims(a, goal); Folds("six again", 3);
            Ends(a); Fold("the bolt is gone");
            DbId bare = Puffs(Fx("orp_bare"), new Vector3(0, 5, 1)); Folds("one that emits nothing", 3);
            PartTree.Build(bare, plain); SceneDb.Touch(bare, Dirty.Tree | Dirty.Xform); Folds("and then does", 3); Ends(bare); Fold("until it is gone");
            a = Puffs(Fx("orp_viewed", Puff("Explosion"), Puff("Single", more: Says(Ctl.EmBirthRate, 0f)), Puff("Explosion", def: static d => d.BlastRadius = 2f)), new Vector3(0, 5, 1)); Asks(a); Asks(a, 3); Drives(a, Ctl.EmBirthRate, 1f, k: 2); Folds("each has gone off", 3); Drives(a, Ctl.EmBirthRate, 0f, k: 2); Runs("and rests", 40);
            _puffs!.Views = 2; Runs("seen twice a frame", 150, 2); _puffs.Views = 1; Runs("and once", 150, 2); Ends(a);
        }

        /// <summary>A trail that never rests, at a pace that gives birth in some frames alone; one whose rate goes and comes while it moves.</summary>
        private void EmLeast()
        {
            foreach ((string name, uint flags) in ((string, uint)[])[("plain", 0), ("by its owner", OfOwner), ("by its part", OfPart), ("with its speed", WithSpeed)])
            {
                DbId a = Puffs(Fx("orp_least", Puff("Fountain", flags, static d => d.SpawnType = 1)), new Vector3(0, 5, 1));
                AsOne($"{name}: it moves from the first", () => { for (int k = 1; k <= 20; k++) { Moved(a, new Vector3(k * 0.02f, 5, 1)); Fold($"{k}"); } });
                Folds($"{name}: and rests", 3); Ends(a);
                foreach (string way in (string[])["Fountain", "Single"])
                {
                    DbId b = Puffs(Fx("orp_least_r", Puff(way, flags)), new Vector3(0, 5, 1)); Folds($"{name}, {way}: some are born", 6);
                    Drives(b, Ctl.EmBirthRate, 0f); Drives(b, Ctl.EmLifeExp, 0.03125f); Folds($"{name}, {way}: and no more", 6);
                    Moved(b, new Vector3(2, 5, 1)); Folds($"{name}, {way}: it moves", 2); Drives(b, Ctl.EmLifeExp, 1f); Drives(b, Ctl.EmBirthRate, way == "Single" ? 1f : 40f); Folds($"{name}, {way}: some again", 4); Ends(b);
                }
                Fold($"{name}: gone");
            }
        }

        /// <summary>Whose creature a blast is on, by one that is worn on one and by one worn on a rider, and what it glows by.</summary>
        private void EmWhoseBlast()
        {
            NodeDef Bomb(params ControllerTrack[] more) => Puff("Explosion", 0, static d => d.BlastRadius = 3f, [Says(Ctl.EmBirthRate, 3f), .. more]);
            foreach ((string who, ObjFlag man, ObjFlag hat) in ((string, ObjFlag, ObjFlag)[])[("a hat on a hat on somebody", ObjFlag.Creature, ObjFlag.None), ("a hat on somebody on a cart", ObjFlag.None, ObjFlag.Creature), ("a crate on a cart", ObjFlag.None, ObjFlag.None)])
            {
                DbId first = Puffs(Fx("orp_first"), new Vector3(0, 6, 0), man), then = Puffs(Fx("orp_then"), new Vector3(0, 6, 1), hat), a = Puffs(Fx("orp_whose", Bomb()), new Vector3(0, 6, 1));
                SceneDb.SetAttachTo(then.Index, first); SceneDb.SetAttachTo(a.Index, then);
                Folds($"{who}: rests", 2); Asks(a); Folds($"{who}: goes off", 2);
                for (int k = 1; k <= 4; k++) { Moved(a, new Vector3(k * 0.5f, 6, 1)); if (k == 3) Asks(a); Fold($"{who}: is carried fast, frame {k}"); }
                foreach (DbId id in (DbId[])[a, then, first]) Ends(id);
                Fold($"{who}: gone");
            }
            NodeDef Lamp(params float[] colour) => new() { Name = "lamp", Kind = NodeKind.Light, Parent = 0, Light = new LightDef(), Controllers = [Says(Ctl.LightColor, colour)] };
            ControllerTrack grey = Says(Ctl.EmColorStart, 0.5f, 0.5f, 0.5f), dim = Says(Ctl.EmColorStart, 0.1f, 0f, 0f), red = Says(Ctl.EmColorStart, 0.9f, 0.2f, 0.1f);
            foreach ((string name, NodeDef[] beside, ControllerTrack own) in ((string, NodeDef[], ControllerTrack)[])[("a dark lamp", [Lamp(0.1f, 0.1f, 0.1f)], red), ("a lamp", [Lamp(0.1f, 0.6f, 0.9f)], red), ("a dark lamp and a lit one", [Lamp(0f, 0f, 0.12f), Lamp(0.2f, 0.4f, 0.8f)], red),
                                                                                                                 ("half a lamp", [Lamp(0.9f)], red), ("a lamp of no number", [Lamp(float.NaN, 0.9f, 0.9f)], red), ("grey", [], grey), ("grey beside a red one", [Puff(more: red)], grey), ("dim beside a grey and a red one", [Puff(more: grey), Puff(more: red)], dim)])
            {
                ModelDef m = Fx("orp_tinted", [Bomb(own), .. beside.Where(static n => n.Kind == NodeKind.Emitter)]);
                foreach (NodeDef lamp in beside.Where(static n => n.Kind == NodeKind.Light)) { lamp.Index = m.Nodes.Length; m.Nodes[0].Children = [.. m.Nodes[0].Children, lamp.Index]; m.Nodes = [.. m.Nodes, lamp]; }
                DbId a = Puffs(m, new Vector3(0, 6, 1)); Fold($"{name}: rests"); Asks(a); Folds($"{name}: goes off", 2); Drives(a, Ctl.EmColorStart, 0.1f, 0.9f, 0.2f); Asks(a); Folds($"{name}: driven to green", 2); Ends(a); WorldImpulses.Reset(); Fold($"{name}: gone");
            }
        }

        /// <summary>Stones that come to rest and turn, one so large that it is seen where the emitter is not, and objects that somebody else takes away.</summary>
        private void EmStonesLie()
        {
            Shard(); Shard("orp_boulder").Radius = 2f;
            _puffs!.Sim.Floor(_world, new Vector3(5, 5, 0), 4.5f);
            foreach ((string name, float bounces) in ((string, float)[])[("they lie at once", 0f), ("they bounce first", 0.4f)])
            {
                DbId a = Puffs(Fx("orp_lies", Puff("Fountain", Bounces, static d => d.ChunkName = "orp_shard", Says(Ctl.EmBounceCo, bounces), Says(Ctl.EmMass, 1f), Says(Ctl.EmLifeExp, 1f), Says(Ctl.EmBirthRate, 4f), Says(Ctl.EmParticleRot, 3f), Says(Ctl.EmSizeStart, 0.1f))), new Vector3(5, 5, 0.5f));
                Folds(name, 40); Ends(a); Fold($"{name}: gone");
            }
            DbId still = Puffs(Fx("orp_large", Puff("Fountain", 0, static d => d.ChunkName = "orp_boulder", Says(Ctl.EmVelocity, 0f), Says(Ctl.EmRandVel, 0f), Says(Ctl.EmMass, 0f), Says(Ctl.EmSizeStart, 0f), Says(Ctl.EmSizeEnd, 0f), Says(Ctl.EmXSize, 0f), Says(Ctl.EmYSize, 0f))), new Vector3(0, 5, 1), scale: 6f);
            Folds("six times as large", 6); Moved(still, new Vector3(0, -24, 6)); Folds("a little behind the eye", 6); Moved(still, new Vector3(0, -90, 1)); Folds("far behind it", 30); Ends(still); Folds("gone", 2);
            DbId taken = Puffs(Fx("orp_taken", Puff("Fountain", 0, static d => d.ChunkName = "orp_shard", Says(Ctl.EmLifeExp, 0.3f))), new Vector3(0, 5, 1));
            for (int k = 1; k <= 24; k++) { if (k > 6) foreach (DbId id in Everything()) if (id != taken && k % 3 != 0) Ends(id); Fold($"somebody takes them away, frame {k}"); }
        }

        /// <summary>The table let go, the session over, the knob turned, the mist switched on and what is no number, all while they sleep.</summary>
        private void EmAllEnds()
        {
            Shard();
            ModelDef m = Fx("orp_ends", Puff(more: Says(Ctl.EmBirthRate, 0f)), Puff("Explosion", def: static d => d.BlastRadius = 2f), Puff("Lightning"), Puff(more: [Says(Ctl.EmBirthRate, 1f), Says(Ctl.EmLifeExp, 0.1f)]), Puff("Fountain", OfOwner, static d => d.SpawnType = 1), Puff("Single", more: Says(Ctl.EmBirthRate, 0f)),
                             Puff(def: static d => d.ChunkName = "orp_shard", more: Says(Ctl.EmBirthRate, 0f)));
            (string, Action)[] ends =
            [
                ("the table is let go", EmitterSim.Reset), ("the device is lost", static () => { EmitterSim.Reset(); Particles.ContextLost(); }), ("the session ends", static () => { DbInputs.Reset(); }),
                ("its knob is off", static () => EmitterSim.Enabled.SetTransient(false)), ("and on", static () => EmitterSim.Enabled.SetTransient(true)), ("time stands", () => _puffs!.Dt = 0f), ("and goes on", () => _puffs!.Dt = 1f / 32f),
                ("the scene stands", () => SceneDb.SceneAnimOn[_world.Index] = false), ("and moves", () => SceneDb.SceneAnimOn[_world.Index] = true), ("the lens is not known", static () => FrameInputs.HasPerspective = false), ("and is", static () => FrameInputs.HasPerspective = true),
                ("there is no camera", static () => FrameInputs.HasCamera = false), ("and one", static () => FrameInputs.HasCamera = true),
            ];
            DbId a = default, b = default;
            foreach ((string name, Action end) in ends)
            {
                if (!SceneDb.Objects.Valid(a) || !EmitterTable.Has(PartOf(a))) { if (SceneDb.Objects.Valid(a)) { Ends(a); Ends(b); } a = Puffs(m, new Vector3(0, 5, 1)); b = Puffs(m, new Vector3(0, -90, 1)); }
                Folds($"before {name}", 5); end(); Folds(name, 4); Asks(a, 2); Drives(b, Ctl.EmBirthRate, 5f); Folds($"{name}, and they are asked", 3); DbEmitterChannels.Forget(PartOf(b));
            }
            foreach ((string name, Vector3 at) in ((string, Vector3)[])[("no number", new Vector3(float.NaN, 5, 1)), ("without end", new Vector3(0, float.PositiveInfinity, 1)), ("the largest", new Vector3(0, float.MaxValue, 0))])
            {
                foreach (DbId id in (DbId[])[a, b]) Moved(id, at);
                Folds($"at {name}", 4); Asks(a, 2); Folds($"goes off at {name}", 2); Moved(a, new Vector3(0, 5, 1)); Moved(b, new Vector3(0, -90, 1)); Folds($"back from {name}", 4);
            }
            foreach (float x in (float[])[float.NaN, float.PositiveInfinity, float.NegativeInfinity])
                foreach (int k in (int[])[1, 4, 5, 6]) { foreach (DbId id in (DbId[])[a, b]) Drives(id, Ctl.EmBirthRate, x, k: k); AsOne($"a rate of {x.ToString(CultureInfo.InvariantCulture)} for {k}", () => Folds("on", 3)); foreach (DbId id in (DbId[])[a, b]) DbEmitterChannels.Forget(PartOf(id, k)); Fold($"and its own again for {k} after {x.ToString(CultureInfo.InvariantCulture)}"); }
            Ends(a); Ends(b); Folds("they go", 2);
            DbId fog = Puffs(Fx("tnp_gmist", Puff(more: Says(Ctl.EmBirthRate, 0f))), new Vector3(0, 5, 0.5f)); Folds("mist that rests with the air off", 4);
            using (MistFixture.Switches.Force()) { MistFixture.Fogged(MistFixture.Flat(), Vector3.Zero); Folds("the air is on", 4); }
            Folds("and off", 4); Ends(fog);
        }

        /// <summary>A second scene is walked in the frame of the first, whose emitters are looked at and not stepped, and the first after it.</summary>
        private void EmOtherScene()
        {
            ModelDef m = Fx("orp_both", Puff(), Puff("Explosion"), Puff(more: Says(Ctl.EmBirthRate, 0f)));
            DbId a = Puffs(m, new Vector3(0, 5, 1)), b = Puffs(m, new Vector3(2, 5, 1)); Folds("one scene", 5);
            Seam.ObjectFns.ChunkJoin(b, _panel); Folds("one leaves it", 3);
            _puffs!.Other = _panel; Folds("both are seen", 5); Asks(a, 2); Asks(b, 2); Folds("both are asked", 3);
            _puffs.Views = 0; Folds("the other alone", 5); _puffs.Views = 1; Folds("both again", 4);
            Seam.ObjectFns.ChunkJoin(a, _panel); Seam.ObjectFns.ChunkJoin(b, _world); Folds("they change places", 5);
            Runs("for long", 140, 2); _puffs.Other = null; Folds("one scene again", 3); Ends(a); Folds("one goes", 2); Seam.ObjectFns.ChunkJoin(b, default); Folds("and one is nowhere", 3);
        }

        /// <summary>More kinds of emitter than are told of, and an object with two that is told of once.</summary>
        private void EmSaidNoMore()
        {
            EmitterSim.ForCheck.Dumps(true);
            DbId two = Puffs(Fx("orp_two", Puff(), Puff("Single")), new Vector3(0, 5, 1)); Seam.ObjectFns.ChunkJoin(two, _panel); Folds("two of one object elsewhere", 3);
            EmitterSim.ForCheck.Dumps(false);
            Folds("the first are told of", 2);
            for (int round = 0; round < 5; round++)
            {
                int from = round * 60;
                DbId[] all = [.. Enumerable.Range(0, 60).Select(k => Puffs(Fx($"orp_k{from + k}", Puff(k % 2 == 0 ? "Fountain" : "Single", more: Says(Ctl.EmBirthRate, k % 3 == 0 ? 0f : 1f))), new Vector3(k % 10 - 5, k % 7 == 0 ? -90 : 5, 1)))];
                Folds($"sixty more, {round}", 4);
                foreach (DbId id in all) Ends(id);
            }
        }
    }
}
