using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Fixed 16-element <see cref="Vector4"/> array for std140 UBO packing without unsafe <c>fixed</c> buffers.</summary>
[InlineArray(FluidWater.MaxMovers)]
internal struct FluidVec4x16
{
    private Vector4 _e0;
}

/// <summary>Fixed 8-element <see cref="Vector4"/> array for waterfall plunge-line std140 UBO packing.</summary>
[InlineArray(FluidWater.MaxWaterfalls)]
internal struct FluidVec4x8
{
    private Vector4 _e0;
}

/// <summary>The <c>CxFluid</c> std140 uniform block (<c>cx_fluidblk.glsl</c>, <see cref="UboSlots.Fluid"/>),
/// staged per fluid substep and read by the FFT ocean cascade, ripple solver, splash particles, and water shader.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct FluidBlock
{
    public Vector4 Origin;        // xy = clipmap world min XY (m), z = world span (m), w = 1 / world span
    public Vector4 Time;          // x = substep dt (s), y = total sim time (s), z = cellSize (m), w = rainRate (0..1)
    public Vector4 Shift;         // xy = clipmap shift in texels, z = gridSize (float), w = 1 / gridSize
    public Vector4 Wind;          // xy = unit wind dir, z = wind strength (0..4), w = waveHeightScale
    public Vector4 Look;          // x = clarity, y = caustics, z = foam, w = splashStrength (0..1)
    public Int4 Counts;           // x = moverCount, y = particleCap, z = flags (bit 0 = reset, bit 1 = splashesOn, bit 2 = fftReady, bit 3 = obsReady), w = frameSeed
    public Vector4 Ocean;         // x = oceanL0 (m), y = oceanL1 (m), z = chopScale, w = refWaterZ (m)
    public Vector4 ObsBounds;     // xy = obstacle map min XY (m), z = obsSpan (128 m), w = 1 / obsSpan
    public Vector4 River;         // xy = focus river world velocity (m/s), z = turbulence, w = foamMult
    public FluidVec4x16 MoverPos; // xyz = world pos, w = radius (m)
    public FluidVec4x16 MoverVel; // xyz = velocity (m/s), w = strength
    public Int4 FallCtrl;         // x = waterfallCount (0..8), y = focusX bits, z = focusY bits, w = hasFocus
    public FluidVec4x8 FallSeg;   // xy = plunge p0 (m), zw = plunge p1 (m)
    public FluidVec4x8 FallMeta;  // x = topZ (m), y = botZ (m), z = outDir.x, w = outDir.y

    /// <summary>Pin the C# staging layout to <c>cx_fluidblk.glsl</c>'s <c>CxFluid</c> declaration and Rust <see cref="CxFluidBlockRaw"/>.</summary>
    internal static void Pin(Checker check)
    {
        var b = default(FluidBlock);
        int size = Unsafe.SizeOf<FluidBlock>();
        check.Expect(size == 928, $"FluidBlock is 928 B (got {size} B)");
        check.Expect(size == Unsafe.SizeOf<CxFluidBlockRaw>(),
            $"FluidBlock ({size} B) matches Rust CxFluidBlockRaw ({Unsafe.SizeOf<CxFluidBlockRaw>()} B)");
        int oceanOff = Std140.At(ref b, ref b.Ocean);
        int obsOff = Std140.At(ref b, ref b.ObsBounds);
        int riverOff = Std140.At(ref b, ref b.River);
        int fallCtrlOff = Std140.At(ref b, ref b.FallCtrl);
        int fallSegOff = Std140.At(ref b, ref b.FallSeg);
        int fallMetaOff = Std140.At(ref b, ref b.FallMeta);
        check.Expect(oceanOff == 96 && obsOff == 112 && riverOff == 128
                  && fallCtrlOff == 656 && fallSegOff == 672 && fallMetaOff == 800,
            $"uFlOcean=96, uFlObsBounds=112, uFlRiver=128, uFlFallCtrl=656, uFlFallSeg=672, uFlFallMeta=800 (got {oceanOff}, {obsOff}, {riverOff}, {fallCtrlOff}, {fallSegOff}, {fallMetaOff})");
        Std140.Pin(check, ShaderSource.Get("cx_fluidblk.glsl"), "CxFluid", UboSlots.Fluid, size,
        [
            ("uFlOrigin", Std140.At(ref b, ref b.Origin)),
            ("uFlTime", Std140.At(ref b, ref b.Time)),
            ("uFlShift", Std140.At(ref b, ref b.Shift)),
            ("uFlWind", Std140.At(ref b, ref b.Wind)),
            ("uFlLook", Std140.At(ref b, ref b.Look)),
            ("uFlCounts", Std140.At(ref b, ref b.Counts)),
            ("uFlOcean", oceanOff),
            ("uFlObsBounds", obsOff),
            ("uFlRiver", riverOff),
            ("uFlMoverPos", Std140.At(ref b, ref b.MoverPos)),
            ("uFlMoverVel", Std140.At(ref b, ref b.MoverVel)),
            ("uFlFallCtrl", fallCtrlOff),
            ("uFlFallSeg", fallSegOff),
            ("uFlFallMeta", fallMetaOff),
        ]);
    }
}

/// <summary>Cached world-space XY bounds, elevation, and representative world river velocity of one horizontal
/// water tile mesh, rebuilt once per area inside <c>VkFluidSubdivSync</c> for zero-allocation checks.</summary>
internal struct FluidWaterBox
{
    public float MinX, MaxX, MinY, MaxY, WaterZ;
    public float FlowVx, FlowVy, FlowTurb, FlowFoam;
    public int FlowMode;
    public int TexId;
}

