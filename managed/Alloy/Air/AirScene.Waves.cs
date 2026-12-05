using System;
using System.Numerics;

namespace CX.Alloy;

/// <summary>Fixed-capacity GPU shockwave and smooth wake ring buffers held on <see cref="AirSceneState"/>.</summary>
internal sealed class AirWaves
{
    public readonly Vector3[] Center = new Vector3[AirScene.MaxWaves];
    public readonly float[] TargetR = new float[AirScene.MaxWaves];
    public readonly float[] Elapsed = new float[AirScene.MaxWaves];
    public readonly float[] Phase = new float[AirScene.MaxWaves];
    public readonly float[] GlowScale = new float[AirScene.MaxWaves];
    public readonly Vector3[] Tint = new Vector3[AirScene.MaxWaves];
    public readonly Vector4[] ReachA = new Vector4[AirScene.MaxWaves];
    public readonly Vector4[] ReachB = new Vector4[AirScene.MaxWaves];
    public readonly bool[] Live = new bool[AirScene.MaxWaves];
    public uint Births;
    public bool AnyWaves;

    public readonly Vector3[] WakeStart = new Vector3[AirScene.MaxWakes];
    public readonly Vector3[] WakeEnd = new Vector3[AirScene.MaxWakes];
    public readonly float[] WakeRadius = new float[AirScene.MaxWakes];
    public readonly float[] WakeAge = new float[AirScene.MaxWakes];
    public readonly float[] WakeLife = new float[AirScene.MaxWakes];
    public readonly float[] WakeCrest = new float[AirScene.MaxWakes];
    public readonly Vector3[] WakeTint = new Vector3[AirScene.MaxWakes];
    public readonly bool[] WakeProjectile = new bool[AirScene.MaxWakes];
    public readonly bool[] WakeLive = new bool[AirScene.MaxWakes];
    public bool AnyWakes;

    /// <summary>Retire all active shockwaves and continuous wakes cleanly.</summary>
    public void Reset()
    {
        Array.Clear(Live);
        Array.Clear(WakeLive);
        AnyWaves = false;
        AnyWakes = false;
    }
}

internal static partial class AirScene
{
    /// <summary>Maximum concurrent GPU shockwaves and continuous wake capsules uploaded per frame.</summary>
    internal const int MaxWaves = 8, MaxWakes = 8;

    private const float MinWaveRadius = 1.25f, WaveScale = 0.9f, MinTargetR = 2.5f, MaxTargetR = 16f;
    private const float CoalesceXy = 2.2f, CoalesceZ = 2.5f, CoalesceWindow = 0.35f;

    /// <summary>Number of live GPU shockwaves currently in the ring buffer (0 when the air is off or Still).</summary>
    internal static int ActiveWaveCount
    {
        get
        {
            AirSceneState s = _s;
            if (!s.Laid || !On(s) || Air.Still || !s.Waves.AnyWaves) return 0;
            int n = 0;
            for (int i = 0; i < MaxWaves; i++)
                if (s.Waves.Live[i]) n++;
            return n;
        }
    }

    /// <summary>Number of live continuous wake capsules currently in the ring buffer (0 when the air is off or Still).</summary>
    internal static int ActiveWakeCount
    {
        get
        {
            AirSceneState s = _s;
            if (!s.Laid || !On(s) || Air.Still || !s.Waves.AnyWakes) return 0;
            int n = 0;
            for (int i = 0; i < MaxWakes; i++)
                if (s.Waves.WakeLive[i]) n++;
            return n;
        }
    }

    /// <summary>Resolve linear RGB scatter tint from an sRGB tint color; untinted waves get a subtle neutral sky/torch
    /// rim scatter while untinted walker wakes remain strictly unlit.</summary>
    private static Vector3 LinearizeTint(Vector3 tintSrgb)
        => new(MathF.Max(tintSrgb.X, 0f) * MathF.Max(tintSrgb.X, 0f),
               MathF.Max(tintSrgb.Y, 0f) * MathF.Max(tintSrgb.Y, 0f),
               MathF.Max(tintSrgb.Z, 0f) * MathF.Max(tintSrgb.Z, 0f));

