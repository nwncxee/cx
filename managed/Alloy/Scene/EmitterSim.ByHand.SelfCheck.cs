using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Engine;

namespace CX.Alloy;

/// <summary>For checks: an emitter as they write it, and as they read what the walk makes of one on a part.</summary>
internal struct EmitterByHand
{
    /// <summary>The database part index, or -1 for none.</summary>
    internal int Part;
    internal DbId Obj, Scene;
    internal int Flags, Mode, Type;
    internal short RenderOrder;
    internal bool Chunk, Loop, Trail, HasOwner, HasTarget, Faded, Detonate;
    internal string? ChunkName;
    internal float ConeCap, WindStrength, WindFalloff, BirthRate, Life, Velocity, RandVel, Spread, Spin, Gravity, Bounce,
                   CombineTime, P2pDrag, P2pGrav, Bezier2, Bezier3, DeadSpace, SpawnX, SpawnY, BlurLength, BoltDelay, BoltRadius, ZigZag,
                   FrameStart, FrameEnd, SizeStartX, Scale, PartScale, ViewRadius;
    internal Vector3 WorldPos, OwnerPos, TargetPos;
    internal Quat WorldRot, OwnerRot, TargetRot;
    /// <summary>What it keeps from one step to the next.</summary>
    internal EmitMut M;
}

/// <summary>For checks: the simulation by hand, one emitter at a time, and what the walk reads of one.</summary>
internal static unsafe partial class EmitterSim
{
    private const int FP2P = 1 << 0, FP2PSel = 1 << 1, FWind = 1 << 2, FBounce = 1 << 4, FRandom = 1 << 5, FInherit = 1 << 6, FInheritVel = 1 << 7,
                      FInheritLocal = 1 << 8, FInheritPart = 1 << 10;
    /// <summary>The mover that aims at nothing.</summary>
    private const int MoveStandard = 0;

    private const byte SleepNone = 0, SleepIdle = 1, SleepRate0 = 2, SleepCulled = 4, SleepTrailIdle = 5, SleepFountainWait = 6;

    [DllImport("cxrs")] private static extern byte cxrs_emitter_sim_ask_of(IntPtr t, int part, byte whole, float wind, Ask* ask, float* reach);
    [DllImport("cxrs")] private static extern byte cxrs_emitter_sim_sleeper(IntPtr t, int part, Sleeper* to);
    [DllImport("cxrs")] private static extern void cxrs_emitter_sim_throw(IntPtr t, int slot, uint scene, byte spins, float scale, View* view);

    /// <summary>The slot <paramref name="part"/> has, below 0 for none: one of a part that had this row before it is none.</summary>
    private static int SlotOf(int part)
    {
        int s = _slotOfPart[part] - 1;
        return (uint)s < (uint)_tabN && _tab[s].Part == part && _tab[s].Gen == SceneDb.Parts.IdAt(part).Gen ? s : -1;
    }

    /// <summary>What the emitter of <paramref name="part"/> would be stepped by, and how far it reaches.</summary>
    private static bool AskOf(int part, bool whole, out Ask a, out float reach)
    {
        fixed (Ask* to = &a) fixed (float* r = &reach) return cxrs_emitter_sim_ask_of(_sim.Handle, part, whole ? (byte)1 : (byte)0, AlloyWind.Base.Length(), to, r) != 0;
    }

    private static bool Asleep(int part, out Sleeper s)
    {
        fixed (Sleeper* to = &s) return cxrs_emitter_sim_sleeper(_sim.Handle, part, to) != 0;
    }

    /// <summary>As what the emitter of <paramref name="part"/> sleeps, <see cref="SleepNone"/> when it is awake.</summary>
    private static byte SleepsAs(int part) => Asleep(part, out Sleeper s) ? s.Kind : SleepNone;

    /// <summary>Everything the walk can say of an emitter.</summary>
    internal static bool FillDb(int part, ref EmitterByHand e)
    {
        e = default;
        return Fill(part, true, ref e);
    }

    /// <summary>...and only what the step of one of its kind reads.</summary>
    internal static bool FillDbForSim(int part, ref EmitterByHand e)
    {
        e = default;
        return Fill(part, false, ref e);
    }

