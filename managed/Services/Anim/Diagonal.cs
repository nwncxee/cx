using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Framework;
using static CX.Services.Anim.PoseMath;

namespace CX.Services.Anim;

/// <summary>
/// Diagonal moves and turns, backed by Rust (`cx_host::services::anim_bridge` / `cx_core::anim_upper`).
/// </summary>
internal static unsafe class Diagonal
{
    private const ushort Walk = 2, WalkBack = 3, Run = 4;
    private const ushort WalkFl = 0x54, WalkFr = 0x55, RunFl = 0x56, RunFr = 0x57; // not-an-offset: anim ids
    private const float Quarter = MathF.PI / 4f;
    private const float FallbackStep = 0.5f;
    private const float UpperShare = 0.2f;
    private const float MinTurn = 1e-3f;
    private const float MaxTwist = MathF.PI / 3f;

    internal static int Swapped
    {
        get => RustHost.AnimDiagonalSwapped();
        set => RustHost.AnimDiagonalSetSwapped(value);
    }

    internal static void Install(ExtenderLog log, HookService hooks)
    {
        _ = log;
        RustHost.AnimSetCallbacks(
            (nuint)(delegate* unmanaged[Cdecl]<nint, byte>)&SwapsCb,
            0, 0, 0);
        _ = RustHost.AnimDiagonalInit(hooks);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static byte SwapsCb(nint gob) => PoseService.Swaps(gob) ? (byte)1 : (byte)0;

    internal static ushort Straight(ushort anim) => RustHost.AnimDiagonalStraight(anim);

    internal static int Played(int anim, bool swapped) => RustHost.AnimDiagonalPlayed(anim, swapped);

    internal static float Target(int anim, bool swapped, float fwd, float side)
        => RustHost.AnimDiagonalTarget(anim, swapped, fwd, side);

    internal static float Lag(float turn, float step) => RustHost.AnimDiagonalLag(turn, step);

    internal static float Walked(float step, bool moving, float dt) => RustHost.AnimDiagonalWalked(step, moving, dt);

    internal static float StepTime(in LegWalk w) => RustHost.AnimDiagonalStepTime(w.Present, w.Rate, w.Length);

    internal static void Ease(ref float turn, ref float v, float target, bool snap, float dt, float stepTime)
        => RustHost.AnimDiagonalEase(ref turn, ref v, target, snap, dt, stepTime);

    internal static bool Hooked => RustHost.AnimDiagonalHooked();

    internal static bool Step(ref LegState s, in LegFrame f)
    {
        fixed (LegState* ps = &s)
        fixed (LegFrame* pf = &f)
            return RustHost.AnimDiagonalStep(ps, pf);
    }

    internal static void Write(in PoseService.Bones b, float turn)
    {
        Yaw(b.Pelvis, turn);
        Yaw(b.Torso, UpperShare * turn);
    }

    private static void Yaw(IntPtr part, float angle)
    {
        IntPtr parent = part == IntPtr.Zero ? IntPtr.Zero : PoseRig.Parent(part);
        if (parent == IntPtr.Zero) return;
        World(parent, out _, out Quaternion qp);
        World(part, out _, out Quaternion q);
        SetLocal(part, Quaternion.Conjugate(qp) * Quaternion.CreateFromAxisAngle(Vector3.UnitZ, angle) * q);
    }

    internal static bool SelfCheck()
    {
        const ushort sideL = 0x4e, sideR = 0x4f; // not-an-offset: the pure sidesteps, which stay
        bool swap = Straight(WalkFl) == Walk && Straight(WalkFr) == Walk && Straight(RunFl) == Run && Straight(RunFr) == Run
                    && Straight(Walk) == Walk && Straight(WalkBack) == WalkBack && Straight(Run) == Run
                    && Straight(sideL) == sideL && Straight(sideR) == sideR;

        float d = MathF.Sqrt(0.5f), walk = 2f * d;
        Vector2 fl = new(-d, d), fr = new(d, d), bl = new(-d, -d), br = new(d, -d);
        bool faces = Leads(Target(WalkFl, true, walk, -walk), Vector2.UnitY, fl) && Leads(Target(RunFl, true, walk, -walk), Vector2.UnitY, fl)
                     && Leads(Target(WalkFr, true, walk, walk), Vector2.UnitY, fr) && Leads(Target(RunFr, true, walk, walk), Vector2.UnitY, fr);
        bool backs = Leads(Target(WalkBack, false, -walk, -walk), -Vector2.UnitY, bl) && Leads(Target(WalkBack, false, -walk, walk), -Vector2.UnitY, br);
        bool still = Target(WalkBack, false, -2f, 0.1f) == 0f && Target(WalkBack, false, 0f, 0f) == 0f && Target(WalkBack, false, -0.05f, 0.05f) == 0f
                     && Target(Walk, true, 1.4f, -1.4f) == 0f && Target(sideL, true, 0f, -1.6f) == 0f && Target(0, true, 0f, 0f) == 0f
                     && Target(WalkFl, false, walk, -walk) == 0f && Target(RunFr, false, walk, walk) == 0f;

        float x = 0f, v = 0f, t = Quarter, first = 0f, peak = 0f, quarterStep = 0f, step = 0f;
        bool monotonic = true;
        for (int i = 0; i < 60; i++)
        {
            float before = x;
            Ease(ref x, ref v, t, false, 1f / 60f, FallbackStep);
            if (i == 0) first = x;
            if (i == 7) quarterStep = x;
            if (i == 29) step = x;
            if (x < before) monotonic = false;
            peak = MathF.Max(peak, x);
        }
        float held = 0f, hv = 3f;
        Ease(ref held, ref hv, t, true, 1f / 60f, FallbackStep);
        bool eases = first > 0f && first < 0.05f * t && quarterStep > 0.4f * t && quarterStep < 0.5f * t
                     && step > 0.97f * t && monotonic && peak <= t + 1e-4f
                     && t - x < MathF.PI / 180f && held == t && hv == 0f;
        bool played = Played(WalkFl, true) == Walk && Played(RunFr, true) == Run && Played(WalkFl, false) == WalkFl
                      && Played(WalkBack, true) == WalkBack && Played(sideL, true) == sideL;
        LegWalk w = new() { Present = true, Length = 1f, Rate = 2f };
        LegWalk slow = new() { Present = true, Length = 1f, Rate = 0.01f }, fast = new() { Present = true, Length = 1f, Rate = 50f };
        bool stepped = StepTime(w) == 0.25f && StepTime(default) == 0.5f && StepTime(w with { Present = false }) == 0.5f
                       && StepTime(w with { Rate = 0f }) == 0.5f && StepTime(slow) == 1.2f && StepTime(fast) == 0.15f;
        LegFrame f = new()
        {
            Anim = RunFl, Swapped = true, Hips = true, Dt = 1f / 60f, FwdH = Vector3.UnitY, Right = Vector3.UnitX,
            Vel = new Vector2(-1f, 1f), Knobs = new LegKnobs { Diagonal = true }, Walk = w,
        };
        LegState st = default;
        st.TurnStep = StepTime(w);
        for (int i = 0; i < 15; i++) Step(ref st, f);
        bool wired = st.Turn > 0.97f * Quarter && st.Turn <= Quarter;
        return swap && faces && backs && still && eases && stepped && wired && played;
    }

    internal static bool LagCheck()
    {
        float step = MathF.PI / 6f, deg = MathF.PI / 180f, dt = 1f / 60f;
        bool keeps = MathF.Abs(Lag(0f, step) + step) < 1e-5f && MathF.Abs(Lag(0f, -340f * deg) + 20f * deg) < 1e-4f
                     && MathF.Abs(Lag(0f, MathF.PI)) == MaxTwist && Lag(Quarter, -step) == MaxTwist
                     && MathF.Abs(Lag(Quarter, step) - (Quarter - step)) < 1e-5f;

        float x = Lag(0f, step), v = 0f, step30 = 0f;
        bool monotonic = true;
        for (int i = 0; i < 60; i++)
        {
            float before = x;
            Ease(ref x, ref v, 0f, false, dt, FallbackStep);
            if (i == 29) step30 = x;
            if (x < before || x > 1e-4f) monotonic = false;
        }
        bool settles = monotonic && MathF.Abs(step30) <= 0.03f * step && MathF.Abs(x) < MathF.PI / 180f;

        float rate = 1.5f, b = 0f, bv = 0f;
        for (int i = 0; i < 120; i++)
        {
            b = Lag(b, rate * dt);
            Ease(ref b, ref bv, 0f, false, dt, FallbackStep);
        }
        bool bends = MathF.Abs(b + 0.25f) < 0.075f;

        float w = 0f, wv = 0f;
        for (int i = 0; i < 120; i++)
        {
            float st = rate * dt;
            w = Lag(w, st - Walked(st, true, dt));
            Ease(ref w, ref wv, 0f, false, dt, FallbackStep);
        }
        float snapTurn = 120f * deg;
        bool walks = MathF.Abs(w) < 1e-5f && Lag(0f, snapTurn - Walked(snapTurn, true, dt)) == -MaxTwist
                     && Walked(step, false, dt) == 0f && Walked(0.01f, true, dt) == 0.01f;
        return keeps && settles && bends && walks;
    }

    private static bool Leads(float turn, Vector2 axis, Vector2 travel)
    {
        Vector3 a = Vector3.Transform(new Vector3(axis, 0f), Quaternion.CreateFromAxisAngle(Vector3.UnitZ, turn));
        return Vector2.Dot(new Vector2(a.X, a.Y), travel) > MathF.Cos(MathF.PI / 180f);
    }
}
