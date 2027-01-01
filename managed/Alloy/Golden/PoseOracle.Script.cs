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

/// <summary>The script behind <see cref="PoseOracle"/>: the scenes of <see cref="TransformScript"/>'s kind, over models whose animations hold
/// every sort of track, with somebody who listens to every event of theirs.</summary>
internal sealed unsafe partial class PoseScript : TransformScript
{
    private readonly List<string> _events = [];
    private DbAnim.PoseSaid _poses = null!;
    /// <summary>What the game does as it hears of an event, by the event's name.</summary>
    private readonly Dictionary<string, Action<DbId>> _then = new(StringComparer.Ordinal);
    private DbId _camera;

    private PoseScript(Checker check, ExtenderLog log, StringBuilder? said) : base(check, log, said) { }

    internal static List<string> Runs(Checker check, ExtenderLog log, StringBuilder? said) => Played(new PoseScript(check, log, said));

    private protected override bool Audited => false;   // (what is composed has a table of its own)

    /// <summary>What a frame reads of the session: the knobs of the poses at what they are shipped with too.</summary>
    private protected override void Pins()
    {
        base.Pins();
        void Hold(Knob<bool> k) => _pins.Hold(k.V, k.SetTransient, true);
        Hold(AnimKnobs.Enabled); Hold(Knob("curves")); Hold(Knob("crossfade"));
        _pins.Hold(DbAnim.ChannelSink, static v => DbAnim.ChannelSink = v, DbEmitterChannels.Write);
        _pins.Hold(Ears.Told, static v => Ears.Told = v, Hears);
        _pins.Hold(Ears.Bends, static v => Ears.Bends = v, false);
        _pins.Hold(LightmapBake.Hold, static v => LightmapBake.Hold = v, false);
        WorldImpulses.PinsForCheck(_pins); AlloyWind.PinsForCheck(_pins);
        _pins.Hold(DbAnim.PoseSaid.Once.Now, static v => DbAnim.PoseSaid.Once.Now = v, DbAnim.PoseSaid.Once.Never);
        Ears.Was.Clear();
        _events.Clear(); _then.Clear();
        _poses = new DbAnim.PoseSaid();
    }

    /// <summary>A knob of the poses, whose group declares itself when the first of them is asked for: until then a weight counts as it is.</summary>
    internal static Knob<bool> Knob(string name) => (Knob<bool>)AnimKnobs.G.Knobs.First(k => k.Key == $"anim.{name}");

    private protected override void Row(string name)
    {
        string key = $"{_chapter}: {name}";
        foreach ((string kind, string what) in _poses.Rows(_said, key))
            if (kind != "beside" || !_inOne) Tell(kind, key, what);
            else _aside.Add(what);
        Tell("events", key, _events.Count <= 12 ? _events.Count == 0 ? "-" : string.Join(", ", _events) : DbAnim.ForCheck.List([.. _events], null, ", "));
        Tell("answers", key, _answers.Count == 0 ? "-" : string.Join(", ", _answers));
        Tell("said", key, _heard.Count == 0 ? "-" : DbAnim.ForCheck.List([.. _heard.Select(static h => h.Replace('\n', ' ').Replace('\t', ' '))], null, " | "));
        _check.Expect(DbAnim.StepsAuditedNow().Length == 0, $"{key}: whoever plays is stepped and holds what they play, not{DbAnim.StepsAudited()}");
        _events.Clear(); _answers.Clear(); _heard.Clear();
    }

    /// <summary>What a step leaves behind besides a pose, in frames that are one row: a row of its own.</summary>
    private readonly List<string> _aside = [];
    private bool _inOne;

    private new void AsOne(string name, Action play)
    {
        bool outer = !_inOne;
        _inOne = true;
        try { base.AsOne(name, play); }
        finally { if (outer) _inOne = false; }
        if (!outer) return;
        if (_chapter != Tracks) _rows.Add($"aside\t{_chapter}: {name}\t{_aside.Count} frames {TexRegistry.OracleHost.Digest(string.Join('\n', _aside))}");
        _aside.Clear();
    }

