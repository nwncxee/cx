using System;
using System.Collections.Generic;
using System.Globalization;
using System.Linq;
using System.Numerics;
using System.Text;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Alloy.Seam;
using CX.Framework;
using CX.Services.Anim;

namespace CX.Alloy;

/// <summary>The script behind <see cref="TransformOracle"/>: scenes of a few objects each, over tables of their own, placed, worn,
/// carried and stepped by the engine's own calls. Each frame runs in the game's order and says what <see cref="DbAnim.ForCheck"/> finds.</summary>
internal unsafe partial class TransformScript
{
    private protected readonly Checker _check;
    private readonly ExtenderLog _log;
    private protected readonly StringBuilder? _said;
    private protected readonly Dictionary<string, string> _was = new(StringComparer.Ordinal);
    private protected readonly List<string> _answers = [], _heard = [];
    private protected List<string> _rows = [];
    private protected string _chapter = "";
    private protected SceneSlotsByHand _call = null!;
    private protected DbAnim.ForCheck _at = null!;
    private protected UniformPins _pins = null!;
    private protected DbId _world, _panel;
    /// <summary>Seconds a frame takes, and whether the panel's scene is stepped too, before the world's.</summary>
    private protected float _dt;
    private protected bool _panels;
    /// <summary>What reads or changes something between the world's step and the frame's end.</summary>
    private protected Action? _between;

    private protected TransformScript(Checker check, ExtenderLog log, StringBuilder? said) => (_check, _log, _said) = (check, log, said);

    internal static List<string> Run(Checker check, ExtenderLog log, StringBuilder? said)
    {
        return Played(new TransformScript(check, log, said));
    }

    private protected static List<string> Played(TransformScript s)
    {
        CultureInfo spoken = CultureInfo.CurrentCulture;
        CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
        try { s.Play(); }
        finally { CultureInfo.CurrentCulture = spoken; }
        return s._rows;
    }

    /// <summary>The models of the script, and whether everything is to be found where it is after each frame of this scene.</summary>
    private protected virtual void Content(Dictionary<string, ModelDef> into) => Models(into);
    private protected virtual bool Audited => _chapter is not ("standing" or "slowly" or "anchors that go");

    /// <summary>One scene of the script over empty tables, and everything given back whatever stopped it.</summary>
    private protected void Chapter(string name, Action play)
    {
        (_chapter, _dt, _panels, _between) = (name, 1f / 32f, false, null);
        _was.Clear(); _answers.Clear(); _heard.Clear();
        using var session = new SceneSession(_check, _log, Content);
        using var files = new StandInFiles();
        files.Put("tfo_tree", ObjectFns.LodResType, "tfo_tree\n20 tfo_tree1\n40 tfo_tree2\n");
        files.Put("tfo_bush", ObjectFns.LodResType, "tfo_bush\n15 tfo_bush1\n");
        using var db = new SceneTables();
        using IDisposable pieces = SceneDb.OwnPieceCountsForCheck();
        AlloyView seen = AlloyCamera.WorldViewForCheck(default);
        using var pins = _pins = new UniformPins();
        Pins();
        using var at = _at = new DbAnim.ForCheck(_heard.Add);
        _call = session.Call;
        try
        {
            TileBuild.SetTileset(5f);
            _world = _call.NewScene("sceneArea");
            _call.InitGrid(SceneDb.SceneFacade[_world.Index], 8, 8, 1);
            _panel = _call.NewScene("sceneGUI_sheet");
            Eye(new Vector3(0, -20, 6), Vector3.UnitY);
            play();
            foreach (int i in Living()) if (SceneDb.Objects.LiveAt(i)) Ends(SceneDb.Objects.IdAt(i));
            Frames("everybody leaves", 2);
        }
        catch (Exception e) { _check.Expect(false, $"the script stopped after `{_rows.LastOrDefault()?.Split('\t')[1]}`: {e}"); }
        finally
        {
            Leave();
            AlloyCamera.WorldViewForCheck(in seen);
        }
    }

