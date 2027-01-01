using System;
using System.Collections.Generic;
using System.Linq;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Alloy;

/// <summary>The script behind <see cref="SkinOracle"/>: the scenes of <see cref="TransformScript"/>'s kind, over bodies whose torso is a skin,
/// and heads, hands and robes whose bones are the body's, their own, or nobody's.</summary>
internal sealed unsafe partial class SkinScript : TransformScript
{
    private DbAnim.SkinSaid _skins = null!;

    private SkinScript(Checker check, ExtenderLog log, StringBuilder? said) : base(check, log, said) { }

    internal static List<string> Runs(Checker check, ExtenderLog log, StringBuilder? said) => Played(new SkinScript(check, log, said));

    private protected override bool Audited => false;   // (what is composed has a table of its own)

    private protected override void Pins()
    {
        base.Pins();
        _pins.Hold(Dangly.Enabled.V, Dangly.Enabled.SetTransient, false);   // (cloth goes by the wall clock)
        _pins.Hold(LightmapBake.Hold, static v => LightmapBake.Hold = v, false);
        _skins = new DbAnim.SkinSaid();
        _pins.Hold<DbAnim.SkinSaid?>(_skins, static v => v?.Dispose(), null);
    }

    private protected override void Row(string name)
    {
        string key = $"{_chapter}: {name}";
        foreach ((string kind, string what) in _skins.Rows(_said, key)) Tell(kind, key, what);
        Tell("answers", key, _answers.Count == 0 ? "-" : string.Join(", ", _answers));
        Tell("said", key, _heard.Count == 0 ? "-" : string.Join(" | ", _heard.Select(static h => h.Replace('\n', ' ').Replace('\t', ' '))));
        _check.Expect(DbAnim.StepsAuditedNow().Length == 0, $"{key}: every palette, seam and bone is whose it says, not{DbAnim.StepsAudited()}");
        _answers.Clear(); _heard.Clear();
    }

    private DbId One(string model, Vector3 at = default)
    {
        DbId id = Being(model, at);
        SceneDb.ObjFlags[id.Index] |= ObjFlag.Creature;   // (as the game says once it knows what it is)
        return id;
    }

    /// <summary>Turns a bone by hand, as the services that correct a pose do.</summary>
    private static void Bends(DbId id, string bone, Quaternion q) => Set(id, bone, p => SceneDb.PartRot[p] = q);
    private static void Puts(DbId id, string bone, Vector3 at) => Set(id, bone, p => SceneDb.PartPos[p] = at);
    private static void Sizes(DbId id, string bone, float by) => Set(id, bone, p => SceneDb.PartScale[p] = by);
    private static void Set(DbId id, string bone, Action<int> what)
    {
        for (int k = 0; k < SceneDb.ObjPartCount[id.Index]; k++)
            if (PartTree.NameOf(PartOf(id, k)).Equals(bone, StringComparison.Ordinal)) what(PartOf(id, k));
        DbAnim.PoseWritten(id);
    }

    private static int Named(DbId id, string node)
        => Enumerable.Range(SceneDb.ObjPartFirst[id.Index], SceneDb.ObjPartCount[id.Index]).First(p => PartTree.NameOf(p).Equals(node, StringComparison.Ordinal));

    /// <summary>Is another model from here on, as a change of dress or of the body makes it.</summary>
    private static void Becomes(DbId id, string to)
    {
        ModelDef m = ModelCache.Acquire(to)!;
        SceneDb.ObjModel[id.Index] = m;
        PartTree.Build(id, m); SceneDb.Touch(id, Dirty.Tree | Dirty.Xform); DbAnim.TreeChanged(id); DbAnim.ComposeFor(id);
    }

    // ---- the content ----

    private static readonly float S = MathF.Sqrt(0.5f);
    /// <summary>Eight directions round an axis, by numbers no sine makes.</summary>
    private static readonly Vector2[] Round = [new(1f, 0f), new(S, S), new(0f, 1f), new(-S, S), new(-1f, 0f), new(-S, -S), new(0f, -1f), new(S, -S)];

    /// <summary>How a tube is made: where its rings are, how its normals lean and turn about it, which way its tangents wind.</summary>
    private readonly record struct Shape(float From, float To, float Wide = 0.25f, float Lean = 0f, float Hand = 1f, int Rings = 3, bool Normals = true, bool Tangents = true, float Twist = 0f);

