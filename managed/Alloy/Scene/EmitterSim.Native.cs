using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>What Rust has of the simulation (<c>cx_core::alloy::sims::emitters</c>): the slots, the blocks and the particles, which are
/// read where they lie, and the one call a frame that steps them.</summary>
internal static unsafe partial class EmitterSim
{
    /// <summary>One tracked emitter. The mode, the mover and the chunk verdict are the node's and never change, so they are resolved once,
    /// when the slot is taken.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Slot
    {
        /// <summary>The database part this slot belongs to, below 0 for a free slot, and the part's generation: a row the
        /// database gave away again is a different emitter.</summary>
        public int Index, Part;
        /// <inheritdoc cref="Part"/>
        public uint Gen;
        /// <summary>What the emitter keeps from one step to the next.</summary>
        public EmitMut Mut;
        /// <summary>The emitter's texture, held while the slot is, and the seconds a burst has waited for it
        /// (<c>EMIT_EXPLOSION_TEX_WAIT_MAX</c>).</summary>
        public uint Tex;
        /// <inheritdoc cref="Tex"/>
        public float TexWait;
        /// <summary>Its block: so many entries of <see cref="View.Index"/> from here on, the first <see cref="Live"/> of them live and in
        /// the order they were born.</summary>
        public int Base, Cap, Live, Mode, Mover;
        /// <summary>The frame it was last stepped or looked at.</summary>
        public int Seen;
        /// <summary>What the drawing is sorted by: the squared distance to the camera, then, of one object's, the model's order.</summary>
        public float Dist;
        /// <summary>The state of its own chance.</summary>
        public uint Rng;
        /// <inheritdoc cref="Dist"/>
        public ulong Gob;
        /// <inheritdoc cref="Dist"/>
        public short Order;
        /// <summary>Whether it was resolved, and whether it throws objects: of those whether any is in the scene.</summary>
        public bool Opened, Chunk, ChunkActive;
    }

    /// <summary>An emitter to step: what was read for it this frame.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Ask
    {
        public int Part;
        /// <summary>The object, the generation of the part and that of the object, the texture taken for a slot that has none, and the
        /// number of the model's name.</summary>
        public uint Obj, PartGen, Gen, Tex, Model;
        public int Flags, Mode, Kind;
        public short Order;
        public bool Chunk, Looped, Trail, HasOwner, HasTarget, HasScene, Faded, Detonate, TexPending, Taken, OnCreature, Projectile;
        public float ConeCap, WindStrength, BirthRate, Life, Velocity, RandVel, Spread, Spin, Gravity, Bounce, CombineTime, Drag, Pull, Bezier2, Bezier3, DeadSpace,
                     SpawnX, SpawnY, BlurLength, BoltDelay, BoltRadius, ZigZag, FrameStart, FrameEnd, SizeStart, Scale, PartScale;
        public Vector3 WorldPos;
        public Quat WorldRot;
        public Vector3 OwnerPos;
        public Quat OwnerRot;
        public Vector3 TargetPos;
        public Quat TargetRot;
        public Vector3 Tint;
    }

    /// <summary>What becomes of a wish to go off.</summary>
    private enum Wish : byte { AsItIs, Kept, Done }

    [StructLayout(LayoutKind.Sequential)]
    private struct Answer
    {
        public int Slot;
        public bool Faded, Rate0;
        public Wish Asked;
        public byte Pad;
    }

