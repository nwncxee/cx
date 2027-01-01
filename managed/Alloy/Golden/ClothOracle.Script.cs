using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Physics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The script behind <see cref="ClothOracle"/>: the scenes of <see cref="TransformScript"/>'s kind, over bodies with cloaks, hair and
/// tails, banners and plants, and meshes that change their form, by a wall clock and a wind of the script's own.</summary>
internal sealed unsafe partial class ClothScript : TransformScript
{
    private DbAnim.ClothSaid _cloth = null!;

    private ClothScript(Checker check, ExtenderLog log, StringBuilder? said) : base(check, log, said) { }

    internal static List<string> Runs(Checker check, ExtenderLog log, StringBuilder? said) { AlloyRenderer.ClothBegins(); return Played(new ClothScript(check, log, said)); }

    private protected override bool Audited => false;   // (what is composed has a table of its own)

    /// <summary>When the script's wall clock starts: a quarter of an hour, in ten-millionths of a second.</summary>
    private const long Begun = 9_000_000_000;

    private protected override void Pins()
    {
        base.Pins();
        void Hold<T>(Knob<T> k, T v) => _pins.Hold(k.V, k.SetTransient, v);
        _pins.Hold(LightmapBake.Hold, static v => LightmapBake.Hold = v, false);
        Hold(Dangly.Motion, Dangly.MotionAuto); Hold(Dangly.Sway, true); Hold(Dangly.Swing, true); Hold(Dangly.Jiggle, true); Hold(Dangly.Collide, true);
        Hold(Dangly.WindGain, 1f); Hold(Dangly.Tilt, 1f); Hold(Dangly.Breeze, 0.5f); Hold(Dangly.Cage, 1.5f); Hold(Dangly.Strand, 1f); Hold(Dangly.Still, 0.01f); Hold(Dangly.Cloak, false);
        AlloyRenderer.ClothPins(_pins);
        DbAnim.CloaksSaid.Pins(_pins);
        AlloyWind.ClothPins(_pins, new Vector3(0.75f, 0.75f, 0f));
        WorldImpulses.PinsForCheck(_pins);
        Hold(WorldImpulses.Strength, 1f); Hold(WorldImpulses.Cloth, 1f);
        _cloth = new DbAnim.ClothSaid(Begun);
        _pins.Hold<DbAnim.ClothSaid?>(_cloth, static v => v?.Dispose(), null);
    }

    /// <summary>The frame before is sent, and the clocks go on: the renderer's count, the wind's, the wall's, and that of what bursts.</summary>
    private protected override void Begins()
    {
        MeshArena.Pump();
        AlloyRenderer.ClothFrame();
        AlloyWind.Tick(IntPtr.Zero, _dt);
        DbAnim.ClothSaid.Passes(float.IsFinite(_dt) && _dt > 0f ? (long)Math.Round(_dt * 1e7) : 0);
        WorldImpulses.Step(_dt);
    }

    private protected override void Row(string name)
    {
        string key = $"{_chapter}: {name}";
        PoseTable.Pose(PoseTable.Turn.Over);   // (as the frame that is drawn of it does)
        foreach ((string kind, string what) in _cloth.Rows(_said, key)) Tell(kind, key, what);
        if (_cloaks) Tell("cloaks", key, DbAnim.CloaksSaid.Row(_said, key));
        Tell("air", key, $"{AlloyWind.GustsForCheck()}; {WorldImpulses.WakesForCheck()}; {WorldImpulses.ActiveWaveCount} bursts");
        Tell("answers", key, _answers.Count == 0 ? "-" : string.Join(", ", _answers));
        Tell("said", key, _heard.Count == 0 ? "-" : string.Join(" | ", _heard.Select(static h => h.Replace('\n', ' ').Replace('\t', ' '))));
        _check.Expect(DbAnim.StepsAuditedNow().Length == 0, $"{key}: who plays is stepped, not{DbAnim.StepsAudited()}");
        _answers.Clear(); _heard.Clear();
    }

    // ---- words ----

    /// <summary>A scene that is looked at from so near that what hangs in it looks for walls.</summary>
    private void Scene(string name, Action play) => Chapter(name, () => { Near(); play(); });
    private static void Near() => Eye(new Vector3(0f, -6f, 3f), Vector3.UnitY);

