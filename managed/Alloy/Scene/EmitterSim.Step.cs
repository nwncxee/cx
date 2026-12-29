using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// The step of the emitters the walk decided on. What they are asked for is queued (<see cref="Queue"/>) and stepped in one call
/// (<see cref="Settle"/>), in the walk's order; what follows of it here -- the texture, the objects of chunks, the lines of the log -- is
/// done after it, in the same order.
/// </summary>
internal static unsafe partial class EmitterSim
{
    /// <summary>What is kept here of an emitter that was asked for.</summary>
    private struct Aside
    {
        public EmitterPre Pre;
        public DbId Scene;
        public float Glow;
    }

    /// <summary>The emitters of a walk that were asked for and not yet stepped.</summary>
    private sealed class AskState
    {
        public Ask[] Of = new Ask[InitialEmitters];
        public Aside[] With = new Aside[InitialEmitters];
        /// <summary>How many there are, how many of them throw objects, and up to where <see cref="With"/> holds models.</summary>
        public int N, Chunks, High;
        /// <summary>This frame's step, and whether time goes on in it and the scene lets its emitters move.</summary>
        public float Dt;
        public bool Steps, Animates;
        /// <summary>No call was made in this walk yet; one is being made.</summary>
        public bool First, Busy;
        /// <summary>For <c>EmitterOracle</c> alone, who has every ask of a frame in it: the step may begin before the walk is done.</summary>
        public System.Collections.Generic.List<Ask>? Told;

        public void Clear()
        {
            Array.Clear(With, 0, High);
            (N, Chunks, High) = (0, 0, 0);
        }
    }
    private static readonly AskState _asks = new();

    private static void Begin(float dt, bool steps, bool animates)
    {
        AskState a = _asks;
        (a.N, a.Chunks, a.First, a.Busy, a.Dt, a.Steps, a.Animates) = (0, 0, true, false, dt, steps, animates);
    }

    /// <summary>The emitter of <paramref name="pre"/> is to be stepped, whose slot is <paramref name="had"/>, below 0 for none.</summary>
    private static void Queue(in EmitterPre pre, in Emitter e, int had)
    {
        AskState s = _asks;
        if (s.N == s.Of.Length)
        {
            Array.Resize(ref s.Of, s.N * 2);
            Array.Resize(ref s.With, s.N * 2);
        }
        int k = s.N++;
        s.High = Math.Max(s.High, s.N);
        ref Ask a = ref s.Of[k];
        ref Aside w = ref s.With[k];
        w = new Aside { Pre = pre, Scene = e.Scene };
        Fill(ref a, in e, pre.Model);
        a.PartGen = SceneDb.Parts.IdAt(pre.Part).Gen;
        bool steps = s.Steps && s.Animates;
        if (a.Chunk) s.Chunks++;
        else Pictured(ref a, in pre, in e, had, steps);
        if (!steps || e.Mode != ModeExplosion || e.WindStrength == 0f) return;
        // What it throws makes no difference to the air: objects or sprites.
        a.OnCreature = IsOnCreature(pre.Part);
        a.Projectile = pre.Model.Name.StartsWith("vpr_", StringComparison.OrdinalIgnoreCase);
        a.Tint = BlastTint(pre.Model, in e, out w.Glow);
    }

    /// <summary>What only an emitter of sprites is asked with: its texture, and whether the fog or the dust of steps takes its place.</summary>
    private static void Pictured(ref Ask a, in EmitterPre pre, in Emitter e, int had, bool steps)
    {
        bool opens = had < 0 || !_tab[had].Opened;
        uint tex = had < 0 ? 0 : _tab[had].Tex;
        if (steps) a.Taken = (AirScene.On() && Mist(pre.Part, in e)) || (Weather.SuppressesVanillaFootDust && Weather.IsVanillaFootDustModel(pre.Model.Name));
        bool bursts = steps && !a.Taken && e.Mode == ModeExplosion && e.Detonate && (int)e.BirthRate > 0 && (opens || _tab[had].Mut.ModeClock < 1f);
        // The decode of the picture starts as soon as the slot opens rather than after the first spawn.
        if (tex == 0 && (opens || bursts)) tex = a.Tex = AcquireOf(pre.Part);
        if (!bursts) return;
        var id = new TexId(tex);
        a.TexPending = !id.IsNull && TexRegistry.StateOf(id) == TexState.Loading && !TexRegistry.TryDrawable(id, out _, out _);
    }