/// <summary>Live per-object water submersion wetness and drying state tracked by <see cref="FluidWater"/>.</summary>
internal struct WetObjectEntry
{
    public DbId ObjId;
    public int ObjIdx;
    public uint LevelMs;
    public uint LineRelMm;
    public uint UpperBits;
    public float Wetness;
    public float WetTopZ;
    public float DripRate;
    public float PosX, PosY, BaseZ, Radius;
    public bool InWater;
    public bool IsCreature;
    public int LastSeenFrame;
}

/// <summary>Lifetime owner for the Rust <c>FluidWaterCore</c> handle and reusable wake-mover scratch buffers.</summary>
internal sealed class FluidWaterState
{
    public nint Core;
    public CxFluidFrameSummary Last;
    public int MoverCount;

    public bool HasPrevFocus;
    public Vector3 PrevFocus;
    public uint LastScene;
    public float RefWaterZ;

    public readonly Vector4[] MoverPos = new Vector4[FluidWater.MaxMovers];
    public readonly Vector4[] MoverVel = new Vector4[FluidWater.MaxMovers];
    public readonly Vector4[] WakeStart = new Vector4[WorldImpulses.MaxSlots];
    public readonly Vector4[] WakeEnd = new Vector4[WorldImpulses.MaxSlots];
    public readonly Vector4[] WakeTint = new Vector4[WorldImpulses.MaxSlots];

    public FluidWaterBox[] WaterBoxes = [];
    public int WaterBoxCount;
    public readonly WetObjectEntry[] WetEntries = new WetObjectEntry[FluidWater.MaxWetObjects];
    public readonly short[] WetSlotByObj = FluidWater.NewWetSlotMap();
    public readonly uint[] WetUpperByObj = new uint[SceneDb.MaxObjects];
    public int WetCount;
    public int WetDripCount;
    public int WetClock;

    public readonly BuoyancyEntry[] BuoyEntries = new BuoyancyEntry[FluidWater.MaxBuoyancyObjects];
    public readonly short[] BuoySlotByObj = FluidWater.NewWetSlotMap();
    public readonly byte[] BuoyKindByObj = new byte[SceneDb.MaxObjects];
    public readonly float[] BuoyZByObj = new float[SceneDb.MaxObjects];
    public readonly Matrix4x4[] BuoyMatByObj = new Matrix4x4[SceneDb.MaxObjects];
    public int BuoyCount;
    public int BuoyActiveCount;
    public int BuoyProbeCount;
    public int BuoyancyClock;

    public float LastFrameDt;
    public bool CamOverWater, CamNearWater, CamUnderwaterActive;
    public float CamWaterZ, CamLensWet, CamSubmergeFrac, CamAudioMuffle;
    public uint CamLensWetMs;

    public bool HasWaterUnion, ObsHasBounds, ObsAreaLocked, ObsBoundsDirty, ObsForceDirty;
    public float WaterUnionMinX, WaterUnionMaxX, WaterUnionMinY, WaterUnionMaxY;
    public float ObsOriginX, ObsOriginY, ObsSpanM;
    public Vector4 FocusRiver;

    public readonly CxFluidWaterfallLine[] WaterfallLines = new CxFluidWaterfallLine[FluidWater.MaxWaterfalls];
    public readonly Vector4[] WaterfallSegs = new Vector4[FluidWater.MaxWaterfalls];
    public readonly Vector4[] WaterfallMetas = new Vector4[FluidWater.MaxWaterfalls];
    public int WaterfallCount;
    public ulong[] CapturedWaterfallMask = [];
    public int CapturedWaterfallCount;
    public int WaterfallClock;
    public ulong[] FluidOwnedMask = [];
    public int FluidOwnedCount;
    public int WaterOwnClock;
    public float LastWindX, LastWindY, LastWindSpeed;

    public nint EnsureCore()
    {
        if (Core == 0) Core = RustHost.FluidWaterNew();
        return Core;
    }
}

/// <summary>Thin managed facade over the Verus-verified Rust <c>cx_core::fluid_water</c> controller for
/// dual-cascade FFT ocean waves, local interactive ripple wakes, and splash particles.</summary>
internal static partial class FluidWater
{
    internal const int MaxMovers = 16;
    internal const int MaxWaterfalls = 8;
    internal const int FlowModeWaterfall = 4;
    internal const uint WfCandExplicitWaterfall = 1u << 0;
    internal const uint WfCandExplicitOptOut = 1u << 1;
    internal const uint WfCandHasWaterClass = 1u << 2;
    internal const uint WfCandAnimUv = 1u << 3;
    internal const uint WfCandSoftAlpha = 1u << 4;
    internal const uint WfCandNameHint = 1u << 5;
    internal const uint WfCandRejectEmissive = 1u << 6;
    internal const uint WfCandIsTile = 1u << 7;
    internal const uint WfCandMixedWaterMesh = 1u << 8;
    internal const uint WfMatchHasUpper = 1u << 0;
    internal const uint WfMatchHasLower = 1u << 1;
    internal const uint WfMatchSoftAlpha = 1u << 2;
    internal const uint WfMatchIsLip = 1u << 3;
    internal const uint WfMatchCapturedNonWater = 1u << 4;
    internal const uint WfMatchMixedWaterMesh = 1u << 5;
    internal const int FftSize = 256;
    internal const int FftTiles = 4;
    internal const int FlowFieldSize = 128;
    internal const int NsGridSize = 256;
    internal const int MaxParticles = 8192;
    internal const float FixedDt = 1f / 60f;
    internal const int MaxSubstepsCap = 3;
    internal const int FlagReset = 1, FlagSplashes = 2, FlagFftReady = 4, FlagObsReady = 8, FlagFftReset = 16, FlagNsReady = 32;
    internal const float ObsZBelowM = 6f, ObsZAboveM = 10f;
    internal const float ObsSlabAboveM = 0.60f;
    internal const float ObsWorldSpanM = 128f;
    private const float ObsAreaLockMaxExtentM = 112f;
    private const float ObsRecenterDriftM = 10f;
    private const float ObsCamShiftMaxM = 16f;

