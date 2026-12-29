using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// What a frame of the emitters takes of C#. One call does the walk and the step (<c>cx_core::alloy::sims::emitters</c>); it comes back in the
/// middle only where Rust cannot go on: a blast stirs the air, the ground is asked about, a texture is taken, an object is made.
/// </summary>
internal static unsafe partial class EmitterSim
{
    private static int _gustRefused;

    private static void Walk(DbId scene, float dt, bool steps, bool animates, int only = 0)
    {
        FrameIn f = Terms(dt, steps, animates);
        (f.Scene, f.Only) = (scene.Value, (uint)only);
        (f.Air, f.Mist, f.Dust) = (AirScene.On(), GroundMist.Takes, Weather.SuppressesVanillaFootDust);
        f.Culls = FrameInputs.HasCamera && FrameInputs.HasPerspective;
        (f.Fwd, f.Fovy, f.Aspect, f.Near, f.Far) = (FrameInputs.SceneCamFwd, FrameInputs.CamFovy, FrameInputs.CamAspect, FrameInputs.CamNear, FrameInputs.CamFar);
        for (Halt why; (why = Call(ref f, null, 0)) != Halt.Done; f.Again = true)
        {
            if (why == Halt.Blast) Fire(_sim.V.Blast);
            else if (why == Halt.Casts) Land();
            else if (why == Halt.Pictures) Take();
            else Make();
        }
        if (_sim.V.DeedsN != 0) Make();
    }

    /// <summary>A frame's own terms, but for the wind and the air, which change in the middle of it.</summary>
    private static FrameIn Terms(float dt, bool steps, bool animates) => new()
    {
        Frame = _frame, Dt = dt, Steps = steps, Animates = animates, HasEye = FrameInputs.HasCamera, Eye = FrameInputs.HasCamera ? FrameInputs.CameraPos : default,
        Stirs = WorldImpulses.Enabled.V, Strength = WorldImpulses.Strength.V, Gain = WorldImpulses.ParticleGain,
    };

    /// <summary>One call: of the walk, or for the <paramref name="n"/> emitters of <paramref name="asks"/> alone. What it says is heard before
    /// it is gone on with.</summary>
    private static Halt Call(ref FrameIn f, Ask* asks, int n)
    {
        var wind = new AlloyWind.Blowing();
        (f.Wind, f.FieldN, f.SourcesN, f.T, f.MaxYaw, f.MaxPitch, f.Base) = (AlloyWind.Owned, wind.A.Length, wind.Sources.Length, wind.T, wind.MaxYaw, wind.MaxPitch, wind.Base);
        Halt why;
        fixed (float* fieldA = wind.A, fieldB = wind.B)
        fixed (RustP18WindSourceRec* sources = wind.Sources)
        fixed (RustP17AcImpCore* air = &WorldImpulses.Field)
        fixed (FrameIn* at = &f)
        fixed (View* v = &_sim.V)
        {
            f.FieldA = fieldA;
            f.FieldB = fieldB;
            f.Sources = sources;
            why = asks == null ? cxrs_emitter_sim_walk(_sim.Handle, at, air, v) : cxrs_emitter_sim_run(_sim.Handle, at, air, asks, n, v);
        }
        Hear();
        for (int i = 0; i < _sim.V.SourcesN; i++) GroundMist.TrySource(_sim.V.Sources[i].At, _sim.V.Sources[i].Reach);
        for (int i = 0; i < _sim.V.WakesN; i++) AirScene.OnProjectileWake(_sim.V.Wakes[i].Was, _sim.V.Wakes[i].Now);
        for (int i = 0; i < _sim.V.LinesN; i++) Say(in _sim.V.Lines[i]);
        return why;
    }

    /// <summary>A detonation moves the air before its own particles are born. What flies stirs no more than a gust.</summary>
    private static void Fire(in Blast b)
    {
        // There is no engine Scene to reach the WindManager through, so the gust goes into CX's own list, with the strength
        // ExplosionEmitter::Update @0x4b259e pins at 1.0.
        if (AlloyWind.Owned) AlloyWind.AddGust(b.At, b.Strength, b.Length, 1f);
        else _gustRefused++;
        if (b.Projectile) return;
        GroundMist.Blast(b.At, b.Strength);
        WorldImpulses.Blast(b.At, b.Strength, b.Tint, b.Glow, strength: 1f, sourceObj: b.Obj, sourceModel: b.Model);
        AirScene.OnBlast(b.At, b.Strength);
    }