    /// <summary>What <paramref name="e"/> says of an emitter, as the step reads it.</summary>
    private static void Fill(ref Ask a, in Emitter e, ModelDef? model)
    {
        a = default;
        a.Part = e.Part;
        (a.Obj, a.Gen) = (e.Obj.Value, e.Obj.Gen);
        a.Model = ImpulseModel(model);
        (a.Flags, a.Mode, a.Kind, a.Order) = (e.Flags, e.Mode, e.Type, e.RenderOrder);
        (a.Chunk, a.Looped, a.Trail) = (e.Chunk, e.Loop, e.Trail);
        (a.HasOwner, a.HasTarget, a.HasScene) = (e.HasOwner, e.HasTarget, !e.Scene.IsNull);
        (a.Faded, a.Detonate) = (e.Faded, e.Detonate);
        (a.ConeCap, a.WindStrength, a.BirthRate, a.Life) = (e.ConeCap, e.WindStrength, e.BirthRate, e.Life);
        (a.Velocity, a.RandVel, a.Spread, a.Spin) = (e.Velocity, e.RandVel, e.Spread, e.Spin);
        (a.Gravity, a.Bounce, a.CombineTime, a.Drag) = (e.Gravity, e.Bounce, e.CombineTime, e.P2pDrag);
        (a.Pull, a.Bezier2, a.Bezier3, a.DeadSpace) = (e.P2pGrav, e.Bezier2, e.Bezier3, e.DeadSpace);
        (a.SpawnX, a.SpawnY, a.BlurLength, a.BoltDelay) = (e.SpawnX, e.SpawnY, e.BlurLength, e.BoltDelay);
        (a.BoltRadius, a.ZigZag, a.FrameStart, a.FrameEnd) = (e.BoltRadius, e.ZigZag, e.FrameStart, e.FrameEnd);
        (a.SizeStart, a.Scale, a.PartScale) = (e.SizeStartX, e.Scale, e.PartScale);
        (a.WorldPos, a.WorldRot) = (e.WorldPos, e.WorldRot);
        (a.OwnerPos, a.OwnerRot) = (e.OwnerPos, e.OwnerRot);
        (a.TargetPos, a.TargetRot) = (e.TargetPos, e.TargetRot);
    }

    /// <summary>The number of a model's name by which a blast spares the smoke it came with, asked for once a name.</summary>
    private static uint ImpulseModel(ModelDef? m)
    {
        if (m == null) return 0;
        if (!ReferenceEquals(m.ImpulseOf, m.Name)) (m.ImpulseHash, m.ImpulseOf) = (WorldImpulses.ModelHash(m.Name), m.Name);
        return m.ImpulseHash;
    }

    /// <summary>Steps what is queued. The walk does so once at its end (<paramref name="last"/>); before it only where what comes next hangs
    /// on it: an emitter on an object that one of them throws, and a line of the log.</summary>
    private static void Settle(bool last = false)
    {
        AskState a = _asks;
        if (a.Busy || (a.N == 0 && !last)) return;
        if (a.N == 0 && a.First)
        {
            fixed (View* v = &_sim.V) cxrs_emitter_sim_rest(_sim.Handle, _frame, (byte)(a.Steps ? 1 : 0), v);
            Hear();
            return;
        }
        a.Busy = true;
        try
        {
            int n = a.N;
            (a.N, a.Chunks) = (0, 0);
            a.Told?.AddRange(a.Of.AsSpan(0, n));
            StepAsked(n, last);
            for (int i = 0; i < n; i++) After(i);
        }
        finally { a.Busy = false; }
    }

    /// <summary>The first <paramref name="n"/> asks are stepped. Rust comes back in the middle where only C# can go on: for a blast, and for
    /// what the particles that bounce have hit.</summary>
    private static void StepAsked(int n, bool last)
    {
        for (bool again = false; ; again = true)
        {
            switch (Call(n, last, again))
            {
                case Halt.Blast: Fire(_sim.V.Blast); break;
                case Halt.Casts: Land(); break;
                default: return;
            }
        }
    }