    // ---- who listens ----

    /// <summary>What the stand-ins of the game, which are plain functions, tell the script that runs.</summary>
    private sealed class EarState
    {
        public Action<nint, string>? Told;
        /// <summary>Whether the pose layer turns the neck, and the turns it is to put back.</summary>
        public bool Bends;
        public readonly Dictionary<uint, Quaternion> Was = [];
    }
    private static readonly EarState Ears = new();

    [UnmanagedCallersOnly] private static void Heard(nint self, nint name, nint data) => Ears.Told?.Invoke(self, Marshal.PtrToStringAnsi(name) ?? "");
    [UnmanagedCallersOnly] private static void Controls(IntPtr self, float dt) => Ears.Told?.Invoke(0, $"control {F(dt)}");

    private void Hears(nint self, string name)
    {
        DbId id = self == 0 ? default : Facade.ObjectId(self);
        _events.Add(self == 0 ? name : $"o{id.Index}:{name}");
        if (_then.TryGetValue(name, out Action<DbId>? what)) what(id);
    }

    /// <summary>Has the script told of every event any animation of this object's can fire.</summary>
    private DbId Listens(DbId id)
    {
        var names = new HashSet<string>(StringComparer.Ordinal);
        ModelDef? m = SceneDb.ObjModel[id.Index];
        for (int up = 0; m != null && up < 8; up++, m = m.Super)
            foreach (AnimDef a in m.Anims)
            {
                foreach (string which in (string[])["start", "loop", "done"]) names.Add(which + a.Name);
                foreach (AnimEvent e in a.Events) names.Add(e.Name);
            }
        foreach (string n in names.Order(StringComparer.Ordinal)) _call.Listen(Shell(id), n, &Heard);
        return id;
    }

    private DbId One(string model, Vector3 at = default)
    {
        DbId id = Being(model, at);
        SceneDb.ObjFlags[id.Index] |= ObjFlag.Creature;   // (as the game says once it knows what it is)
        return Listens(id);
    }
    private DbId Thing(string model, Vector3 at = default) => Listens(Make(model, at));

    /// <summary>The pose layer's two calls, which say that they came: the first puts the neck back and holds the run at half its speed, the
    /// second turns the neck, as the services do.</summary>
    private static bool Before(DbId id, float dt)
    {
        Ears.Told?.Invoke(0, $"before o{id.Index}");
        if (DbAnim.RunCount(id) > 0 && Ears.Bends) { ref float rate = ref DbAnim.RunRate(DbAnim.RunSlot(id, 0)); if (rate == 1f) rate = 0.5f; }
        if (!Ears.Was.Remove(id.Value, out Quaternion was)) return false;
        SceneDb.PartRot[PartOf(id, Neck)] = was;
        return true;
    }

    private static bool After(DbId id, float dt)
    {
        Ears.Told?.Invoke(0, $"after o{id.Index}");
        if (!Ears.Bends || SceneDb.ObjPartCount[id.Index] <= Neck) return false;
        int p = PartOf(id, Neck);
        Ears.Was[id.Value] = SceneDb.PartRot[p];
        SceneDb.PartRot[p] = new Quaternion(0.6f, 0f, 0f, 0.8f) * SceneDb.PartRot[p];
        SceneDb.TouchPart(p, Dirty.Anim);
        return true;
    }
    private const int Neck = 3;

    /// <summary>A behaviour that is not one of the engine's, whose control only says that it was called.</summary>
    private nint Sayer()
    {
        nint block = _at.Behaviour(DbBehaviorKind.Unknown, 0, -1), table = *(nint*)block;
        for (int k = 0; k < 0x100 / sizeof(nint); k++) ((nint*)table)[k] = (nint)(delegate* unmanaged<IntPtr, float, void>)&Controls;   // not-an-offset: every slot of the table
        return block;
    }

    private void Asked(DbId id, params string[] names)
    {
        foreach (string n in names)
        {
            nint run = DbAnim.GetAnimation(id, n, out float time, out float length);
            Say($"o{id.Index} {n} {(run == 0 ? "no" : "plays")} {F(time)}/{F(length)}");
        }
        Say($"o{id.Index} now {DbAnim.CurrentAnimation(id) ?? "nothing"}");
    }

