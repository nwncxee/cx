using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Physics;
using CX.Framework;

namespace CX.Alloy.Db
{
    public static unsafe partial class DbAnim
    {
        /// <summary>What a frame of <see cref="ClothOracle"/> says of the cloaks that may swing by their own weight.</summary>
        internal static class CloaksSaid
        {
            internal static void Pins(UniformPins p) => p.Hold(_steps.Head->CloaksSwung, static v => _steps.Head->CloaksSwung = v, 0);

            /// <summary>How many swung in the frame, and of each that has its bones known where its middle hem is, and digests of how they are turned and where
            /// they are.</summary>
            internal static string Row(StringBuilder? into, string key)
            {
                int swung = _steps.Head->CloaksSwung;
                _steps.Head->CloaksSwung = 0;
                var said = new List<string>();
                for (int i = 1; i < SceneDb.Objects.High; i++)
                {
                    if (!SceneDb.Objects.LiveAt(i) || _stepRows[i].Cloak < 2) continue;
                    int[] parts = [.. Enumerable.Range(SceneDb.ObjPartFirst[i], SceneDb.ObjPartCount[i])];
                    Matrix4x4 hem = SceneDb.PartWorld[parts.First(static p => PartTree.NameOf(p) == "cm4_g")];
                    said.Add($"o{i} hem {ForCheck.V(new Vector3(hem.M41, hem.M42, hem.M43))} turned {ForCheck.Bits<Quaternion, float>([.. parts.Select(static p => SceneDb.PartRot[p])], default)} "
                           + $"at {ForCheck.Bits<Matrix4x4, float>([.. parts.Select(static p => SceneDb.PartWorld[p])], default)}");
                }
                return $"{swung.ToString(CultureInfo.InvariantCulture)} swung; " + ForCheck.List([.. said], into == null ? null : line => into.Append(key).Append('\t').Append(line).Append('\n'), " | ");
            }

            /// <summary>What the log line says of them after <paramref name="frames"/> frames in which <paramref name="swung"/> swung; nothing where it says nothing.</summary>
            internal static string Line(int swung, int frames)
            {
                // (it counts all cloth anew, which a frame after this would say)
                long[] was = ClothSaid.Counted();
                _steps.Head->CloaksSwung = swung;
                string line = string.Join('|', DanglyPeriod(frames).Split('|').Where(static s => s.Contains("cloak", StringComparison.Ordinal)));
                ClothSaid.Counts(was);
                return line;
            }

            internal static int Left => _steps.Head->CloaksSwung;
        }
    }
}

namespace CX.Alloy
{
    internal sealed unsafe partial class ClothScript
    {
        /// <summary>A scene with cloaks in it says what they do.</summary>
        private bool _cloaks;

        private static readonly Vector3 Collar = new(0f, -0.0625f, 1.625f);
        /// <summary>The bones of a cloak from its collar on, each from the one above it: the left chain, the middle, the right.</summary>
        private static readonly Vector3[][] Chains =
        [
            [new(-0.25f, 0f, 0f), new(-0.03125f, -0.09375f, -0.4375f), new(-0.015625f, 0f, -0.3125f), new(-0.03125f, -0.015625f, -0.4375f)],
            [new(0f, -0.09375f, -0.0625f), new(0f, 0f, -0.40625f), new(0f, -0.03125f, -0.3125f), new(0f, -0.03125f, -0.4375f)],
            [new(0.25f, 0f, 0f), new(0.03125f, -0.09375f, -0.4375f), new(0.015625f, 0f, -0.3125f), new(0.03125f, -0.015625f, -0.4375f)],
        ];
        private static readonly string[] Strips = ["cl", "cm", "cr"];