    /// <summary>What a frame reads of the session, as a script starts: a sun, no lamp, the knobs at what the table was recorded with.</summary>
    private protected virtual void Pins()
    {
        void Hold<T>(Knob<T> k, T v) => _pins.Hold(k.V, k.SetTransient, v);
        Hold(Renderer.AnimDist, 30f); Hold(Renderer.LodHyst, 0.1f); Hold(Shadows.Dist, 60f); Hold(Shadows.CubeDist, 40f); Hold(Dangly.Enabled, true);
        Hold(AnimKnobs.Enabled, true);   // the smoothed curves are one of the animations, which ship off
        _pins.Hold(FrameInputs.HasSun, static v => FrameInputs.HasSun = v, true);
        _pins.Hold(FrameInputs.SunDir, static v => FrameInputs.SunDir = v, new Vector3(0.6f, 0f, -0.8f));
        _pins.Hold(FrameInputs.Interior, static v => FrameInputs.Interior = v, false);
        _pins.Hold(FrameInputs.HasFocus, static v => FrameInputs.HasFocus = v, false);
        _pins.Hold(FrameInputs.Focus, static v => FrameInputs.Focus = v, default);
        _pins.Hold(FrameInputs.LocalLightCount, static v => FrameInputs.LocalLightCount = v, 0);
        Vector3[] at = FrameInputs.LocalLightPos.AsSpan().ToArray();
        float[] reach = FrameInputs.LocalLightRange.AsSpan().ToArray();
        _pins.Hold(0, _ => { at.CopyTo(FrameInputs.LocalLightPos.AsSpan()); reach.CopyTo(FrameInputs.LocalLightRange.AsSpan()); }, 0);
        DbAnim.ForCheck.StandIns.Bends = Quaternion.Identity;
    }

    private protected static int[] Living() => [.. Enumerable.Range(1, Math.Max(0, SceneDb.Objects.High - 1)).Where(SceneDb.Objects.LiveAt)];

    private void Leave()
    {
        TileBuild.ResetAll();
        foreach (int i in Living()) if (SceneDb.Objects.LiveAt(i)) Drop(SceneDb.Objects.IdAt(i));
        for (int i = 1; i < SceneDb.Scenes.High; i++)
            if (SceneDb.Scenes.LiveAt(i)) { SceneDb.SceneIsWorld[i] = false; DbScene.Destroy(SceneDb.Scenes.IdAt(i)); }
        DbFeed.FoldForCheck();
    }

    private static void Drop(DbId id)
    {
        if (SceneDb.ObjKindOf[id.Index] == ObjKind.Text) TextObjects.Destroy(id);
        else ObjectSlots.DestroyRecord(id);
    }

    // ---- a frame ----

    /// <summary>A frame in the game's order: the panels' step, the world's, what the client asks in between, the settling, then the fold
    /// that takes what is dirty.</summary>
    private protected void Frame(string name)
    {
        Begins();
        if (_panels) DbAnim.Animate(_panel, _dt);
        DbAnim.Animate(_world, _dt);
        _between?.Invoke();
        DbAnim.Settle();
        Row(name);
        // (those write what nobody is told of, or take a part from under what hangs on it)
        if (Audited)
            _check.Expect(DbAnim.XformsAuditedNow().Length == 0, $"{_chapter}: {name}: everything is where it is, not{DbAnim.XformsAudited()}");
        _check.Expect(DbAnim.StepsAuditedNow().Length == 0, $"{_chapter}: {name}: who plays is stepped, not{DbAnim.StepsAudited()}");
        DbFeed.FoldForCheck();
        SceneDb.Objects.TakeDirty();
        SceneDb.Parts.TakeDirty();
        SceneDb.Scenes.TakeDirty();
        SceneDb.Cameras.TakeDirty();
        SeamShell.Frame();
        MeshArena.FrameEdgeForCheck();
    }

    /// <summary>What goes on in the world before a frame's first step.</summary>
    private protected virtual void Begins() { }

    private protected virtual void Row(string name)
    {
        string key = $"{_chapter}: {name}";
        foreach ((string kind, string what) in _at.Rows(_said, key)) Tell(kind, key, what);
        Tell("answers", key, _answers.Count == 0 ? "-" : string.Join(", ", _answers));
        Tell("said", key, _heard.Count == 0 ? "-" : DbAnim.ForCheck.List([.. _heard.Select(static h => h.Replace('\n', ' ').Replace('\t', ' '))], null, " | "));
        _answers.Clear(); _heard.Clear();
    }

    private protected void Tell(string kind, string key, string what)
    {
        if (_was.GetValueOrDefault(kind) != what) _rows.Add($"{kind}\t{key}\t{what}");
        _was[kind] = what;
    }

    private protected void Frames(string name, int n) { for (int k = 1; k <= n; k++) Frame($"{name}, frame {k}"); }