    internal const string ShdFftInitCs = "cx_flfft_init_cs";
    internal const string ShdFftSpecCs = "cx_flfft_spec_cs";
    internal const string ShdFftHCs = "cx_flfft_h_cs";
    internal const string ShdFftVCs = "cx_flfft_v_cs";
    internal const string ShdFftPackCs = "cx_flfft_pack_cs";
    internal const string ShdObsVs = "cx_flobs_v";
    internal const string ShdObsFs = "cx_flobs_f";
    internal const string ShdObsCs = "cx_flobs_cs";
    internal const string ShdObsDiffCs = "cx_flobs_diff_cs";
    internal const string ShdObsApplyCs = "cx_flobs_up_cs";
    internal const string ShdFlowIterCs = "cx_flflow_it_cs";
    internal const string ShdFlowGradCs = "cx_flflow_gr_cs";
    internal const string ShdNsAdvCs = "cx_flns_adv_cs";
    internal const string ShdNsDivCs = "cx_flns_div_cs";
    internal const string ShdNsSorCs = "cx_flns_sor_cs";
    internal const string ShdNsPrjCs = "cx_flns_prj_cs";
    internal const string ShdRipCs = "cx_flrip_cs";
    internal const string ShdWetCs = "cx_flwet_cs";
    internal const string ShdPartCs = "cx_flpart_cs";
    /// <summary>Linear drying duration (seconds) for wave-washed and splash-soaked ground in <c>cx_flwet_cs</c>.</summary>
    internal const float GroundWetDrySeconds = 60f;
    internal const string ShdPartVs = "cx_flpart_vs";
    internal const string ShdPartFs = "cx_flpart_fs";
    internal const string ShdWaterVs = "cx_flwater_vs";
    internal const string ShdWaterFs = "cx_flwater_fs";
    internal const string ShdUnderFs = "cx_flunder_fs";

    private const float MinPlayerSpeed = 0.15f;
    private const float MaxPlayerStep = 6f;
    private const float MaxMoverSpeed = 8f;
    private const float PlayerWakeRadius = 0.42f;
    private const float PlayerDedupDistSq = 0.65f * 0.65f;
    private const float WakeVelScale = 3f;

    private static FluidWaterState _s = new();

    /// <summary>True when both master water and the GPU fluid simulation are enabled.</summary>
    internal static bool Active => Water.Enabled.V && Water.Fluid.V;

    /// <summary>True when GPU water splashes and spray should simulate and render.</summary>
    internal static bool SplashesActive => Active && Water.Splashes.V;

    /// <summary>Current quality tier index (0 = Low, 1 = Medium, 2 = High).</summary>
    internal static byte QualityTier
    {
        get
        {
            string q = Water.FluidQuality.V;
            if (string.Equals(q, Water.QualityLevels[0], StringComparison.OrdinalIgnoreCase)) return 0;
            if (string.Equals(q, Water.QualityLevels[2], StringComparison.OrdinalIgnoreCase)) return 2;
            return 1;
        }
    }

    /// <summary>Current local ripple clipmap resolution per side (128 or 256).</summary>
    internal static int GridSize
        => _s.Last.GridSize > 0 ? (int)_s.Last.GridSize : (int)RustHost.FluidWaterQualitySpec(QualityTier).GridSize;

    /// <summary>Number of fixed-dt ripple substeps scheduled for the current frame.</summary>
    internal static int PendingSubsteps => (int)_s.Last.Substeps;

    /// <summary>Maximum GPU splash particles active at the current quality tier.</summary>
    internal static int ParticleCap
        => _s.Last.ParticleCap > 0 ? (int)_s.Last.ParticleCap : (int)RustHost.FluidWaterQualitySpec(QualityTier).ParticleCap;

    /// <summary>Maximum edge length in meters for subdivided water surface triangles at the active quality tier.</summary>
    internal static float MaxEdgeMeters
        => (_s.Last.MaxEdgeMm > 0 ? _s.Last.MaxEdgeMm : RustHost.FluidWaterQualitySpec(QualityTier).MaxEdgeMm) * 0.001f;

    /// <summary>True once the dual-cascade FFT ocean spectrum has been synthesized on the GPU.</summary>
    internal static bool FftReady => _s.Last.FftReady != 0;

    /// <summary>True once the top-down solid obstacle capture map has been populated on the GPU.</summary>
    internal static bool ObsReady => _s.Last.ObsReady != 0;

    /// <summary>True once the live 128x128 2D incompressible Navier-Stokes velocity field is ready.</summary>
    internal static bool NsReady => _s.Last.NsReady != 0;

    /// <summary>Current reference water surface elevation in meters.</summary>
    internal static float ReferenceWaterZ => _s.RefWaterZ;

    /// <summary>Resolve verified ripple grid size, world span (m), max substeps, and splash particle cap from Rust.</summary>
    internal static void QualitySpec(out int gridSize, out float worldSpan, out int maxSubsteps, out int particleCap)
    {
        CxFluidQualitySpec spec = RustHost.FluidWaterQualitySpec(QualityTier);
        gridSize = (int)spec.GridSize;
        worldSpan = spec.WorldSpanM;
        maxSubsteps = (int)spec.MaxSubsteps;
        particleCap = (int)spec.ParticleCap;
    }