        /// <summary>Somebody with all the limbs a cloak keeps out of, and hair that swings or none.</summary>
        private static ModelDef Clad(string name = "cfo_clad", bool hair = true)
        {
            NodeDef At(string name, int parent, float x, float y, float z) => Node(name, parent, x, y, z);
            var all = new List<NodeDef> { Node(name, -1), At("rootdummy", 0, 0f, 0f, 1f), Block("torso_g", 1, new Vector3(0f, 0.03125f, 0.25f), new Vector3(0.375f, 0.25f, 0.5f)), At("neck_g", 2, 0f, 0f, 0.25f),
                Block("head_g", 3, new Vector3(0f, 0f, 0.125f), new Vector3(0.25f, 0.25f, 0.25f)), At("pelvis_g", 1, 0f, 0.03125f, 0f) };
            foreach ((string side, float x) in (ReadOnlySpan<(string, float)>)[("l", -1f), ("r", 1f)])
            {
                all.Add(At($"{side}bicep_g", 2, 0.1875f * x, 0f, 0.1875f)); all.Add(At($"{side}forearm_g", all.Count - 1, 0f, 0f, -0.3125f)); all.Add(At($"{side}hand_g", all.Count - 1, 0f, 0f, -0.25f));
                all.Add(At($"{side}thigh_g", 5, 0.09375f * x, 0f, -0.0625f)); all.Add(At($"{side}shin_g", all.Count - 1, 0f, 0f, -0.4375f)); all.Add(At($"{side}foot_g", all.Count - 1, 0f, 0f, -0.4375f));
            }
            if (hair) all.Add(Hung("hair", 4, new Vector3(0f, -0.15625f, 0.125f), Woven(2, 4, 0.1875f, 0.75f), Cloth5, give: 0.3f));
            ModelDef m = Built(name, Creature, [.. all]);
            ControllerTrack Kicks(float a) => Keys(Ctl.Orientation, 4, [0f, 0.25f, 0.75f, 1f], 0f, 0f, 0f, 1f, a * 0.28f, 0f, 0f, 0.96f, a * -0.28f, 0f, 0f, 0.96f, 0f, 0f, 0f, 1f);
            m.Anims =
            [
                Anim("walk", 1f, name, [new AnimEvent { Time = 0.5f, Name = "snd_footstep" }], (name, null, []), ("pelvis_g", name, []), ("lthigh_g", "pelvis_g", [Kicks(1f)]), ("rthigh_g", "pelvis_g", [Kicks(-1f)])),
                Anim("sits", 1f, name, [], (name, null, []), ("rootdummy", name, [Keys(Ctl.Position, 3, [0f, 0.5f, 1f], 0f, 0f, 1f, 0f, 0f, 0.375f, 0f, 0f, 0.375f)])),
            ];
            return m;
        }

        /// <summary>A cloak of three chains, of <paramref name="bones"/> bones in all, whose sheet hangs on them. Its own walk sways it.</summary>
        private static ModelDef Mantle(string name, int bones = 12, bool fringed = false)
        {
            var all = new List<NodeDef> { Node(name, -1), Node("cloak_g", 0, Collar.X, Collar.Y, Collar.Z) };
            var names = new List<string>();
            for (int c = 0; c < 3; c++)
                for (int b = 0; b < 4 && names.Count < bones; b++)
                {
                    Vector3 at = Chains[c][b];
                    names.Add($"{Strips[c]}{b + 1}_g");
                    all.Add(Node(names[^1], b == 0 ? 1 : all.Count - 1, at.X, at.Y, at.Z));
                }
            MeshDef sheet = Woven(2, 4, 0.5f, 1.375f);
            int n = sheet.Positions.Length;
            ushort[] on = [.. Enumerable.Range(0, n).Select(v => (ushort)Math.Min(Math.Min(v / 3, 3) + 4 * (v % 3), names.Count - 1))];
            NodeDef skin = Node("sheet", 0, Collar.X, Collar.Y, Collar.Z, kind: NodeKind.Skin);
            skin.Mesh = sheet;
            skin.Skin = new SkinDef { BoneNames = [.. names], BoneNodes = Enumerable.Repeat(-1, names.Count).ToArray(), Weights = Enumerable.Repeat(Vector4.UnitX, n).ToArray(), Bones = on.Select(static b => (uint)b).ToArray(), BoneIndices = on.SelectMany(static b => (ushort[])[b, 0, 0, 0]).ToArray(), Influences = Enumerable.Repeat(1, n).ToArray() };
            all.Add(skin);
            if (fringed) all.Add(Hung("fringe", 1, new Vector3(0f, -0.15625f, 0f), Woven(4, 4, 0.5f, 0.5f), Cloth5, give: 0.2f));
            ModelDef m = Built(name, Creature, [.. all]);
            ControllerTrack sways = Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, -0.28f, 0f, 0f, 0.96f, 0f, 0f, 0f, 1f);
            m.Anims = [Anim("walk", 1f, name, [], (name, null, []), ("cloak_g", name, []), ("cl1_g", "cloak_g", [sways]), ("cm1_g", "cloak_g", [sways]), ("cm2_g", "cm1_g", [sways])), Anim("sits", 1f, name, [], (name, null, []), ("cloak_g", name, [Keys(Ctl.Position, 3, [0f, 0.5f, 1f], 0f, -0.0625f, 1.625f, 0f, -0.0625f, 1f, 0f, -0.0625f, 1f)]))];
            return m;
        }