    /// <summary>Everything <paramref name="play"/> says, as one row.</summary>
    private protected void AsOne(string name, Action play)
    {
        List<string> rows = _rows;
        _rows = [];
        try { play(); }
        finally
        {
            string all = string.Join('\n', _rows);
            int n = _rows.Count;
            _rows = rows;
            _rows.Add($"digest\t{_chapter}: {name}\t{n} rows {TexRegistry.OracleHost.Digest(all)}");
        }
    }

    /// <summary>Many frames as one row, and one after them in full.</summary>
    private protected void Runs(string name, int n) { AsOne(name, () => Frames(name, n)); Frame($"{name}, after"); }

    // ---- the script's words ----

    private protected void Say(string what) => _answers.Add(what);
    private protected static string F(float x) => DbAnim.ForCheck.F(x);
    private protected static string V(Vector3 v) => DbAnim.ForCheck.V(v);
    private protected static nint Shell(DbId id) => Facade.ObjectShell(id);

    /// <summary>Exact, so that no turn hangs on a sine.</summary>
    private protected static Quaternion Turn(Vector3 axis, float quarters) => quarters switch
    {
        0f => Quaternion.Identity, 2f => new Quaternion(axis, 0f), 1f => new Quaternion(axis * MathF.Sqrt(0.5f), MathF.Sqrt(0.5f)),
        _ => Quaternion.Normalize(new Quaternion(axis * quarters, 1f)),
    };

    private protected DbId Make(string model, Vector3 at = default, DbId? scene = null, Quaternion? q = null)
    {
        DbId id = _call.NewObject(model), s = scene ?? _world;
        _check.Expect(!id.IsNull, $"{model} is made");
        if (!s.IsNull) ObjectSlots.JoinScene(id, Shell(id), s, SceneDb.SceneFacade[s.Index]);
        _call.SetPosition(Shell(id), at);
        if (q is { } turned) _call.SetOrientation(Shell(id), turned);
        return id;
    }

    private protected DbId Being(string model, Vector3 at, Quaternion? q = null)
    {
        DbId id = Make(model, at, null, q);
        _call.Gob(67, Shell(id));
        return id;
    }

    private protected DbId Label(string text, DbId scene)
    {
        DbId id = _call.NewText(2);
        ObjectSlots.JoinScene(id, Shell(id), scene, SceneDb.SceneFacade[scene.Index]);
        TextSlots.SetText(id, Encoding.ASCII.GetBytes(text));
        return id;
    }

    private protected void Ends(DbId id)
    {
        if (!SceneDb.Objects.Valid(id)) return;
        if (Shell(id) != 0) _call.Destroy(Shell(id)); else Drop(id);
    }

    private protected void Goes(DbId id, Vector3 at) => _call.SetPosition(Shell(id), at);
    private protected void Faces(DbId id, Quaternion q) => _call.SetOrientation(Shell(id), q);
    private protected void Rides(DbId id, DbId on, string node, int mode = 0) => Say($"o{id.Index} on {node} {(_call.Attach(id, on, node, mode) ? "yes" : "no")}");
    private protected void Leaves(DbId id) => _call.Attach(id, default, "", 0);
    private protected static void Plays(DbId id, string anim, float speed = 1f, int flags = RunFlags.Loop, float fade = 0f) => DbAnim.PlayAnimation(id, anim, speed, flags, fade);
    private protected DbId Grows(DbId on, string model, string node)
    {
        int[] had = Living();
        Say($"{model} grown {_call.Append(on, model, node)}");
        return SceneDb.Objects.IdAt(Living().Except(had).FirstOrDefault());
    }

    private protected static void Eye(Vector3 from, Vector3 along, float far = 200f, bool perspective = true, bool valid = true) => DbAnim.ForCheck.Looks(from, along, far, perspective, valid);
    private protected static int PartOf(DbId id, int k) => SceneDb.ObjPartFirst[id.Index] + k;

    private void Asks(DbId id)
    {
        Matrix4x4 w = DbAnim.ObjectWorld(id);
        Say($"o{id.Index} at {DbAnim.ForCheck.Place(w)} x{F(DbAnim.ScaleOf(w))}");
    }

    private void AsksPart(DbId id, string node)
    {
        if (!_call.PartAt(Shell(id), node, out Vector3 at, out Quaternion q)) { Say($"o{id.Index} has no {node}"); return; }
        Say($"{node} of o{id.Index} at {V(at)} {DbAnim.ForCheck.Q(q)}");
    }

    // ---- the content ----

    private protected static ControllerTrack Keys(int type, int columns, float[] times, params float[] values) => new() { Type = type, Columns = columns, Times = times, Values = values };

