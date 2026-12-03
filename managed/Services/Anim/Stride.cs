using System;
using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// The playback-rate half of stride matching, backed by Rust (<c>cx_core::legs_core</c> / <c>cx_host::services::anim_bridge</c>).
/// </summary>
internal static class Stride
{
    internal const int TrackedRuns = 4;
    private const float SameLength = 1e-3f;
    private const uint FadingOut = 0x1;  // not-an-offset: a flag bit
    private const uint Looping = 0x4;    // not-an-offset: a flag bit

    internal static (float Strided, float Synced, float Unlocked) Period(int frames)
        => RustHost.AnimStridePeriod(frames);

    internal static void Pre(ref PoseService.Slot s, IntPtr gob)
    {
        float f = Of(s);
        Scale(ref s, gob, f);
        if (f != 1f) RustHost.AnimStrideAddStrided();
    }

    internal static float Of(in PoseService.Slot s) => AnimKnobs.Stride.V && (s.Loco || s.Shuffling) ? s.RateNext : 1f;

    internal static void Scale(ref PoseService.Slot s, IntPtr gob, float f)
    {
        int n = Math.Min(PoseRig.RunCount(gob), TrackedRuns);
        Span<PoseService.RunRate> rates = s.Rates;
        Span<PoseService.RunRate> keep = stackalloc PoseService.RunRate[TrackedRuns];
        int kept = 0;
        for (int i = 0; i < n; i++)
        {
            RunRef r = PoseRig.Run(gob, i);
            if (r.IsNull) continue;
            float cur = r.Rate, baseRate = cur;
            long id = r.Id;
            for (int k = 0; k < TrackedRuns; k++)
                if (rates[k].Id == id) { if (cur == rates[k].Written) baseRate = rates[k].Engine; break; }
            float want = baseRate * f;
            if (want != cur) r.Rate = want;
            keep[kept++] = new PoseService.RunRate { Id = id, Engine = baseRate, Written = want };
        }
        for (int k = 0; k < TrackedRuns; k++) rates[k] = k < kept ? keep[k] : default;
    }

    internal static void Sync(IntPtr gob, IntPtr body, ref PoseService.Slot b, bool tracked, float f, float lead = 0f)
    {
        int n = PoseRig.RunCount(gob), bn = PoseRig.RunCount(body);
        if (n == 0 || bn == 0) return;
        bool phase = AnimKnobs.SyncAttach.V;
        if (!phase && f == 1f) return;
        for (int i = 0; i < n; i++)
        {
            RunRef r = PoseRig.Run(gob, i);
            if (r.IsNull) continue;
            RunRef br = Match(r, body, bn, i);
            if (br.IsNull) continue;
            float rate = br.Rate;
            long id = br.Id;
            if (tracked)
            {
                Span<PoseService.RunRate> rates = b.Rates;
                for (int k = 0; k < TrackedRuns; k++)
                    if (rates[k].Id == id) { if (rate == rates[k].Written) rate = rates[k].Engine; break; }
            }
            r.Rate = rate * f;
            if (!phase) continue;
            if (MathF.Abs(r.Length - br.Length) > SameLength) RustHost.AnimStrideAddUnlocked();
            r.Time = LockedTime(r.Time, r.Length, br.Time, br.Length, lead * r.Rate, (r.Flags & Looping) != 0);
            if (((r.Flags ^ br.Flags) & FadingOut) == 0)
            {
                r.Blend = br.Blend;
                r.BlendTime = br.BlendTime;
            }
            RustHost.AnimStrideAddSynced();
        }
    }

    internal static float LockedTime(float own, float ownLength, float body, float bodyLength, float lead, bool looping)
        => RustHost.AnimStrideLockedTime(own, ownLength, body, bodyLength, lead, looping);

    internal static bool SelfCheck()
        => LockedTime(1.7f, 2.4f, 0.1f, 1.2f, 0f, true) == 1.7f && LockedTime(0.2f, 2.4f, 2.3f, 1.2f, 0f, true) == 0.2f
        && MathF.Abs(LockedTime(0.5f, 1.2f, 0.9f, 1.2f, 0.1f, true) - 0.8f) < 1e-5f
        && MathF.Abs(LockedTime(0.5f, 1.2f, 0.05f, 1.2f, 0.1f, true) - 1.15f) < 1e-5f
        && LockedTime(0.5f, 1.2f, 0.05f, 1.2f, 0.1f, false) == 0f;

    private static RunRef Match(in RunRef run, IntPtr body, int bn, int at)
    {
        RunRef same = at < bn ? PoseRig.Run(body, at) : default;
        if (run.SameName(same)) return same;
        for (int j = 0; j < bn; j++)
        {
            if (j == at) continue;
            RunRef br = PoseRig.Run(body, j);
            if (run.SameName(br)) return br;
        }
        return default;
    }

    internal static float EngineRate(in PoseService.Slot s, RunRef r)
    {
        ReadOnlySpan<PoseService.RunRate> rates = s.Rates;
        return EngineRate(rates, r);
    }

    internal static float EngineRate(ReadOnlySpan<PoseService.RunRate> rates, RunRef r)
    {
        float cur = r.Rate;
        long id = r.Id;
        for (int k = 0; k < TrackedRuns; k++)
            if (rates[k].Id == id) return cur == rates[k].Written ? rates[k].Engine : cur;
        return cur;
    }
}
