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
    internal const float RateMin = 0.75f, RateMax = 1.35f;
    internal const float StrideMin = 0.7f, StrideMax = 1.4f;
    internal const float WarpMin = 0.6f, WarpMax = 1.6f;

    private const float LiftBend = 0.02f;
    private const float SyntheticSpeed = 1.5f, SyntheticFloor = 0.08f;

    internal static string Period(int frames)
    {
        (int walks, int others) = GaitClips.Count;
        return RustHost.AnimStrideWarpPeriod(frames, walks, others);
    }

    internal static void Step(ref LegState s, in LegFrame f, ref LegPose p, out Vector3 dR, out Vector3 dL)
    {
        fixed (LegState* ps = &s)
        fixed (LegFrame* pf = &f)
        fixed (LegPose* pp = &p)
            RustHost.AnimStrideWarpStep(ps, pf, pp, out dR, out dL);
    }

    internal static void Dropped(float drop) => RustHost.AnimStrideWarpDropped(drop);

    internal static void Gather(ref PoseService.Slot s, IntPtr gob, in PoseService.Bones bones, ref LegFrame f, Vector3 mr, Vector3 ml)
    {
        f.Walk = default;
        if (f.Gated || f.Snap || !f.Knobs.Stride || s.Leg.SettleStage != Settle.None) { Forget(ref s); return; }
        ReadOnlySpan<PoseService.RunRate> rates = s.Rates;
        GatherCore(gob, bones, f.Paced, f.Ground / f.Scale, mr, ml, rates,
                   ref s.Seeded, out GaitClip? lead, out AnimDef? leadAnim, out f.Walk, out int matched, out int started);
        if (lead == null || leadAnim == null) { Forget(ref s); return; }
        f.Walk.Changed = !ReferenceEquals(leadAnim, s.PlantClip);
        s.PlantClip = leadAnim;
        for (int i = 0; i < matched; i++) RustHost.AnimStrideWarpAddMatched();
        for (int i = 0; i < started; i++) RustHost.AnimStrideWarpAddStarted();
    }

    internal static void GatherRaw(
        IntPtr gob, in PoseService.Bones bones, bool paced, float groundScale, Vector3 mr, Vector3 ml,
        ReadOnlySpan<PoseService.RunRate> rates, ref long seeded, ref nuint plantClip,
        out LegWalk walk, out int matched, out int started)
    {
        nuint prev = plantClip;
        GatherCore(gob, bones, paced, groundScale, mr, ml, rates,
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
        IntPtr gob, in PoseService.Bones bones, bool paced, float groundScale, Vector3 mr, Vector3 ml,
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
        RunRef leadRun = default, freshRun = default, otherRun = default;
        GaitClip? fresh = null, other = null;
        float otherW = -1f;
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
            else if (w > otherW) { otherW = w; other = c; otherRun = r; }
        }
        if (lead == null || weight < 1e-3f) return;
        float phase = leadRun.Time / lead.Length;
        walk.Present = true;
        walk.Weight = weight;
        walk.Strides = strides;
        walk.Dir = dir;
        walk.LeadDir = lead.Dir;
        walk.Speed = lead.Speed;
        walk.EngineRate = paced ? Stride.EngineRate(rates, leadRun) : 0f;
        walk.Rate = leadRun.Rate;
        walk.Phase = phase;
        walk.Length = lead.Length;
        walk.Cyclic = lead.Cyclic;
        walk.Authored = lead.Authored;
        walk.FloorR = lead.FloorR;
        walk.FloorL = lead.FloorL;
        walk.LegLength = lead.LegLength;
        walk.DownR = lead.DownR;
        walk.DownL = lead.DownL;
        walk.LandR = lead.LandR;
        walk.LandL = lead.LandL;
        walk.ContactR = lead.Contact(true, phase);
        walk.ContactL = lead.Contact(false, phase);
        walk.SwingR = lead.Swing(true, phase);
        walk.SwingL = lead.Swing(false, phase);
        leadOut = lead;
        leadAnimOut = leadAnim;
        if (fresh != null) SeedPhase(ref seeded, fresh, freshRun, other, otherRun, mr, ml, ref matched, ref started);
    }

    private static void Forget(ref PoseService.Slot s)
    {
        s.PlantClip = null;
        s.Seeded = 0L;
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

    private static void SeedPhase(
        ref long seeded, GaitClip clip, RunRef run, GaitClip? from, RunRef fromRun,
        Vector3 mr, Vector3 ml, ref int matched, ref int started)
    {
        seeded = run.Id;
        float p;
        if (from != null)
        {
            if (!(from.DownR >= 0f) || !(clip.DownR >= 0f) || !(from.Length > 0f)) return;
            p = Matched(fromRun.Time / from.Length, from.DownR, clip.DownR);
            matched++;
        }
        else if (run.Rate < 0f)
        {
            if (!(clip.UpR >= 0f) || !(clip.UpL >= 0f)) return;
            p = StartBack((mr.X - ml.X) * clip.Dir.X + (mr.Y - ml.Y) * clip.Dir.Y <= 0f, clip.UpR, clip.UpL);
            started++;
        }
        else
        {
            if (!(clip.DownR >= 0f) || !(clip.DownL >= 0f)) return;
            p = Start((mr.X - ml.X) * clip.Dir.X + (mr.Y - ml.Y) * clip.Dir.Y >= 0f, clip.DownR, clip.DownL);
            started++;
        }
        run.Time = p * clip.Length;
    }

    internal static float Matched(float phase, float oldDown, float newDown)
        => RustHost.AnimStrideWarpMatched(phase, oldDown, newDown);

    internal static float Start(bool rightInFront, float downR, float downL)
        => RustHost.AnimStrideWarpStart(rightInFront, downR, downL);

    internal static float StartBack(bool rightInFront, float upR, float upL)
        => RustHost.AnimStrideWarpStartBack(rightInFront, upR, upL);

    internal static float SecondsTo(float phase, float down, float length, float rate)
        => RustHost.AnimStrideWarpSecondsTo(phase, down, length, rate);

    internal static float RateShare(float k, float engine) => RustHost.AnimStrideWarpRateShare(k, engine);

    internal static (float Rate, float Stride) Pace(float k) => RustHost.AnimStrideWarpPace(k);

    internal static Vector3 Warp(Vector3 a, Vector3 hip, Vector3 dir, float floor, float stride, float w)
        => RustHost.AnimStrideWarpAnkle(a, hip, dir, floor, stride, w);

    internal static void Rebase(ref Footing f, float u)
    {
        fixed (Footing* pf = &f) RustHost.AnimStrideWarpRebase(pf, u);
    }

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

        bool seeds = MathF.Abs(Matched(0.1f, 0.8f, 0.5f) - 0.8f) < 1e-5f && MathF.Abs(Matched(0.9f, 0.8f, 0.5f) - 0.6f) < 1e-5f
                     && MathF.Abs(Start(true, 0.5f, 0.999f) - 0.56f) < 1e-5f && MathF.Abs(Start(false, 0.5f, 0.999f) - 0.059f) < 1e-4f;
        bool ahead = MathF.Abs(SecondsTo(0.9f, 0.1f, 1.2f, 1.5f) - 0.16f) < 1e-5f && MathF.Abs(SecondsTo(0.2f, 0.5f, 1f, 1f) - 0.3f) < 1e-5f;
        bool held = RateShare(0.02f, 1f) == 0.5f && MathF.Abs(RateShare(0.02f, 1.4f) - 0.5f) < 1e-6f
                    && MathF.Abs(RateShare(0.36f, 1f) - 0.514286f) < 1e-4f && MathF.Abs(RateShare(1f, 1f) - 1f) < 1e-5f;
        return paces && held && seeds && ahead && Walks();
    }

    private static bool Walks()
    {
        GaitClip c = GaitClip.Synthetic(0.85f, SyntheticFloor, SyntheticSpeed, 0.12f);
        if (!c.Walk) return false;
        const float Dt = 1f / 60f, Leg = 0.9f;
        Vector3 hip = new(0f, 0f, 0.85f);
        float t = 0f, body = 0f, rateNext = Pace(0.75f / SyntheticSpeed).Rate, worstSlide = 0f, worstBend = 0f;
        int drags = 0;
        Span<Footing> feet = stackalloc Footing[2];
        Span<Vector2> p1 = stackalloc Vector2[2], p2 = stackalloc Vector2[2], d1 = stackalloc Vector2[2], d2 = stackalloc Vector2[2];
        Span<bool> was = stackalloc bool[2], held = stackalloc bool[2];
        for (int n = 0; n < 240; n++)
        {
            float time = n * Dt;
            float g = time < 1f ? 0.75f + 2.25f * time : time < 2f ? 3f : time < 3f ? 3f - 2.25f * (time - 2f) : 0.75f;
            float rate = rateNext;
            t += rate * Dt;
            body += g * Dt;
            float k = g / SyntheticSpeed;
            rateNext = Pace(k).Rate;
            float phase = t, stride = Math.Clamp(k / rate, WarpMin, WarpMax);
            bool steady = time is > 1.2f and < 2f or > 3.2f;
            for (int side = 0; side < 2; side++)
            {
                bool right = side == 0;
                float own = right ? phase : phase + 0.5f, x = right ? 0.1f : -0.1f;
                bool stance = own - MathF.Floor(own) < 0.6f;
                Vector3 a = GaitClip.SyntheticFoot(own, x, SyntheticFloor, SyntheticSpeed, 0.12f);
                Vector3 w = Warp(a, hip, Vector3.UnitY, SyntheticFloor, stride, 1f);
                Vector2 p = new(w.X, w.Y + body);
                Vector3 thigh = new(x, body, hip.Z), ankle = new(a.X, a.Y + body, a.Z);
                bool contact = c.Contact(right, phase);
                var limits = new HoldLimits
                {
                    Hip = thigh, Reach = MathF.Max(Legs.Reach * Leg, Vector3.Distance(thigh, ankle)), Cap = Legs.MaxDrop * Leg,
                    Sink = Legs.HoldSink * Leg, Hold = Legs.HoldShare * Leg, Lift = Legs.StepLift,
                };
                held[side] = feet[side].Stage == Footing.Held;
                Vector3 off = Legs.Hold(ref feet[side], contact, c.Swing(right, phase), new Vector3(p, w.Z), MathF.PI / 2f, limits, Dt,
                                        out _, out _, out _);
                Vector2 drawn = p + new Vector2(off.X, off.Y);
                if (steady && stance && was[side]) worstSlide = MathF.Max(worstSlide, Vector2.Distance(p, p1[side]) / Dt / g);
                if (contact && n > 0 && off.Z < 1e-4f && Vector2.Distance(drawn, d1[side]) > 1e-4f && feet[side].Stage == Footing.Held
                    && held[side]) drags++;
                if (n >= 2)
                {
                    float ex = (drawn - 2f * d1[side] + d2[side]).Length() - (p - 2f * p1[side] + p2[side]).Length();
                    worstBend = MathF.Max(worstBend, ex);
                }
                was[side] = stance;
                p2[side] = p1[side];
                p1[side] = p;
                d2[side] = d1[side];
                d1[side] = drawn;
            }
        }
        return worstSlide < 0.02f && worstBend < LiftBend && drags == 0;
    }
}