        private static void Mantles(Action<ModelDef> add) { add(Clad()); add(Clad("cfo_bald", hair: false)); add(Mantle("cfo_mantle")); add(Mantle("cfo_fringed", fringed: true)); add(Mantle("cfo_stub", bones: 7)); }

        /// <summary>Somebody at <paramref name="at"/> in that cloak, who plays what he plays.</summary>
        private (DbId Man, DbId Cloak) Dressed(string cloak, Vector3 at = default, string who = "cfo_clad") { DbId man = One(who, at); return (man, Grows(man, cloak, who)); }
        private static void Both((DbId Man, DbId Cloak) of, string? anim) { foreach (DbId id in (DbId[])[of.Man, of.Cloak]) if (anim == null) Stops(id); else Walks(id, anim); }

        private void Swinging(bool on, Action play) { _cloaks = true; Dangly.Cloak.SetTransient(on); try { play(); } finally { _cloaks = false; } }

        /// <summary>Cloaks with the setting off or on: who wears one, what wind he stands in, and by which look at the clock it blows. A looked-at clock goes
        /// on by itself here, so a look more or less, or one at another moment, is another wind for the cloak or for the cloth beside it.</summary>
        private void Mantled()
        {
            DbAnim.ClothSaid.LookTakes(50_000);
            (DbId Man, DbId Cloak) one = Dressed("cfo_mantle"); Frames("stands", 8); Runs("stands on", 40);
            foreach (float w in (float[])[0f, 1f, 3f]) { AlloyWind.BlowsForCheck(new Vector3(w, -w, 0f)); Frames($"wind {F(w)}", 3); Runs($"wind {F(w)} on", 24); }
            Both(one, "walk"); Frames("walks on the spot", 6); Goes(one.Man, "walks", 24, new Vector3(0f, 0.0625f, 0f)); Both(one, null); Frames("stops", 4);
            (DbId Man, DbId Cloak) two = Dressed("cfo_fringed", new Vector3(2f, 0f, 0f)); Frames("another, with a fringe", 6); Both(two, "walk"); Goes(two.Man, "she runs", 12, new Vector3(0f, 0.1875f, 0f));
            DbId banner = Make("cfo_banner", new Vector3(-2f, 2f, 0f)), mouth = Being("cfo_mouth", new Vector3(3f, 2f, 0f)); Plays(mouth, "talk"); Frames("a banner and a mouth", 8);
            (DbId Man, DbId Cloak) three = Dressed("cfo_mantle", new Vector3(-3f, 0f, 0f)), stub = Dressed("cfo_stub", new Vector3(4f, 0f, 0f)); Both(three, "walk"); Frames("a third behind them, and one with half a cloak", 8); Ends(banner); Ends(mouth); Frames("without those", 4);
            void Turned<T>(Knob<T> k, string name, params T[] to) { T was = k.V; foreach (T v in to) { k.SetTransient(v); Frames($"{name} {string.Create(CultureInfo.InvariantCulture, $"{v}")}", 3); } k.SetTransient(was); Frames($"{name} as it was", 3); }
            Turned(Dangly.WindGain, "wind gain", 0f, 3f); Turned(Dangly.Enabled, "swaying", false); Turned(Dangly.Cloak, "cloak", !Dangly.Cloak.V); AlloyWind.BlowsForCheck(default); Turned(Dangly.Breeze, "breeze", 0f, 2f);
            ViewKnobs.Wind.SetTransient(false); Frames("the wind is the engine's", 3); ViewKnobs.Wind.SetTransient(true); FrameInputs.Interior = true; Frames("indoors", 4); FrameInputs.Interior = false; AlloyWind.BlowsForCheck(new Vector3(1f, 0f, 0f)); Frames("outdoors", 3);
            for (int k = 0; k < 4; k++) { DbAnim.AnimateObject(one.Man, 1f / 32f); DbAnim.AnimateObject(one.Cloak, 1f / 32f); Frame($"stepped by himself {k}"); }
            _panels = true; Make("cfo_banner", default, _panel); Frames("with a panel open", 6); _panels = false;
            Both(one, "sits"); Frames("sits down", 20); Both(one, null); Frames("gets up", 4);
            At(0.25f, "long frames", 3); At(0f, "no time", 2); At(1f / 144f, "short frames", 6);
            Goes(one.Man, new Vector3(6f, 6f, 0f)); Frames("is elsewhere", 4); Eye(new Vector3(0f, -66f, 6f), Vector3.UnitY, 400f); Frames("far off", 6); Near(); Frames("near again", 6);
            DbAnim.DanglyBonesContextLost(); Frames("the device is lost", 2); Leaves(three.Cloak); Frames("one is taken off", 3); Ends(two.Man); Frames("she is gone", 3);
            DbAnim.ClothSaid.LookTakes(0); Runs("looks take no time", 20);
        }

