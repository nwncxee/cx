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
    internal static float Accel(float speed, float was, uint ms) => RustHost.AnimGaitAccel(speed, was, ms);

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