    /// <summary>Is another model from here on, as a change of dress or of the body makes it.</summary>
    private void Becomes(DbId id, string to)
    {
        ModelDef m = ModelCache.Acquire(to)!;
        SceneDb.ObjModel[id.Index] = m;
        PartTree.Build(id, m); SceneDb.Touch(id, Dirty.Tree | Dirty.Xform); DbAnim.TreeChanged(id); DbAnim.ComposeFor(id);
    }

    // ---- the content ----

    private static ControllerTrack Curved(int type, int columns, float[] times, params float[] values) => new() { Type = type, Columns = columns, Bezier = true, Times = times, Values = values };
    private static AnimEvent At(float time, string name) => new() { Time = time, Name = name };
    private static NodeDef Emits(string name, int parent, string update)
        => new() { Name = name, Parent = parent, Kind = NodeKind.Emitter, Emitter = new EmitterDef { Update = update, Render = "Normal", Blend = "Normal" }, Controllers = [Keys(Ctl.EmBirthRate, 1, [0f], 2f), Keys(Ctl.EmColorStart, 3, [0f], 1f, 0.5f, 0.25f), Keys(Ctl.EmVelocity, 1, [0f], 1f)] };

    private protected override void Content(Dictionary<string, ModelDef> into)
    {
        base.Content(into);
        Bodies(into);
        if (_chapter == Tracks) foreach (ModelDef m in Shapes()) into[m.Name] = m;
    }

    /// <summary>The nodes of a body: what a creature's file has, a lamp, two emitters, and a veil that fades.</summary>
    private static NodeDef[] BodyNodes(string name)
    {
        NodeDef lamp = TileBuildCheck.Light("lamp", 0, new Vector3(0f, 0f, 2f));
        lamp.Parent = 1;
        lamp.Controllers = [Keys(Ctl.LightColor, 3, [0f], 0.2f, 0.4f, 0.6f), Keys(Ctl.LightRadius, 1, [0f], 9f), Keys(Ctl.LightMultiplier, 1, [0f], 0.75f)];
        return
        [
            Node(name, -1), Node("rootdummy", 0, z: 1f), Sheet("torso_g", 1, 0f, 0f, 0.25f, 0.5f), Node("neck_g", 2, z: 0.5f), Node("head", 3, z: 0.125f), Node("rbicep_g", 2, 0.25f, 0f, 0.375f, q: Turn(Vector3.UnitY, 0.3f)),
            Node("rforearm_g", 5, z: -0.25f), Node("rhand", 6, z: -0.25f, scale: 0.75f), Node("lhand", 2, -0.375f, 0f, -0.125f, 1.25f), Node("wings", 2, y: -0.125f, z: 0.25f, q: Turn(Vector3.UnitX, 1f)), Node("tail", 1, y: -0.25f),
            lamp, Emits("smoke", 1, "Fountain"), Emits("boom", 1, "Explosion"), Sheet("veil", 2, 0f, 0f, 0.5f, 0.5f), Node("impact", 1, z: 0.25f),
        ];
    }

    /// <summary><paramref name="a"/> with every node of it where a body has the one of its name, and those above that with no tracks: a node
    /// that is under another in the model than in the animation is not driven.</summary>
    private static AnimDef Fits(AnimDef a)
    {
        if (a.Nodes.Length == 0) return a;
        NodeDef[] body = BodyNodes(a.Nodes[0].Name);
        var nodes = new List<AnimNode> { a.Nodes[0] };
        int Of(string name)
        {
            int at = nodes.FindIndex(n => n.Name == name);
            if (at >= 0) return at;
            AnimNode? said = Array.Find(a.Nodes, n => n.Name == name);
            NodeDef? has = Array.Find(body, n => n.Name == name);
            int up = has != null ? Of(body[has.Parent].Name) : Of(a.Nodes[said!.Parent].Name);
            said ??= new AnimNode { Name = name };
            said.Parent = up;
            nodes.Add(said);
            return nodes.Count - 1;
        }
        foreach (AnimNode n in a.Nodes) Of(n.Name);
        a.Nodes = [.. nodes];
        return a;
    }

