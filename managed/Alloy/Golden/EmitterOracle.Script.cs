using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy;

internal static partial class RecipeOracle
{
    /// <summary>The rows of <see cref="EmitterOracle"/>: its scenes on this oracle's host.</summary>
    internal static List<string> EmitterRows(Checker check, ExtenderLog log, StringBuilder? said) => Script.EmitterRows(check, log, said);

    private sealed partial class Script
    {
        /// <summary>The emitters of the scene that runs, when it is one of <see cref="EmitterOracle"/>'s, and whether its rows are.</summary>
        private EmitStage? _puffs;
        private bool _emits;

        internal static List<string> EmitterRows(Checker check, ExtenderLog log, StringBuilder? said)
        {
            var s = new Script { _check = check, _log = log, _said = said, _emits = true };
            RunSeats(s.PlayEmitters);
            return s._rows;
        }

        private void PlayEmitters()
        {
            Emit("each way to emit", EmKinds);
            Emit("each way to draw", EmLooks);
            Emit("who comes and goes", EmComings);
            Emit("bursts", EmBursts);
            Emit("a picture late", EmLatePictures);
            Emit("blasts", EmBlasts);
            Emit("driven", EmDriven);
            Emit("played", EmPlayed);
            Emit("carried", EmCarried);
            Emit("trails", EmTrails);
            Emit("small and large", EmScaled);
            Emit("at a target", EmTargets);
            Emit("lightning", EmBolts);
            Emit("chunks", EmChunks);
            Emit("chunks of chunks", EmChunkTrees);
            Emit("the ground", EmGround);
            Emit("gas", EmGas);
            Emit("who sleeps", EmSleep);
            Emit("the camera", EmCamera);
            Emit("the order", EmOrder);
            Emit("handed on", EmHandedOn);
            Emit("blocks", EmBlocks);
            Emit("turned away from", EmForgotten);
            Emit("time", EmTime);
            Emit("wind", EmWind);
            Emit("two views and none", EmViews);
            Emit("roofs and fog", EmFaded);
            Emit("mist and dust", EmTaken);
            Emit("knobs", EmKnobs);
            Emit("not finite", EmNotFinite);
            Emit("told of", EmTold);
            Emit("an area ends", EmAreaEnds);
            Emit("two changes at once", EmPairs);
            Emit("a long session", EmLong);
            Emit("blasts of stones", EmStoneBlasts);
            Emit("a picture late and unseen", EmLateUnseen);
            Emit("a blast and its own object", EmOwnObject);
            Emit("everything asked of each", EmAsks);
            Emit("beside the eye", EmPlanes);
            Emit("whom it is aimed by", EmAimedBy);
            Emit("who sets off whom", EmSetsOff);
            Emit("another model", EmReplaced);
            Emit("against its owner", EmAgainst);
            Emit("many asleep", EmManyAsleep);
            Emit("a long look away", EmLookAway);
            Emit("mist beside a blast", EmMistBlast);
            Emit("touched in their sleep", EmTouched);
            Emit("the least that wakes", EmLeast);
            Emit("whose blast it is", EmWhoseBlast);
            Emit("stones that lie", EmStonesLie);
            Emit("asleep when all ends", EmAllEnds);
            Emit("another scene too", EmOtherScene);
            Emit("said no more", EmSaidNoMore);
        }

        private void Emit(string name, Action play) => Seats(name, () =>
        {
            foreach (string kind in EmitStage.Kinds) _said_was.Remove(kind);
            Picture("orp_smoke"); Picture("orp_spark");
            using (_puffs = new EmitStage(this))
            {
                play();
                foreach (DbId id in Everything()) Ends(id);
                Folds("everybody leaves", 2);
            }
            _puffs = null;
        });

        private void EmitRow(string key)
        {
            if (_puffs == null) return;
            foreach ((string kind, string what) in _puffs.Rows(_said, key))
            {
                if (_said_was.GetValueOrDefault(kind) != what) _rows.Add($"{kind}\t{key}\t{what}");
                _said_was[kind] = what;
            }
        }

        /// <summary>A frame of the emitters in the game's order: the wind's clock, the animations, the settling, the fold, the impulses of the
        /// air, the emitters, the particle pass.</summary>
        private sealed class EmitStage : IDisposable
        {
            internal static readonly string[] Kinds = ["walk", "births", "slots", "state", "sleep", "particles", "order", "chunks", "ask", "asked", "air", "mist", "held", "handed", "drawn", "said"];
            private readonly Script _s;
            internal readonly List<string> Heard = [];
            internal readonly EmitterSim.ForCheck Sim;
            private readonly AlloyWind.ForCheck _wind = new();
            private readonly UniformPins _pins = new();
            private readonly bool _hdr = PostChain.Armed;
            /// <summary>Seconds a frame takes, how often it is seen, and what of it runs.</summary>
            internal float Dt = 1f / 32f;
            internal int Views = 1;
            internal bool Draws = true, Steps = true, Late;
            /// <summary>A scene that is seen after the world's views.</summary>
            internal DbId? Other;
            private int _frame;

            internal EmitStage(Script s)
            {
                _s = s;
                DbInputs.Reset();
                DbEmitterChannels.Attach();
                Sim = new EmitterSim.ForCheck(Heard.Add);
                SceneDb.SceneAnimOn[s._world.Index] = true;
                SceneDb.SceneName[s._world.Index] = "";
                Particles.ContextLost();
                WorldImpulses.Reset();
                AirScene.Reset();
                GroundMist.Reset();
                Held(Air.Quality, Air.Levels[0]); Held(ViewKnobs.Wind, true); Held(WorldImpulses.Enabled, true); Held(Particles.Enabled, true);
                Held(PoseScript.Knob("crossfade"), false);   // (as it was recorded, when nobody had declared it yet)
                Look(new Vector3(0, -20, 6), Vector3.UnitY);
            }

            /// <summary><paramref name="k"/> at <paramref name="v"/> until the scene is over.</summary>
            internal void Held<T>(Knob<T> k, T v) => _pins.Hold(k.V, k.SetTransient, v);

            internal void Look(Vector3 from, Vector3 along, float far = 200f)
            {
                Vector3 fwd = Vector3.Normalize(along), right = Vector3.Normalize(Vector3.Cross(fwd, Vector3.UnitZ)), up = Vector3.Cross(right, fwd);
                (FrameInputs.HasCamera, FrameInputs.HasPerspective, FrameInputs.CameraPos, FrameInputs.SceneCamFwd) = (true, true, from, fwd);
                FrameInputs.CameraRot = Quaternion.CreateFromRotationMatrix(new Matrix4x4(right.X, right.Y, right.Z, 0, up.X, up.Y, up.Z, 0, -fwd.X, -fwd.Y, -fwd.Z, 0, 0, 0, 0, 1));
                (FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar) = (60f, 1.5f, 0.1f, far);
            }

            public void Dispose()
            {
                Sim.Dispose();
                _pins.Dispose();
                _wind.Dispose();
                PostChain.ArmedForCheck(_hdr);
                Particles.ContextLost();
                WorldImpulses.Reset();
                AirScene.Reset();
                GroundMist.Reset();
                DbInputs.Reset();
            }

            internal void Begin()
            {
                AlloyWind.Tick(0, Dt);
                if (Steps) DbAnim.Animate(_s._world, Dt);
                DbAnim.Settle();
            }

            internal void Pass()
            {
                WorldImpulses.Frame(_s._world, ++_frame, Dt);
                for (int v = 0; v < Views; v++) Sim.Step(_s._world, Dt, again: v > 0);
                if (Other is { } other) Sim.Step(other, Dt, again: Views > 0);
            }

            internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? said, string key)
            {
                Action<string>? all = said == null ? null : line => said.Append(key).Append('\t').Append(line).Append('\n');
                foreach ((string, string) row in Sim.Rows(all)) yield return row;
                yield return ("air", $"{AlloyWind.ForCheck.Said()}, {Impulses()}");
                yield return ("mist", GroundMist.EmittedForCheck());
                if (Draws) foreach ((string, string) row in Particles.RowsForCheck(all)) yield return row;
                yield return ("held", string.Join(' ', _s._on.Tex.Files.Keys.Where(static f => f.StartsWith("orp_", StringComparison.Ordinal)).Select(static f => $"{f} {TexRegistry.RefsOf(f)}")));
                yield return ("said", Heard.Count == 0 ? "-" : EmitterSim.ForCheck.List([.. Heard], all, " | "));
                Heard.Clear();
                EmitterSim.ForCheck.Period();
            }

            private static string Impulses()
            {
                Span<Vector4> a = stackalloc Vector4[8], b = stackalloc Vector4[8], c = stackalloc Vector4[8], d = stackalloc Vector4[8], e = stackalloc Vector4[8];
                int waves = WorldImpulses.PackWaves(a, b, c, d, e);
                string first = "";
                for (int i = 0; i < waves; i++) first += $" {Vec(a[i])} {Vec(b[i])} {Vec(c[i])} {Vec(d[i])} {Vec(e[i])}";
                int wakes = WorldImpulses.PackWakes(a, b, c);
                string second = "";
                for (int i = 0; i < wakes; i++) second += $" {Vec(a[i])} {Vec(b[i])} {Vec(c[i])}";
                return $"{waves} waves{(waves == 0 ? "" : $" {TexRegistry.OracleHost.Digest(first)}{first[..first.IndexOf(' ', 1)]}")}, {wakes} wakes{(wakes == 0 ? "" : $" {TexRegistry.OracleHost.Digest(second)}{second[..second.IndexOf(' ', 1)]}")}";
                static string Vec(Vector4 v) => $"{EmitterSim.ForCheck.V(new Vector3(v.X, v.Y, v.Z))}/{EmitterSim.ForCheck.F(v.W)}";
            }
        }

        // ---- the script's words ----

        private const uint P2p = 1, Bezier = 3, Windy = 4, Dyed = 8, Bounces = 0x10, Any = 0x20, Inherits = 0x40, WithSpeed = 0x80, OfOwner = 0x100, Lies = 0x200, OfPart = 0x400;   // not-an-offset: MdlNodeEmitter flag bits

        private static ControllerTrack Says(int type, params float[] v) => new() { Type = type, Columns = v.Length, Times = [0f], Values = v };

