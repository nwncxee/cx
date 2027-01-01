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
    public Int4 Counts;         // x = waveCount, y = wakeCount, z = prevWaveCount, w = flags (bit 0 = airWavesOn, bits 8..15 = walkerWakeMask)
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

/// <summary>Lifetime owner for global world shockwaves and continuous wakes, which lie where the cloth reads them in Rust; begun anew on area
/// reset.</summary>
internal sealed unsafe class WorldImpulsesState
{
    internal readonly RustP17AcImpCore* At = (RustP17AcImpCore*)NativeMemory.Alloc((nuint)sizeof(RustP17AcImpCore));

    public ref RustP17AcImpCore Core => ref *At;

    internal WorldImpulsesState() => Core = Fresh();

    internal static RustP17AcImpCore Fresh()
    {
        RustP17AcImpCore none = default;
        RustHost.P17AcImpInit(ref none);
        return none;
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

    private const float MinWaveRadius = 1.25f;

    /// <summary>Peak wind velocity (m/s) delivered to cloth/dangly physics at a unit-strength shockwave crest.</summary>
    private const float ClothWaveSpeed = 16f;
    /// <summary>Peak wind velocity (m/s) delivered to cloth/dangly physics along a unit-strength wake.</summary>
    private const float ClothWakeSpeed = 8.5f;
    /// <summary>Peak particle push speed (m/s) at a unit-strength shockwave crest.</summary>
    private const float PartWaveSpeed = 9.5f;
    /// <summary>Peak particle push speed (m/s) along a unit-strength wake.</summary>
    private const float PartWakeSpeed = 4.5f;

    private static readonly WorldImpulsesState _s = new();

    /// <summary>Where the field lies for as long as the process.</summary>
    internal static unsafe RustP17AcImpCore* At => _s.At;

    /// <summary>True when impulses are enabled with non-zero master strength and at least one wave or wake is live.</summary>
    internal static bool HasActive
    {
        [MethodImpl(MethodImplOptions.AggressiveInlining)]
        get => Enabled.V && Strength.V > 0f && (_s.Core.AnyWaves != 0 || _s.Core.AnyWakes != 0);
    }

    /// <summary>Number of live shockwaves currently active.</summary>
    internal static int ActiveWaveCount => Enabled.V ? RustHost.P17AcImpCountLive(ref _s.Core, wakes: false) : 0;

    /// <summary>Number of live wake capsules currently active.</summary>
    internal static int ActiveWakeCount => Enabled.V ? RustHost.P17AcImpCountLive(ref _s.Core, wakes: true) : 0;

    /// <summary>Drop all active shockwaves and wakes (area change or test reset).</summary>
    internal static void Reset() => _s.Core = WorldImpulsesState.Fresh();

    /// <summary>Advance once per scene frame; clears cleanly on area/scene change.</summary>
    internal static void Frame(DbId scene, int frame, float dt)
        => RustHost.P17AcImpFrameStep(ref _s.Core, Enabled.V, scene.Value, frame, dt);

    /// <summary>Advance when driven directly by <see cref="AirScene.Step"/> in headless self-checks without a live
    /// scene frame; no-op once <see cref="Frame"/> owns the per-frame cadence.</summary>
    internal static void StepIfStandalone(float dt)
    {
        if (_s.Core.FrameManaged == 0) Step(dt);
    }

    /// <summary>Reset when driven standalone by <see cref="AirScene"/> self-checks without clearing live world
    /// impulses if a player toggles <c>air.enabled</c> mid-session.</summary>
    internal static void ResetIfStandalone()
    {
        if (_s.Core.FrameManaged == 0) Reset();
    }

    /// <summary>Advance all live shockwaves and wakes by <paramref name="dt"/> seconds, snapshotting previous-frame
    /// wave radii first for exact grass motion vectors. Hot: allocates nothing.</summary>
    internal static void Step(float dt)
        => RustHost.P17AcImpStep(ref _s.Core, Enabled.V, dt);

    /// <summary>Enqueue or coalesce an expanding shockwave at <paramref name="at"/> with walkmesh occlusion.
    /// <paramref name="sourceObj"/> and <paramref name="sourceModel"/> tag the detonating VFX so spells such as
    /// Ice Storm never push their own or sibling falling spikes.</summary>
    internal static void Blast(Vector3 at, float radius, Vector3 tintSrgb = default, float glowScale = 0.25f,
                               float strength = 1f, uint sourceObj = 0u, uint sourceModel = 0u)
    {
        if (!Enabled.V || !(radius >= MinWaveRadius) || !(strength > 0f) || !float.IsFinite(at.X) || !float.IsFinite(at.Y) || !float.IsFinite(at.Z))
            return;
        WorldImpulsesState s = _s;
        float floor = GroundMist.FloorAt(at.X, at.Y);
        RustP17AcBlastOutcome res = RustHost.P17AcImpBlast(
            ref s.Core, true, at, floor, radius, tintSrgb, glowScale, strength, sourceObj, sourceModel);
        if (res.Action is RustHost.P17AcBlastInserted or RustHost.P17AcBlastCoalescedExpanded)
        {
            FillReach(new Vector3(res.CenterX, res.CenterY, res.CenterZ), res.ReachMaxDist, out Vector4 reachA, out Vector4 reachB);
            RustHost.P17AcImpSetWaveReach(ref s.Core, res.Slot, reachA, reachB);
        }
    }

    /// <summary>Case-insensitive FNV-1a hash of a VFX model name for same-spell self-exclusion; 0 for empty.</summary>
    internal static uint ModelHash(string? name) => RustHost.P17AcImpModelHash(name);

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
        RustP17AcHeavyWaveReq req = RustHost.P17AcImpCombatHit(
            ref _s.Core, Enabled.V, Combat.V, at, pushDir, mag, GroundMist.MaxPartStep);
        if (req.EmitWave != 0)
            Blast(at, req.Radius, tintSrgb: default, glowScale: 0.12f, strength: req.Strength);
    }