    private static void Bodies(Dictionary<string, ModelDef> into)
    {
        const byte Creature = 4;   // not-an-offset: a model class
        void Add(ModelDef m) => into[m.Name] = m;
        float s = MathF.Sqrt(0.5f);
        Quaternion a = Turn(Vector3.UnitX, 0.4f), b = Turn(Vector3.UnitZ, 0.7f), c = Turn(Vector3.UnitY, 0.2f);
        float[] Turns(params Quaternion[] of) => [.. of.SelectMany(static q => (float[])[q.X, q.Y, q.Z, q.W])];
        (string, string?, ControllerTrack[]) Root(string name) => (name, null, []);
        float[] five = [0f, 0.25f, 0.5f, 0.75f, 1f];

        ModelDef ground = Tree("pfo_base", Creature, BodyNodes("pfo_base"));
        ground.Anims =
        [
            Anim("walk", 1f, "pfo_base", [At(0f, "first"), At(0.25f, "snd_footstep"), At(0.75f, "snd_footstep"), At(0.5f, "between"), At(1f, "last")],
                Root("pfo_base"), ("rootdummy", "pfo_base", [Keys(Ctl.Position, 3, five, 0f, 0f, 1f, 0f, 0.0625f, 1.125f, 0f, 0f, 1f, 0f, -0.0625f, 0.875f, 0f, 0f, 1f)]),
                ("torso_g", "rootdummy", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], Turns(Quaternion.Identity, b, Quaternion.Identity)), Keys(Ctl.Position, 3, [0f, 0.5f, 1f], 0f, 0f, 0.25f, 0.1f, 0f, 0.3f, 0f, 0f, 0.25f)]),
                ("neck_g", "torso_g", [Keys(Ctl.Orientation, 4, five, Turns(a, b, -a, c, a))]), ("head", "neck_g", [Keys(Ctl.Orientation, 4, [0f, 0.3f, 0.6f, 1f], Turns(a, c, b, a))]),
                ("rbicep_g", "torso_g", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, s, 0f, 0f, s, 0f, 0f, 0f, 1f)]), ("rforearm_g", "rbicep_g", []), ("rhand", "rforearm_g", [Keys(Ctl.Scale, 1, [0f, 0.5f, 1f], 1f, 1.5f, 1f)]),
                ("grip", "rhand", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], Turns(a, b, a)), Keys(Ctl.Position, 3, [0f, 1f], 0f, 0f, 0f, 0.5f, 0f, 0f)]), ("finger", "grip", [Keys(Ctl.Scale, 1, [0f, 1f], 1f, 2f)]),
                ("skull", "head", [Keys(Ctl.Orientation, 4, [0f, 1f], Turns(b, c))]), ("jaw", "skull", [Keys(Ctl.Position, 3, [0f, 0.5f, 1f], 0f, 0f, 0f, 0f, 0.1f, 0f, 0f, 0f, 0f)]),
                ("smoke", "rootdummy", [Keys(Ctl.EmBirthRate, 1, [0f, 0.5f, 1f], 0f, 40f, 0f), Keys(Ctl.EmColorStart, 3, [0f, 1f], 1f, 0f, 0f, 0f, 0f, 1f)]), ("nobody", "rootdummy", [Keys(Ctl.Position, 3, [0f], 9f, 9f, 9f)])),
            Anim("run", 0.5f, "pfo_base", [At(0.125f, "snd_footstep"), At(0.375f, "snd_footstep")],
                Root("pfo_base"), ("rootdummy", "pfo_base", [Curved(Ctl.Position, 3, [0f, 0.25f, 0.5f], 0f, 0f, 1f, 0f, 0f, 0.1f, 0f, 0f, 0.2f, 0f, 0.2f, 1.2f, 0f, 0.1f, 0f, 0f, 0f, -0.1f, 0f, 0f, 1f, 0f, 0f, 0f, 0f, 0f, 0f)]),
                ("torso_g", "rootdummy", [Keys(Ctl.Orientation, 4, [0f, 0.25f], Turns(a, b))]), ("rbicep_g", "torso_g", [Keys(Ctl.Orientation, 4, [0f, 0.25f, 0.5f], Turns(b, a, b))])),
            Anim("pause", 2f, "pfo_base", [], Root("pfo_base"), ("torso_g", "pfo_base", [Keys(Ctl.Orientation, 4, [0f, 1f, 2f], Turns(Quaternion.Identity, c, Quaternion.Identity))]), ("neck_g", "torso_g", [Keys(Ctl.Orientation, 4, [0f, 2f], Turns(a, a))])),
            Anim("hit", 0.5f, "pfo_base", [At(0.25f, "hit"), At(0.25f, "blur_start"), At(0.5f, "blur_end")], Root("pfo_base"), ("rbicep_g", "pfo_base", [Keys(Ctl.Orientation, 4, [0f, 0.25f, 0.5f], 0f, 0f, 0f, 1f, 1f, 0f, 0f, 0f, 0f, 0f, 0f, 1f)]), ("wings", "pfo_base", [Keys(Ctl.Scale, 1, [0f, 0.25f], 1f, 0f)])),
            Anim("cast", 1f, "pfo_base", [At(0.5f, "cast"), At(0.9f, "detonate")], Root("pfo_base"), ("lhand", "pfo_base", [Keys(Ctl.Position, 3, [0f, 0.2f, 0.9f], 0f, 0f, 0f, 0f, 1f, 1f, 1f, 1f, 1f)]),
                ("lamp", "pfo_base", [Keys(Ctl.LightColor, 3, [0f, 0.5f, 1f], 1f, 0f, 0f, 0f, 1f, 0f, 0f, 0f, 1f), Keys(Ctl.LightRadius, 1, [0f, 1f], 4f, 12f), Keys(Ctl.LightMultiplier, 1, [0f, 0.5f, 1f], 1f, 2f, 0.5f), Keys(Ctl.LightShadowRadius, 1, [0f, 1f], 1f, 2f)]),
                ("boom", "pfo_base", [Keys(Ctl.EmBirthRate, 1, [0f, 0.89f, 0.9f], 0f, 0f, 12f), Keys(Ctl.EmDetonate, 1, [0f, 0.9f], 0f, 1f)]),
                ("veil", "pfo_base", [Keys(Ctl.Alpha, 1, [0f, 0.5f, 1f], 1f, 0f, 0.5f), Keys(Ctl.SelfIllumColor, 3, [0f, 0.5f, 1f], 0f, 0f, 0f, 1f, 1f, 1f, 0.5f, 0f, 0f), Keys(Ctl.EmFps, 4, [0f, 1f], 1f, 1f, 1f, 1f, 2f, 2f, 2f, 2f)])),
            Anim("still", 1f, "pfo_base", [], Root("pfo_base"), ("lamp", "pfo_base", [Keys(Ctl.LightColor, 3, [0f, 0.4f, 0.7f, 1f], 0.3f, 0.7f, 0.1f, 0.3f, 0.7f, 0.1f, 0.3f, 0.7f, 0.1f, 0.3f, 0.7f, 0.1f), Keys(Ctl.LightRadius, 1, [0f, 1f], 5f, 5f)]), ("veil", "pfo_base", [Keys(Ctl.Alpha, 1, [0f], 0.25f)])),
            Anim("blink", 0f, "pfo_base", [At(0f, "blinked")], Root("pfo_base"), ("head", "pfo_base", [Keys(Ctl.Scale, 1, [0f], 2f)])),
            Anim("bare", 0.25f, "pfo_base", [At(0.125f, "barely")]),
            Anim("odd", 1f, "pfo_base", [At(0.9f, "late"), At(0.1f, "early"), At(-1f, "before"), At(2f, "beyond"), At(float.NaN, "never")],
                Root("pfo_base"), ("torso_g", "pfo_base", [Keys(Ctl.Position, 3, [0f, 0.8f, 0.4f, 1f], 0f, 0f, 0f, 1f, 0f, 0f, 2f, 0f, 0f, 3f, 0f, 0f), Keys(Ctl.Orientation, 3, [0f, 1f], 0f, 0f, 0f, 1f, 1f, 1f)]), ("head", "torso_g", [Keys(Ctl.Scale, 1, [0f, 0.5f, 1f], 1f, 2f)]),
                ("neck_g", "torso_g", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 0.5f, 1f], Turns(a, b, c, a))])),
            Anim("default", 1f, "pfo_base", [At(0.5f, "defaulted")], Root("pfo_base"), ("tail", "pfo_base", [Keys(Ctl.Position, 3, [0f, 1f], 0f, 0f, 0f, 0f, 1f, 0f)])),
        ];
        AnimDef flags = Anim("wave", 1f, "pfo_base", [], Root("pfo_base"), ("veil", "pfo_base", [Keys(Ctl.Alpha, 1, [0f, 1f], 1f, 0.5f), Keys(Ctl.Position, 3, [0f, 1f], 0f, 0f, 0f, 1f, 0f, 0f)]));
        flags.Nodes[1].AnimMesh = new AnimMeshDef { SamplePeriod = 0.5f };
        ground.Anims = [.. ground.Anims.Append(flags).Select(Fits)];
        Add(ground);

        ModelDef middle = Tree("pfo_mid", Creature, BodyNodes("pfo_mid"));
        (middle.SuperName, middle.AnimScale) = ("pfo_base", 1.25f);
        middle.Anims = [Anim("run", 0.5f, "pfo_mid", [At(0.25f, "midway")], Root("pfo_mid"), ("rootdummy", "pfo_mid", [Keys(Ctl.Position, 3, [0f, 0.25f, 0.5f], 0f, 0f, 1f, 0f, 0f, 2f, 0f, 0f, 1f)]))];
        Add(middle);
        ModelDef man = Tree("pfo_man", Creature, BodyNodes("pfo_man"));
        (man.SuperName, man.AnimScale) = ("pfo_mid", 0.5f);
        Add(man);
        NodeDef[] fewer = [.. BodyNodes("pfo_small").Take(9)];
        ModelDef small = Tree("pfo_small", Creature, fewer);
        (small.SuperName, small.AnimScale) = ("pfo_mid", 2f);
        Add(small);
        ModelDef deep = Tree("pfo_deep", Creature, BodyNodes("pfo_deep"));
        deep.SuperName = "pfo_man";
        deep.Anims = [Anim("walk", 0.75f, "pfo_deep", [At(0.5f, "deeper")], Root("pfo_deep"), ("rootdummy", "pfo_deep", [Keys(Ctl.Position, 3, [0f, 0.75f], 0f, 0f, 1f, 0f, 0f, 3f)]))];
        Add(deep);
        ModelDef extra = Tree("pfo_extra", Creature, Node("pfo_extra", -1));
        extra.AnimScale = 3f;
        extra.Anims = [Fits(Anim("dance", 1f, "pfo_extra", [At(0.5f, "danced")], Root("pfo_extra"), ("rootdummy", "pfo_extra", [Keys(Ctl.Position, 3, [0f, 0.5f, 1f], 0f, 0f, 1f, 1f, 0f, 1f, 0f, 0f, 1f)]))), Fits(Anim("hit", 1f, "pfo_extra", [At(0.5f, "hit")], Root("pfo_extra"), ("head", "pfo_extra", [Keys(Ctl.Scale, 1, [0f, 1f], 1f, 4f)])))];
        Add(extra);

        Add(Tree("pfo_hand", Creature, Node("grip", -1), Sheet("finger", 0, 0f, 0f, 0.1f, 0.125f), Node("ring", 1, x: 0.05f)));
        Add(Tree("pfo_head", Creature, Node("skull", -1), Sheet("jaw", 0, 0f, 0f, 0.125f, 0.25f), Node("hair", 1, z: 0.25f)));
        Add(Tree("pfo_belt", Creature, Node("belt", -1), Node("rootdummy", 0, z: 1f), Sheet("torso_g", 1, 0f, 0f, 0.25f, 0.5f)));
        ModelDef alone = Tree("pfo_alone", Creature, Node("pfo_alone", -1), Node("rootdummy", 0, z: 1f));
        alone.AnimScale = 2f;
        Add(alone);
        Add(Tree("pfo_ring", Creature, Node("stone", -1), Node("gem", 0)));
        Add(Tree("pfo_other", Creature, Node("elsewhere", -1), Node("finger", 0)));
        ModelDef wings = Tree("pfo_wings", Creature, Node("pfo_wings", -1), Sheet("lwing", 0, 0.5f, 0f, 0f, 1f), Sheet("rwing", 0, -0.5f, 0f, 0f, 1f));
        wings.Anims = [Anim("walk", 0.8f, "pfo_wings", [At(0.4f, "flap")], Root("pfo_wings"), ("lwing", "pfo_wings", [Keys(Ctl.Orientation, 4, [0f, 0.4f, 0.8f], Turns(Quaternion.Identity, a, Quaternion.Identity))]), ("rwing", "pfo_wings", [Keys(Ctl.Orientation, 4, [0f, 0.8f], Turns(b, c))]))];
        Add(wings);
        AnimDef sways = Anim("walk", 1f, "tfo_tree", [], Root("tfo_tree"), ("crown", "tfo_tree", [Keys(Ctl.Orientation, 4, [0f, 0.5f, 1f], Turns(a, b, a))]), ("trunk", "tfo_tree", [Keys(Ctl.Position, 3, [0f, 1f], 0f, 0f, 0f, 0f, 0f, 1f)]));
        into["tfo_tree"].Anims = [sways];
        ModelDef flame = into["tfo_flame"];
        flame.Anims = [.. flame.Anims, Anim("walk", 0.5f, "tfo_flame", [At(0.25f, "flares")], Root("tfo_flame"), ("tongue", "tfo_flame", [Keys(Ctl.Scale, 1, [0f, 0.5f], 1f, 3f)]))];
    }

    // ---- every shape of a track ----

    private const int PerModel = 200;
    private const string Tracks = "every track";
    private readonly List<(string Model, string What)> _shapes = [];

    /// <summary>Models of one animation each whose nodes hold a track of every length, spacing and filling there is for one kind of part.</summary>
    private IEnumerable<ModelDef> Shapes()
    {
        _shapes.Clear();
        uint seed = 0x9E3779B9;
        float Next() { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; return (int)(seed % 2001) / 1000f - 1f; }   // not-an-offset: xorshift
        float[] Times(string kind, int n) => [.. Enumerable.Range(0, n).Select(k => kind switch
        {
            "even" => k / (float)Math.Max(1, n - 1), "uneven" => k == 0 ? 0f : MathF.Sqrt(k / (float)(n - 1)) * 0.9f, "late" => 0.3f + k * 0.2f, "same" => k < n / 2 ? 0.25f : 0.5f,
            "falling" => 1f - k * 0.3f, "hairs" => 0.5f + k * 0.000004f, "early" => -0.5f + k * 0.3f, _ => k == 1 ? float.NaN : k * 0.25f,
        })];
        ControllerTrack Shape(int type, int cols, int n, string times, string fill, bool curved)
        {
            int row = (curved ? 3 : 1) * cols;
            var v = new float[n * row];
            for (int k = 0; k < v.Length; k++) v[k] = fill == "still" ? 0.1f * (k % cols + 1) : fill == "nearly" ? 0.1f * (k % cols + 1) + k * 0.000001f : Next();
            Span<float> Key(int k) => v.AsSpan(k * row, row);
            if (fill == "ring") Key(0).CopyTo(Key(n - 1));
            if (fill == "flips") for (int k = 1; k < n; k += 2) for (int j = 0; j < row; j++) Key(k)[j] = -Key(k - 1)[j];
            if (fill == "none") Array.Clear(v);
            if (fill == "holes" && v.Length > 1) v[v.Length / 2] = float.NaN;
            if (fill == "huge" && v.Length > 1) v[v.Length / 2] = 1e30f;
            if (fill == "short") v = v[..^1];
            return new ControllerTrack { Type = type, Columns = cols, Bezier = curved, Times = Times(times, n), Values = v };
        }
        string[] times = ["even", "uneven", "late", "same", "falling", "hairs", "early", "holed"], fills = ["any", "ring", "still", "nearly", "flips", "none", "holes", "huge", "short"];
        (NodeKind Kind, string Name, (int Type, int Cols)[] Of, int[] Lengths, string[] Times)[] kinds =
        [
            (NodeKind.Dummy, "place", [(Ctl.Position, 3)], [1, 2, 3, 4, 7], times), (NodeKind.Dummy, "turn", [(Ctl.Orientation, 4)], [1, 2, 3, 4, 7], times), (NodeKind.Dummy, "size", [(Ctl.Scale, 1)], [1, 2, 3, 7], times),
            (NodeKind.Dummy, "wide", [(Ctl.Position, 4), (Ctl.Position, 1), (Ctl.Orientation, 3), (Ctl.Orientation, 5), (Ctl.Scale, 3), (Ctl.SelfIllumColor, 3), (Ctl.Position, 0)], [1, 2, 3], ["even"]),
            (NodeKind.TriMesh, "mesh", [(Ctl.Alpha, 1), (Ctl.SelfIllumColor, 3), (Ctl.LightRadius, 1)], [1, 2, 3], ["even", "late", "holed"]),
            (NodeKind.Light, "light", [(Ctl.LightColor, 3), (Ctl.LightRadius, 1), (Ctl.LightMultiplier, 1), (Ctl.LightVerticalDisplacement, 1)], [1, 2, 3], ["even", "late", "holed"]),
            (NodeKind.Emitter, "emitter", [(Ctl.EmBirthRate, 1), (Ctl.EmColorEnd, 3), (Ctl.EmVelocity, 1), (Ctl.EmP2PBezier2, 4), (Ctl.EmSizeMid, 1), (Ctl.EmGrav, 2)], [1, 2, 3], ["even", "late", "holed"]),
        ];
        foreach (var kind in kinds)
        {
            var of = new List<(string What, ControllerTrack Track)>();
            foreach ((int type, int cols) in kind.Of)
                foreach (int n in kind.Lengths)
                    foreach (string t in kind.Times)
                        foreach (string fill in fills)
                            foreach (bool curved in (bool[])[false, true])
                            {
                                if (n == 1 && (t != "even" || fill is not ("any" or "short" or "holes")) || (fill == "short" && cols == 0) || (curved && type == Ctl.Orientation && t is not ("even" or "same"))) continue;
                                of.Add(($"{type}x{cols} {n} {t} {fill}{(curved ? " curved" : "")}", Shape(type, cols, n, t, fill, curved)));
                            }
            for (int from = 0; from < of.Count; from += PerModel)
            {
                var part = of.Skip(from).Take(PerModel).ToList();
                string name = $"pfo_{kind.Name}{from / PerModel}";
                var nodes = new List<NodeDef> { Node(name, -1) };
                for (int k = 0; k < part.Count; k++)
                {
                    NodeDef one = kind.Kind switch { NodeKind.TriMesh => Sheet($"n{k}", 0, 0f, 0f, 0f, 0.5f), NodeKind.Light => TileBuildCheck.Light($"n{k}", 0, default), NodeKind.Emitter => Emits($"n{k}", 0, k % 2 == 0 ? "Fountain" : "Explosion"), _ => Node($"n{k}", 0, 0.5f, 0.25f, 0.125f) };
                    one.Parent = 0;
                    nodes.Add(one);
                    _shapes.Add((name, part[k].What));
                }
                ModelDef m = Tree(name, 8, [.. nodes]);   // not-an-offset: a thing
                m.Anims = [Anim("all", 1f, name, [], [(name, null, []), .. part.Select((p, k) => ($"n{k}", (string?)name, (ControllerTrack[])[p.Track]))])];
                yield return m;
            }
        }
    }
}
