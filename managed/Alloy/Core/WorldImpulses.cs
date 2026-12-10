using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Fixed 8-element <see cref="Vector4"/> array for std140 UBO packing without unsafe <c>fixed</c> buffers.</summary>
[InlineArray(WorldImpulses.MaxSlots)]
internal struct ImpVec4x8
{
    private Vector4 _e0;
}

/// <summary>The <c>CxImpulses</c> std140 uniform block (<c>cx_impulses.glsl</c>, <see cref="UboSlots.Impulses"/>),
/// staged once per frame and shared across grass, water, weather, volumetric fog, and air.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct ImpulseBlock
{
    public Int4 Counts;         // x = waveCount, y = wakeCount, z = prevWaveCount, w = flags (bit 0 = airWavesOn)
    public Vector4 Scale;       // x = master, y = grass, z = water, w = weather/fog
    public ImpVec4x8 WavePos;
    public ImpVec4x8 WaveParam;
    public ImpVec4x8 WaveTint;
    public ImpVec4x8 WaveReachA;
    public ImpVec4x8 WaveReachB;
    public ImpVec4x8 PrevWavePos;
    public ImpVec4x8 PrevWaveParam;
    public ImpVec4x8 WakeStart;
    public ImpVec4x8 WakeEnd;
    public ImpVec4x8 WakeTint;

    /// <summary>Pin the C# staging layout to <c>cx_impulses.glsl</c>'s <c>CxImpulses</c> declaration.</summary>
    internal static void Pin(Checker check)
    {
        var b = default(ImpulseBlock);
        Std140.Pin(check, ShaderSource.Get("cx_impulses.glsl"), "CxImpulses", UboSlots.Impulses, Unsafe.SizeOf<ImpulseBlock>(),
        [
            ("uImpCounts", Std140.At(ref b, ref b.Counts)),
            ("uImpScale", Std140.At(ref b, ref b.Scale)),
            ("uImpWavePos", Std140.At(ref b, ref b.WavePos)),
            ("uImpWaveParam", Std140.At(ref b, ref b.WaveParam)),
            ("uImpWaveTint", Std140.At(ref b, ref b.WaveTint)),
            ("uImpWaveReachA", Std140.At(ref b, ref b.WaveReachA)),
            ("uImpWaveReachB", Std140.At(ref b, ref b.WaveReachB)),
            ("uImpPrevWavePos", Std140.At(ref b, ref b.PrevWavePos)),
            ("uImpPrevWaveParam", Std140.At(ref b, ref b.PrevWaveParam)),
            ("uImpWakeStart", Std140.At(ref b, ref b.WakeStart)),
            ("uImpWakeEnd", Std140.At(ref b, ref b.WakeEnd)),
            ("uImpWakeTint", Std140.At(ref b, ref b.WakeTint)),
        ]);
    }
}

/// <summary>Wake producer kind for coalescing and consumer weighting.</summary>
internal enum ImpulseWakeKind : byte
{
    Walker = 0,
    Projectile = 1,
    Combat = 2,
}

/// <summary>Lifetime owner for global world shockwaves and continuous wakes; replaced whole on area reset.</summary>
internal sealed class WorldImpulsesState
{
    public uint Scene;
    public int Seq = -1;
    public bool FrameManaged;
    public uint Births;

    public readonly Vector3[] Center = new Vector3[WorldImpulses.MaxSlots];
    public readonly float[] TargetR = new float[WorldImpulses.MaxSlots];
    public readonly float[] Elapsed = new float[WorldImpulses.MaxSlots];
    public readonly float[] Phase = new float[WorldImpulses.MaxSlots];
    public readonly float[] GlowScale = new float[WorldImpulses.MaxSlots];
    public readonly float[] Strength = new float[WorldImpulses.MaxSlots];
    public readonly Vector3[] Tint = new Vector3[WorldImpulses.MaxSlots];
    public readonly Vector4[] ReachA = new Vector4[WorldImpulses.MaxSlots];
    public readonly Vector4[] ReachB = new Vector4[WorldImpulses.MaxSlots];
    public readonly uint[] SourceObj = new uint[WorldImpulses.MaxSlots];
    public readonly uint[] SourceModel = new uint[WorldImpulses.MaxSlots];
    public readonly bool[] Live = new bool[WorldImpulses.MaxSlots];
    public bool AnyWaves;

    // Previous-frame packed shockwave snapshot for exact grass motion vectors under FSR/TAA.
    public int PrevWaveCount;
    public readonly Vector4[] PrevWavePos = new Vector4[WorldImpulses.MaxSlots];
    public readonly Vector4[] PrevWaveParam = new Vector4[WorldImpulses.MaxSlots];