    private protected static ModelDef Tree(string name, byte kind, params NodeDef[] nodes)
    {
        var m = new ModelDef { Name = name, Classification = kind, AnimScale = 1f, Radius = 1f, BMin = new Vector3(-0.5f, -0.5f, 0f), BMax = new Vector3(0.5f, 0.5f, 2f) };
        for (int k = 0; k < nodes.Length; k++)
        {
            nodes[k].Index = k;
            int at = k;
            nodes[k].Children = [.. Enumerable.Range(0, nodes.Length).Where(c => nodes[c].Parent == at)];
            m.NodeByName[nodes[k].Name] = k;
        }
        m.Nodes = nodes;
        return m;
    }

    private protected static NodeDef Node(string name, int parent, float x = 0f, float y = 0f, float z = 0f, float scale = 1f, Quaternion? q = null, NodeKind kind = NodeKind.Dummy)
        => new() { Name = name, Parent = parent, Position = new Vector3(x, y, z), Orientation = q ?? Quaternion.Identity, Scale = scale, Kind = kind };

    private protected static NodeDef Sheet(string name, int parent, float x, float y, float z, float size)
    {
        NodeDef n = TileBuildCheck.Quad(name, 0, parent, "tfo_skin", 0f, 0f, size, size, 0f);
        n.Position = new Vector3(x, y, z);
        return n;
    }

    private protected static AnimDef Anim(string name, float length, string root, AnimEvent[] events, params (string Node, string? Parent, ControllerTrack[] Keys)[] nodes) => new()
    {
        Name = name, Length = length, TransTime = 0.25f, AnimRoot = root, Events = events,
        Nodes = [.. nodes.Select(n => new AnimNode { Name = n.Node, Parent = n.Parent == null ? -1 : Array.FindIndex(nodes, p => p.Node == n.Parent), Controllers = n.Keys })],
    };

    private static MeshDef Weighed(MeshDef m) { m.Tangents = [.. Enumerable.Repeat(new Vector4(1f, 0f, 0f, 1f), 4)]; return m; }

    private static NodeDef Skinned(string name, int parent, string bone)
    {
        NodeDef n = Sheet(name, parent, 0f, 0f, 0.5f, 0.5f);
        Weighed(n.Mesh!);
        n.Kind = NodeKind.Skin;
        n.Skin = new SkinDef
        {
            BoneNames = [bone], BoneNodes = [-1], Weights = [.. Enumerable.Repeat(new Vector4(1f, 0f, 0f, 0f), 4)], Bones = [0u, 0u, 0u, 0u], BoneIndices = new ushort[16], Influences = [1, 1, 1, 1],
        };
        return n;
    }

    private static NodeDef Swings(string name, int parent, float x, float y, float z)
    {
        NodeDef n = Sheet(name, parent, x, y, z, 0.5f);
        n.Kind = NodeKind.Dangly;
        n.Dangly = new DanglyDef { Constraints = [0f, 0f, 1f, 1f], Displacement = 0.25f, Tightness = 1f, Period = 1f };
        return n;
    }