    private static MeshDef Tube(Shape s)
    {
        int n = s.Rings * Round.Length;
        var m = new MeshDef { Textures = ["tfo_skin", "", "", ""] };
        var at = new Vector3[n]; var normal = new Vector3[n]; var along = new Vector4[n]; var uv = new Vector2[n];
        for (int k = 0; k < n; k++)
        {
            Vector2 d = Round[k % 8];
            float up = s.From + (s.To - s.From) * (k / 8) / (s.Rings - 1);
            at[k] = new Vector3(d * s.Wide, up);
            normal[k] = Vector3.Normalize(new Vector3(d.X - s.Twist * d.Y, d.Y + s.Twist * d.X, s.Lean));
            along[k] = new Vector4(-d.Y, d.X, 0f, s.Hand);
            uv[k] = new Vector2(k % 8 / 8f, up);
        }
        var index = new List<uint>();
        for (uint r = 0; r + 1 < s.Rings; r++)
            for (uint k = 0; k < 8; k++)
            {
                uint a = r * 8 + k, b = r * 8 + (k + 1) % 8;
                index.AddRange([a, b, b + 8, a, b + 8, a + 8]);
            }
        m.Positions = at; m.Indices = index.ToArray(); m.Uv[0] = uv;
        if (s.Normals) m.Normals = normal;
        if (s.Tangents) m.Tangents = along;
        m.BMin = new Vector3(-s.Wide, -s.Wide, s.From); m.BMax = new Vector3(s.Wide, s.Wide, s.To);
        m.Average = (m.BMin + m.BMax) * 0.5f; m.Radius = (m.BMax - m.BMin).Length() * 0.5f;
        return m;
    }

    [System.Runtime.CompilerServices.InlineArray(4)]
    private struct Four { private ushort _of; }

    /// <summary>What a vertex hangs on: up to four bones of its skin's table with their shares.</summary>
    private delegate (int Bone, float Share)[] Hangs(int vertex, int ring);

    private static SkinDef Skin(MeshDef mesh, string[] bones, Hangs by)
    {
        int n = mesh.Positions.Length;
        var weight = new Vector4[n]; var packed = new uint[n]; var slots = new ushort[n * 4]; var count = new int[n];
        for (int v = 0; v < n; v++)
        {
            (int Bone, float Share)[] on = by(v, v / 8);
            count[v] = on.Length;
            for (int c = 0; c < Math.Min(4, on.Length); c++)
            {
                weight[v][c] = on[c].Share;
                MemoryMarshal.Cast<ushort, Four>(slots.AsSpan())[v][c] = (ushort)on[c].Bone;
                packed[v] |= (uint)(byte)on[c].Bone << (8 * c);
            }
        }
        return new SkinDef { BoneNames = bones, BoneNodes = Enumerable.Repeat(-1, bones.Length).ToArray(), Weights = weight, Bones = packed, BoneIndices = slots, Influences = count };
    }

    /// <summary>A skin's node, whose first ring hangs on the first bone, whose last on the second, and the ones between on both.</summary>
    private static NodeDef Worn(string name, int parent, Shape shape, string[] bones, Hangs? by = null, Vector3 at = default)
    {
        MeshDef mesh = Tube(shape);
        NodeDef n = Node(name, parent, at.X, at.Y, at.Z, kind: NodeKind.Skin);
        n.Mesh = mesh;
        n.Skin = Skin(mesh, bones, by ?? ((_, ring) => ring == 0 ? [(0, 1f)] : ring == shape.Rings - 1 ? [(Math.Min(1, bones.Length - 1), 1f)] : bones.Length == 1 ? [(0, 1f)] : [(0, 0.5f), (1, 0.5f)]));
        return n;
    }

    /// <summary>The skeleton every body has; its parts are where the clothes of the script look for them.</summary>
    private static NodeDef[] Bones(string name, float tall = 1f) =>
    [
        Node(name, -1), Node("rootdummy", 0, z: 1f * tall), Node("torso_g", 1, z: 0.25f * tall), Node("neck_g", 2, z: 0.5f * tall), Node("head_g", 3, z: 0.125f), Node("rbicep_g", 2, 0.25f, 0f, 0.375f * tall, q: Turn(Vector3.UnitY, 0.3f)),
        Node("rforearm_g", 5, z: -0.25f), Node("rhand_g", 6, z: -0.25f, scale: 0.75f), Node("lhand_g", 2, -0.375f, 0f, -0.125f, 1.25f), Node("pelvis_g", 1, z: -0.125f), Node("lthigh_g", 9, x: -0.125f, z: -0.25f),
    ];