    private DbId One(string model, Vector3 at = default, Quaternion? q = null)
    {
        DbId id = Being(model, at, q);
        SceneDb.ObjFlags[id.Index] |= ObjFlag.Creature;   // (as the game says once it knows what it is)
        return id;
    }

    private static int Named(DbId id, string node)
        => Enumerable.Range(SceneDb.ObjPartFirst[id.Index], SceneDb.ObjPartCount[id.Index]).First(p => PartTree.NameOf(p).Equals(node, StringComparison.Ordinal));

    /// <summary>Turns, moves or sizes a bone by hand, as the services that correct a pose do.</summary>
    private static void Bends(DbId id, string bone, Quaternion q) { SceneDb.PartRot[Named(id, bone)] = q; DbAnim.PoseWritten(id); }
    private static void Puts(DbId id, string bone, Vector3 at) { SceneDb.PartPos[Named(id, bone)] = at; DbAnim.PoseWritten(id); }
    private static void Sizes(DbId id, string bone, float by) { SceneDb.PartScale[Named(id, bone)] = by; DbAnim.PoseWritten(id); }

    /// <summary>Is another model from here on, as a change of dress or of the body makes it.</summary>
    private static void Becomes(DbId id, string to)
    {
        ModelDef m = ModelCache.Acquire(to)!;
        SceneDb.ObjModel[id.Index] = m;
        PartTree.Build(id, m); SceneDb.Touch(id, Dirty.Tree | Dirty.Xform); DbAnim.TreeChanged(id); DbAnim.ComposeFor(id);
    }

    /// <summary>Walks or runs <paramref name="n"/> frames by <paramref name="by"/> each.</summary>
    private void Goes(DbId id, string name, int n, Vector3 by)
    {
        for (int k = 1; k <= n; k++) { Goes(id, SceneDb.ObjPos[id.Index] + by); Frame($"{name}, frame {k}"); }
    }

    /// <summary>A frame in which what was changed is filed, and ten seconds on, when everybody looks for walls anew.</summary>
    private void Later(string name, int n) { Frame($"{name}, not yet"); DbAnim.ClothSaid.Passes(100_000_000); Frames(name, n); }

    /// <summary>A frame of a thousandth, a hundredth and so on, and the script's own after it.</summary>
    private void At(float dt, string name, int n) { float was = _dt; _dt = dt; Frames(name, n); _dt = was; }

    private static void Walks(DbId id, string anim = "walk") => Plays(id, anim, 1f, RunFlags.Loop | RunFlags.NoFadeIn);
    private static void Stops(DbId id) => DbAnim.PlayAnimation(id, null, 1f, 0, 0f);

    /// <summary>What lines through a part's own numbers hit, one above the other, as it is drawn now.</summary>
    private void Casts(DbId id) { foreach (float z in (float[])[-0.03125f, 0.09375f, 0.3125f, 0.75f]) { Casts(id, "lips", new Vector3(0.0625f, -2f, z), new Vector3(0.0625f, 2f, z)); Casts(id, "lips", new Vector3(0.0625f, 2f, z), new Vector3(0.0625f, -2f, z)); } }

    private void Casts(DbId id, string node, Vector3 from, Vector3 to)
    {
        int p = Named(id, node);
        bool hit = DbAnim.CastMorphed(p, SceneDb.PartMeshDef[p]!, from, ref to);
        Say($"{node} of o{id.Index} {(hit ? "hit" : "missed")} at {V(to)}");
    }

    // ---- the content ----

    private static readonly float S = MathF.Sqrt(0.5f);

    /// <summary>A sheet of cloth whose top edge lies on its node, hanging down or standing up, each row a step to the side of the one before.</summary>
    private static MeshDef Woven(int cols, int rows, float wide, float tall, bool up = false, float aslant = 0f)
    {
        int n = (cols + 1) * (rows + 1);
        var at = new Vector3[n]; var normal = new Vector3[n]; var uv = new Vector2[n];
        for (int r = 0; r <= rows; r++)
            for (int c = 0; c <= cols; c++)
            {
                int v = r * (cols + 1) + c;
                at[v] = new Vector3(wide * c / cols - wide * 0.5f, aslant * r / rows, (up ? tall : -tall) * r / rows);
                normal[v] = -Vector3.UnitY;
                uv[v] = new Vector2((float)c / cols, (float)r / rows);
            }
        var faces = new List<FaceDef>();
        for (int r = 0; r < rows; r++)
            for (int c = 0; c < cols; c++)
            {
                int a = r * (cols + 1) + c, b = a + cols + 1;
                faces.Add(new FaceDef { V0 = a, V1 = up ? a + 1 : b, V2 = b + 1 }); faces.Add(new FaceDef { V0 = a, V1 = b + 1, V2 = up ? b : a + 1 });
            }
        return Meshed(at, normal, uv, faces);
    }