    private static bool Fill(int part, bool whole, ref EmitterByHand e)
    {
        if (!AskOf(part, whole, out Ask a, out e.ViewRadius)) return false;
        (e.Part, e.Obj, e.Scene, e.Flags, e.Mode, e.Type, e.RenderOrder) = (part, new DbId(a.Obj), new DbId(a.Scene), a.Flags, a.Mode, a.Kind, a.Order);
        (e.Chunk, e.Loop, e.Trail, e.HasOwner, e.HasTarget, e.Faded, e.Detonate) = (a.Chunk, a.Looped, a.Trail, a.HasOwner, a.HasTarget, a.Faded, a.Detonate);
        e.ChunkName = SceneDb.PartModel[part]!.Nodes[SceneDb.PartNode[part]].Emitter!.ChunkName;
        (e.ConeCap, e.WindStrength, e.WindFalloff, e.BirthRate, e.Life) = (a.ConeCap, a.WindStrength, a.WindLength, a.BirthRate, a.Life);
        (e.Velocity, e.RandVel, e.Spread, e.Spin) = (a.Velocity, a.RandVel, a.Spread, a.Spin);
        (e.Gravity, e.Bounce, e.CombineTime, e.P2pDrag) = (a.Gravity, a.Bounce, a.CombineTime, a.Drag);
        (e.P2pGrav, e.Bezier2, e.Bezier3, e.DeadSpace) = (a.Pull, a.Bezier2, a.Bezier3, a.DeadSpace);
        (e.SpawnX, e.SpawnY, e.BlurLength, e.BoltDelay) = (a.SpawnX, a.SpawnY, a.BlurLength, a.BoltDelay);
        (e.BoltRadius, e.ZigZag, e.FrameStart, e.FrameEnd) = (a.BoltRadius, a.ZigZag, a.FrameStart, a.FrameEnd);
        (e.SizeStartX, e.Scale, e.PartScale) = (a.SizeStart, a.Scale, a.PartScale);
        (e.WorldPos, e.WorldRot, e.OwnerPos, e.OwnerRot, e.TargetPos, e.TargetRot) = (a.WorldPos, a.WorldRot, a.OwnerPos, a.OwnerRot, a.TargetPos, a.TargetRot);
        (e.M.Pos, e.M.Orient) = (a.WorldPos, a.WorldRot);
        return true;
    }

    /// <summary>Where an emitter is, how far it reaches and what it is, as the walk sees it before it steps it.</summary>
    internal static bool CullDb(int part, out Vector3 pos, out float radius, out int mode)
    {
        bool any = AskOf(part, false, out Ask a, out radius);
        (pos, mode) = (a.WorldPos, any ? a.Mode : ModeSingle);
        return any;
    }

    /// <summary>What <paramref name="e"/> says of an emitter, as the step reads it.</summary>
    private static void Fill(ref Ask a, in EmitterByHand e, ModelDef? model)
    {
        a = default;
        a.Part = e.Part;
        (a.Obj, a.Scene, a.Gen) = (e.Obj.Value, e.Scene.Value, e.Obj.Gen);
        a.Model = model == null ? 0 : WorldImpulses.ModelHash(model.Name);
        (a.Flags, a.Mode, a.Kind, a.Order) = (e.Flags, e.Mode, e.Type, e.RenderOrder);
        (a.Chunk, a.Looped, a.Trail) = (e.Chunk, e.Loop, e.Trail);
        (a.HasOwner, a.HasTarget) = (e.HasOwner, e.HasTarget);
        (a.Faded, a.Detonate) = (e.Faded, e.Detonate);
        (a.ConeCap, a.WindStrength, a.WindLength, a.BirthRate, a.Life) = (e.ConeCap, e.WindStrength, e.WindFalloff, e.BirthRate, e.Life);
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

    /// <summary>One step of the emitter <paramref name="e"/> by itself, whose state it takes and answers.</summary>
    private static void Drive(ref EmitterByHand e, float dt, bool steps = true, uint gen = 0)
    {
        int part = e.Part < 0 ? CheckPart : e.Part;
        if (_slotOfPart[part] != 0) _tab[_slotOfPart[part] - 1].Mut = e.M;
        Ask a = default;
        Fill(ref a, in e, null);
        // a gust reached as far in length as it does aside, for what these have of a model is nothing
        (a.Part, a.PartGen, a.Gen, a.WindLength) = (part, gen, gen != 0 ? gen : e.Obj.Gen, 0f);
        FrameIn f = Terms(dt, steps, true);
        for (f.First = true; ; f.Again = true)
        {
            Halt why = Call(ref f, &a, 1);
            if (why == Halt.Done) break;
            if (why == Halt.Blast) Fire(_sim.V.Blast);
            else Land();
        }
        Answer r = _sim.V.Answers[0];
        if (r.Asked != Wish.AsItIs) e.Detonate = r.Asked == Wish.Kept;
        if (r.Slot >= 0) e.M = _tab[r.Slot].Mut;
    }

    /// <summary>One step of the emitter on <paramref name="part"/> as the walk does it, whatever the view. Its living particles.</summary>
    private static int StepPart(int part, float dt)
    {
        Walk(SceneDb.ObjScene[SceneDb.PartObj[part].Index], dt, true, true, only: part);
        int s = _slotOfPart[part] - 1;
        return s < 0 ? -1 : _tab[s].Live;
    }

    /// <summary>The objects of a slot's particles are made, moved and taken away as they are after the step of <paramref name="e"/>.</summary>
    private static void ChunkSync(ref Slot slot, in EmitterByHand e)
    {
        fixed (View* v = &_sim.V) cxrs_emitter_sim_throw(_sim.Handle, slot.Index, e.Scene.Value, e.Spin != 0f ? (byte)1 : (byte)0, e.Scale, v);
        if (_sim.V.DeedsN != 0) Make(e.ChunkName);
    }
}