    /// <summary>The anchors of a body: where the torso's skin ends, a head begins.</summary>
    private const float Neck = 0.5f, Waist = -0.25f;

    private static ModelDef Body(string name, float tall = 1f, Shape? shape = null, string[]? bones = null, Hangs? by = null)
    {
        ModelDef m = Tree(name, 4, [.. Bones(name, tall), Worn("torso_s", 1, shape ?? new Shape(Waist * tall, Neck * tall), bones ?? ["pelvis_g", "torso_g"], by)]);   // not-an-offset: a creature's class
        float[] beats = [0f, 0.5f, 1f];
        m.Anims =
        [
            Anim("walk", 1f, name, [], (name, null, []), ("rootdummy", name, [Keys(Ctl.Position, 3, beats, 0f, 0f, 1f, 0f, 0.0625f, 1.125f, 0f, 0f, 1f)]),
                ("torso_g", "rootdummy", [Keys(Ctl.Orientation, 4, beats, 0f, 0f, 0f, 1f, 0f, 0f, 0.6f, 0.8f, 0f, 0f, 0f, 1f)]), ("neck_g", "torso_g", [Keys(Ctl.Orientation, 4, beats, 0f, 0f, 0f, 1f, 0.28f, 0f, 0f, 0.96f, 0f, 0f, 0f, 1f)]),
                ("rbicep_g", "torso_g", [Keys(Ctl.Orientation, 4, beats, 0f, 0f, 0f, 1f, S, 0f, 0f, S, 0f, 0f, 0f, 1f)]), ("rhand_g", "rbicep_g", [Keys(Ctl.Scale, 1, beats, 1f, 1.5f, 1f)])),
            Anim("shrink", 0.5f, name, [], (name, null, []), ("torso_g", name, [Keys(Ctl.Scale, 1, [0f, 0.25f, 0.5f], 1f, 0f, 0f)])),
        ];
        return m;
    }

    /// <summary>A head that begins where the torso of <see cref="Body"/> ends, when it is grown on the root dummy.</summary>
    private static ModelDef Head(string name, Shape? shape = null, string[]? bones = null, Hangs? by = null)
        => Tree(name, 4, Node(name, -1), Worn("neck_s", 0, shape ?? new Shape(Neck, 0.75f, Lean: 0.3f, Hand: -1f), bones ?? ["neck_g", "head_g"], by), Node("own", 0, z: 0.5f));   // not-an-offset: a creature's class

    private protected override void Content(Dictionary<string, ModelDef> into)
    {
        base.Content(into);
        void Add(ModelDef m) => into[m.Name] = m;
        Add(Body("sfo_man")); Add(Body("sfo_ogre", 1.5f)); Add(Body("sfo_thin", shape: new Shape(Waist, Neck, 0.2f)));
        Add(Tree("sfo_bare", 4, Bones("sfo_bare")));   // not-an-offset: a creature's class
        Add(Head("sfo_head")); Add(Head("sfo_head_even", new Shape(Neck, 0.75f), ["torso_g", "head_g"])); Add(Head("sfo_head_wide", new Shape(Neck, 0.75f, 0.3f)));
        Add(Head("sfo_head_hard", new Shape(Neck, 0.75f, Lean: -4f))); Add(Head("sfo_head_soft", new Shape(Neck, 0.75f, Lean: 1f)));
        Add(Head("sfo_head_bare", new Shape(Neck, 0.75f, Normals: false, Tangents: false))); Add(Head("sfo_head_flat", new Shape(Neck, 0.75f, Lean: 0.3f, Hand: 0f)));
        Add(Head("sfo_head_four", bones: ["neck_g", "head_g", "torso_g", "rbicep_g"], by: static (v, ring) => ring == 0 ? [(0, 0.4f), (1, 0.3f), (2, 0.2f), (3, 0.1f)] : [(1, 1f)]));
        Add(Head("sfo_head_own", bones: ["own", "neck_g"]));
        Add(Head("sfo_head_near", new Shape(Neck + 0.00005f, 0.75f))); Add(Head("sfo_head_off", new Shape(Neck + 0.00015f, 0.75f)));
        Add(Head("sfo_head_edge", new Shape(Neck, 0.75f, Lean: 2f))); Add(Head("sfo_head_bend", new Shape(Neck, 0.75f, Lean: 1.6f)));
        Add(Tree("sfo_glove", 4, Node("sfo_glove", -1), Worn("glove_s", 0, new Shape(0f, 0.25f, 0.125f), ["rhand_g", "rforearm_g"])));   // not-an-offset: a creature's class
        Add(Tree("sfo_ring", 4, Node("sfo_ring", -1), Worn("ring_s", 0, new Shape(0f, 0.0625f, 0.125f, 0.2f), ["rhand_g", "sfo_ring"])));   // not-an-offset: a creature's class
        Add(Tree("sfo_robe", 4, [.. Bones("sfo_robe"), Worn("robe_s", 1, new Shape(-0.75f, Neck, 0.3f, Rings: 5), ["pelvis_g", "torso_g", "lthigh_g"], static (v, ring) => ring == 0 ? [(2, 1f)] : [(0, 0.25f * ring), (1, 1f - 0.25f * ring)])]));   // not-an-offset: a creature's class
        Named(Add); Forms(Add); Shares(Add); Odd(Add); Turned(Add);
    }

