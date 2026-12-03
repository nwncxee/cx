using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Stops and turns on the spot through the feet, backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static unsafe class Settle
{
    private const float Lift = 0.025f;
    internal const byte None = 0, Waiting = 1, First = 2, Second = 3, Easing = 4;

    internal static int Steps
    {
        get => RustHost.AnimSettleSteps();
        set => RustHost.AnimSettleSetSteps(value);
    }

    internal static float Fade(RunRef run)
        => run.IsNull ? 0f : RustHost.AnimSettleFade(run.Blend, run.BlendTime, false);

    internal static void Feet(ref LegState s, bool on, bool loco, Vector3 rAnkle, Vector3 lAnkle, Vector3 rStance, Vector3 lStance,
                              float fade, bool standing, float yawRate, float scale, float dt, out Vector3 dr, out Vector3 dl)
    {
        fixed (LegState* ps = &s)
            RustHost.AnimSettleFeet(ps, on, loco, rAnkle, lAnkle, rStance, lStance, fade, standing, yawRate, scale, dt, out dr, out dl);
    }

    internal static bool Wants(in LegState s, bool loco, bool standing, float yawRate)
    {
        fixed (LegState* ps = &s) return RustHost.AnimSettleWants(ps, loco, standing, yawRate);
    }

    internal static bool Stance(IntPtr gob, in PoseService.Bones bones, Quaternion legs, Vector3 origin, float scale,
                                out Vector3 r, out Vector3 l)
    {
        r = l = default;
        RunRef run = Gait.Driven(gob);
        int rf = PoseRig.Index(bones.RFoot), lf = PoseRig.Index(bones.LFoot);
        if (!PoseRig.Db || run.IsNull || run.Clip is not { } clip || rf < 0 || lf < 0) return false;
        r = origin + Vector3.Transform(DbAnim.SampledPos(rf, clip, run.Time, run.PosScale) * scale, legs);
        l = origin + Vector3.Transform(DbAnim.SampledPos(lf, clip, run.Time, run.PosScale) * scale, legs);
        return true;
    }

    internal static void Stop(ref LegState s)
    {
        fixed (LegState* ps = &s) RustHost.AnimSettleStop(ps);
    }

    internal static Vector3 Arc(Vector3 from, Vector3 ankle, float u, float lift)
        => RustHost.AnimSettleArc(from, ankle, u, lift);

    internal static bool SelfCheck() => ArcCheck() && StopCheck() && CatchCheck() && TurnCheck();

    private static bool ArcCheck()
    {
        Vector3 from = new(0.4f, 0.1f, 0f), ankle = Vector3.Zero;
        Vector3 a0 = Arc(from, ankle, 0f, Lift), a1 = Arc(from, ankle, 1f, Lift), mid = Arc(from, ankle, 0.5f, Lift);
        float rise = 0f;
        for (int i = 1; i < 10; i++) rise = MathF.Min(rise < 1e-9f ? 1f : rise, Arc(from, ankle, i / 10f, Lift).Z);
        return Vector3.Distance(a0, from) < 1e-5f && a1.Length() < 1e-5f
               && MathF.Abs(mid.Z - Lift) < 1e-5f && rise > 0f
               && Arc(from, ankle, 0.25f, Lift).X > Arc(from, ankle, 0.75f, Lift).X;
    }

    private static bool StopCheck()
        => Stop(new Vector3(0.22f, -0.26f, 0f), 2) && Stop(new Vector3(0.16f, -0.23f, 0f), 1)
           && Stop(new Vector3(0.112f, -0.216f, 0f), 1);

    private static bool Stop(Vector3 rStance, int want)
    {
        const float dt = 1f / 60f, fade = 0.7f;
        Vector3 r0 = new(0.1f, -0.2f, 0f), l0 = new(-0.05f, 0.25f, 0f), lStance = new(-0.18f, 0.10f, 0f);
        LegState s = default;
        s.SettleLoco = true;
        int steps = Steps, moved = 0;
        bool ended = false, up = false, landed = false;
        Vector3 pinned = r0;
        for (int i = 0; i < 240; i++)
        {
            float t = i * dt, w = MathF.Min(1f, t / fade);
            Vector3 ra = Vector3.Lerp(r0, rStance, w), la = Vector3.Lerp(l0, lStance, w);
            byte was = s.SettleStage;
            Feet(ref s, true, false, ra, la, rStance, lStance, MathF.Max(0f, fade - t), false, 0f, 1f, dt, out Vector3 dr, out Vector3 dl);
            Vector3 drawnR = ra + dr, drawnL = la + dl;
            if (dl.Z > 1e-3f) up = true;
            if (was is Waiting or First && Vector3.Distance(drawnR, pinned) > 1e-3f) moved++;
            if (was == First && s.SettleStage != First) landed = Vector3.Distance(drawnL, lStance) < 5e-3f;
            if (s.SettleStage == None)
            {
                ended = Vector3.Distance(drawnR, ra) < 2e-3f && Vector3.Distance(drawnL, la) < 2e-3f;
                break;
            }
        }
        return ended && up && landed && moved == 0 && Steps - steps == want;
    }

    private static bool CatchCheck()
    {
        const float dt = 1f / 60f, fade = 1f;
        Vector3 r0 = new(0.5f, -0.12f, 0f), l0 = new(-0.4f, 0.12f, 0f), rStance = new(0.02f, -0.12f, 0f), lStance = new(-0.02f, 0.12f, 0f);
        LegState s = default;
        s.SettleLoco = true;
        int steps = Steps, slid = 0;
        float liftR = -1f, landR = -1f, landL = -1f;
        bool ended = false;
        for (int i = 0; i < 240; i++)
        {
            float t = i * dt, w = MathF.Min(1f, t / fade);
            Vector3 ra = Vector3.Lerp(r0, rStance, w), la = Vector3.Lerp(l0, lStance, w);
            Feet(ref s, true, false, ra, la, rStance, lStance, MathF.Max(0f, fade - t), false, 0f, 1f, dt, out Vector3 dr, out Vector3 dl);
            Vector3 drawnR = ra + dr, drawnL = la + dl;
            if (liftR < 0f && dr.Z > 1e-3f) liftR = t;
            if (landR < 0f && liftR >= 0f && dr.Z < 1e-6f && Vector3.Distance(drawnR, rStance) < 5e-3f) landR = t;
            if (landL < 0f && landR >= 0f && dl.Z > 1e-3f) landL = 0f;
            if (landL == 0f && dl.Z < 1e-6f && Vector3.Distance(drawnL, lStance) < 5e-3f) landL = t;
            if (landR < 0f && Vector3.Distance(drawnL, l0) > 1e-3f) slid++;
            if (landL > 0f && t < fade && (Vector3.Distance(drawnR, rStance) > 5e-3f || Vector3.Distance(drawnL, lStance) > 5e-3f)) slid++;
            if (s.SettleStage == None)
            {
                ended = Vector3.Distance(drawnR, ra) < 2e-3f && Vector3.Distance(drawnL, la) < 2e-3f;
                break;
            }
        }
        return ended && slid == 0 && Steps - steps == 2 && liftR >= 0f && liftR <= 2f * dt
               && landR > 0.28f && landR < 0.34f && landL > 0.58f && landL < 0.66f;
    }

    private static bool TurnCheck() => Turns(3f) && Turns(-3f);

    private static bool Turns(float rate)
    {
        const float Dt = 1f / 60f;
        LegState s = default;
        int steps = Steps, slid = 0, first = 0;
        bool ended = false;
        Vector3 prevR = default, prevL = default;
        for (int i = 0; i < 180; i++)
        {
            float yaw = rate * Dt * Math.Min(i, 60);
            Vector3 x = new(MathF.Cos(yaw), MathF.Sin(yaw), 0f);
            Vector3 ra = 0.15f * x, la = -0.15f * x;
            Feet(ref s, true, false, ra, la, ra, la, 0f, true, i < 60 ? rate : 0f, 1f, Dt, out Vector3 dr, out Vector3 dl);
            Vector3 drawnR = ra + dr, drawnL = la + dl;
            bool upR = dr.Z > 1e-4f, upL = dl.Z > 1e-4f;
            if (first == 0 && (upR || upL)) first = upR ? 1 : -1;
            if (i > 0 && (upR && Vector3.Distance(drawnL, prevL) > 1e-4f || upL && Vector3.Distance(drawnR, prevR) > 1e-4f)) slid++;
            prevR = drawnR; prevL = drawnL;
            if (i == 179) ended = Vector3.Distance(drawnR, ra) < 2e-3f && Vector3.Distance(drawnL, la) < 2e-3f;
        }
        return first == (rate > 0f ? -1 : 1) && slid == 0 && Steps - steps == 3 && ended;
    }
}