    /// <summary>Emit a subtle directional air-cleave wake in front of a creature swinging a weapon.</summary>
    internal static void WeaponSwing(Vector3 origin, Vector2 fwd, float reach = 1.5f)
        => RustHost.P17AcImpWeaponSwing(ref _s.Core, Enabled.V, Combat.V, origin, fwd, reach, GroundMist.MaxPartStep);

    private static void AddWake(Vector3 was, Vector3 now, float radius, float life, Vector3 tintSrgb,
                                float crestBoost, float strength, ImpulseWakeKind kind)
    {
        float maxJump = kind == ImpulseWakeKind.Projectile ? 6f : GroundMist.MaxPartStep;
        RustHost.P17AcImpAddWake(
            ref _s.Core, Enabled.V, was, now, radius, life, tintSrgb, crestBoost, strength, (byte)kind, maxJump);
    }

    private static void FillReach(Vector3 center, float maxDist, out Vector4 reachA, out Vector4 reachB)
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
        => RustHost.P17AcImpPackWaves(ref _s.Core, Enabled.V, pos, param, tint, reachA, reachB);

    /// <summary>Pack all live wake capsules into span buffers (shared by <see cref="AirScene"/> and self-checks).</summary>
    internal static int PackWakes(Span<Vector4> start, Span<Vector4> end, Span<Vector4> tint)
        => RustHost.P17AcImpPackWakes(ref _s.Core, Enabled.V, start, end, tint);

    /// <summary>Pack the complete <see cref="ImpulseBlock"/> UBO for the current Vulkan frame. Hot: allocates nothing.</summary>
    internal static void PackBlock(out ImpulseBlock b)
        => RustHost.P17AcImpPackBlock(
            ref _s.Core, Enabled.V, Strength.V, Grass.V, Water.V, Weather.V, AirScene.On() && !Air.Still, out b);

    // ---- CPU physics samplers (cloth/dangly & particles) ------------------------------------------------

    /// <summary>What the cloth in Rust goes by: whether blasts are felt and walkers leave wakes, and how much cloth feels of a blast.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static unsafe void SayTo(DbAnim.ClothView* v)
    {
        (v->Blasts, v->Wakes) = (Enabled.V && Strength.V > 0f, Enabled.V);
        v->ClothGain = Enabled.V ? Strength.V * Cloth.V : 0f;
    }

    /// <summary>Evaluate transient air velocity (world m/s) at <paramref name="at"/> for cloth, banners, hair,
    /// and swaying plants (<see cref="DbAnim"/>). Fast single-branch exit when no impulses are live.</summary>
    internal static Vector3 SampleClothVelocity(Vector3 at)
    {
        float gain = Enabled.V ? Strength.V * Cloth.V : 0f;
        if (!(gain > 0f)) return Vector3.Zero;
        WorldImpulsesState s = _s;
        if (s.Core.AnyWaves == 0 && s.Core.AnyWakes == 0) return Vector3.Zero;
        return RustHost.P17AcImpSampleField(
            ref s.Core, at, ClothWaveSpeed * gain, ClothWakeSpeed * gain, includeWalkers: false, excludeObj: 0u, excludeModel: 0u);
    }

    /// <summary>The field itself, for the particles, which are pushed by it and leave wakes in it (<c>emitters::Sim::run</c>).</summary>
    internal static ref RustP17AcImpCore Field => ref _s.Core;
    /// <summary>How hard it pushes a particle, beside <see cref="PartWaveSpeed"/>.</summary>
    internal static float ParticleGain => Enabled.V ? Strength.V * Particles.V : 0f;

    /// <summary>Ambient Air wind-gust availability at world XY (<paramref name="xy"/>): 1 when no impulse is playing
    /// nearby, dropping smoothly to 0 inside an active shockwave or combat/projectile wake zone so Air wind gusts
    /// yield cleanly to live impulses.</summary>
    internal static float GustMaskAt(Vector2 xy)
        => RustHost.P17AcImpGustMaskAt(ref _s.Core, Enabled.V, Strength.V, xy);

    /// <summary>One step of the ambient wind streaks, which ask the same mask themselves: where each one is and where a
    /// new one would be born.</summary>
    internal static RustTailsAirDriftStepOut StepDrift(in RustTailsAirDriftStepParams p, float[] floor, AirSpindrift d)
        => RustHost.P19TailsAirStepDrift(in p, floor, ref _s.Core, HasActive ? Strength.V : 0f,
                                         d.Pos, d.Vel, d.Age, d.Life, d.Seed, d.Live);

    internal static string Describe()
    {
        WorldImpulsesState s = _s;
        return !Enabled.V
            ? "off"
            : $"on (strength {Strength.V:F2}), {ActiveWaveCount}/{MaxSlots} wave(s), {ActiveWakeCount}/{MaxSlots} wake(s), "
            + $"totals: {s.Core.TotalBlasts} blasts, {s.Core.TotalWakes} wakes, {s.Core.TotalCombat} combat";
    }
}