    /// <summary>A head whose light runs round it, so that its tangents turn with the seam, and a piece of two skins that share no list of bones.</summary>
    private static void Turned(Action<ModelDef> add)
    {
        add(Head("sfo_head_twist", new Shape(Neck, 0.75f, Lean: 0.3f, Hand: -1f, Twist: 0.5f)));
        NodeDef low = Worn("low_s", 0, new Shape(0f, 0.25f), ["pelvis_g", "torso_g"]), high = Worn("high_s", 0, new Shape(0.25f, Neck, 0.3f), ["rhand_g", "neck_g", "lthigh_g"], Each(3));
        low.Skin!.SlotBind = [Matrix4x4.CreateTranslation(0f, 0f, -0.5f), null];
        high.Skin!.SlotBind = [null, Matrix4x4.CreateTranslation(0.25f, 0f, 0f), Matrix4x4.CreateTranslation(0f, -0.75f, 0f)];
        add(Tree("sfo_pair", 4, Node("sfo_pair", -1), low, high));   // not-an-offset: a creature's class
    }

    private static Hangs Each(int bones) => (v, _) => [(v % bones, 1f)];

    /// <summary>Clothes whose bones are spelled otherwise, are nobody's, or are there more than once.</summary>
    private static void Named(Action<ModelDef> add)
    {
        void Cloth(string name, string[] bones, params NodeDef[] more)
            => add(Tree(name, 4, [Node(name, -1), Worn("cloth_s", 0, new Shape(0f, 0.5f), bones, Each(bones.Length)), .. more]));   // not-an-offset: a creature's class
        Cloth("sfo_case", ["TORSO_G", "Neck_G", "torso_g", "rHaNd_g"]);
        Cloth("sfo_lost", ["torso_g", "nobody_g", "", "neck_g", "also nobody's", " torso_g"]);
        Cloth("sfo_roots", ["root", "ROOT", "rootdummy", "sfo_man", "sfo_roots"]);
        Cloth("sfo_twice", ["tail_g", "torso_g", "tail_g"], Node("tail_g", 0, z: 0.25f), Node("tail_g", 2, z: 0.5f), Node("torso_g", 0, z: 3f));
        Cloth("sfo_strange", ["torso_g\u00e9", "TORSO_G\u0131", "torso_g\u200b"]);
        Cloth("sfo_wide", [.. Enumerable.Range(0, 64).Select(static k => k % 5 == 0 ? "torso_g" : k % 7 == 0 ? $"none{k}" : "neck_g")]);
        Cloth("sfo_wider", [.. Enumerable.Range(0, 80).Select(static k => k % 2 == 0 ? "torso_g" : "rhand_g")]);
        ModelDef stated = Tree("sfo_stated", 4, Node("sfo_stated", -1), Worn("cloth_s", 0, new Shape(0f, 0.5f), ["torso_g", "neck_g", "nobody_g"], Each(3)));   // not-an-offset: a creature's class
        stated.Nodes[1].Skin!.SlotBind = [Matrix4x4.CreateTranslation(0f, 0f, -0.5f), null];
        add(stated);
    }