    private static MeshDef Meshed(Vector3[] at, Vector3[] normal, Vector2[] uv, List<FaceDef> faces)
    {
        var m = new MeshDef { Textures = ["tfo_skin", "", "", ""], Positions = at, Normals = normal, Faces = faces.ToArray(), Indices = faces.SelectMany(static f => (uint[])[(uint)f.V0, (uint)f.V1, (uint)f.V2]).ToArray() };
        m.Uv[0] = uv;
        m.BMin = at.Aggregate(Vector3.Min); m.BMax = at.Aggregate(Vector3.Max);
        m.Average = (m.BMin + m.BMax) * 0.5f; m.Radius = (m.BMax - m.BMin).Length() * 0.5f;
        return m;
    }

    /// <summary>A node that hangs: <paramref name="held"/> says how hard each row of its sheet is held, 255 and 0 being nailed down.</summary>
    private static NodeDef Hung(string name, int parent, Vector3 at, MeshDef sheet, float[] held, float give = 0.03f, float tight = 2f, float period = 0.25f, Quaternion? q = null)
    {
        NodeDef n = Node(name, parent, at.X, at.Y, at.Z, q: q, kind: NodeKind.Dangly);
        n.Mesh = sheet;
        int row = sheet.Positions.Length / held.Length;
        n.Dangly = new DanglyDef { Constraints = Enumerable.Range(0, sheet.Positions.Length).Select(v => held[Math.Min(v / row, held.Length - 1)]).ToArray(), Displacement = give, Tightness = tight, Period = period };
        return n;
    }

    private static readonly float[] Cloth5 = [255f, 200f, 150f, 100f, 50f];

    /// <summary>A block of stone or flesh: eight corners, twelve faces, all turned outward.</summary>
    private static NodeDef Block(string name, int parent, Vector3 at, Vector3 size)
    {
        var c = new Vector3[8]; var normal = new Vector3[8]; var uv = new Vector2[8];
        for (int k = 0; k < 8; k++)
        {
            var side = new Vector3((k & 1) * 2 - 1, (k & 2) - 1, (k & 4) / 2 - 1);
            (c[k], normal[k], uv[k]) = (side * size * 0.5f, side * MathF.Sqrt(1f / 3f), new Vector2(k & 1, (k & 2) / 2));
        }
        int[] q = [0, 2, 3, 1, 4, 5, 7, 6, 0, 1, 5, 4, 2, 6, 7, 3, 0, 4, 6, 2, 1, 3, 7, 5];
        var faces = new List<FaceDef>();
        for (int k = 0; k < 24; k += 4) { faces.Add(new FaceDef { V0 = q[k], V1 = q[k + 1], V2 = q[k + 2] }); faces.Add(new FaceDef { V0 = q[k], V1 = q[k + 2], V2 = q[k + 3] }); }
        NodeDef n = Node(name, parent, at.X, at.Y, at.Z, kind: NodeKind.TriMesh);
        n.Mesh = Meshed(c, normal, uv, faces);
        return n;
    }

    private const byte Creature = HitTest.ClassCharacter, Thing = 0;

    private static ModelDef Built(string name, byte kind, params NodeDef[] nodes)
    {
        ModelDef m = Tree(name, kind, nodes);
        DanglyRig.BuildAll(m);
        return m;
    }

    private static NodeDef[] Flesh(string name) =>
    [
        Node(name, -1), Node("rootdummy", 0, z: 1f), Block("torso_g", 1, new Vector3(0f, 0f, 0.25f), new Vector3(0.5f, 0.25f, 0.75f)), Node("neck_g", 2, z: 0.5f), Block("head_g", 3, new Vector3(0f, 0f, 0.125f), new Vector3(0.25f, 0.25f, 0.375f)),
        Block("rbicep_g", 2, new Vector3(0.375f, 0f, 0.125f), new Vector3(0.125f, 0.125f, 0.5f)), Block("pelvis_g", 1, new Vector3(0f, 0f, -0.25f), new Vector3(0.375f, 0.25f, 0.25f)),
        Block("lthigh_g", 6, new Vector3(-0.125f, 0f, -0.375f), new Vector3(0.125f, 0.125f, 0.5f)), Block("rthigh_g", 6, new Vector3(0.125f, 0f, -0.375f), new Vector3(0.125f, 0.125f, 0.5f)), Node("saddle", 1, z: 0.25f),
    ];