    /// <summary>Enqueue or coalesce an expanding analytical GPU shockwave with 8-sector walkmesh occlusion. Hot: allocates nothing.</summary>
    private static void AddShockwave(AirSceneState s, Vector3 at, float radius, Vector3 tintSrgb, float glowScale)
    {
        if (!s.Laid || !On(s) || Air.Still || radius < MinWaveRadius) return;
        AirWaves w = s.Waves;
        float floor = GroundMist.FloorAt(at.X, at.Y);
        Vector3 center = !float.IsNaN(floor) && MathF.Abs(at.Z - floor) <= 2.5f ? new Vector3(at.X, at.Y, floor) : at;
        float targetR = Math.Clamp(radius * WaveScale, MinTargetR, MaxTargetR);

        bool hasTint = tintSrgb.X > 1e-3f || tintSrgb.Y > 1e-3f || tintSrgb.Z > 1e-3f;
        Vector3 linearTint = hasTint ? LinearizeTint(tintSrgb) : new Vector3(0.45f, 0.55f, 0.72f);
        float scale = hasTint ? Math.Clamp(glowScale, 0.05f, 1.5f) : MathF.Min(MathF.Max(glowScale, 0.1f), 0.25f);

        for (int i = 0; i < MaxWaves; i++)
        {
            if (!w.Live[i] || w.Elapsed[i] >= CoalesceWindow) continue;
            Vector3 c = w.Center[i];
            float dx = c.X - center.X, dy = c.Y - center.Y;
            if (dx * dx + dy * dy > CoalesceXy * CoalesceXy || MathF.Abs(c.Z - center.Z) > CoalesceZ) continue;
            if (targetR > w.TargetR[i])
            {
                w.TargetR[i] = targetR;
                FillReach(center, targetR + 3.5f, ref w.ReachA[i], ref w.ReachB[i]);
            }
            float oldLum = w.GlowScale[i] * (w.Tint[i].X + w.Tint[i].Y + w.Tint[i].Z);
            float newLum = scale * (linearTint.X + linearTint.Y + linearTint.Z);
            if (hasTint && (scale > w.GlowScale[i] || newLum > oldLum))
            {
                w.Tint[i] = linearTint;
                w.GlowScale[i] = scale;
            }
            return;
        }

        int slot = -1;
        float oldestElapsed = -1f;
        for (int i = 0; i < MaxWaves; i++)
        {
            if (!w.Live[i]) { slot = i; break; }
            if (w.Elapsed[i] > oldestElapsed) { oldestElapsed = w.Elapsed[i]; slot = i; }
        }
        w.Live[slot] = true;
        w.Center[slot] = center;
        w.TargetR[slot] = targetR;
        w.Elapsed[slot] = 0f;
        w.Phase[slot] = Hash((uint)slot * 0x9E3779B1u ^ ++w.Births * 0x85EBCA77u, 0u) * MathF.Tau;
        w.GlowScale[slot] = scale;
        w.Tint[slot] = linearTint;
        FillReach(center, targetR + 3.5f, ref w.ReachA[slot], ref w.ReachB[slot]);
        w.AnyWaves = true;
    }

    private static void FillReach(Vector3 center, float maxDist, ref Vector4 reachA, ref Vector4 reachB)
    {
        Span<float> r = stackalloc float[8];
        GroundMist.SampleBlastReach(center, maxDist, r);
        reachA = new Vector4(r[0], r[1], r[2], r[3]);
        reachB = new Vector4(r[4], r[5], r[6], r[7]);
    }

    /// <summary>Record a smooth GPU wake capsule for a traveling projectile's slipstream without triggering a shockwave.</summary>
    internal static void ProjectileWake(Vector3 was, Vector3 now, Vector3 tintSrgb)
    {
        AirSceneState s = _s;
        if (!s.Laid || !On(s) || Air.Still) return;
        AddWake(s, was, now, radius: 1.35f, life: 1.15f, tintSrgb, crestBoost: 0.75f, isProjectile: true);
        Stir(s, was, now);
    }