        /// <summary>An emitter as most are, and what <paramref name="more"/> says of it instead.</summary>
        private static NodeDef Puff(string update = "Fountain", uint flags = 0, Action<EmitterDef>? def = null, params ControllerTrack[] more)
        {
            var d = new EmitterDef { Update = update, Render = "Normal", Blend = "Lighten", Texture = "orp_smoke", XGrid = 1, YGrid = 1, Flags = flags };
            def?.Invoke(d);
            ControllerTrack[] usual =
            [
                Says(Ctl.EmBirthRate, update == "Single" ? 1f : 12f), Says(Ctl.EmLifeExp, 0.75f), Says(Ctl.EmVelocity, 2f), Says(Ctl.EmRandVel, 0.5f), Says(Ctl.EmSpread, 0.6f), Says(Ctl.EmMass, 0.25f),
                Says(Ctl.EmParticleRot, 1.5f), Says(Ctl.EmXSize, 30f), Says(Ctl.EmYSize, 20f), Says(Ctl.EmSizeStart, 0.5f), Says(Ctl.EmSizeEnd, 1f), Says(Ctl.EmAlphaStart, 1f), Says(Ctl.EmAlphaEnd, 0f),
                Says(Ctl.EmColorStart, 1f, 0.75f, 0.25f), Says(Ctl.EmColorEnd, 0.5f, 0.25f, 0f), Says(Ctl.EmBounceCo, 0.5f), Says(Ctl.EmCombineTime, 1f), Says(Ctl.EmDrag, 0.5f), Says(Ctl.EmGrav, 6f),
                Says(Ctl.EmP2PBezier2, 2f), Says(Ctl.EmP2PBezier3, 3f), Says(Ctl.EmThreshold, 0.25f), Says(Ctl.EmBlurLength, 4f), Says(Ctl.EmLightningDelay, 0.1f), Says(Ctl.EmLightningRadius, 0.4f), Says(Ctl.EmLightningScale, 0.3f),
            ];
            return new NodeDef { Kind = NodeKind.Emitter, ContentFlags = 0x5, Emitter = d, Controllers = [.. usual.Where(u => more.All(m => m.Type != u.Type)), .. more] };
        }

        /// <summary>A model of <paramref name="nodes"/> under a root, one that is aimed with the node it is aimed by.</summary>
        private ModelDef Fx(string name, params NodeDef[] nodes)
        {
            var all = new List<NodeDef> { new() { Name = name, Index = 0, Parent = -1 } };
            foreach (NodeDef n in nodes)
            {
                (n.Name, n.Index, n.Parent) = (n.Name.Length > 0 ? n.Name : $"n{all.Count}", all.Count, 0);
                all[0].Children = [.. all[0].Children, n.Index];
                all.Add(n);
                if ((n.Emitter!.Flags & P2p) == 0 && n.Emitter.Update != "Lightning") continue;
                n.Children = [all.Count];
                all.Add(new NodeDef { Name = $"at{all.Count}", Index = all.Count, Parent = n.Index, Kind = NodeKind.Reference });
            }
            var m = new ModelDef { Name = name, Nodes = [.. all], AnimScale = 1f };
            foreach (NodeDef n in m.Nodes) m.NodeByName[n.Name] = n.Index;
            _on.Loose.Add(m);
            return m;
        }

        private DbId Puffs(ModelDef m, Vector3 at, ObjFlag flags = ObjFlag.None, Quaternion? turn = null, float scale = 1f)
        {
            DbId id = EmitterSim.ForCheck.Spawn(m, _world, m.Name, Matrix4x4.CreateFromQuaternion(turn ?? Quaternion.Identity) * Matrix4x4.CreateTranslation(at));
            SceneDb.ObjFlags[id.Index] |= flags;
            if (scale != 1f) Seam.ObjectSlots.ApplyScale(id, 0, scale, 0);
            return id;
        }

        private static void Ends(DbId id) { if (SceneDb.Objects.Valid(id)) Seam.ObjectSlots.DestroyRecord(id); }
        private static void Turns(DbId id, Vector3 at, Quaternion turn) => Seam.Facade.SetXform(id, 0, at, turn);
        private static void Moved(DbId id, Vector3 at) => Turns(id, at, SceneDb.ObjRot[id.Index]);
        private static void Drives(DbId id, int type, float x, float y = 0f, float z = 0f, float w = 1f, int k = 1) => DbAnim.ChannelSink!(PartOf(id, k), type, new Vector4(x, y, z, 0f), w);
        private static void Aims(DbId id, DbId at, int k = 1) => SceneDb.PartRefObj[PartOf(id, k) + 1] = at;
        private static void Asks(DbId id, int k = 1) => SceneDb.PartDetonate[PartOf(id, k)] = 1;
        private static Quaternion About(Vector3 axis, float quarters) => quarters switch   // exact, so that no turn hangs on a sine
        {
            0f => Quaternion.Identity, 2f => new Quaternion(axis, 0f), 1f => new Quaternion(axis * MathF.Sqrt(0.5f), MathF.Sqrt(0.5f)),
            _ => Quaternion.Normalize(new Quaternion(axis * quarters, 1f)),
        };
        /// <summary>Many frames of which the last <paramref name="told"/> are said in full.</summary>
        private void Runs(string name, int frames, int told = 1) { AsOne(name, () => Folds(name, frames)); Folds($"{name}, after", told); }

        private static readonly string[] Manners = ["Fountain", "Single", "Explosion", "Lightning"];
        private static readonly string[] Renders = ["Normal", "Billboard_to_Local_Z", "Billboard_to_World_Z", "Linked", "Aligned_to_World_Z", "Aligned_to_Particle_Dir", "Motion_Blur"];
        private static readonly string[] Blends = ["Normal", "Punch-Through", "Lighten"];

        // ---- the scenes ----