    /// <summary>Where the ground cuts the ways of the particles that bounce: static walkmesh geometry alone, as
    /// <c>PartEmitter::moveParticleStandard</c> asks (Linux @0x5afa90, Windows RVA 0x68010).</summary>
    private static void Land()
    {
        for (int i = 0; i < _sim.V.CastsN; i++)
        {
            ref Cast c = ref _sim.V.Casts[i];
            c.Hit = HitTest.CastBounce(new DbId(c.Scene), c.Was, c.End, HitTest.GroundPlane && !c.Chunk, out HitResult hit);
            if (c.Hit) (c.Point, c.Normal) = (hit.Point, hit.Normal);
        }
    }

    /// <summary>The textures of the emitters that open, burst or draw in this frame and have none yet.</summary>
    private static void Take()
    {
        for (int i = 0; i < _sim.V.PicturesN; i++) _sim.V.Pictures[i].Tex = AcquireOf(_sim.V.Pictures[i].Part);
    }

    /// <summary>The objects chunk emitters throw are made, moved, and taken out of the scene again.</summary>
    /// <param name="named">For checks: the model of the objects, whatever the part's says.</param>
    private static void Make(string? named = null)
    {
        // Rust's lists stay where they are: nothing below calls the simulation but to forget a part, which moves none of them
        View v = _sim.V;
        for (int i = 0; i < v.DeedsN; i++)
        {
            ref Deed d = ref v.Deeds[i];
            DbId id = new(d.Obj), scene = new(d.Scene);
            switch (d.What)
            {
                case Doing.TakeOut: DbInputs.ChunkScene?.Invoke(id, default); break;
                case Doing.Begin: DbInputs.InitChunk(id, scene, d.Scale); break;
                case Doing.PutIn: DbInputs.ChunkScene?.Invoke(id, scene); break;
                case Doing.Move: DbInputs.ChunkPlace?.Invoke(id, d.At, Turn(in d), d.Turns); break;
                default: Spawn(in v, ref d, scene, named); break;
            }
        }

        static void Spawn(in View v, ref Deed d, DbId scene, string? named)
        {
            string? name = named ?? (SceneDb.PartModel[d.Part] is { } m && (uint)SceneDb.PartNode[d.Part] < (uint)m.Nodes.Length ? m.Nodes[SceneDb.PartNode[d.Part]].Emitter?.ChunkName : null);
            DbId id = string.IsNullOrEmpty(name) ? default : DbInputs.SpawnChunk(scene, name, Matrix4x4.CreateFromQuaternion(Turn(in d)) * Matrix4x4.CreateTranslation(d.At));
            if (id.IsNull) { _chunkRefused++; return; }
            _chunkSpawned++;
            v.Thrown[id.Index] = id.Value;
            (v.ChunkObj[d.Rec], v.ChunkFlags[d.Rec]) = (id.Value, ChunkInScene);
            if (v.Slots[d.Slot].Part == d.Part) v.Slots[d.Slot].ChunkActive = true;
            // ChunkyParticle::initialize (Linux @0x5abed0, Windows RVA 0x663d0): Fountain and Explosion
            // initialize every born chunk with ScaleObject(scale, 0) and PlayAnimation("impact", 1.0f,
            // FadeOut, 0.0f); SingleEmitter constructs ChunkyParticle without calling initialize.
            // ExplosionEmitter::Update passes 1.0f on its recycle branch in vanilla, while
            // FountainEmitter::Update passes the owner's adjusted scale on both fresh and recycled births.
            // Applying scale uniformly avoids shrinking later bursts on scaled explosion emitters.
            if (d.Begins) DbInputs.InitChunk(id, scene, d.Scale);
        }

        // RenderNothing's spin: axis Particle+0x4c, half-angle roll/2 -- CreateFromAxisAngle's own form.
        static Quaternion Turn(in Deed d)
            => d.Turns && d.Axis.LengthSquared() > 1e-12f ? Quaternion.CreateFromAxisAngle(Vector3.Normalize(d.Axis), d.Roll) : Quaternion.Identity;
    }