    public readonly Vector3[] WakeStart = new Vector3[WorldImpulses.MaxSlots];
    public readonly Vector3[] WakeEnd = new Vector3[WorldImpulses.MaxSlots];
    public readonly float[] WakeRadius = new float[WorldImpulses.MaxSlots];
    public readonly float[] WakeAge = new float[WorldImpulses.MaxSlots];
    public readonly float[] WakeLife = new float[WorldImpulses.MaxSlots];
    public readonly float[] WakeCrest = new float[WorldImpulses.MaxSlots];
    public readonly float[] WakeStrength = new float[WorldImpulses.MaxSlots];
    public readonly Vector3[] WakeTint = new Vector3[WorldImpulses.MaxSlots];
    public readonly ImpulseWakeKind[] WakeKind = new ImpulseWakeKind[WorldImpulses.MaxSlots];
    public readonly bool[] WakeLive = new bool[WorldImpulses.MaxSlots];
    public bool AnyWakes;

    public long TotalBlasts, TotalWakes, TotalCombat;

    public void ClearActive()
    {
        Array.Clear(Live);
        Array.Clear(WakeLive);
        AnyWaves = false;
        AnyWakes = false;
        PrevWaveCount = 0;
    }
}

/// <summary>
/// Global physical impulse field shared by every Alloy world pass: expanding walkmesh-aware shockwaves and
/// continuous wake capsules driven by spell detonations, projectiles, moving creatures, and combat blows.
/// Independent of <see cref="Air.Enabled"/>; hot-path allocation-free.
/// </summary>
internal static partial class WorldImpulses
{
    /// <summary>Maximum concurrent shockwaves and continuous wake capsules uploaded per frame.</summary>
    internal const int MaxSlots = 8;

    private const float MinWaveRadius = 1.25f, WaveScale = 0.9f, MinTargetR = 2.5f, MaxTargetR = 16f;
    private const float CoalesceXy = 2.2f, CoalesceZ = 2.5f, CoalesceWindow = 0.35f;
    private const float OpenReachPad = 3.5f;

    /// <summary>Peak wind velocity (m/s) delivered to cloth/dangly physics at a unit-strength shockwave crest.</summary>
    private const float ClothWaveSpeed = 16f;
    /// <summary>Peak wind velocity (m/s) delivered to cloth/dangly physics along a unit-strength wake.</summary>
    private const float ClothWakeSpeed = 8.5f;
    /// <summary>Peak particle push speed (m/s) at a unit-strength shockwave crest.</summary>
    private const float PartWaveSpeed = 9.5f;
    /// <summary>Peak particle push speed (m/s) along a unit-strength wake.</summary>
    private const float PartWakeSpeed = 4.5f;
    /// <summary>Combat hit threshold above which a localized radial shockwave joins the directional blow wake.</summary>
    private const float HeavyHitThreshold = 0.55f;

    private static WorldImpulsesState _s = new();