    /// <summary>Append or smoothly extend a collinear GPU wake capsule along a walker's or projectile's step.</summary>
    private static void AddWake(AirSceneState s, Vector3 was, Vector3 now, float radius, float life, Vector3 tintSrgb,
                                float crestBoost, bool isProjectile)
    {
        if (!s.Laid || !On(s) || Air.Still) return;
        float maxJump = isProjectile ? 6f : GroundMist.MaxPartStep;
        Vector2 step = new(now.X - was.X, now.Y - was.Y);
        float stepLen = step.Length();
        if (stepLen < 1e-3f || stepLen > maxJump) return;

        bool hasTint = tintSrgb.X > 1e-3f || tintSrgb.Y > 1e-3f || tintSrgb.Z > 1e-3f;
        Vector3 linearTint = hasTint ? LinearizeTint(tintSrgb) : Vector3.Zero;
        AirWaves w = s.Waves;
        float joinDist2 = isProjectile ? 0.9f * 0.9f : 0.45f * 0.45f;
        float maxSegLen = isProjectile ? 3.5f : 1.6f;

        for (int i = 0; i < MaxWakes; i++)
        {
            if (!w.WakeLive[i] || w.WakeProjectile[i] != isProjectile) continue;
            if (Vector3.DistanceSquared(w.WakeEnd[i], was) > joinDist2) continue;
            Vector2 seg = new(now.X - w.WakeStart[i].X, now.Y - w.WakeStart[i].Y);
            float segLen = seg.Length();
            if (segLen > maxSegLen) continue;
            Vector2 prev = new(w.WakeEnd[i].X - w.WakeStart[i].X, w.WakeEnd[i].Y - w.WakeStart[i].Y);
            float prevLen = prev.Length();
            if (prevLen > 0.35f)
            {
                Vector2 prevDir = prev / prevLen, stepDir = step / stepLen;
                if (Vector2.Dot(prevDir, stepDir) <= 0.65f) continue;
            }
            w.WakeEnd[i] = now;
            w.WakeAge[i] = 0f;
            w.WakeLife[i] = life;
            w.WakeRadius[i] = MathF.Max(w.WakeRadius[i], radius);
            w.WakeCrest[i] = MathF.Max(w.WakeCrest[i], crestBoost);
            if (hasTint) w.WakeTint[i] = linearTint;
            return;
        }

        int slot = -1;
        float oldestSame = -1f, oldestAny = -1f;
        int oldestSameIdx = -1, oldestAnyIdx = -1;
        for (int i = 0; i < MaxWakes; i++)
        {
            if (!w.WakeLive[i]) { slot = i; break; }
            float normAge = w.WakeAge[i] / MathF.Max(w.WakeLife[i], 0.01f);
            if (normAge > oldestAny) { oldestAny = normAge; oldestAnyIdx = i; }
            if (w.WakeProjectile[i] == isProjectile && normAge > oldestSame) { oldestSame = normAge; oldestSameIdx = i; }
        }
        if (slot < 0) slot = oldestSameIdx >= 0 ? oldestSameIdx : oldestAnyIdx;
        w.WakeLive[slot] = true;
        w.WakeStart[slot] = was;
        w.WakeEnd[slot] = now;
        w.WakeRadius[slot] = radius;
        w.WakeAge[slot] = 0f;
        w.WakeLife[slot] = life;
        w.WakeCrest[slot] = crestBoost;
        w.WakeTint[slot] = linearTint;
        w.WakeProjectile[slot] = isProjectile;
        w.AnyWakes = true;
    }

    /// <summary>Evaluate shockwave radius front, cavity strength, toroidal crest compression and inner glow envelope.</summary>
    private static void WaveEnvelope(float elapsed, float targetR, out float rFront, out float cavity, out float crest, out float glow)
    {
        float expandTau = 0.14f + 0.012f * targetR;
        float expandU = 1f - MathF.Exp(-(elapsed + 0.02f) / expandTau);
        float coast = 1f + 0.14f * (1f - MathF.Exp(-elapsed / 1.4f));
        rFront = targetR * (0.06f + 0.94f * MathF.Pow(expandU, 0.65f)) * coast;

        float rampC = 0.45f + 0.55f * Math.Clamp(elapsed / 0.035f, 0f, 1f);
        float refillTau = 1.25f + 0.07f * targetR;
        cavity = rampC * MathF.Exp(-MathF.Max(elapsed - 0.85f, 0f) / refillTau);

        float rampR = 0.40f + 0.60f * Math.Clamp(elapsed / 0.045f, 0f, 1f);
        crest = rampR * MathF.Exp(-elapsed / (1.05f + 0.04f * targetR));

        glow = (0.65f + 0.35f * Math.Clamp(elapsed / 0.03f, 0f, 1f)) * MathF.Exp(-elapsed / 0.52f);
    }

