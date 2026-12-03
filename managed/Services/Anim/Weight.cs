using System;
using System.Numerics;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// The acceleration the weight cues read, backed by Rust (<c>cx_core::legs_core::weight_cue</c>).
/// </summary>
internal static class Weight
{
    private const float MaxCue = 4f;
    private const float WalkRate = 2f;

    internal static void Step(ref PoseService.Slot s, bool reset, float dt)
        => s.Cue = RustHost.AnimWeightCue((byte)s.Gait, s.Accel, s.GaitAccel, reset, dt);

    internal static bool SelfCheck()
    {
        const float Dt = 1f / 60f;

        PoseService.Slot c = default;
        c.Gait = GaitMode.ClientPath;
        c.GaitSpeed = WalkRate;
        float cruiseDip = 0f, cruiseSwing = 0f;
        for (int i = 0; i < 120; i++)
        {
            Step(ref c, i == 0, Dt);
            cruiseDip = MathF.Max(cruiseDip, MathF.Abs(Mass.Advance(ref c.Leg, c.Cue, 0f, 1f, Dt)));
            Follow.Advance(ref c, Vector3.Zero, new Vector3(0f, c.Cue, 0f), true, i == 0, Dt);
            cruiseSwing = MathF.Max(cruiseSwing, c.ArmR.Length());
        }
        if (!(cruiseDip < 1e-4f && cruiseSwing < 1e-4f)) return false;

        float ramp = Held(GaitMode.ClientPath, WalkRate, 54, Dt), ease = Held(GaitMode.Driving, -WalkRate, 57, Dt);
        if (!(ramp < -0.012f && ramp > -0.020f && ease < -0.012f && ease > -0.020f)) return false;
        if (!(UpperBody.LeanTarget(WalkRate, 0f, WalkRate, 0f, true, UpperBody.Ahead).X < 0f
              && UpperBody.LeanTarget(WalkRate, 0f, -WalkRate, 0f, true, UpperBody.Ahead).X == 0f)) return false;

        PoseService.Slot d = default;
        d.Gait = GaitMode.Driving;
        d.GaitSpeed = WalkRate;
        d.Accel = 3f;
        Step(ref d, false, Dt);
        PoseService.Slot n = default;
        n.Accel = 3f;
        Step(ref n, false, Dt);
        PoseService.Slot big = default;
        big.Gait = GaitMode.ServerPath;
        big.GaitAccel = 8f;
        Step(ref big, false, Dt);
        return d.Cue == 0f && n.Cue == 3f && big.Cue == MaxCue;
    }

    private static float Held(GaitMode mode, float accel, int frames, float dt)
    {
        PoseService.Slot s = default;
        s.Gait = mode;
        s.GaitAccel = accel;
        float worst = 0f;
        for (int i = 0; i < frames; i++)
        {
            Step(ref s, false, dt);
            worst = MathF.Min(worst, Mass.Advance(ref s.Leg, s.Cue, 0f, 1f, dt));
        }
        return worst;
    }
}