    /// <summary>The ways a file says which bone a slot is: a list of nodes, a map from nodes, with the poses they are bound in, without, or with too few.</summary>
    private static void Forms(Action<ModelDef> add)
    {
        int[] list = [2, 3, 9, 7], map = [.. Enumerable.Range(0, 12).Select(static k => k switch { 2 => 0, 3 => 1, 9 => 2, 7 => 3, _ => -1 })];
        void Form(string name, int[] bones, bool isMap, int turns = 0, int places = 0, int slots = 4)
        {
            ModelDef m = Body(name, bones: [.. Enumerable.Repeat("", slots)], by: Each(slots));
            SkinDef s = m.Nodes[11].Skin!;
            (s.BoneNames, s.BoneNodes, s.BoneNodesAreMap) = ([], bones, isMap);
            s.BindRotation = Enumerable.Range(0, turns).Select(static k => Turn(Vector3.UnitX, k * 0.05f)).ToArray();
            s.BindTranslation = Enumerable.Range(0, places).Select(static k => new Vector3(k * 0.01f, 0f, -0.1f * k)).ToArray();
            add(m);
        }
        Form("sfo_list", list, false); Form("sfo_list_bound", list, false, 12, 12); Form("sfo_list_short", list, false, 5, 12);
        Form("sfo_map", map, true); Form("sfo_map_bound", map, true, 12, 12); Form("sfo_map_short", map, true, 5, 5); Form("sfo_map_torn", map, true, 12, 3);
        Form("sfo_map_twice", [-1, -1, 0, 0, 1, -1, 1, 3], true); Form("sfo_map_none", [-1, -1, -1], true); Form("sfo_list_none", [], false); Form("sfo_list_wild", [2, 99, -1, int.MaxValue, 11], false, slots: 5);
        Form("sfo_map_far", [-1, -1, 70, 0, 1, 2, 3, 4], true); Form("sfo_map_low", [-5, int.MinValue, 1, 0], true);
        ModelDef[] graft = [Head("sfo_head_map", bones: ["", ""])];
        foreach (ModelDef m in graft) { SkinDef s = m.Nodes[1].Skin!; (s.BoneNames, s.BoneNodes, s.BoneNodesAreMap) = ([], new[] { -1, -1, 0, 1 }, true); add(m); }
        ModelDef bound = Head("sfo_head_bound", bones: ["", ""]);
        SkinDef b = bound.Nodes[1].Skin!;
        (b.BoneNames, b.BoneNodes, b.BoneNodesAreMap) = ([], new[] { -1, -1, 0, 1 }, true);
        (b.BindRotation, b.BindTranslation) = (Enumerable.Repeat(Quaternion.Identity, 4).ToArray(), new Vector3[] { default, default, new(0f, 0f, -0.25f), new(0f, 0f, -0.75f) });
        add(bound);
    }

    /// <summary>Shares that do not add up to one, none at all, too many, and numbers that are none.</summary>
    private static void Shares(Action<ModelDef> add)
    {
        void Shared(string name, Hangs by) { add(Body(name, bones: ["pelvis_g", "torso_g", "neck_g", "nobody_g", "lthigh_g", "rbicep_g"], by: by)); add(Head(name + "_head", bones: ["neck_g", "head_g", "torso_g", "nobody_g", "lhand_g", "rbicep_g"], by: by)); }
        Shared("sfo_less", static (v, _) => [(0, 0.25f), (1, 0.25f)]); Shared("sfo_more", static (v, _) => [(0, 1f), (1, 1f), (2, 0.5f)]); Shared("sfo_none", static (v, _) => []);
        Shared("sfo_six", static (v, _) => [(0, 0.3f), (1, 0.2f), (2, 0.2f), (4, 0.1f), (5, 0.1f), (3, 0.1f)]); Shared("sfo_below", static (v, _) => [(0, 1.5f), (1, -0.5f)]);
        Shared("sfo_onlost", static (v, ring) => ring == 2 ? [(3, 0.5f), (1, 0.5f)] : [(3, 1f)]); Shared("sfo_past", static (v, ring) => [(0, 0.5f), (200, 0.25f), (6, 0.25f)]);
        Shared("sfo_nan", static (v, ring) => v == 17 ? [(0, float.NaN), (1, 0.5f)] : [(0, 1f)]); Shared("sfo_big", static (v, ring) => v % 8 == 1 ? [(0, float.PositiveInfinity)] : [(0, 1e30f), (1, 1f)]);
    }