    /// <summary>Reset all fluid simulation state (area change or test reset) without leaking the Rust handle.</summary>
    internal static void Reset()
    {
        FluidWaterState s = _s;
        if (s.Core != 0) RustHost.FluidWaterReset(s.Core);
        s.Last = default;
        s.MoverCount = 0;
        s.HasPrevFocus = false;
        s.LastScene = 0;
        s.RefWaterZ = 0f;
        s.LastFrameDt = 0f;
        ClearWetness(s);
        ClearBuoyancy(s);
        ClearCameraUnderwater(s);
        s.WaterBoxCount = 0;
        s.HasWaterUnion = false;
        s.ObsHasBounds = false;
        s.ObsAreaLocked = false;
        s.ObsBoundsDirty = false;
        s.ObsForceDirty = false;
        s.ObsOriginX = 0f;
        s.ObsOriginY = 0f;
        s.ObsSpanM = ObsWorldSpanM;
        s.FocusRiver = Vector4.Zero;
        ClearWaterfallsInternal(s);
        ClearFluidOwnedInternal(s);
    }

    /// <summary>Number of active waterfall plunge lines packed into <c>CxFluid</c>.</summary>
    internal static int WaterfallCount => _s.WaterfallCount;

    /// <summary>True when at least one non-water slot was captured into the fluid waterfall pass.</summary>
    internal static bool HasCapturedWaterfalls => _s.CapturedWaterfallCount > 0;

    /// <summary>Monotonic clock bumped whenever captured non-water waterfall slots change so static batch caches rebuild.</summary>
    internal static int WaterfallClock => _s.WaterfallClock;

    /// <summary>True when <paramref name="slot"/> is a non-water slot currently routed into the fluid waterfall pass.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool IsCapturedWaterfallSlot(int slot)
    {
        FluidWaterState s = _s;
        if (s.CapturedWaterfallCount == 0 || slot < 0) return false;
        int w = slot >> 6;
        ulong[] mask = s.CapturedWaterfallMask;
        return (uint)w < (uint)mask.Length && (mask[w] & (1UL << (slot & 63))) != 0;
    }

    private static void ClearWaterfallsInternal(FluidWaterState s)
    {
        if (s.CapturedWaterfallCount > 0)
        {
            Array.Clear(s.CapturedWaterfallMask);
            s.CapturedWaterfallCount = 0;
            s.WaterfallClock++;
        }
        if (s.WaterfallCount > 0)
        {
            Array.Clear(s.WaterfallLines);
            Array.Clear(s.WaterfallSegs);
            Array.Clear(s.WaterfallMetas);
            s.WaterfallCount = 0;
            if (s.Core != 0) RustHost.FluidWaterSetWaterfalls(s.Core, default, default);
        }
    }

    /// <summary>Clear active waterfall lines and release any captured non-water slots (e.g. when <c>water.fluid</c> turns off).</summary>
    internal static void ClearWaterfalls() => ClearWaterfallsInternal(_s);

    /// <summary>Publish detected waterfall plunge lines to Rust and update the captured non-water slot bitset.
    /// Returns true if the plunge lines changed (so the baked 2D Laplace channel flow re-solves).</summary>
    internal static bool SetWaterfalls(ReadOnlySpan<CxFluidWaterfallLine> lines, ReadOnlySpan<int> capturedNonWaterSlots)
    {
        FluidWaterState s = _s;
        int n = Math.Min(lines.Length, MaxWaterfalls);
        bool linesChanged = n != s.WaterfallCount;
        if (!linesChanged)
        {
            for (int i = 0; i < n; i++)
            {
                if (Vector4.DistanceSquared(s.WaterfallLines[i].Seg, lines[i].Seg) > 1e-4f
                    || Vector4.DistanceSquared(s.WaterfallLines[i].Meta, lines[i].Meta) > 1e-4f)
                {
                    linesChanged = true;
                    break;
                }
            }
        }
        if (linesChanged)
        {
            for (int i = 0; i < n; i++)
            {
                s.WaterfallLines[i] = lines[i];
                s.WaterfallSegs[i] = lines[i].Seg;
                s.WaterfallMetas[i] = lines[i].Meta;
            }
            for (int i = n; i < MaxWaterfalls; i++)
            {
                s.WaterfallLines[i] = default;
                s.WaterfallSegs[i] = Vector4.Zero;
                s.WaterfallMetas[i] = Vector4.Zero;
            }
            s.WaterfallCount = n;
            nint core = s.EnsureCore();
            if (core != 0)
                RustHost.FluidWaterSetWaterfalls(core, s.WaterfallSegs.AsSpan(0, n), s.WaterfallMetas.AsSpan(0, n));
        }

        if (PublishSlotMask(ref s.CapturedWaterfallMask, ref s.CapturedWaterfallCount, capturedNonWaterSlots))
            s.WaterfallClock++;
        return linesChanged;
    }

    /// <summary>Replace a slot bitset with exactly <paramref name="slots"/> (negative entries ignored). True when the
    /// set changed. Grows <paramref name="mask"/> only when a slot lands past its end.</summary>
    private static bool PublishSlotMask(ref ulong[] mask, ref int count, ReadOnlySpan<int> slots)
    {
        int maxSlot = -1;
        for (int i = 0; i < slots.Length; i++)
            if (slots[i] > maxSlot) maxSlot = slots[i];
        int needWords = maxSlot >= 0 ? (maxSlot >> 6) + 1 : 0;
        if (mask.Length < needWords)
            Array.Resize(ref mask, Math.Max(64, Math.Max(needWords, mask.Length * 2)));

        bool changed = slots.Length != count;
        if (!changed)
        {
            for (int i = 0; i < slots.Length; i++)
            {
                int sl = slots[i];
                if (sl < 0 || (mask[sl >> 6] & (1UL << (sl & 63))) == 0)
                {
                    changed = true;
                    break;
                }
            }
        }
        if (!changed) return false;
        if (mask.Length > 0)
            Array.Clear(mask);
        int added = 0;
        for (int i = 0; i < slots.Length; i++)
        {
            int sl = slots[i];
            if (sl < 0) continue;
            int w = sl >> 6;
            ulong bit = 1UL << (sl & 63);
            if ((mask[w] & bit) == 0)
            {
                mask[w] |= bit;
                added++;
            }
        }
        count = added;
        return true;
    }