    private static AnimDef[] Steps(string name) =>
    [
        Anim("walk", 1f, name, [], (name, null, []), ("rootdummy", name, [Keys(Ctl.Position, 3, [0f, 0.5f, 1f], 0f, 0f, 1f, 0f, 0.0625f, 1.125f, 0f, 0f, 1f)]),
            ("torso_g", "rootdummy", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, 0f, 0f, 0.28f, 0.96f, 0f, 0f, 0f, 1f)]), ("neck_g", "torso_g", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, 0.28f, 0f, 0f, 0.96f, 0f, 0f, 0f, 1f)]),
            ("lthigh_g", "rootdummy", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, 0.28f, 0f, 0f, 0.96f, 0f, 0f, 0f, 1f)])),
        Anim("dies", 1f, name, [], (name, null, []), ("rootdummy", name, [Keys(Ctl.Position, 3, [0f, 1f], 0f, 0f, 1f, 0f, 0.75f, 0.25f), Keys(Ctl.Orientation, 4, [0f, 1f], 0f, 0f, 0f, 1f, -S, 0f, 0f, S)])),
        Anim("shrink", 0.5f, name, [], (name, null, []), ("torso_g", name, [Keys(Ctl.Scale, 1, [0f, 0.25f, 0.5f], 1f, 0f, 0f)])),
    ];

    private protected override void Content(Dictionary<string, ModelDef> into)
    {
        base.Content(into);
        void Add(ModelDef m) => into[m.Name] = m;
        ModelDef Man(string name, params NodeDef[] worn) { ModelDef m = Built(name, Creature, [.. Flesh(name), .. worn]); m.Anims = Steps(name); return m; }
        NodeDef Cloak() => Hung("cloak", 2, new Vector3(0f, 0.15625f, 0.3125f), Woven(4, 4, 0.75f, 1.25f), Cloth5);
        NodeDef Hair() => Hung("hair", 4, new Vector3(0f, 0.15625f, 0.125f), Woven(2, 4, 0.1875f, 0.75f), Cloth5, give: 0.3f);
        NodeDef Belly() => Hung("belly", 6, new Vector3(0f, -0.15625f, 0.125f), Woven(2, 2, 0.25f, 0.25f), [255f, 150f, 100f], give: 0.0625f, period: 5f);
        Add(Man("cfo_bare")); Add(Man("cfo_man", Cloak(), Hair(), Belly())); Add(Man("cfo_maid", Hair(), Hung("skirt", 6, default, Woven(4, 4, 0.5f, 0.75f), Cloth5, give: 0.05f)));
        Add(Built("cfo_cape", Creature, Node("cfo_cape", -1), Hung("cape", 0, new Vector3(0f, 0.15625f, 0.3125f), Woven(4, 4, 0.75f, 1.25f), Cloth5, give: 0.2f)));
        Add(Built("cfo_braid", Creature, Node("cfo_braid", -1), Hung("braid", 0, new Vector3(0f, 0.15625f, 0f), Woven(1, 4, 0.0625f, 0.875f), Cloth5, give: 0.5f), Block("clasp", 0, new Vector3(0f, 0.125f, 0f), new Vector3(0.125f, 0.0625f, 0.125f))));
        ModelDef horse = Man("cfo_horse", Hung("tail", 1, new Vector3(0f, 0.75f, 0f), Woven(1, 4, 0.125f, 1f), Cloth5, give: 0.4f));
        Add(horse);

        Add(Banner("cfo_banner", Woven(4, 4, 1f, 2f))); Add(Banner("cfo_wide", Woven(8, 8, 4f, 3f), [255f, 225f, 200f, 175f, 150f, 125f, 100f, 75f, 50f]));
        Add(Banner("cfo_ribbon", Woven(1, 4, 0.125f, 1f))); Add(Banner("cfo_aslant", Woven(4, 4, 1f, 2f, aslant: 0.5f), q: Turn(Vector3.UnitZ, 0.3f)));
        Add(Banner("cfo_loose", Woven(2, 4, 1f, 1f), [200f, 200f, 150f, 100f, 50f])); Add(Banner("cfo_flat", Woven(2, 2, 1f, 1f), [255f, 0f, 255f]));
        Add(Banner("cfo_point", Woven(1, 1, 1f, 0.0005f), [255f, 100f]));
        Add(Built("cfo_bush", Thing, Node("cfo_bush", -1), Hung("leaves", 0, default, Woven(4, 4, 1f, 1.5f, up: true), Cloth5, give: 0.25f), Hung("grass", 0, new Vector3(1f, 0f, 0f), Woven(2, 2, 0.5f, 0.1875f, up: true), [255f, 150f, 50f], give: 0.125f)));
        ModelDef stock = Banner("cfo_norig", Woven(4, 4, 1f, 2f)); stock.Nodes[2].Rig = null; Add(stock);
        ModelDef fewer = Banner("cfo_fewer", Woven(4, 4, 1f, 2f)); fewer.Nodes[2].Dangly!.Constraints = fewer.Nodes[2].Dangly!.Constraints.Span[..11].ToArray(); DanglyRig.BuildAll(fewer); Add(fewer);
        ModelDef none = Banner("cfo_nothing", Woven(4, 4, 1f, 2f)); none.Nodes[2].Dangly!.Constraints = Array.Empty<float>(); none.Nodes[2].Rig = null; Add(none);
        ModelDef unseen = Banner("cfo_unseen", Woven(4, 4, 1f, 2f)); unseen.Nodes[2].Mesh!.Render = false; Add(unseen);
        ModelDef curtain = Built("cfo_curtain", Thing, Node("cfo_curtain", -1), Node("rail", 0, z: 2f), Hung("cloth", 1, default, Woven(4, 4, 1f, 1.5f), Cloth5, give: 0.25f));
        curtain.Anims =
        [
            Anim("opening1", 1f, "cfo_curtain", [], ("cfo_curtain", null, []), ("rail", "cfo_curtain", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, S, 0f, 0f, S, 0f, 0f, 0f, 1f)])),
            Anim("opened1", 1f, "cfo_curtain", [], ("cfo_curtain", null, []), ("rail", "cfo_curtain", [Keys(Ctl.Orientation, 4, [0f, 1f], 0.28f, 0f, 0f, 0.96f, 0.28f, 0f, 0f, 0.96f)])),
            Anim("default", 1f, "cfo_curtain", [], ("cfo_curtain", null, []), ("rail", "cfo_curtain", [Keys(Ctl.Orientation, 4, [0f, 1f], 0f, 0f, 0f, 1f, 0f, 0f, 0f, 1f)])),
        ];
        curtain.Anims = [.. curtain.Anims, Anim("veiled", 1f, "cfo_curtain", [], ("cfo_curtain", null, []), ("rail", "cfo_curtain", []), ("cloth", "rail", [Keys(Ctl.Alpha, 1, [0f, 1f], 1f, 0.25f), Keys(Ctl.Position, 3, [0f, 1f], 0f, 0f, 0f, 0f, 0f, 0.25f)]))];
        Add(curtain);
        ModelDef stiff = Built("cfo_stiff", Thing, Node("cfo_stiff", -1), Node("rail", 0, z: 2f), Hung("cloth", 1, default, Woven(4, 4, 1f, 1.5f), Cloth5, give: 0.001f));
        stiff.Anims = [Anim("opening1", 1f, "cfo_stiff", [], ("cfo_stiff", null, []), ("rail", "cfo_stiff", [Keys(Ctl.Orientation, 4, [0f, 0.25f, 0.5f, 1f], 0f, 0f, 0f, 1f, 0f, 0f, 0f, 1f, S, 0f, 0f, S, 0f, 0f, 0f, 1f)]))];
        Add(stiff);
        Add(Built("cfo_many", Thing, [Node("cfo_many", -1), .. Enumerable.Range(0, 33).Select(static k => Hung($"b{k}", 0, new Vector3(k, 0f, 4f), k % 3 == 0 ? Woven(4, 4, 2f, 3f) : k % 3 == 1 ? Woven(2, 4, 0.5f, 1f) : Woven(1, 4, 0.125f, 0.25f), Cloth5, give: 0.25f))]));
        Add(Built("cfo_wall", Thing, Node("cfo_wall", -1), Block("stone", 0, new Vector3(0f, 0f, 2f), new Vector3(4f, 0.25f, 4f))));
        Add(Built("cfo_door", HitTest.ClassDoor, Node("cfo_door", -1), Block("stone", 0, new Vector3(0f, 0f, 2f), new Vector3(4f, 0.25f, 4f))));
        Add(Built("cfo_ghost", HitTest.ClassEffect, Node("cfo_ghost", -1), Block("stone", 0, new Vector3(0f, 0f, 2f), new Vector3(4f, 0.25f, 4f))));
        NodeDef Net(string name, int parent, float y, int fine) { NodeDef n = Node(name, parent, 0f, y, 4f, kind: NodeKind.TriMesh); n.Mesh = Woven(fine, fine, 4f, 4f); return n; }
        Add(Built("cfo_mosaic", Thing, Node("cfo_mosaic", -1), Net("net", 0, 0f, 16))); Add(Built("cfo_fine", Thing, Node("cfo_fine", -1), Net("net", 0, 0f, 48), Net("net2", 0, 0.0625f, 48)));
        Add(Built("cfo_lace", Thing, Node("cfo_lace", -1), Net("net", 0, 0f, 96)));
        NodeDef heavy = Node("bolt", 0, z: 3f, kind: NodeKind.Dangly); heavy.Mesh = Woven(32, 64, 2f, 2.5f); heavy.Dangly = new DanglyDef { Constraints = Enumerable.Range(0, heavy.Mesh.Positions.Length).Select(static v => 255f - v / 33 * 3f).ToArray(), Displacement = 0.25f, Tightness = 2f, Period = 0.25f };
        Add(Built("cfo_heavy", Thing, Node("cfo_heavy", -1), heavy));
        Odd(Add); Forms(Add); Mantles(Add);
    }

    private static ModelDef Banner(string name, MeshDef sheet, float[]? held = null, float give = 0.25f, float tight = 2f, float period = 0.25f, Quaternion? q = null)
        => Built(name, Thing, Node(name, -1), Block("pole", 0, new Vector3(0f, 0f, 3.0625f), new Vector3(1.25f, 0.0625f, 0.0625f)), Hung("cloth", 0, new Vector3(0f, 0f, 3f), sheet, held ?? Cloth5, give, tight, period, q));

    /// <summary>Numbers in the files that are none, or that make no sense.</summary>
    private static void Odd(Action<ModelDef> add)
    {
        MeshDef Sheet() => Woven(2, 4, 0.5f, 1f);
        add(Banner("cfo_odd_give", Sheet(), give: float.NaN)); add(Banner("cfo_odd_give2", Sheet(), give: -1f)); add(Banner("cfo_odd_give3", Sheet(), give: 1e30f)); add(Banner("cfo_odd_tight", Sheet(), tight: float.NaN)); add(Banner("cfo_odd_tight2", Sheet(), tight: 0f));
        add(Banner("cfo_odd_tight3", Sheet(), tight: 1e20f)); add(Banner("cfo_odd_period", Sheet(), period: float.PositiveInfinity)); add(Banner("cfo_odd_period2", Sheet(), period: -3f)); add(Banner("cfo_odd_period3", Sheet(), period: 0f));
        add(Banner("cfo_odd_held", Sheet(), [float.NaN, 300f, -5f, 100f, float.PositiveInfinity])); add(Banner("cfo_odd_held2", Sheet(), [1f, 1f, 1f, 1f, 1f]));
        MeshDef torn = Sheet(); torn.Positions.Own[7] = new Vector3(float.NaN, 0f, 1f); add(Banner("cfo_odd_torn", torn));
        foreach (ModelDef m in (ModelDef[])[Banner("cfo_odd_stock", Sheet(), give: float.NaN), Banner("cfo_odd_stock2", Sheet(), tight: float.NaN), Banner("cfo_odd_stock3", Sheet(), period: float.NaN), Banner("cfo_odd_stock4", Sheet(), [float.NaN, 300f, -5f, 100f, 0f])]) { m.Nodes[2].Rig = null; add(m); }
    }

    /// <summary>Meshes that change their form: a mouth of five frames, a scroll that only its picture runs over, one frame, frames of unlike length, none.</summary>
    private static void Forms(Action<ModelDef> add)
    {
        MeshDef lips = Woven(2, 2, 0.25f, 0.125f);
        Vector3[] Shaped(float by, int n = 9) => [.. Enumerable.Range(0, n).Select(v => lips.Positions[v % 9] + new Vector3(0f, -by * (v % 3), by * (v / 3)))];
        Vector2[] Slid(float by, int n = 9) => [.. Enumerable.Range(0, n).Select(v => lips.Uv[0][v % 9] + new Vector2(by, -2f * by))];
        AnimDef Says(string name, float length, AnimMeshDef frames, string root = "cfo_mouth") { AnimDef a = Anim(name, length, root, [], (root, null, []), ("lips", root, [])); a.Nodes[1].AnimMesh = frames; a.Nodes[1].Kind = NodeKind.AnimMesh; return a; }
        NodeDef Lips() { NodeDef n = Node("lips", 0, z: 1f, kind: NodeKind.AnimMesh); n.Mesh = Woven(2, 2, 0.25f, 0.125f); n.AnimMesh = new AnimMeshDef { SamplePeriod = 0.25f }; return n; }
        ModelDef mouth = Tree("cfo_mouth", Creature, Node("cfo_mouth", -1), Lips(), Block("jaw", 0, default, new Vector3(0.25f)));
        mouth.Anims =
        [
            Says("talk", 1f, new AnimMeshDef { SamplePeriod = 0.25f, Positions = [Shaped(0f), Shaped(0.125f), Shaped(0.25f), Shaped(0.0625f), Shaped(0f)] }),
            Says("sing", 2f, new AnimMeshDef { SamplePeriod = 0.5f, Positions = [Shaped(0.25f), Shaped(0.5f), Shaped(0.125f)], Uvs = [Slid(0f), Slid(0.25f), Slid(0.5f), Slid(0.75f)] }),
            Says("scroll", 1f, new AnimMeshDef { SamplePeriod = 0.25f, Uvs = [Slid(0f), Slid(0.25f), Slid(0.5f), Slid(1f)] }), Says("gape", 1f, new AnimMeshDef { SamplePeriod = 0.25f, Positions = [Shaped(0.5f)] }),
            Says("lisp", 1f, new AnimMeshDef { SamplePeriod = 0.25f, Positions = [Shaped(0.25f, 5), Shaped(0.5f, 9), Shaped(0.125f, 12)], Uvs = [Slid(0.25f, 3), Slid(0.5f, 14)] }), Says("mute", 1f, new AnimMeshDef { SamplePeriod = 0.25f }),
            Says("choke", 1f, new AnimMeshDef { SamplePeriod = 0f, Positions = [Shaped(0f), Shaped(0.5f)] }), Says("gag", 1f, new AnimMeshDef { SamplePeriod = float.NaN, Positions = [Shaped(0f), Shaped(0.25f)] }),
            Says("retch", 1f, new AnimMeshDef { SamplePeriod = -1f, Positions = [Shaped(0f), Shaped(0.75f)] }), Says("howl", 1f, new AnimMeshDef { SamplePeriod = 0.25f, Positions = [Shaped(0f), Shaped(float.NaN), Shaped(float.PositiveInfinity), Shaped(0.25f)] }),
        ];
        add(mouth);
        ModelDef odd = Tree("cfo_mouth_bare", Creature, Node("cfo_mouth_bare", -1), Lips());
        odd.Nodes[1].Mesh!.Uv[0] = Array.Empty<Vector2>();
        odd.Anims = [Says("sing", 1f, new AnimMeshDef { SamplePeriod = 0.25f, Positions = [Shaped(0.25f), Shaped(0.5f)], Uvs = [Slid(0f), Slid(0.5f)] }, "cfo_mouth_bare")];
        add(odd);
        ModelDef hidden = Tree("cfo_mouth_unseen", Creature, Node("cfo_mouth_unseen", -1), Lips());
        hidden.Nodes[1].Mesh!.Render = false;
        hidden.Anims = [Says("talk", 1f, new AnimMeshDef { SamplePeriod = 0.25f, Positions = [Shaped(0f), Shaped(0.5f)] }, "cfo_mouth_unseen")];
        add(hidden);
    }
}