    /// <summary>Cavity and crest decay envelopes alone, for <see cref="StepWaves"/> expiry without computing front radius or glow.</summary>
    private static void WaveDecay(float elapsed, float targetR, out float cavity, out float crest)
    {
        float rampC = 0.45f + 0.55f * Math.Clamp(elapsed / 0.035f, 0f, 1f);
        float refillTau = 1.25f + 0.07f * targetR;
        cavity = rampC * MathF.Exp(-MathF.Max(elapsed - 0.85f, 0f) / refillTau);

        float rampR = 0.40f + 0.60f * Math.Clamp(elapsed / 0.045f, 0f, 1f);
        crest = rampR * MathF.Exp(-elapsed / (1.05f + 0.04f * targetR));
    }

    /// <summary>Advance all live shockwaves and continuous wake capsules by <paramref name="dt"/> seconds. Hot: allocates nothing.</summary>
    private static void StepWaves(AirSceneState s, float dt)
    {
        AirWaves w = s.Waves;
        if (!On(s) || Air.Still)
        {
            w.Reset();
            return;
        }
        if (dt <= 0f || (!w.AnyWaves && !w.AnyWakes)) return;

        if (w.AnyWaves)
        {
            bool any = false;
            for (int i = 0; i < MaxWaves; i++)
            {
                if (!w.Live[i]) continue;
                float elapsed = w.Elapsed[i] + dt;
                w.Elapsed[i] = elapsed;
                WaveDecay(elapsed, w.TargetR[i], out float cavity, out float crest);
                if (cavity < 0.015f && crest < 0.015f) w.Live[i] = false;
                else any = true;
            }
            w.AnyWaves = any;
        }

        if (w.AnyWakes)
        {
            bool any = false;
            for (int i = 0; i < MaxWakes; i++)
            {
                if (!w.WakeLive[i]) continue;
                float age = w.WakeAge[i] + dt;
                if (age >= w.WakeLife[i]) w.WakeLive[i] = false;
                else { w.WakeAge[i] = age; any = true; }
            }
            w.AnyWakes = any;
        }
    }

    /// <summary>Pack active GPU shockwave parameters for the dust compute stage. Hot: allocates nothing.</summary>
    internal static int PackWaves(Span<Vector4> pos, Span<Vector4> param, Span<Vector4> tint,
                                  Span<Vector4> reachA, Span<Vector4> reachB)
    {
        AirSceneState s = _s;
        if (!s.Laid || !On(s) || Air.Still || !s.Waves.AnyWaves) return 0;
        AirWaves w = s.Waves;
        int cap = Math.Min(MaxWaves, Math.Min(pos.Length, Math.Min(param.Length, Math.Min(tint.Length, Math.Min(reachA.Length, reachB.Length)))));
        int n = 0;
        for (int i = 0; i < MaxWaves && n < cap; i++)
        {
            if (!w.Live[i]) continue;
            float elapsed = w.Elapsed[i];
            WaveEnvelope(elapsed, w.TargetR[i], out float rFront, out float cavity, out float crest, out float glow);
            pos[n] = new Vector4(w.Center[i], rFront);
            param[n] = new Vector4(w.TargetR[i], cavity, crest, w.Phase[i]);
            tint[n] = new Vector4(w.Tint[i] * (glow * 3.0f * w.GlowScale[i]), elapsed);
            reachA[n] = w.ReachA[i];
            reachB[n] = w.ReachB[i];
            n++;
        }
        return n;
    }

    /// <summary>Pack active continuous wake capsules for the dust compute stage. Hot: allocates nothing.</summary>
    internal static int PackWakes(Span<Vector4> start, Span<Vector4> end, Span<Vector4> tint)
    {
        AirSceneState s = _s;
        if (!s.Laid || !On(s) || Air.Still || !s.Waves.AnyWakes) return 0;
        AirWaves w = s.Waves;
        int cap = Math.Min(MaxWakes, Math.Min(start.Length, Math.Min(end.Length, tint.Length)));
        int n = 0;
        for (int i = 0; i < MaxWakes && n < cap; i++)
        {
            if (!w.WakeLive[i]) continue;
            float u = Math.Clamp(w.WakeAge[i] / MathF.Max(w.WakeLife[i], 0.01f), 0f, 1f);
            float d = 1f - u;
            float strength = d * MathF.Sqrt(d);
            float d2 = d * d;
            float glowFade = d2 * MathF.Sqrt(MathF.Sqrt(d));
            start[n] = new Vector4(w.WakeStart[i], w.WakeRadius[i]);
            end[n] = new Vector4(w.WakeEnd[i], strength);
            tint[n] = new Vector4(w.WakeTint[i] * (glowFade * 0.9f), w.WakeCrest[i]);
            n++;
        }
        return n;
    }
}