        /// <summary>A cloak with no other cloth beside it, so that nobody but it looks at the clock: between two walks, when something is played, and behind a
        /// mouth that changes its form in the walk before the cloak goes on.</summary>
        private void Alone()
        {
            DbAnim.ClothSaid.LookTakes(50_000); AlloyWind.BlowsForCheck(new Vector3(1f, 0f, 0f));
            (DbId Man, DbId Cloak) one = Dressed("cfo_mantle", who: "cfo_bald"); Frames("alone", 8);
            for (int k = 0; k < 6; k++) { Both(one, k % 2 == 0 ? "walk" : "sits"); AlloyWind.BlowsForCheck(new Vector3(k % 2 * 3f, 2f - k, 0f)); Frames($"he does another thing, and the wind turns {k}", 2); }
            Both(one, null); DbId mouth = Being("cfo_mouth", new Vector3(3f, 2f, 0f)); Plays(mouth, "talk"); Frames("somebody talks", 4);
            for (int k = 0; k < 6; k++) { AlloyWind.BlowsForCheck(new Vector3(k % 2 * 3f, k - 2f, 0f)); Frames($"the wind turns while she talks {k}", 2); }
            DbAnim.ClothSaid.LookTakes(0); Runs("looks take no time", 20);
        }

        /// <summary>The log line counts those that swung by the frame, once.</summary>
        private void Counted()
        {
            _check.Expect(DbAnim.CloaksSaid.Line(3, 2) == " 1.5 cloak(s)/frame swing" && DbAnim.CloaksSaid.Left == 0, "the log line says how many cloaks swung a frame, and counts anew");
            _check.Expect(DbAnim.CloaksSaid.Line(0, 2).Length == 0 && DbAnim.CloaksSaid.Line(4, 0) == " 0.0 cloak(s)/frame swing", "it says nothing where none did");
        }
    }
}
