using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Stride warping (<c>anim.stride</c>), backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static unsafe class StrideWarp
{
    internal const float WarpMin = 0.6f, WarpMax = 1.6f;

    private const float SyntheticSpeed = 1.5f, SyntheticFloor = 0.08f;

    internal static void GatherRaw(
        IntPtr gob, in PoseService.Bones bones, bool paced, float groundScale, Vector3 mr, Vector3 ml, byte planted,
        ReadOnlySpan<PoseService.RunRate> rates, ref long seeded, ref nuint plantClip,
        out LegWalk walk, out int matched, out int started)
    {
        nuint prev = plantClip;
        GatherCore(gob, bones, paced, groundScale, mr, ml, planted, prev != 0, rates,
                   ref seeded, out GaitClip? lead, out _, out walk, out matched, out started);
        if (lead == null)
        {
            plantClip = 0;
            seeded = 0;
            return;
        }
        walk.Changed = lead.AnimId != prev;
        plantClip = lead.AnimId;
    }

    private static void GatherCore(
        IntPtr gob, in PoseService.Bones bones, bool paced, float groundScale, Vector3 mr, Vector3 ml, byte planted, bool walking,
        ReadOnlySpan<PoseService.RunRate> rates, ref long seeded,
        out GaitClip? leadOut, out AnimDef? leadAnimOut, out LegWalk walk, out int matched, out int started)
    {
        walk = default;
        leadOut = null;
        leadAnimOut = null;
        matched = 0;
        started = 0;
        float weight = 0f, strides = 0f, top = -1f;
        Vector3 dir = Vector3.Zero;
        GaitClip? lead = null;
        AnimDef? leadAnim = null;
        RunRef leadRun = default, freshRun = default;
        GaitClip? fresh = null;
        int n = PoseRig.RunCount(gob);
        for (int i = 0; i < n; i++)
        {
            RunRef r = PoseRig.Run(gob, i);
            if (r.IsNull || r.Clip is not { } anim) continue;
            GaitClip? c = GaitClips.For(anim, bones, r.PosScale, paced);
            float w = Math.Clamp(r.Blend, 0f, 1f);
            if (c is not { Walk: true } || !(w > 0f)) continue;
            weight += w;
            strides += w * Ratio(paced, groundScale, c.Speed, r.Rate);
            dir += w * c.Dir;
            if (w > top) { top = w; lead = c; leadAnim = anim; leadRun = r; }
            if (c.Cyclic && r.Blend < 1f && r.Id != seeded && Begun(r.Time, r.Rate, c.Length)) { fresh = c; freshRun = r; }
        }
        if (lead == null || weight < 1e-3f) return;
        walk.Present = true;
        walk.Weight = weight;
        walk.Strides = strides;
        walk.Dir = dir;
        walk.EngineRate = paced ? Stride.EngineRate(rates, leadRun) : 0f;
        walk.Authored = lead.Authored;
        leadOut = lead;
        leadAnimOut = leadAnim;
        float phase = leadRun.Time / lead.Length;
        if (fresh != null)
        {
            seeded = freshRun.Id;
            float p = fresh.Seed(walking, freshRun.Rate, mr, ml, planted);
            if (p >= 0f)
            {
                freshRun.Time = p * fresh.Length;
                if (freshRun.Id == leadRun.Id) phase = p; // the feet go by where the run is from here, not where it began
                if (walking) matched++; else started++;
            }
        }
        lead.Lead(ref walk, phase, leadRun.Rate);
    }

    internal static float Ratio(bool paced, float speed, float clipSpeed, float rate)
        => RustHost.AnimStrideWarpRatio(paced, speed, clipSpeed, rate);

    internal static bool Begun(float time, float rate, float length)
        => RustHost.AnimStrideWarpBegun(time, rate, length);

    internal static float Played(bool on, float u, bool back)
        => RustHost.AnimStrideWarpPlayed(on, u, back);

    internal struct Ahead
    {
        public bool Swing;
        public Vector2 At;
        public float U;
    }

    internal static float SecondsTo(float phase, float down, float length, float rate)
        => RustHost.AnimStrideWarpSecondsTo(phase, down, length, rate);

    internal static float RateShare(float k, float engine) => RustHost.AnimStrideWarpRateShare(k, engine);

    internal static (float Rate, float Stride) Pace(float k) => RustHost.AnimStrideWarpPace(k);

    internal static Vector3 Warp(Vector3 a, Vector3 hip, Vector3 dir, float floor, float stride, float w)
        => RustHost.AnimStrideWarpAnkle(a, hip, dir, floor, stride, w);

    internal static bool SelfCheck()
    {
        (float r1, float s1) = Pace(1f);
        (float r15, float s15) = Pace(1.5f);
        (float r3, float s3) = Pace(3f);
        (float rs, float ss) = Pace(0.36f);
        bool paces = MathF.Abs(r1 - 1f) < 1e-5f && MathF.Abs(s1 - 1f) < 1e-5f
                     && MathF.Abs(r15 - 1.224745f) < 1e-4f && MathF.Abs(s15 - 1.224745f) < 1e-4f
                     && MathF.Abs(r3 - 2.142857f) < 1e-4f && MathF.Abs(s3 - 1.4f) < 1e-5f
                     && MathF.Abs(rs - 0.514286f) < 1e-4f && MathF.Abs(ss - 0.7f) < 1e-5f;

        // The synthetic walk a tenth of a cycle in, its right foot down in front; from a stand it starts as that foot lands.
        GaitClip walk = GaitClip.Synthetic(0.85f, SyntheticFloor, SyntheticSpeed, 0.12f);
        Vector3 fore = new(0.1f, 0.3f, SyntheticFloor), aft = new(-0.1f, -0.45f, SyntheticFloor);
        bool seeds = MathF.Abs(walk.Seed(walking: true, 1f, fore, aft, planted: 1) - 0.1f) < 0.05f
                     && MathF.Abs(walk.Seed(walking: false, 1f, fore, aft, planted: 3) - 0.06f) < 0.05f;
        bool ahead = MathF.Abs(SecondsTo(0.9f, 0.1f, 1.2f, 1.5f) - 0.16f) < 1e-5f && MathF.Abs(SecondsTo(0.2f, 0.5f, 1f, 1f) - 0.3f) < 1e-5f;
        bool held = RateShare(0.02f, 1f) == 0.5f && MathF.Abs(RateShare(0.02f, 1.4f) - 0.5f) < 1e-6f
                    && MathF.Abs(RateShare(0.36f, 1f) - 0.514286f) < 1e-4f && MathF.Abs(RateShare(1f, 1f) - 1f) < 1e-5f;
        return paces && held && seeds && ahead;
    }
}