    // ---- what the walk says ----

    /// <summary>What became of an emitter, by <c>emitters::verdict</c>.</summary>
    private static readonly string[] _verdicts = ["disabled", "no-scene", "other-scene", "no-def", "culled", "faded", "rate0", "empty", "live", "no-texture"];

    /// <summary>One line of the walk. The census names each (model node, verdict) once, so that an emitter that appears LATER -- a torch equipped
    /// into a hand, a VFX played on a creature -- still leaves a line after the first few emitters of the session were told of whole: "no
    /// flames" has a different fix for each of mode, birth rate, lifespan and texture, and no counter can tell them apart.</summary>
    private static void Say(in Line l)
    {
        if (l.What == Told.Plain) { NoteNoTexture(l.Tex, l.Part); return; }
        if (_log == null) return;
        ModelDef? m = SceneDb.PartModel[l.Part];
        int n = SceneDb.PartNode[l.Part];
        NodeDef? node = m != null && (uint)n < (uint)m.Nodes.Length ? m.Nodes[n] : null;
        switch (l.What)
        {
            case Told.Census:
                _log.Info($"EmitterSim: [db census] {m?.Name ?? "?"}/{node?.Name ?? "?"} part={l.Part} obj={l.Obj} -> {_verdicts[l.Verdict]}");
                if (l.Numbers)
                    _log.Info($"EmitterSim: [db census] ...rate={l.Rate:F2} life={l.Life:F2} mode={l.Mode} "
                            + $"type={l.Kind} size={l.Size:F2} alpha={l.AlphaStart:F2}->{l.AlphaEnd:F2} "
                            + $"vel={l.Velocity:F2} faded={l.Faded} loop={l.Looped} chunk={l.Chunk} trail={l.Trail} "
                            + $"keyed={(l.Driven ? 1 : 0)} at=({l.At.X:F1},{l.At.Y:F1},{l.At.Z:F1})");
                break;
            case Told.Whole:
                _log.Info($"EmitterSim: [db] {m?.Name ?? "?"}/{node?.Name ?? "?"} part={l.Part} obj={l.Obj} "
                        + $"mode={l.Mode} type={l.Kind} blend={node?.Emitter?.BlendType ?? 0} rate={l.Rate:F2} life={l.Life:F2} "
                        + $"vel={l.Velocity:F2} size={l.Size:F2} tex=\"{node?.Emitter?.Texture ?? ""}\" r={l.Radius:F2} "
                        + $"at=({l.At.X:F1},{l.At.Y:F1},{l.At.Z:F1}) d={l.Away:F1} inview={l.InView} "
                        + $"target={(l.Aims ? $"({l.Target.X:F1},{l.Target.Y:F1},{l.Target.Z:F1})" : "NONE")}");
                break;
            default: SaySkipped(in l, m); break;
        }
    }

    /// <summary>An object the per-view scene filter drops, with the attachment chain it hangs from and every hop's scene. The count alone
    /// cannot say whether a dropped emitter is the game's unattached prototype stock or a VFX whose scene never propagated down an attach
    /// chain; the chain says which.</summary>
    private static void SaySkipped(in Line l, ModelDef? m)
    {
        string chain = "";
        DbId at = new(l.Obj);
        for (int hop = 0; hop < 6 && SceneDb.Objects.Valid(at); hop++)
        {
            chain += $" <- {SceneDb.ObjSeamModelName[at.Index] ?? "?"}#{at.Value}"
                   + $"[scene={SceneDb.ObjScene[at.Index].Value}]";
            DbId up = SceneDb.ObjAttachTo[at.Index];
            if (up.IsNull || up.Value == at.Value) break;
            at = up;
        }
        _log?.Info($"EmitterSim: [db skip] {m?.Name ?? "?"} part={l.Part} walkscene={l.Scene}{chain}");
    }
}
