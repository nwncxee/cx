using System;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>Where a creature's movement comes from.</summary>
internal enum GaitMode : byte { None, Driving, ClientPath, ServerPath }

/// <summary>
/// The engine's own locomotion signals, backed by Rust (<c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static unsafe class Gait
{
    internal const float Floor = 0.1f;

    internal static void Read(ref PoseService.Slot s, IntPtr creature, IntPtr gob, int anim, bool tracked)
    {
        bool seen = tracked && s.GaitSeen;
        int wasAnim = s.GaitAnim;
        float wasFactor = s.GaitFactor, wasSpeed = s.GaitSpeed;
        bool wasMoving = s.Gait != GaitMode.None;

        s.Gait = GaitMode.None;
        s.GaitSpeed = s.GaitAccel = s.GaitPhase = s.GaitCycle = s.GaitFactor = 0f;
        s.Starting = false;
        s.GaitAnim = anim;
        s.GaitSeen = creature != IntPtr.Zero;
        if (creature == IntPtr.Zero) return;

        if (!RustHost.AnimGaitReadCreature(creature, anim, out byte mode, out float speed, out float factor, out uint ms))
            return;

        bool driving = (GaitMode)mode == GaitMode.Driving;
        s.Gait = (GaitMode)mode;
        s.GaitFactor = factor;
        s.GaitSpeed = speed;
        s.GaitAccel = seen && wasMoving ? Accel(s.GaitSpeed, wasSpeed, ms) : 0f;
        s.Starting = seen && (PoseService.IsLocomotion(anim) && !PoseService.IsLocomotion(wasAnim)
                              || wasMoving && !driving && factor >= Floor && wasFactor < Floor);

        RunRef run = Driven(gob);
        if (run.IsNull) return;
        float len = run.Length;
        if (!(len > 0f)) return;
        s.GaitCycle = len;
        s.GaitPhase = Math.Clamp(run.Time / len, 0f, 1f);
    }

    internal static float Rate(int anim, CNWCCreature c) => RustHost.AnimGaitRate(anim, c.Ptr);

    internal static float Accel(float speed, float was, uint ms) => RustHost.AnimGaitAccel(speed, was, ms);

    internal static float Remaining(CNWCCreature c) => RustHost.AnimGaitRemaining(c.Ptr);

    internal static RunRef Driven(IntPtr gob)
    {
        for (int i = PoseRig.RunCount(gob) - 1; i >= 0; i--)
        {
            RunRef r = PoseRig.Run(gob, i);
            if (r.IsNull || (r.Flags & (EngineLayout.AnimRunQueued | EngineLayout.AnimRunFadingOut)) != 0) continue;
            return r;
        }
        return default;
    }

    internal static bool SelfCheck()
    {
        float up = Accel(0.3f, 0.2f, 50);
        float cruise = Accel(2f, 2f, 7);
        float down = Accel(1f, 1.1f, 50);
        return up > 0f && MathF.Abs(up - 2f) < 0.01f && cruise == 0f && down < 0f && MathF.Abs(down + 2f) < 0.01f;
    }
}
