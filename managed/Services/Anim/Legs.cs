using System;
using System.Numerics;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// The leg solve, backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static unsafe partial class Legs
{
    internal static void Examples(ExtenderLog log)
    {
        LegsApprovedExamples.Run(log);
        LegsRegress.Run(log);
    }

    internal static void Step(ref LegState s, in LegFrame f, out LegPose p)
    {
        p = default;
        fixed (LegState* ps = &s)
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
            RustHost.AnimLegsStep(ps, pf, pp);
    }

    internal static void Turn(ref LegState s, in LegFrame f, out LegPose p)
    {
        p = default;
        fixed (LegState* ps = &s)
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
            RustHost.AnimLegsTurn(ps, pf, pp);
    }

    internal static void Stride(ref LegState s, in LegFrame f, ref LegPose p)
    {
        fixed (LegState* ps = &s)
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
            RustHost.AnimLegsStride(ps, pf, pp);
    }

    internal static bool Gap(float unseen, float moved, float turned, float scale)
        => RustHost.AnimLegsGap(unseen, moved, turned, scale);

    internal static void Place(ref LegState s, in LegFrame f, ref LegPose p)
    {
        fixed (LegState* ps = &s)
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
            RustHost.AnimLegsPlace(ps, pf, pp);
    }

    internal static void Spread(float floor, float lift, ref float offR, ref float offL)
        => RustHost.AnimLegsSpread(floor, lift, ref offR, ref offL);

    internal static bool Placing(in LegFrame f)
    {
        fixed (LegFrame* pf = &f) return RustHost.AnimLegsPlacing(pf);
    }

    internal static bool Tilting(in LegFrame f)
    {
        fixed (LegFrame* pf = &f) return RustHost.AnimLegsTilting(pf);
    }

    internal static void Targets(in LegFrame f, in LegPose p, out bool hr, out float tr, out bool hl, out float tl)
    {
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
            RustHost.AnimLegsTargets(pf, pp, out hr, out tr, out hl, out tl);
    }

    internal static void Axes(Quaternion adj, out Vector3 fwd, out Vector3 fwdH, out Vector3 right)
        => RustHost.AnimLegsAxes(adj, out fwd, out fwdH, out right);

    private const float WalkSpeed = 1.5f, WalkFloor = 0.08f, WalkLift = 0.12f, WalkStance = 0.6f;

    internal static bool SelfCheck()
    {
        const float Dt = 1f / 60f;
        LegState s = default;
        float worst = 0f, body = 0f;
        int touchdowns = 0, iks = 0;
        for (int n = 0; n < 240; n++)
        {
            float t = n * Dt, phase = t - MathF.Floor(t);
            Vector3 origin = new(0f, WalkSpeed * t, 0f);
            LegFrame f = default;
            f.Dt = Dt;
            f.Tracked = n > 0;
            f.Knobs = new LegKnobs { Stride = true, FootIk = true, MaxSlope = 0.5f, Lift = 0.25f, Mass = true };
            f.Origin = origin;
            f.Facing = Quaternion.Identity;
            f.FwdH = Vector3.UnitY;
            f.Right = Vector3.UnitX;
            f.Scale = 1f;
            f.Ground = WalkSpeed;
            f.Weight = 1f;
            f.Vel = new Vector2(0f, WalkSpeed);
            f.Loco = f.Paced = f.Hips = true;
            f.RAnkle = origin + GaitClip.SyntheticFoot(phase, 0.1f, WalkFloor, WalkSpeed, WalkLift);
            f.LAnkle = origin + GaitClip.SyntheticFoot(phase + 0.5f, -0.1f, WalkFloor, WalkSpeed, WalkLift);
            f.RThigh = origin + new Vector3(0.1f, 0f, 0.85f);
            f.LThigh = origin + new Vector3(-0.1f, 0f, 0.85f);
            f.Walk = new LegWalk
            {
                Present = true, Weight = 1f, Strides = 1f, Dir = Vector3.UnitY, LeadDir = Vector3.UnitY, Speed = WalkSpeed,
                EngineRate = 1f, Rate = 1f, Phase = phase, Length = 1f, Cyclic = true, Authored = true, Changed = n == 0,
                FloorR = WalkFloor, FloorL = WalkFloor, LegLength = 0.9f, DownR = 0f, DownL = 0.5f,
                LandR = new Vector3(0.1f, 0.45f, WalkFloor), LandL = new Vector3(-0.1f, 0.45f, WalkFloor),
                ContactR = Stance(phase), ContactL = Stance(phase + 0.5f), SwingR = Swing(phase), SwingL = Swing(phase + 0.5f),
            };
            Flat(ref f.FloorR);
            Flat(ref f.FloorL);
            Step(ref s, f, out LegPose p);
            worst = MathF.Max(worst, MathF.Max(p.DeltaR.Length(), p.DeltaL.Length()));
            body = MathF.Max(body, MathF.Abs(p.Body));
            if (p.Touchdown) touchdowns++;
            if (p.Ik) iks++;
        }
        return s.Planting && touchdowns >= 6 && worst < 1e-4f && body < 1e-6f && iks == 0;
    }

    private static bool Stance(float phase) => phase - MathF.Floor(phase) < WalkStance;

    private static float Swing(float phase)
    {
        float q = phase - MathF.Floor(phase);
        return q < WalkStance ? 1f : (q - WalkStance) / (1f - WalkStance);
    }

    private static void Flat(ref FootFloor floor)
    {
        floor.Add(new FloorSample(true, 0f));
        floor.Land = new FloorSample(true, 0f);
        floor.NewF = floor.NewS = true;
        floor.SlopeF = floor.SlopeS = 0f;
    }
}