    private static Halt Call(int n, bool last, bool again)
    {
        AskState a = _asks;
        var wind = new AlloyWind.Blowing();
        FrameIn f = new()
        {
            Frame = _frame, Dt = a.Dt, Steps = a.Steps, Animates = a.Animates, First = a.First, Last = last, Again = again, HasEye = _hasEye, Eye = _eye,
            Wind = AlloyWind.Owned, FieldN = wind.A.Length, SourcesN = wind.Sources.Length, T = wind.T, MaxYaw = wind.MaxYaw, MaxPitch = wind.MaxPitch, Base = wind.Base,
            Stirs = WorldImpulses.Enabled.V, Strength = WorldImpulses.Strength.V, Gain = WorldImpulses.ParticleGain,
        };
        a.First = false;
        Halt why;
        fixed (float* fieldA = wind.A, fieldB = wind.B)
        fixed (RustP18WindSourceRec* sources = wind.Sources)
        fixed (RustP17AcImpCore* air = &WorldImpulses.Field)
        fixed (Ask* asks = a.Of)
        fixed (View* v = &_sim.V)
        {
            f.FieldA = fieldA;
            f.FieldB = fieldB;
            f.Sources = sources;
            why = cxrs_emitter_sim_run(_sim.Handle, &f, air, asks, n, v);
        }
        Hear();
        for (int i = 0; i < _sim.V.WakesN; i++) AirScene.OnProjectileWake(_sim.V.Wakes[i].Was, _sim.V.Wakes[i].Now);
        return why;
    }

    /// <summary>A detonation moves the air before its own particles are born. What flies stirs no more than a gust.</summary>
    private static void Fire(in Blast b)
    {
        ref Ask a = ref _asks.Of[b.Ask];
        ref Aside w = ref _asks.With[b.Ask];
        // There is no engine Scene to reach the WindManager through, so the gust goes into CX's own list, with the strength
        // ExplosionEmitter::Update @0x4b259e pins at 1.0.
        if (AlloyWind.Owned) AlloyWind.AddGust(b.At, a.WindStrength, w.Pre.Def?.BlastLength ?? 0f, 1f);
        else _gustRefused++;
        if (b.Projectile) return;
        GroundMist.Blast(b.At, a.WindStrength);
        WorldImpulses.Blast(b.At, a.WindStrength, a.Tint, w.Glow, strength: 1f, sourceObj: a.Obj, sourceModel: a.Model);
        AirScene.OnBlast(b.At, a.WindStrength);
    }

    private static int _gustRefused;

    /// <summary>Where the ground cuts the ways of the particles that bounce: static walkmesh geometry alone, as
    /// <c>PartEmitter::moveParticleStandard</c> asks (Linux @0x5afa90, Windows RVA 0x68010).</summary>
    private static void Land()
    {
        for (int i = 0; i < _sim.V.CastsN; i++)
        {
            ref Cast c = ref _sim.V.Casts[i];
            c.Hit = HitTest.CastBounce(_asks.With[c.Ask].Scene, c.Was, c.End, HitTest.GroundPlane && !_asks.Of[c.Ask].Chunk, out HitResult hit);
            if (c.Hit) (c.Point, c.Normal) = (hit.Point, hit.Normal);
        }
    }

    /// <summary>What follows of the step of ask <paramref name="i"/>.</summary>
    private static void After(int i)
    {
        AskState s = _asks;
        ref Ask a = ref s.Of[i];
        ref Aside w = ref s.With[i];
        Answer r = _sim.V.Answers[i];
        int part = a.Part;
        // A wish that waits for the texture is kept, which also keeps the emitter awake.
        if (r.Asked != Wish.AsItIs) SceneDb.PartDetonate[part] = (byte)(r.Asked == Wish.Kept ? 1 : 0);
        if (r.Slot < 0) return;
        ref Slot slot = ref _tab[r.Slot];
        if (slot.Chunk)
        {
            ChunkSync(ref slot, w.Pre.Def.ChunkName, w.Scene, a.Spin, a.Scale);
            _chunk++;
            return;
        }
        if (slot.Live <= 0)
        {
            if (Census(part, r.Faded ? "faded" : r.Rate0 ? "rate0" : "empty")) Params(in w.Pre);
            if (s.Steps && s.Animates && !r.Faded && !r.Rate0) _idle++;
            return;
        }
        // The pass declines an emitter whose texture is not drawable, so "live" is only said once it is.
        bool drawable = TexNameOf(ref slot) != 0;
        if (Census(part, drawable ? "live" : "no-texture")) Params(in w.Pre);
        if (!drawable) NoteNoTexture(ref slot);

        static void Params(in EmitterPre pre)
        {
            int aimed = DbTargets;
            Emitter e = default;
            FillDbFromPre(in pre, ref e);
            DbTargets = aimed;
            CensusParams(in e);
        }
    }