    /// <summary>A particle's way, and where the ground cuts it.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Cast
    {
        public int Ask, Rec;
        public Vector3 Was, End, Point, Normal;
        public bool Hit;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct Wake { public Vector3 Was, Now; }

    [StructLayout(LayoutKind.Sequential)]
    private struct Blast
    {
        public int Ask;
        public Vector3 At;
        public bool Projectile;
    }

    /// <summary>The counts of a period.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct Tell
    {
        public int Emitters, Particles, Born, Died, NoTarget, Capped, CapPeak, CapLost, Reclaimed, Full, Faded, Rate0, Held, NoWind, Casts, Hits, Landed, Astray;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct View
    {
        public Slot* Slots;
        /// <summary>By entry the record it says, plus one.</summary>
        public uint* Index;
        /// <summary>Laid out as the engine's particles.</summary>
        public ParticleList.Record* Records;
        /// <summary>By part its slot, plus one.</summary>
        public uint* SlotOf;
        /// <summary>By record the object of a chunk and what is known of it, for the first <see cref="ChunkN"/>.</summary>
        public uint* ChunkObj;
        public byte* ChunkFlags;
        public NativeDrawKey* Drawn;
        public Cast* Casts;
        public Wake* Wakes;
        public uint* Released, Freed, Grew;
        public Answer* Answers;
        public Tell* Tell;
        public int SlotsN, Arena, ChunkN, DrawnN, CastsN, WakesN, ReleasedN, FreedN, GrewN, AnswersN, Top, FreeN;
        public Blast Blast;
    }

    /// <summary>A frame's own terms.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct FrameIn
    {
        public float* FieldA, FieldB;
        public RustP18WindSourceRec* Sources;
        public int FieldN, SourcesN, Frame;
        public float Dt, T, MaxYaw, MaxPitch, Strength, Gain;
        public Vector3 Base, Eye;
        public bool Steps, Animates, First, Last, Again, HasEye, Wind, Stirs;
    }

    /// <summary>What sorts one emitter among the others.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal struct NativeDrawKey
    {
        public uint Slot, DistOrd;
        public ulong Gob;
        public short Order, Pad0;
        public uint Pad1;
    }

    /// <summary>Why <see cref="cxrs_emitter_sim_run"/> came back: all is done, the air is to be stirred, the ground is asked about.</summary>
    private enum Halt { Done, Blast, Casts }

    private enum Do { Forget, Reset, BeginAnew }

    [DllImport("cxrs")] private static extern IntPtr cxrs_emitter_sim_new(int emitters, int parts, View* view, int* layout, int n);
    [DllImport("cxrs")] private static extern Halt cxrs_emitter_sim_run(IntPtr t, FrameIn* f, RustP17AcImpCore* air, Ask* asks, int n, View* view);
    [DllImport("cxrs"), SuppressGCTransition] private static extern void cxrs_emitter_sim_rest(IntPtr t, int frame, byte steps, View* view);
    [DllImport("cxrs")] private static extern void cxrs_emitter_sim_do(IntPtr t, Do what, int part, int frame, View* view);
    [DllImport("cxrs"), SuppressGCTransition] private static extern uint cxrs_emitter_dist_ord(float dist);
    [DllImport("cxrs"), SuppressGCTransition] internal static extern int cxrs_emitter_order_round_gas(NativeDrawKey* keys, nuint count);

    /// <summary>The simulation, and where everything of it lies until the next call.</summary>
    private sealed class SimState
    {
        public readonly IntPtr Handle;
        public View V;

        public SimState()
        {
            EmitMut k; Slot s; Ask a; Answer n; Cast c; Wake w; Blast b; Tell t; View v; FrameIn f;
            ReadOnlySpan<int> layout =
            [
                EngineLayout.ParticleStride, 0, sizeof(uint), EngineLayout.ParticlePos, EngineLayout.ParticleRoll, EngineLayout.ParticleInhDecay, EngineLayout.ParticleInhVel,
                EngineLayout.ParticleInhVel + sizeof(Vector3), EngineLayout.ParticleQuat, EngineLayout.ParticleFrame, EngineLayout.ParticleFrameTime,
                EngineLayout.ParticleSplatNormal, EngineLayout.ParticleVel, EngineLayout.ParticlePrevPos, EngineLayout.ParticleSplat, EngineLayout.ParticleSplat + 1,
                EngineLayout.ParticleAge,
                sizeof(EmitMut), Lies(&k, &k.Pos), Lies(&k, &k.Orient), Lies(&k, &k.PrevPos), Lies(&k, &k.PrevRot), Lies(&k, &k.PrevWorldPos), Lies(&k, &k.PrevWorldRot),
                Lies(&k, &k.Bx), Lies(&k, &k.By), Lies(&k, &k.Bz), Lies(&k, &k.P2pLeftover), Lies(&k, &k.SpawnAcc), Lies(&k, &k.ModeClock), Lies(&k, &k.Seeded), Lies(&k, &k.Birthing),
                Lies(&k, &k.FastSteps), Lies(&k, &k.BoltLastDelta), Lies(&k, &k.BoltLastPos),
                sizeof(Slot), Lies(&s, &s.Index), Lies(&s, &s.Part), Lies(&s, &s.Gen), Lies(&s, &s.Mut), Lies(&s, &s.Tex), Lies(&s, &s.TexWait), Lies(&s, &s.Base), Lies(&s, &s.Cap),
                Lies(&s, &s.Live), Lies(&s, &s.Mode), Lies(&s, &s.Mover), Lies(&s, &s.Seen), Lies(&s, &s.Dist), Lies(&s, &s.Rng), Lies(&s, &s.Gob), Lies(&s, &s.Order),
                Lies(&s, &s.Opened), Lies(&s, &s.Chunk), Lies(&s, &s.ChunkActive),
                sizeof(Ask), Lies(&a, &a.Part), Lies(&a, &a.Obj), Lies(&a, &a.PartGen), Lies(&a, &a.Gen), Lies(&a, &a.Tex), Lies(&a, &a.Model), Lies(&a, &a.Flags), Lies(&a, &a.Mode), Lies(&a, &a.Kind),
                Lies(&a, &a.Order), Lies(&a, &a.Chunk), Lies(&a, &a.Looped), Lies(&a, &a.Trail), Lies(&a, &a.HasOwner), Lies(&a, &a.HasTarget), Lies(&a, &a.HasScene),
                Lies(&a, &a.Faded), Lies(&a, &a.Detonate), Lies(&a, &a.TexPending), Lies(&a, &a.Taken), Lies(&a, &a.OnCreature), Lies(&a, &a.Projectile), Lies(&a, &a.ConeCap),
                Lies(&a, &a.WindStrength), Lies(&a, &a.BirthRate), Lies(&a, &a.Life), Lies(&a, &a.Velocity), Lies(&a, &a.RandVel), Lies(&a, &a.Spread), Lies(&a, &a.Spin),
                Lies(&a, &a.Gravity), Lies(&a, &a.Bounce), Lies(&a, &a.CombineTime), Lies(&a, &a.Drag), Lies(&a, &a.Pull), Lies(&a, &a.Bezier2), Lies(&a, &a.Bezier3),
                Lies(&a, &a.DeadSpace), Lies(&a, &a.SpawnX), Lies(&a, &a.SpawnY), Lies(&a, &a.BlurLength), Lies(&a, &a.BoltDelay), Lies(&a, &a.BoltRadius), Lies(&a, &a.ZigZag),
                Lies(&a, &a.FrameStart), Lies(&a, &a.FrameEnd), Lies(&a, &a.SizeStart), Lies(&a, &a.Scale), Lies(&a, &a.PartScale), Lies(&a, &a.WorldPos), Lies(&a, &a.WorldRot),
                Lies(&a, &a.OwnerPos), Lies(&a, &a.OwnerRot), Lies(&a, &a.TargetPos), Lies(&a, &a.TargetRot), Lies(&a, &a.Tint),
                sizeof(Answer), Lies(&n, &n.Slot), Lies(&n, &n.Faded), Lies(&n, &n.Rate0), Lies(&n, &n.Asked), Lies(&n, &n.Pad),
                sizeof(Cast), Lies(&c, &c.Ask), Lies(&c, &c.Rec), Lies(&c, &c.Was), Lies(&c, &c.End), Lies(&c, &c.Point), Lies(&c, &c.Normal), Lies(&c, &c.Hit),
                sizeof(Wake), Lies(&w, &w.Was), Lies(&w, &w.Now),
                sizeof(Blast), Lies(&b, &b.Ask), Lies(&b, &b.At), Lies(&b, &b.Projectile),
                sizeof(Tell), Lies(&t, &t.Emitters), Lies(&t, &t.Particles), Lies(&t, &t.Born), Lies(&t, &t.Died), Lies(&t, &t.NoTarget), Lies(&t, &t.Capped), Lies(&t, &t.CapPeak),
                Lies(&t, &t.CapLost), Lies(&t, &t.Reclaimed), Lies(&t, &t.Full), Lies(&t, &t.Faded), Lies(&t, &t.Rate0), Lies(&t, &t.Held), Lies(&t, &t.NoWind), Lies(&t, &t.Casts),
                Lies(&t, &t.Hits), Lies(&t, &t.Landed), Lies(&t, &t.Astray),
                sizeof(View), Lies(&v, &v.Slots), Lies(&v, &v.Index), Lies(&v, &v.Records), Lies(&v, &v.SlotOf), Lies(&v, &v.ChunkObj), Lies(&v, &v.ChunkFlags), Lies(&v, &v.Drawn),
                Lies(&v, &v.Casts), Lies(&v, &v.Wakes), Lies(&v, &v.Released), Lies(&v, &v.Freed), Lies(&v, &v.Grew), Lies(&v, &v.Answers), Lies(&v, &v.Tell), Lies(&v, &v.SlotsN),
                Lies(&v, &v.Arena), Lies(&v, &v.ChunkN), Lies(&v, &v.DrawnN), Lies(&v, &v.CastsN), Lies(&v, &v.WakesN), Lies(&v, &v.ReleasedN), Lies(&v, &v.FreedN),
                Lies(&v, &v.GrewN), Lies(&v, &v.AnswersN), Lies(&v, &v.Top), Lies(&v, &v.FreeN), Lies(&v, &v.Blast),
                sizeof(FrameIn), Lies(&f, &f.FieldA), Lies(&f, &f.FieldB), Lies(&f, &f.Sources), Lies(&f, &f.FieldN), Lies(&f, &f.SourcesN), Lies(&f, &f.Frame), Lies(&f, &f.Dt),
                Lies(&f, &f.T), Lies(&f, &f.MaxYaw), Lies(&f, &f.MaxPitch), Lies(&f, &f.Strength), Lies(&f, &f.Gain), Lies(&f, &f.Base), Lies(&f, &f.Eye), Lies(&f, &f.Steps),
                Lies(&f, &f.Animates), Lies(&f, &f.First), Lies(&f, &f.Last), Lies(&f, &f.Again), Lies(&f, &f.HasEye), Lies(&f, &f.Wind), Lies(&f, &f.Stirs),
            ];
            static int Lies(void* whole, void* field) => StructPlace.At(whole, field);
            fixed (View* to = &V) fixed (int* at = layout) Handle = cxrs_emitter_sim_new(MaxEmitters, SceneDb.MaxParts, to, at, layout.Length);
            if (Handle == IntPtr.Zero || sizeof(ParticleList.Record) != EngineLayout.ParticleStride) throw new InvalidOperationException("the emitters' particles are not laid out as Rust has them");
        }
    }

    private static readonly SimState _sim = new();

    // ---- what lies in Rust, by the names it had here ----

    /// <summary>The slots.</summary>
    private readonly struct SlotTable
    {
        public ref Slot this[int s] => ref _sim.V.Slots[s];
    }
    private static readonly SlotTable _tab = default;
    private static int _tabN => _sim.V.SlotsN;

    /// <summary>The slot of a part, plus one; nothing for one that has none.</summary>
    private readonly struct PartMap
    {
        public int this[int part] => (uint)part < SceneDb.MaxParts ? (int)_sim.V.SlotOf[part] : 0;
    }
    private static readonly PartMap _slotOfPart = default;

    /// <summary>The slot <paramref name="part"/> has, below 0 for none: one of a part that had this row before it is none.</summary>
    private static int SlotOf(int part)
    {
        int s = _slotOfPart[part] - 1;
        return (uint)s < (uint)_tabN && _tab[s].Part == part && _tab[s].Gen == SceneDb.Parts.IdAt(part).Gen ? s : -1;
    }

    /// <summary>The record entry <paramref name="k"/> of the index says.</summary>
    private static int RecordAt(int k) => (int)_sim.V.Index[k] - 1;
    private static Particle At(ref Slot slot, int i) => new((IntPtr)(&_sim.V.Records[RecordAt(slot.Base + i)]));

    /// <summary>The object record <paramref name="r"/> throws, none for a sprite's.</summary>
    private static DbId ChunkOf(int r) => (uint)r < (uint)_sim.V.ChunkN ? new DbId(_sim.V.ChunkObj[r]) : default;

    private static ref readonly Tell Bounced => ref *_sim.V.Tell;
    /// <summary>The slot that is drawn as number <paramref name="i"/>.</summary>
    private static int SlotDrawn(int i) => (int)_sim.V.Drawn[i].Slot;
    private static byte ChunkFlag(int r) => _sim.V.ChunkFlags[r];

    private static ref int _emitters => ref _sim.V.Tell->Emitters;
    private static ref int _particles => ref _sim.V.Tell->Particles;
    private static ref int _spawned => ref _sim.V.Tell->Born;
    private static ref int _died => ref _sim.V.Tell->Died;
    private static ref int _p2pNoTarget => ref _sim.V.Tell->NoTarget;
    private static ref int _capped => ref _sim.V.Tell->Capped;
    private static ref int _capPeak => ref _sim.V.Tell->CapPeak;
    private static ref int _capLost => ref _sim.V.Tell->CapLost;
    private static ref int _reclaimed => ref _sim.V.Tell->Reclaimed;
    private static ref int _full => ref _sim.V.Tell->Full;
    private static ref int _fadeExit => ref _sim.V.Tell->Faded;
    private static ref int _rate0 => ref _sim.V.Tell->Rate0;
    private static ref int _held => ref _sim.V.Tell->Held;
    private static ref int _windRefused => ref _sim.V.Tell->NoWind;

    /// <summary>What Rust let go of or made larger in its last call: textures go back, objects of chunks are to be destroyed.</summary>
    private static void Hear()
    {
        ref View v = ref _sim.V;
        for (int i = 0; i < v.ReleasedN; i++) TexRegistry.Release(new TexId(v.Released[i]));
        for (int i = 0; i < v.FreedN; i++)
        {
            var id = new DbId(v.Freed[i]);
            if (SceneDb.Objects.Valid(id)) _chunks.PendingDestroy.Add(id);
        }
        if (v.GrewN != 0) Particles.InvalidatePtrs();
        for (int i = 0; i < v.GrewN; i++)
            _log?.Info($"EmitterSim: the particle arena grew to {v.Grew[i]} particles ({(long)v.Grew[i] * EngineLayout.ParticleStride >> 20} MiB)");
        if (v.Tell->CapLost != 0 && !_capSaid) SayCapLost(v.Tell->CapLost);
        FlushChunkDestroys();
    }

    private static void Tells(Do what, int part = -1)
    {
        fixed (View* v = &_sim.V) cxrs_emitter_sim_do(_sim.Handle, what, part, _frame, v);
        Hear();
    }
}
