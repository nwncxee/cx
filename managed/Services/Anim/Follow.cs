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
    private const float SteadyShare = 0.6f;
    private const float MaxSteady = 12f * Deg;

    internal static void Advance(ref PoseService.Slot s, Vector3 spin, Vector3 accel, bool live, bool reset, float dt)
        => RustHost.AnimFollowAdvance(
            spin, accel, live, reset, dt,
            ref s.TorsoSpin, ref s.ArmR, ref s.ArmRV, ref s.ArmL, ref s.ArmLV, ref s.FollowW, ref s.FollowWV);

    internal static Vector3 Steady(ref Quaternion q, ref Vector3 v, Quaternion pose, float dt)
        => RustHost.AnimFollowSteady(ref q, ref v, pose, dt);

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
