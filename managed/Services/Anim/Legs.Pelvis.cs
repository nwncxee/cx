using System;
using System.Numerics;
using CX.Framework;

namespace CX.Services.Anim;

internal static unsafe partial class Legs
{
    internal const float Reach = 0.97f;
    internal const float MaxDrop = 0.12f;

    private static float Pelvis(ref LegState s, in LegFrame f, in LegPose p, float upR, float upL)
    {
        fixed (LegState* ps = &s)
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
            return RustHost.AnimLegsPelvis(ps, pf, pp, upR, upL);
    }

    internal static float Stretch(in LegFrame f, in LegPose p, bool right)
    {
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
            return RustHost.AnimLegsStretch(pf, pp, right);
    }

    internal static float Need(Vector3 d, float reach, float cap) => RustHost.AnimLegsNeed(d, reach, cap);

    internal static bool PelvisCheck()
    {
        Vector3 down = new(0f, 0f, -0.77f);
        bool need = Need(down + new Vector3(0f, 0.3f, 0f), 0.873f, 0.108f) == 0f
                    && MathF.Abs(Need(down + new Vector3(0f, 0.5f, 0f), 0.873f, 0.108f) - 0.054368f) < 1e-4f
                    && Need(down + new Vector3(0f, 1f, 0f), 0.873f, 0.108f) == 0.108f;
        const float Dt = 1f / 60f;
        LegState s = default;
        LegFrame f = default;
        f.Dt = Dt;
        f.Scale = 1f;
        f.Walk.Present = true;
        f.Walk.LegLength = 0.9f;
        f.RThigh = new Vector3(0.1f, 0f, 0.85f);
        f.LThigh = new Vector3(-0.1f, 0f, 0.85f);
        f.RAnkle = new Vector3(0.1f, 0f, 0.08f);
        f.LAnkle = new Vector3(-0.1f, 0f, 0.08f);
        LegPose p = default;
        p.Legs = Quaternion.Identity;
        float prev = 0f, step = 0f, deep = 0f, high = 1f, after = 1f;
        float deepR = 0f, deepL = 0f;
        for (int n = 0; n < 240; n++)
        {
            float t = n * Dt, c = t % 1f;
            p.WarpR = t < 3f && c < 0.1f ? new Vector3(0f, 0.5f, 0f) : Vector3.Zero;
            p.WarpL = t < 3f && c >= 0.5f && c < 0.6f ? new Vector3(0f, 0.5f, 0f) : Vector3.Zero;
            float d = Pelvis(ref s, f, p, 0f, 0f);
            step = MathF.Max(step, MathF.Abs(d - prev));
            prev = d;
            if (t >= 2f && t < 3f)
            {
                if (c < 0.5f) deepR = MathF.Max(deepR, d); else deepL = MathF.Max(deepL, d);
                if (c % 0.5f > 0.45f) high = MathF.Min(high, d);
            }
            if (t >= 3.5f - 1e-4f) after = d;
        }
        deep = MathF.Min(deepR, deepL);
        return need && step < 0.25f * 0.054368f && deep > 0.04f && high < 0.002f && after == 0f;
    }
}