        private void EmKinds()
        {
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 12, 4), turn: About(Vector3.UnitX, 0.4f));
            foreach (string way in Manners)
                foreach ((string name, uint flags) in ((string, uint)[])[("plainly", 0), ("in the wind", Windy), ("along a curve", Bezier), ("drawn on", P2p), ("bouncing", Bounces), ("on any cell", Any), ("with its owner's speed", WithSpeed), ("all of it", Windy | Any | WithSpeed | Inherits | OfPart)])
                {
                    AlloyWind.ForCheck.Blows((flags & Windy) != 0 ? new Vector3(1, 1, 0) : default);
                    ModelDef m = Fx($"orp_{way}_{flags}", Puff(way, flags, static d => (d.XGrid, d.YGrid, d.Loop) = (4, 4, true), Says(Ctl.EmFrameEnd, 7f), Says(Ctl.EmFps, 12f)));
                    DbId a = Puffs(m, new Vector3(0, 6, 1), turn: About(Vector3.UnitY, 0.3f));
                    if (m.Nodes.Length > 2) Aims(a, goal);
                    Folds($"{way} {name}", 3);
                    if (way == "Explosion") { Asks(a); Folds($"{way} {name} goes off", 2); }
                    for (int k = 1; k <= 12; k++) { Turns(a, new Vector3(k * 0.125f, 6, 1 + k * 0.0625f), About(Vector3.UnitY, 0.3f + k * 0.05f)); if (k % 4 == 0) Fold($"{way} {name} moves, frame {k}"); else AsOne($"{way} {name} moves, frame {k}", () => Fold("on")); }
                    if (way == "Explosion") { Asks(a); Folds($"{way} {name} goes off again", 2); }
                    Runs($"{way} {name} stays", 30);
                    Ends(a); Folds($"{way} {name} is gone", 2);
                }
        }

        private void EmLooks()
        {
            foreach (string render in Renders)
                foreach (string blend in Blends)
                {
                    DbId a = Puffs(Fx("orp_look", Puff("Fountain", blend == "Punch-Through" ? Lies | Bounces : blend == "Normal" ? Dyed : 0, d => (d.Render, d.Blend, d.TwoSidedTex, d.XGrid, d.YGrid) = (render, blend, blend == "Lighten", 2, 2),
                        Says(Ctl.EmSizeStartY, blend == "Lighten" ? 0.25f : 0f), Says(Ctl.EmSizeEndY, blend == "Lighten" ? 2f : 0f), Says(Ctl.EmFrameEnd, 3f), Says(Ctl.EmFps, 8f))), new Vector3(0, 5, 2), turn: About(Vector3.UnitX, 0.5f));
                    Runs($"{render}, {blend}", 24, 2);
                    Ends(a); Fold($"{render}, {blend}, gone");
                }
        }

        private void EmComings()
        {
            ModelDef m = Fx("orp_a", Puff()), two = Fx("orp_b", Puff(more: Says(Ctl.EmBirthRate, 30f)), Puff("Single"));
            Folds("nobody", 2);
            DbId a = Puffs(m, new Vector3(0, 5, 1)); Folds("one", 6);
            DbId b = Puffs(two, new Vector3(3, 5, 1)); Folds("two on another", 6);
            SceneDb.ObjVisible[a.Index] = false; SceneDb.Touch(a, Dirty.Visible); Folds("the first is hidden", 4);
            SceneDb.ObjVisible[a.Index] = true; SceneDb.Touch(a, Dirty.Visible); Folds("and shown", 4);
            Seam.ObjectFns.ChunkJoin(a, default); Folds("in no scene", 3);
            Seam.ObjectFns.ChunkJoin(a, _panel); Folds("in another", 3);
            Seam.ObjectFns.ChunkJoin(a, _world); Folds("back", 3);
            DbId c = Puffs(m, new Vector3(6, 5, 1)); Ends(b); Folds("one comes and one goes with its particles alive", 3);
            Ends(a); DbId d = Puffs(two, new Vector3(-3, 5, 1)); Folds("its rows go to another", 4);
            DbId e = Puffs(m, new Vector3(0, 9, 1)); Ends(e); Folds("one that never saw a frame", 2);
            Ends(c); Ends(d); Folds("all go", 3);
            DbId f = Puffs(Fx("orp_c", new NodeDef { Kind = NodeKind.Emitter, ContentFlags = 0x5, Emitter = new EmitterDef { Update = "Fountain" } }), new Vector3(0, 5, 1)); Folds("one that says nothing", 3);
            SceneDb.PartNode[PartOf(f)] = 0; Folds("one whose node is none", 2); SceneDb.PartNode[PartOf(f)] = 1; Fold("and is one again");
        }

        private void EmBursts()
        {
            ModelDef m = Fx("orp_boom", Puff("Explosion", more: Says(Ctl.EmBirthRate, 20f)));
            DbId a = Puffs(m, new Vector3(0, 5, 1), turn: About(Vector3.UnitY, 0.5f));
            Folds("quiet", 3);
            Asks(a); Folds("asked", 3);
            Asks(a); Folds("asked while some are alive", 3);
            foreach (int k in (int[])[1, 2, 3]) { Asks(a); Fold($"asked every frame, {k}"); }
            Runs("dies out", 40, 2);
            Drives(a, Ctl.EmDetonate, 1f); Folds("driven on", 4); Drives(a, Ctl.EmDetonate, 0f); Folds("driven off", 3); Drives(a, Ctl.EmDetonate, 1f); Folds("and on", 2); Drives(a, Ctl.EmDetonate, 0f);
            Drives(a, Ctl.EmBirthRate, 0f); Asks(a); Folds("of none", 2); Drives(a, Ctl.EmBirthRate, 50f); Asks(a); Folds("of more than before", 3);
            Drives(a, Ctl.EmBirthRate, 0.5f); Asks(a); Folds("of half of one", 2);
            DbId b = Puffs(m, new Vector3(2, 5, 1)); Asks(b); Folds("asked before it was seen", 3);
            Burst(b, "detonate"); Folds("an event of its name", 2); Burst(b, "Detonate"); Folds("in capitals", 2); Burst(b, "detonated"); Folds("of another name", 2);
        }

        private static unsafe void Burst(DbId id, string name) { fixed (byte* p = Encoding.ASCII.GetBytes(name + "\0")) EmitterSim.DetonateEvent(id, p); }

        private void EmLatePictures()
        {
            ModelDef boom = Fx("orp_late", Puff("Explosion", def: static d => d.Texture = "orp_late", more: Says(Ctl.EmBirthRate, 5f))), never = Fx("orp_never", Puff(def: static d => d.Texture = "orp_never"), Puff(def: static d => d.Texture = ""));
            Picture("orp_late"); _puffs!.Late = true;
            ModelDef smoke = Fx("orp_lates", Puff(def: static d => d.Texture = "orp_late")), later = Fx("orp_latels", Puff(def: static d => d.Texture = "orp_later"));
            DbId z = Puffs(smoke, new Vector3(-2, 5, 1)); Folds("its material is looked for", 3);
            DbId a = Puffs(boom, new Vector3(0, 5, 1)); Asks(a); Folds("a burst waits for its picture", 5);
            _puffs.Late = false; Folds("which comes", 6); Ends(z); Folds("nobody has it", 2);
            Picture("orp_later"); _puffs.Late = true; z = Puffs(later, new Vector3(-2, 5, 1)); Folds("its material too", 3);
            DbId b = Puffs(Fx("orp_latest", Puff("Explosion", def: static d => d.Texture = "orp_later")), new Vector3(2, 5, 1)); Folds("another", 2); Asks(b); Folds("another waits for one that is too slow", 20);
            _puffs.Late = false; Folds("it comes after all", 2);
            DbId c = Puffs(never, new Vector3(4, 5, 1)); Folds("a picture that is not there, and none", 6);
        }

        private void EmBlasts()
        {
            _puffs!.Held(WorldImpulses.Strength, 1f); _puffs.Held(WorldImpulses.Particles, 1f);
            NodeDef Bang(float wind, float r = 1f, float g = 0.5f, float b = 0.25f) => Puff("Explosion", 0, d => (d.BlastRadius, d.BlastLength) = (wind, 0.5f), Says(Ctl.EmColorStart, r, g, b), Says(Ctl.EmBirthRate, 6f));
            ModelDef smoke = Fx("orp_smokes", Puff("Fountain", Windy), Puff("Fountain", 0, null, Says(Ctl.EmMass, 0f)), Puff("Fountain", Windy | Bezier), Puff("Fountain", Windy | P2p), Puff("Fountain", Inherits | Windy), Puff("Single", Windy, static d => d.ChunkName = "orp_shard"));
            _puffs.Sim.Known(Fx("orp_shard"));
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(4, 9, 4)), s = Puffs(smoke, new Vector3(1, 6, 1));
            Aims(s, goal, 3); Aims(s, goal, 5);
            Runs("smoke", 20);
            foreach ((string name, ModelDef m) in ((string, ModelDef)[])[("a blast", Fx("orp_blast", Bang(6f))), ("the smoke's own", smoke), ("a grey one", Fx("orp_grey", Bang(4f, 0.5f, 0.5f, 0.5f))), ("one beside a coloured one", Fx("orp_side", Bang(4f, 0.1f, 0.1f, 0.1f), Puff())),
                                                                     ("one of a lamp", LampModel("orp_lamp", LampNode(Blue, 5f), Bang(5f, 0f, 0f, 0f))), ("without reach", Fx("orp_none", Bang(0f))), ("below nothing", Fx("orp_neg", Bang(-3f)))])
            {
                if (m == smoke) continue;
                int k = name == "one of a lamp" ? 2 : 1;
                DbId a = Puffs(m, new Vector3(0, 6, 1)), after = Puffs(smoke, new Vector3(-1, 6, 1));
                Folds($"{name}: before", 2);
                Asks(a, k); Folds($"{name}: goes off", 4); Asks(a, k); Folds($"{name}: again", 2);
                Runs($"{name}: calm", 20);
                Ends(a); Ends(after); Folds($"{name}: gone", 2);
            }
            foreach ((string name, string model, ObjFlag who, float step) in ((string, string, ObjFlag, float)[])[("a bolt", "vpr_orp", ObjFlag.None, 0.5f), ("a slow bolt", "vpr_orp", ObjFlag.None, 0.0625f), ("a fast thing", "orp_fast", ObjFlag.None, 0.5f), ("a slow thing", "orp_slow", ObjFlag.None, 0.125f), ("on somebody", "vpr_orp", ObjFlag.Creature, 0.5f), ("one that leaps", "orp_leap", ObjFlag.None, 8f)])
            {
                DbId a = Puffs(Fx(model, Bang(5f)), new Vector3(-3, 6, 1), who);
                Fold($"{name}: stands");
                for (int k = 1; k <= 6; k++) { Moved(a, new Vector3(-3 + k * step, 6, 1)); if (k == 4) Asks(a); Fold($"{name}: flies, frame {k}"); }
                Folds($"{name}: stops", 3);
                Ends(a); Fold($"{name}: gone");
            }
            ModelDef spell = Fx("orp_spell", Bang(6f), Puff("Fountain", Windy));
            DbId one = Puffs(spell, new Vector3(-1, 6, 1)), two = Puffs(spell, new Vector3(1, 6, 1)); Folds("a spell and its like", 5); Asks(one); Folds("its blast spares the smoke of both", 5); Ends(one); Ends(two); Fold("they are over");
            DbId man = Puffs(Fx("orp_man"), new Vector3(0, 6, 0), ObjFlag.Creature), hat = Puffs(Fx("vpr_hat", Bang(5f)), new Vector3(0, 6, 2));
            SceneDb.SetAttachTo(hat.Index, man); Fold("a hat"); Asks(hat); Folds("a hat goes off", 2);
        }

        private void EmDriven()
        {
            ModelDef m = Fx("orp_drive", Puff());
            (string, int, float[])[] tracks =
            [
                ("rate", Ctl.EmBirthRate, [0f, 40f, 3f, 0.5f, -5f, 90f]), ("life", Ctl.EmLifeExp, [0.25f, 3f, 0f, -1f, 0.5f]), ("speed", Ctl.EmVelocity, [0f, 9f, -4f]), ("jitter", Ctl.EmRandVel, [0f, 3f, 0.009f]), ("spread", Ctl.EmSpread, [0f, 6f, -1f]), ("mass", Ctl.EmMass, [0f, 2f, -1f]),
                ("turning", Ctl.EmParticleRot, [0f, -9f, 100f]), ("width", Ctl.EmXSize, [0f, 0.02f, 400f, -30f]), ("height", Ctl.EmYSize, [0f, 0.04f, 300f]), ("size", Ctl.EmSizeStart, [0f, 3f]), ("last size", Ctl.EmSizeEnd, [0f, 5f]), ("opacity", Ctl.EmAlphaStart, [0f, 0.5f, 2f]), ("colour", Ctl.EmColorStart, [0f, 0.5f]), ("first cell", Ctl.EmFrameStart, [3f, 0f]),
            ];
            foreach ((string name, int type, float[] values) in tracks)
            {
                DbId a = Puffs(m, new Vector3(0, 5, 1));
                Runs($"{name}: at rest", 10);
                foreach (float v in values) { Drives(a, type, v, v, v); AsOne($"{name} {v.ToString(CultureInfo.InvariantCulture)}, begins", () => Folds("on", 5)); Folds($"{name} {v.ToString(CultureInfo.InvariantCulture)}", 2); }
                Drives(a, type, 1f, 1f, 1f, 0.5f); Folds($"{name}: half of another", 2);
                DbEmitterChannels.Forget(PartOf(a)); Folds($"{name}: let go", 2);
                Ends(a); Fold($"{name}: gone");
            }
        }

        private void EmPlayed()
        {
            ModelDef m = Fx("orp_played", Puff(more: Says(Ctl.EmBirthRate, 0f)), Puff("Explosion", more: Says(Ctl.EmBirthRate, 0f)), Puff("Single", 0, static d => d.Loop = true));
            m.Anims = [new AnimDef { Name = "cast", Length = 1f, TransTime = 0.25f, AnimRoot = "orp_played", Events = [new AnimEvent { Time = 0.5f, Name = "detonate" }], Nodes = [new AnimNode { Name = "orp_played", Parent = -1 },
                new AnimNode { Name = "n1", Kind = NodeKind.Emitter, Parent = 0, Controllers = [new ControllerTrack { Type = Ctl.EmBirthRate, Columns = 1, Times = [0f, 0.25f, 0.5f, 1f], Values = [0f, 40f, 40f, 0f] },
                    new ControllerTrack { Type = Ctl.Position, Columns = 3, Times = [0f, 1f], Values = [0f, 0f, 0f, 2f, 0f, 1f] }] },
                new AnimNode { Name = "n2", Kind = NodeKind.Emitter, Parent = 0, Controllers = [new ControllerTrack { Type = Ctl.EmBirthRate, Columns = 1, Times = [0f], Values = [9f] }] }] }];
            DbId a = Puffs(m, new Vector3(0, 5, 1)); Folds("before", 3);
            DbAnim.PlayAnimation(a, "cast", 1f, 0, 0f); Folds("played", 20); Runs("on", 20, 2);
            DbAnim.PlayAnimation(a, "cast", 2f, 0, 0.25f); Folds("faster", 10); Ends(a); Folds("it ends in the middle", 2);
        }

        private void EmCarried()
        {
            foreach ((string name, uint flags) in ((string, uint)[])[("plain", 0), ("turned with it", Inherits), ("with its speed", WithSpeed), ("by its owner", OfOwner), ("by its part", OfPart), ("by both", OfOwner | OfPart), ("by all", Inherits | OfOwner | OfPart | WithSpeed)])
                foreach (string way in (string[])["Fountain", "Single"])
                {
                    NodeDef n = Puff(way, flags);
                    n.Position = new Vector3(0.5f, 0.25f, 1.5f);
                    DbId a = Puffs(Fx("orp_carry", n), new Vector3(0, 5, 0));
                    Folds($"{way}, {name}: stands", 3);
                    for (int k = 1; k <= 9; k++) { Turns(a, new Vector3(k * 0.25f, 5 + k * 0.125f, 0), About(Vector3.UnitZ, k * 0.125f)); Fold($"{way}, {name}: moves, frame {k}"); }
                    Folds($"{way}, {name}: stops", 2);
                    Moved(a, new Vector3(-20, 30, 0)); Folds($"{way}, {name}: is elsewhere at once", 3);
                    Ends(a); Fold($"{way}, {name}: gone");
                }
            DbId man = Puffs(Fx("orp_man"), new Vector3(0, 5, 0), ObjFlag.Creature), hand = Puffs(Fx("orp_torch", Puff("Fountain", OfOwner), Puff("Fountain", OfPart)), new Vector3(0, 0, 1));
            SceneDb.ObjAttachPart[hand.Index] = PartOf(man, 0); SceneDb.SetAttachTo(hand.Index, man); SceneDb.Touch(hand, Dirty.Tree | Dirty.Xform); Folds("in a hand", 4);
            for (int k = 1; k <= 6; k++) { Turns(man, new Vector3(k * 0.125f, 5, 0), About(Vector3.UnitZ, k * 0.25f)); Fold($"who walks, frame {k}"); }
            Ends(man); Folds("who goes", 3);
        }

        private void EmTrails()
        {
            foreach ((string name, uint flags) in ((string, uint)[])[("plain", 0), ("with its speed", WithSpeed), ("by its owner", OfOwner), ("by its part", OfPart), ("aimed", P2p)])
            {
                DbId a = Puffs(Fx("orp_trail", Puff("Fountain", flags, static d => (d.SpawnType, d.Render) = (1, "Linked"), Says(Ctl.EmBirthRate, 10f), Says(Ctl.EmLifeExp, 0.5f))), new Vector3(0, 5, 1));
                Folds($"{name}: stands", 4);
                float x = 0f;
                foreach (float step in (float[])[0.03125f, 0.03125f, 0.03125f, 0.03125f, 0.5f, 0.5f, 0f, 0f, 3f, 0.01f, -1f]) { Moved(a, new Vector3(x += step, 5, 1)); Fold($"{name}: by {step.ToString(CultureInfo.InvariantCulture)} to {x.ToString(CultureInfo.InvariantCulture)}{(step == 0f ? $" ({(_rows.Count - _rows.FindAll(Asked).Count) % 7})" : "")}"); }
                Runs($"{name}: stands again", 24);
                Moved(a, new Vector3(x + 60f, 5, 1)); Folds($"{name}: far away at once", 3);
                Ends(a); Fold($"{name}: gone");
            }
        }

        private void EmScaled()
        {
            foreach (float scale in (float[])[0.0625f, 0.5f, 3f])
                foreach (string way in Manners)
                {
                    string who = $"{way} x{scale.ToString(CultureInfo.InvariantCulture)}";
                    DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3)), a = Puffs(Fx("orp_scaled", Puff(way, Windy)), new Vector3(0, 5, 1), scale: scale);
                    AlloyWind.ForCheck.Blows(new Vector3(1, 1, 0));
                    if (way == "Lightning") Aims(a, goal);
                    Folds(who, 2); Asks(a); Folds($"{who}, asked", 3);
                    Seam.ObjectSlots.ApplyScale(a, 0, 1.5f, 0); SceneDb.Touch(a, Dirty.Xform); Folds($"{who}, made another size", 3);
                    Ends(a); Ends(goal); Fold($"{who}, gone");
                }
        }

        private void EmTargets()
        {
            foreach ((string name, uint flags) in ((string, uint)[])[("a curve", Bezier), ("a pull", P2p), ("a curve in the wind", Bezier | Windy | Inherits), ("a pull with its part", P2p | OfPart), ("a curve that is late", Bezier | WithSpeed)])
            {
                DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3), turn: About(Vector3.UnitX, 0.75f)), a = Puffs(Fx("orp_aim", Puff("Fountain", flags, null, Says(Ctl.EmBirthRate, 24f), Says(Ctl.EmLifeExp, 1f), Says(Ctl.EmCombineTime, name == "a curve that is late" ? 0.375f : 1f))), new Vector3(0, 5, 1));
                AlloyWind.ForCheck.Blows((flags & Windy) != 0 ? new Vector3(2, 2, 0) : default);
                Folds($"{name}: without a target", 4);
                Aims(a, goal); Folds($"{name}: aimed", 6); Runs($"{name}: arrives", 30, 2);
                for (int k = 1; k <= 4; k++) { Moved(goal, new Vector3(3 - k, 9, 3)); Fold($"{name}: the target moves, frame {k}"); }
                Moved(goal, new Vector3(0, 5, 1)); Folds($"{name}: the target is where it is", 3);
                Ends(goal); Folds($"{name}: the target is gone", 4);
                Ends(a); Fold($"{name}: gone");
            }
        }

        private void EmBolts()
        {
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 12, 2));
            foreach ((string name, ControllerTrack[] more) in ((string, ControllerTrack[])[])[("as most are", []), ("straight", [Says(Ctl.EmLightningRadius, 0f), Says(Ctl.EmLightningScale, 0f)]), ("wild", [Says(Ctl.EmLightningRadius, 4f), Says(Ctl.EmLightningScale, 9f), Says(Ctl.EmLightningDelay, 0f)]),
                                                                         ("from a point", [Says(Ctl.EmXSize, 0f), Says(Ctl.EmYSize, 0f)]), ("of two", [Says(Ctl.EmBirthRate, 2f)]), ("of one", [Says(Ctl.EmBirthRate, 1f)]), ("of many", [Says(Ctl.EmBirthRate, 65f)]), ("blurred", [])])
            {
                DbId a = Puffs(Fx("orp_bolt", Puff("Lightning", 0, d => d.Render = name == "blurred" ? "Motion_Blur" : "Linked", more)), new Vector3(0, 5, 1));
                Folds($"{name}: at nothing", 2); Aims(a, goal); Folds($"{name}: at it", 8);
                for (int k = 1; k <= 5; k++) { Moved(goal, new Vector3(3, 12 - k, 2)); Turns(a, new Vector3(k * 0.25f, 5, 1), About(Vector3.UnitX, k * 0.1f)); Fold($"{name}: both move, frame {k}"); }
                Moved(goal, SceneDb.ObjPos[a.Index]); Folds($"{name}: at itself", 2); Moved(goal, new Vector3(3, 12, 2));
                Drives(a, Ctl.EmBirthRate, 5f); Folds($"{name}: five", 2); Drives(a, Ctl.EmBirthRate, 40f); Folds($"{name}: forty", 2); Drives(a, Ctl.EmBirthRate, 0f); Folds($"{name}: none", 2);
                Aims(a, default); Folds($"{name}: at nothing again", 2);
                Ends(a); Fold($"{name}: gone");
            }
            DbId b = Puffs(Fx("orp_bolt", Puff("Lightning")), new Vector3(0, 5, 1)); Aims(b, goal); Folds("one more", 3); Ends(goal); Folds("its target goes", 2);
        }

        /// <summary>A stone that has an animation of its own.</summary>
        private ModelDef Shard(string name = "orp_shard", params NodeDef[] nodes)
        {
            ModelDef m = Fx(name, nodes);
            m.Anims = [new AnimDef { Name = "impact", Length = 0.5f, AnimRoot = name, Nodes = [new AnimNode { Name = name, Parent = -1 }] }];
            _puffs!.Sim.Known(m);
            return m;
        }

        private void EmChunks()
        {
            Shard();
            foreach (string way in Manners)
            {
                NodeDef n = Puff(way, 0, static d => (d.ChunkName, d.Loop) = ("orp_shard", true), Says(Ctl.EmLifeExp, 0.4f), Says(Ctl.EmBirthRate, way == "Single" ? 1f : 5f));
                DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3)), a = Puffs(Fx("orp_thrower", n), new Vector3(0, 5, 1), scale: 1.5f);
                if (way == "Lightning") Aims(a, goal);
                Folds($"{way}: throws", 4); Asks(a); Folds($"{way}: asked", 10);
                Drives(a, Ctl.EmParticleRot, 0f); Folds($"{way}: none turns", 3); DbEmitterChannels.Forget(PartOf(a));
                Runs($"{way}: goes on", 30, 2);
                if (Everything().FirstOrDefault(static o => SceneDb.ObjModel[o.Index]?.Name == "orp_shard") is { IsNull: false } one) { Ends(one); Folds($"{way}: somebody takes a stone away", 3); }
                Drives(a, Ctl.EmBirthRate, 40f); Asks(a); Folds($"{way}: more than its block has room for", 4);
                Drives(a, Ctl.EmBirthRate, 0f); Runs($"{way}: throws no more", 20, 2);
                Drives(a, Ctl.EmBirthRate, 6f); Asks(a); Folds($"{way}: and again", 3);
                Ends(a); Ends(goal); Folds($"{way}: ends with its stones in the air", 3);
            }
            DbId b = Puffs(Fx("orp_wrong", Puff(def: static d => d.ChunkName = "orp_nothing")), new Vector3(0, 5, 1)); Folds("stones there are none of", 6);
            Ends(b);
            DbId far = Puffs(Fx("orp_far", Puff(def: static d => d.ChunkName = "orp_shard", more: Says(Ctl.EmVelocity, 20f))), new Vector3(0, 5, 1)); Runs("stones that fly far", 12, 2);
            _puffs!.Look(new Vector3(0, -20, 6), -Vector3.UnitY); Folds("behind the camera", 4); _puffs.Look(new Vector3(0, -20, 6), Vector3.UnitY); Folds("before it", 3);
            Ends(far);
        }

        private void EmChunkTrees()
        {
            Shard(); Shard("orp_comet", Puff("Fountain", OfOwner, null, Says(Ctl.EmBirthRate, 20f)), Puff("Fountain", 0, static d => d.ChunkName = "orp_shard", Says(Ctl.EmBirthRate, 4f)));
            DbId a = Puffs(Fx("orp_sky", Puff("Fountain", 0, static d => d.ChunkName = "orp_comet", Says(Ctl.EmBirthRate, 8f), Says(Ctl.EmLifeExp, 0.5f))), new Vector3(0, 5, 4));
            Folds("comets", 12); Runs("go on", 30, 3);
            Drives(a, Ctl.EmBirthRate, 60f); Folds("more of them", 6);
            Drives(a, Ctl.EmBirthRate, 0f); Runs("die out", 24, 2);
            Drives(a, Ctl.EmBirthRate, 10f); Folds("and come again", 6);
            Ends(a); Folds("all go", 4);
        }

        private void EmGround()
        {
            Shard();
            _puffs!.Sim.Floor(_world, new Vector3(5, 5, 0), 4.5f); _puffs.Sim.Wall(_world, new Vector3(5, 5, 0), 2f);
            (string, NodeDef)[] kinds =
            [
                ("sparks", Puff("Fountain", Bounces, null, Says(Ctl.EmMass, 1f), Says(Ctl.EmLifeExp, 2f))), ("blood", Puff("Fountain", Bounces | Lies, static d => d.Render = "Billboard_to_World_Z", Says(Ctl.EmMass, 1f), Says(Ctl.EmBounceCo, 0f), Says(Ctl.EmLifeExp, 2f))),
                ("stones", Puff("Fountain", Bounces, static d => d.ChunkName = "orp_shard", Says(Ctl.EmMass, 1f), Says(Ctl.EmLifeExp, 2f), Says(Ctl.EmBirthRate, 4f), Says(Ctl.EmSizeStart, 0.1f))), ("one that falls", Puff("Single", Bounces, null, Says(Ctl.EmMass, 2f), Says(Ctl.EmLifeExp, 3f))),
                ("on a curve", Puff("Fountain", Bounces | Bezier)), ("pulled", Puff("Fountain", Bounces | P2p)), ("stones pulled", Puff("Fountain", Bounces | P2p, static d => d.ChunkName = "orp_shard", Says(Ctl.EmSizeStart, 1f), Says(Ctl.EmBirthRate, 4f))),
            ];
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(8, 5, -1));
            foreach ((string name, NodeDef n) in kinds)
            {
                using var plane = new HitTest.PlaneForCheck();
                DbId a = Puffs(Fx("orp_falls", n), new Vector3(5, 5, 0.5f), turn: About(Vector3.UnitY, 0.6f));
                if ((n.Emitter!.Flags & P2p) != 0) Aims(a, goal);
                Folds(name, 3); Runs($"{name}: on the ground", 24, 3);
                plane.Set(false); Moved(a, new Vector3(20, 5, 0.25f)); Runs($"{name}: where there is none", 12); plane.Set(true); Runs($"{name}: where there is only the plane", 12, 2);
                Ends(a); Folds($"{name}: gone", 2);
            }
        }

        private void EmGas()
        {
            PostChain.ArmedForCheck(true);
            Mtr("orp_fire", "parameter int CxEffect 1\nparameter float CxEffectVolume 12 2.5 0.6 6\nparameter float CxEffectSize 1 1.5\n");
            Mtr("orp_glow", "texture0 orp_spark\nparameter int CxEffect 1\nparameter float CxEffectGlow 6\n");
            Mtr("orp_hot", "texture0 orp_spark\nparameter float fEmissive 3\n");
            string[] pictures = ["orp_fire", "orp_glow", "orp_hot", "orp_smoke"];
            NodeDef[] all = [.. pictures.Select(static p => Puff(def: d => (d.Texture, d.Blend, d.XGrid, d.YGrid) = (p, p == "orp_smoke" ? "Normal" : "Lighten", 2, 2), more: [Says(Ctl.EmFrameEnd, 3f), Says(Ctl.EmFps, 6f)]))];
            DbId a = Puffs(Fx("orp_ball", all), new Vector3(0, 5, 1)); Folds("a ball of gas, a glow, a hot one and smoke", 6); Runs("on", 24, 2);
            DbId near = Puffs(Fx("orp_near", [.. pictures.Take(2).Select(static p => Puff(def: d => d.Texture = p))]), new Vector3(0, 0, 1)); Folds("others before them", 4);
            Moved(near, new Vector3(0, 9, 1)); Folds("and behind", 4);
            PostChain.ArmedForCheck(false); Folds("without light above white", 2); PostChain.ArmedForCheck(true); Folds("and with it", 2);
            Ends(a); Folds("the first go", 3);
        }

        private void EmSleep()
        {
            (string Name, NodeDef N)[] kinds =
            [
                ("no rate", Puff(more: Says(Ctl.EmBirthRate, 0f))), ("a burst", Puff("Explosion")), ("a blast", Puff("Explosion", def: static d => d.BlastRadius = 3f)), ("a trail", Puff(def: static d => d.SpawnType = 1)), ("a trail by its owner", Puff("Fountain", OfOwner, static d => d.SpawnType = 1)),
                ("a slow one", Puff(more: [Says(Ctl.EmBirthRate, 2f), Says(Ctl.EmLifeExp, 0.1f)])), ("a slow one by its part", Puff("Fountain", OfPart, null, Says(Ctl.EmBirthRate, 1.5f), Says(Ctl.EmLifeExp, 0.1f))), ("a slow one by its owner", Puff("Fountain", OfOwner, null, Says(Ctl.EmBirthRate, 1.5f), Says(Ctl.EmLifeExp, 0.1f))),
                ("a bolt at nothing", Puff("Lightning")), ("none of one", Puff("Single", more: Says(Ctl.EmBirthRate, 0f))), ("no rate by its owner", Puff("Fountain", OfOwner | WithSpeed, null, Says(Ctl.EmBirthRate, 0f))), ("no rate in the wind", Puff("Fountain", Windy, null, Says(Ctl.EmBirthRate, 0f))),
            ];
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3));
            foreach ((string name, NodeDef n) in kinds)
            {
                bool vpr = name == "a blast";
                DbId a = Puffs(Fx(vpr ? "vpr_sleeps" : "orp_sleeps", n), new Vector3(0, 5, 1));
                Folds($"{name}: falls asleep", 5);
                Moved(a, new Vector3(0.03125f, 5, 1)); Folds($"{name}: breathes", 2); Moved(a, new Vector3(1, 5, 1)); Folds($"{name}: steps aside", 3); Moved(a, new Vector3(30, 60, 1)); Folds($"{name}: leaps", 3);
                Drives(a, Ctl.EmVelocity, 1f); Folds($"{name}: something of it is driven", 3); Drives(a, Ctl.EmBirthRate, 20f); Folds($"{name}: its rate is", 3); Drives(a, Ctl.EmBirthRate, 0f); Runs($"{name}: and is none", 30, 2);
                DbEmitterChannels.Forget(PartOf(a)); Folds($"{name}: let go", 3);
                Asks(a); Folds($"{name}: asked", 2); Runs($"{name}: rests", 30, 2);
                if (n.Emitter!.Update == "Lightning") { Aims(a, goal); Folds($"{name}: aimed", 2); Aims(a, default); Folds($"{name}: at nothing", 3); }
                AlloyWind.ForCheck.Blows(new Vector3(1, 1, 0)); Folds($"{name}: the wind rises", 2); AlloyWind.ForCheck.Blows(default); Folds($"{name}: and falls", 2);
                SceneDb.PartFade[PartOf(a)] = 0.5f; Folds($"{name}: under a roof", 2); SceneDb.PartFade[PartOf(a)] = 1f; Folds($"{name}: not under it", 2);
                Moved(a, new Vector3(0, -90, 1)); Folds($"{name}: behind the camera", 4); Moved(a, new Vector3(0, -80, 1)); Folds($"{name}: moves there", 2);
                Drives(a, Ctl.EmLifeExp, 30f); Folds($"{name}: reaches further there", 2); DbEmitterChannels.Forget(PartOf(a)); Fold($"{name}: and less");
                Seam.ObjectSlots.ApplyScale(a, 0, 20f, 0); SceneDb.Touch(a, Dirty.Xform); Folds($"{name}: grows there", 2); Seam.ObjectSlots.ApplyScale(a, 0, 1f, 0); SceneDb.Touch(a, Dirty.Xform);
                Moved(a, new Vector3(0, 5, 1)); Folds($"{name}: comes back", 3);
                Drives(a, Ctl.EmBirthRate, 0f); Runs($"{name}: rests once more", 30); Moved(a, new Vector3(0.5f, 5, 1)); Folds($"{name}: moves at rest", 2); Drives(a, Ctl.EmBirthRate, 40f); Folds($"{name}: and has a rate", 2); DbEmitterChannels.Forget(PartOf(a));
                Ends(a); Fold($"{name}: gone");
            }
        }

        private void EmCamera()
        {
            DbId[] all = [.. Enumerable.Range(0, 24).Select(k => Puffs(Fx($"orp_cam{k % 3}", Puff(), Puff("Single")), new Vector3(k % 6 * 12 - 30, k / 6 * 15, 1)))];
            Folds("twenty-four", 4);
            for (int k = 1; k <= 16; k++) { _puffs!.Look(new Vector3(k * 4 - 32, -20 + k, 6), new Vector3(k % 5 - 2, 3, 0)); Fold($"the camera walks, frame {k}"); }
            _puffs!.Look(new Vector3(0, -20, 6), Vector3.UnitY, 30f); Folds("it sees less far", 3);
            FrameInputs.HasPerspective = false; Folds("a lens that is not known", 2); FrameInputs.HasPerspective = true; FrameInputs.HasCamera = false; Folds("no camera", 2); FrameInputs.HasCamera = true; Folds("one again", 2);
            foreach (DbId id in all) Moved(id, SceneDb.ObjPos[id.Index] + new Vector3(0, 200, 0)); Folds("all are far away", 3);
            DbId cone = Puffs(Fx("orp_cone", Puff(def: static d => d.DeadSpace = 0.5f, more: Says(Ctl.EmSpread, 6f)), Puff(def: static d => d.DeadSpace = 3f, more: Says(Ctl.EmSpread, 6f))), new Vector3(0, 5, 1)); Folds("one that shuns the camera", 6);
            _puffs.Look(new Vector3(0, 5, 1), Vector3.UnitY); Folds("the camera is in it", 3); FrameInputs.HasCamera = false; Folds("and there is none", 3); FrameInputs.HasCamera = true;
            foreach (DbId id in all) { SceneDb.ObjModel[id.Index]!.Classification = HitTest.ClassEffect; EmitterModels.Restate(SceneDb.ObjModel[id.Index]!); } Folds("effects are seen from afar", 3);
        }

        private void EmOrder()
        {
            ModelDef three = Fx("orp_three", Puff(def: static d => (d.RenderOrder, d.Blend) = (3, "Normal")), Puff(def: static d => (d.RenderOrder, d.Blend) = (1, "Normal")), Puff(def: static d => (d.RenderOrder, d.Blend) = (2, "Normal")));
            DbId[] all = [.. Enumerable.Range(0, 5).Select(k => Puffs(three, new Vector3(k % 2 * 3, 3 + k / 2 * 4, 1)))];
            Folds("fifteen of five", 5);
            for (int k = 0; k < 5; k++) { Moved(all[k], new Vector3(k % 2 * 3, 12 - k * 3, 1)); Fold($"number {k} passes the others"); }
            Ends(all[2]); Folds("the third goes", 2);
            DbId far = Puffs(three, new Vector3(1e6f, 1e6f, 0)); FrameInputs.HasPerspective = false; Folds("one at the end of the world", 2); Moved(far, FrameInputs.CameraPos); Folds("one in the eye", 2);
        }

        private void EmHandedOn()
        {
            ModelDef a = Fx("orp_was", Puff()), b = Fx("orp_is", Puff("Explosion"), Puff("Single"));
            for (int k = 0; k < 6; k++)
            {
                DbId x = Puffs(k % 2 == 0 ? a : b, new Vector3(0, 5, 1)), y = Puffs(a, new Vector3(3, 5, 1)); Folds($"time {k}: two", 3);
                Ends(x); DbId z = Puffs(k % 3 == 0 ? a : b, new Vector3(-3, 5, 1)); Folds($"time {k}: the row of one goes to another in one frame", 2);
                Ends(y); Fold($"time {k}: the other goes"); DbId w = Puffs(b, new Vector3(6, 5, 1)); Folds($"time {k}: and its row a frame later", 2);
                Ends(z); Ends(w);
            }
            Fold("nobody");
            DbId swap = Puffs(a, new Vector3(0, 5, 1)); Folds("one", 4);
            PartTree.Build(swap, b); SceneDb.ObjModel[swap.Index] = b; SceneDb.Touch(swap, Dirty.Tree | Dirty.Xform); Folds("its model is another", 4);
            PartTree.Build(swap, a); SceneDb.ObjModel[swap.Index] = a; SceneDb.Touch(swap, Dirty.Tree | Dirty.Xform); Folds("and the first again", 4);
        }

        private void EmBlocks()
        {
            ModelDef m = Fx("orp_block", Puff(more: [Says(Ctl.EmLifeExp, 20f), Says(Ctl.EmBirthRate, 60f)]));
            DbId a = Puffs(m, new Vector3(0, 5, 1)), b = Puffs(m, new Vector3(3, 5, 1)); Folds("two", 4);
            Drives(a, Ctl.EmBirthRate, 600f); Folds("one grows", 2); Drives(b, Ctl.EmBirthRate, 900f); Folds("the other too", 2);
            DbId c = Puffs(m, new Vector3(6, 5, 1)); Folds("a third where the first was", 3);
            Drives(c, Ctl.EmBirthRate, 3000f); Folds("the arena grows", 3);
            Ends(b); Folds("the second goes", 2); DbId d = Puffs(m, new Vector3(9, 5, 1)); Drives(d, Ctl.EmBirthRate, 200f); Folds("a fourth in its room", 3);
            Drives(a, Ctl.EmLifeExp, -1f); Drives(a, Ctl.EmBirthRate, 4000f); Folds("one whose particles never die", 6); Drives(a, Ctl.EmLifeExp, 1f); Folds("and do", 3);
            Drives(a, Ctl.EmBirthRate, 20000f); Drives(a, Ctl.EmLifeExp, 0.01f); Folds("thousands a frame", 3);
            Ends(a); Ends(c); Ends(d); Folds("all go", 2);
            DbId[] many = [.. Enumerable.Range(0, 300).Select(k => Puffs(Fx("orp_many", Puff(more: Says(Ctl.EmBirthRate, 20f + k % 40))), new Vector3(k % 20, 5 + k / 20, 1)))]; Folds("three hundred", 3);
            foreach (DbId id in many.Where(static (_, k) => k % 3 == 0)) Ends(id); Folds("a third goes", 2);
            foreach (DbId id in many.Where(static (_, k) => k % 3 == 1)) Drives(id, Ctl.EmBirthRate, 250f); Folds("a third grows", 3);
        }

        private void EmForgotten()
        {
            ModelDef m = Fx("orp_left", Puff(), Puff("Explosion", def: static d => d.BlastRadius = 2f), Puff(def: static d => d.SpawnType = 1), Puff(more: [Says(Ctl.EmBirthRate, 1f), Says(Ctl.EmLifeExp, 0.1f)]));
            Shard();
            DbId a = Puffs(m, new Vector3(0, 5, 1)), b = Puffs(m, new Vector3(2, 5, 1)), c = Puffs(Fx("orp_leftc", Puff(def: static d => d.ChunkName = "orp_shard")), new Vector3(4, 5, 1)); Folds("three", 5);
            _puffs!.Look(new Vector3(0, -20, 6), -Vector3.UnitY); Folds("the camera turns away", 3); Runs("for two seconds", 112); Folds("their slots go one by one", 14);
            _puffs.Look(new Vector3(0, -20, 6), Vector3.UnitY); Folds("it turns back", 5); Runs("for six seconds", 180, 2);
            SceneDb.ObjVisible[a.Index] = false; SceneDb.Touch(a, Dirty.Visible); Runs("one is hidden for long", 124, 6); SceneDb.ObjVisible[a.Index] = true; SceneDb.Touch(a, Dirty.Visible); Folds("and shown", 3);
        }

        private void EmTime()
        {
            ModelDef m = Fx("orp_time", Puff("Fountain", WithSpeed), Puff("Single", 0, static d => d.Loop = true), Puff("Explosion", def: static d => d.BlastRadius = 2f), Puff("Lightning"), Puff(def: static d => d.SpawnType = 1), Puff("Fountain", P2p | Windy));
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3)), a = Puffs(m, new Vector3(0, 5, 1));
            Aims(a, goal, 4); Aims(a, goal, 7); AlloyWind.ForCheck.Blows(new Vector3(1, 1, 0));
            Folds("as usual", 6);
            foreach ((string name, float dt) in ((string, float)[])[("a pause", 0f), ("a very short frame", 1e-5f), ("a long one", 0.5f), ("a very long one", 5f), ("a hundred a second", 0.01f), ("four a second", 0.25f), ("backwards", -0.125f), ("a time that is none", float.NaN), ("as usual again", 1f / 32f)])
            {
                _puffs!.Dt = dt; Asks(a, 3); Moved(a, SceneDb.ObjPos[a.Index] + new Vector3(0.125f, 0, 0)); Folds(name, 4);
            }
            for (int k = 0; k < 12; k++) { _puffs!.Dt = k % 2 == 0 ? 0.125f : 1f / 256f; Moved(a, SceneDb.ObjPos[a.Index] + new Vector3(0, 0.0625f, 0)); Fold($"a rate that jumps, frame {k}"); }
        }

        private void EmWind()
        {
            ModelDef m = Fx("orp_windy", Puff("Fountain", Windy), Puff("Single", Windy, static d => d.Loop = true));
            DbId a = Puffs(m, new Vector3(0, 5, 1)); Folds("still", 3);
            foreach ((string name, Vector3 wind, float yaw, float pitch) in ((string, Vector3, float, float)[])[("weak", new(1, 1, 0), 130f, 0f), ("strong", new(2, 2, 0), 130f, 0f), ("steady", new(1, 1, 0), 0f, 0f), ("the other way", new(-2, 1, 0), 30f, 45f), ("up", new(0, 0, 3), 0f, 90f)])
            {
                AlloyWind.ForCheck.Blows(wind, yaw, pitch, 0.25f); Folds(name, 4); Runs($"{name}, on", 12);
            }
            AlloyWind.AddGust(new Vector3(0, 5, 0), 4f, 0.5f, 1f); AlloyWind.AddGust(new Vector3(1, 6, 1), 2f, 0.25f, 3f); Folds("two gusts", 6); Runs("they die down", 20);
            ViewKnobs.Wind.SetTransient(false); Folds("the wind is not ours", 2); ViewKnobs.Wind.SetTransient(true); AlloyWind.ForCheck.Arm(false); Folds("and not there", 2); AlloyWind.ForCheck.Arm(true); Folds("it is", 2);
        }

        private void EmViews()
        {
            DbId a = Puffs(Fx("orp_seen", Puff(), Puff("Explosion"), Puff(more: Says(Ctl.EmBirthRate, 0f))), new Vector3(0, 5, 1)); Folds("one view", 4);
            _puffs!.Views = 2; Folds("two of each frame", 3); Asks(a, 2); Folds("with a burst", 2); _puffs.Views = 0; Folds("nobody looks", 3); _puffs.Views = 1; Folds("one again", 2);
            _puffs.Draws = false; Folds("nothing is drawn", 2); _puffs.Draws = true; Folds("it is", 2);
        }

        private void EmFaded()
        {
            DbId a = Puffs(Fx("orp_roof", Puff(), Puff("Explosion"), Puff("Single"), Puff(def: static d => d.ChunkName = "orp_shard")), new Vector3(0, 5, 1)); Shard(); Folds("in the open", 4);
            foreach ((string name, Action<int, float> set) in ((string, Action<int, float>)[])[("a roof", static (p, v) => SceneDb.PartFade[p] = v), ("the fog of war", static (p, v) => SceneDb.PartReveal[p] = v)])
                foreach (float v in (float[])[0.5f, 0f, 1f])
                {
                    for (int k = 1; k <= 4; k++) set(PartOf(a, k), v);
                    Asks(a, 2); Folds($"{name} at {v.ToString(CultureInfo.InvariantCulture)}", 3);
                }
        }

        private void EmTaken()
        {
            ModelDef mist = Fx("tnp_gmist", Puff()), marked = Fx("orp_marked", Puff(), Puff()), dust = Fx("fx_step_dust", Puff());
            marked.Nodes[2].Name = "cxmist1";
            DbId[] all = [Puffs(mist, new Vector3(0, 5, 0)), Puffs(marked, new Vector3(3, 5, 0)), Puffs(dust, new Vector3(6, 5, 0))];
            Folds("no mist of ours", 5);
            using (MistFixture.Switches.Force())
            {
            Folds("ours", 5); MistFixture.Fogged(MistFixture.Flat(), Vector3.Zero); Folds("over ground", 4);
            }
            Folds("and none again", 4);
            foreach (string how in (string[])[Particles.FootDustClassic, Particles.FootDustOff, Particles.FootDust3D]) { _puffs!.Held(Particles.FootDust, how); Folds($"the dust of a step is {how}", 2); }
        }

        private void EmKnobs()
        {
            DbId a = Puffs(Fx("orp_knob", Puff("Fountain", Windy, static d => (d.XGrid, d.YGrid) = (3, 3), Says(Ctl.EmFrameEnd, 5f), Says(Ctl.EmFps, 9f)), Puff("Fountain", 0, static d => d.Blend = "Normal")), new Vector3(0, 5, 1)); Folds("as it is", 5);
            AlloyWind.ForCheck.Blows(new Vector3(1, 1, 0));
            WorldImpulses.Blast(new Vector3(0, 6, 1), 6f); Folds("a blast nearby", 2);
            foreach (Knob k in (Knob[])[.. EmitterSim.G.Knobs, .. Particles.G.Knobs, .. WorldImpulses.G.Knobs, ViewKnobs.Wind])
            {
                if (k is not Knob<bool> b) continue;
                bool was = b.V;
                b.SetTransient(!was); Folds($"{k.Key} is {(was ? "off" : "on")}", 3); b.SetTransient(was); Folds($"{k.Key} is {(was ? "on" : "off")} again", 2);
            }
            foreach (Knob<float> k in (Knob<float>[])[WorldImpulses.Strength, WorldImpulses.Particles])
            {
                float was = k.V;
                foreach (float v in (float[])[0f, k.Max]) { WorldImpulses.Blast(new Vector3(0, 6, 1), 6f); k.SetTransient(v); Folds($"{k.Key} at {v.ToString(CultureInfo.InvariantCulture)}", 2); }
                k.SetTransient(was);
            }
        }

        private void EmNotFinite()
        {
            // of an emitter that has stood for a while: a block for a burst without end is as large as the arena may ever be, and only one that is alone in it gets it
            (string, int)[] tracks = [("rate", Ctl.EmBirthRate), ("life", Ctl.EmLifeExp), ("speed", Ctl.EmVelocity), ("jitter", Ctl.EmRandVel), ("spread", Ctl.EmSpread), ("mass", Ctl.EmMass), ("turning", Ctl.EmParticleRot), ("width", Ctl.EmXSize), ("first cell", Ctl.EmFrameStart), ("last cell", Ctl.EmFrameEnd), ("size", Ctl.EmSizeStart), ("pull", Ctl.EmGrav), ("drag", Ctl.EmDrag), ("bounce", Ctl.EmBounceCo)];
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3));
            foreach (float x in (float[])[float.NaN, float.PositiveInfinity, float.NegativeInfinity, float.MaxValue, float.Epsilon, -0f])
                foreach ((string name, int type) in tracks)
                {
                    string who = $"{name} of {(1f / x < 0f && x == 0f ? "minus nothing" : x.ToString(CultureInfo.InvariantCulture))}";
                    DbId a = Puffs(Fx("orp_odd", Puff("Fountain", Any | Bounces | Windy), Puff("Fountain", P2p)), new Vector3(0, 5, 1)); Aims(a, goal, 2);
                    AsOne($"{who}: before", () => Folds("on", 3));
                    Drives(a, type, x); Drives(a, type, x, k: 2); Folds(who, 2); AsOne($"{who}: on", () => Folds("on", 6));
                    Ends(a); AsOne($"{who}: gone", () => Fold("gone"));
                }
        }

        private void EmTold()
        {
            EmitterSim.ForCheck.Dumps(true);
            DbId goal = Puffs(Fx("orp_goal"), new Vector3(3, 9, 3)), a = Puffs(Fx("orp_told", Puff(), Puff("Lightning"), Puff("Explosion")), new Vector3(0, 5, 1)), b = Puffs(Fx("orp_told2", Puff(more: Says(Ctl.EmBirthRate, 0f))), new Vector3(0, -80, 1)), c = Puffs(Fx("orp_told3", Puff()), new Vector3(1, 5, 1));
            Aims(a, goal, 2); Seam.ObjectFns.ChunkJoin(c, _panel); Folds("the first of a session", 6); Seam.ObjectFns.ChunkJoin(c, _world); Moved(b, new Vector3(0, 5, 1)); Folds("and later", 5);
            SceneDb.SceneAnimOn[_world.Index] = false; Folds("a scene that does not animate", 3); SceneDb.SceneAnimOn[_world.Index] = true;
            for (int k = 0; k < 40; k++) Puffs(Fx($"orp_tell{k}", Puff(more: Says(Ctl.EmBirthRate, k % 4)), Puff("Explosion"), Puff("Lightning")), new Vector3(k % 10, 5 + k / 10, 1));
            Folds("a hundred and twenty more", 6);
        }

        private void EmAreaEnds()
        {
            ModelDef m = Fx("orp_area", Puff(), Puff("Explosion"), Puff(def: static d => d.ChunkName = "orp_shard"));
            Shard();
            DbId a = Puffs(m, new Vector3(0, 5, 1)); Folds("an area", 6);
            EmitterSim.Reset(); Folds("the table is let go", 4);
            Particles.ContextLost(); Folds("the device is lost", 3);
            foreach (DbId id in Everything()) Ends(id); EmitterSim.Reset(); Folds("the area ends", 2);
            DbId b = Puffs(m, new Vector3(2, 5, 1)); Folds("another begins", 4);
            DbInputs.Reset(); Folds("the session ends", 3); foreach (DbId id in Everything()) Ends(id);
            Puffs(m, new Vector3(4, 5, 1)); Folds("and another begins", 3);
        }

        private void EmPairs()
        {
            ModelDef m = Fx("orp_pair", Puff("Fountain", OfOwner), Puff("Explosion"), Puff(more: Says(Ctl.EmBirthRate, 0f))), other = Fx("orp_other", Puff("Single"), Puff());
            Action<DbId>[] ways =
            [
                static a => Moved(a, SceneDb.ObjPos[a.Index] + Vector3.UnitX), static a => Drives(a, Ctl.EmBirthRate, 90f), static a => Drives(a, Ctl.EmLifeExp, 0.125f), static a => Asks(a, 2), static a => { SceneDb.ObjVisible[a.Index] ^= true; SceneDb.Touch(a, Dirty.Visible); },
                a => Seam.ObjectFns.ChunkJoin(a, SceneDb.ObjScene[a.Index] == _world ? _panel : _world), Ends, a => Puffs(other, SceneDb.ObjPos[a.Index]), static a => SceneDb.PartFade[PartOf(a)] = SceneDb.PartFade[PartOf(a)] < 1f ? 1f : 0.5f,
                _ => _puffs!.Look(FrameInputs.CameraPos, -FrameInputs.SceneCamFwd), static a => { Seam.ObjectSlots.ApplyScale(a, 0, 2f, 0); SceneDb.Touch(a, Dirty.Xform); }, _ => _puffs!.Dt = _puffs.Dt > 0.05f ? 1f / 32f : 0.125f,
                static a => DbAnim.ChannelSink!(PartOf(a, 3), Ctl.EmBirthRate, new Vector4(20f, 0f, 0f, 0f), 1f), static _ => EmitterSim.Reset(),
            ];
            for (int i = 0; i < ways.Length; i++)
                for (int j = 0; j < ways.Length; j++)
                {
                    if (i == j) continue;
                    DbId a = Puffs(m, new Vector3(0, 5, 1)), b = Puffs(m, new Vector3(3, 5, 1));
                    int x = i, y = j;
                    AsOne($"{i} of one and {j} of another", () => { Folds("set", 4); ways[x](a); if (SceneDb.Objects.Valid(b)) ways[y](b); Folds("changed", 4); if (SceneDb.Objects.Valid(a)) ways[y](a); Folds("and the same one", 3); foreach (DbId id in Everything()) Ends(id); Folds("gone", 1); });
                    _puffs!.Dt = 1f / 32f; _puffs.Look(new Vector3(0, -20, 6), Vector3.UnitY);
                }
        }

        private void EmLong()
        {
            var rng = new Random(77);
            Shard();
            ModelDef[] kinds =
            [
                Fx("orp_l0", Puff("Fountain", Windy)), Fx("orp_l1", Puff("Explosion", def: static d => d.BlastRadius = 3f), Puff("Single")), Fx("orp_l2", Puff("Fountain", OfOwner, static d => d.SpawnType = 1)), Fx("orp_l3", Puff("Lightning"), Puff("Fountain", P2p)),
                Fx("orp_l4", Puff("Fountain", 0, static d => d.ChunkName = "orp_shard")), Fx("orp_l5", Puff(more: [Says(Ctl.EmBirthRate, 1f), Says(Ctl.EmLifeExp, 0.1f)]), Puff(more: Says(Ctl.EmBirthRate, 0f))), Fx("vpr_l6", Puff("Explosion", def: static d => d.BlastRadius = 3f)), Fx("orp_l7", Puff("Fountain", Bezier | Inherits)),
            ];
            var all = new List<DbId>();
            for (int part = 0; part < 30; part++)
                AsOne($"part {part}", () => { for (int f = 0; f < 40; f++) { for (int n = rng.Next(4); n > 0; n--) Happens(); Fold($"{f}"); } });

            void Happens()
            {
                all.RemoveAll(static id => !SceneDb.Objects.Valid(id));
                DbId id = all.Count > 0 ? all[rng.Next(all.Count)] : default;
                var at = new Vector3(rng.Next(-20, 20), rng.Next(-30, 40), rng.Next(3));
                int what = rng.Next(20);
                if (all.Count < 6 || (what < 5 && all.Count < 60)) { all.Add(Puffs(kinds[rng.Next(kinds.Length)], at, rng.Next(6) == 0 ? ObjFlag.Creature : ObjFlag.None, scale: rng.Next(5) == 0 ? 0.5f : 1f)); return; }
                bool aimed = SceneDb.ObjModel[id.Index]!.Nodes.Any(static n => n.Kind == NodeKind.Reference);
                switch (what)
                {
                    case < 8: Ends(id); break;
                    case 8 or 9: Moved(id, at); break;
                    case 10: Moved(id, SceneDb.ObjPos[id.Index] + new Vector3(0.25f, 0, 0)); break;
                    case 11: Drives(id, Ctl.EmBirthRate, rng.Next(80)); break;
                    case 12: Drives(id, Ctl.EmLifeExp, rng.Next(1, 9) * 0.25f); break;
                    case 13: DbEmitterChannels.Forget(PartOf(id)); break;
                    case 14: if (aimed) { Aims(id, all[rng.Next(all.Count)]); if (SceneDb.ObjPartCount[id.Index] > 4) Aims(id, all[rng.Next(all.Count)], 3); } break;
                    case 15: SceneDb.ObjVisible[id.Index] ^= true; SceneDb.Touch(id, Dirty.Visible); break;
                    case 16: _puffs!.Look(new Vector3(rng.Next(-20, 20), -20, 6), new Vector3(rng.Next(-3, 4), rng.Next(1, 4), 0)); break;
                    case 17: AlloyWind.ForCheck.Blows(new Vector3(rng.Next(3), rng.Next(3), 0)); break;
                    case 18: Seam.ObjectFns.ChunkJoin(id, SceneDb.ObjScene[id.Index] == _world ? _panel : _world); break;
                    default: for (int k = 1; k < SceneDb.ObjPartCount[id.Index]; k++) Asks(id, k); break;
                }
            }
        }

        /// <summary>What throws objects stirs the air as what throws sprites does: in the colour of the blast, as a wave or in flight as a wake, and
        /// never on somebody as a bolt.</summary>
        private void EmStoneBlasts()
        {
            _puffs!.Held(WorldImpulses.Strength, 1f); _puffs.Held(WorldImpulses.Particles, 1f);
            Shard();
            NodeDef Bang(float wind, Vector3 of, string throws = "orp_shard") => Puff("Explosion", 0, d => (d.BlastRadius, d.BlastLength, d.ChunkName) = (wind, 0.5f, throws), Says(Ctl.EmColorStart, of.X, of.Y, of.Z), Says(Ctl.EmBirthRate, 6f));
            Vector3 orange = new(1f, 0.3f, 0.1f), grey = new(0.5f), dark = new(0.1f);
            ModelDef smoke = Fx("orp_smokes", Puff("Fountain", Windy), Puff("Fountain", 0, null, Says(Ctl.EmMass, 0f)), Puff("Fountain", Windy, static d => d.ChunkName = "orp_shard"));
            // Each after a blast of sprites with a glow of its own, so that none can pass with what the one before it left.
            foreach ((string name, ModelDef m, int k) in ((string, ModelDef, int)[])[("orange", Fx("orp_orange", Bang(6f, orange)), 1), ("grey", Fx("orp_grey", Bang(6f, grey)), 1), ("beside a coloured one", Fx("orp_side", Bang(4f, dark), Puff()), 1), ("of a lamp", LampModel("orp_lamp", LampNode(Blue, 5f), Bang(5f, default)), 2),
                                                                              ("without reach", Fx("orp_none", Bang(0f, orange)), 1), ("below nothing", Fx("orp_neg", Bang(-3f, orange)), 1), ("a bolt at rest", Fx("vpr_rest", Bang(6f, orange)), 1)])
            {
                DbId first = Puffs(Fx("orp_first", Bang(3f, name == "orange" ? grey : orange, "")), new Vector3(5, 6, 1)); Fold($"{name}: sprites"); Asks(first); Fold($"{name}: sprites go off"); Ends(first); Fold($"{name}: sprites gone");
                WorldImpulses.Reset();
                DbId a = Puffs(m, new Vector3(0, 6, 1)), after = Puffs(smoke, new Vector3(-1, 6, 1));
                Folds($"{name}: before", 4);
                Asks(a, k); Folds($"{name}: goes off", 4); Asks(a, k); Folds($"{name}: again", 2);
                SceneDb.PartFade[PartOf(a, k)] = 0.5f; Fold($"{name}: under a roof"); Asks(a, k); Folds($"{name}: asked there", 2); SceneDb.PartFade[PartOf(a, k)] = 1f; Folds($"{name}: and out of it", 2);
                Ends(a); Ends(after); Folds($"{name}: gone", 2);
            }
            foreach ((string name, string model, ObjFlag who, float step) in ((string, string, ObjFlag, float)[])[("a bolt", "vpr_orp", ObjFlag.None, 0.5f), ("a fast thing", "orp_fast", ObjFlag.None, 0.5f), ("a slow thing", "orp_slow", ObjFlag.None, 0.125f), ("on somebody", "orp_worn", ObjFlag.Creature, 0.5f), ("a bolt on somebody", "vpr_worn", ObjFlag.Creature, 0.5f)])
            {
                WorldImpulses.Reset();
                DbId a = Puffs(Fx(model, Bang(5f, orange)), new Vector3(-3, 6, 1), who);
                Fold($"{name}: stands");
                for (int k = 1; k <= 6; k++) { Moved(a, new Vector3(-3 + k * step, 6, 1)); if (k == 4) Asks(a); Fold($"{name}: flies, frame {k}"); }
                Folds($"{name}: stops", 3);
                Ends(a); Fold($"{name}: gone");
            }
            WorldImpulses.Reset();
            DbId man = Puffs(Fx("orp_man"), new Vector3(0, 6, 0), ObjFlag.Creature), hat = Puffs(Fx("vpr_hat", Bang(5f, orange)), new Vector3(0, 6, 2));
            SceneDb.SetAttachTo(hat.Index, man); Fold("a hat"); Asks(hat); Folds("a hat goes off", 2);
        }

        /// <summary>A burst that is asked for where none is drawn: the picture is not asked for before it can go off.</summary>
        private void EmLateUnseen()
        {
            _puffs!.Held(Particles.FootDust, Particles.FootDustOff);
            foreach ((string name, string model, Action<int, bool> hides) in ((string, string, Action<int, bool>)[])[("under a roof", "orp_roofed", static (p, on) => SceneDb.PartFade[p] = on ? 0.5f : 1f), ("the dust of a step", "fx_step_dust", (_, on) => _puffs.Held(Particles.FootDust, on ? Particles.FootDustOff : Particles.FootDustClassic))])
            {
                string picture = $"{(model == "orp_roofed" ? "orp_r" : "orp_d")}late";
                Picture(picture); _puffs.Late = true;
                DbId a = Puffs(Fx(model, Puff("Explosion", def: d => d.Texture = picture, more: Says(Ctl.EmBirthRate, 5f))), new Vector3(0, 5, 1));
                hides(PartOf(a), true); Asks(a); Folds($"{name}: asked", 2);
                _puffs.Late = false; Folds($"{name}: its material comes", 4);
                hides(PartOf(a), false); Folds($"{name}: seen", 6);
                Ends(a); Folds($"{name}: gone", 2);
            }
        }

        /// <summary>A blast spares the smoke of its own object by the object where a piece of it is of another model, as what a creature wears
        /// is: one that is somebody else's flies.</summary>
        private void EmOwnObject()
        {
            _puffs!.Held(WorldImpulses.Strength, 1f); _puffs.Held(WorldImpulses.Particles, 1f);
            static NodeDef Bang() => Puff("Explosion", 0, static d => (d.BlastRadius, d.BlastLength) = (6f, 0.5f), Says(Ctl.EmBirthRate, 6f));
            static NodeDef Smoke() => Puff("Fountain", 0, null, Says(Ctl.EmMass, 0f), Says(Ctl.EmLifeExp, 2f));
            ModelDef whole = Fx("orp_whole", Bang(), Smoke()), piece = Fx("orp_piece", Bang(), Smoke());
            DbId a = Puffs(whole, new Vector3(0, 6, 1)), b = Puffs(whole, new Vector3(1, 6, 1));
            SceneDb.PartModel[PartOf(a, 2)] = SceneDb.PartModel[PartOf(b, 2)] = piece;
            Runs("two that smoke", 20);
            Asks(a); Folds("one goes off", 6);
            Asks(b); Folds("and the other", 6);
        }
    }
}
