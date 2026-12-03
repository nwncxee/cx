using System;
using System.Numerics;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Mass (<c>anim.mass</c>), backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static unsafe class Mass
{
    private const float DipHz = 2f, DipZeta = 0.6f;
    private const float ChestHz = 1.6f, ChestZeta = 0.5f;

    internal static int Loaded
    {
        get => RustHost.AnimMassLoaded();
        set => RustHost.AnimMassSetLoaded(value);
    }

    internal static float Step(ref LegState s, float cue, float rise, float scale, bool on, bool gated, bool snap, float dt)
    {
        fixed (LegState* ps = &s) return RustHost.AnimMassStep(ps, cue, rise, scale, on, gated, snap, dt);
    }

    internal static float Advance(ref LegState s, float cue, float rise, float scale, float dt)
    {
        fixed (LegState* ps = &s) return RustHost.AnimMassAdvance(ps, cue, rise, scale, dt);
    }

    internal static float Load(float accel, float lift) => RustHost.AnimMassLoad(accel, lift);

    internal static void Chest(ref Vector2 lean, ref Vector2 v, Vector2 target, float dt)
        => RustHost.AnimMassChest(ref lean, ref v, target, dt);

    internal static void Settle(ref float x, ref float v, float target, float hz, float zeta, float dt)
        => RustHost.AnimMassSettle(ref x, ref v, target, hz, zeta, dt);

    internal static bool SelfCheck()
    {
        const float dt = 1f / 60f;
        bool springs = StepResponse(DipHz, DipZeta, 0.12f, 0.5f) && StepResponse(ChestHz, ChestZeta, 0.2f, 0.7f);

        PoseService.Slot s = default;
        float start = 0f, steady = 0f, stop = 0f, lift = 0f, rest = 0f;
        for (int i = 0; i < 330; i++)
        {
            float t = i * dt, speed = t >= 0.2f && t < 3.2f ? 2f : 0f;
            PoseService.Motion(ref s, new Vector3(0f, speed * dt, 0f), Vector3.UnitY, false, dt);
            Weight.Step(ref s, false, dt);
            float dip = Advance(ref s.Leg, s.Cue, 0f, 1f, dt);
            if (t < 1f) start = MathF.Min(start, dip);
            else if (t >= 2f && t < 3.2f) steady = MathF.Max(steady, MathF.Abs(dip));
            else if (t >= 3.2f)
            {
                stop = MathF.Min(stop, dip);
                lift = MathF.Max(lift, dip);
                if (t >= 4.7f) rest = MathF.Max(rest, MathF.Abs(dip));
            }
        }
        bool walk = start < -0.01f && steady < 0.001f && stop < -0.01f && lift <= 0.12f * -stop && rest < 0.001f;

        LegState d = default;
        float descent = 0f, land = 0f;
        for (int i = 0; i < 180; i++)
        {
            float t = i * dt, dip = Advance(ref d, 0f, t < 1.5f ? -dt : 0f, 1f, dt);
            if (t >= 1f && t < 1.5f) descent = MathF.Max(descent, MathF.Abs(dip));
            else if (t >= 1.5f) land = MathF.Min(land, dip);
        }
        return springs && walk && descent < 0.001f && land < -0.005f;
    }

    private static bool StepResponse(float hz, float zeta, float over, float settle)
    {
        const float dt = 1f / 60f;
        float x = 0f, v = 0f, peak = 0f, late = 0f;
        for (int i = 1; i <= 120; i++)
        {
            Settle(ref x, ref v, 1f, hz, zeta, dt);
            peak = MathF.Max(peak, x);
            if (i * dt >= settle) late = MathF.Max(late, MathF.Abs(x - 1f));
        }
        return peak > 1f && peak <= 1f + over && late < 0.05f;
    }
}