    /// <summary>True when impulses are enabled with non-zero master strength and at least one wave or wake is live.</summary>
    internal static bool HasActive
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get => Enabled.V && Strength.V > 0f && (_s.AnyWaves || _s.AnyWakes);
    }

    /// <summary>Number of live shockwaves currently active.</summary>
    internal static int ActiveWaveCount
    {
        get
        {
            WorldImpulsesState s = _s;
            if (!Enabled.V || !s.AnyWaves) return 0;
            int n = 0;
            for (int i = 0; i < MaxSlots; i++)
                if (s.Live[i]) n++;
            return n;
        }
    }

    /// <summary>Number of live wake capsules currently active.</summary>
    internal static int ActiveWakeCount
    {
        get
        {
            WorldImpulsesState s = _s;
            if (!Enabled.V || !s.AnyWakes) return 0;
            int n = 0;
            for (int i = 0; i < MaxSlots; i++)
                if (s.WakeLive[i]) n++;
            return n;
        }
    }

    /// <summary>Drop all active shockwaves and wakes (area change or test reset).</summary>
    internal static void Reset() => _s = new WorldImpulsesState();

    /// <summary>Advance once per scene frame; clears cleanly on area/scene change.</summary>
    internal static void Frame(DbId scene, int frame, float dt)
    {
        WorldImpulsesState s = _s;
        s.FrameManaged = true;
        bool fresh = s.Scene != scene.Value;
        if (!fresh && s.Seq == frame) return;
        if (fresh)
        {
            s.ClearActive();
            s.Scene = scene.Value;
        }
        s.Seq = frame;
        Step(dt);
    }

    /// <summary>Advance when driven directly by <see cref="AirScene.Step"/> in headless self-checks without a live
    /// scene frame; no-op once <see cref="Frame"/> owns the per-frame cadence.</summary>
    internal static void StepIfStandalone(float dt)
    {
        if (!_s.FrameManaged) Step(dt);
    }

    /// <summary>Reset when driven standalone by <see cref="AirScene"/> self-checks without clearing live world
    /// impulses if a player toggles <c>air.enabled</c> mid-session.</summary>
    internal static void ResetIfStandalone()
    {
        if (!_s.FrameManaged) Reset();
    }

    /// <summary>Advance all live shockwaves and wakes by <paramref name="dt"/> seconds, snapshotting previous-frame
    /// wave radii first for exact grass motion vectors. Hot: allocates nothing.</summary>
    internal static void Step(float dt)
    {
        WorldImpulsesState s = _s;
        if (!Enabled.V)
        {
            s.ClearActive();
            return;
        }
        if (dt <= 0f) return;

        // Snapshot pre-step wave fronts for CX_MOTION previous-frame evaluation.
        int prevN = 0;
        if (s.AnyWaves)
        {
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.Live[i]) continue;
                WaveEnvelope(s.Elapsed[i], s.TargetR[i], out float rFront, out float cavity, out float crest, out _);
                s.PrevWavePos[prevN] = new Vector4(s.Center[i], rFront);
                s.PrevWaveParam[prevN] = new Vector4(s.TargetR[i], cavity, crest, s.Strength[i]);
                prevN++;
            }
        }
        s.PrevWaveCount = prevN;

        if (!s.AnyWaves && !s.AnyWakes) return;

        if (s.AnyWaves)
        {
            bool any = false;
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.Live[i]) continue;
                float elapsed = s.Elapsed[i] + dt;
                s.Elapsed[i] = elapsed;
                WaveDecay(elapsed, s.TargetR[i], out float cavity, out float crest);
                if (cavity < 0.015f && crest < 0.015f) s.Live[i] = false;
                else any = true;
            }
            s.AnyWaves = any;
        }

        if (s.AnyWakes)
        {
            bool any = false;
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.WakeLive[i]) continue;
                float age = s.WakeAge[i] + dt;
                if (age >= s.WakeLife[i]) s.WakeLive[i] = false;
                else { s.WakeAge[i] = age; any = true; }
            }
            s.AnyWakes = any;
        }
    }

    /// <summary>Enqueue or coalesce an expanding shockwave at <paramref name="at"/> with walkmesh occlusion.
    /// <paramref name="sourceObj"/> and <paramref name="sourceModel"/> tag the detonating VFX so spells such as
    /// Ice Storm never push their own or sibling falling spikes.</summary>
    internal static void Blast(Vector3 at, float radius, Vector3 tintSrgb = default, float glowScale = 0.25f,
                               float strength = 1f, uint sourceObj = 0u, uint sourceModel = 0u)
    {
        if (!Enabled.V || !(radius >= MinWaveRadius) || !(strength > 0f) || !float.IsFinite(at.X + at.Y + at.Z)) return;
        WorldImpulsesState s = _s;
        float floor = GroundMist.FloorAt(at.X, at.Y);
        Vector3 center = !float.IsNaN(floor) && MathF.Abs(at.Z - floor) <= 2.5f ? new Vector3(at.X, at.Y, floor) : at;
        float targetR = Math.Clamp(radius * WaveScale, MinTargetR, MaxTargetR);
        float str = Math.Clamp(strength, 0.05f, 2f);

        bool hasTint = tintSrgb.X > 1e-3f || tintSrgb.Y > 1e-3f || tintSrgb.Z > 1e-3f;
        Vector3 linearTint = hasTint ? LinearizeTint(tintSrgb) : new Vector3(0.45f, 0.55f, 0.72f);
        float scale = hasTint ? Math.Clamp(glowScale, 0.05f, 1.5f) : MathF.Min(MathF.Max(glowScale, 0.1f), 0.25f);

        for (int i = 0; i < MaxSlots; i++)
        {
            if (!s.Live[i] || s.Elapsed[i] >= CoalesceWindow) continue;
            Vector3 c = s.Center[i];
            float dx = c.X - center.X, dy = c.Y - center.Y;
            if (dx * dx + dy * dy > CoalesceXy * CoalesceXy || MathF.Abs(c.Z - center.Z) > CoalesceZ) continue;
            if (targetR > s.TargetR[i])
            {
                s.TargetR[i] = targetR;
                FillReach(center, targetR + OpenReachPad, ref s.ReachA[i], ref s.ReachB[i]);
            }
            if (str > s.Strength[i]) s.Strength[i] = str;
            if (s.SourceObj[i] == 0u && sourceObj != 0u) s.SourceObj[i] = sourceObj;
            if (s.SourceModel[i] == 0u && sourceModel != 0u) s.SourceModel[i] = sourceModel;
            float oldLum = s.GlowScale[i] * (s.Tint[i].X + s.Tint[i].Y + s.Tint[i].Z);
            float newLum = scale * (linearTint.X + linearTint.Y + linearTint.Z);
            if (hasTint && (scale > s.GlowScale[i] || newLum > oldLum))
            {
                s.Tint[i] = linearTint;
                s.GlowScale[i] = scale;
            }
            return;
        }

        int slot = -1;
        float oldestElapsed = -1f;
        for (int i = 0; i < MaxSlots; i++)
        {
            if (!s.Live[i]) { slot = i; break; }
            if (s.Elapsed[i] > oldestElapsed) { oldestElapsed = s.Elapsed[i]; slot = i; }
        }
        s.Live[slot] = true;
        s.Center[slot] = center;
        s.TargetR[slot] = targetR;
        s.Elapsed[slot] = 0f;
        s.Phase[slot] = HashPhase((uint)slot * 0x9E3779B1u ^ ++s.Births * 0x85EBCA77u) * MathF.Tau;
        s.GlowScale[slot] = scale;
        s.Strength[slot] = str;
        s.Tint[slot] = linearTint;
        s.SourceObj[slot] = sourceObj;
        s.SourceModel[slot] = sourceModel;
        FillReach(center, targetR + OpenReachPad, ref s.ReachA[slot], ref s.ReachB[slot]);
        s.AnyWaves = true;
        s.TotalBlasts++;
    }

    /// <summary>Case-insensitive FNV-1a hash of a VFX model name for same-spell self-exclusion; 0 for empty.</summary>
    internal static uint ModelHash(string? name)
    {
        if (string.IsNullOrEmpty(name)) return 0u;
        uint h = 2166136261u;
        for (int i = 0; i < name.Length; i++)
        {
            char c = name[i];
            if (c >= 'A' && c <= 'Z') c = (char)(c + ('a' - 'A'));
            h = (h ^ c) * 16777619u;
        }
        return h == 0u ? 1u : h;
    }

    /// <summary>Record a continuous wake capsule for a traveling projectile's slipstream.</summary>
    internal static void ProjectileWake(Vector3 was, Vector3 now, Vector3 tintSrgb)
        => AddWake(was, now, radius: 1.35f, life: 1.15f, tintSrgb, crestBoost: 0.75f, strength: 1f, ImpulseWakeKind.Projectile);

    /// <summary>Record a continuous unlit wake capsule for a walking or running creature.</summary>
    internal static void WalkerWake(Vector3 was, Vector3 now)
        => AddWake(was, now, radius: 0.90f, life: 1.85f, tintSrgb: default, crestBoost: 0.35f, strength: 0.65f, ImpulseWakeKind.Walker);

    /// <summary>Emit a localized combat impact from a landed melee/ranged hit: a tight directional wake along
    /// <paramref name="pushDir"/>, plus a compact radial shockwave on heavy or critical blows.</summary>
    internal static void CombatHit(Vector3 at, Vector2 pushDir, float mag)
    {
        if (!Enabled.V || !Combat.V || !(mag > 0.05f)) return;
        float clamped = Math.Clamp(mag, 0.1f, 2f);
        Vector2 dir = pushDir.LengthSquared() > 1e-6f ? Vector2.Normalize(pushDir) : Vector2.UnitX;
        float span = 0.6f + 0.7f * MathF.Min(clamped, 1.5f);
        Vector3 start = new(at.X - dir.X * 0.25f, at.Y - dir.Y * 0.25f, at.Z + 0.75f);
        Vector3 end = new(at.X + dir.X * span, at.Y + dir.Y * span, at.Z + 0.75f);
        float radius = 0.95f + 0.45f * MathF.Min(clamped, 1.5f);
        float life = 0.35f + 0.25f * MathF.Min(clamped, 1.5f);
        AddWake(start, end, radius, life, tintSrgb: default, crestBoost: 0.55f, strength: MathF.Min(0.45f + 0.5f * clamped, 1.25f), ImpulseWakeKind.Combat);
        _s.TotalCombat++;
        if (clamped >= HeavyHitThreshold)
        {
            float waveR = Math.Clamp(1.6f + 1.4f * clamped, MinWaveRadius, 4.2f);
            float waveStr = Math.Clamp(0.28f + 0.38f * clamped, 0.25f, 0.85f);
            Blast(at, waveR, tintSrgb: default, glowScale: 0.12f, strength: waveStr);
        }
    }

    /// <summary>Emit a subtle directional air-cleave wake in front of a creature swinging a weapon.</summary>
    internal static void WeaponSwing(Vector3 origin, Vector2 fwd, float reach = 1.5f)
    {
        if (!Enabled.V || !Combat.V || fwd.LengthSquared() < 1e-6f) return;
        Vector2 dir = Vector2.Normalize(fwd);
        Vector2 perp = new(-dir.Y, dir.X);
        Vector3 mid = new(origin.X + dir.X * (reach * 0.65f), origin.Y + dir.Y * (reach * 0.65f), origin.Z + 0.9f);
        Vector3 a = new(mid.X - perp.X * (reach * 0.45f), mid.Y - perp.Y * (reach * 0.45f), mid.Z);
        Vector3 b = new(mid.X + perp.X * (reach * 0.45f), mid.Y + perp.Y * (reach * 0.45f), mid.Z);
        AddWake(a, b, radius: 0.85f, life: 0.28f, tintSrgb: default, crestBoost: 0.35f, strength: 0.42f, ImpulseWakeKind.Combat);
        _s.TotalCombat++;
    }

    private static void AddWake(Vector3 was, Vector3 now, float radius, float life, Vector3 tintSrgb,
                                float crestBoost, float strength, ImpulseWakeKind kind)
    {
        if (!Enabled.V) return;
        float maxJump = kind == ImpulseWakeKind.Projectile ? 6f : GroundMist.MaxPartStep;
        Vector2 step = new(now.X - was.X, now.Y - was.Y);
        float stepLen = step.Length();
        if (!(stepLen >= 1e-3f && stepLen <= maxJump) || !float.IsFinite(was.Z + now.Z)) return;

        bool hasTint = tintSrgb.X > 1e-3f || tintSrgb.Y > 1e-3f || tintSrgb.Z > 1e-3f;
        Vector3 linearTint = hasTint ? LinearizeTint(tintSrgb) : Vector3.Zero;
        WorldImpulsesState s = _s;
        float joinDist2 = kind == ImpulseWakeKind.Projectile ? 0.9f * 0.9f : 0.45f * 0.45f;
        float maxSegLen = kind == ImpulseWakeKind.Projectile ? 3.5f : 1.6f;

        if (kind != ImpulseWakeKind.Combat)
        {
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.WakeLive[i] || s.WakeKind[i] != kind) continue;
                if (Vector3.DistanceSquared(s.WakeEnd[i], was) > joinDist2) continue;
                Vector2 seg = new(now.X - s.WakeStart[i].X, now.Y - s.WakeStart[i].Y);
                if (seg.Length() > maxSegLen) continue;
                Vector2 prev = new(s.WakeEnd[i].X - s.WakeStart[i].X, s.WakeEnd[i].Y - s.WakeStart[i].Y);
                float prevLen = prev.Length();
                if (prevLen > 0.35f)
                {
                    Vector2 prevDir = prev / prevLen, stepDir = step / stepLen;
                    if (Vector2.Dot(prevDir, stepDir) <= 0.65f) continue;
                }
                s.WakeEnd[i] = now;
                s.WakeAge[i] = 0f;
                s.WakeLife[i] = life;
                s.WakeRadius[i] = MathF.Max(s.WakeRadius[i], radius);
                s.WakeCrest[i] = MathF.Max(s.WakeCrest[i], crestBoost);
                s.WakeStrength[i] = MathF.Max(s.WakeStrength[i], strength);
                if (hasTint) s.WakeTint[i] = linearTint;
                return;
            }
        }

        int slot = -1;
        float oldestSame = -1f, oldestAny = -1f;
        int oldestSameIdx = -1, oldestAnyIdx = -1;
        for (int i = 0; i < MaxSlots; i++)
        {
            if (!s.WakeLive[i]) { slot = i; break; }
            float normAge = s.WakeAge[i] / MathF.Max(s.WakeLife[i], 0.01f);
            if (normAge > oldestAny) { oldestAny = normAge; oldestAnyIdx = i; }
            if (s.WakeKind[i] == kind && normAge > oldestSame) { oldestSame = normAge; oldestSameIdx = i; }
        }
        if (slot < 0) slot = oldestSameIdx >= 0 ? oldestSameIdx : oldestAnyIdx;
        s.WakeLive[slot] = true;
        s.WakeStart[slot] = was;
        s.WakeEnd[slot] = now;
        s.WakeRadius[slot] = radius;
        s.WakeAge[slot] = 0f;
        s.WakeLife[slot] = life;
        s.WakeCrest[slot] = crestBoost;
        s.WakeStrength[slot] = strength;
        s.WakeTint[slot] = linearTint;
        s.WakeKind[slot] = kind;
        s.AnyWakes = true;
        s.TotalWakes++;
    }

    /// <summary>Evaluate shockwave radius front, cavity strength, toroidal crest compression and inner glow envelope.</summary>
    internal static void WaveEnvelope(float elapsed, float targetR, out float rFront, out float cavity, out float crest, out float glow)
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

    private static void WaveDecay(float elapsed, float targetR, out float cavity, out float crest)
    {
        float rampC = 0.45f + 0.55f * Math.Clamp(elapsed / 0.035f, 0f, 1f);
        float refillTau = 1.25f + 0.07f * targetR;
        cavity = rampC * MathF.Exp(-MathF.Max(elapsed - 0.85f, 0f) / refillTau);

        float rampR = 0.40f + 0.60f * Math.Clamp(elapsed / 0.045f, 0f, 1f);
        crest = rampR * MathF.Exp(-elapsed / (1.05f + 0.04f * targetR));
    }

    private static Vector3 LinearizeTint(Vector3 tintSrgb)
        => new(MathF.Max(tintSrgb.X, 0f) * MathF.Max(tintSrgb.X, 0f),
               MathF.Max(tintSrgb.Y, 0f) * MathF.Max(tintSrgb.Y, 0f),
               MathF.Max(tintSrgb.Z, 0f) * MathF.Max(tintSrgb.Z, 0f));

    private static float HashPhase(uint x)
    {
        x ^= x >> 16; x *= 0x7FEB352Du; x ^= x >> 15; x *= 0x846CA68Bu; x ^= x >> 16;
        return (x & 0x00FFFFFFu) * (1f / 16777216f);
    }

    private static void FillReach(Vector3 center, float maxDist, ref Vector4 reachA, ref Vector4 reachB)
    {
        if (!GroundMist.Corner(out _, out _, out _))
        {
            reachA = new Vector4(maxDist);
            reachB = new Vector4(maxDist);
            return;
        }
        Span<float> r = stackalloc float[8];
        GroundMist.SampleBlastReach(center, maxDist, r);
        reachA = new Vector4(r[0], r[1], r[2], r[3]);
        reachB = new Vector4(r[4], r[5], r[6], r[7]);
    }

    /// <summary>Pack all live shockwaves into span buffers (shared by <see cref="AirScene"/> and self-checks).</summary>
    internal static int PackWaves(Span<Vector4> pos, Span<Vector4> param, Span<Vector4> tint,
                                  Span<Vector4> reachA, Span<Vector4> reachB)
    {
        WorldImpulsesState s = _s;
        if (!Enabled.V || !s.AnyWaves) return 0;
        int cap = Math.Min(MaxSlots, Math.Min(pos.Length, Math.Min(param.Length, Math.Min(tint.Length, Math.Min(reachA.Length, reachB.Length)))));
        int n = 0;
        for (int i = 0; i < MaxSlots && n < cap; i++)
        {
            if (!s.Live[i]) continue;
            float elapsed = s.Elapsed[i];
            WaveEnvelope(elapsed, s.TargetR[i], out float rFront, out float cavity, out float crest, out float glow);
            pos[n] = new Vector4(s.Center[i], rFront);
            param[n] = new Vector4(s.TargetR[i], cavity, crest, s.Phase[i]);
            tint[n] = new Vector4(s.Tint[i] * (glow * 3.0f * s.GlowScale[i]), s.Strength[i]);
            reachA[n] = s.ReachA[i];
            reachB[n] = s.ReachB[i];
            n++;
        }
        return n;
    }

    /// <summary>Pack all live wake capsules into span buffers (shared by <see cref="AirScene"/> and self-checks).</summary>
    internal static int PackWakes(Span<Vector4> start, Span<Vector4> end, Span<Vector4> tint)
    {
        WorldImpulsesState s = _s;
        if (!Enabled.V || !s.AnyWakes) return 0;
        int cap = Math.Min(MaxSlots, Math.Min(start.Length, Math.Min(end.Length, tint.Length)));
        int n = 0;
        for (int i = 0; i < MaxSlots && n < cap; i++)
        {
            if (!s.WakeLive[i]) continue;
            float u = Math.Clamp(s.WakeAge[i] / MathF.Max(s.WakeLife[i], 0.01f), 0f, 1f);
            float d = 1f - u;
            float strength = d * MathF.Sqrt(d) * s.WakeStrength[i];
            float d2 = d * d;
            float glowFade = d2 * MathF.Sqrt(MathF.Sqrt(d));
            start[n] = new Vector4(s.WakeStart[i], s.WakeRadius[i]);
            end[n] = new Vector4(s.WakeEnd[i], strength);
            tint[n] = new Vector4(s.WakeTint[i] * (glowFade * 0.9f), s.WakeCrest[i]);
            n++;
        }
        return n;
    }

    /// <summary>Pack the complete <see cref="ImpulseBlock"/> UBO for the current Vulkan frame. Hot: allocates nothing.</summary>
    internal static void PackBlock(out ImpulseBlock b)
    {
        b = default;
        WorldImpulsesState s = _s;
        float master = Enabled.V ? Strength.V : 0f;
        if (master <= 0f) return;

        int wn = 0;
        if (s.AnyWaves)
        {
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.Live[i]) continue;
                float elapsed = s.Elapsed[i];
                WaveEnvelope(elapsed, s.TargetR[i], out float rFront, out float cavity, out float crest, out float glow);
                b.WavePos[wn] = new Vector4(s.Center[i], rFront);
                b.WaveParam[wn] = new Vector4(s.TargetR[i], cavity, crest, s.Phase[i]);
                b.WaveTint[wn] = new Vector4(s.Tint[i] * (glow * 3.0f * s.GlowScale[i]), s.Strength[i]);
                b.WaveReachA[wn] = s.ReachA[i];
                b.WaveReachB[wn] = s.ReachB[i];
                wn++;
            }
        }

        int kn = 0;
        if (s.AnyWakes)
        {
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.WakeLive[i]) continue;
                float u = Math.Clamp(s.WakeAge[i] / MathF.Max(s.WakeLife[i], 0.01f), 0f, 1f);
                float d = 1f - u;
                float strength = d * MathF.Sqrt(d) * s.WakeStrength[i];
                float d2 = d * d;
                float glowFade = d2 * MathF.Sqrt(MathF.Sqrt(d));
                b.WakeStart[kn] = new Vector4(s.WakeStart[i], s.WakeRadius[i]);
                b.WakeEnd[kn] = new Vector4(s.WakeEnd[i], strength);
                b.WakeTint[kn] = new Vector4(s.WakeTint[i] * (glowFade * 0.9f), s.WakeCrest[i]);
                kn++;
            }
        }

        int pwn = Math.Min(s.PrevWaveCount, MaxSlots);
        for (int i = 0; i < pwn; i++)
        {
            b.PrevWavePos[i] = s.PrevWavePos[i];
            b.PrevWaveParam[i] = s.PrevWaveParam[i];
        }

        int flags = AirScene.On() && !Air.Still ? 1 : 0;
        b.Counts = new Int4(wn, kn, pwn, flags);
        b.Scale = new Vector4(master, master * Grass.V, master * Water.V, master * Weather.V);
    }

    // ---- CPU physics samplers (cloth/dangly & particles) ------------------------------------------------

    /// <summary>Evaluate transient air velocity (world m/s) at <paramref name="at"/> for cloth, banners, hair,
    /// and swaying plants (<see cref="DbAnim"/>). Fast single-branch exit when no impulses are live.</summary>
    internal static Vector3 SampleClothVelocity(Vector3 at)
    {
        float gain = Enabled.V ? Strength.V * Cloth.V : 0f;
        if (!(gain > 0f)) return Vector3.Zero;
        WorldImpulsesState s = _s;
        if (!s.AnyWaves && !s.AnyWakes) return Vector3.Zero;
        return SampleField(s, at, ClothWaveSpeed * gain, ClothWakeSpeed * gain, includeWalkers: false, excludeObj: 0u, excludeModel: 0u);
    }

    /// <summary>Evaluate transient particle displacement (metres over <paramref name="dt"/>) at <paramref name="at"/>
    /// for <see cref="EmitterSim"/> particle movers, excluding shockwaves born from <paramref name="excludeObj"/>
    /// or <paramref name="excludeModel"/> so multi-hit spells do not self-displace. Fast single-branch exit when calm.</summary>
    internal static Vector3 SampleParticleDisplacement(Vector3 at, float dt, uint excludeObj = 0u, uint excludeModel = 0u)
    {
        float gain = Enabled.V ? Strength.V * Particles.V : 0f;
        if (!(gain > 0f) || !(dt > 0f)) return Vector3.Zero;
        WorldImpulsesState s = _s;
        if (!s.AnyWaves && !s.AnyWakes) return Vector3.Zero;
        return SampleField(s, at, PartWaveSpeed * gain, PartWakeSpeed * gain, includeWalkers: true, excludeObj, excludeModel) * dt;
    }

    /// <summary>Ambient Air wind-gust availability at world XY (<paramref name="xy"/>): 1 when no impulse is playing
    /// nearby, dropping smoothly to 0 inside an active shockwave or combat/projectile wake zone so Air wind gusts
    /// yield cleanly to live impulses.</summary>
    internal static float GustMaskAt(Vector2 xy)
    {
        if (!Enabled.V || !(Strength.V > 0f)) return 1f;
        WorldImpulsesState s = _s;
        if (!s.AnyWaves && !s.AnyWakes) return 1f;
        float keep = 1f;
        float master = Math.Clamp(Strength.V, 0f, 2f);
        if (s.AnyWaves)
        {
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.Live[i]) continue;
                Vector3 c = s.Center[i];
                WaveEnvelope(s.Elapsed[i], s.TargetR[i], out float rFront, out float cavity, out float crest, out _);
                float zone = MathF.Max(rFront, s.TargetR[i]) + 3.5f;
                float dx = xy.X - c.X, dy = xy.Y - c.Y;
                float d2 = dx * dx + dy * dy;
                if (d2 >= zone * zone) continue;
                float dist = MathF.Sqrt(d2);
                float spatial = 1f - SmoothStep(zone * 0.55f, zone, dist);
                float active = Math.Clamp(MathF.Max(cavity, crest) * s.Strength[i] * master * 1.6f, 0f, 1f);
                keep *= 1f - spatial * active;
                if (keep <= 1e-3f) return 0f;
            }
        }
        if (s.AnyWakes)
        {
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.WakeLive[i] || s.WakeKind[i] == ImpulseWakeKind.Walker) continue;
                Vector3 a = s.WakeStart[i], b = s.WakeEnd[i];
                float zone = s.WakeRadius[i] + 2.5f;
                Vector2 ab = new(b.X - a.X, b.Y - a.Y);
                float len2 = ab.LengthSquared();
                float t = len2 > 1e-6f ? Math.Clamp(((xy.X - a.X) * ab.X + (xy.Y - a.Y) * ab.Y) / len2, 0f, 1f) : 1f;
                float dx = xy.X - (a.X + ab.X * t), dy = xy.Y - (a.Y + ab.Y * t);
                float d2 = dx * dx + dy * dy;
                if (d2 >= zone * zone) continue;
                float dist = MathF.Sqrt(d2);
                float u = Math.Clamp(s.WakeAge[i] / MathF.Max(s.WakeLife[i], 0.01f), 0f, 1f);
                float fade = (1f - u) * MathF.Sqrt(1f - u);
                float spatial = 1f - SmoothStep(zone * 0.45f, zone, dist);
                float active = Math.Clamp(fade * s.WakeStrength[i] * master * 1.4f, 0f, 1f);
                keep *= 1f - spatial * active;
                if (keep <= 1e-3f) return 0f;
            }
        }
        return keep;
    }

    private static Vector3 SampleField(WorldImpulsesState s, Vector3 at, float waveSpeed, float wakeSpeed,
                                       bool includeWalkers, uint excludeObj, uint excludeModel)
    {
        Vector3 total = Vector3.Zero;
        if (s.AnyWaves)
        {
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.Live[i]) continue;
                if (excludeObj != 0u && s.SourceObj[i] == excludeObj) continue;
                if (excludeModel != 0u && s.SourceModel[i] == excludeModel) continue;
                Vector3 d = at - s.Center[i];
                float dz = MathF.Abs(d.Z);
                if (dz > 5.5f) continue;
                float r2 = d.X * d.X + d.Y * d.Y;
                WaveEnvelope(s.Elapsed[i], s.TargetR[i], out float rFront, out float cavity, out float crest, out _);
                float outer = rFront + 3.2f;
                if (r2 >= outer * outer) continue;
                float dist = MathF.Sqrt(MathF.Max(r2, 1e-8f));
                float maxReach = SampleReach(s.ReachA[i], s.ReachB[i], d.X, d.Y);
                if (dist > maxReach + 0.6f) continue;
                float zGate = 1f - SmoothStep(2.5f, 5.5f, dz);
                float wallGate = 1f - SmoothStep(maxReach - 0.35f, maxReach + 0.55f, dist);
                float bandW = MathF.Max(1.35f, rFront * 0.28f);
                float cd = (dist - rFront) / bandW;
                float ring = MathF.Exp(-cd * cd);
                float inner = dist < rFront ? (1f - dist / MathF.Max(rFront, 0.25f)) * 0.35f : 0f;
                float mag = waveSpeed * s.Strength[i] * zGate * wallGate * (crest * ring + cavity * inner);
                if (mag <= 1e-4f) continue;
                Vector2 dir = dist > 1e-3f ? new Vector2(d.X / dist, d.Y / dist) : Vector2.UnitX;
                total += new Vector3(dir.X * mag, dir.Y * mag, mag * (0.28f * ring));
            }
        }
        if (s.AnyWakes)
        {
            for (int i = 0; i < MaxSlots; i++)
            {
                if (!s.WakeLive[i]) continue;
                if (!includeWalkers && s.WakeKind[i] == ImpulseWakeKind.Walker) continue;
                Vector3 a = s.WakeStart[i], b = s.WakeEnd[i];
                float r = s.WakeRadius[i] + 0.8f;
                float minX = MathF.Min(a.X, b.X) - r, maxX = MathF.Max(a.X, b.X) + r;
                float minY = MathF.Min(a.Y, b.Y) - r, maxY = MathF.Max(a.Y, b.Y) + r;
                if (at.X < minX || at.X > maxX || at.Y < minY || at.Y > maxY) continue;
                Vector3 ab = b - a;
                float len2 = ab.LengthSquared();
                float t = len2 > 1e-6f ? Math.Clamp(Vector3.Dot(at - a, ab) / len2, 0f, 1f) : 1f;
                Vector3 closest = a + ab * t;
                Vector3 off = at - closest;
                float d2 = off.LengthSquared();
                if (d2 >= r * r) continue;
                float u = Math.Clamp(s.WakeAge[i] / MathF.Max(s.WakeLife[i], 0.01f), 0f, 1f);
                float ageFade = (1f - u) * MathF.Sqrt(1f - u);
                float dist = MathF.Sqrt(MathF.Max(d2, 1e-8f));
                float fall = 1f - dist / r;
                float mag = wakeSpeed * s.WakeStrength[i] * ageFade * fall * fall;
                Vector3 radial = dist > 1e-3f ? off / dist : Vector3.UnitZ;
                Vector3 along = len2 > 1e-6f ? ab / MathF.Sqrt(len2) : Vector3.Zero;
                total += (radial * 0.65f + along * 0.55f + Vector3.UnitZ * 0.15f) * mag;
            }
        }
        return total;
    }

    private static float SampleReach(in Vector4 a, in Vector4 b, float dx, float dy)
    {
        if (dx * dx + dy * dy < 1e-8f) return a.X;
        float ang = MathF.Atan2(dy, dx);
        if (ang < 0f) ang += MathF.Tau;
        float f = ang * (8f / MathF.Tau);
        int k0 = (int)MathF.Floor(f) & 7;
        int k1 = (k0 + 1) & 7;
        float t = f - MathF.Floor(f);
        float r0 = Lane8(in a, in b, k0);
        float r1 = Lane8(in a, in b, k1);
        return r0 + (r1 - r0) * t;
    }

    private static float Lane8(in Vector4 a, in Vector4 b, int k) => k switch
    {
        0 => a.X, 1 => a.Y, 2 => a.Z, 3 => a.W,
        4 => b.X, 5 => b.Y, 6 => b.Z, _ => b.W,
    };

    private static float SmoothStep(float e0, float e1, float x)
    {
        float t = Math.Clamp((x - e0) / MathF.Max(e1 - e0, 1e-6f), 0f, 1f);
        return t * t * (3f - 2f * t);
    }

    internal static string Describe()
    {
        WorldImpulsesState s = _s;
        return !Enabled.V
            ? "off"
            : $"on (strength {Strength.V:F2}), {ActiveWaveCount}/{MaxSlots} wave(s), {ActiveWakeCount}/{MaxSlots} wake(s), "
            + $"totals: {s.TotalBlasts} blasts, {s.TotalWakes} wakes, {s.TotalCombat} combat";
    }
}