    /// <summary>Monotonic clock bumped whenever the set of fluid-owned water slots changes, so static batch caches
    /// regroup water batches into fluid-owned and stock halves.</summary>
    internal static int WaterOwnClock => _s.WaterOwnClock;

    /// <summary>Number of water slots the fluid surface or waterfall pass currently draws.</summary>
    internal static int FluidOwnedCount => _s.FluidOwnedCount;

    /// <summary>True when <paramref name="slot"/> is a water slot the fluid path draws (it has a subdivided run), so
    /// the stock water program must leave it alone. Every other water slot keeps the stock program in fluid mode.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool IsFluidOwnedSlot(int slot)
    {
        FluidWaterState s = _s;
        if (s.FluidOwnedCount == 0 || slot < 0) return false;
        int w = slot >> 6;
        ulong[] mask = s.FluidOwnedMask;
        return (uint)w < (uint)mask.Length && (mask[w] & (1UL << (slot & 63))) != 0;
    }

    /// <summary>Publish the water slots the fluid path draws. True (and <see cref="WaterOwnClock"/> bumped) when
    /// the set changed.</summary>
    internal static bool SetFluidOwnedSlots(ReadOnlySpan<int> slots)
    {
        FluidWaterState s = _s;
        if (!PublishSlotMask(ref s.FluidOwnedMask, ref s.FluidOwnedCount, slots)) return false;
        s.WaterOwnClock++;
        return true;
    }

    private static void ClearFluidOwnedInternal(FluidWaterState s)
    {
        if (s.FluidOwnedCount == 0) return;
        Array.Clear(s.FluidOwnedMask);
        s.FluidOwnedCount = 0;
        s.WaterOwnClock++;
    }

    /// <summary>Release every fluid-owned water slot back to the stock water program.</summary>
    internal static void ClearFluidOwned() => ClearFluidOwnedInternal(_s);

    /// <summary>Resolve developer-authored <c>cx_fluid_*</c> MTR parameters into sanitized shader uniforms
    /// (<c>uFlFlow</c>, <c>uFlFlowTune</c>) and optional <c>texture12</c> flowmap resref via Verus-verified Rust.</summary>
    internal static void ResolveFlow(MtrDef? mtr, out Vector4 flow, out Vector4 tune, out string flowMapName)
    {
        if (mtr == null || !mtr.HasFluidParams)
        {
            flow = Vector4.Zero;
            tune = new Vector4(1f, 1f, 0f, 0f);
            flowMapName = "";
            return;
        }
        flowMapName = mtr.FluidFlowMap;
        CxFluidFlowParams packed = RustHost.FluidWaterPackFlowParams(
            mtr.HasFluidFlow ? mtr.FluidFlowX : 0f,
            mtr.HasFluidFlow ? mtr.FluidFlowY : 0f,
            mtr.HasFluidFlowSpeed ? mtr.FluidFlowSpeed : 0f,
            mtr.HasFluidFlowSpeed,
            mtr.FluidFlowSpace,
            mtr.FluidMode,
            mtr.HasFluidTurbulence ? mtr.FluidTurbulence : 1f,
            mtr.HasFluidTurbulence,
            mtr.HasFluidFoam ? mtr.FluidFoam : 1f,
            mtr.HasFluidFoam,
            flowMapName.Length > 0);
        flow = packed.Flow;
        tune = packed.Tune;
    }

    /// <summary>Find the nearest flowing river box at or within 16 m of <paramref name="focus"/> so the local
    /// ripple compute shader (<c>cx_flrip_cs</c>) advects wakes and rock-collar foam downstream. Hot: allocates nothing.</summary>
    internal static void UpdateRiverFocus(Vector3 focus)
    {
        FluidWaterState s = _s;
        int n = s.WaterBoxCount;
        if (n <= 0 || !float.IsFinite(focus.X + focus.Y))
        {
            s.FocusRiver = Vector4.Zero;
            return;
        }
        FluidWaterBox[] boxes = s.WaterBoxes;
        float bestDistSq = 16f * 16f;
        Vector4 best = Vector4.Zero;
        for (int i = 0; i < n; i++)
        {
            ref readonly FluidWaterBox b = ref boxes[i];
            float spdSq = b.FlowVx * b.FlowVx + b.FlowVy * b.FlowVy;
            if (spdSq < 1e-4f) continue;
            float cx = Math.Clamp(focus.X, b.MinX, b.MaxX);
            float cy = Math.Clamp(focus.Y, b.MinY, b.MaxY);
            float dx = focus.X - cx, dy = focus.Y - cy;
            float d2 = dx * dx + dy * dy;
            if (d2 < bestDistSq)
            {
                bestDistSq = d2;
                float encTurb = b.FlowMode == 2 ? -MathF.Max(MathF.Abs(b.FlowTurb), 0.01f) : MathF.Abs(b.FlowTurb);
                best = new Vector4(b.FlowVx, b.FlowVy, encTurb, b.FlowFoam);
                if (d2 <= 1e-4f) break;
            }
        }
        s.FocusRiver = best;
    }