    /// <summary>Does the fog take this emitter as ground mist this frame? Static model/node matching is cached on
    /// <see cref="EmitterDef"/>; per-instance floor/capacity acceptance runs each frame so overflow or sunken emitters
    /// fall back to vanilla sprites without poisoning the shared definition cache.</summary>
    private static bool Mist(int part, in Emitter e)
    {
        ModelDef m = SceneDb.PartModel[part]!;
        NodeDef nd = m.Nodes[SceneDb.PartNode[part]];
        EmitterDef? d = nd.Emitter;
        if (d != null)
        {
            if (!d.TryGetKnownMist(m, nd.Name, out bool isMist))
            {
                isMist = MistEmitters.Matches(m.Name, nd.Name);
                d.RememberMist(m, nd.Name, isMist);
            }
            return isMist && MistEmitters.TakeMatched(e.WorldPos, e.ViewRadius);
        }
        return MistEmitters.Take(m.Name, nd.Name, e.WorldPos, e.ViewRadius);
    }

    /// <summary>True when <paramref name="part"/> belongs to a creature or an attachment riding one (such as a VFX hat or headmodel).</summary>
    private static bool IsOnCreature(int part)
    {
        if ((uint)part >= (uint)SceneDb.MaxParts) return false;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return false;
        int o = obj.Index;
        if ((SceneDb.ObjFlags[o] & ObjFlag.Creature) != 0) return true;
        DbId root = SceneDb.ObjRunRoot[o];
        if (SceneDb.Objects.Valid(root) && (SceneDb.ObjFlags[root.Index] & ObjFlag.Creature) != 0) return true;
        DbId rider = SceneDb.RiderParent(o);
        return SceneDb.Objects.Valid(rider) && (SceneDb.ObjFlags[rider.Index] & ObjFlag.Creature) != 0;
    }

    /// <summary>Infer an elemental scatter tint from the VFX model's light, this emitter's start colour, or a sibling
    /// emitter node. Hot: allocates nothing.</summary>
    private static Vector3 BlastTint(ModelDef? model, in Emitter e, out float glowScale)
    {
        if (model != null)
        {
            NodeDef[] nodes = model.Nodes;
            for (int i = 0; i < nodes.Length; i++)
            {
                NodeDef nd = nodes[i];
                if (nd.Kind != NodeKind.Light) continue;
                ControllerTrack? lc = nd.Controller(Ctl.LightColor);
                if (lc != null && lc.Values.Length >= 3)
                {
                    var col = new Vector3(lc.Values[0], lc.Values[1], lc.Values[2]);
                    if (MathF.Max(col.X, MathF.Max(col.Y, col.Z)) > 0.12f)
                    {
                        glowScale = 1f;
                        return col;
                    }
                }
            }
        }
        float emMax = MathF.Max(e.ColorStart.X, MathF.Max(e.ColorStart.Y, e.ColorStart.Z));
        float emMin = MathF.Min(e.ColorStart.X, MathF.Min(e.ColorStart.Y, e.ColorStart.Z));
        if (emMax > 0.12f && emMax - emMin > 0.08f)
        {
            glowScale = 1f;
            return e.ColorStart;
        }
        if (model != null)
        {
            NodeDef[] nodes = model.Nodes;
            for (int i = 0; i < nodes.Length; i++)
            {
                NodeDef nd = nodes[i];
                if (nd.Kind != NodeKind.Emitter) continue;
                ControllerTrack? ec = nd.Controller(Ctl.EmColorStart);
                if (ec != null && ec.Values.Length >= 3)
                {
                    var col = new Vector3(ec.Values[0], ec.Values[1], ec.Values[2]);
                    float cMax = MathF.Max(col.X, MathF.Max(col.Y, col.Z));
                    float cMin = MathF.Min(col.X, MathF.Min(col.Y, col.Z));
                    if (cMax > 0.12f && cMax - cMin > 0.08f)
                    {
                        glowScale = 0.9f;
                        return col;
                    }
                }
            }
        }
        glowScale = 0.25f;
        return default;
    }
}
