using System;
using System.Numerics;
using CX.Framework;
using static CX.Services.Anim.PoseMath;

namespace CX.Services.Anim;

/// <summary>
/// Follow-through (<c>anim.follow</c>), backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static class Follow
{
    private const float Deg = MathF.PI / 180f;
    private const float MaxLag = 7f * Deg;
    private const float ForearmShare = 0.5f;
    private const float SteadyShare = 0.6f;
    private const float MaxSteady = 12f * Deg;
    private const float MinLag = 1e-3f;
    private const float ShownLag = 0.5f * Deg;
    private const int TorsoBone = 6;

    internal static int Trailed
    {
        get => RustHost.AnimFollowTrailed();
        set => RustHost.AnimFollowSetTrailed(value);
    }

    internal static bool Step(ref PoseService.Slot s, int anim, bool gated, bool reset, float scale, float dt)
    {
        bool known = s.FixKnown && !reset && dt > 0f;
        s.FixKnown = !reset;
        Vector3 fixRate = known ? (s.TorsoFix - s.TorsoFixWas) / dt : Vector3.Zero;
        s.TorsoFixWas = s.TorsoFix;
        s.TorsoFix = Vector3.Zero;
        Vector3 spin = fixRate + new Vector3(0f, 0f, s.PathRate);
        bool write = false;
        if (!AnimKnobs.Follow.V && s.FollowW < MinLag)
        {
            s.TorsoSpin = spin;
            s.ArmR = s.ArmRV = s.ArmL = s.ArmLV = Vector3.Zero;
            s.FollowW = 0f;
            s.FollowWV = 0f;
        }
        else
        {
            bool live = AnimKnobs.Follow.V && !gated && Transition.Movement(anim);
            Advance(ref s, spin, new Vector3(-s.Speed * s.PathRate, s.Cue, 0f) / scale, live, reset, dt);
            write = s.FollowW > MinLag;
        }
        if (!write || reset) s.HeadKnown = false;
        return write;
    }

    internal static void Advance(ref PoseService.Slot s, Vector3 spin, Vector3 accel, bool live, bool reset, float dt)
        => RustHost.AnimFollowAdvance(
            spin, accel, live, reset, dt,
            ref s.TorsoSpin, ref s.ArmR, ref s.ArmRV, ref s.ArmL, ref s.ArmLV, ref s.FollowW, ref s.FollowWV);

    internal static void Trail(ref Vector3 x, ref Vector3 v, Vector3 dw, Vector3 accel, Vector3 pivot, Vector3 hang, float dt)
        => RustHost.AnimFollowTrail(ref x, ref v, dw, accel, pivot, hang, dt);

    internal static void Measure(ref PoseService.Slot s, IntPtr torso)
    {
        if (torso == IntPtr.Zero) return;
        s.TorsoFix = Log(Local(torso) * Quaternion.Conjugate(s.Out[TorsoBone]));
    }

    internal static void Write(ref PoseService.Slot s, in PoseService.Bones b, Vector3 fwdH, Vector3 right, float dt)
    {
        if (b.Torso == IntPtr.Zero) return;
        World(b.Torso, out _, out Quaternion qt);
        float w = Math.Clamp(s.FollowW, 0f, 1f);
        Arm(b.Torso, qt, b.RBicep, b.RForearm, s.ArmR * w, fwdH, right);
        Arm(b.Torso, qt, b.LBicep, b.LForearm, s.ArmL * w, fwdH, right);
        float head = 0f;
        if (b.Neck != IntPtr.Zero && b.Head != IntPtr.Zero && Parent(b.Neck) == b.Torso && Parent(b.Head) == b.Neck)
        {
            Quaternion facing = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, MathF.Atan2(-fwdH.X, fwdH.Y));
            Quaternion qn = qt * Local(b.Neck), pose = Quaternion.Conjugate(facing) * qn * Local(b.Head);
            if (!s.HeadKnown) { s.HeadQ = pose; s.HeadV = Vector3.Zero; s.HeadKnown = true; }
            Vector3 lag = Steady(ref s.HeadQ, ref s.HeadV, pose, dt) * (w * SteadyShare);
            Turn(b.Head, qn, Exp(Vector3.Transform(lag, facing)));
            head = lag.Length();
        }
        if (MathF.Max(w * MathF.Max(s.ArmR.Length(), s.ArmL.Length()), head) > ShownLag)
            RustHost.AnimFollowAddTrailed();
    }

    internal static Vector3 Steady(ref Quaternion q, ref Vector3 v, Quaternion pose, float dt)
        => RustHost.AnimFollowSteady(ref q, ref v, pose, dt);

    private static void Arm(IntPtr torso, Quaternion qt, IntPtr bicep, IntPtr forearm, Vector3 lag, Vector3 fwdH, Vector3 right)
    {
        if (bicep == IntPtr.Zero || Parent(bicep) != torso) return;
        Quaternion qb = Turn(bicep, qt, InWorld(lag, fwdH, right));
        if (forearm != IntPtr.Zero && Parent(forearm) == bicep) Turn(forearm, qb, InWorld(lag * ForearmShare, fwdH, right));
    }

    private static Quaternion Turn(IntPtr part, Quaternion qp, Quaternion r)
    {
        Quaternion q = Quaternion.Normalize(r * qp * Local(part));
        SetLocal(part, Quaternion.Conjugate(qp) * q);
        return q;
    }

    private static Quaternion InWorld(Vector3 lag, Vector3 fwdH, Vector3 right)
        => RustHost.AnimFollowInWorld(lag, fwdH, right);

    private static IntPtr Parent(IntPtr part) => PoseRig.Parent(part);

    internal static bool SelfCheck()
    {
        const float dt = 1f / 60f;
        PoseService.Slot s = default;
        float peakR = 0f, overshootR = 0f, through = 0f, late = 0f, peak = 0f;
        bool behind = false;
        for (int i = 0; i < 150; i++)
        {
            float t = i * dt;
            float yaw = t < 1f ? 6f * t : 6f;
            Vector3 fwd = new(-MathF.Sin(yaw), MathF.Cos(yaw), 0f);
            PoseService.Motion(ref s, Vector3.Zero, fwd, i == 0, dt);
            Advance(ref s, new Vector3(0f, 0f, s.YawRate), new Vector3(-s.Speed * s.YawRate, s.Accel, 0f), true, i == 0, dt);
            peak = MathF.Max(peak, Shown(s));
            if (i == 6) behind = s.ArmR.X < -Deg && s.ArmL.X > Deg;
            if (t < 1f) { peakR = MathF.Min(peakR, s.ArmR.X); if (t > 0.3f) overshootR = MathF.Max(overshootR, s.ArmR.X); }
            else if (t < 2.2f) through = MathF.Max(through, s.ArmR.X);
            else late = MathF.Max(late, Shown(s));
        }
        bool turn = behind && overshootR < 0.3f * -peakR && through > Deg && late < 0.1f * through && peak <= MaxLag + 1e-4f;

        PoseService.Slot w = default;
        float fwdArm = 0f, rest = 0f;
        for (int i = 0; i < 180; i++)
        {
            float t = i * dt;
            PoseService.Motion(ref w, new Vector3(0f, t < 1f ? 2f * dt : 0f, 0f), Vector3.UnitY, i == 0, dt);
            Advance(ref w, new Vector3(0f, 0f, w.YawRate), new Vector3(-w.Speed * w.YawRate, w.Accel, 0f), true, i == 0, dt);
            if (t >= 1f && t < 1.6f) fwdArm = MathF.Max(fwdArm, MathF.Min(w.ArmR.X, w.ArmL.X));
            if (t >= 2.2f) rest = MathF.Max(rest, Shown(w));
        }
        bool stop = fwdArm > Deg && rest < 0.1f * fwdArm;

        PoseService.Slot f = default;
        Advance(ref f, Vector3.Zero, Vector3.Zero, true, true, dt);
        Advance(ref f, new Vector3(0f, 0f, 200f), Vector3.Zero, true, false, dt);
        bool capped = f.ArmR.Length() <= MaxLag + 1e-4f && f.ArmR.Length() > 0.5f * MaxLag;
        float first = 0f;
        for (int i = 0; i < 30; i++)
        {
            Advance(ref f, new Vector3(0f, 0f, 200f), Vector3.Zero, false, false, dt);
            if (i == 0) first = f.FollowW;
        }
        bool fades = first > 0.5f && f.FollowW < 0.02f;
        return turn && stop && capped && fades && SteadyCheck();
    }

    private static bool SteadyCheck()
    {
        const float dt = 1f / 144f;
        Quaternion q = Quaternion.Identity, qs = Quaternion.Identity;
        Vector3 v = Vector3.Zero, vs = Vector3.Zero;
        float shake = 0f, sway = 0f;
        for (int i = 0; i < 720; i++)
        {
            float t = i * dt;
            float slow = 6f * Deg * MathF.Sin(2f * MathF.PI * t), fast = 3f * Deg * MathF.Sin(16f * MathF.PI * t);
            float both = slow + fast + SteadyShare * Steady(ref q, ref v, Quaternion.CreateFromAxisAngle(Vector3.UnitX, slow + fast), dt).X;
            float alone = slow + SteadyShare * Steady(ref qs, ref vs, Quaternion.CreateFromAxisAngle(Vector3.UnitX, slow), dt).X;
            if (i < 288) continue;
            shake = MathF.Max(shake, MathF.Abs(both - alone));
            sway = MathF.Max(sway, MathF.Abs(alone));
        }
        bool filters = shake < 0.5f * 3f * Deg && sway > 0.6f * 6f * Deg;

        q = Quaternion.Identity; v = Vector3.Zero;
        Quaternion snap = Quaternion.CreateFromAxisAngle(Vector3.UnitZ, 40f * Deg);
        float most = Steady(ref q, ref v, snap, dt).Length();
        for (int i = 0; i < 288; i++) Steady(ref q, ref v, snap, dt);
        float settled = Steady(ref q, ref v, snap, dt).Length();
        return filters && most <= MaxSteady + 1e-4f && settled < 0.1f * Deg;
    }

    private static float Shown(in PoseService.Slot s) => MathF.Max(s.ArmR.Length(), s.ArmL.Length());
}