    /// <summary>What no seam can be sewn to, or only in part.</summary>
    private static void Odd(Action<ModelDef> add)
    {
        ModelDef few = Head("sfo_head_few"); few.Nodes[1].Skin!.Weights = few.Nodes[1].Skin!.Weights.Span[..5].ToArray(); add(few);
        ModelDef unseen = Head("sfo_head_unseen"); unseen.Nodes[1].Mesh!.Render = false; add(unseen);
        ModelDef hollow = Head("sfo_head_hollow"); hollow.Nodes[1].Mesh!.Indices = []; add(hollow);
        ModelDef bare = Head("sfo_head_empty"); bare.Nodes[1].Mesh = new MeshDef(); add(bare);
        ModelDef hole = Head("sfo_head_hole"); Vector3[] at = hole.Nodes[1].Mesh!.Positions.Span.ToArray(); at[2] = new Vector3(float.NaN); hole.Nodes[1].Mesh!.Positions = at; add(hole);
        ModelDef flat = Head("sfo_head_none", by: static (v, ring) => [(1, 1f)]); flat.Nodes[0].Scale = 0f; add(flat);
        add(Head("sfo_head_full", bones: [.. Enumerable.Range(0, 64).Select(static k => $"none{k}")]));
        add(Tree("sfo_many", 4, [Node("sfo_many", -1), .. Enumerable.Range(0, 33).Select(static k => Worn($"s{k}", 0, new Shape(Neck, 0.75f, 0.25f + k % 2 * 0.01f), ["neck_g", "head_g"]))]));   // not-an-offset: a creature's class
        add(Tree("sfo_some", 4, [Node("sfo_some", -1), .. Enumerable.Range(0, 30).Select(static k => Worn($"s{k}", 0, new Shape(Neck, 0.75f, 0.25f + k % 2 * 0.01f), ["neck_g", "head_g"]))]));   // not-an-offset: a creature's class
        add(Head("sfo_head_great", new Shape(Neck, 0.75f, Rings: 8000))); add(Head("sfo_head_great2", new Shape(Neck, 0.75f, Rings: 1000)));
        ModelDef twins = Body("sfo_twins"); twins.Nodes[10].Name = "torso_g"; add(twins);
        ModelDef twinsMap = Body("sfo_twins_map", bones: ["", ""]); twinsMap.Nodes[10].Name = "torso_g"; { SkinDef s = twinsMap.Nodes[11].Skin!; (s.BoneNames, s.BoneNodes, s.BoneNodesAreMap) = ([], new[] { -1, -1, 1, -1, -1, -1, -1, -1, -1, -1, 0 }, true); } add(twinsMap);
        ModelDef mirror = Body("sfo_mirror"); mirror.Nodes[2].Scale = -1f; add(mirror);
        ModelDef none = Body("sfo_zero"); none.Nodes[9].Scale = 0f; add(none);
        ModelDef wild = Body("sfo_wild"); wild.Nodes[2].Position = new Vector3(float.PositiveInfinity, 0f, 0f); add(wild);
        NodeDef[] chain = [Node("sfo_chain", -1), .. Enumerable.Range(1, 90).Select(static k => Node($"c{k}", k - 1, z: 0.01f)), Worn("end_s", 90, new Shape(0f, 0.5f), ["c1", "c90", "c45"], Each(3))];
        add(Tree("sfo_chain", 4, chain));   // not-an-offset: a creature's class
        NodeDef[] listed = [Node("sfo_listed", -1), .. Enumerable.Range(1, 90).Select(static k => Node($"c{k}", k - 1, z: 0.01f)), Worn("end_s", 90, new Shape(0f, 0.5f), ["", "", ""], Each(3))];
        (listed[91].Skin!.BoneNames, listed[91].Skin!.BoneNodes) = ([], new[] { 1, 90, 45 });
        add(Tree("sfo_listed", 4, listed));   // not-an-offset: a creature's class
    }
}