    /// <summary>The script's models: a creature and what it wears, holds and rides, things that stand, things that fly.</summary>
    private protected static void Models(Dictionary<string, ModelDef> into)
    {
        const byte Effect = 1, Tile = 2, Creature = 4, Item = 8;   // not-an-offset: model classes
        void Add(ModelDef m) => into[m.Name] = m;
        float s = MathF.Sqrt(0.5f);
        ModelDef Body(string name)
        {
            ModelDef body = Tree(name, Creature, Node(name, -1), Node("rootdummy", 0, z: 1f), Sheet("torso_g", 1, 0f, 0f, 0.25f, 0.5f), Node("neck_g", 2, z: 0.5f), Node("head", 3, z: 0.125f),
                Node("rbicep_g", 2, 0.25f, 0f, 0.375f, q: Turn(Vector3.UnitY, 0.3f)), Node("rforearm_g", 5, z: -0.25f), Node("rhand", 6, z: -0.25f, scale: 0.75f), Node("lhand", 2, -0.375f, 0f, -0.125f, 1.25f),
                Node("impact", 1, z: 0.25f), Node("wings", 2, y: -0.125f, z: 0.25f, q: Turn(Vector3.UnitX, 1f)), Node("tail", 1, y: -0.25f), Node("handconjure", 0, 0.5f, 0.5f, 1.5f));
            float[] beats = [0f, 0.25f, 0.75f, 1f];
            body.Anims =
            [
                Anim("walk", 1f, name, [new AnimEvent { Time = 0.25f, Name = "snd_footstep" }, new AnimEvent { Time = 0.75f, Name = "snd_footstep" }],
                    (name, null, []), ("rootdummy", name, [Keys(Ctl.Position, 3, beats, 0f, 0f, 1f, 0f, 0.0625f, 1.125f, 0f, -0.0625f, 0.875f, 0f, 0f, 1f)]),
                    ("torso_g", "rootdummy", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, 0f, 0f, 0.6f, 0.8f, 0f, 0f, 0f, 1f)]),
                    ("rbicep_g", "torso_g", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, s, 0f, 0f, s, 0f, 0f, 0f, 1f)]),
                    ("rhand", "rbicep_g", [Keys(Ctl.Scale, 1, [0f, 0.5f, 1f], 1f, 1.5f, 1f)])),
                Anim("hit", 0.5f, name, [new AnimEvent { Time = 0.25f, Name = "hit" }],
                    (name, null, []), ("rbicep_g", name, [Keys(Ctl.Orientation, 4, [0f, 0.25f, 0.5f], 0f, 0f, 0f, 1f, 1f, 0f, 0f, 0f, 0f, 0f, 0f, 1f)]), ("wings", name, [Keys(Ctl.Scale, 1, [0f, 0.25f], 1f, 0f)])),
                Anim("pause", 2f, name, [], (name, null, []), ("neck_g", name, [Keys(Ctl.Orientation, 4, [0f, 1f, 2f], 0f, 0f, 0f, 1f, 0f, 0f, 0.28f, 0.96f, 0f, 0f, 0f, 1f)])),
                Anim("shrink", 0.5f, name, [], (name, null, []), ("rforearm_g", name, [Keys(Ctl.Scale, 1, [0f, 0.25f, 0.5f], 1f, 0f, 0f)])),
            ];
            return body;
        }
        Add(Body("tfo_man"));
        ModelDef other = Body("tfo_ogre");
        other.Nodes[1].Position = new Vector3(0f, 0f, 2f);
        other.AnimScale = 1.5f;
        Add(other);
        ModelDef skinned = Body("tfo_skinned");
        NodeDef robe = Skinned("robe", 0, "torso_g");
        skinned.Nodes = [.. skinned.Nodes, robe, Swings("cloak", 2, 0f, -0.125f, 0.25f)];
        Add(Tree("tfo_skinned", Creature, skinned.Nodes));
        into["tfo_skinned"].Anims = skinned.Anims;
        Add(Tree("tfo_head", Creature, Node("tfo_head", -1), Sheet("head_g", 0, 0f, 0f, 0.125f, 0.25f), Node("hair", 1, z: 0.25f)));
        Add(Tree("tfo_hand", Creature, Node("tfo_hand", -1), Sheet("rhand_g", 0, 0f, 0f, 0f, 0.125f), Node("grip", 1, x: 0.0625f)));
        Add(Tree("tfo_forearm", Creature, Node("tfo_forearm", -1), Sheet("rforearm_s", 0, 0f, 0f, 0f, 0.125f), Node("wrist", 1, z: -0.25f)));
        Add(Tree("tfo_helm", Item, Node("tfo_helm", -1), Sheet("plate", 0, 0f, 0f, 0f, 0.25f)));
        Add(Tree("tfo_wings", Creature, Node("tfo_wings", -1), Sheet("lwing", 0, 0.5f, 0f, 0f, 1f), Sheet("rwing", 0, -0.5f, 0f, 0f, 1f)));
        into["tfo_wings"].Anims = [Anim("walk", 1f, "tfo_wings", [], ("tfo_wings", null, []), ("lwing", "tfo_wings", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, 0f, 0.6f, 0f, 0.8f, 0f, 0f, 0f, 1f)]))];
        Add(Tree("tfo_tail", Creature, Node("tfo_tail", -1), Node("t1", 0, y: -0.25f), Sheet("t2", 1, 0f, -0.25f, 0f, 0.25f)));
        Add(Tree("tfo_sword", Item, Node("tfo_sword", -1), Sheet("blade", 0, 0f, 0f, 0f, 0.5f), Node("tip", 1, z: 1f)));
        Add(Tree("tfo_flame", Effect, Node("tfo_flame", -1), Sheet("tongue", 0, 0f, 0f, 0f, 0.25f)));
        into["tfo_flame"].Anims = [Anim("impact", 0.5f, "tfo_flame", [], ("tfo_flame", null, []), ("tongue", "tfo_flame", [Keys(Ctl.Scale, 1, [0f, 0.5f], 1f, 3f)]))];
        Add(Tree("tfo_bolt", Item, Node("tfo_bolt", -1), Sheet("shaft", 0, 0f, 0f, 0f, 0.5f), Node("trail", 0, y: -0.5f)));
        ModelDef horse = Tree("tfo_horse", Creature, Node("tfo_horse", -1), Node("hips", 0, z: 1.25f), Sheet("back", 1, 0f, 0f, 0.25f, 1f), Node("saddle", 2, z: 0.25f, q: Turn(Vector3.UnitZ, 0.2f)));
        horse.Anims = [Anim("walk", 0.5f, "tfo_horse", [], ("tfo_horse", null, []), ("hips", "tfo_horse", [Keys(Ctl.Position, 3, [0f, 0.25f, 0.5f], 0f, 0f, 1.25f, 0f, 0f, 1.5f, 0f, 0f, 1.25f)]))];
        Add(horse);
        Add(Tree("tfo_crate", Item, Node("tfo_crate", -1), Sheet("lid", 0, 0f, 0f, 1f, 1f), Sheet("side", 0, 0f, 0f, 0f, 1f)));
        ModelDef door = Tree("tfo_door", Item, Node("tfo_door", -1), Node("hinge", 0, x: 1f), Sheet("leaf", 1, 0f, 0f, 0f, 2f), Node("knob", 2, 1.5f, 0f, 1f));
        door.Anims = [Anim("opening1", 0.5f, "tfo_door", [], ("tfo_door", null, []), ("hinge", "tfo_door", [Keys(Ctl.Orientation, 4, [0f, 0.5f], 0f, 0f, 0f, 1f, 0f, 0f, s, s)]))];
        Add(door);
        NodeDef glow = TileBuildCheck.Light("glow", 0, new Vector3(0f, 0f, 2f)), flick = TileBuildCheck.Light("flick", 0, new Vector3(0f, 0f, 2f));
        flick.Controllers = [.. flick.Controllers.Where(static c => c.Type != Ctl.LightRadius), Keys(Ctl.LightRadius, 1, [0f, 0.5f, 1f], 6f, 9f, 6f)];
        glow.Parent = flick.Parent = 0;
        Add(Tree("tfo_lamp", Item, Node("tfo_lamp", -1), Sheet("post", 0, 0f, 0f, 0f, 0.25f), glow));
        ModelDef torch = Tree("tfo_torch", Item, Node("tfo_torch", -1), Sheet("stick", 0, 0f, 0f, 0f, 0.25f), flick);
        torch.Anims = [Anim("burn", 1f, "tfo_torch", [], ("tfo_torch", null, []), ("flick", "tfo_torch", [Keys(Ctl.LightRadius, 1, [0f, 0.5f, 1f], 6f, 9f, 6f)]))];
        Add(torch);
        foreach (string tree in (string[])["tfo_tree", "tfo_tree1", "tfo_tree2", "tfo_bush", "tfo_bush1"]) Add(Tree(tree, Item, Node(tree, -1), Sheet("crown", 0, 0f, 0f, 3f, 2f), Sheet("trunk", 0, 0f, 0f, 0f, 0.5f)));
        foreach (int n in (int[])[1, 2, 3, 17]) Add(Tree($"tfo_row{n}", Item, [.. Enumerable.Range(0, n).Select(k => Node(k == 0 ? $"tfo_row{n}" : $"d{k}", k - 1, z: 0.125f, scale: k % 3 == 1 ? 1.5f : 1f, q: Turn(Vector3.UnitX, k * 0.1f)))]));
        Add(Tree("tfo_empty", Item, Node("tfo_empty", -1)));
        (into["tfo_empty"].BMin, into["tfo_empty"].BMax, into["tfo_empty"].Radius) = (default, default, 0f);
        ModelDef refers = Tree("tfo_brazier", Item, Node("tfo_brazier", -1), Sheet("bowl", 0, 0f, 0f, 1f, 0.5f), Node("fire", 1, z: 0.25f, scale: 2f, kind: NodeKind.Reference));
        refers.Nodes[2].Reference = new ReferenceDef { Model = "tfo_flame", Reattachable = true };
        Add(refers);
        Add(TileBuildCheck.TileModel());
        Add(TileBuildCheck.FlatTileModel());
        into["cxtest_tile"].Classification = into["cxtest_flat"].Classification = Tile;
    }
}