    /// <summary>Consume and clear the pending FFT initial-spectrum (<c>h0</c>) re-synthesis flag.</summary>
    internal static bool TakeFftInitDirty()
    {
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        if (core == 0) return false;
        bool dirty = RustHost.FluidWaterTakeFftInitDirty(core);
        s.Last.FftInitDirty = 0;
        return dirty;
    }

    /// <summary>Force FFT initial-spectrum re-synthesis on the next frame (for example after GPU image recreation).</summary>
    internal static void MarkFftInitDirty()
    {
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        if (core != 0) RustHost.FluidWaterMarkFftInitDirty(core);
        s.Last.FftInitDirty = 1;
    }

    /// <summary>Record whether the GPU FFT ocean cascade maps are populated and safe to sample.</summary>
    internal static void SetFftReady(bool ready)
    {
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        if (core != 0) RustHost.FluidWaterSetFftReady(core, ready);
        s.Last.FftReady = (byte)(ready ? 1 : 0);
    }

    /// <summary>Update the reference water surface elevation in meters (packed into <c>uFlOcean.w</c>).</summary>
    internal static void SetReferenceWaterZ(float waterZ)
    {
        if (!float.IsFinite(waterZ)) return;
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        if (MathF.Abs(waterZ - s.RefWaterZ) > 0.25f)
            MarkObstacleDirty();
        s.RefWaterZ = waterZ;
        if (core != 0) RustHost.FluidWaterSetWaterZ(core, waterZ);
    }

    /// <summary>Record the union XY bounds of all authored water meshes in the current area (called once per area
    /// from <c>VkFluidSubdivSync</c>) so the 128 m obstacle/depth map can lock onto the whole area when it fits.</summary>
    internal static void SetWaterUnionBounds(float minX, float maxX, float minY, float maxY)
    {
        FluidWaterState s = _s;
        if (!float.IsFinite(minX + maxX + minY + maxY) || maxX <= minX || maxY <= minY)
        {
            s.HasWaterUnion = false;
            return;
        }
        bool changed = !s.HasWaterUnion
                    || MathF.Abs(minX - s.WaterUnionMinX) > 1f
                    || MathF.Abs(maxX - s.WaterUnionMaxX) > 1f
                    || MathF.Abs(minY - s.WaterUnionMinY) > 1f
                    || MathF.Abs(maxY - s.WaterUnionMaxY) > 1f;
        s.WaterUnionMinX = minX;
        s.WaterUnionMaxX = maxX;
        s.WaterUnionMinY = minY;
        s.WaterUnionMaxY = maxY;
        s.HasWaterUnion = true;
        if (changed) s.ObsBoundsDirty = true;
    }

    /// <summary>Update the decoupled 128 m × 128 m obstacle/depth capture bounds. When the entire area's water
    /// fits within 112 m × 112 m, locks once onto the area's water center (zero re-captures while walking, and
    /// fountains/ponds never default to sea waviness at any distance). Larger seas smoothly track a camera-weighted
    /// anchor with an 18 m deadzone so zoomed-out cameras keep nearby water covered too.</summary>
    internal static void UpdateObstacleBounds(Vector3 playerPos, Vector3 eyePos)
    {
        FluidWaterState s = _s;
        const float span = ObsWorldSpanM;
        const float half = span * 0.5f;

        if (s.HasWaterUnion)
        {
            float extX = s.WaterUnionMaxX - s.WaterUnionMinX;
            float extY = s.WaterUnionMaxY - s.WaterUnionMinY;
            if (extX <= ObsAreaLockMaxExtentM && extY <= ObsAreaLockMaxExtentM)
            {
                float wantOx = MathF.Floor((s.WaterUnionMinX + s.WaterUnionMaxX) * 0.5f - half);
                float wantOy = MathF.Floor((s.WaterUnionMinY + s.WaterUnionMaxY) * 0.5f - half);
                if (!s.ObsHasBounds || !s.ObsAreaLocked
                    || MathF.Abs(wantOx - s.ObsOriginX) > 0.5f
                    || MathF.Abs(wantOy - s.ObsOriginY) > 0.5f)
                {
                    s.ObsOriginX = wantOx;
                    s.ObsOriginY = wantOy;
                    s.ObsSpanM = span;
                    s.ObsHasBounds = true;
                    s.ObsAreaLocked = true;
                    s.ObsBoundsDirty = true;
                }
                return;
            }
        }

        Vector2 p = float.IsFinite(playerPos.X + playerPos.Y)
            ? new Vector2(playerPos.X, playerPos.Y)
            : new Vector2(s.Last.OriginWx + s.Last.WorldSpanM * 0.5f, s.Last.OriginWy + s.Last.WorldSpanM * 0.5f);
        Vector2 anchor = p;
        if (float.IsFinite(eyePos.X + eyePos.Y))
        {
            Vector2 d = new Vector2(eyePos.X, eyePos.Y) - p;
            float len = d.Length();
            if (len > ObsCamShiftMaxM) d *= ObsCamShiftMaxM / len;
            anchor = p + d * 0.5f;
        }

        if (!s.ObsHasBounds || s.ObsAreaLocked)
        {
            s.ObsOriginX = MathF.Floor(anchor.X - half);
            s.ObsOriginY = MathF.Floor(anchor.Y - half);
            s.ObsSpanM = span;
            s.ObsHasBounds = true;
            s.ObsAreaLocked = false;
            s.ObsBoundsDirty = true;
            return;
        }

        float cx = s.ObsOriginX + s.ObsSpanM * 0.5f;
        float cy = s.ObsOriginY + s.ObsSpanM * 0.5f;
        float dx = anchor.X - cx, dy = anchor.Y - cy;
        if (dx * dx + dy * dy >= ObsRecenterDriftM * ObsRecenterDriftM)
        {
            s.ObsOriginX = MathF.Floor(anchor.X - half);
            s.ObsOriginY = MathF.Floor(anchor.Y - half);
            s.ObsSpanM = span;
            s.ObsBoundsDirty = true;
        }
    }

