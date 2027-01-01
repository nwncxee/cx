using System;
using System.Collections.Generic;
using System.Globalization;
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
    /// <summary>The rows of <see cref="LightOracle"/>: its scenes on this oracle's host.</summary>
    internal static List<string> LightRows(Checker check, ExtenderLog log, StringBuilder? said) => Script.LightRows(check, log, said);

    private sealed partial class Script
    {
        /// <summary>The lights of the scene that runs, when it is one of <see cref="LightOracle"/>'s, and whether its rows are.</summary>
        private LightStage? _rig;
        private bool _lights;

        internal static List<string> LightRows(Checker check, ExtenderLog log, StringBuilder? said)
        {
            var s = new Script { _check = check, _log = log, _said = said, _lights = true };
            RunSeats(s.PlayLights);
            return s._rows;
        }

        private void PlayLights()
        {
            Lit("lights of each kind", LitKinds);
            Lit("who comes and goes", LitComings);
            Lit("what a light becomes", LitChanges);
            Lit("two changes at once", LitPairs);
            Lit("a flame", LitFlames);
            Lit("a flame that is dark", LitDarkFlames);
            Lit("posed by an animation", LitPosed);
            Lit("a light that goes out", LitFades);
            Lit("carried", LitCarried);
            Lit("an owner and its light", LitOwners);
            Lit("tiles", LitTiles);
            Lit("placeables that stand", LitStatics);
            Lit("handed on", LitHandedOn);
            Lit("the area's light", LitArea);
            Lit("fog and weather", LitFog);
            Lit("blind", LitBlind);
            Lit("the set of the bake", LitSet);
            Lit("a set that waits", LitSetWaits);
            Lit("a set that is left", LitSetLeft);
            Lit("switches", LitSwitches);
            Lit("not finite", LitNotFinite);
            Lit("many", LitMany);
            Lit("a panel", LitPanel);
            Lit("cubes", LitCubes);
            Lit("the focus", LitFocus);
            Lit("emitters", LitEmitters);
            Lit("an area ends", LitAreaEnds);
            Lit("a quiet area", LitQuiet);
            Lit("a long session", LitLong);
            Lit("a lamp on a cart", LitCart);
            Lit("a tile's lamp that stands", LitDusk);
            Lit("a campfire that is moved", LitCampfire);
            Lit("brighter than white", LitOverbright);
            Lit("a script's first colour", LitFirstColour);
            Lit("a world that ends while one fades", LitFadesNoMore);
            Lit("a flame that goes out", LitFlameOut);
            Lit("a tile's model is another", LitSwapped);
            Lit("cubes that change hands", LitCubesPassed);
        }

        private void Lit(string name, Action play) => Seats(name, () =>
        {
            foreach (string kind in LightStage.Kinds) _said_was.Remove(kind);
            using (_rig = new LightStage(this))
            {
                play();
                foreach (DbId id in Everything()) Leaves(id);
                Folds("everybody leaves", 2);
            }
            _rig = null;
        });

        private void LightRow(string key)
        {
            if (_rig == null) return;   // the scene is put away: what is left of it is the seats' table's to tell
            foreach ((string kind, string what) in _rig.Rows(_said, key))
            {
                if (_said_was.GetValueOrDefault(kind) != what) _rows.Add($"{kind}\t{key}\t{what}");
                _said_was[kind] = what;
            }
        }

        /// <summary>A frame of the lights: the clock, the animations, the fold, the terms of the view, the walk, the shadow slot's focus and
        /// its cubes -- and the frame as it stands after them.</summary>
        private sealed class LightStage : IDisposable
        {
            internal static readonly string[] Kinds = ["lights", "casters", "terms", "counts", "set", "cubes", "focus", "view", "filed", "said"];
            private readonly Script _s;
            private readonly DbLights.ForCheck _had = new();
            private readonly UniformPins _pins = new();
            private readonly LightmapBake.LightsForCheck _bake;
            internal readonly List<string> Heard = [];
            private readonly int _cubesWere = CasterPass.CubeCount;
            private readonly nint[] _cubeIdsWere = CasterPass.CubeLightId.AsSpan().ToArray();

            /// <summary>What the frame is told of the engine's area, and the camera and scene it is drawn with.</summary>
            internal FrameHoist Hoist = new() { RadiusMult = 1f };
            internal RenderSnapshot.ViewRec View = new() { CamPos = new Vector3(20, 10, 8), CamRot = Quaternion.CreateFromAxisAngle(Vector3.UnitX, 0.9f),
                                                           Fovy = 50f, Aspect = 1.5f, Near = 0.1f, Far = 80f, W = 960, H = 640, Perspective = true };
            internal DbId Camera, Scene;
            /// <summary>Seconds a frame takes, and whether its animations run.</summary>
            internal float Dt = 1f / 32f;
            internal bool Animates;
            /// <summary>The lamps with a cube as the caster pass would have picked them: the first so many of the list, kept while they are in it.</summary>
            internal int Cubes = 0;
            internal bool CubesFresh = true;
            private float _t;

            internal LightStage(Script s)
            {
                _s = s;
                _bake = new LightmapBake.LightsForCheck(line => Heard.Add(line));
                Scene = s._world;
                SceneDb.SceneFocus[Scene.Index] = default;   // a scene's row has its last tenant's
                CasterPass.CubeCount = 0;
                CasterPass.CubeLightId.AsSpan().Clear();
                Knob<bool> eased = PoseScript.Knob("crossfade");
                _pins.Hold(eased.V, eased.SetTransient, false);   // (as it was recorded, when nobody had declared it yet)
            }

            public void Dispose()
            {
                _cubeIdsWere.CopyTo(CasterPass.CubeLightId.AsSpan());
                CasterPass.CubeCount = _cubesWere;
                _pins.Dispose();
                _bake.Dispose();
                _had.Dispose();
            }

            internal void Begin()
            {
                _t += Dt;
                DbInputs.TimeForCheck = _t;
                if (!Animates) return;
                DbAnim.Animate(_s._world, Dt);
                DbAnim.Settle();
            }

            internal void Pass()
            {
                FrameHoist.FoldFog(Scene, in Hoist, out View.Fog);
                SceneFeed.TermsForCheck(Scene, in View, in Hoist);
                DbLights.Walk(Scene, in Hoist);
                SceneInputs.FocusForCheck(Camera);
                Bakes();
                SceneInputs.BindForCheck(CubesFresh);
            }

            private void Bakes()
            {
                int have = FrameInputs.LocalLightCount, want = Math.Min(Cubes, CasterPass.MaxCubes);
                Span<nint> cubes = CasterPass.CubeLightId.AsSpan()[..want];
                ReadOnlySpan<nint> now = FrameInputs.LocalLightId.AsSpan(0, have);
                for (int c = 0; c < want; c++) if (!now.Contains(cubes[c])) cubes[c] = 0;
                foreach (nint id in now)
                    if (!cubes.Contains(id) && cubes.IndexOf((nint)0) is >= 0 and var free) cubes[free] = id;
                CasterPass.CubeCount = want;
            }

            internal IEnumerable<(string Kind, string What)> Rows(StringBuilder? said, string key)
            {
                int n = FrameInputs.LightCount, live = FrameInputs.LiveLightCount;
                yield return ("lights", $"{live}{(n > live ? $"+{n - live}" : "")}: {List([.. Enumerable.Range(0, n).Select(Light)])}");
                yield return ("casters", $"{FrameInputs.LocalLightCount}: {List([.. Enumerable.Range(0, FrameInputs.LocalLightCount).Select(Caster)])}");
                yield return ("terms", $"scene {(FrameInputs.LightScene == Scene.Value ? "this" : "another")}{(FrameInputs.Blind ? ", blind" : "")}, ambient {Has(FrameInputs.HasAreaAmbient, Pow(FrameInputs.AreaAmbient))}, "
                    + $"diffuse {Has(FrameInputs.HasAreaDiffuse, Pow(FrameInputs.AreaDiffuse))} from {At(FrameInputs.AreaDiffuseDir)}, sun {Has(FrameInputs.HasSun, At(FrameInputs.SunDir))}, "
                    + $"fading {SceneInputs.HasFadingLights}, at the focus {Pow(SceneFeed.LightingAt(Scene, default))}");
                yield return ("counts", _had.Counted());
                yield return ("set", LightmapBake.LightsForCheck.Said());
                yield return ("cubes", $"{FrameInputs.LightsWithCube} of {CasterPass.CubeCount}{(CubesFresh ? "" : ", stale")}: {string.Join(' ', CasterPass.CubeLightId.AsSpan()[..Math.Min(CasterPass.CubeCount, 24)].ToArray().Select(Name))}");
                yield return ("focus", Has(FrameInputs.HasFocus, Pow(FrameInputs.Focus)));
                yield return ("view", $"{(FrameInputs.Interior ? "inside" : "outside")}{(FrameInputs.Night ? ", night" : "")}, area {FrameInputs.AreaPtr} {FrameInputs.AreaExtent.X}x{FrameInputs.AreaExtent.Y}, lightning {FrameInputs.ChanceLightning}, "
                    + $"sky {At(FrameInputs.SkyLight)}, fog {(FrameInputs.FogOn ? $"{FrameInputs.FogStart}..{FrameInputs.FogEnd} {At(FrameInputs.FogColor)}" : "off")} amount {Has(FrameInputs.HasAreaFogAmount, FrameInputs.FogAmount.ToString(CultureInfo.InvariantCulture))}, "
                    + $"camera {At(FrameInputs.CameraPos)} looks {Pow(FrameInputs.SceneCamFwd)} {FrameInputs.CamFovy} {FrameInputs.CamAspect} {FrameInputs.CamNear}..{FrameInputs.CamFar} {FrameInputs.CamViewW}x{FrameInputs.CamViewH}");
                yield return ("filed", $"lights {List([.. Enumerable.Range(0, DbInputs.LightCount).Select(static k => DbInputs.LightPart(k).ToString(CultureInfo.InvariantCulture))], " ")}, "
                    + $"emitters {List([.. DbInputs.EmitterParts.ToArray().Select(Emitter)], " ")}, rows {SceneDb.Lights.Live}, spilled {DbInputs.Spilled}");
                _s._check.Expect(key.Contains("everybody leaves") || LightRig.AuditedNow().Length == 0, $"{key}: the lights hold together, not{LightRig.Audited()}");
                yield return ("said", Heard.Count == 0 ? "-" : string.Join(" | ", Heard));
                Heard.Clear();

                string List(string[] all, string by = ", ")
                {
                    if (said != null && all.Length > 24) said.Append(key).Append('\n').AppendJoin('\n', all).Append('\n');
                    return all.Length <= 24 ? string.Join(by, all) : $"{TexRegistry.OracleHost.Digest(string.Join('\n', all))}: {string.Join(by, all[..2])} .. {all[^1]}";
                }
            }

            private static string Light(int i)
            {
                Vector4 pr = FrameInputs.AreaLightPosRange[i];
                int set = FrameInputs.AreaLightSetIndex[i], slot = FrameInputs.AreaLightSlot[i];
                return $"{Name(FrameInputs.AreaLightId[i])} {At(new Vector3(pr.X, pr.Y, pr.Z))} r{pr.W} {At(FrameInputs.AreaLightColor[i])}{(FrameInputs.AreaLightAmbient[i] ? " a" : "")}{(FrameInputs.AreaLightStatic[i] ? " s" : "")}"
                     + $"{(set >= 0 ? $" i{set}" : "")}{(slot >= 0 ? $" c{slot}" : "")}";
            }

            private static string Caster(int i)
                => $"{Name(FrameInputs.LocalLightId[i])} {At(FrameInputs.LocalLightPos[i])} r{FrameInputs.LocalLightRange[i]} {At(FrameInputs.LocalLightColor[i])}{(FrameInputs.LocalLightCarried[i] ? " c" : "")}";

            private static string Emitter(int p)
            {
                int k = DbInputs.EmitterParts.IndexOf(p), b = DbEmitterChannels.BlockOf(p);
                string rate = b < 0 ? "" : $"~{DbEmitterChannels.At(b, DbEmitterChannels.ChannelOf(Ctl.EmBirthRate)).X}/{DbEmitterChannels.At(b, DbEmitterChannels.ChannelOf(Ctl.EmVelocity)).X}/{DbEmitterChannels.At(b, DbEmitterChannels.ChannelOf(Ctl.EmColorStart)).Y}";
                return DbInputs.Emitter(k, out DbEmitter e) ? $"{p}@{At(e.World.Translation)}{(e.Enabled ? "" : "-")}{e.Def?.Update}{rate}" : $"{p}?{rate}";
            }

            /// <summary>p the part, t the row of the light table.</summary>
            private static string Name(nint id) => id == 0 ? "-" : id <= SceneDb.MaxParts ? $"p{id - 1}" : $"t{id - SceneDb.MaxParts - 1}";
            private static string Has(bool has, string what) => has ? what : $"none ({what})";
            private static string At(Vector3 v) => string.Create(CultureInfo.InvariantCulture, $"{v.X}/{v.Y}/{v.Z}");
            /// <summary>What went through a power or a rotation, to five digits: its last bit is the machine's.</summary>
            private static string Pow(Vector3 v) => string.Create(CultureInfo.InvariantCulture, $"{v.X:G5}/{v.Y:G5}/{v.Z:G5}");
        }

        // ---- the script's words ----

        /// <summary>Into another scene, or none. The scene it leaves is marked, as the seam does.</summary>
        private static void Goes(DbId id, DbId scene)
        {
            DbId was = SceneDb.ObjScene[id.Index];
            SceneDb.ObjScene[id.Index] = scene;
            SceneDb.TouchScene(was.IsNull ? scene : was, Dirty.Tree);
        }

        private void Tell(string what) => _rig!.Heard.Add(what);

        private static readonly Vector3 Warm = new(1f, 0.75f, 0.5f), Blue = new(0.25f, 0.5f, 1f);

        private static NodeDef LampNode(Vector3 colour, float radius, float mult = 1f, Action<LightDef>? def = null)
        {
            var n = new NodeDef
            {
                Kind = NodeKind.Light, ContentFlags = 0x3, Light = new LightDef(),
                Controllers = [new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Times = [0f], Values = [colour.X, colour.Y, colour.Z] },
                               new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = [0f], Values = [radius] },
                               new ControllerTrack { Type = Ctl.LightMultiplier, Columns = 1, Times = [0f], Values = [mult] }],
            };
            def?.Invoke(n.Light);
            return n;
        }

        private static NodeDef PuffNode(string update = "Fountain", float rate = 5f) => new()
        {
            Kind = NodeKind.Emitter, ContentFlags = 0x5, Emitter = new EmitterDef { Update = update, Render = "Normal" },
            Controllers = [new ControllerTrack { Type = Ctl.EmBirthRate, Columns = 1, Times = [0f], Values = [rate] },
                           new ControllerTrack { Type = Ctl.EmVelocity, Columns = 1, Times = [0f], Values = [2f] }],
        };

        /// <summary>A model of nodes that are no mesh, under a root.</summary>
        private ModelDef LampModel(string name, params NodeDef[] nodes)
        {
            for (int i = 0; i < nodes.Length; i++) (nodes[i].Name, nodes[i].Index, nodes[i].Parent) = ($"n{i + 1}", i + 1, 0);
            var m = new ModelDef { Name = name, Nodes = [new NodeDef { Name = name, Children = [.. Enumerable.Range(1, nodes.Length)] }, .. nodes] };
            foreach (NodeDef n in m.Nodes) m.NodeByName[n.Name] = n.Index;
            _on.Loose.Add(m);
            return m;
        }

        private ModelDef Torch(string name = "orc_torch") => LampModel(name, LampNode(Warm, 8f));

        private DbId Lights(ModelDef m, Vector3 at, ObjFlag flags = ObjFlag.None, DbId? scene = null)
        {
            DbId id = Thing(m, at, flags, scene);
            DbAnim.ObjectCreated(id);
            SceneDb.ObjVisible[id.Index] = true;
            SceneDb.ObjSeamFlags[id.Index] = (uint)(SeamFlag.InView | SeamFlag.Animate);   // the seam's own to write for a new object
            Holds(id, default);
            return id;
        }

        private static void Leaves(DbId id) { if (SceneDb.Objects.Valid(id)) DbAnim.ObjectRetired(id); Gone(id); }

        /// <summary>The light's animated columns as a pose leaves them: what is null stays as it was.</summary>
        private static void Posed(int p, Vector3? colour = null, float? radius = null, float? mult = null, bool keyed = false)
        {
            if (colour is { } c) { SceneDb.PartLitColour[p] = c; SceneDb.PartLitAnim[p] |= DbAnim.LitColour; }
            if (radius is { } r) { SceneDb.PartLitRadius[p] = r; SceneDb.PartLitAnim[p] |= DbAnim.LitRadius; }
            if (mult is { } m) { SceneDb.PartLitMul[p] = m; SceneDb.PartLitAnim[p] |= DbAnim.LitMul; }
            if (keyed) SceneDb.PartLitAnim[p] |= DbAnim.LitKeyed;
            SceneDb.Parts.Mark(p, Dirty.Material);
        }

        private static void Shown(DbId id, bool on) { SceneDb.ObjVisible[id.Index] = on; SceneDb.Touch(id, Dirty.Visible); }
        private static void Holds(DbId child, DbId by) => SceneDb.SetAttachTo(child.Index, by);

        private FrameHoist Outside(nint area = 7, bool night = false) => new()
        {
            RadiusMult = 1f, Area = area, HaveArea = true, Night = night, Extent = new Vector2(80, 60), HaveAreaScene = true, AreaFogStart = 20f, AreaFogEnd = 90f, FogAmount = night ? 5 : 2,
            Ambient = night ? new Vector3(0.1f, 0.1f, 0.25f) : new Vector3(0.4f, 0.4f, 0.35f), Diffuse = night ? new Vector3(0.2f, 0.2f, 0.4f) : new Vector3(1f, 0.9f, 0.7f),
            FogColour = night ? new Vector3(0.05f, 0.05f, 0.1f) : new Vector3(0.6f, 0.7f, 0.8f), PlaceableLights = 3, ChanceLightning = 0,
        };

        private ModelDef Sun() => LampModel("orc_sun", LampNode(Vector3.One, 10000f), LampNode(new Vector3(0.5f), 10000f, def: static d => d.AmbientOnly = true));

        // ---- the scenes ----

        private void LitKinds()
        {
            float far = EngineLayout.DirectionalRange;
            (string, NodeDef)[] kinds =
            [
                ("a lamp", LampNode(Warm, 8f)), ("one that casts nothing", LampNode(Warm, 8f, def: static d => d.Shadow = false)), ("ambient", LampNode(Blue, 6f, def: static d => d.AmbientOnly = true)),
                ("not dynamic", LampNode(Warm, 8f, def: static d => d.Dynamic = false)), ("of another priority", LampNode(Warm, 8f, def: static d => d.Priority = 1)),
                ("half as strong", LampNode(Warm, 8f, 0.5f)), ("too bright", LampNode(new Vector3(2f, 1f, 0.5f), 8f, 1.5f)), ("darkness", LampNode(new Vector3(-1f), 6f, 4f)), ("darkness in one colour", LampNode(new Vector3(0.5f, -0.25f, 0.5f), 6f)),
                ("black", LampNode(Vector3.Zero, 8f)), ("without reach", LampNode(Warm, 0f)), ("of a reach below nothing", LampNode(Warm, -3f)), ("without strength", LampNode(Warm, 8f, 0f)), ("of a strength below nothing", LampNode(Warm, 8f, -1f)),
                ("just short of the sun", LampNode(Warm, MathF.BitDecrement(far))), ("as far as the area's", LampNode(Blue, far)), ("the sun", LampNode(Warm, far * 2f)), ("the area's ambient", LampNode(Blue, far, def: static d => d.AmbientOnly = true)),
                ("one that says nothing", new NodeDef { Kind = NodeKind.Light, ContentFlags = 0x3 }),
            ];
            int k = 0;
            foreach ((string name, NodeDef n) in kinds)
            {
                DbId id = Lights(LampModel($"orc_l{k++}", n), new Vector3(10 + k, 5, 3));
                Folds(name, 2);
                if (k % 3 == 0) { Leaves(id); Folds($"{name}, gone", 2); }
            }
            DbId all = Lights(LampModel("orc_all", [.. kinds.Select(static x => x.Item2)]), new Vector3(3, 4, 5), Still);
            Folds("all of them on one that stands", 3);
            Leaves(all);
            Folds("it goes", 3);
        }

        private void LitComings()
        {
            Lighting.Fadeout.V = 0;
            ModelDef t = Torch(), two = LampModel("orc_two", LampNode(Warm, 8f), LampNode(Blue, 4f));
            Fold("nobody");
            DbId a = Lights(t, new Vector3(10, 10, 2)); Folds("the first", 3);
            DbId b = Lights(two, new Vector3(14, 10, 2), Still); Folds("two on one that stands", 3);
            DbId c = Lights(t, new Vector3(18, 10, 2), ObjFlag.Creature); Folds("somebody", 2);
            Place(a, new Vector3(11, 10, 2)); Folds("the first moves", 2);
            Place(b, new Vector3(14, 11, 2)); Folds("the one that stands is moved", 3);
            Place(b, new Vector3(14, 12, 2)); Folds("and again", 3);
            Place(a, new Vector3(12, 10, 2)); Place(c, new Vector3(18, 11, 2)); Folds("two move", 2);
            Leaves(a); Folds("the first goes", 2);
            DbId d = Lights(t, new Vector3(22, 10, 2), Still); Leaves(c); Folds("one comes and one goes", 3);
            Leaves(b); Leaves(d); Folds("all go", 2);
            DbId e = Lights(t, new Vector3(1, 1, 1), Still); Leaves(e); Folds("one that never saw a frame", 2);
        }

        private void LitChanges()
        {
            Lighting.Fadeout.V = 0;
            ModelDef t = Torch();
            foreach (ObjFlag kind in (ObjFlag[])[ObjFlag.None, Still])
            {
                string who = kind == Still ? "one that stands" : "one that may move";
                DbId a = Lights(t, new Vector3(10, 10, 2), kind), near = Lights(t, new Vector3(15, 10, 2), kind);
                int p = PartOf(a);
                Folds(who, 3);
                Posed(p, colour: Blue); Folds($"{who}: another colour", 3);
                Posed(p, radius: 5f); Folds($"{who}: another reach", 3);
                Posed(p, mult: 1.5f); Folds($"{who}: another strength", 3);
                Posed(p, colour: new Vector3(1.5f, 1f, 1f)); Folds($"{who}: too bright", 2);
                Posed(p, colour: Vector3.Zero); Folds($"{who}: black", 3);
                Posed(p, colour: new Vector3(-0.5f)); Folds($"{who}: darkness", 2);
                Posed(p, colour: Warm); Folds($"{who}: as it was", 2);
                Posed(p, radius: 0f); Folds($"{who}: no reach", 3);
                Posed(p, radius: 6f); Folds($"{who}: reach again", 3);
                Shown(a, false); Folds($"{who}: hidden", 3);
                Shown(a, true); Folds($"{who}: shown", 3);
                Goes(a, default); Folds($"{who}: in no scene", 3);
                Goes(a, _panel); Folds($"{who}: in another", 2);
                Goes(a, _world); Folds($"{who}: back", 3);
                SceneDb.ObjFlags[a.Index] ^= ObjFlag.Static; SceneDb.Touch(a, Dirty.Visible); Folds($"{who}: stands no more, or stands", 3);
                DbAnim.ControlLightColour(p, new Vector3(0.1f, 0.9f, 0.1f)); Folds($"{who}: coloured by a script", 3);
                Posed(p, keyed: true); Folds($"{who}: driven by keys", 3);
                Leaves(a); Leaves(near); Folds($"{who}: gone", 2);
            }
        }

        private void LitPairs()
        {
            Lighting.Fadeout.V = 3;
            ModelDef t = Torch(), sun = Sun();
            Action<DbId>[] ways =
            [
                static a => Place(a, SceneDb.ObjPos[a.Index] + Vector3.UnitX), static a => Posed(PartOf(a), colour: Blue), static a => Posed(PartOf(a), radius: 3f), static a => Shown(a, !SceneDb.ObjVisible[a.Index]),
                a => Goes(a, SceneDb.ObjScene[a.Index] == _world ? _panel : _world), static a => { SceneDb.ObjFlags[a.Index] ^= ObjFlag.Static; SceneDb.Touch(a, Dirty.Visible); }, Leaves,
                a => Lights(t, SceneDb.ObjPos[a.Index] + Vector3.UnitY), a => _rig!.Hoist.Night ^= true, static _ => DbLights.SunColour(false, Warm * (1 + SceneDb.Parts.Live)), static _ => SceneInputs.Revoke(),
            ];
            DbId s = Lights(sun, new Vector3(0, 300, 900), ObjFlag.None);
            _rig!.Hoist = Outside();
            for (int i = 0; i < ways.Length; i++)
                for (int j = 0; j < ways.Length; j++)
                {
                    if (i == j) continue;
                    DbId a = Lights(t, new Vector3(10, 10, 2), Still), b = Lights(t, new Vector3(20, 10, 2), (i + j) % 2 == 0 ? ObjFlag.None : Still);
                    int x = i, y = j;
                    AsOne($"{i} of one and {j} of another", () => { Folds("set", 2); ways[x](a); ways[y](b); Folds("changed", 3); foreach (DbId id in Everything()) if (id != s) Leaves(id); Folds("gone", 1); });
                }
        }

        /// <summary>The nodes of an animation that moves the first light of a model: a root, which pairs with the model's, and the light under it.</summary>
        private static AnimNode[] Moves(ControllerTrack[] by) => [new AnimNode { Name = "root" }, new AnimNode { Name = "n1", Kind = NodeKind.Light, Parent = 0, Controllers = by }];

        private ModelDef Flame(string name, float lo = 6f, float hi = 8f)
        {
            ModelDef m = LampModel(name, LampNode(Warm, hi));
            m.Anims = [new AnimDef { Name = "animloop01", Length = 1f, Nodes = Moves([
                new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = [0f, 0.5f, 1f], Values = [hi, lo, hi] },
                new ControllerTrack { Type = Ctl.LightMultiplier, Columns = 1, Times = [0f, 0.3f, 1f], Values = [1f, 0.8f, 1f] }]) }];
            return m;
        }

        private void LitFlames()
        {
            Lighting.Fadeout.V = 0;
            ModelDef f = Flame("orc_flame"), wild = Flame("orc_wild", 0.5f);
            foreach (ObjFlag kind in (ObjFlag[])[ObjFlag.None, Still])
            {
                string who = kind == Still ? "standing" : "carried about";
                DbId a = Lights(f, new Vector3(10, 10, 2), kind), b = Lights(wild, new Vector3(15, 10, 2), kind), c = Lights(Torch(), new Vector3(20, 10, 2), kind);
                Folds($"{who}: not lit yet", 2);
                Posed(PartOf(a), radius: 7f); Folds($"{who}: within its pulse", 4);
                Posed(PartOf(a), radius: 6.5f, mult: 0.9f); Folds($"{who}: in both", 3);
                Posed(PartOf(b), radius: 3f, keyed: true); Folds($"{who}: a wild one, driven by keys", 4);
                Lighting.Flicker.V = 0.5f; Folds($"{who}: half the flicker", 3);
                Lighting.Flicker.V = 2f; Folds($"{who}: twice", 3);
                Lighting.FlickerSpeed.V = 3f; Folds($"{who}: faster", 3);
                Lighting.Flicker.V = 0f; Folds($"{who}: none", 3);
                Lighting.Flicker.V = 1f; Lighting.FlickerSpeed.V = 1f; Folds($"{who}: again", 3);
                Posed(PartOf(a), radius: 20f); Folds($"{who}: past its pulse", 2);
                Posed(PartOf(a), radius: 7.9f, colour: new Vector3(1.5f, 0.5f, 0.25f)); Folds($"{who}: too bright", 3);
                Posed(PartOf(a), colour: new Vector3(-0.5f, 0.5f, 0.5f)); Folds($"{who}: darkness that flickers", 3);
                Place(c, new Vector3(20, 11, 2)); Folds($"{who}: another moves", 3);
                Leaves(c); Folds($"{who}: another goes", 3);
                Stays($"{who}: a while", 40);
                Leaves(a); Leaves(b); Folds($"{who}: all gone", 1);
            }
        }

        private void LitDarkFlames()
        {
            Lighting.Fadeout.V = 0;
            ModelDef f = Flame("orc_dark", 0.0001f);
            foreach (ObjFlag kind in (ObjFlag[])[ObjFlag.None, Still])
            {
                string who = kind == Still ? "standing" : "carried about";
                DbId a = Lights(f, new Vector3(10, 10, 2), kind), b = Lights(Torch(), new Vector3(20, 10, 2), kind);
                Posed(PartOf(a), radius: 4f);
                Lighting.Flicker.V = 2f; Folds($"{who}: all the way down", 6);
                Posed(PartOf(a), colour: new Vector3(float.Epsilon, 0f, 0f)); Folds($"{who}: so dark that the wave puts it out", 8);
                Place(b, new Vector3(20, 11, 2)); Folds($"{who}: another moves", 4);
                Posed(PartOf(a), colour: Warm); Folds($"{who}: light again", 4);
                Leaves(a); Leaves(b); Folds($"{who}: gone", 1);
            }
        }

        private void LitPosed()
        {
            Lighting.Fadeout.V = 0;
            ModelDef f = Flame("orc_burns"), dusk = LampModel("orc_window", LampNode(Warm, 0f));
            dusk.Anims = [new AnimDef { Name = "night", Length = 0.25f, TransTime = 0.1f, Nodes = Moves([new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = [0f, 0.25f], Values = [0f, 9f] }]) },
                          new AnimDef { Name = "day", Length = 0.1f, TransTime = 0.1f, Nodes = Moves([new ControllerTrack { Type = Ctl.LightRadius, Columns = 1, Times = [0f], Values = [0f] }]) }];
            SceneDb.SceneAnimOn[_world.Index] = true;
            _rig!.Animates = true;
            DbId a = Lights(f, new Vector3(18, 10, 2)), w = Lights(dusk, new Vector3(20, 12, 2), Still);
            DbScene.Join(_world, a); DbScene.Join(_world, w);
            Folds("nothing plays", 2);
            Tell($"{DbAnim.PlayAnimation(a, "animloop01", 1f, RunFlags.Loop, 0f)}"); Folds("the flame burns", 6);
            Tell($"{DbAnim.PlayAnimation(w, "night", 1f, 0, 0f)}"); Folds("the window is lit", 12);
            Tell($"{DbAnim.PlayAnimation(w, "day", 1f, 0, 0f)}"); Folds("and dark again", 8);
            Leaves(a); Leaves(w); Folds("gone", 2);
        }

        private void LitFades()
        {
            ModelDef t = Torch(), amb = LampModel("orc_glow", LampNode(Blue, 5f, def: static d => d.AmbientOnly = true));
            DbId[] Row(int n, float y, ObjFlag kind = ObjFlag.None) => [.. Enumerable.Range(0, n).Select(k => Lights(k % 5 == 4 ? amb : t, new Vector3(k, y, 2), kind))];
            void AllLeave(DbId[] ids) { foreach (DbId id in ids) Leaves(id); }
            Lighting.Fadeout.V = 4;
            DbId[] stay = Row(3, 0, Still), go = Row(6, 5);
            Folds("nine", 2);
            Leaves(go[0]); Folds("one goes", 2);
            Leaves(go[4]); Folds("an ambient one too", 2);
            Shown(go[1], false); Folds("one is hidden", 2); Shown(go[1], true); Folds("and shown before it was gone", 5);
            Shown(stay[0], false); Folds("one that stands is hidden", 6); Shown(stay[0], true); Folds("and shown", 2);
            Place(go[2], new Vector3(40, 5, 2)); Shown(go[3], false); Folds("one moves while another goes", 6);
            Lighting.Fadeout.V = 20; Leaves(go[5]); Folds("a long one", 3);
            Lighting.Fadeout.V = 5; Folds("made shorter", 6);
            Leaves(go[2]); Fold("another"); Lighting.Fadeout.V = 0; Folds("none any more", 2);
            AllLeave(go); AllLeave(stay); Folds("all gone", 2);
            Lighting.Fadeout.V = 3;
            foreach (int n in (int[])[8, 9, 15, 16, 17, 50])
            {
                go = Row(n, 9); Folds($"{n} come", 1);
                AllLeave(go); Folds($"{n} go at once", 4);
            }
            go = Row(20, 9); Fold("twenty come"); AllLeave(go[..10]); Fold("ten go"); AllLeave(go[10..]); Folds("and ten more", 4);
            go = Row(4, 9); Folds("four come", 1); AllLeave(go); Fold("and go"); SceneInputs.Revoke(); Folds("the world ends meanwhile", 2);
        }

        private void LitCarried()
        {
            Lighting.Fadeout.V = 0;
            _rig!.Cubes = 4;
            ModelDef t = Torch(), none = LampModel("orc_none", new NodeDef { Kind = NodeKind.Dummy });
            ModelDef spell = LampModel("orc_spell", LampNode(Blue, 7f)), door = LampModel("orc_door", LampNode(Warm, 5f)), shaft = LampModel("fx_light_clr", LampNode(Blue, 5f)), body = LampModel("orc_body", LampNode(Warm, 5f));
            (spell.Classification, door.Classification, body.Classification) = (HitTest.ClassEffect, HitTest.ClassDoor, HitTest.ClassCharacter);
            foreach ((string name, ModelDef m) in ((string, ModelDef)[])[("a spell", spell), ("a door", door), ("a shaft of light", shaft), ("a thing of the class of a body", body), ("a torch", t)])
            {
                DbId id = Lights(m, new Vector3(10, 10, 2)); Folds(name, 2); Leaves(id);
            }
            DbId who = Lights(none, new Vector3(5, 5, 0), ObjFlag.Creature), hand = Lights(none, new Vector3(5, 5, 1)), torch = Lights(t, new Vector3(5, 5, 2)), lies = Lights(t, new Vector3(9, 5, 0));
            Folds("one torch by itself, one near", 2);
            Holds(torch, hand); Folds("in a hand of nobody", 2);
            Holds(hand, who); Folds("in the hand of somebody", 2);
            Place(who, new Vector3(6, 5, 0)); Place(torch, new Vector3(6, 5, 2)); Folds("who walks", 3);
            Holds(torch, default); Folds("it is dropped", 2);
            Holds(torch, torch); Folds("it holds itself", 2);
            Holds(torch, hand); Leaves(hand); Folds("the hand goes", 2);
            Holds(torch, who); Leaves(who); Folds("the owner goes", 2);
            DbId chief = Lights(none, new Vector3(5, 5, 0));
            SceneDb.ObjSeamFlags[chief.Index] = (uint)SeamFlag.Character;
            Holds(lies, chief); Folds("somebody the seam knows", 2);
            DbId[] chain = [.. Enumerable.Range(0, 10).Select(k => Lights(none, new Vector3(k, 0, 0)))];
            for (int k = 1; k < chain.Length; k++) Holds(chain[k], chain[k - 1]);
            SceneDb.ObjFlags[chain[0].Index] |= ObjFlag.Creature;
            for (int k = 6; k < 10; k++) { Holds(lies, chain[k]); Folds($"at the end of {k + 1}", 2); }
            Holds(chain[0], chain[3]); SceneDb.ObjFlags[chain[0].Index] &= ~ObjFlag.Creature; Folds("a ring of them", 2);
            DbId stand = Lights(t, new Vector3(30, 5, 2), Still); Folds("one that stands", 3);
            Holds(stand, chief); Folds("is taken up", 3);
        }

        private void LitOwners()
        {
            foreach (int fade in (int[])[0, 3])
            {
                Lighting.Fadeout.V = fade;
                ModelDef t = Torch(), two = LampModel("orc_pair", LampNode(Warm, 8f), LampNode(Blue, 4f));
                DbId a = Lights(two, new Vector3(10, 10, 2)), b = Lights(two, new Vector3(20, 10, 2), Still), c = Lights(t, new Vector3(30, 10, 2)), d = Lights(t, new Vector3(35, 10, 2), Still);
                string f = $"fade {fade}: ";
                Folds(f + "four", 3);
                DbInputs.PartDestroyed(PartOf(a)); Folds(f + "a light goes before its owner", 2);
                DbInputs.PartDestroyed(PartOf(b, 2)); Folds(f + "and one of what stands", 3);
                Dropped(a); Folds(f + "the owner with the light still filed", 5);
                Dropped(b); Folds(f + "and what stands", 5);
                SceneDb.Objects.Free(c); Folds(f + "an owner without its parts", 4);
                foreach (int p in (int[])[PartOf(c), PartOf(c, 0)]) { DbInputs.PartDestroyed(p); }
                SceneDb.Parts.FreeRange(PartOf(c, 0)); Folds(f + "and they after it", 3);
                Leaves(d); Folds(f + "all", 4);
            }
        }

        private void LitTiles()
        {
            Lighting.Fadeout.V = 3;
            foreach (string pic in (string[])["tcn01_floor01", "tcn01_wall01"]) Picture(pic);
            TileBuild.InitGrid(_world, 4, 4, 0, 10f);
            TileBuild.SetTileset(5f);
            ModelDef m = TileBuildCheck.TileModel(), other = TileBuildCheck.MakeModel("orc_room", TileBuildCheck.Light("orc_roomml2", 1, new Vector3(1, 1, 3)), TileBuildCheck.Light("window", 2, new Vector3(2, 2, 2)));
            _on.Loose.Add(m); _on.Loose.Add(other);
            Vector3 one = TileBuild.CellPos(1, 1, 0), two = TileBuild.CellPos(2, 1, 0);
            int t = TileBuild.Place(_world, m, one, 0, 0); Folds("a tile", 3);
            TileBuild.Place(_world, m, two, 1, 0); Folds("another, turned", 3);
            TileBuild.SetTileLights(_world, one, new Vector3(1f, 0.5f, 0.25f), Blue); Folds("coloured", 3);
            TileBuild.SetTileLights(_world, one, new Vector3(1f, 0.5f, 0.25f), Blue); Folds("coloured the same", 2);
            TileBuild.SetTileLights(_world, one, Vector3.Zero, Vector3.Zero); Folds("dark", 3);
            TileBuild.SetTileLights(_world, one, Vector3.One, Vector3.One); Folds("white", 3);
            for (int c = 0; c < SceneDb.TileLightCount[t]; c++)
                if (SceneDb.LitPart[TileBuild.LightAt(t, c)] is >= 0 and var p) { Posed(p, radius: 3f); Folds($"light {c} is posed", 3); }
            ModelDef fire = Flame("fx_flame01");
            DbId f1 = Lights(fire, default), f2 = Lights(fire, default);
            Posed(PartOf(f1), radius: 7f);
            TileBuild.SetTileFlames(_world, one, f1, f2); Folds("two flames", 3);
            TileBuild.SetTileFlames(_world, one, default, default); Folds("taken away", 3);
            TileBuild.Place(_world, other, one, 2, 0); LightmapBake.OnTileChanged(); Folds("another tile in its place", 5);
            TileBuild.DeleteTile(_world, two); Folds("one is deleted", 5);
            TileBuild.Place(_world, m, two, 0, 1); Folds("one of the border", 2);
            int panel = TileBuild.Place(_panel, m, one, 0, 0); Folds("one in a panel", 2);
            _check.Expect(t >= 0 && panel >= 0, "the script's tiles are placed");
            TileBuild.SceneRevoke(_world); Folds("the world's go", 5);
            TileBuild.ResetAll(); Folds("all go", 2);
        }

        private void LitStatics()
        {
            Lighting.Fadeout.V = 0;
            TileBuild.InitGrid(_world, 4, 4, 0, 10f);
            TileBuild.SetTileset(5f);
            ModelDef candle = LampModel("orc_candle", LampNode(Warm, 4f, 1.5f)), lit = LampModel("orc_lit", LampNode(Blue, 5f, def: static d => { d.Dynamic = false; d.Shadow = false; }), LampNode(Warm, 3f, def: static d => d.AmbientOnly = true));
            DbId a = TileBuild.PlaceStatic(_world, candle, new Vector3(12, 12, 1), Quaternion.Identity); Folds("a candle", 3);
            DbId b = TileBuild.PlaceStatic(_world, lit, new Vector3(14, 12, 1), Quaternion.Identity); Folds("another with two", 3);
            Shown(a, false); Folds("the candle hidden", 3); Shown(a, true); Folds("shown", 3);
            DbLightSet.SetPartColour(a, "n1", Blue); Folds("coloured by its part's name", 3);
            Tell($"reach {DbLightSet.MaxRadius(a)} {DbLightSet.MaxRadius(b)} {DbLightSet.MaxRadius(default)}"); Fold("asked");
            int row = Enumerable.Range(1, SceneDb.Lights.High - 1).First(k => SceneDb.LitObj[k] == a);
            SceneDb.LitPos[row] += Vector3.UnitZ; SceneDb.Lights.Mark(row, Dirty.Xform); Folds("its row moved", 3);
            int still = Enumerable.Range(1, SceneDb.Lights.High - 1).First(k => SceneDb.LitObj[k] == b);
            SceneDb.LitPos[still] += Vector3.UnitZ; SceneDb.Lights.Mark(still, Dirty.Xform); Folds("the row of one that never changed", 3);
            DbId stays = TileBuild.PlaceStatic(_world, candle, new Vector3(22, 12, 1), Quaternion.Identity); Folds("a second candle", 3);
            int row2 = Enumerable.Range(1, SceneDb.Lights.High - 1).First(k => SceneDb.LitObj[k] == stays);
            SceneDb.LitPos[row2] += Vector3.UnitZ; SceneDb.Lights.Mark(row2, Dirty.Xform); Folds("whose row moves", 3);
            DbId post = Lights(Torch(), new Vector3(20, 12, 2), Still); Folds("a post", 2);
            Matrix4x4 at = SceneDb.PartWorld[PartOf(post)]; at.M43 += 3f; SceneDb.PartWorld[PartOf(post)] = at; SceneDb.Parts.Mark(PartOf(post), Dirty.Xform); Folds("its light moves and it does not", 3);
            Leaves(post); Folds("gone", 2);
            DbId torch = TileBuild.PlaceStatic(_world, Flame("orc_sconce"), new Vector3(24, 12, 1), Quaternion.Identity); Folds("a torch on a wall", 2);
            DbId near = Lights(Torch(), new Vector3(26, 12, 1));
            Posed(PartOf(torch), radius: 7f); Folds("flickers by its row", 3); Posed(PartOf(torch), radius: 8.1f); Place(near, new Vector3(26, 13, 1)); Folds("a hair past its key", 3); Posed(PartOf(torch), radius: 8.3f); Folds("well past it", 3); Leaves(near);
            DbId c = Lights(LampModel("orc_none2", new NodeDef { Kind = NodeKind.Dummy }), default, ObjFlag.Creature);
            Holds(b, c); Folds("one is carried", 3);
            TileBuild.DeleteTile(_world, new Vector3(12, 12, 0)); Folds("no tile there to delete", 2);
            TileBuild.ResetAll(); Folds("all go", 2);
        }

        private void LitHandedOn()
        {
            foreach (int fade in (int[])[0, 4])
            {
                Lighting.Fadeout.V = fade;
                string f = $"fade {fade}: ";
                ModelDef t = Torch(), cold = LampModel("orc_cold", LampNode(Blue, 4f)), flame = Flame("orc_handed"), none = LampModel("orc_nolight", new NodeDef { Kind = NodeKind.Dummy });
                DbId a = Lights(t, new Vector3(10, 10, 2), Still), b = Lights(t, new Vector3(20, 10, 2));
                Folds(f + "two", 3);
                Posed(PartOf(a), colour: new Vector3(0.3f), keyed: true); Folds(f + "one posed", 2);
                Leaves(a); DbId c = Lights(cold, new Vector3(12, 10, 2), Still); Folds(f + "its row goes to another", 4);
                Tell($"{(c.Index == a.Index ? "the row" : "another row")}, {(PartOf(c) == PartOf(b) - 2 ? "the part" : "another part")}");
                Leaves(b); DbId d = Lights(flame, new Vector3(22, 10, 2)); Posed(PartOf(d), radius: 7f); Folds(f + "a flame where a torch was", 4);
                Dropped(c); DbId e = Lights(t, new Vector3(14, 10, 2), Still); Folds(f + "dropped and handed on in one frame", 4);
                Leaves(e); DbId g = Lights(none, new Vector3(14, 10, 2), Still); Folds(f + "to one without a light", 4);
                for (int k = 0; k < 4; k++) { Place(g, new Vector3(15 + k, 10, 2)); Leaves(g); g = Lights(k % 2 == 0 ? t : cold, new Vector3(30 + k, 10, 2), Still); Folds(f + $"handed on, {k}", 2); Place(g, new Vector3(30 + k, 11, 2)); Fold(f + $"and moved, {k}"); }
                foreach (DbId id in Everything()) Leaves(id);
                Folds(f + "all gone", 5);
                TileBuild.InitGrid(_world, 4, 4, 0, 10f); TileBuild.SetTileset(5f);
                a = TileBuild.PlaceStatic(_world, t, new Vector3(12, 12, 1), Quaternion.Identity); Folds(f + "a row of the light table", 3);
                TileBuild.ResetAll(); b = TileBuild.PlaceStatic(_world, cold, new Vector3(32, 12, 1), Quaternion.Identity); Folds(f + "handed on", 4);
                TileBuild.ResetAll(); Folds(f + "none", 5);
            }
        }

        private void LitArea()
        {
            Lighting.Fadeout.V = 0;
            DbId sun = Lights(Sun(), new Vector3(0, 300, 900)), torch = Lights(Torch(), new Vector3(10, 10, 2));
            Folds("no area", 2);
            _rig!.Hoist = Outside(); Folds("day", 2);
            Place(sun, new Vector3(0, 400, 800)); Folds("the sun moves", 2);
            _rig.Hoist.Ambient = default; Folds("no ambient of its own", 2); _rig.Hoist.Diffuse = default; Folds("no colours of its own", 2);
            _rig.Hoist = Outside(); Folds("with them", 2);
            for (int k = 1; k <= 4; k++) { _rig.Hoist.Ambient *= 0.7f; _rig.Hoist.Diffuse *= new Vector3(0.9f, 0.7f, 0.5f); _rig.Hoist.FogColour *= 0.8f; Folds($"dusk {k}", 2); }
            _rig.Hoist = Outside(night: true); Folds("night", 2);
            Place(sun, new Vector3(0, 0, -900)); Folds("the light from below", 2);
            Place(sun, new Vector3(0, 0, 0)); Folds("from nowhere", 2);
            Place(sun, new Vector3(500, 0, 700)); Folds("the moon", 2);
            DbLights.SunColour(true, new Vector3(0.3f, 0.2f, 0.1f)); Folds("a script colours the ambient", 2);
            DbLights.SunColour(false, new Vector3(2f, 0.5f, -1f)); Folds("and the diffuse", 2);
            _rig.Hoist = Outside(8); Folds("another area, the colours stay", 2);
            _rig.Hoist.Interior = true; Folds("inside", 2);
            _rig.Hoist.Ambient = default; _rig.Hoist.Diffuse = default; Folds("an area without colours", 2);
            Shown(sun, false); Folds("no sun", 2); Shown(sun, true); Folds("the sun", 2);
            DbId second = Lights(LampModel("orc_sun2", LampNode(Blue, 9000f)), new Vector3(900, 0, 100)); Folds("two suns", 2);
            Leaves(sun); Folds("one left", 2); Leaves(second); Folds("none left", 2);
            Leaves(torch);
        }

        private void LitFog()
        {
            _rig!.Hoist = Outside(); Fold("day");
            _rig.Hoist.FogAmount = 0; Fold("thin"); _rig.Hoist.FogAmount = 15; Fold("thick");
            for (int k = 0; k < 3; k++) { _rig.Hoist.AreaFogEnd -= 20f; _rig.Hoist.FogColour *= 0.9f; Fold($"it closes in, {k}"); }
            _rig.Hoist.ChanceLightning = 60; Fold("a storm"); _rig.Hoist.ChanceLightning = 0; Fold("over");
            _rig.Hoist.SkyLight = new Vector3(0.02f, 0.05f, 0.03f); Fold("an aurora");
            _rig.Hoist.HaveAreaScene = false; Fold("the area has no scene");
            SceneDb.SceneFogOn[_world.Index] = true; Fold("the scene's own fog");
            SceneDb.SceneFogOn[_world.Index] = false; Fold("is off");
            SceneDb.BlindLights = Lights(Torch(), default); _rig.Hoist = Outside(); Fold("blind"); SceneDb.BlindLights = default; Fold("not blind");
            _rig.View.CamPos = new Vector3(5, 5, 20); _rig.View.CamRot = Quaternion.Identity; _rig.View.Fovy = 65f; Fold("another camera");
            _rig.Hoist = new FrameHoist { RadiusMult = 1f }; Fold("no area");
        }

        private void LitBlind()
        {
            Lighting.Fadeout.V = 0;
            DbId sun = Lights(Sun(), new Vector3(0, 300, 900)), a = Lights(Torch(), new Vector3(10, 10, 2)), b = Lights(Flame("orc_seen"), new Vector3(20, 10, 2), Still), none = Lights(LampModel("orc_dim", new NodeDef { Kind = NodeKind.Dummy }), default);
            Posed(PartOf(b), radius: 7f);
            _rig!.Hoist = Outside(); Folds("all see", 3);
            foreach ((string name, DbId by) in ((string, DbId)[])[("one without a light", none), ("the torch", a), ("the flame", b), ("the sun", sun)])
            {
                SceneDb.BlindLights = by; Folds(name, 4);
                Place(a, SceneDb.ObjPos[a.Index] + Vector3.UnitX); Folds($"{name}, and the torch moves", 2);
            }
            Leaves(sun); Folds("who is seen goes", 2);
            SceneDb.BlindLights = default; Folds("all see again", 3);
        }

        /// <summary>An area that is loaded, with charts, over three that stand, one that flickers and one that is carried.</summary>
        private (DbId[] Stand, DbId Flame, DbId Held) Baked()
        {
            Lighting.Fadeout.V = 0;
            ModelDef t = Torch();
            DbId[] stand = [Lights(t, new Vector3(10, 10, 2), Still), Lights(t, new Vector3(20, 10, 2), Still), Lights(t, new Vector3(30, 10, 2))];
            DbId flame = Lights(Flame("orc_hearth"), new Vector3(40, 10, 2), Still), held = Lights(t, new Vector3(12, 14, 2), ObjFlag.Creature);
            _rig!.Hoist = Outside();
            LightmapBake.LightsForCheck.Charted = true;
            Folds("before it is loaded", 2);
            LightmapBake.LightsForCheck.Loaded = true;
            Folds("loaded", 5);
            return (stand, flame, held);
        }

        private void LitSet()
        {
            (DbId[] stand, DbId flame, DbId held) = Baked();
            Place(held, new Vector3(13, 14, 2)); Folds("the torch-bearer walks", 4);
            Place(held, new Vector3(14, 14, 2)); Folds("and walks on", 3);
            Posed(PartOf(flame), radius: 7f); Folds("the hearth flickers", 5);
            Place(held, new Vector3(15, 14, 2)); Folds("beside the hearth", 3);
            Place(stand[0], new Vector3(10.5f, 10, 2)); Folds("one is nudged", 4);
            Place(stand[0], new Vector3(15, 10, 2)); Folds("one is moved", 5);
            Posed(PartOf(stand[1]), colour: Blue); Folds("one is recoloured", 5);
            Shown(stand[1], false); Folds("one is hidden", 5);
            Shown(stand[1], true); Folds("and shown", 5);
            Leaves(stand[2]); Folds("one that only happens to stand goes", 5);
            DbId late = Lights(Torch(), new Vector3(33, 10, 2), Still); Folds("one comes late", 4);
            LightmapBake.OnTileChanged(); Folds("a tile changes", 5);
            Holds(late, held); Folds("one is taken up", 5);
            Place(held, new Vector3(16, 14, 2)); Folds("and carried", 3);
            for (int k = 0; k < 10; k++) { int x = k; AsOne($"recoloured for ever, {k}", () => { Posed(PartOf(stand[0]), colour: new Vector3(0.1f * (x + 1))); Folds("so", 4); }); }
            Folds("and left", 2);
            Place(stand[1], new Vector3(60, 10, 2)); Folds("one goes far, and the set is left with it", 3);
            for (int k = 0; k < 4; k++) { Place(held, new Vector3(18 + k, 14, 2)); Fold($"the torch-bearer walks on, {k}"); }
            Place(stand[1], new Vector3(20, 10, 2)); Folds("back where the set has it", 3);
            LightmapBake.LightsForCheck.Loaded = false; _rig!.Hoist = Outside(9); Folds("another area begins", 2);
            LightmapBake.LightsForCheck.Loaded = true; Folds("and is loaded", 4);
            LightmapBake.LightsForCheck.Charted = false; Folds("nothing can be baked", 4);
            LightmapBake.LightsForCheck.Charted = true; Folds("it can again", 4);
            LightmapBake.Revoke(); Folds("the world's edge", 4);
            LightmapBake.OnAreaLoaded(); Folds("the area is sent again", 4);
            LightmapBake.ContextLost(); Folds("the device is lost", 4);
        }

        private void LitSetWaits()
        {
            Lighting.Fadeout.V = 0;
            ModelDef f = Flame("orc_slow");
            f.Anims[0].TransTime = 0.5f; DbAnim.RestateClip(f.Anims[0]);
            SceneDb.SceneAnimOn[_world.Index] = true;
            _rig!.Animates = true;
            LightmapBake.LightsForCheck.Charted = true;
            DbId a = Lights(Torch(), new Vector3(10, 10, 2), Still), w = Lights(LampModel("orc_blends", LampNode(Warm, 6f)), new Vector3(20, 12, 2));
            ModelDef m = SceneDb.ObjModel[w.Index]!;
            m.Anims = [new AnimDef { Name = "on", Length = 1f, TransTime = 0.25f, Nodes = Moves([new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Times = [0f], Values = [0f, 1f, 0f] }]) },
                       new AnimDef { Name = "off", Length = 1f, TransTime = 0.25f, Nodes = Moves([new ControllerTrack { Type = Ctl.LightColor, Columns = 3, Times = [0f], Values = [1f, 0f, 0f] }]) }];
            DbScene.Join(_world, a); DbScene.Join(_world, w);
            _rig.Hoist = Outside();
            Tell($"{DbAnim.PlayAnimation(w, "on", 1f, RunFlags.Loop, 0f)}"); Fold("it plays");
            Tell($"{DbAnim.PlayAnimation(w, "off", 1f, RunFlags.Loop, 0f)}"); Fold("and blends into another");
            LightmapBake.LightsForCheck.Loaded = true;
            Folds("the area is loaded while it blends", 14);
            Leaves(w); Folds("it goes", 4);
        }

        /// <summary>One of the set goes and comes back until the area has no close left for it, and is met again by a frame that walks only
        /// what moves.</summary>
        private void LitSetLeft()
        {
            Lighting.Fadeout.V = 0;
            ModelDef t = Torch();
            DbId a = Lights(t, new Vector3(10, 10, 2), Still), b = Lights(t, new Vector3(20, 10, 2)), held = Lights(t, new Vector3(12, 14, 2), ObjFlag.Creature);
            _rig!.Hoist = Outside();
            LightmapBake.LightsForCheck.Charted = true; LightmapBake.LightsForCheck.Loaded = true; Folds("the area is loaded", 4);
            for (int k = 0; k < 10; k++)
            {
                Place(b, new Vector3(60, 10, 2)); Folds($"one goes, {k}", 3);
                Place(b, new Vector3(20, 10, 2)); if (k < 9) LightmapBake.OnTileChanged(); Folds($"and is back, {k}", 3);
                Place(held, new Vector3(13 + k, 14, 2)); Fold($"another walks, {k}");
            }
            Place(b, new Vector3(60, 10, 2)); Folds("it goes for good", 2);
            for (int k = 0; k < 3; k++) { Place(held, new Vector3(30 + k, 14, 2)); Fold($"another walks on, {k}"); }
            Place(b, new Vector3(20, 10, 2)); Folds("and is back in a frame of what moves", 3);
            Leaves(a); Folds("the other goes", 3);
        }

        private void LitSwitches()
        {
            (DbId[] stand, DbId flame, DbId held) = Baked();
            Posed(PartOf(flame), radius: 7f); Posed(PartOf(stand[1]), colour: new Vector3(2f, 1f, 0.5f)); Folds("a hearth and one too bright", 4);
            Lighting.Overbright.V = 1f; Folds("overbright", 4); Lighting.Overbright.V = 0.25f; Folds("a quarter of it", 4);
            Place(held, new Vector3(13, 14, 2)); Folds("one moves under it", 3);
            Lighting.Overbright.V = 0f; Folds("none", 4);
            _rig!.Hoist.RadiusMult = 1.5f; Folds("the game's own reach", 4); _rig.Hoist.RadiusMult = 1f; Folds("as before", 4);
            Lighting.Flicker.V = 0f; Folds("no flicker", 4); Lighting.Flicker.V = 1f; Folds("flicker", 4);
            Lighting.FlickerSpeed.V = 0.1f; Folds("slow", 3); Lighting.FlickerSpeed.V = 1f; Fold("as before");
            Lighting.Fadeout.V = 6; Leaves(held); Fold("one goes"); Lighting.Fadeout.V = 2; Folds("shorter", 3);
        }

        private void LitNotFinite()
        {
            Lighting.Fadeout.V = 2;
            _rig!.Cubes = 4;
            float[] odd = [float.NaN, float.PositiveInfinity, float.NegativeInfinity, float.MaxValue, float.Epsilon, -0f];
            ModelDef t = Torch();
            foreach (ObjFlag kind in (ObjFlag[])[ObjFlag.None, Still])
                foreach (float x in odd)
                {
                    string who = string.Create(CultureInfo.InvariantCulture, $"{(kind == Still ? "standing" : "free")} {(1f / x < 0f && x == 0f ? "minus nothing" : x.ToString(CultureInfo.InvariantCulture))}: ");
                    DbId a = Lights(t, new Vector3(10, 10, 2), kind), b = Lights(t, new Vector3(20, 10, 2), kind);
                    Fold(who + "two");
                    Place(a, new Vector3(x, 10, 2)); Folds(who + "place", 2); Place(a, new Vector3(10, 10, 2));
                    Posed(PartOf(a), colour: new Vector3(1f, x, 0.5f)); Folds(who + "colour", 2); Posed(PartOf(a), colour: Warm);
                    Posed(PartOf(a), radius: x); Folds(who + "reach", 2); Posed(PartOf(a), radius: 5f);
                    Posed(PartOf(a), mult: x); Folds(who + "strength", 2);
                    _rig.Hoist.RadiusMult = x; Folds(who + "the game's reach", 2); _rig.Hoist.RadiusMult = 1f;
                    Leaves(a); Leaves(b); Folds(who + "gone", 3);
                }
            DbId sun = Lights(Sun(), new Vector3(0, 300, 900));
            foreach (float x in odd)
            {
                string who = string.Create(CultureInfo.InvariantCulture, $"sun {(1f / x < 0f && x == 0f ? "minus nothing" : x.ToString(CultureInfo.InvariantCulture))}: ");
                _rig.Hoist = Outside(); Fold(who + "day");
                Place(sun, new Vector3(x, 300, 900)); Fold(who + "place"); Place(sun, new Vector3(0, 300, 900));
                _rig.Hoist.Ambient = new Vector3(x, 0.5f, 0.5f); _rig.Hoist.Diffuse = new Vector3(0.5f, x, 0.5f); _rig.Hoist.FogColour = new Vector3(x); Folds(who + "colours", 2);
            }
        }

        private void LitMany()
        {
            Lighting.Fadeout.V = 3;
            _rig!.Cubes = 200;
            ModelDef t = Torch(), both = LampModel("orc_three", LampNode(Warm, 8f), LampNode(Blue, 5f, def: static d => d.Shadow = false), LampNode(Blue, 5f, def: static d => d.AmbientOnly = true));
            var all = new List<DbId>();
            foreach (int upTo in (int[])[100, 256, 257, 700])
            {
                while (all.Count < upTo) { int k = all.Count; all.Add(Lights(k % 7 == 3 ? both : t, new Vector3(k % 40, k / 40, 2), k % 3 == 0 ? ObjFlag.None : Still)); }
                Folds($"{upTo}", 2);
            }
            for (int k = 0; k < 700; k += 9) Place(all[k], SceneDb.ObjPos[all[k].Index] + Vector3.UnitZ);
            Folds("a ninth of them move", 3);
            for (int k = 0; k < 80; k += 5) Leaves(all[k]);
            Folds("sixteen go", 4);
            foreach (DbId id in all) Leaves(id);
            Folds("all go", 2);
        }

        private void LitPanel()
        {
            Lighting.Fadeout.V = 3;
            ModelDef t = Torch();
            DbId w = Lights(t, new Vector3(10, 10, 2), Still), p = Lights(t, new Vector3(1, 1, 1), scene: _panel), q = Lights(LampModel("orc_paper", LampNode(Blue, 3f)), new Vector3(2, 1, 1), Still, _panel);
            _rig!.Hoist = Outside();
            Folds("the world", 3);
            _rig.Scene = _panel; Folds("the panel", 5);
            Place(p, new Vector3(1, 2, 1)); Folds("one moves in it", 2);
            _rig.Scene = _world; Folds("the world again", 5);
            for (int k = 0; k < 4; k++) { _rig.Scene = k % 2 == 0 ? _panel : _world; Fold($"by turns, {k}"); }
            _rig.Scene = _world; Folds("the world stays", 4);
            Goes(p, _world); Folds("one is taken over", 2);
            Leaves(w); Leaves(q); Folds("two go", 4);
            DbId lamp = TileBuild.PlaceStatic(_panel, t, new Vector3(3, 3, 1), Quaternion.Identity); Folds("a lamp in the panel", 3);
            Goes(lamp, _world); Folds("the lamp is taken over", 3);
            Goes(lamp, _panel); Folds("and given back", 3);
            TileBuild.ResetAll(); Folds("it goes", 2);
        }

        private void LitCubes()
        {
            Lighting.Fadeout.V = 3;
            ModelDef t = Torch();
            DbId[] all = [.. Enumerable.Range(0, 9).Select(k => Lights(t, new Vector3(k * 5, 10, 2), k % 2 == 0 ? Still : ObjFlag.None))];
            Folds("no cube", 2);
            _rig!.Cubes = 4; Folds("four", 2);
            Leaves(all[1]); Folds("one of them goes", 5);
            Place(all[3], new Vector3(1, 2, 3)); Folds("one moves", 2);
            _rig.CubesFresh = false; Folds("not baked this frame", 2); _rig.CubesFresh = true; Folds("baked", 2);
            _rig.Cubes = 1; Folds("one", 2); _rig.Cubes = 200; Folds("room for all", 2);
            foreach (DbId id in all) Leaves(id);
            Folds("all go", 4);
        }

        private void LitFocus()
        {
            DbId Follows(DbId whom) { SceneDb.CamFollow[_rig!.Camera.Index] = whom; return whom; }
            Folds("a camera of nobody", 2);
            _rig!.View.CamPos = new Vector3(30, 10, 15); Folds("which moves", 2);
            _rig.View.CamRot = Quaternion.CreateFromAxisAngle(Vector3.UnitX, 2.8f); Fold("and looks up");
            _rig.View.CamPos = new Vector3(float.NaN, 10, 15); Folds("from nowhere", 2);
            _rig.View.CamPos = new Vector3(30, 10, 15); _rig.View.CamRot = Quaternion.Identity; Fold("down");
            _rig.Camera = SceneDb.Cameras.Alloc(); Fold("one of the table");
            DbId who = Follows(Lights(Torch(), new Vector3(5, 6, 0), ObjFlag.Creature)); Folds("who follows somebody", 2);
            Place(who, new Vector3(6, 6, 0.5f)); Fold("who walks");
            Place(who, new Vector3(6, 6, 3f)); Folds("and climbs", 2);
            Place(who, new Vector3(6, float.PositiveInfinity, 3f)); Fold("and is lost"); Place(who, new Vector3(6, 6, 3f)); Fold("and found");
            Leaves(who); Folds("and goes", 2);
            DbId next = Lights(Torch(), new Vector3(50, 6, 0), ObjFlag.Creature); Fold("another in that row");
            Follows(next); Fold("and is followed");
            SceneDb.Cameras.Free(_rig.Camera); Folds("the camera goes", 2);
        }

        private void LitEmitters()
        {
            ModelDef puff = LampModel("orc_puff", PuffNode()), boom = LampModel("orc_boom", PuffNode("Explosion", 0f)), both = LampModel("orc_fire", PuffNode(rate: 20f), LampNode(Warm, 6f), new NodeDef { Kind = NodeKind.Emitter, ContentFlags = 0x5 });
            DbId a = Lights(puff, new Vector3(1, 1, 1)), b = Lights(boom, new Vector3(2, 1, 1)), c = Lights(both, new Vector3(3, 1, 1), Still);
            Folds("three", 2);
            void Drive(DbId id, int type, float x, float w) => DbAnim.ChannelSink!(PartOf(id), type, new Vector4(x, 0.5f, 0.25f, 0f), w);
            Drive(a, Ctl.EmBirthRate, 9f, 1f); Fold("a rate"); Drive(a, Ctl.EmBirthRate, 1f, 0.5f); Fold("half of another");
            Drive(b, Ctl.EmBirthRate, 7f, 0.25f); Drive(b, Ctl.EmVelocity, 4f, 0.25f); Fold("a burst is not blended");
            Drive(c, Ctl.EmColorStart, 1f, 0.5f); Drive(c, Ctl.LightColor, 1f, 1f); Fold("a colour, and one of no emitter");
            Shown(a, false); Fold("hidden"); Shown(a, true); Place(a, new Vector3(5, 5, 5)); Fold("shown and moved");
            Leaves(a); Fold("the first goes");
            DbId d = Lights(puff, new Vector3(6, 6, 6)); Fold("its row goes to another");
            Drive(d, Ctl.EmVelocity, 8f, 1f); Fold("which has none of it"); Leaves(b); Dropped(c); Folds("two go", 2);
            DbId[] many = [.. Enumerable.Range(0, 300).Select(k => Lights(puff, new Vector3(k, 0, 0)))];
            foreach (DbId id in many) Drive(id, Ctl.EmBirthRate, id.Index, 1f);
            Folds("three hundred", 2);
            foreach (DbId id in many.Where(static (_, k) => k % 2 == 0)) Leaves(id);
            Fold("every other goes");
            DbId last = Lights(boom, new Vector3(7, 7, 7)); Fold("another kind comes last"); Leaves(many[1]); Fold("and takes the place of one"); Leaves(last); Fold("and goes");
        }

        private void LitAreaEnds()
        {
            (DbId[] _, DbId flame, DbId held) = Baked();
            Lighting.Fadeout.V = 5;
            Posed(PartOf(flame), radius: 7f); Leaves(held); Folds("a fade begins", 2);
            foreach (DbId id in Everything()) Leaves(id);
            SceneInputs.Revoke(); LightmapBake.LightsForCheck.Loaded = false; LightmapBake.Revoke();
            _rig!.Hoist = new FrameHoist { RadiusMult = 1f }; Folds("the area ends", 2);
            DbId[] next = [.. Enumerable.Range(0, 5).Select(k => Lights(Torch(), new Vector3(k * 3, 1, 1), Still))];
            _rig.Hoist = Outside(8, night: true); LightmapBake.LightsForCheck.Loaded = true; Folds("another begins", 4);
            foreach (DbId id in next) Leaves(id);
            DbInputs.Reset(); Folds("the session ends", 4);
            Lights(Torch(), new Vector3(1, 1, 1), Still); Folds("and another begins", 2);
        }

        /// <summary>Nothing tells a lamp of who takes what it stands on.</summary>
        private void LitCart()
        {
            Lighting.Fadeout.V = 0;
            ModelDef none = LampModel("orc_cart", new NodeDef { Kind = NodeKind.Dummy });
            DbId man = Lights(none, new Vector3(11, 10, 0), ObjFlag.Creature), cart = Lights(none, new Vector3(10, 10, 0), Still), lamp = Lights(Torch(), new Vector3(10, 10, 2), Still);
            void By(DbId what, DbId whom) { Holds(what, whom); SceneDb.Touch(what, Dirty.Tree | Dirty.Xform); }
            By(lamp, cart); Folds("a lamp on a cart", 3);
            foreach (string time in (string[])["", " again"])
            {
                By(cart, man); Folds("a man takes the cart" + time, 3);
                By(cart, default); Folds("and lets go" + time, 3);
            }
            By(cart, man); Folds("he has it", 2); Leaves(cart); Folds("the cart is gone", 2);
        }

        /// <summary>A tile's lamp whose model says that nothing drives it: it is taken as it stands, and only the light table says that it was
        /// coloured, by day and by night.</summary>
        private void LitDusk()
        {
            Lighting.Fadeout.V = 0;
            TileBuild.InitGrid(_world, 4, 4, 0, 10f);
            TileBuild.SetTileset(5f);
            NodeDef lamp = TileBuildCheck.Light("orc_streetml1", 1, new Vector3(1, 1, 3));
            lamp.Light!.Dynamic = false;
            ModelDef street = TileBuildCheck.MakeModel("orc_street", lamp);
            _on.Loose.Add(street);
            Vector3 one = TileBuild.CellPos(1, 1, 0);
            TileBuild.Place(_world, street, one, 0, 0); Folds("a street", 3);
            foreach (string day in (string[])["first", "second", "third"])
            {
                TileBuild.SetTileLights(_world, one, new Vector3(1f, 0.5f, 0.25f), Blue); Folds($"the {day} night", 3);
                TileBuild.SetTileLights(_world, one, Vector3.One, Vector3.One); Folds($"the {day} day", 3);
            }
            TileBuild.ResetAll(); Folds("all go", 2);
        }

        /// <summary>A placeable that is destroyed and made anew elsewhere has the rows it had, and is another light: the bake lets go of the first
        /// however often that is.</summary>
        private void LitCampfire()
        {
            Lighting.Fadeout.V = 0;
            ModelDef t = Torch();
            DbId wall = Lights(t, new Vector3(50, 40, 2), Still), fire = Lights(t, new Vector3(10, 10, 2), Still);
            _rig!.Hoist = Outside();
            LightmapBake.LightsForCheck.Charted = true; LightmapBake.LightsForCheck.Loaded = true; Folds("the area is loaded", 4);
            for (int k = 1; k <= 12; k++)
            {
                Leaves(fire); Folds($"it is taken, {k}", 2);
                fire = Lights(t, new Vector3(10 + 8 * (k % 3), 10, 2), Still); Folds($"and made again, {k}", 2);
                LightmapBake.OnTileChanged(); Folds($"and baked, {k}", 2);
            }
            int row = fire.Index;
            Leaves(fire); fire = Lights(t, SceneDb.ObjPos[row], Still); Folds("made anew where it is", 3);
            Leaves(wall); Folds("the lamp on the wall goes", 3);
        }

        private void LitOverbright()
        {
            Lights(LampModel("orc_bright", LampNode(new Vector3(2f, 1f, 0.5f), 8f)), new Vector3(10, 10, 2), Still); Folds("one that stands", 3);
            foreach (float v in (float[])[1f, 0.25f, 0f]) { Lighting.Overbright.V = v; Folds(string.Create(CultureInfo.InvariantCulture, $"overbright {v}"), 2); }
        }

        private void LitFirstColour()
        {
            Lights(Sun(), new Vector3(0, 300, 900), Still); _rig!.Hoist = Outside(); Folds("a day", 3);
            foreach (bool ambient in (bool[])[true, false])
            {
                string what = ambient ? "ambient" : "diffuse";
                DbLights.SunColour(ambient, Vector3.Zero); Folds($"a script puts out the {what}", 2);
                DbLights.SunColour(ambient, Blue); Folds($"and colours it, {what}", 2);
            }
        }

        private void LitFadesNoMore()
        {
            Lighting.Fadeout.V = 6;
            ModelDef t = Torch();
            DbId[] all = [.. Enumerable.Range(0, 3).Select(k => Lights(t, new Vector3(10 + 5 * k, 10, 2), Still))];
            Folds("three", 2);
            Leaves(all[0]); Folds("one fades", 2);
            SceneInputs.Revoke(); Folds("the world ends", 2);
            Leaves(all[1]); Folds("another fades", 8);
        }

        private void LitFlameOut()
        {
            Lighting.Fadeout.V = 3;
            DbId f = Lights(Flame("orc_hearth"), new Vector3(10, 10, 2), Still); Posed(PartOf(f), radius: 7f);
            Folds("it burns", 9);
            Leaves(f); Folds("it goes out", 4);
        }

        /// <summary>The model of a tile that stands is loaded anew: its lamps are the new model's, and none of the old one's is left.</summary>
        private void LitSwapped()
        {
            Lighting.Fadeout.V = 0;
            TileBuild.InitGrid(_world, 4, 4, 0, 10f);
            TileBuild.SetTileset(5f);
            ModelDef[] rooms = [.. Enumerable.Range(0, 3).Select(static k => TileBuildCheck.MakeModel($"orc_room{k}",
                [.. Enumerable.Range(1, k + 1).Select(n => TileBuildCheck.Light(n <= 2 ? $"orc_room{k}ml{n}" : $"window{n}", n, new Vector3(n, 1, 3)))]))];
            _on.Loose.AddRange(rooms);
            Vector3 one = TileBuild.CellPos(1, 1, 0);
            TileBuild.Place(_world, rooms[2], one, 0, 0); TileBuild.Place(_world, rooms[2], TileBuild.CellPos(2, 1, 0), 0, 0);
            TileBuild.SetTileLights(_world, one, new Vector3(1f, 0.5f, 0.25f), Blue); Folds("two rooms of three lamps", 3);
            foreach ((int was, int now) in ((int, int)[])[(2, 0), (0, 1), (1, 2), (2, 1)])
            {
                Tell($"{TileBuild.HotReloadModel(rooms[was], rooms[now])} tiles");
                Folds($"{was + 1} lamps, and now {now + 1}", 3);
            }
            foreach ((int first, int then) in ((int, int)[])[(0, 1), (2, 0), (0, 2), (1, 1)])
            {
                TileBuild.Place(_world, rooms[first], one, 0, 0); TileBuild.Place(_world, rooms[then], one, 1, 0);
                Folds($"{first + 1} lamps and at once {then + 1}", 3);
                TileBuild.Place(_world, rooms[first], one, 0, 0); Folds($"{first + 1} lamps in the place of {then + 1}", 3);
                TileBuild.HotReloadModel(rooms[first], rooms[then]); TileBuild.HotReloadModel(rooms[then], rooms[first]); Folds($"{first + 1} lamps, {then + 1} and {first + 1} again", 3);
                TileBuild.DeleteTile(_world, one); TileBuild.Place(_world, rooms[then], one, 0, 0); Folds($"{then + 1} lamps where {first + 1} were", 3);
                TileBuild.DeleteTile(_world, one); Folds($"gone, {first + 1} and {then + 1}", 2);
            }
            TileBuild.ResetAll(); Folds("all go", 2);
        }

        /// <summary>As many lamps have a cube as before, and others, while the lamps are the last frame's.</summary>
        private void LitCubesPassed()
        {
            ModelDef t = Torch();
            for (int k = 0; k < 5; k++) Lights(t, new Vector3(k * 5, 10, 2), k % 2 == 0 ? Still : ObjFlag.None);
            _rig!.Cubes = 2; Folds("two", 3);
            foreach (int k in (int[])[4, 2, 0])
            {
                (CasterPass.CubeLightId[0], CasterPass.CubeLightId[1]) = (FrameInputs.LocalLightId[k], FrameInputs.LocalLightId[(k + 1) % 5]);
                Folds($"those from {k} on", 2);
            }
            CasterPass.CubeLightId.AsSpan()[..2].Reverse(); Folds("the other way about", 2);
        }

        private void LitQuiet()
        {
            Baked();
            Stays("two hundred frames", 200); Stays("and two hundred more", 200);
            _rig!.Hoist.Night = true; Folds("night", 2);
        }

        private void LitLong()
        {
            var rng = new Random(71);
            TileBuild.InitGrid(_world, 6, 6, 0, 10f); TileBuild.SetTileset(5f);
            ModelDef tile = TileBuildCheck.TileModel();
            _on.Loose.Add(tile);
            foreach (string pic in (string[])["tcn01_floor01", "tcn01_wall01"]) Picture(pic);
            ModelDef[] kinds = [Torch(), Flame("orc_f"), LampModel("orc_m", LampNode(Blue, 4f), LampNode(Warm, 6f, def: static d => d.AmbientOnly = true)), Sun(), LampModel("orc_e", PuffNode()), LampModel("orc_dk", LampNode(new Vector3(-1f), 6f, 3f))];
            ObjFlag[] flags = [ObjFlag.None, Still, ObjFlag.Creature, Still];
            var all = new List<DbId>();
            _rig!.Hoist = Outside(); _rig.Cubes = 8; Lighting.Fadeout.V = 6;
            LightmapBake.LightsForCheck.Charted = true; LightmapBake.LightsForCheck.Loaded = true;
            for (int part = 0; part < 24; part++)
                AsOne($"part {part}", () =>
                {
                    for (int f = 0; f < 40; f++)
                    {
                        for (int n = rng.Next(4); n > 0; n--) Happens();
                        Fold($"{f}");
                    }
                });

            void Happens()
            {
                all.RemoveAll(static id => !SceneDb.Objects.Valid(id));
                DbId id = all.Count > 0 ? all[rng.Next(all.Count)] : default;
                var at = new Vector3(rng.Next(60), rng.Next(60), rng.Next(3));
                int what = rng.Next(20);
                if (all.Count < 6 || what < 3 && all.Count < 60) { all.Add(Lights(kinds[rng.Next(kinds.Length)], at, flags[rng.Next(flags.Length)], rng.Next(8) == 0 ? _panel : _world)); return; }
                bool lit = SceneDb.PartKindOf[PartOf(id)] == PartKind.Light;
                switch (what)
                {
                    case < 5: Leaves(id); break;
                    case 5: Dropped(id); break;
                    case < 10: Place(id, at); break;
                    case 10: if (lit) Posed(PartOf(id), colour: new Vector3(rng.Next(-1, 4), rng.Next(3), 1f) / 2f); break;
                    case 11: if (lit) Posed(PartOf(id), radius: rng.Next(10)); break;
                    case 12: Shown(id, rng.Next(2) == 0); break;
                    case 13: Holds(id, rng.Next(3) == 0 ? default : all[rng.Next(all.Count)]); break;
                    case 14: Goes(id, rng.Next(3) == 0 ? _panel : _world); break;
                    case 15: SceneDb.ObjFlags[id.Index] ^= rng.Next(2) == 0 ? ObjFlag.Static : ObjFlag.Creature; SceneDb.Touch(id, Dirty.Visible); break;
                    case 16: if (rng.Next(3) == 0) _rig!.Hoist = Outside(rng.Next(7, 9), rng.Next(2) == 0); else SceneDb.BlindLights = rng.Next(3) == 0 ? id : default; break;
                    case 17: TileBuild.Place(_world, tile, TileBuild.CellPos(rng.Next(6), rng.Next(6), 0), rng.Next(4), 0); break;
                    case 18: TileBuild.DeleteTile(_world, TileBuild.CellPos(rng.Next(6), rng.Next(6), 0)); LightmapBake.OnTileChanged(); break;
                    default: TileBuild.SetTileLights(_world, TileBuild.CellPos(rng.Next(6), rng.Next(6), 0), new Vector3(rng.Next(3) / 2f), Blue); break;
                }
            }
        }
    }
}