    /// <summary>Consume and clear a pending top-down solid obstacle capture request, returning obstacle map bounds and vertical capture range.</summary>
    internal static bool TakeObstacleCapture(out float originX, out float originY, out float span, out float zBot, out float zTop)
    {
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        bool coreDirty = core != 0 && RustHost.FluidWaterTakeObsDirty(core);
        s.Last.ObsDirty = 0;

        bool dirty;
        if (s.ObsHasBounds)
        {
            // Decoupled 128 m obstacle map only re-captures when its own bounds move or an explicit force-dirty
            // (area change, RefWaterZ shift, MarkObstacleDirty) fires — never on every 2 m ripple clipmap shift.
            dirty = s.ObsBoundsDirty || s.ObsForceDirty;
            s.ObsBoundsDirty = false;
            s.ObsForceDirty = false;
            if (!dirty)
            {
                originX = originY = span = zBot = zTop = 0f;
                return false;
            }
            originX = s.ObsOriginX;
            originY = s.ObsOriginY;
            span = s.ObsSpanM;
            zBot = s.RefWaterZ - ObsZBelowM;
            zTop = s.RefWaterZ + ObsZAboveM;
            return true;
        }

        dirty = coreDirty || s.ObsForceDirty || s.ObsBoundsDirty;
        s.ObsForceDirty = false;
        s.ObsBoundsDirty = false;
        if (!dirty)
        {
            originX = originY = span = zBot = zTop = 0f;
            return false;
        }
        originX = s.Last.OriginWx;
        originY = s.Last.OriginWy;
        span = s.Last.WorldSpanM;
        zBot = s.RefWaterZ - ObsZBelowM;
        zTop = s.RefWaterZ + ObsZAboveM;
        return true;
    }

    /// <summary>Force a top-down solid obstacle capture refresh on the next frame.</summary>
    internal static void MarkObstacleDirty()
    {
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        if (core != 0) RustHost.FluidWaterMarkObsDirty(core);
        s.Last.ObsDirty = 1;
        s.ObsForceDirty = true;
    }

    /// <summary>Record whether the GPU top-down solid obstacle map is populated and safe to sample.</summary>
    internal static void SetObstacleReady(bool ready)
    {
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        if (core != 0) RustHost.FluidWaterSetObsReady(core, ready);
        s.Last.ObsReady = (byte)(ready ? 1 : 0);
    }

    /// <summary>Record whether the live 128x128 2D incompressible Navier-Stokes velocity field is ready.</summary>
    internal static void SetNsReady(bool ready)
    {
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        if (core != 0) RustHost.FluidWaterSetNsReady(core, ready);
        s.Last.NsReady = (byte)(ready ? 1 : 0);
    }

    /// <summary>Advance per-frame simulation scheduling, clipmap snapping, FFT wind tracking, and wake mover packing via Rust. Hot: allocates nothing.</summary>
    internal static void Frame(DbId scene, int frameSeq, Vector3 focus, Vector2 wind, float rainRate, float dt)
    {
        FluidWaterState s = _s;
        if (!Active)
        {
            s.Last.Substeps = 0;
            s.LastFrameDt = 0f;
            if (s.WetCount > 0) ClearWetness(s);
            if (s.BuoyCount > 0) ClearBuoyancy(s);
            if (s.WaterfallCount > 0 || s.CapturedWaterfallCount > 0) ClearWaterfallsInternal(s);
            ClearCameraUnderwater(s);
            return;
        }

        nint core = s.EnsureCore();
        if (core == 0) return;

        if (!float.IsFinite(focus.X + focus.Y + focus.Z))
            focus = s.HasPrevFocus ? s.PrevFocus : Vector3.Zero;

        bool sceneChanged = scene.Value != s.LastScene;
        if (sceneChanged)
        {
            bool hadPrevScene = s.LastScene != 0;
            s.LastScene = scene.Value;
            s.HasPrevFocus = false;
            s.RefWaterZ = 0f;
            ClearWetness(s);
            ClearBuoyancy(s);
            ClearCameraUnderwater(s);
            s.HasWaterUnion = false;
            s.ObsHasBounds = false;
            s.ObsAreaLocked = false;
            s.ObsForceDirty = true;
            s.FocusRiver = Vector4.Zero;
            ClearWaterfallsInternal(s);
            if (hadPrevScene) s.WaterBoxCount = 0;
        }

        if (float.IsFinite(wind.X + wind.Y))
        {
            float wLen = MathF.Sqrt(wind.X * wind.X + wind.Y * wind.Y);
            if (wLen > 1e-4f)
            {
                s.LastWindX = wind.X / wLen;
                s.LastWindY = wind.Y / wLen;
                s.LastWindSpeed = Math.Clamp(wLen, 0f, 4f);
            }
            else
            {
                s.LastWindSpeed = 0f;
            }
        }

        if (!RustHost.FluidWaterFrame(
                core, scene.Value, frameSeq, QualityTier,
                focus.X, focus.Y, focus.Z, wind.X, wind.Y, rainRate, dt,
                out CxFluidFrameSummary summary))
            return;

        s.Last = summary;
        float wetDt = float.IsFinite(dt) ? Math.Clamp(dt, 0f, 1f) : 0f;
        s.LastFrameDt = wetDt;
        StepWetness(s, scene, frameSeq, wetDt);
        StepBuoyancy(s, scene, frameSeq, wetDt);
        GatherMovers(s, core, focus, float.IsFinite(dt) ? Math.Clamp(dt, 0f, 0.1f) : 0f, summary.NeedsReset != 0);
    }

    private static void GatherMovers(FluidWaterState s, nint core, Vector3 focus, float dt, bool reset)
    {
        int count = 0;
        bool hasPlayer = false;
        if (!reset && s.HasPrevFocus && dt > 1e-4f)
        {
            Vector3 delta = focus - s.PrevFocus;
            float xyDist = MathF.Sqrt(delta.X * delta.X + delta.Y * delta.Y);
            float speed = xyDist / dt;
            if (speed > MinPlayerSpeed && xyDist <= MaxPlayerStep)
            {
                float capped = MathF.Min(speed, MaxMoverSpeed);
                Vector3 vel = delta * (capped / MathF.Max(xyDist, 1e-4f));
                float strength = Math.Clamp(capped * 0.22f, 0.15f, 1.15f);
                s.MoverPos[count] = new Vector4(focus, PlayerWakeRadius);
                s.MoverVel[count] = new Vector4(vel, strength);
                count++;
                hasPlayer = true;
            }
        }
        s.PrevFocus = focus;
        s.HasPrevFocus = true;

        int wakes = WorldImpulses.PackWakes(s.WakeStart, s.WakeEnd, s.WakeTint);
        for (int i = 0; i < wakes && count < MaxMovers; i++)
        {
            Vector4 ws = s.WakeStart[i];
            Vector4 we = s.WakeEnd[i];
            if (hasPlayer)
            {
                float pdx = we.X - focus.X;
                float pdy = we.Y - focus.Y;
                if (pdx * pdx + pdy * pdy <= PlayerDedupDistSq) continue;
            }
            Vector3 seg = new(we.X - ws.X, we.Y - ws.Y, we.Z - ws.Z);
            float segLen = seg.Length();
            Vector3 vel = Vector3.Zero;
            if (segLen > 1e-4f)
            {
                float speed = Math.Clamp(segLen * WakeVelScale, 0.5f, MaxMoverSpeed);
                vel = seg * (speed / segLen);
            }
            s.MoverPos[count] = new Vector4(we.X, we.Y, we.Z, MathF.Max(ws.W, 0.35f));
            s.MoverVel[count] = new Vector4(vel, Math.Clamp(we.W, 0.05f, 2f));
            count++;
        }

        count = AppendDripMovers(s, count);
        s.MoverCount = count;
        RustHost.FluidWaterSetMovers(core, s.MoverPos.AsSpan(0, count), s.MoverVel.AsSpan(0, count));
    }

    /// <summary>Pack <see cref="FluidBlock"/> for a frame that dispatches no ripple or wetness substep (none due,
    /// or only the drip or underwater pass runs): <c>uFlOrigin</c> stays where the GPU clipmaps sit, and the
    /// shift they owe waits for the next stepping frame.</summary>
    internal static void PackHeldBlock(out FluidBlock fb) => PackBlock(out fb, 0, consumeReset: false, held: true);

    /// <summary>Pack <see cref="FluidBlock"/> from Rust for <paramref name="substepIndex"/> of a stepping frame.</summary>
    internal static void PackBlock(out FluidBlock fb, int substepIndex, bool consumeReset)
        => PackBlock(out fb, substepIndex, consumeReset, held: false);

    private static void PackBlock(out FluidBlock fb, int substepIndex, bool consumeReset, bool held)
    {
        FluidWaterState s = _s;
        nint core = s.EnsureCore();
        float splash = Water.Splashes.V ? 1f : 0f;
        CxFluidBlockRaw raw = default;
        bool packed = core != 0 && (held
            ? RustHost.FluidWaterPackBlockHeld(core, SplashesActive, Water.Clarity.V, Water.Caustics.V, Water.Foam.V, splash, out raw)
            : RustHost.FluidWaterPackBlock(core, (uint)Math.Max(substepIndex, 0), consumeReset, SplashesActive,
                                           Water.Clarity.V, Water.Caustics.V, Water.Foam.V, splash, out raw));
        if (packed)
        {
            fb = Unsafe.BitCast<CxFluidBlockRaw, FluidBlock>(raw);
            if (s.ObsHasBounds && s.ObsSpanM > 1f)
                fb.ObsBounds = new Vector4(s.ObsOriginX, s.ObsOriginY, s.ObsSpanM, 1f / s.ObsSpanM);
            fb.River = s.FocusRiver;
            if (consumeReset)
            {
                s.Last.NeedsReset = 0;
                s.Last.ShiftX = 0;
                s.Last.ShiftY = 0;
            }
            return;
        }
        fb = default;
    }

    /// <summary>Concise diagnostic status string for the <c>/water</c> command.</summary>
    internal static string Describe()
    {
        FluidWaterState s = _s;
        if (!Active) return "fluid off";
        QualitySpec(out int g, out float span, out int maxSub, out int pCap);
        return $"fluid on ({Water.FluidQuality.V}: FFT {FftSize}x{FftSize} {(FftReady ? "ready" : "pending")}, "
             + $"NS {NsGridSize}x{NsGridSize} {(NsReady ? "ready" : "pending")}, "
             + $"ripples {g}x{g} over {span:F0}m, edge {MaxEdgeMeters:F2}m, substeps {s.Last.Substeps}/{maxSub}, "
             + $"splashes {(Water.Splashes.V ? $"on/{pCap}" : "off")}, movers {s.MoverCount}/{MaxMovers}, "
             + $"buoy {s.BuoyActiveCount}/{s.BuoyCount}, waterfalls {s.WaterfallCount}/{MaxWaterfalls})";
    }
}
