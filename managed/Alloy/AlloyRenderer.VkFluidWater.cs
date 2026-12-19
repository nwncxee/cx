using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// Vulkan resources and execution for the Option 1 industry-standard water architecture:
/// pure Vulkan 1.3 compute dual-cascade 256x256 FFT ocean (<c>cx_flfft_init_cs</c>, <c>cx_flfft_spec_cs</c>,
/// <c>cx_flfft_h_cs</c>, <c>cx_flfft_v_cs</c>, <c>cx_flfft_pack_cs</c>), solid-only top-down obstacle heightmap
/// (<c>cx_flobs_cs</c>), layered local interactive ripple/wake simulation (<c>cx_flrip_cs</c>), subdivided real scene
/// water meshes drawn through <see cref="VkPrograms.Id.WaterFluid"/>, and GPU ballistic splash particles
/// (<c>cx_flpart_cs</c>, <c>cx_flpart_vs</c>/<c>cx_flpart_fs</c>).
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>Persistent subdivision cache key: mesh arena range + tenant signature (guards against range
    /// recycling/eviction), quantized horizontal world scale (mm), and uniform target edge length (mm).</summary>
    private readonly record struct SubdivCacheKey(int Range, ulong RangeSig, uint ScaleMm, uint EdgeMm);

    /// <summary>One subdivided water tile run sharing texture, blend mode, cull, and MTR flow state.</summary>
    private struct SubdivRun
    {
        public int Slot, Tex, AlphaTex, BlendKey, FirstVert, VertCount, FlowMapTex;
        public int BoxFirst, BoxCount;
        public CullMode Cull;
        public Vector4 Flow, FlowTune;
        /// <summary><c>uFlMatter</c>: the material's viscosity, thickness and clarity multiplier.</summary>
        public Vector4 Matter;
        public string FlowMapName;
        public bool IsWaterfall;
        /// <summary>No triangle of the slot's mesh lies horizontal in world space: the fluid surface owns it only as
        /// a matched waterfall, else stock water draws it (see <see cref="VkFluidReleaseUprightRuns"/>).</summary>
        public bool Upright;
        /// <summary>Explicitly opted out via <c>cx_water.2da</c> <c>Mode = -1</c> (<c>optout</c>): falls back to stock water.</summary>
        public bool OptOut;
    }

    /// <summary>Per-area fluid water state stored in <see cref="AreaSlot{T}"/>: every field defaults to a safe,
    /// dry-area value, so advancing <see cref="AreaClock"/> resets all of them automatically without manual field lists.</summary>
    [AreaState]
    private struct VkFluidArea
    {
        public bool FftInitialized;
        public bool ObsCaptured, FlowSolved, NsReady;
        public Vector2 FlowSolvedBias;
        public Vector4 CapturedObsBounds;
        public int ObsCandGen, ObsCandBoxGen, ObsCandWfClock;
        public int ObsCandOpaqueEnd, ObsCandCutoutEnd, ObsCandWaterEnd;
        public bool ObsCandBuilt;
        public ulong WallCacheSig;
        public int LocalSegUsed, WorldSegUsed;
        public ulong SubdivSig;
        public int SubdivRunCount, WaterfallRunCount, SubdivVertCount, OwnedSlotCount;
        public float SubdivMaxEdge;
        public bool SubdivReady;
        public int CurrentUboOffset, UboBlockBytes, UboFrame;
        public int WaterBoxCount, DripTailFrames, WaterTableVer;
        public bool GroundWetReady, PartsCleared;
    }

    /// <summary>Level-1 local-mesh waterline slice cache key: identical upright meshes at the same local slice height
    /// and Z scale share one 3D triangle slice and only transform surviving 2D segments into world space.</summary>
    private readonly struct LocalSliceKey(int range, ulong rangeSig, int localZSliceMm, int m10Mm) : IEquatable<LocalSliceKey>
    {
        public readonly int Range = range;
        public readonly ulong RangeSig = rangeSig;
        public readonly int LocalZSliceMm = localZSliceMm;
        public readonly int M10Mm = m10Mm;
        public bool Equals(LocalSliceKey other)
            => Range == other.Range && RangeSig == other.RangeSig
            && LocalZSliceMm == other.LocalZSliceMm && M10Mm == other.M10Mm;
        public override bool Equals(object? obj) => obj is LocalSliceKey other && Equals(other);
        public override int GetHashCode() => HashCode.Combine(Range, RangeSig, LocalZSliceMm, M10Mm);
    }

    /// <summary>Slice range inside <c>LocalSegPool</c> or <c>WorldSegPool</c>.</summary>
    private readonly struct SegSlice(int start, int count)
    {
        public readonly int Start = start;
        public readonly int Count = count;
    }

    /// <summary>Compact area-wide static obstacle candidate built once per <see cref="StaticDbSetGen"/> so obstacle
    /// clipmap recenters scan a flat array instead of chasing <see cref="SceneDb"/>/<see cref="DrawRecipe"/> across 14k+ parts.</summary>
    private struct ObsStaticCand
    {
        public int Slot, Part, Recipe, Obj, Range;
        public float Cx, Cy, Cz, Rad;
        public byte Fmt, SliceEligible, Rigid;
    }

    /// <summary>GPU state for the FFT ocean, interactive ripple sim, subdivided water VBO, and ballistic splash passes on one device.</summary>
    [DeviceState]
    private sealed class VkFluidWaterState
    {
        public VkBackend? Dev;
        public readonly AreaSlot<VkFluidArea> Area = new();
        public VkProg? WaterProg;
        public int ViewLoc = -1, ProjLoc = -1, NearFar = -1, EnvOk = -1, Splash = -1, CubeCount = -1;
        public int FlowLoc = -1, FlowTuneLoc = -1, MatterLoc = -1;
        public readonly Dictionary<string, TexId> FlowMapCache = new(StringComparer.OrdinalIgnoreCase);

        public VkDefStage? FftInitCs, FftSpecCs, FftHCs, FftVCs, FftPackCs, ObsCs, ObsDiffCs, ObsApplyCs, FlowIterCs, FlowGradCs, NsAdvCs, NsDivCs, NsSorCs, NsPrjCs, RipCs, WetCs, PartCs, BobCs;
        public VkProg? PartProg;
        public int PartVpLoc = -1, PartViewLoc = -1, PartCamRightLoc = -1, PartCamUpLoc = -1;
        public int PartNearFarLoc = -1, PartCubesLoc = -1;
        public FeatLoc PartFeat;

        public VkProg? UnderProg;
        public int UnderInvVpLoc = -1, UnderEyeLoc = -1, UnderNearFarLoc = -1, UnderParamsLoc = -1;
        public int UnderCamRightLoc = -1, UnderCamUpLoc = -1;
        public bool UnderFailed;
        public bool UnderWarmAttempted;

        public ImageId H0, SpecA, SpecB, OceanC0, OceanC0N, OceanC1;
        public ImageId SimA, SimB;
        public ImageId GroundWetA, GroundWetB;
        public int SimSize, SimPing, SimMoves, WetSize, WetPing, WetMoves, FftMoves;

        public ImageId SolidDep, WaterDep, WallSlice, Obstacle;
        public ImageId FlowPotA, FlowPotB, FlowField;
        public ImageId NsVelA, NsVelB, NsDiv, NsPresA, NsPresB;
        public int ObsSize, ObsMoves, FlowMoves, NsPing, NsPresPing, NsMoves, NsDivMoves;
        public bool ObsFailed, ObsSolidFailed, ObsDiffFailed, FlowFailed, NsFailed;
        public readonly PipelineId[] ObsPipes = new PipelineId[MeshArena.Formats];
        public readonly PipelineId[] ObsSolidPipes = new PipelineId[MeshArena.Formats];
        public VkProg? ObsDepthProg, ObsSolidProg;
        public BufferId ObsSlots;
        public long ObsSlotCap;
        public int[] ObsSlotList = [], ObsCount = [], ObsFirst = [], ObsBase = [];
        public byte[] ObsFmt = [], ObsCutout = [], ObsSliceEligible = [], ObsStaticRigid = [];
        public int[] ObsOrderSlot = [], ObsOrderCount = [], ObsOrderFirst = [], ObsOrderBase = [];
        public ObsStaticCand[] ObsStaticCands = [];
        public byte[] WallSliceBytes = [];
        public CxFluidWaterSliceBand[] AreaWaterBands = [];
        public CxFluidWaterWallSegment[] LocalSegPool = [];
        public CxFluidWaterWallSegment[] WorldSegPool = [];
        public CxFluidWaterWallSegment[] SegExtractScratch = [];
        public readonly Dictionary<LocalSliceKey, SegSlice> LocalSegMap = new();
        public readonly Dictionary<int, SegSlice> WorldPartMap = new();
        public SegSlice[] WarmSliceScratch = [];
        public SliceWork[] DynSliceScratch = [];
        public CommandList? ObsSide, WaterSide, WaterfallSide;

        public VertexLayoutId SubdivLayout;
        public readonly Dictionary<int, PipelineId> SubdivPipes = new();
        public PipelineId WaterfallPipe;
        public BufferId SubdivVbo;
        public long SubdivVboCap;
        public SubdivRun[] SubdivRuns = [];
        public CxFluidWaterVert[] SubdivVerts = [];
        public int[] SubdivSlotScratch = [];
        public int[] OwnedSlotScratch = [];
        public int[] BoxClaimScratch = [];
        public CxFluidWaterBoxInput[] WfBoxScratch = [];
        public CxFluidWaterfallCandInput[] WfCandScratch = [];
        public CxFluidWaterfallCandMatch[] WfMatchScratch = [];
        public readonly CxFluidWaterfallLine[] WfLineScratch = new CxFluidWaterfallLine[FluidWater.MaxWaterfalls];
        public int[] WfCapturedSlotsScratch = [];
        public readonly Dictionary<int, int> WfMatchBySlot = new();
        public readonly Dictionary<SubdivCacheKey, uint> SubdivCountCache = new();
        public readonly Dictionary<SubdivCacheKey, CxFluidWaterVert[]> SubdivMeshCache = new();
        public int SubdivMeshCacheVerts;
        public uint SubdivMeshCacheEdgeMm;
        public ulong SubdivCacheEpoch;
        public float[] MirrorVertScratch = [];
        public ushort[] MirrorIdxScratch = [];
        public SliceWork[] SliceWorkScratch = [];

        public BufferId Ubo, PartsBuf, CmdBuf;
        public long UboCap;
        public byte[] UboStage = [];
        public int UboStride;

        public BufferId BobInBuf, BobDevBuf, BobReadBuf;
        public readonly bool[] BobPending = new bool[FluidBobReadSlots];
        public readonly int[] BobSlotCount = new int[FluidBobReadSlots];
        public readonly DbId[] BobSlotIds = new DbId[FluidBobReadSlots * FluidWater.MaxBuoyancyObjects];
        public readonly Vector4[] BobReqScratch = new Vector4[FluidWater.MaxBuoyancyObjects];
        public readonly Vector4[] BobReadScratch = new Vector4[FluidWater.MaxBuoyancyObjects];
        public int BobCursor, BobEpoch;
        public long BobBindOff;
        public bool BobFailed;

        public SamplerId LinearClamp, LinearRepeat;
        public FluidWaterBox[] WaterBoxScratch = [];
        /// <summary>The fluid water's or the waterfalls' draws this frame (<see cref="FluidDraw"/>).</summary>
        public FluidDraw[] Draws = [];
        public bool FftFailed, SimFailed, WetFailed, PartFailed, WaterFailed, Logged;
    }

    private const int FluidFftN = FluidWater.FftSize;
    private const int FluidFftAtlasH = FluidFftN * FluidWater.FftTiles;
    private const int FluidFftGroup = 16;
    private const int FluidObsSize = 512;
    private const int FluidObsGroup = 16;
    private const int FluidObsArenaBytes = 1 << 14;
    private const int FluidSimGroup = 16;
    private const int FluidPartGroup = 64;
    /// <summary>Bytes per GPU splash particle record (three <c>vec4</c>s in <c>CxFluidParts</c>).</summary>
    private const int FluidPartRecordBytes = 48;
    /// <summary>Header bytes of <c>CxFluidCmd</c>: 16-byte indirect draw command plus spawn cursor and padding.</summary>
    private const int FluidCmdHeaderBytes = 32;
    private const int FluidUboAlignFloor = 256;
    /// <summary>Bytes per subdivided water vertex (<see cref="CxFluidWaterVert"/>: pos3, uv2, nrm3, slot1).</summary>
    private const int FluidSubdivVertBytes = 36;
    /// <summary>Hard cap on cached subdivided water vertices (1M verts = 37.7 MB) so large coastal+river maps
    /// stay finely subdivided uniformly across every tile without ever starving trailing tiles.</summary>
    private const int FluidSubdivMaxVerts = 1_048_576;
    /// <summary>Hard cap on cached dry-run subdivision count entries across area rebuilds.</summary>
    private const int FluidSubdivCountCacheCap = 4096;
    /// <summary>Per-frame CPU budget (ms) for extracting cold static waterline wall segments while an existing obstacle map is live.</summary>
    private const double FluidWallColdBudgetMs = 1.5;
    private const int FluidBobReadSlots = 4;
    private const int FluidBobGroup = 64;
    private const int FluidBobSlotBytes = FluidWater.MaxBuoyancyObjects * 16;
    private static readonly Action<int, bool> VkFluidBobLanded = OnVkFluidBobLanded;

    private static VkFluidWaterState _vkFluid = new();

    /// <summary>Drop compiled fluid water compute and graphics stages on <paramref name="vk"/> while keeping sim textures.</summary>
    private static void VkFluidWaterDropPrograms(VkBackend vk, bool contentEdge = false)
    {
        VkFluidWaterState s = _vkFluid;
        if (s.Dev != vk) return;
        if (contentEdge && s.WaterProg != null && _log != null)
        {
            VkProgramText t = VkPrograms.Text(VkPrograms.Id.WaterFluid, _log, embeddedOnly: false);
            if (t.Error == null
                && string.Equals(s.WaterProg.SrcVs, t.Vs, StringComparison.Ordinal)
                && string.Equals(s.WaterProg.SrcFs, t.Fs, StringComparison.Ordinal))
                return;
        }
        VkProgFree(vk, s.WaterProg); s.WaterProg = null;
        foreach (PipelineId pipe in s.SubdivPipes.Values) vk.Destroy(pipe);
        s.SubdivPipes.Clear();
        vk.Destroy(s.WaterfallPipe); s.WaterfallPipe = default;
        if (contentEdge) return;
        VkDefStageFree(vk, ref s.FftInitCs);
        VkDefStageFree(vk, ref s.FftSpecCs);
        VkDefStageFree(vk, ref s.FftHCs);
        VkDefStageFree(vk, ref s.FftVCs);
        VkDefStageFree(vk, ref s.FftPackCs);
        VkDefStageFree(vk, ref s.ObsCs);
        VkDefStageFree(vk, ref s.ObsDiffCs);
        VkDefStageFree(vk, ref s.ObsApplyCs);
        VkDefStageFree(vk, ref s.FlowIterCs);
        VkDefStageFree(vk, ref s.FlowGradCs);
        VkDefStageFree(vk, ref s.NsAdvCs);
        VkDefStageFree(vk, ref s.NsDivCs);
        VkDefStageFree(vk, ref s.NsSorCs);
        VkDefStageFree(vk, ref s.NsPrjCs);
        VkDefStageFree(vk, ref s.RipCs);
        VkDefStageFree(vk, ref s.WetCs);
        VkDefStageFree(vk, ref s.PartCs);
        VkDefStageFree(vk, ref s.BobCs);
        for (int f = 0; f < s.ObsPipes.Length; f++)
        {
            vk.Destroy(s.ObsPipes[f]);
            s.ObsPipes[f] = default;
            vk.Destroy(s.ObsSolidPipes[f]);
            s.ObsSolidPipes[f] = default;
        }
        s.ObsDepthProg = null;
        VkProgFree(vk, s.ObsSolidProg); s.ObsSolidProg = null;
        VkProgFree(vk, s.PartProg); s.PartProg = null;
        VkProgFree(vk, s.UnderProg); s.UnderProg = null;
        s.Area.Current.FftInitialized = false;
        s.FftFailed = false;
        s.ObsFailed = false;
        s.ObsSolidFailed = false;
        s.ObsDiffFailed = false;
        s.FlowFailed = false;
        s.NsFailed = false;
        s.SimFailed = false;
        s.WetFailed = false;
        s.PartFailed = false;
        s.BobFailed = false;
        s.WaterFailed = false;
        s.UnderFailed = false;
        s.UnderWarmAttempted = false;
    }

    /// <summary>Release persistent fluid simulation textures and buffers when fluid water is turned off.</summary>
    private static void VkFluidWaterRelease(VkBackend vk)
    {
        VkFluidWaterState s = _vkFluid;
        if (s.Dev != vk) return;
        if (s.H0.IsNull && s.SpecA.IsNull && s.SpecB.IsNull
            && s.OceanC0.IsNull && s.OceanC0N.IsNull && s.OceanC1.IsNull
            && s.SimA.IsNull && s.SimB.IsNull && s.GroundWetA.IsNull && s.GroundWetB.IsNull
            && s.SolidDep.IsNull && s.WaterDep.IsNull && s.WallSlice.IsNull && s.Obstacle.IsNull
            && s.FlowPotA.IsNull && s.FlowPotB.IsNull && s.FlowField.IsNull
            && s.NsVelA.IsNull && s.NsVelB.IsNull && s.NsDiv.IsNull && s.NsPresA.IsNull && s.NsPresB.IsNull
            && s.ObsSlots.IsNull && s.SubdivVbo.IsNull
            && s.Ubo.IsNull && s.PartsBuf.IsNull && s.CmdBuf.IsNull
            && s.BobInBuf.IsNull && s.BobDevBuf.IsNull && s.BobReadBuf.IsNull)
            return;
        vk.Destroy(s.H0); s.H0 = default;
        vk.Destroy(s.SpecA); s.SpecA = default;
        vk.Destroy(s.SpecB); s.SpecB = default;
        vk.Destroy(s.OceanC0); s.OceanC0 = default;
        vk.Destroy(s.OceanC0N); s.OceanC0N = default;
        vk.Destroy(s.OceanC1); s.OceanC1 = default;
        vk.Destroy(s.SimA); s.SimA = default;
        vk.Destroy(s.SimB); s.SimB = default;
        vk.Destroy(s.GroundWetA); s.GroundWetA = default;
        vk.Destroy(s.GroundWetB); s.GroundWetB = default;
        vk.Destroy(s.SolidDep); s.SolidDep = default;
        vk.Destroy(s.WaterDep); s.WaterDep = default;
        vk.Destroy(s.WallSlice); s.WallSlice = default;
        vk.Destroy(s.Obstacle); s.Obstacle = default;
        vk.Destroy(s.FlowPotA); s.FlowPotA = default;
        vk.Destroy(s.FlowPotB); s.FlowPotB = default;
        vk.Destroy(s.FlowField); s.FlowField = default;
        vk.Destroy(s.NsVelA); s.NsVelA = default;
        vk.Destroy(s.NsVelB); s.NsVelB = default;
        vk.Destroy(s.NsDiv); s.NsDiv = default;
        vk.Destroy(s.NsPresA); s.NsPresA = default;
        vk.Destroy(s.NsPresB); s.NsPresB = default;
        vk.Destroy(s.ObsSlots); s.ObsSlots = default; s.ObsSlotCap = 0;
        vk.Destroy(s.SubdivVbo); s.SubdivVbo = default; s.SubdivVboCap = 0;
        vk.Destroy(s.Ubo); s.Ubo = default; s.UboCap = 0;
        vk.Destroy(s.PartsBuf); s.PartsBuf = default;
        vk.Destroy(s.CmdBuf); s.CmdBuf = default;
        vk.Destroy(s.BobInBuf); s.BobInBuf = default;
        vk.Destroy(s.BobDevBuf); s.BobDevBuf = default;
        vk.Destroy(s.BobReadBuf); s.BobReadBuf = default;
        s.BobEpoch++;
        Array.Clear(s.BobPending);
        Array.Clear(s.BobSlotCount);
        s.SimSize = s.WetSize = 0;
        s.SimPing = 0;
        s.SimMoves = 0;
        s.WetPing = 0;
        s.WetMoves = 0;
        s.FftMoves = 0;
        s.ObsSize = 0;
        s.ObsMoves = 0;
        s.FlowMoves = 0;
        s.NsPing = 0;
        s.NsPresPing = 0;
        s.NsMoves = 0;
        s.NsDivMoves = 0;
        s.Area.Reset();
        VkFluidClearSubdivCaches(s);
        VkFluidClearWallCaches(s);
        s.WfMatchBySlot.Clear();
        s.Logged = false;
        foreach (TexId tid in s.FlowMapCache.Values)
            if (!tid.IsNull) TexRegistry.Release(tid);
        s.FlowMapCache.Clear();
        FluidWater.Reset();
    }

    /// <summary>Clear the two-level waterline wall-segment caches and reset their pool cursors.</summary>
    private static void VkFluidClearWallCaches(VkFluidWaterState s)
    {
        s.LocalSegMap.Clear();
        s.WorldPartMap.Clear();
        ref VkFluidArea a = ref s.Area.Current;
        a.WallCacheSig = 0;
        a.LocalSegUsed = 0;
        a.WorldSegUsed = 0;
    }

    /// <summary>Reset CPU and GPU fluid water state on area transitions.</summary>
    internal static void VkFluidWaterReset()
    {
        FluidWater.Reset();
        _vkFluid.Area.Reset();
        _vkFluid.BobEpoch++;
        VkFluidClearSubdivCaches(_vkFluid);
        VkFluidClearWallCaches(_vkFluid);
        _vkFluid.WfMatchBySlot.Clear();
    }

    /// <summary>Drop cached dry-run counts and subdivided local-space water meshes.</summary>
    private static void VkFluidClearSubdivCaches(VkFluidWaterState s)
    {
        s.SubdivCountCache.Clear();
        s.SubdivMeshCache.Clear();
        s.SubdivMeshCacheVerts = 0;
        s.SubdivMeshCacheEdgeMm = 0;
        s.SubdivCacheEpoch = 0;
    }

    /// <summary>Invalidate persistent subdivision caches whenever <see cref="AreaClock"/> has advanced to a new area.</summary>
    private static void VkFluidSyncSubdivCacheEpoch(VkFluidWaterState s)
    {
        ulong epoch = AreaClock.Epoch;
        if (s.SubdivCacheEpoch == epoch) return;
        VkFluidClearSubdivCaches(s);
        s.SubdivCacheEpoch = epoch;
    }

    /// <summary>True when the fluid water surface shader failed to build on the active device and fell back to stock water.</summary>
    internal static bool VkFluidWaterSurfaceFailed => _vkFluid.WaterFailed;

    /// <summary>Clear session-latched fluid water build failure flags when the player explicitly re-enables
    /// <see cref="Water.Fluid"/>, so a toggle cycle retries once instead of staying stuck failed for the session.</summary>
    internal static void VkFluidWaterOnToggle()
    {
        if (!Water.Fluid.V) return;
        VkFluidWaterState s = _vkFluid;
        s.WaterFailed = false;
        s.FftFailed = false;
        s.ObsFailed = false;
        s.ObsSolidFailed = false;
        s.ObsDiffFailed = false;
        s.FlowFailed = false;
        s.NsFailed = false;
        s.SimFailed = false;
        s.WetFailed = false;
        s.PartFailed = false;
        s.BobFailed = false;
        s.UnderFailed = false;
        s.UnderWarmAttempted = false;
    }

    // Opaque draws record image bindings before the water step resizes or releases its images.
    // Until the new pair exists, let those draws bind their zero stand-in for this frame.
    internal static bool VkFluidGridReadable(bool active, int allocated, int requested, bool hasA, bool hasB)
        => active && allocated == Math.Max(requested, 16) && hasA && hasB;

    /// <summary>The current readable interactive ripple/wake grid image, or null when inactive/uninitialized.</summary>
    private static ImageId VkFluidSampleSim()
    {
        VkFluidWaterState s = _vkFluid;
        if (s.LinearClamp.IsNull || !VkFluidGridReadable(FluidWater.Active, s.SimSize,
                FluidWater.GridSize, !s.SimA.IsNull, !s.SimB.IsNull)) return default;
        return s.SimPing == 0 ? s.SimA : s.SimB;
    }

    /// <summary>The repeating 256x256 FFT ocean cascade 0 displacement/fold map, or null when uninitialized.</summary>
    private static ImageId VkFluidSampleOceanC0()
    {
        VkFluidWaterState s = _vkFluid;
        return !FluidWater.Active || s.LinearRepeat.IsNull || !s.Area.Current.FftInitialized ? default : s.OceanC0;
    }

    /// <summary>The repeating 256x256 FFT ocean cascade 0 slope/Jacobian map, or null when uninitialized.</summary>
    private static ImageId VkFluidSampleOceanC0N()
    {
        VkFluidWaterState s = _vkFluid;
        return !FluidWater.Active || s.LinearRepeat.IsNull || !s.Area.Current.FftInitialized ? default : s.OceanC0N;
    }

    /// <summary>The repeating 256x256 FFT ocean cascade 1 detail displacement/slope/fold map, or null when uninitialized.</summary>
    private static ImageId VkFluidSampleOceanC1()
    {
        VkFluidWaterState s = _vkFluid;
        return !FluidWater.Active || s.LinearRepeat.IsNull || !s.Area.Current.FftInitialized ? default : s.OceanC1;
    }

    /// <summary>The solid-only top-down obstacle heightmap (<c>R=solidTopZ, G=wallNx, B=wallNy, A=wallEdge</c>), or null until captured.</summary>
    private static ImageId VkFluidSampleObstacle()
        => !FluidWater.Active || _vkFluid.LinearClamp.IsNull || !_vkFluid.Area.Current.ObsCaptured ? default : _vkFluid.Obstacle;

    /// <summary>The baked 128x128 2D Laplace channel-flow velocity field (<c>RG=unitFlow, B=speedBoost, A=wetMask</c>), or null until solved.</summary>
    private static ImageId VkFluidSampleFlowField()
        => !FluidWater.Active || _vkFluid.LinearClamp.IsNull || !_vkFluid.Area.Current.FlowSolved ? default : _vkFluid.FlowField;

    /// <summary>The live 128x128 2D incompressible Navier-Stokes + vorticity velocity clipmap (<c>RG=vel, B=omega, A=wet</c>), or null until ready.</summary>
    private static ImageId VkFluidSampleVel()
    {
        VkFluidWaterState s = _vkFluid;
        if (!FluidWater.Active || s.LinearClamp.IsNull || s.NsFailed || !s.Area.Current.NsReady
            || s.NsVelA.IsNull || s.NsVelB.IsNull) return default;
        return s.NsPing == 0 ? s.NsVelA : s.NsVelB;
    }

    /// <summary>The persistent wave-spillage ground-wetness clipmap (<c>RG16F: R=wet, G=wet*topZ</c>), or null when inactive.</summary>
    private static ImageId VkFluidSampleGroundWet()
    {
        VkFluidWaterState s = _vkFluid;
        if (s.LinearClamp.IsNull || s.WetFailed || !s.Area.Current.GroundWetReady
            || !VkFluidGridReadable(FluidWater.Active, s.WetSize, FluidWater.GridSize,
                !s.GroundWetA.IsNull, !s.GroundWetB.IsNull)) return default;
        return s.WetPing == 0 ? s.GroundWetA : s.GroundWetB;
    }

    /// <summary>Ensure the fluid water surface program (<see cref="VkPrograms.Id.WaterFluid"/>), samplers, and vertex layout exist.</summary>
    private static bool VkFluidWaterProgramEnsure(VkBackend vk, ExtenderLog log)
    {
        VkFluidWaterState s = _vkFluid;
        if (s.Dev != vk) _vkFluid = s = new VkFluidWaterState { Dev = vk };
        if (s.WaterFailed) return false;
        if (s.LinearClamp.IsNull)
            s.LinearClamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        if (s.LinearRepeat.IsNull)
            s.LinearRepeat = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Repeat));
        if (s.SubdivLayout.IsNull)
            s.SubdivLayout = vk.CreateVertexLayout(new VertexLayoutDesc(
            [
                new(0, 3, VertexType.Float, 0),
                new(1, 2, VertexType.Float, 12),
                new(2, 3, VertexType.Float, 20),
                new(3, 1, VertexType.Float, 32),
            ], FluidSubdivVertBytes, "vk fluid subdiv water"));
        if (s.WaterProg != null) return !s.LinearClamp.IsNull && !s.LinearRepeat.IsNull && !s.SubdivLayout.IsNull;
        s.WaterProg = VkBuild(vk, VkPrograms.Id.WaterFluid, log);
        if (s.WaterProg == null || s.LinearClamp.IsNull || s.LinearRepeat.IsNull || s.SubdivLayout.IsNull)
        {
            VkProgFree(vk, s.WaterProg); s.WaterProg = null;
            s.WaterFailed = true;
            log.Always("AlloyRenderer: the Vulkan fluid water surface stage did not build (logged above) -- "
                     + "falling back to stock water");
            Notice.Show(log, "Fluid water shader failed to build — falling back to stock water (see cx.log).");
            return false;
        }
        LooseBlock.Resolve(s.WaterProg.Names, () =>
        {
            s.ViewLoc = LooseBlock.Loc("uView");
            s.ProjLoc = LooseBlock.Loc("uProj");
            s.NearFar = LooseBlock.Loc("uNearFar");
            s.EnvOk = LooseBlock.Loc("uEnvOk");
            s.Splash = LooseBlock.Loc("uSplash");
            s.CubeCount = LooseBlock.Loc("uLocalCubes");
            s.FlowLoc = LooseBlock.Loc("uFlFlow");
            s.FlowTuneLoc = LooseBlock.Loc("uFlFlowTune");
            s.MatterLoc = LooseBlock.Loc("uFlMatter");
        });
        return true;
    }

    /// <summary>Populate loose uniforms for <see cref="VkPrograms.Id.WaterFluid"/> inside an open loose-block capture.</summary>
    private static void VkFluidWaterTerms(VkProg p, in Matrix4x4 vp, int* viewport, float near, float far)
    {
        VkFluidWaterState s = _vkFluid;
        VkWaterState w = _vkWater;
        LooseBlock.Set(p.Vp, vp);
        LooseBlock.Set(s.ViewLoc, w.View);
        LooseBlock.Set(s.ProjLoc, w.Proj);
        LooseBlock.Set(s.NearFar, [near, far]);
        LooseBlock.Set(p.Viz, _capturing ? 0 : _lightViz);
        LooseBlock.Set(p.Capture, _capturing ? (_planar ? 2 : 1) : 0);
        LooseBlock.Set(s.EnvOk, w.EnvLive ? 1 : 0);
        LooseBlock.Set(s.Splash, Weather.SplashRate(_capturing));
        LooseBlock.Set(s.FlowLoc, 0f, 0f, 0f, 0f);
        LooseBlock.Set(s.FlowTuneLoc, 1f, 1f, 0f, 0f);
        LooseBlock.Set(s.MatterLoc, 0f, 0f, 1f, 0f);
        UploadFeatureTerms(p.F, viewport);
        LooseBlock.Set(p.F.Now, VkFrameNow);
        BindPass(s.CubeCount, viewport, near, far);
    }

    /// <summary>Acquire and cache an optional MTR <c>texture12</c> flowmap resref, returning its resident texture id or 0 while loading.</summary>
    private static int VkFluidResolveFlowMapTex(VkFluidWaterState s, string resref)
    {
        if (resref.Length == 0) return 0;
        if (!s.FlowMapCache.TryGetValue(resref, out TexId id))
        {
            id = TexRegistry.Acquire(resref, TexKind.Plain);
            s.FlowMapCache[resref] = id;
        }
        return !id.IsNull && TexRegistry.TryDrawable(id, out uint texName, out _) ? (int)texName : 0;
    }

    /// <summary>Compute representative horizontal world flow velocity <c>(vx, vy)</c> for one water mesh box so the
    /// local ripple compute shader (<c>cx_flrip_cs</c>) advects wakes and obstacle foam in the authored river direction.</summary>
    private static Vector2 FluidComputeBoxWorldFlow(
        Vector4 flow, in Matrix4x4 m, float[] verts, int strideFloats, int vertCount, ushort[] indices, int idxCount)
    {
        float speed = flow.Z;
        if (speed < 0.01f) return Vector2.Zero;
        int space = (int)MathF.Round(flow.W);
        if (space == 0 || space == 2) // channel global bias or raw world XY
            return new Vector2(flow.X * speed, flow.Y * speed);
        if (space == 1) // mesh-local XY
        {
            Vector3 dW = Vector3.TransformNormal(new Vector3(flow.X, flow.Y, 0f), m);
            float len = MathF.Sqrt(dW.X * dW.X + dW.Y * dW.Y);
            return len > 1e-4f ? new Vector2(dW.X * (speed / len), dW.Y * (speed / len)) : Vector2.Zero;
        }
        // space == 3 (explicit UV ribbon space): accumulate dP/du and dP/dv over horizontal triangles.
        if (strideFloats < 8 || idxCount < 3) return Vector2.Zero;
        Vector2 sumDir = Vector2.Zero;
        for (int t = 0; t + 2 < idxCount; t += 3)
        {
            int i0 = indices[t], i1 = indices[t + 1], i2 = indices[t + 2];
            if ((uint)i0 >= (uint)vertCount || (uint)i1 >= (uint)vertCount || (uint)i2 >= (uint)vertCount) continue;
            int o0 = i0 * strideFloats, o1 = i1 * strideFloats, o2 = i2 * strideFloats;
            Vector3 p0 = Vector3.Transform(new Vector3(verts[o0], verts[o0 + 1], verts[o0 + 2]), m);
            Vector3 p1 = Vector3.Transform(new Vector3(verts[o1], verts[o1 + 1], verts[o1 + 2]), m);
            Vector3 p2 = Vector3.Transform(new Vector3(verts[o2], verts[o2 + 1], verts[o2 + 2]), m);
            Vector3 e1 = p1 - p0, e2 = p2 - p0;
            Vector3 n = Vector3.Cross(e1, e2);
            float nLen = n.Length();
            if (nLen <= 1e-5f || MathF.Abs(n.Z) <= 0.65f * nLen) continue;
            float du1 = verts[o1 + 6] - verts[o0 + 6], dv1 = verts[o1 + 7] - verts[o0 + 7];
            float du2 = verts[o2 + 6] - verts[o0 + 6], dv2 = verts[o2 + 7] - verts[o0 + 7];
            float det = du1 * dv2 - du2 * dv1;
            if (MathF.Abs(det) <= 1e-7f) continue;
            float invDet = 1f / det;
            Vector2 tW = new((dv2 * e1.X - dv1 * e2.X) * invDet, (dv2 * e1.Y - dv1 * e2.Y) * invDet);
            Vector2 bW = new((-du2 * e1.X + du1 * e2.X) * invDet, (-du2 * e1.Y + du1 * e2.Y) * invDet);
            float tLen = tW.Length(), bLen = bW.Length();
            if (tLen > 1e-5f) tW /= tLen;
            if (bLen > 1e-5f) bW /= bLen;
            Vector2 dir = tW * flow.X + bW * flow.Y;
            sumDir += dir * nLen;
        }
        float sLen = sumDir.Length();
        return sLen > 1e-4f ? sumDir * (speed / sLen) : Vector2.Zero;
    }

    /// <summary>FNV-1a mix helper for scene water mesh subdivision signature checks.</summary>
    private static ulong FluidSigMix(ulong h, ulong v) => (h ^ v) * 1099511628211UL;

    /// <summary>Horizontal world scale of <paramref name="part"/>, floored at 0.1 m.</summary>
    private static float FluidPartHorizScale(int part)
    {
        ref readonly Matrix4x4 pm = ref SceneDb.PartWorld[part];
        float psx = MathF.Sqrt(pm.M11 * pm.M11 + pm.M12 * pm.M12 + pm.M13 * pm.M13);
        float psy = MathF.Sqrt(pm.M21 * pm.M21 + pm.M22 * pm.M22 + pm.M23 * pm.M23);
        return MathF.Max(MathF.Max(psx, psy), 0.1f);
    }

    /// <summary>Quantized millimeter scale key (immune to 1-ULP rotation noise in dynamic matrices).</summary>
    private static uint FluidScaleKeyMm(float worldScale)
        => (uint)Math.Clamp((int)MathF.Round(worldScale * 1000f), 100, 1_000_000);

    /// <summary>Resolve a water slot's diffuse texture without requiring <c>StageDbPart</c> to have visited it first.</summary>
    private static int VkFluidResolveSlotTex(int slot, int part, int recipe, int fallbackTex)
    {
        int tex = _recTid[slot];
        if (tex > 0) return tex;
        TexId diffuse = DbTexOf(part, recipe, 0);
        if (!diffuse.IsNull && TexRegistry.TryDrawable(diffuse, out uint diffuseName, out _) && diffuseName != 0)
            return (int)diffuseName;
        return fallbackTex;
    }

    /// <summary>Draw-time live/visibility gate for a cached subdivided water run so tilefade, LOD swaps, visibility
    /// toggles, and lazy record staging never force a full-area <c>SubdivVbo</c> rebuild.</summary>
    private static bool VkFluidRunVisible(int slot, out int part, out int recipe)
    {
        part = -1;
        recipe = -1;
        if ((uint)slot >= (uint)_oTri.Length || _oTri[slot] == IntPtr.Zero || !DbSlot(slot)) return false;
        if (_gate[slot].EnrollGen == 0 || _gate[slot].RecEnroll != _gate[slot].EnrollGen) return false;
        part = _oDbPart[slot];
        if (!SceneDb.Parts.LiveAt(part) || !SceneDb.PartEnabled[part] || SceneDb.PartMerged[part] || SceneDb.PartFade[part] <= 0f)
            return false;
        DbId obj = SceneDb.PartObj[part];
        if (!SceneDb.Objects.Valid(obj)) return false;
        int o = obj.Index;
        if (!SceneDb.ObjVisible[o]) return false;
        DbId sc = SceneDb.ObjScene[o];
        if (!SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index]) return false;
        if (SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[o])) return false;
        recipe = _oDbRecipe[slot];
        return recipe >= 0;
    }

    /// <summary>Copy an already-subdivided mesh slice into <paramref name="dstVerts"/> and stamp <paramref name="slot"/>
    /// into every vertex's <see cref="CxFluidWaterVert.DrawSlot"/> so shared water tile meshes subdivide once in Rust.</summary>
    private static void VkFluidStampSubdivSlot(ReadOnlySpan<CxFluidWaterVert> src, CxFluidWaterVert[] dstVerts, int dstFirst, int slot)
    {
        src.CopyTo(dstVerts.AsSpan(dstFirst, src.Length));
        float slotF = slot;
        Span<CxFluidWaterVert> dst = dstVerts.AsSpan(dstFirst, src.Length);
        for (int i = 0; i < dst.Length; i++)
            dst[i].DrawSlot = slotF;
    }

    /// <summary>Copy an already-subdivided mesh slice inside <paramref name="verts"/> and stamp <paramref name="slot"/>
    /// into every vertex's <see cref="CxFluidWaterVert.DrawSlot"/>.</summary>
    private static void VkFluidStampSubdivSlot(CxFluidWaterVert[] verts, int srcFirst, int dstFirst, int count, int slot)
        => VkFluidStampSubdivSlot(verts.AsSpan(srcFirst, count), verts, dstFirst, slot);

    /// <summary>Ensure <c>s.MirrorVertScratch</c> and <c>s.MirrorIdxScratch</c> hold <paramref name="range"/>,
    /// skipping <see cref="MeshArena.CopyRangeMirror"/> when the same live tenant is already loaded.</summary>
    private static bool VkFluidEnsureRangeMirror(VkFluidWaterState s, int range, ulong rangeSig,
                                                 ref int lastRange, ref ulong lastSig,
                                                 ref int strideFloats, ref int vertCount, ref int idxCount)
    {
        if (range <= 0 || rangeSig == 0) return false;
        if (lastRange == range && lastSig == rangeSig) return true;
        if (!MeshArena.CopyRangeMirror(range, ref s.MirrorVertScratch, out strideFloats, out vertCount,
                                       ref s.MirrorIdxScratch, out idxCount))
        {
            lastRange = -1;
            lastSig = 0;
            return false;
        }
        lastRange = range;
        lastSig = rangeSig;
        return true;
    }

    /// <summary>Return the exact subdivided vertex count for <paramref name="range"/> at (<paramref name="scaleMm"/>,
    /// <paramref name="edgeMm"/>), serving unchanged water meshes from <c>s.SubdivCountCache</c> across rebuilds.</summary>
    private static uint VkFluidGetOrCountSubdiv(VkFluidWaterState s, int range, ulong rangeSig, uint scaleMm, uint edgeMm,
                                                ref int lastMirrorRange, ref ulong lastMirrorSig,
                                                ref int strideFloats, ref int vertCount, ref int idxCount,
                                                out bool cacheHit)
    {
        VkFluidSyncSubdivCacheEpoch(s);
        if (range <= 0 || rangeSig == 0) { cacheHit = false; return 0u; }
        var key = new SubdivCacheKey(range, rangeSig, scaleMm, edgeMm);
        if (s.SubdivCountCache.TryGetValue(key, out uint cached))
        {
            cacheHit = true;
            return cached;
        }
        cacheHit = false;
        uint meshVerts = VkFluidEnsureRangeMirror(s, range, rangeSig, ref lastMirrorRange, ref lastMirrorSig,
                                                  ref strideFloats, ref vertCount, ref idxCount)
            ? RustHost.FluidWaterSubdivCount(
                s.MirrorVertScratch.AsSpan(0, vertCount * strideFloats), strideFloats, vertCount,
                s.MirrorIdxScratch.AsSpan(0, idxCount), scaleMm * 0.001f, edgeMm * 0.001f)
            : 0u;
        if (s.SubdivCountCache.Count >= FluidSubdivCountCacheCap)
            s.SubdivCountCache.Clear();
        s.SubdivCountCache[key] = meshVerts;
        return meshVerts;
    }

    /// <summary>Drop cached local-space subdivided meshes if the converged uniform <paramref name="edgeMm"/> changed,
    /// keeping only the active uniform edge level resident in RAM.</summary>
    private static void VkFluidPrepareSubdivMeshCache(VkFluidWaterState s, uint edgeMm)
    {
        VkFluidSyncSubdivCacheEpoch(s);
        if (s.SubdivMeshCacheEdgeMm == edgeMm) return;
        s.SubdivMeshCache.Clear();
        s.SubdivMeshCacheVerts = 0;
        s.SubdivMeshCacheEdgeMm = edgeMm;
    }

    /// <summary>Emit subdivided vertices for <paramref name="slot"/> into <c>s.SubdivVerts</c> at
    /// <paramref name="firstVert"/>, stamping from <c>s.SubdivMeshCache</c> on hit and calling Rust only on miss.</summary>
    private static int VkFluidEmitOrStampSubdivSlot(VkFluidWaterState s, int range, ulong rangeSig, uint scaleMm,
                                                    uint edgeMm, int slot, int firstVert, int avail,
                                                    ref int lastMirrorRange, ref ulong lastMirrorSig,
                                                    ref int strideFloats, ref int vertCount, ref int idxCount,
                                                    out bool cacheHit)
    {
        VkFluidPrepareSubdivMeshCache(s, edgeMm);
        if (range <= 0 || rangeSig == 0 || avail <= 0) { cacheHit = false; return 0; }
        var key = new SubdivCacheKey(range, rangeSig, scaleMm, edgeMm);
        if (s.SubdivMeshCache.TryGetValue(key, out CxFluidWaterVert[]? cached) && cached.Length <= avail)
        {
            VkFluidStampSubdivSlot(cached, s.SubdivVerts, firstVert, slot);
            cacheHit = true;
            return cached.Length;
        }
        cacheHit = false;
        if (!VkFluidEnsureRangeMirror(s, range, rangeSig, ref lastMirrorRange, ref lastMirrorSig,
                                      ref strideFloats, ref vertCount, ref idxCount))
            return 0;
        int written = RustHost.FluidWaterSubdivide(
            s.MirrorVertScratch.AsSpan(0, vertCount * strideFloats), strideFloats, vertCount,
            s.MirrorIdxScratch.AsSpan(0, idxCount), scaleMm * 0.001f, edgeMm * 0.001f, (float)slot,
            s.SubdivVerts.AsSpan(firstVert, avail));
        if (written > 0 && written <= FluidSubdivMaxVerts && !s.SubdivMeshCache.ContainsKey(key))
        {
            if (s.SubdivMeshCacheVerts + written > FluidSubdivMaxVerts)
            {
                s.SubdivMeshCache.Clear();
                s.SubdivMeshCacheVerts = 0;
            }
            s.SubdivMeshCache[key] = s.SubdivVerts.AsSpan(firstVert, written).ToArray();
            s.SubdivMeshCacheVerts += written;
        }
        return written;
    }

    /// <summary>Collect all live world non-hosted water slots in canonical slot order and hash only the geometry inputs
    /// that affect <c>s.SubdivVbo</c> (quality tier, slot, mesh range/signature, quantized scale) -- never lazy
    /// textures, frustum <c>fallbackTex</c>, <c>PartFade</c>, visibility/LOD state, or <c>_order</c> permutations.</summary>
    private static ulong VkFluidComputeSubdivGeomSig(VkFluidWaterState s, out int slotCount)
    {
        int wFrom = _clsStart[(int)AlloyClass.Water], wTo = _clsEnd[(int)AlloyClass.Water];
        slotCount = 0;
        for (int k = wFrom; k < wTo; k++)
        {
            int slot = _order[k];
            if (_oTri[slot] == IntPtr.Zero || !DbSlot(slot)) continue;
            int recipe = _oDbRecipe[slot];
            if (VkWaterIsHostedContent(DrawRecipe.Feat(recipe))) continue;
            if (_gate[slot].EnrollGen == 0) continue;
            int part = _oDbPart[slot];
            if (!SceneDb.Parts.LiveAt(part) || SceneDb.PartMerged[part]) continue;
            DbId obj = SceneDb.PartObj[part];
            if (!SceneDb.Objects.Valid(obj)) continue;
            DbId sc = SceneDb.ObjScene[obj.Index];
            if (!SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index]) continue;
            if (DrawRecipe.Range(recipe) <= 0) continue;

            if (slotCount >= s.SubdivSlotScratch.Length)
                Array.Resize(ref s.SubdivSlotScratch, Math.Max(64, s.SubdivSlotScratch.Length * 2));
            s.SubdivSlotScratch[slotCount++] = slot;
        }
        if (slotCount > 1)
            Array.Sort(s.SubdivSlotScratch, 0, slotCount);

        ulong sig = FluidSigMix(14695981039346656037UL, (ulong)FluidWater.QualityTier);
        sig = FluidSigMix(sig, (uint)StaticDbSetGen);
        sig = FluidSigMix(sig, (uint)FluidWater.WaterTableVersion);
        for (int si = 0; si < slotCount; si++)
        {
            int slot = s.SubdivSlotScratch[si];
            int recipe = _oDbRecipe[slot];
            int part = _oDbPart[slot];
            int range = DrawRecipe.Range(recipe);
            uint scaleMm = FluidScaleKeyMm(FluidPartHorizScale(part));
            sig = FluidSigMix(sig, (uint)slot);
            sig = FluidSigMix(sig, (uint)range);
            sig = FluidSigMix(sig, MeshArena.SigOf(range));
            sig = FluidSigMix(sig, scaleMm);
        }
        return sig;
    }

    /// <summary>Subdivide all enrolled non-hosted <see cref="AlloyClass.Water"/> meshes in the scene via Rust into
    /// a cached device vertex buffer ONCE per area/quality change (never on camera rotation, tilefade, or frustum shifts).</summary>
    private static void VkFluidSubdivSync(VkBackend vk, VkFluidWaterState s, int visFrom, int visTo, ExtenderLog log)
    {
        ulong sig = VkFluidComputeSubdivGeomSig(s, out int slotCount);
        ref VkFluidArea a = ref s.Area.Current;
        if (sig == a.SubdivSig && !s.SubdivVbo.IsNull && a.SubdivReady)
        {
            if (FluidWater.WaterBoxCount == 0 && a.WaterBoxCount > 0)
                FluidWater.SetWaterBoxes(s.WaterBoxScratch.AsSpan(0, a.WaterBoxCount));
            VkFluidRepublishOwnedSlots(s);
            return;
        }

        int fallbackTex = 0;
        for (int g = visFrom; g < visTo; g++)
        {
            if (_gCls[g] == (byte)AlloyClass.Water && !VkWaterIsHostedContent(_gFeat[g]) && _gTex[g] > 0)
            {
                fallbackTex = _gTex[g];
                break;
            }
        }
        bool blend = AlloyClasses.Blends((byte)AlloyClass.Water);

        int totalVerts = 0;
        int runCount = 0;
        int boxCount = 0;
        float nearestWaterZ = 0f;
        float nearestWaterDistSq = float.MaxValue;
        Vector3 focus = PlayerPos;
        bool hasFocus = float.IsFinite(focus.X + focus.Y + focus.Z);
        double waterZSum = 0.0;
        int waterZCount = 0;

        // Solve for the finest UNIFORM maxEdge across all water tiles via exact Rust dry-run counts
        // (cached persistently per (range, rangeSig, scaleMm, edgeMm) across SubdivSig rebuilds so
        // streaming a new water tile mid-play never re-counts existing tiles). Longest-edge bisection
        // jumps by 2x at discrete power-of-2 thresholds; solving the exact total before emitting
        // guarantees EVERY tile finishes at the identical maxEdge with zero starvation and zero seam cracks.
        VkFluidSyncSubdivCacheEpoch(s);
        int lastMirrorRange = -1, mirrorStride = 0, mirrorVertCount = 0, mirrorIdxCount = 0;
        ulong lastMirrorSig = 0;
        uint edgeMm = (uint)Math.Clamp((int)MathF.Round(FluidWater.MaxEdgeMeters * 1000f), 10, 10_000);
        long exactVerts = 0;
        for (int iter = 0; iter < 24; iter++)
        {
            exactVerts = 0;
            for (int si = 0; si < slotCount; si++)
            {
                int slot = s.SubdivSlotScratch[si];
                int recipe = _oDbRecipe[slot];
                int part = _oDbPart[slot];
                int range = DrawRecipe.Range(recipe);
                ulong rangeSig = MeshArena.SigOf(range);
                uint scaleMm = FluidScaleKeyMm(FluidPartHorizScale(part));
                exactVerts += VkFluidGetOrCountSubdiv(s, range, rangeSig, scaleMm, edgeMm,
                    ref lastMirrorRange, ref lastMirrorSig, ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount, out _);
            }
            if (exactVerts <= FluidSubdivMaxVerts || edgeMm >= 10_000u)
                break;
            uint nextMm = RustHost.FluidWaterSubdivNextEdgeMm(
                edgeMm, (uint)Math.Min(exactVerts, (long)uint.MaxValue), (uint)FluidSubdivMaxVerts);
            if (nextMm <= edgeMm) break;
            edgeMm = nextMm;
        }

        float maxEdge = edgeMm * 0.001f;
        int needBufCap = (int)Math.Min(Math.Max(exactVerts, 4096L), (long)FluidSubdivMaxVerts);
        if (s.SubdivVerts.Length < needBufCap)
            Array.Resize(ref s.SubdivVerts, needBufCap);

        VkFluidPrepareSubdivMeshCache(s, edgeMm);
        for (int si = 0; si < slotCount; si++)
        {
            if (totalVerts >= FluidSubdivMaxVerts) break;
            int slot = s.SubdivSlotScratch[si];
            int recipe = _oDbRecipe[slot];
            int part = _oDbPart[slot];
            DbId obj = SceneDb.PartObj[part];
            int o = obj.Index;

            int range = DrawRecipe.Range(recipe);
            ulong rangeSig = MeshArena.SigOf(range);
            if (range <= 0 || rangeSig == 0) continue;

            int tex = VkFluidResolveSlotTex(slot, part, recipe, fallbackTex);
            int blendKey = blend ? 1 + Math.Min((int)_oSrc[slot], 7) * 8 + Math.Min((int)_oDst[slot], 7) : 0;
            CullMode cull = _oNoCull[slot] ? CullMode.None : CullMode.Back;
            FluidWater.ResolveFlow(DrawRecipe.Mtr(recipe), out Vector4 runFlow, out Vector4 runTune, out string flowMapName);
            int flowMapTex = flowMapName.Length > 0 ? VkFluidResolveFlowMapTex(s, flowMapName) : 0;
            Vector4 runMatter = FluidWater.ResolveMatter(DrawRecipe.Mtr(recipe));

            Matrix4x4 m = SceneDb.PartWorld[part];
            float sx = MathF.Sqrt(m.M11 * m.M11 + m.M12 * m.M12 + m.M13 * m.M13);
            float sy = MathF.Sqrt(m.M21 * m.M21 + m.M22 * m.M22 + m.M23 * m.M23);
            uint scaleMm = FluidScaleKeyMm(MathF.Max(MathF.Max(sx, sy), 0.1f));
            bool activeWaterBox = SceneDb.PartEnabled[part] && SceneDb.ObjVisible[o];
            float wz = m.Translation.Z;
            float wx = m.Translation.X;
            float wy = m.Translation.Y;
            int boxFirst = boxCount;
            if (activeWaterBox && VkFluidEnsureRangeMirror(s, range, rangeSig, ref lastMirrorRange, ref lastMirrorSig,
                                                           ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount)
                && mirrorVertCount > 0 && mirrorStride >= 3)
            {
                var p0 = new Vector3(s.MirrorVertScratch[0], s.MirrorVertScratch[1], s.MirrorVertScratch[2]);
                Vector3 wp = Vector3.Transform(p0, m);
                wx = wp.X;
                wy = wp.Y;
                wz = wp.Z;

                // Extract horizontal water tile XY AABB and surface Z for per-object submersion detection,
                // filtering out vertical waterfall vertices (|worldNormal.Z| <= 0.75).
                // When one tile stitches both an upper and lower water plane (e.g., waterfall tiles like
                // tno01_b82_01), split horizontal vertices into two separate elevation boxes so submersion
                // and waterfall upper/lower tier matching both see exact pool planes.
                float bMinX = float.MaxValue, bMaxX = float.MinValue;
                float bMinY = float.MaxValue, bMaxY = float.MinValue;
                float bMinZ = float.MaxValue, bMaxZ = float.MinValue;
                double bZSum = 0.0;
                int bZCount = 0;
                for (int v = 0; v < mirrorVertCount; v++)
                {
                    int vo = v * mirrorStride;
                    if (mirrorStride >= 6)
                    {
                        var nLocal = new Vector3(s.MirrorVertScratch[vo + 3], s.MirrorVertScratch[vo + 4], s.MirrorVertScratch[vo + 5]);
                        Vector3 nWorld = Vector3.TransformNormal(nLocal, m);
                        float nLen = nWorld.Length();
                        if (nLen > 1e-4f && MathF.Abs(nWorld.Z) <= 0.75f * nLen) continue;
                    }
                    Vector3 vpW = Vector3.Transform(
                        new Vector3(s.MirrorVertScratch[vo], s.MirrorVertScratch[vo + 1], s.MirrorVertScratch[vo + 2]), m);
                    if (!float.IsFinite(vpW.X + vpW.Y + vpW.Z)) continue;
                    if (vpW.X < bMinX) bMinX = vpW.X;
                    if (vpW.X > bMaxX) bMaxX = vpW.X;
                    if (vpW.Y < bMinY) bMinY = vpW.Y;
                    if (vpW.Y > bMaxY) bMaxY = vpW.Y;
                    if (vpW.Z < bMinZ) bMinZ = vpW.Z;
                    if (vpW.Z > bMaxZ) bMaxZ = vpW.Z;
                    bZSum += vpW.Z;
                    bZCount++;
                }
                if (bZCount > 0 && bMaxX > bMinX + 0.05f && bMaxY > bMinY + 0.05f)
                {
                    int boxMode = (int)MathF.Round(runTune.Z);
                    bool allowFlow = boxMode != 1 && boxMode != 3 && runFlow.Z >= 0.01f;
                    Vector2 boxFlow = allowFlow
                        ? FluidComputeBoxWorldFlow(runFlow, in m, s.MirrorVertScratch, mirrorStride, mirrorVertCount, s.MirrorIdxScratch, mirrorIdxCount)
                        : Vector2.Zero;
                    if (bMaxZ - bMinZ > 0.50f)
                    {
                        float splitZ = 0.5f * (bMinZ + bMaxZ);
                        float hiMinX = float.MaxValue, hiMaxX = float.MinValue, hiMinY = float.MaxValue, hiMaxY = float.MinValue;
                        float loMinX = float.MaxValue, loMaxX = float.MinValue, loMinY = float.MaxValue, loMaxY = float.MinValue;
                        double hiZSum = 0.0, loZSum = 0.0;
                        int hiCnt = 0, loCnt = 0;
                        for (int v = 0; v < mirrorVertCount; v++)
                        {
                            int vo = v * mirrorStride;
                            if (mirrorStride >= 6)
                            {
                                var nLocal = new Vector3(s.MirrorVertScratch[vo + 3], s.MirrorVertScratch[vo + 4], s.MirrorVertScratch[vo + 5]);
                                Vector3 nWorld = Vector3.TransformNormal(nLocal, m);
                                float nLen = nWorld.Length();
                                if (nLen > 1e-4f && MathF.Abs(nWorld.Z) <= 0.75f * nLen) continue;
                            }
                            Vector3 vpW = Vector3.Transform(
                                new Vector3(s.MirrorVertScratch[vo], s.MirrorVertScratch[vo + 1], s.MirrorVertScratch[vo + 2]), m);
                            if (!float.IsFinite(vpW.X + vpW.Y + vpW.Z)) continue;
                            if (vpW.Z >= splitZ)
                            {
                                if (vpW.X < hiMinX) hiMinX = vpW.X;
                                if (vpW.X > hiMaxX) hiMaxX = vpW.X;
                                if (vpW.Y < hiMinY) hiMinY = vpW.Y;
                                if (vpW.Y > hiMaxY) hiMaxY = vpW.Y;
                                hiZSum += vpW.Z;
                                hiCnt++;
                            }
                            else
                            {
                                if (vpW.X < loMinX) loMinX = vpW.X;
                                if (vpW.X > loMaxX) loMaxX = vpW.X;
                                if (vpW.Y < loMinY) loMinY = vpW.Y;
                                if (vpW.Y > loMaxY) loMaxY = vpW.Y;
                                loZSum += vpW.Z;
                                loCnt++;
                            }
                        }
                        if (hiCnt > 0 && hiMaxX > hiMinX + 0.05f && hiMaxY > hiMinY + 0.05f)
                        {
                            if (boxCount >= s.WaterBoxScratch.Length)
                                Array.Resize(ref s.WaterBoxScratch, Math.Max(32, s.WaterBoxScratch.Length * 2));
                            s.WaterBoxScratch[boxCount++] = new FluidWaterBox
                            {
                                MinX = hiMinX, MaxX = hiMaxX, MinY = hiMinY, MaxY = hiMaxY,
                                WaterZ = (float)(hiZSum / hiCnt),
                                FlowVx = boxFlow.X, FlowVy = boxFlow.Y, FlowTurb = runTune.X, FlowFoam = runTune.Y, Viscosity = runMatter.X,
                                FlowMode = boxMode, TexId = tex,
                            };
                        }
                        if (loCnt > 0 && loMaxX > loMinX + 0.05f && loMaxY > loMinY + 0.05f)
                        {
                            if (boxCount >= s.WaterBoxScratch.Length)
                                Array.Resize(ref s.WaterBoxScratch, Math.Max(32, s.WaterBoxScratch.Length * 2));
                            s.WaterBoxScratch[boxCount++] = new FluidWaterBox
                            {
                                MinX = loMinX, MaxX = loMaxX, MinY = loMinY, MaxY = loMaxY,
                                WaterZ = (float)(loZSum / loCnt),
                                FlowVx = boxFlow.X, FlowVy = boxFlow.Y, FlowTurb = runTune.X, FlowFoam = runTune.Y, Viscosity = runMatter.X,
                                FlowMode = boxMode, TexId = tex,
                            };
                        }
                    }
                    else
                    {
                        if (boxCount >= s.WaterBoxScratch.Length)
                            Array.Resize(ref s.WaterBoxScratch, Math.Max(32, s.WaterBoxScratch.Length * 2));
                        s.WaterBoxScratch[boxCount++] = new FluidWaterBox
                        {
                            MinX = bMinX,
                            MaxX = bMaxX,
                            MinY = bMinY,
                            MaxY = bMaxY,
                            WaterZ = (float)(bZSum / bZCount),
                            FlowVx = boxFlow.X,
                            FlowVy = boxFlow.Y,
                            FlowTurb = runTune.X,
                            FlowFoam = runTune.Y,
                            Viscosity = runMatter.X,
                            FlowMode = boxMode,
                            TexId = tex,
                        };
                    }
                }
            }
            if (activeWaterBox && float.IsFinite(wz))
            {
                waterZSum += wz;
                waterZCount++;
                if (hasFocus && float.IsFinite(wx + wy))
                {
                    float dx = wx - focus.X, dy = wy - focus.Y;
                    float d2 = dx * dx + dy * dy;
                    if (d2 < nearestWaterDistSq)
                    {
                        nearestWaterDistSq = d2;
                        nearestWaterZ = wz;
                    }
                }
            }

            int avail = Math.Min(s.SubdivVerts.Length, FluidSubdivMaxVerts) - totalVerts;
            if (avail <= 0) break;

            int firstVert = totalVerts;
            int written = VkFluidEmitOrStampSubdivSlot(s, range, rangeSig, scaleMm, edgeMm, slot, firstVert, avail,
                ref lastMirrorRange, ref lastMirrorSig, ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount, out _);
            if (written > 0)
            {
                totalVerts += written;
                // Judged in world space: a part rotation can stand a flat pool up or lay a curtain down.
                bool upright = VkFluidEnsureRangeMirror(s, range, rangeSig, ref lastMirrorRange, ref lastMirrorSig,
                                                        ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount)
                            && RustHost.FluidWaterMeshUprightOnly(
                                   s.MirrorVertScratch.AsSpan(0, mirrorVertCount * mirrorStride), mirrorStride, mirrorVertCount,
                                   s.MirrorIdxScratch.AsSpan(0, mirrorIdxCount), in m);
                if (runCount >= s.SubdivRuns.Length)
                    Array.Resize(ref s.SubdivRuns, Math.Max(32, s.SubdivRuns.Length * 2));
                s.SubdivRuns[runCount++] = new SubdivRun
                {
                    Slot = slot,
                    Tex = tex,
                    AlphaTex = 0,
                    BlendKey = blendKey,
                    Cull = cull,
                    FirstVert = firstVert,
                    VertCount = written,
                    BoxFirst = boxFirst,
                    BoxCount = boxCount - boxFirst,
                    Flow = runFlow,
                    FlowTune = runTune,
                    Matter = runMatter,
                    FlowMapTex = flowMapTex,
                    FlowMapName = flowMapName,
                    IsWaterfall = false,
                    Upright = upright,
                };
            }
        }

        if (boxCount > 0)
        {
            if (s.BoxClaimScratch.Length < boxCount)
                Array.Resize(ref s.BoxClaimScratch, Math.Max(32, boxCount));
            CxFluidWaterZoneRow[] areaRows = FluidWater.ResolveWaterBodies(
                s.WaterBoxScratch.AsSpan(0, boxCount), s.BoxClaimScratch.AsSpan(0, boxCount));
            for (int r = 0; r < runCount; r++)
            {
                ref SubdivRun run = ref s.SubdivRuns[r];
                if (run.BoxCount <= 0) continue;
                int bestRi = -1;
                int bEnd = run.BoxFirst + run.BoxCount;
                for (int bi = run.BoxFirst; bi < bEnd && bi < boxCount; bi++)
                {
                    int ri = s.BoxClaimScratch[bi];
                    if (ri >= 0) { bestRi = ri; break; }
                }
                if ((uint)bestRi < (uint)areaRows.Length)
                {
                    FluidWater.ApplyWaterRowToRun(in areaRows[bestRi], ref run.Flow, ref run.FlowTune, ref run.Matter, out bool optOut);
                    if (optOut) run.OptOut = true;
                }
            }
            int keptBoxes = 0;
            for (int bi = 0; bi < boxCount; bi++)
            {
                if (s.WaterBoxScratch[bi].OptOut) continue;
                if (keptBoxes != bi) s.WaterBoxScratch[keptBoxes] = s.WaterBoxScratch[bi];
                keptBoxes++;
            }
            boxCount = keptBoxes;
        }
        else
        {
            FluidWater.ResolveWaterBodies(default, default);
        }

        int curTableVer = FluidWater.WaterTableVersion;
        if (a.WaterTableVer != curTableVer)
        {
            a.WaterTableVer = curTableVer;
            a.FlowSolved = false;
        }

        VkFluidSyncWaterfalls(s, boxCount, fallbackTex, maxEdge, ref totalVerts, ref runCount,
            ref lastMirrorRange, ref lastMirrorSig, ref mirrorStride, ref mirrorVertCount, ref mirrorIdxCount,
            out int waterfallRunCount);
        runCount = VkFluidReleaseUprightRuns(s.SubdivRuns, runCount, s.WfMatchBySlot);

        // Compute reference water Z strictly from kept (non-opted-out) boxes so opt-out stock pools never skew it.
        nearestWaterZ = 0f;
        nearestWaterDistSq = float.MaxValue;
        waterZSum = 0.0;
        waterZCount = 0;
        for (int bi = 0; bi < boxCount; bi++)
        {
            ref readonly FluidWaterBox b = ref s.WaterBoxScratch[bi];
            if (!float.IsFinite(b.WaterZ)) continue;
            waterZSum += b.WaterZ;
            waterZCount++;
            if (hasFocus)
            {
                float cx = 0.5f * (b.MinX + b.MaxX);
                float cy = 0.5f * (b.MinY + b.MaxY);
                float dx = cx - focus.X, dy = cy - focus.Y;
                float d2 = dx * dx + dy * dy;
                if (d2 < nearestWaterDistSq)
                {
                    nearestWaterDistSq = d2;
                    nearestWaterZ = b.WaterZ;
                }
            }
        }
        if (nearestWaterDistSq < float.MaxValue)
            FluidWater.SetReferenceWaterZ(nearestWaterZ);
        else if (waterZCount > 0)
            FluidWater.SetReferenceWaterZ((float)(waterZSum / waterZCount));

        a.WaterBoxCount = boxCount;
        FluidWater.SetWaterBoxes(boxCount > 0 ? s.WaterBoxScratch.AsSpan(0, boxCount) : default);

        if (totalVerts > 0)
        {
            long vboBytes = (long)totalVerts * FluidSubdivVertBytes;
            if (!HeldBuffer.Doubled(vk, ref s.SubdivVbo, ref s.SubdivVboCap, vboBytes,
                                    BufferUse.Vertex, MemoryKind.Device, "vk fluid subdiv vbo")
                || !vk.Upload(s.SubdivVbo, 0, MemoryMarshal.AsBytes(s.SubdivVerts.AsSpan(0, totalVerts))))
            {
                a.SubdivSig = 0;
                a.SubdivReady = false;
                a.SubdivRunCount = 0;
                a.WaterfallRunCount = 0;
                a.SubdivVertCount = 0;
                VkFluidPublishOwnedSlots(s, 0);
                log.Always("AlloyRenderer: vk fluid subdivided water VBO upload refused -- falling back to stock water");
                return;
            }
            a.SubdivSig = sig;
            a.SubdivRunCount = runCount;
            a.WaterfallRunCount = waterfallRunCount;
            a.SubdivVertCount = totalVerts;
            a.SubdivMaxEdge = maxEdge;
            a.SubdivReady = true;
            VkFluidPublishOwnedSlots(s, runCount);
        }
        else
        {
            a.SubdivSig = sig;
            a.SubdivReady = false;
            a.SubdivRunCount = 0;
            a.WaterfallRunCount = 0;
            a.SubdivVertCount = 0;
            a.SubdivMaxEdge = 0f;
            VkFluidPublishOwnedSlots(s, 0);
        }
    }

    /// <summary>Drop the regular runs of upright-only water slots that did not match as waterfalls, keeping run order.
    /// Such a slot (a bumpy-shiny portal pane, a magic screen) has no surface for the fluid shader to own: drawn
    /// through it, the sloped faces pick up waterfall shading. Released, it draws through stock water as with
    /// <c>water.fluid</c> off. Its vertices stay in the VBO unread. Returns the new run count.</summary>
    private static int VkFluidReleaseUprightRuns(SubdivRun[] runs, int runCount, Dictionary<int, int> wfMatchBySlot)
    {
        int kept = 0;
        for (int r = 0; r < runCount; r++)
        {
            ref SubdivRun run = ref runs[r];
            if (run.OptOut || (run.Upright && !run.IsWaterfall && !wfMatchBySlot.ContainsKey(run.Slot))) continue;
            if (kept != r) runs[kept] = run;
            kept++;
        }
        for (int r = kept; r < runCount; r++) runs[r] = default;
        return kept;
    }

    /// <summary>Publish the water slots the first <paramref name="runCount"/> runs draw as fluid-owned, so
    /// <see cref="VkWaterIssue"/> leaves exactly those to the fluid path and draws every other water slot stock.</summary>
    private static void VkFluidPublishOwnedSlots(VkFluidWaterState s, int runCount)
    {
        if (s.OwnedSlotScratch.Length < runCount)
            Array.Resize(ref s.OwnedSlotScratch, Math.Max(64, Math.Max(runCount, s.OwnedSlotScratch.Length * 2)));
        int n = 0;
        for (int r = 0; r < runCount; r++)
        {
            ref readonly SubdivRun run = ref s.SubdivRuns[r];
            if (run.VertCount <= 0 || _oCls[run.Slot] != (byte)AlloyClass.Water) continue;
            s.OwnedSlotScratch[n++] = run.Slot;
        }
        s.Area.Current.OwnedSlotCount = n;
        FluidWater.SetFluidOwnedSlots(s.OwnedSlotScratch.AsSpan(0, n));
    }

    /// <summary>Restore published ownership after <see cref="FluidWater.Reset"/> dropped it while this area's runs
    /// stayed cached: without it the fluid path and stock water would both draw every owned slot.</summary>
    private static void VkFluidRepublishOwnedSlots(VkFluidWaterState s)
    {
        int n = s.Area.Current.OwnedSlotCount;
        if (n > 0 && FluidWater.FluidOwnedCount == 0)
            FluidWater.SetFluidOwnedSlots(s.OwnedSlotScratch.AsSpan(0, n));
    }

    /// <summary>Advance GPU dual-cascade FFT ocean, interactive ripple/wake sim, and ballistic splash particle compute stages.</summary>
    private static void VkFluidWaterStep(VkBackend vk, CommandList cl, VkColourState c, ExtenderLog log)
    {
        if (!FluidWater.Active)
        {
            VkFluidWaterRelease(vk);
            return;
        }
        VkFluidWaterState s = _vkFluid;
        if (s.Dev != vk) _vkFluid = s = new VkFluidWaterState { Dev = vk };
        ref VkFluidArea a = ref s.Area.Current;
        if (s.LinearClamp.IsNull)
            s.LinearClamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
        if (s.LinearRepeat.IsNull)
            s.LinearRepeat = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Repeat));

        if (!s.FftFailed)
        {
            s.FftInitCs ??= VkDefBuild(vk, FluidWater.ShdFftInitCs, null, "vk fluid fft init", log);
            s.FftSpecCs ??= VkDefBuild(vk, FluidWater.ShdFftSpecCs, null, "vk fluid fft spec", log);
            s.FftHCs ??= VkDefBuild(vk, FluidWater.ShdFftHCs, null, "vk fluid fft h", log);
            s.FftVCs ??= VkDefBuild(vk, FluidWater.ShdFftVCs, null, "vk fluid fft v", log);
            s.FftPackCs ??= VkDefBuild(vk, FluidWater.ShdFftPackCs, null, "vk fluid fft pack", log);
            if (s.FftInitCs == null || s.FftSpecCs == null || s.FftHCs == null || s.FftVCs == null || s.FftPackCs == null)
            {
                s.FftFailed = true;
                log.Always("AlloyRenderer: vk fluid FFT ocean compute stages did not build (logged above) -- FFT ocean skipped");
            }
        }
        if (s.ObsCs == null && !s.ObsFailed)
        {
            s.ObsCs = VkDefBuild(vk, FluidWater.ShdObsCs, null, "vk fluid obstacle", log);
            if (s.ObsCs == null)
            {
                s.ObsFailed = true;
                log.Always("AlloyRenderer: vk fluid obstacle compute stage did not build (logged above) -- obstacle heightmap skipped");
            }
        }
        if (!s.ObsDiffFailed && (s.ObsDiffCs == null || s.ObsApplyCs == null))
        {
            s.ObsDiffCs ??= VkDefBuild(vk, FluidWater.ShdObsDiffCs, null, "vk fluid obs diffuse", log);
            s.ObsApplyCs ??= VkDefBuild(vk, FluidWater.ShdObsApplyCs, null, "vk fluid obs apply", log);
            if (s.ObsDiffCs == null || s.ObsApplyCs == null)
            {
                s.ObsDiffFailed = true;
                log.Always("AlloyRenderer: vk fluid openness diffraction compute stages did not build (logged above) -- raw 16-ray openness active");
            }
        }
        if (!s.FlowFailed && (s.FlowIterCs == null || s.FlowGradCs == null))
        {
            s.FlowIterCs ??= VkDefBuild(vk, FluidWater.ShdFlowIterCs, null, "vk fluid flow iter", log);
            s.FlowGradCs ??= VkDefBuild(vk, FluidWater.ShdFlowGradCs, null, "vk fluid flow grad", log);
            if (s.FlowIterCs == null || s.FlowGradCs == null)
            {
                s.FlowFailed = true;
                log.Always("AlloyRenderer: vk fluid channel-flow compute stages did not build (logged above) -- channel flow fallback active");
            }
        }
        if (!s.NsFailed && (s.NsAdvCs == null || s.NsDivCs == null || s.NsSorCs == null || s.NsPrjCs == null))
        {
            s.NsAdvCs ??= VkDefBuild(vk, FluidWater.ShdNsAdvCs, null, "vk fluid ns adv", log);
            s.NsDivCs ??= VkDefBuild(vk, FluidWater.ShdNsDivCs, null, "vk fluid ns div", log);
            s.NsSorCs ??= VkDefBuild(vk, FluidWater.ShdNsSorCs, null, "vk fluid ns sor", log);
            s.NsPrjCs ??= VkDefBuild(vk, FluidWater.ShdNsPrjCs, null, "vk fluid ns prj", log);
            if (s.NsAdvCs == null || s.NsDivCs == null || s.NsSorCs == null || s.NsPrjCs == null)
            {
                s.NsFailed = true;
                log.Always("AlloyRenderer: vk fluid Navier-Stokes compute stages did not build (logged above) -- baked flow fallback active");
            }
        }
        if (s.RipCs == null && !s.SimFailed)
        {
            s.RipCs = VkDefBuild(vk, FluidWater.ShdRipCs, null, "vk fluid rip", log);
            if (s.RipCs == null)
            {
                s.SimFailed = true;
                log.Always("AlloyRenderer: vk fluid ripple compute stage did not build (logged above) -- interactive ripples skipped");
            }
        }
        if (s.WetCs == null && !s.WetFailed)
        {
            s.WetCs = VkDefBuild(vk, FluidWater.ShdWetCs, null, "vk fluid ground wet", log);
            if (s.WetCs == null)
            {
                s.WetFailed = true;
                log.Always("AlloyRenderer: vk fluid ground-wetness compute stage did not build (logged above) -- wave-wash ground wetness skipped");
            }
        }
        if (FluidWater.SplashesActive && s.PartCs == null && !s.PartFailed)
        {
            s.PartCs = VkDefBuild(vk, FluidWater.ShdPartCs, null, "vk fluid particles cs", log);
            if (s.PartCs == null)
            {
                s.PartFailed = true;
                log.Always("AlloyRenderer: vk fluid splash particle compute stage did not build (logged above) -- splashes skipped");
            }
        }
        if (FluidWater.BuoyancyActive && s.BobCs == null && !s.BobFailed)
        {
            s.BobCs = VkDefBuild(vk, FluidWater.ShdBobCs, null, "vk fluid bob", log);
            if (s.BobCs == null)
            {
                s.BobFailed = true;
                log.Always("AlloyRenderer: vk fluid buoyancy probe compute stage did not build (logged above) -- wave bobbing disabled");
            }
        }
        if (s.LinearClamp.IsNull || s.LinearRepeat.IsNull) return;

        // Dual-cascade 256x256 FFT ocean images (H0, 256x1024 4-tile ping-pong spectrum atlas, 3 output cascade textures).
        if (!s.FftFailed && (s.H0.IsNull || s.SpecA.IsNull || s.SpecB.IsNull
                             || s.OceanC0.IsNull || s.OceanC0N.IsNull || s.OceanC1.IsNull))
        {
            vk.Destroy(s.H0);
            vk.Destroy(s.SpecA);
            vk.Destroy(s.SpecB);
            vk.Destroy(s.OceanC0);
            vk.Destroy(s.OceanC0N);
            vk.Destroy(s.OceanC1);
            const ImageUse fftUse = ImageUse.Storage | ImageUse.Sampled;
            s.H0 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, FluidFftN, FluidFftN, 1, 1, 1, 1, fftUse, "vk fluid fft h0"));
            s.SpecA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, FluidFftN, FluidFftAtlasH, 1, 1, 1, 1, fftUse, "vk fluid fft spec a"));
            s.SpecB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, FluidFftN, FluidFftAtlasH, 1, 1, 1, 1, fftUse, "vk fluid fft spec b"));
            s.OceanC0 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, FluidFftN, FluidFftN, 1, 1, 1, 1, fftUse, "vk fluid ocean c0"));
            s.OceanC0N = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, FluidFftN, FluidFftN, 1, 1, 1, 1, fftUse, "vk fluid ocean c0n"));
            s.OceanC1 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, FluidFftN, FluidFftN, 1, 1, 1, 1, fftUse, "vk fluid ocean c1"));
            s.FftMoves = 0;
            a.FftInitialized = false;
        }
        else if (!s.H0.IsNull && vk.MovedBack(ref s.FftMoves, s.H0))
        {
            a.FftInitialized = false;
        }

        // Top-down solid + water-presence depth captures, 3D waterline wall slice, & baked obstacle map (512x512).
        if (!s.ObsFailed && (s.SolidDep.IsNull || s.WaterDep.IsNull || s.WallSlice.IsNull || s.Obstacle.IsNull || s.ObsSize != FluidObsSize))
        {
            vk.Destroy(s.SolidDep);
            vk.Destroy(s.WaterDep);
            vk.Destroy(s.WallSlice);
            vk.Destroy(s.Obstacle);
            s.SolidDep = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, FluidObsSize, FluidObsSize, 1, 1, 1, 1,
                                                      ImageUse.DepthTarget | ImageUse.Sampled, "vk fluid solid dep"));
            s.WaterDep = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, FluidObsSize, FluidObsSize, 1, 1, 1, 1,
                                                      ImageUse.DepthTarget | ImageUse.Sampled, "vk fluid water dep"));
            s.WallSlice = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R8, FluidObsSize, FluidObsSize, 1, 1, 1, 1,
                                                       ImageUse.Sampled | ImageUse.CopyDst, "vk fluid wall slice"));
            s.Obstacle = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, FluidObsSize, FluidObsSize, 1, 1, 1, 1,
                                                      ImageUse.Storage | ImageUse.Sampled, "vk fluid obstacle"));
            s.ObsSize = FluidObsSize;
            s.ObsMoves = 0;
            a.ObsCaptured = false;
        }
        else if (!s.SolidDep.IsNull && !s.WaterDep.IsNull && !s.WallSlice.IsNull && !s.Obstacle.IsNull
                 && vk.MovedBack(ref s.ObsMoves, s.SolidDep, s.WaterDep, s.WallSlice, s.Obstacle))
        {
            a.ObsCaptured = false;
            a.FlowSolved = false;
        }

        // Baked 128x128 2D Laplace channel potential-flow buffers (runs ONLY when obstacle map captures: 0.00 ms/frame).
        if (!s.FlowFailed && (s.FlowPotA.IsNull || s.FlowPotB.IsNull || s.FlowField.IsNull))
        {
            vk.Destroy(s.FlowPotA);
            vk.Destroy(s.FlowPotB);
            vk.Destroy(s.FlowField);
            const int fn = FluidWater.FlowFieldSize;
            s.FlowPotA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, fn, fn, 1, 1, 1, 1,
                                                      ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst, "vk fluid flow pot a"));
            s.FlowPotB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, fn, fn, 1, 1, 1, 1,
                                                      ImageUse.Storage | ImageUse.Sampled, "vk fluid flow pot b"));
            s.FlowField = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, fn, fn, 1, 1, 1, 1,
                                                       ImageUse.Storage | ImageUse.Sampled, "vk fluid flow field"));
            s.FlowMoves = 0;
            a.FlowSolved = false;
        }
        else if (!s.FlowPotA.IsNull && !s.FlowPotB.IsNull && !s.FlowField.IsNull
                 && vk.MovedBack(ref s.FlowMoves, s.FlowPotA, s.FlowPotB, s.FlowField))
        {
            a.FlowSolved = false;
        }

        // Live 128x128 2D incompressible Navier-Stokes + vorticity-confinement velocity clipmap & solver buffers.
        bool nsCleared = false;
        if (!s.NsFailed && (s.NsVelA.IsNull || s.NsVelB.IsNull || s.NsDiv.IsNull || s.NsPresA.IsNull || s.NsPresB.IsNull))
        {
            vk.Destroy(s.NsVelA);
            vk.Destroy(s.NsVelB);
            vk.Destroy(s.NsDiv);
            vk.Destroy(s.NsPresA);
            vk.Destroy(s.NsPresB);
            const int nsN = FluidWater.NsGridSize;
            const ImageUse nsUse = ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst;
            s.NsVelA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, nsN, nsN, 1, 1, 1, 1, nsUse, "vk fluid ns vel a"));
            s.NsVelB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, nsN, nsN, 1, 1, 1, 1, nsUse, "vk fluid ns vel b"));
            s.NsDiv = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, nsN, nsN, 1, 1, 1, 1, nsUse, "vk fluid ns div"));
            s.NsPresA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, nsN, nsN, 1, 1, 1, 1, nsUse, "vk fluid ns pres a"));
            s.NsPresB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg32F, nsN, nsN, 1, 1, 1, 1, nsUse, "vk fluid ns pres b"));
            s.NsPing = 0;
            s.NsPresPing = 0;
            s.NsMoves = 0;
            s.NsDivMoves = 0;
            a.NsReady = false;
            if (!s.NsVelA.IsNull && !s.NsVelB.IsNull && !s.NsDiv.IsNull && !s.NsPresA.IsNull && !s.NsPresB.IsNull)
            {
                cl.ClearImage(s.NsVelA);
                cl.ClearImage(s.NsVelB);
                cl.ClearImage(s.NsDiv);
                cl.ClearImage(s.NsPresA);
                cl.ClearImage(s.NsPresB);
                nsCleared = true;
            }
        }
        else if (!s.NsVelA.IsNull && !s.NsVelB.IsNull && !s.NsDiv.IsNull && !s.NsPresA.IsNull && !s.NsPresB.IsNull)
        {
            bool nsMoved = vk.MovedBack(ref s.NsMoves, s.NsVelA, s.NsVelB, s.NsPresA, s.NsPresB);
            nsMoved |= vk.MovedBack(ref s.NsDivMoves, s.NsDiv);
            if (nsMoved)
            {
                cl.ClearImage(s.NsVelA);
                cl.ClearImage(s.NsVelB);
                cl.ClearImage(s.NsDiv);
                cl.ClearImage(s.NsPresA);
                cl.ClearImage(s.NsPresB);
                a.NsReady = false;
                nsCleared = true;
            }
        }

        // Interactive local ripple/wake ping-pong grid and matching wave-spillage ground-wetness clipmap.
        int gridSize = Math.Max(FluidWater.GridSize, 16);
        bool simResized = s.SimSize != gridSize;
        bool simCleared = false;
        if (s.SimA.IsNull || s.SimB.IsNull || simResized)
        {
            s.SimSize = 0;
            vk.Destroy(s.SimA);
            vk.Destroy(s.SimB);
            s.SimA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, gridSize, gridSize, 1, 1, 1, 1,
                                                  ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst, "vk fluid rip a"));
            s.SimB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, gridSize, gridSize, 1, 1, 1, 1,
                                                  ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst, "vk fluid rip b"));
            s.SimPing = 0;
            s.SimMoves = 0;
            if (s.SimA.IsNull || s.SimB.IsNull) return;
            s.SimSize = gridSize;
            cl.ClearImage(s.SimA);
            cl.ClearImage(s.SimB);
            simCleared = true;
        }
        else if (vk.MovedBack(ref s.SimMoves, s.SimA, s.SimB))
        {
            cl.ClearImage(s.SimA);
            cl.ClearImage(s.SimB);
            simCleared = true;
        }

        bool wetCleared = false;
        // The ripple allocation can fail and return early above. Track each pair independently.
        if (s.GroundWetA.IsNull || s.GroundWetB.IsNull || s.WetSize != gridSize)
        {
            a.GroundWetReady = false;
            s.WetSize = 0;
            vk.Destroy(s.GroundWetA);
            vk.Destroy(s.GroundWetB);
            s.GroundWetA = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg16F, gridSize, gridSize, 1, 1, 1, 1,
                                                        ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst, "vk fluid gwet a"));
            s.GroundWetB = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg16F, gridSize, gridSize, 1, 1, 1, 1,
                                                        ImageUse.Storage | ImageUse.Sampled | ImageUse.CopyDst, "vk fluid gwet b"));
            s.WetPing = 0;
            s.WetMoves = 0;
            if (s.GroundWetA.IsNull || s.GroundWetB.IsNull) return;
            s.WetSize = gridSize;
            cl.ClearImage(s.GroundWetA);
            cl.ClearImage(s.GroundWetB);
            wetCleared = true;
        }
        else if (vk.MovedBack(ref s.WetMoves, s.GroundWetA, s.GroundWetB))
        {
            cl.ClearImage(s.GroundWetA);
            cl.ClearImage(s.GroundWetB);
            wetCleared = true;
        }

        if (s.PartsBuf.IsNull)
        {
            s.PartsBuf = vk.CreateBuffer(new BufferDesc((long)FluidWater.MaxParticles * FluidPartRecordBytes,
                                                        BufferUse.Storage, MemoryKind.Device, "vk fluid particles"));
            a.PartsCleared = false;
        }
        if (s.CmdBuf.IsNull)
        {
            s.CmdBuf = vk.CreateBuffer(new BufferDesc(FluidCmdHeaderBytes + (long)FluidWater.MaxParticles * sizeof(uint),
                                                      BufferUse.Storage | BufferUse.Indirect, MemoryKind.Device, "vk fluid cmd"));
            a.PartsCleared = false;
        }
        if (!a.PartsCleared && !s.PartsBuf.IsNull && !s.CmdBuf.IsNull)
        {
            cl.ZeroBuffer(s.PartsBuf);
            cl.ZeroBuffer(s.CmdBuf);
            a.PartsCleared = true;
        }

        // 1. Sync subdivided scene water VBO FIRST so refWaterZ and river boxes reflect the live water meshes.
        VkFluidSubdivSync(vk, s, _gBlendEnd, _gWaterEnd, log);
        FluidWater.UpdateRiverFocus(PlayerPos);

        int blockBytes = Std140.BlockBytes<FluidBlock>();
        int align = Math.Max(vk.UniformAlign, FluidUboAlignFloor);
        int stride = (blockBytes + align - 1) & ~(align - 1);
        int substeps = Math.Max(FluidWater.PendingSubsteps, 0);
        int partSlice = Math.Max(substeps, 1);
        int sliceCount = partSlice + 1;
        int totalUboBytes = sliceCount * stride;
        if (!HeldBuffer.Doubled(vk, ref s.Ubo, ref s.UboCap, totalUboBytes, BufferUse.Uniform, MemoryKind.Upload, "vk fluid ubo"))
            return;
        if (s.UboStage.Length < totalUboBytes) s.UboStage = new byte[totalUboBytes];

        // 2-4. Query obstacle capture need and run budgeted CPU wall-slice prep BEFORE PackBlock so uFlCounts.z
        //      bit 3 and uFlObsBounds stay aligned with the live s.Obstacle whenever a recenter defers cold work.
        bool obsCapable = !s.ObsFailed && s.ObsCs != null && !s.SolidDep.IsNull && !s.WaterDep.IsNull && !s.WallSlice.IsNull && !s.Obstacle.IsNull
                       && c.Progs[(int)VkPrograms.Id.Depth] != null && !MeshArena.VkEbo.IsNull;
        if (!obsCapable) a.ObsCaptured = false;
        if (obsCapable && !a.ObsCaptured)
            FluidWater.MarkObstacleDirty();
        FluidWater.UpdateObstacleBounds(PlayerPos, EyePos);
        float obsOx = 0f, obsOy = 0f, obsSpan = 0f, obsZBot = 0f, obsZTop = 0f;
        bool needObs = obsCapable
                    && FluidWater.TakeObstacleCapture(out obsOx, out obsOy, out obsSpan, out obsZBot, out obsZTop);

        bool commitObs = false;
        bool obsDeferred = false;
        int obsOpaque = 0, obsSolid = 0, obsTotal = 0;
        Span<int> opaqueFmtCount = stackalloc int[MeshArena.Formats];
        Span<int> cutoutFmtCount = stackalloc int[MeshArena.Formats];
        Span<int> waterFmtCount = stackalloc int[MeshArena.Formats];
        if (needObs)
        {
            VkFluidCollectObsWindow(s, obsOx - 1f, obsOx + obsSpan + 1f, obsOy - 1f, obsOy + obsSpan + 1f,
                                    out obsOpaque, out obsSolid, out obsTotal,
                                    opaqueFmtCount, cutoutFmtCount, waterFmtCount);
            VkFluidPrepareWallSlice(s, obsSolid, obsOx, obsOy, obsSpan, s.ObsSize,
                                    useBudget: a.ObsCaptured, out bool wallComplete);
            if (wallComplete)
            {
                commitObs = true;
            }
            else
            {
                obsDeferred = true;
                FluidWater.MarkObstacleDirty();
            }
        }

        bool fftReady = !s.FftFailed
                     && s.FftInitCs != null && s.FftSpecCs != null && s.FftHCs != null
                     && s.FftVCs != null && s.FftPackCs != null
                     && !s.H0.IsNull && !s.SpecA.IsNull && !s.SpecB.IsNull
                     && !s.OceanC0.IsNull && !s.OceanC0N.IsNull && !s.OceanC1.IsNull;
        FluidWater.SetFftReady(fftReady);
        FluidWater.SetObstacleReady(obsCapable && (a.ObsCaptured || commitObs));
        bool nsCapable = !s.NsFailed && s.NsAdvCs != null && s.NsDivCs != null && s.NsSorCs != null && s.NsPrjCs != null
                      && !s.NsVelA.IsNull && !s.NsVelB.IsNull && !s.NsDiv.IsNull && !s.NsPresA.IsNull && !s.NsPresB.IsNull;
        bool nsWillRun = nsCapable && (substeps > 0 || simCleared || nsCleared || !a.NsReady);
        FluidWater.SetNsReady(nsCapable && (a.NsReady || nsWillRun));
        bool pinCapturedObsBounds = obsDeferred && a.ObsCaptured && a.CapturedObsBounds.Z > 1f;

        FluidBlock lastFb;
        Vector4 firstShift;
        bool hadReset = simCleared;
        bool fftCold = !a.FftInitialized;
        if (substeps == 0)
        {
            FluidWater.PackHeldBlock(out lastFb);
            if (pinCapturedObsBounds) lastFb.ObsBounds = a.CapturedObsBounds;
            if (simCleared) lastFb.Counts.Z |= FluidWater.FlagReset;
            if (fftCold) lastFb.Counts.Z |= FluidWater.FlagFftReset;
            hadReset |= (lastFb.Counts.Z & FluidWater.FlagReset) != 0;
            firstShift = lastFb.Shift;
            Span<byte> dst = s.UboStage.AsSpan(0, blockBytes);
            dst.Clear();
            MemoryMarshal.Write(dst, in lastFb);
            a.CurrentUboOffset = 0;
        }
        else
        {
            lastFb = default;
            firstShift = default;
            for (int k = 0; k < substeps; k++)
            {
                FluidWater.PackBlock(out FluidBlock fb, k, consumeReset: k == substeps - 1);
                if (pinCapturedObsBounds) fb.ObsBounds = a.CapturedObsBounds;
                if (k == 0 && simCleared) fb.Counts.Z |= FluidWater.FlagReset;
                if (k == 0) firstShift = fb.Shift;
                if (k == substeps - 1 && fftCold) fb.Counts.Z |= FluidWater.FlagFftReset;
                if ((fb.Counts.Z & FluidWater.FlagReset) != 0) hadReset = true;
                Span<byte> dst = s.UboStage.AsSpan(k * stride, blockBytes);
                dst.Clear();
                MemoryMarshal.Write(dst, in fb);
                lastFb = fb;
            }
            a.CurrentUboOffset = (substeps - 1) * stride;
        }

        // Ground-wetness and particle slice advances by the full frame's simulated delta (substeps * fixedDt)
        // and carries substep 0's clipmap shift so uFlGroundWet shifts in lockstep with uFlSim.
        FluidBlock partFb = lastFb;
        partFb.Time.X = substeps > 0 ? Math.Clamp(lastFb.Time.X * substeps, 0f, 0.05f) : 0f;
        partFb.Shift.X = firstShift.X;
        partFb.Shift.Y = firstShift.Y;
        if (hadReset) partFb.Counts.Z |= FluidWater.FlagReset;
        Span<byte> partDst = s.UboStage.AsSpan(partSlice * stride, blockBytes);
        partDst.Clear();
        MemoryMarshal.Write(partDst, in partFb);

        s.UboStride = stride;
        a.UboBlockBytes = blockBytes;
        a.UboFrame = _frameSeq;
        cl.UpdateBuffer(s.Ubo, 0, s.UboStage.AsSpan(0, totalUboBytes));

        // ---- 1. Dual-Cascade 256x256 FFT Ocean Compute Pipeline (60 Hz paced) ----------------------
        // Step FFT on frames that advance a 60 Hz substep (or when initializing / wind or wave scale changed),
        // halving FFT bandwidth at 120 FPS with visually identical wave evolution.
        if (fftReady)
        {
            bool fftInitDirty = FluidWater.TakeFftInitDirty() || !a.FftInitialized;
            if (fftInitDirty || substeps > 0)
            {
                long curUboOff = a.CurrentUboOffset;
                int fftGroups = FluidFftN / FluidFftGroup;
                cl.BeginLabel("fluid fft ocean"u8);
                if (fftInitDirty)
                {
                    cl.SetPipeline(s.FftInitCs!.Pipe);
                    VkFluidBindCompute(cl, s.FftInitCs, s, c, curUboOff, blockBytes, default, s.H0);
                    cl.Dispatch(fftGroups, fftGroups);
                    a.FftInitialized = true;
                }

                cl.SetPipeline(s.FftSpecCs!.Pipe);
                VkFluidBindCompute(cl, s.FftSpecCs, s, c, curUboOff, blockBytes, default, s.H0, s.SpecA);
                cl.Dispatch(fftGroups, fftGroups);

                cl.SetPipeline(s.FftHCs!.Pipe);
                VkFluidBindCompute(cl, s.FftHCs, s, c, curUboOff, blockBytes, default, s.SpecA, s.SpecB);
                cl.Dispatch(1, FluidFftAtlasH);

                cl.SetPipeline(s.FftVCs!.Pipe);
                VkFluidBindCompute(cl, s.FftVCs, s, c, curUboOff, blockBytes, default, s.SpecB, s.SpecA);
                cl.Dispatch(FluidFftN, FluidWater.FftTiles);

                cl.SetPipeline(s.FftPackCs!.Pipe);
                VkFluidBindCompute(cl, s.FftPackCs, s, c, curUboOff, blockBytes, default, s.SpecA, s.OceanC0, s.OceanC0N, s.OceanC1);
                cl.Dispatch(fftGroups, fftGroups);

                cl.ReadImages([s.OceanC0, s.OceanC0N, s.OceanC1]);
                cl.EndLabel();
            }
        }

        // ---- 1b. Solid-Only Top-Down Obstacle Heightmap & Baked 2D Channel Flow (0.00 ms when standing still) ----
        if (commitObs)
            VkFluidCaptureObstacle(vk, cl, s, c, obsOx, obsOy, obsSpan, obsZBot, obsZTop,
                                   obsOpaque, obsSolid, obsTotal, opaqueFmtCount, cutoutFmtCount, waterFmtCount,
                                   a.CurrentUboOffset, blockBytes, log);

        if (a.ObsCaptured && !s.FlowFailed && s.FlowIterCs != null && s.FlowGradCs != null
            && !s.FlowPotA.IsNull && !s.FlowPotB.IsNull && !s.FlowField.IsNull)
        {
            Vector2 rawBias = new(lastFb.River.X, lastFb.River.Y);
            float bLen = rawBias.Length();
            Vector2 curBias = bLen > 1e-3f ? rawBias / bLen : new Vector2(0.70710678f, -0.70710678f);
            if (commitObs || !a.FlowSolved || Vector2.Dot(curBias, a.FlowSolvedBias) < 0.96f)
                VkFluidSolveChannelFlow(cl, s, c, a.CurrentUboOffset, blockBytes, curBias);
        }

        // ---- 1c. Live 128x128 2D Incompressible Navier-Stokes + Vorticity Confinement --------------
        if (nsCleared && !s.NsVelA.IsNull && !s.NsVelB.IsNull && !s.NsPresA.IsNull && !s.NsPresB.IsNull)
            cl.ReadImages([s.NsPing == 0 ? s.NsVelA : s.NsVelB, s.NsPresPing == 0 ? s.NsPresA : s.NsPresB]);

        if (nsWillRun)
        {
            int nsGroups = FluidWater.NsGridSize / FluidSimGroup;
            long nsUboOff = (long)partSlice * stride;
            int sorSweeps = RustHost.FluidWaterNsSorSweeps(FluidWater.QualityTier);
            ImageId vPrev = s.NsPing == 0 ? s.NsVelA : s.NsVelB;
            ImageId vStar = s.NsPing == 0 ? s.NsVelB : s.NsVelA;
            ImageId pPrev = s.NsPresPing == 0 ? s.NsPresA : s.NsPresB;
            ImageId pSeed = s.NsPresPing == 0 ? s.NsPresB : s.NsPresA;

            cl.BeginLabel("fluid navier-stokes"u8);

            // Pass 1: Clipped MacCormack advection + vorticity confinement + forcing -> vStar
            cl.SetPipeline(s.NsAdvCs!.Pipe);
            VkFluidBindCompute(cl, s.NsAdvCs, s, c, nsUboOff, blockBytes, default, vStar, readVel: vPrev);
            cl.Dispatch(nsGroups, nsGroups);
            cl.ReadImages([vStar]);

            // Pass 2: Divergence RHS + symmetric open-neighbor bitmask + warm-started pressure seed
            cl.SetPipeline(s.NsDivCs!.Pipe);
            VkFluidBindCompute(cl, s.NsDivCs, s, c, nsUboOff, blockBytes, default, s.NsDiv, pSeed, readVel: vStar, readPres: pPrev);
            cl.Dispatch(nsGroups, nsGroups);
            s.NsPresPing ^= 1;
            cl.ReadImages([s.NsDiv, pSeed]);

            // Pass 3: Pure Red-Black SOR pressure Poisson half-steps (even count, zero obstacle fetches)
            cl.SetPipeline(s.NsSorCs!.Pipe);
            for (int k = 0; k < sorSweeps * 2; k++)
            {
                ImageId pRd = s.NsPresPing == 0 ? s.NsPresA : s.NsPresB;
                ImageId pWr = s.NsPresPing == 0 ? s.NsPresB : s.NsPresA;
                VkFluidBindCompute(cl, s.NsSorCs, s, c, nsUboOff, blockBytes, default, pWr, readDiv: s.NsDiv, readPres: pRd);
                cl.Dispatch(nsGroups, nsGroups);
                cl.ReadImages([pWr]);
                s.NsPresPing ^= 1;
            }

            // Pass 4: Projection + strict no-penetration + direct curl vorticity from vStar -> vPrev
            ImageId pFinal = s.NsPresPing == 0 ? s.NsPresA : s.NsPresB;
            cl.SetPipeline(s.NsPrjCs!.Pipe);
            VkFluidBindCompute(cl, s.NsPrjCs, s, c, nsUboOff, blockBytes, default, vPrev, readVel: vStar, readDiv: s.NsDiv, readPres: pFinal);
            cl.Dispatch(nsGroups, nsGroups);
            cl.ReadImages([vPrev]);

            a.NsReady = true;
            cl.EndLabel();
        }

        // ---- 2. Layered Interactive Ripple & Wake Sim ----------------------------------------------
        if (simCleared)
            cl.ReadImages([s.SimPing == 0 ? s.SimA : s.SimB]);

        int dispatchSubsteps = substeps > 0 ? substeps : (simCleared ? 1 : 0);
        if (dispatchSubsteps > 0 && s.RipCs != null)
        {
            cl.BeginLabel("fluid ripples"u8);
            int groups = (gridSize + FluidSimGroup - 1) / FluidSimGroup;
            for (int k = 0; k < dispatchSubsteps; k++)
            {
                ImageId readH = s.SimPing == 0 ? s.SimA : s.SimB;
                ImageId writeH = s.SimPing == 0 ? s.SimB : s.SimA;
                long uboOff = (long)(substeps > 0 ? k : 0) * stride;

                cl.SetPipeline(s.RipCs.Pipe);
                VkFluidBindCompute(cl, s.RipCs, s, c, uboOff, blockBytes, readH, writeH);
                cl.Dispatch(groups, groups);
                cl.ReadImages([writeH]);

                s.SimPing ^= 1;
            }
            cl.EndLabel();
        }

        // ---- 2b. Wave-Spillage & Overflow Ground Wetness Clipmap (60 s drying) ---------------------
        if (wetCleared && !s.GroundWetA.IsNull && !s.GroundWetB.IsNull)
            cl.ReadImages([s.WetPing == 0 ? s.GroundWetA : s.GroundWetB]);

        if ((dispatchSubsteps > 0 || wetCleared || !a.GroundWetReady) && !s.WetFailed && s.WetCs != null
            && !s.GroundWetA.IsNull && !s.GroundWetB.IsNull)
        {
            cl.BeginLabel("fluid ground wet"u8);
            int wetGroups = (gridSize + FluidSimGroup - 1) / FluidSimGroup;
            ImageId readWet = s.WetPing == 0 ? s.GroundWetA : s.GroundWetB;
            ImageId writeWet = s.WetPing == 0 ? s.GroundWetB : s.GroundWetA;
            ImageId curSim = s.SimPing == 0 ? s.SimA : s.SimB;
            cl.SetPipeline(s.WetCs.Pipe);
            VkFluidBindCompute(cl, s.WetCs, s, c, (long)partSlice * stride, blockBytes, curSim, writeWet, readWet: readWet);
            cl.Dispatch(wetGroups, wetGroups);
            s.WetPing ^= 1;
            a.GroundWetReady = true;
            cl.EndLabel();
        }

        // ---- 3. GPU Ballistic Splash Particles -----------------------------------------------------
        if (FluidWater.SplashesActive && s.PartCs != null && !s.PartsBuf.IsNull && !s.CmdBuf.IsNull
            && !s.GroundWetA.IsNull && !s.GroundWetB.IsNull)
        {
            cl.BeginLabel("fluid particles cs"u8);
            // Reset only the 16-byte VkDrawIndirectCommand header so uFlSpawnCursor at offset 16 persists across frames.
            ReadOnlySpan<uint> drawHdr = [4u, 0u, 0u, 0u];
            cl.UpdateBuffer(s.CmdBuf, 0, MemoryMarshal.AsBytes(drawHdr));
            int partCap = Math.Clamp(FluidWater.ParticleCap, 0, FluidWater.MaxParticles);
            if (partCap > 0)
            {
                ImageId curH = s.SimPing == 0 ? s.SimA : s.SimB;
                ImageId curWet = s.WetPing == 0 ? s.GroundWetA : s.GroundWetB;
                cl.SetPipeline(s.PartCs.Pipe);
                VkFluidBindCompute(cl, s.PartCs, s, c, (long)partSlice * stride, blockBytes, curH, curWet);
                cl.Dispatch((partCap + FluidPartGroup - 1) / FluidPartGroup);
            }
            cl.EndLabel();
        }

        Span<ImageId> readFinal = stackalloc ImageId[8];
        int nRead = 0;
        readFinal[nRead++] = s.SimPing == 0 ? s.SimA : s.SimB;
        if (!s.GroundWetA.IsNull && !s.GroundWetB.IsNull)
            readFinal[nRead++] = s.WetPing == 0 ? s.GroundWetA : s.GroundWetB;
        if (fftReady)
        {
            readFinal[nRead++] = s.OceanC0;
            readFinal[nRead++] = s.OceanC0N;
            readFinal[nRead++] = s.OceanC1;
        }
        if (a.ObsCaptured && !s.Obstacle.IsNull)
            readFinal[nRead++] = s.Obstacle;
        if (a.FlowSolved && !s.FlowField.IsNull)
            readFinal[nRead++] = s.FlowField;
        if (a.NsReady && !s.NsVelA.IsNull && !s.NsVelB.IsNull)
            readFinal[nRead++] = s.NsPing == 0 ? s.NsVelA : s.NsVelB;
        cl.ReadImages(readFinal[..nRead]);

        VkFluidDispatchBobProbes(vk, cl, s, c, (long)partSlice * stride, blockBytes);

        if (!s.Logged)
        {
            s.Logged = true;
            log.Always($"AlloyRenderer: Vulkan fluid water is LIVE -- dual-cascade {FluidFftN}x{FluidFftN} FFT ocean, "
                     + $"{gridSize}x{gridSize} ripple clipmap, {a.SubdivVertCount} subdivided water verts ({a.SubdivRunCount} run(s), edge {a.SubdivMaxEdge:F2}m)"
                     + (a.ObsCaptured ? $", {s.ObsSize}x{s.ObsSize} obstacle heightmap" : "")
                     + (a.NsReady ? $", {FluidWater.NsGridSize}x{FluidWater.NsGridSize} NS vorticity velocity" : "")
                     + (FluidWater.SplashesActive ? $", up to {FluidWater.ParticleCap} GPU splash particles" : ""));
        }
    }

    /// <summary>Queue a non-blocking GPU 5-point wave-height/slope probe dispatch for active swimming creatures
    /// and floating placeables, reading results back via a 4-slot async ring.</summary>
    private static void VkFluidDispatchBobProbes(VkBackend vk, CommandList cl, VkFluidWaterState s, VkColourState c,
                                                 long uboOffset, int uboBytes)
    {
        if (!FluidWater.BuoyancyActive || s.BobFailed || s.BobCs == null || FluidWater.BuoyancyProbeCount <= 0)
            return;
        if (s.BobInBuf.IsNull)
            s.BobInBuf = vk.CreateBuffer(new BufferDesc((long)FluidBobReadSlots * FluidBobSlotBytes,
                                                        BufferUse.Storage, MemoryKind.Upload, "vk fluid bob in"));
        if (s.BobDevBuf.IsNull)
            s.BobDevBuf = vk.CreateBuffer(new BufferDesc(FluidBobSlotBytes,
                                                         BufferUse.Storage | BufferUse.CopySrc, MemoryKind.Device, "vk fluid bob dev"));
        if (s.BobReadBuf.IsNull)
            s.BobReadBuf = vk.CreateBuffer(new BufferDesc((long)FluidBobReadSlots * FluidBobSlotBytes,
                                                          BufferUse.CopyDst, MemoryKind.Readback, "vk fluid bob readback"));
        if (s.BobInBuf.IsNull || s.BobDevBuf.IsNull || s.BobReadBuf.IsNull)
            return;

        int slot = s.BobCursor;
        if (s.BobPending[slot]) return;

        int idBase = slot * FluidWater.MaxBuoyancyObjects;
        int n = FluidWater.PackBuoyancyProbes(
            s.BobSlotIds.AsSpan(idBase, FluidWater.MaxBuoyancyObjects),
            s.BobReqScratch.AsSpan(0, FluidWater.MaxBuoyancyObjects));
        if (n <= 0) return;

        s.BobCursor = (slot + 1) & (FluidBobReadSlots - 1);
        s.BobPending[slot] = true;
        s.BobSlotCount[slot] = n;
        if (n < FluidWater.MaxBuoyancyObjects)
            Array.Clear(s.BobReqScratch, n, FluidWater.MaxBuoyancyObjects - n);

        long slotOff = (long)slot * FluidBobSlotBytes;
        s.BobBindOff = slotOff;
        cl.UpdateBuffer(s.BobInBuf, slotOff, MemoryMarshal.AsBytes(s.BobReqScratch.AsSpan(0, FluidWater.MaxBuoyancyObjects)));

        ImageId curSim = s.SimPing == 0 ? s.SimA : s.SimB;
        cl.BeginLabel("fluid buoyancy probes"u8);
        cl.SetPipeline(s.BobCs.Pipe);
        VkFluidBindCompute(cl, s.BobCs, s, c, uboOffset, uboBytes, curSim, default);
        cl.Dispatch((n + FluidBobGroup - 1) / FluidBobGroup);
        cl.CopyBuffer(new CopyBufferCmd(s.BobDevBuf, 0, s.BobReadBuf, slotOff, (long)n * 16L));
        cl.WhenDone(VkFluidBobLanded, (s.BobEpoch << 2) | slot);
        cl.EndLabel();
    }

    private static void OnVkFluidBobLanded(int arg, bool ran)
    {
        VkFluidWaterState s = _vkFluid;
        int slot = arg & (FluidBobReadSlots - 1);
        int epoch = arg >> 2;
        s.BobPending[slot] = false;
        if (epoch != s.BobEpoch || !ran || s.Dev == null || s.BobReadBuf.IsNull) return;
        int n = s.BobSlotCount[slot];
        if ((uint)n == 0u || n > FluidWater.MaxBuoyancyObjects) return;
        Span<Vector4> dst = s.BobReadScratch.AsSpan(0, n);
        if (!s.Dev.ReadMapped(s.BobReadBuf, (long)slot * FluidBobSlotBytes, MemoryMarshal.AsBytes(dst)))
            return;
        FluidWater.ApplyBuoyancySamples(s.BobSlotIds.AsSpan(slot * FluidWater.MaxBuoyancyObjects, n), dst);
    }

    /// <summary>Reversed-depth top-down orthographic VP mapping <c>[ox, ox+span]</c> and <c>[oy, oy+span]</c> to
    /// Vulkan NDC <c>[-1, 1]</c> (matching <c>CxFluidUv</c> without Y flip) and <c>[zBot, zTop]</c> to <c>[0, 1]</c>
    /// so <see cref="WorldDepth.Clear"/> (<c>0</c>) and <see cref="WorldDepth.NearerOrEqual"/> keep the highest solid surface.</summary>
    private static Matrix4x4 MakeObsOrthoVp(float ox, float oy, float span, float zBot, float zTop)
    {
        float safeSpan = MathF.Max(span, 0.1f);
        float sXY = 2f / safeSpan;
        float dz = MathF.Max(zTop - zBot, 0.1f);
        return new Matrix4x4(
            sXY, 0f, 0f, 0f,
            0f, sXY, 0f, 0f,
            0f, 0f, 1f / dz, 0f,
            -(2f * ox / safeSpan + 1f), -(2f * oy / safeSpan + 1f), -zBot / dz, 1f);
    }

    /// <summary>Commit true 3D waterline obstacles: (1) authored water elevations into <c>s.WaterDep</c>,
    /// (2) waterline-clipped, alpha-tested solid seabed and low shores into <c>s.SolidDep</c> (discarding overhead
    /// overhangs like bowsprits, sails, yardarms, bridge decks, pier planks, canopies, and roofs), (3) upload the
    /// prepared 3D waterline wall slice <c>s.WallSliceBytes</c> into <c>s.WallSlice</c>, and (4) <c>cx_flobs_cs</c>
    /// to bake <c>s.Obstacle</c>.</summary>
    private static void VkFluidCaptureObstacle(VkBackend vk, CommandList cl, VkFluidWaterState s, VkColourState c,
                                               float obsOx, float obsOy, float obsSpan, float obsZBot, float obsZTop,
                                               int nOpaque, int nSolid, int nTotal,
                                               ReadOnlySpan<int> opaqueFmtCount, ReadOnlySpan<int> cutoutFmtCount,
                                               ReadOnlySpan<int> waterFmtCount,
                                               long curUboOff, int blockBytes, ExtenderLog log)
    {
        if (s.ObsCs == null || s.SolidDep.IsNull || s.WaterDep.IsNull || s.WallSlice.IsNull || s.Obstacle.IsNull || MeshArena.VkEbo.IsNull) return;
        if (c.Progs[(int)VkPrograms.Id.Depth] is not { } depthProg) return;
        int obsSize = s.ObsSize;
        if (obsSize <= 0) return;

        if (s.ObsDepthProg != depthProg)
        {
            for (int f = 0; f < s.ObsPipes.Length; f++)
            {
                vk.Destroy(s.ObsPipes[f]);
                s.ObsPipes[f] = default;
            }
            s.ObsDepthProg = depthProg;
        }
        if (s.ObsSolidProg == null && !s.ObsSolidFailed)
        {
            s.ObsSolidProg = VkBuild(vk, VkPrograms.Id.FluidObs, log);
            if (s.ObsSolidProg == null)
            {
                s.ObsSolidFailed = true;
                log.Always("AlloyRenderer: vk fluid obstacle waterline depth stage did not build (logged above) -- using plain opaque depth fallback");
            }
            else
            {
                for (int f = 0; f < s.ObsSolidPipes.Length; f++)
                {
                    vk.Destroy(s.ObsSolidPipes[f]);
                    s.ObsSolidPipes[f] = default;
                }
            }
        }

        bool drawOk = false;
        Span<int> opaqueFmtStart = stackalloc int[MeshArena.Formats];
        Span<int> cutoutFmtStart = stackalloc int[MeshArena.Formats];
        Span<int> waterFmtStart = stackalloc int[MeshArena.Formats];
        if (nTotal > 0)
        {
            if (s.ObsOrderSlot.Length < nTotal)
            {
                int cap = Math.Max(64, nTotal);
                s.ObsOrderSlot = new int[cap];
                s.ObsOrderCount = new int[cap];
                s.ObsOrderFirst = new int[cap];
                s.ObsOrderBase = new int[cap];
            }
            Span<int> opaqueCursor = stackalloc int[MeshArena.Formats];
            Span<int> cutoutCursor = stackalloc int[MeshArena.Formats];
            Span<int> waterCursor = stackalloc int[MeshArena.Formats];
            int total = 0;
            for (int f = 0; f < MeshArena.Formats; f++) { opaqueFmtStart[f] = opaqueCursor[f] = total; total += opaqueFmtCount[f]; }
            for (int i = 0; i < nOpaque; i++)
            {
                int dst = opaqueCursor[s.ObsFmt[i]]++;
                s.ObsOrderSlot[dst] = s.ObsSlotList[i];
                s.ObsOrderCount[dst] = s.ObsCount[i];
                s.ObsOrderFirst[dst] = s.ObsFirst[i];
                s.ObsOrderBase[dst] = s.ObsBase[i];
            }
            for (int f = 0; f < MeshArena.Formats; f++) { cutoutFmtStart[f] = cutoutCursor[f] = total; total += cutoutFmtCount[f]; }
            for (int i = nOpaque; i < nSolid; i++)
            {
                int dst = cutoutCursor[s.ObsFmt[i]]++;
                s.ObsOrderSlot[dst] = s.ObsSlotList[i];
                s.ObsOrderCount[dst] = s.ObsCount[i];
                s.ObsOrderFirst[dst] = s.ObsFirst[i];
                s.ObsOrderBase[dst] = s.ObsBase[i];
            }
            for (int f = 0; f < MeshArena.Formats; f++) { waterFmtStart[f] = waterCursor[f] = total; total += waterFmtCount[f]; }
            for (int i = nSolid; i < nTotal; i++)
            {
                int dst = waterCursor[s.ObsFmt[i]]++;
                s.ObsOrderSlot[dst] = s.ObsSlotList[i];
                s.ObsOrderCount[dst] = s.ObsCount[i];
                s.ObsOrderFirst[dst] = s.ObsFirst[i];
                s.ObsOrderBase[dst] = s.ObsBase[i];
            }
            drawOk = HeldBuffer.Doubled(vk, ref s.ObsSlots, ref s.ObsSlotCap, (long)nTotal * sizeof(int),
                                        BufferUse.Storage, MemoryKind.Upload, "vk fluid obs slots");
            if (drawOk)
                cl.UpdateBuffer(s.ObsSlots, 0, MemoryMarshal.AsBytes(s.ObsOrderSlot.AsSpan(0, nTotal)));
        }

        CommandList side = s.ObsSide ??= new CommandList("vulkan fluid obs", FluidObsArenaBytes, log);
        Matrix4x4 vp = MakeObsOrthoVp(obsOx, obsOy, obsSpan, obsZBot, obsZTop);
        int* viewport = stackalloc int[4] { 0, 0, obsSize, obsSize };
        bool retryNextFrame = !drawOk && nTotal > 0;

        cl.BeginLabel("fluid obstacle"u8);
        // 1. Capture water elevations FIRST so cx_flobs_f knows local waterZ at every texel.
        retryNextFrame |= VkFluidFlushObsWaterDepth(vk, cl, side, s, c, depthProg, in vp, viewport, obsSize,
                                                    drawOk && nTotal > nSolid, waterFmtStart, waterFmtCount, s.WaterDep);
        cl.ReadImages([s.WaterDep]);

        // 2. Capture waterline-clipped & alpha-tested solid seabed and low shores (overhead overhangs discarded).
        bool useWaterlineSolid = s.ObsSolidProg != null;
        VkProg solidProg = useWaterlineSolid ? s.ObsSolidProg! : depthProg;
        PipelineId[] solidPipes = useWaterlineSolid ? s.ObsSolidPipes : s.ObsPipes;
        retryNextFrame |= VkFluidFlushObsSolidDepth(vk, cl, side, s, c, solidProg, solidPipes, in vp, viewport, obsSize,
                                                    drawOk && nOpaque > 0, opaqueFmtStart, opaqueFmtCount,
                                                    drawOk && useWaterlineSolid && nSolid > nOpaque, cutoutFmtStart, cutoutFmtCount,
                                                    s.SolidDep);

        // 3. Upload the prepared 3D waterline wall slice mask into s.WallSlice.
        if (!vk.Upload(s.WallSlice, 0, 0, s.WallSliceBytes))
            retryNextFrame = true;

        cl.ReadImages([s.SolidDep, s.WaterDep, s.WallSlice]);

        // 4. Bake 512x512 RGBA16F obstacle/fetch map from SolidDep + WaterDep + WallSlice.
        int obsGroups = (obsSize + FluidObsGroup - 1) / FluidObsGroup;
        cl.SetPipeline(s.ObsCs.Pipe);
        VkFluidBindCompute(cl, s.ObsCs, s, c, curUboOff, blockBytes, default, s.Obstacle);
        cl.Dispatch(obsGroups, obsGroups);
        cl.ReadImages([s.Obstacle]);
        ref VkFluidArea a = ref s.Area.Current;
        a.ObsCaptured = true;
        float safeSpan = MathF.Max(obsSpan, 0.1f);
        a.CapturedObsBounds = new Vector4(obsOx, obsOy, safeSpan, 1f / safeSpan);

        // 5. Wet-only screened-Poisson wave diffraction over openness (erases angular corner shadows
        //    and lets open-harbor swells diffract smoothly into docked boat slips without wall leaks).
        if (!s.ObsDiffFailed && s.ObsDiffCs != null && s.ObsApplyCs != null
            && !s.FlowPotA.IsNull && !s.FlowPotB.IsNull)
            VkFluidDiffuseOpenness(cl, s, c, curUboOff, blockBytes, obsGroups);

        cl.EndLabel();

        FluidWater.SetObstacleReady(true);
        if (retryNextFrame)
            FluidWater.MarkObstacleDirty();
    }

    /// <summary>Diffuse wet-only basin openness via Red-Black SOR on <c>FlowPotA/B</c> (128x128 RG32F) and
    /// upsample with line-of-sight wall checks back into <c>s.Obstacle.b</c> (runs only on obstacle capture).</summary>
    private static void VkFluidDiffuseOpenness(CommandList cl, VkFluidWaterState s, VkColourState c,
                                               long uboOffset, int uboBytes, int obsGroups)
    {
        int sweeps = RustHost.FluidWaterOpennessDiffSweeps(FluidWater.FlowFieldSize);
        int passes = sweeps * 2 + 1;
        int diffGroups = FluidWater.FlowFieldSize / 16;

        cl.ClearImage(s.FlowPotA);
        cl.ReadImages([s.FlowPotA]);

        cl.SetPipeline(s.ObsDiffCs!.Pipe);
        for (int k = 0; k < passes; k++)
        {
            ImageId rd = (k & 1) == 0 ? s.FlowPotA : s.FlowPotB;
            ImageId wr = (k & 1) == 0 ? s.FlowPotB : s.FlowPotA;
            VkFluidBindCompute(cl, s.ObsDiffCs, s, c, uboOffset, uboBytes, default, wr, readFlow: rd);
            cl.Dispatch(diffGroups, diffGroups);
            cl.ReadImages([wr]);
        }

        cl.SetPipeline(s.ObsApplyCs!.Pipe);
        VkFluidBindCompute(cl, s.ObsApplyCs, s, c, uboOffset, uboBytes, default, s.Obstacle, readFlow: s.FlowPotB);
        cl.Dispatch(obsGroups, obsGroups);
        cl.ReadImages([s.Obstacle]);
    }

    // Conservative world bounds for the Rust waterline rasterizer only.
    // The full obstacle depth pass still gets every original draw. Include its
    // 0.50 m band padding and 0.02 m slice height, rounding outwards on all axes.
    internal static bool MaySliceWater(Vector3 lo, Vector3 hi, in Matrix4x4 world,
                                       ReadOnlySpan<CxFluidWaterSliceBand> bands)
    {
        if (bands.IsEmpty || lo.X > hi.X || lo.Y > hi.Y || lo.Z > hi.Z) return true;
        Vector3 x = new(world.M11, world.M12, world.M13);
        Vector3 y = new(world.M21, world.M22, world.M23);
        Vector3 z = new(world.M31, world.M32, world.M33);
        Vector3 t = world.Translation;
        Vector3 min = Vector3.Min(x * lo.X, x * hi.X) + Vector3.Min(y * lo.Y, y * hi.Y)
                    + Vector3.Min(z * lo.Z, z * hi.Z) + t;
        Vector3 max = Vector3.Max(x * lo.X, x * hi.X) + Vector3.Max(y * lo.Y, y * hi.Y)
                    + Vector3.Max(z * lo.Z, z * hi.Z) + t;
        Vector3 extent = Vector3.Max(Vector3.Abs(lo), Vector3.Abs(hi));
        Vector3 margin = (Vector3.Abs(x) * extent.X + Vector3.Abs(y) * extent.Y
                        + Vector3.Abs(z) * extent.Z + Vector3.Abs(t)) * 0.000002f + new Vector3(0.001f);
        min -= margin;
        max += margin;
        if (!float.IsFinite(min.X + min.Y + min.Z + max.X + max.Y + max.Z)) return true;
        foreach (ref readonly var b in bands)
        {
            float slice = b.WaterZ + 0.02f;
            if (min.Z > slice || max.Z < slice || max.X < b.MinX - 0.50f || min.X > b.MaxX + 0.50f
                || max.Y < b.MinY - 0.50f || min.Y > b.MaxY + 0.50f) continue;
            return true;
        }
        return false;
    }

    private struct SliceWork
    {
        public int Range;
        public int Part;
    }

    private sealed class SliceWorkComparer : IComparer<SliceWork>
    {
        public static readonly SliceWorkComparer Instance = new();
        public int Compare(SliceWork a, SliceWork b) => a.Range.CompareTo(b.Range);
    }

    private static void EnsureSegCap(ref CxFluidWaterWallSegment[] pool, int needed)
    {
        if (pool.Length >= needed) return;
        int cap = Math.Max(256, pool.Length * 2);
        while (cap < needed) cap *= 2;
        Array.Resize(ref pool, cap);
    }

    /// <summary>Merge all horizontal area water boxes into distinct area-wide elevation bands (within 0.15 m Z tolerance)
    /// and compute a deterministic signature so the two-level static waterline segment cache stays valid across clipmap recenters.</summary>
    private static int BuildAreaWaterSliceBands(VkFluidWaterState s, out ulong bandsHash)
    {
        const int MaxBands = 32;
        if (s.AreaWaterBands.Length < MaxBands)
            s.AreaWaterBands = new CxFluidWaterSliceBand[MaxBands];
        int count = 0;
        int boxN = s.Area.Current.WaterBoxCount;
        FluidWaterBox[] boxes = s.WaterBoxScratch;
        for (int i = 0; i < boxN && i < boxes.Length; i++)
        {
            ref readonly FluidWaterBox b = ref boxes[i];
            if (!float.IsFinite(b.MinX + b.MaxX + b.MinY + b.MaxY + b.WaterZ)) continue;
            int merged = -1;
            for (int k = 0; k < count; k++)
            {
                if (MathF.Abs(s.AreaWaterBands[k].WaterZ - b.WaterZ) <= 0.15f)
                {
                    merged = k;
                    break;
                }
            }
            if (merged >= 0)
            {
                ref CxFluidWaterSliceBand dst = ref s.AreaWaterBands[merged];
                if (b.MinX < dst.MinX) dst.MinX = b.MinX;
                if (b.MaxX > dst.MaxX) dst.MaxX = b.MaxX;
                if (b.MinY < dst.MinY) dst.MinY = b.MinY;
                if (b.MaxY > dst.MaxY) dst.MaxY = b.MaxY;
            }
            else if (count < MaxBands)
            {
                s.AreaWaterBands[count++] = new CxFluidWaterSliceBand
                {
                    MinX = b.MinX,
                    MaxX = b.MaxX,
                    MinY = b.MinY,
                    MaxY = b.MaxY,
                    WaterZ = b.WaterZ,
                };
            }
        }
        if (count == 0)
        {
            s.AreaWaterBands[0] = new CxFluidWaterSliceBand
            {
                MinX = -1e5f,
                MaxX = 1e5f,
                MinY = -1e5f,
                MaxY = 1e5f,
                WaterZ = FluidWater.ReferenceWaterZ,
            };
            count = 1;
        }
        ulong h = FluidSigMix(14695981039346656037UL, (uint)count);
        for (int k = 0; k < count; k++)
        {
            ref readonly CxFluidWaterSliceBand b = ref s.AreaWaterBands[k];
            h = FluidSigMix(h, (uint)(int)MathF.Round(b.WaterZ * 1000f));
            h = FluidSigMix(h, (uint)(int)MathF.Round(Math.Clamp(b.MinX, -1e5f, 1e5f) * 10f));
            h = FluidSigMix(h, (uint)(int)MathF.Round(Math.Clamp(b.MaxX, -1e5f, 1e5f) * 10f));
            h = FluidSigMix(h, (uint)(int)MathF.Round(Math.Clamp(b.MinY, -1e5f, 1e5f) * 10f));
            h = FluidSigMix(h, (uint)(int)MathF.Round(Math.Clamp(b.MaxY, -1e5f, 1e5f) * 10f));
        }
        bandsHash = h;
        return count;
    }

    /// <summary>Ensure the two-level waterline segment cache matches the current area geometry and water bands.</summary>
    private static void VkFluidEnsureWallCache(VkFluidWaterState s, ulong bandsHash)
    {
        ref VkFluidArea a = ref s.Area.Current;
        ulong sig = FluidSigMix(14695981039346656037UL, a.SubdivSig);
        sig = FluidSigMix(sig, bandsHash);
        sig = FluidSigMix(sig, (uint)StaticDbSetGen);
        sig = FluidSigMix(sig, (uint)StaticBoxGen);
        if (sig == 0) sig = 1;
        if (a.WallCacheSig == sig) return;
        VkFluidClearWallCaches(s);
        a.WallCacheSig = sig;
    }

    /// <summary>Prepare <c>s.WallSliceBytes</c> for the current obstacle window using a two-level area segment cache:
    /// Level 1 deduplicates upright local mesh slices by <c>(range, rangeSig, localZMm, m10Mm)</c>, and Level 2 caches
    /// static parts' world 2D waterline segments per area so subsequent clipmap recenters only call
    /// <see cref="RustHost.FluidWaterRasterizeSegments"/>. When <paramref name="useBudget"/> is true, cold static
    /// extraction pauses after <see cref="FluidWallColdBudgetMs"/> and sets <paramref name="complete"/> false so the
    /// live obstacle map stays active with zero frame hitch until the cold queue drains.</summary>
    private static void VkFluidPrepareWallSlice(VkFluidWaterState s, int nSolid,
                                                float obsOx, float obsOy, float obsSpan, int obsSize,
                                                bool useBudget, out bool complete)
    {
        complete = true;
        int needBytes = obsSize * obsSize;
        int bandCount = BuildAreaWaterSliceBands(s, out ulong bandsHash);
        VkFluidEnsureWallCache(s, bandsHash);

        if (bandCount <= 0 || nSolid <= 0)
        {
            if (s.WallSliceBytes.Length != needBytes) s.WallSliceBytes = new byte[needBytes];
            else Array.Clear(s.WallSliceBytes);
            return;
        }

        ReadOnlySpan<CxFluidWaterSliceBand> bands = s.AreaWaterBands.AsSpan(0, bandCount);
        float bandMinZ = float.MaxValue, bandMaxZ = float.MinValue;
        for (int b = 0; b < bandCount; b++)
        {
            if (bands[b].WaterZ < bandMinZ) bandMinZ = bands[b].WaterZ;
            if (bands[b].WaterZ > bandMaxZ) bandMaxZ = bands[b].WaterZ;
        }
        float zLo = bandMinZ - 0.10f;
        float zHi = bandMaxZ + 0.15f;

        int warmN = 0, coldN = 0, dynN = 0;
        for (int i = 0; i < nSolid; i++)
        {
            if (s.ObsSliceEligible[i] == 0) continue;
            int slot = s.ObsSlotList[i];
            int part = _oDbPart[slot];
            if (!SceneDb.Parts.LiveAt(part)) continue;
            if (s.ObsStaticRigid[i] != 0 && s.WorldPartMap.TryGetValue(part, out SegSlice cachedSlice))
            {
                if (cachedSlice.Count > 0)
                {
                    if (warmN >= s.WarmSliceScratch.Length)
                        Array.Resize(ref s.WarmSliceScratch, Math.Max(64, s.WarmSliceScratch.Length * 2));
                    s.WarmSliceScratch[warmN++] = cachedSlice;
                }
                continue;
            }
            ref readonly Matrix4x4 pw = ref SceneDb.PartWorld[part];
            int recipe = _oDbRecipe[slot];
            if (VkFluidTryPartWorldSphere(recipe, in pw, out Vector3 center, out float rad)
                && (center.Z + rad < zLo || center.Z - rad > zHi))
            {
                if (s.ObsStaticRigid[i] != 0) s.WorldPartMap[part] = default;
                continue;
            }
            int range = DrawRecipe.Range(recipe);
            if (range <= 0) continue;
            bool rigid = (DrawRecipe.Flags(recipe) & (RecipeFlag.Dangly | RecipeFlag.AnimMesh | RecipeFlag.Skinned)) == 0;
            if (rigid && MeshArena.Bounds(range, out Vector3 lo, out Vector3 hi, out _, out _)
                && !MaySliceWater(lo, hi, in pw, bands))
            {
                if (s.ObsStaticRigid[i] != 0) s.WorldPartMap[part] = default;
                continue;
            }
            if (s.ObsStaticRigid[i] != 0)
            {
                if (coldN >= s.SliceWorkScratch.Length)
                    Array.Resize(ref s.SliceWorkScratch, Math.Max(64, s.SliceWorkScratch.Length * 2));
                s.SliceWorkScratch[coldN++] = new SliceWork { Range = range, Part = part };
            }
            else
            {
                if (dynN >= s.DynSliceScratch.Length)
                    Array.Resize(ref s.DynSliceScratch, Math.Max(32, s.DynSliceScratch.Length * 2));
                s.DynSliceScratch[dynN++] = new SliceWork { Range = range, Part = part };
            }
        }

        if (coldN > 0)
        {
            if (coldN > 1)
                Array.Sort(s.SliceWorkScratch, 0, coldN, SliceWorkComparer.Instance);

            long deadlineTicks = useBudget
                ? Stopwatch.GetTimestamp() + Math.Max(1L, (long)(Stopwatch.Frequency * (FluidWallColdBudgetMs / 1000.0)))
                : long.MaxValue;
            int lastRange = -1;
            bool rangeOk = false;
            int sf = 0, vc = 0, ic = 0;
            ref VkFluidArea a = ref s.Area.Current;

            for (int i = 0; i < coldN; i++)
            {
                if (useBudget && i > 0 && Stopwatch.GetTimestamp() >= deadlineTicks)
                {
                    complete = false;
                    break;
                }
                int range = s.SliceWorkScratch[i].Range;
                int part = s.SliceWorkScratch[i].Part;
                ref readonly Matrix4x4 pw = ref SceneDb.PartWorld[part];
                ulong rangeSig = MeshArena.SigOf(range);
                int worldStart = a.WorldSegUsed;
                bool partExtracted = true;

                bool upright = pw.M13 == 0f && pw.M23 == 0f && pw.M33 > 1e-4f && pw.M33 < 1e4f
                            && float.IsFinite(pw.M33) && float.IsFinite(pw.M43);
                if (upright)
                {
                    bool hasBounds = MeshArena.Bounds(range, out Vector3 bLo, out Vector3 bHi, out _, out _);
                    int m10Mm = (int)MathF.Round(pw.M33 * 1000f);
                    for (int b = 0; b < bandCount; b++)
                    {
                        ref readonly CxFluidWaterSliceBand band = ref bands[b];
                        if (hasBounds && !MaySliceWater(bLo, bHi, in pw, bands.Slice(b, 1)))
                            continue;
                        float zSlice = band.WaterZ + 0.02f;
                        float localZSlice = (zSlice - pw.M43) / pw.M33;
                        float localWaterZ = (band.WaterZ - pw.M43) / pw.M33;
                        if (!float.IsFinite(localZSlice) || !float.IsFinite(localWaterZ)
                            || MathF.Abs(localZSlice) > 1e4f)
                        {
                            partExtracted = false;
                            break;
                        }
                        var key = new LocalSliceKey(range, rangeSig, (int)MathF.Round(localZSlice * 1000f), m10Mm);
                        if (!s.LocalSegMap.TryGetValue(key, out SegSlice localSlice))
                        {
                            if (range != lastRange)
                            {
                                lastRange = range;
                                rangeOk = MeshArena.CopyRangeMirror(range, ref s.MirrorVertScratch, out sf, out vc,
                                                                    ref s.MirrorIdxScratch, out ic, coarsestLod: true, positionsOnly: true);
                            }
                            if (!rangeOk)
                            {
                                partExtracted = false;
                                break;
                            }
                            int maxLocal = Math.Max(64, ic / 3);
                            EnsureSegCap(ref s.SegExtractScratch, maxLocal);
                            int nLoc = RustHost.FluidWaterExtractLocalSegments(
                                s.MirrorVertScratch.AsSpan(0, vc * sf), sf, vc,
                                s.MirrorIdxScratch.AsSpan(0, ic),
                                localZSlice, localWaterZ, pw.M33,
                                s.SegExtractScratch.AsSpan(0, maxLocal));
                            if (nLoc > 0)
                            {
                                int locStart = a.LocalSegUsed;
                                EnsureSegCap(ref s.LocalSegPool, locStart + nLoc);
                                s.SegExtractScratch.AsSpan(0, nLoc).CopyTo(s.LocalSegPool.AsSpan(locStart, nLoc));
                                a.LocalSegUsed = locStart + nLoc;
                                localSlice = new SegSlice(locStart, nLoc);
                            }
                            else
                            {
                                localSlice = default;
                            }
                            s.LocalSegMap[key] = localSlice;
                        }
                        if (localSlice.Count > 0)
                        {
                            EnsureSegCap(ref s.WorldSegPool, a.WorldSegUsed + localSlice.Count);
                            int nWld = RustHost.FluidWaterTransformLocalSegments(
                                s.LocalSegPool.AsSpan(localSlice.Start, localSlice.Count),
                                in pw, localZSlice, in band,
                                s.WorldSegPool.AsSpan(a.WorldSegUsed, localSlice.Count));
                            a.WorldSegUsed += nWld;
                        }
                    }
                }
                else
                {
                    if (range != lastRange)
                    {
                        lastRange = range;
                        rangeOk = MeshArena.CopyRangeMirror(range, ref s.MirrorVertScratch, out sf, out vc,
                                                            ref s.MirrorIdxScratch, out ic, coarsestLod: true, positionsOnly: true);
                    }
                    if (!rangeOk)
                    {
                        partExtracted = false;
                    }
                    else
                    {
                        int maxWorld = Math.Max(64, (ic / 3) * bandCount);
                        EnsureSegCap(ref s.SegExtractScratch, maxWorld);
                        int nWld = RustHost.FluidWaterExtractWorldSegments(
                            s.MirrorVertScratch.AsSpan(0, vc * sf), sf, vc,
                            s.MirrorIdxScratch.AsSpan(0, ic), in pw, bands,
                            s.SegExtractScratch.AsSpan(0, maxWorld));
                        if (nWld > 0)
                        {
                            EnsureSegCap(ref s.WorldSegPool, a.WorldSegUsed + nWld);
                            s.SegExtractScratch.AsSpan(0, nWld).CopyTo(s.WorldSegPool.AsSpan(a.WorldSegUsed, nWld));
                            a.WorldSegUsed += nWld;
                        }
                    }
                }

                if (!partExtracted) continue;
                var partSlice = new SegSlice(worldStart, a.WorldSegUsed - worldStart);
                s.WorldPartMap[part] = partSlice;
                if (partSlice.Count > 0)
                {
                    if (warmN >= s.WarmSliceScratch.Length)
                        Array.Resize(ref s.WarmSliceScratch, Math.Max(64, s.WarmSliceScratch.Length * 2));
                    s.WarmSliceScratch[warmN++] = partSlice;
                }
            }
        }

        if (!complete) return;

        if (s.WallSliceBytes.Length != needBytes)
            s.WallSliceBytes = new byte[needBytes];
        else
            Array.Clear(s.WallSliceBytes);

        for (int w = 0; w < warmN; w++)
        {
            SegSlice sl = s.WarmSliceScratch[w];
            RustHost.FluidWaterRasterizeSegments(
                s.WorldSegPool.AsSpan(sl.Start, sl.Count),
                obsOx, obsOy, obsSpan, obsSize, s.WallSliceBytes);
        }

        if (dynN > 0)
        {
            if (dynN > 1)
                Array.Sort(s.DynSliceScratch, 0, dynN, SliceWorkComparer.Instance);
            int lastRange = -1;
            bool rangeOk = false;
            int sf = 0, vc = 0, ic = 0;
            for (int i = 0; i < dynN; i++)
            {
                int range = s.DynSliceScratch[i].Range;
                if (range != lastRange)
                {
                    lastRange = range;
                    rangeOk = MeshArena.CopyRangeMirror(range, ref s.MirrorVertScratch, out sf, out vc,
                                                        ref s.MirrorIdxScratch, out ic, coarsestLod: true, positionsOnly: true);
                }
                if (!rangeOk) continue;
                ref readonly Matrix4x4 pw = ref SceneDb.PartWorld[s.DynSliceScratch[i].Part];
                RustHost.FluidWaterSliceMesh(
                    s.MirrorVertScratch.AsSpan(0, vc * sf), sf, vc,
                    s.MirrorIdxScratch.AsSpan(0, ic), in pw, bands,
                    obsOx, obsOy, obsSpan, obsSize, s.WallSliceBytes);
            }
        }
    }

    /// <summary>Append one obstacle draw entry to the per-capture scratch arrays.</summary>
    private static void VkFluidAppendObsDraw(VkFluidWaterState s, int slot, int fmt, bool isCutout,
                                             byte sliceEligible, byte staticRigid,
                                             int idxCount, nint off, int baseVert,
                                             ref int n, Span<int> fmtCount)
    {
        if (n >= s.ObsSlotList.Length)
        {
            int cap = Math.Max(64, s.ObsSlotList.Length * 2);
            Array.Resize(ref s.ObsSlotList, cap);
            Array.Resize(ref s.ObsFmt, cap);
            Array.Resize(ref s.ObsCutout, cap);
            Array.Resize(ref s.ObsSliceEligible, cap);
            Array.Resize(ref s.ObsStaticRigid, cap);
            Array.Resize(ref s.ObsCount, cap);
            Array.Resize(ref s.ObsFirst, cap);
            Array.Resize(ref s.ObsBase, cap);
        }
        s.ObsSlotList[n] = slot;
        s.ObsFmt[n] = (byte)fmt;
        s.ObsCutout[n] = isCutout ? (byte)1 : (byte)0;
        s.ObsSliceEligible[n] = sliceEligible;
        s.ObsStaticRigid[n] = staticRigid;
        s.ObsCount[n] = idxCount;
        s.ObsFirst[n] = (int)((long)off / sizeof(ushort));
        s.ObsBase[n] = baseVert;
        fmtCount[fmt]++;
        n++;
    }

    /// <summary>Build the compact area-wide static obstacle candidate list once per <see cref="StaticDbSetGen"/>
    /// so obstacle clipmap recenters scan sequential candidate structs instead of walking all 14k+ scene parts.</summary>
    private static void VkFluidEnsureObsStaticCands(VkFluidWaterState s)
    {
        ref VkFluidArea a = ref s.Area.Current;
        if (a.ObsCandBuilt && a.ObsCandGen == StaticDbSetGen && a.ObsCandBoxGen == StaticBoxGen
            && a.ObsCandWfClock == FluidWater.WaterfallClock)
            return;
        int n = 0;
        VkFluidAppendStaticCandRange(s, _clsStart[(int)AlloyClass.Opaque], _clsEnd[(int)AlloyClass.Opaque],
                                     waterPass: false, isCutout: false, ref n);
        a.ObsCandOpaqueEnd = n;
        VkFluidAppendStaticCandRange(s, _clsStart[(int)AlloyClass.Cutout], _clsEnd[(int)AlloyClass.Cutout],
                                     waterPass: false, isCutout: true, ref n);
        a.ObsCandCutoutEnd = n;
        VkFluidAppendStaticCandRange(s, _clsStart[(int)AlloyClass.Water], _clsEnd[(int)AlloyClass.Water],
                                     waterPass: true, isCutout: false, ref n);
        a.ObsCandWaterEnd = n;
        a.ObsCandGen = StaticDbSetGen;
        a.ObsCandBoxGen = StaticBoxGen;
        a.ObsCandWfClock = FluidWater.WaterfallClock;
        a.ObsCandBuilt = true;
    }

    private static void VkFluidAppendStaticCandRange(VkFluidWaterState s, int from, int to,
                                                     bool waterPass, bool isCutout, ref int n)
    {
        for (int k = from; k < to; k++)
        {
            int slot = _order[k];
            if (_oTri[slot] == IntPtr.Zero || !DbSlot(slot)) continue;
            if (!waterPass && FluidWater.IsCapturedWaterfallSlot(slot)) continue;
            int recipe = _oDbRecipe[slot];
            if (waterPass)
            {
                if (!VkWaterShedsCover(_oCls[slot], _oDst[slot])) continue;
                if (ContentPrograms.IsWaterWanted(DrawRecipe.Feat(recipe))) continue;
            }
            int part = _oDbPart[slot];
            if (!SceneDb.Parts.LiveAt(part) || SceneDb.PartMerged[part]) continue;
            DbId obj = SceneDb.PartObj[part];
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            ObjFlag flags = SceneDb.ObjFlags[o];
            if ((flags & ObjFlag.Static) == 0
                || (flags & (ObjFlag.Sky | ObjFlag.Creature | ObjFlag.Gui | ObjFlag.FogTint)) != 0)
                continue;
            DbId sc = SceneDb.ObjScene[o];
            if (!SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index]) continue;

            byte sliceEligible = 0;
            byte rigid = 0;
            if (!waterPass)
            {
                RecipeFlag rf = DrawRecipe.Flags(recipe);
                if ((rf & RecipeFlag.Wash) != 0) continue;
                if (((SceneDb.PartModel[part]?.Classification ?? 0) & HitTest.ClassEffect) != 0) continue;
                sliceEligible = (!isCutout || (rf & (RecipeFlag.Coverage | RecipeFlag.TwoSided)) == 0) ? (byte)1 : (byte)0;
                rigid = (rf & (RecipeFlag.Dangly | RecipeFlag.AnimMesh | RecipeFlag.Skinned)) == 0 ? (byte)1 : (byte)0;
            }

            int range = DrawRecipe.Range(recipe);
            if (range < 0) continue;
            int fmt = (int)MeshArena.FormatOf(range);
            if ((uint)fmt >= MeshArena.Formats) continue;

            float cx = 0f, cy = 0f, cz = 0f, rad = -1f;
            if (VkFluidTryPartWorldSphere(recipe, in SceneDb.PartWorld[part], out Vector3 center, out float r))
            {
                cx = center.X; cy = center.Y; cz = center.Z; rad = r;
            }
            else
            {
                Vector4 objSph = SceneDb.ObjSphere[o];
                if (objSph.W > 0f) { cx = objSph.X; cy = objSph.Y; cz = objSph.Z; rad = objSph.W; }
            }

            if (n >= s.ObsStaticCands.Length)
                Array.Resize(ref s.ObsStaticCands, Math.Max(128, s.ObsStaticCands.Length * 2));
            s.ObsStaticCands[n++] = new ObsStaticCand
            {
                Slot = slot, Part = part, Recipe = recipe, Obj = o, Range = range,
                Cx = cx, Cy = cy, Cz = cz, Rad = rad,
                Fmt = (byte)fmt, SliceEligible = sliceEligible, Rigid = rigid,
            };
        }
    }

    /// <summary>Collect static (via cached <c>ObsStaticCands</c>) and dynamic (via <c>_dynList</c>) world obstacle
    /// parts overlapping the 128 m obstacle clipmap XY box across Opaque, Cutout, and Water classes.</summary>
    private static void VkFluidCollectObsWindow(VkFluidWaterState s, float minX, float maxX, float minY, float maxY,
                                                out int nOpaque, out int nSolid, out int nTotal,
                                                Span<int> opaqueFmtCount, Span<int> cutoutFmtCount, Span<int> waterFmtCount)
    {
        VkFluidEnsureObsStaticCands(s);
        ref readonly VkFluidArea a = ref s.Area.Current;
        int n = 0;

        VkFluidCollectStaticCandSlice(s, 0, a.ObsCandOpaqueEnd, isCutout: false, minX, maxX, minY, maxY, ref n, opaqueFmtCount);
        VkFluidCollectDynObsClass(s, AlloyClass.Opaque, waterPass: false, isCutout: false, minX, maxX, minY, maxY, ref n, opaqueFmtCount);
        nOpaque = n;

        VkFluidCollectStaticCandSlice(s, a.ObsCandOpaqueEnd, a.ObsCandCutoutEnd, isCutout: true, minX, maxX, minY, maxY, ref n, cutoutFmtCount);
        VkFluidCollectDynObsClass(s, AlloyClass.Cutout, waterPass: false, isCutout: true, minX, maxX, minY, maxY, ref n, cutoutFmtCount);
        nSolid = n;

        VkFluidCollectStaticCandSlice(s, a.ObsCandCutoutEnd, a.ObsCandWaterEnd, isCutout: false, minX, maxX, minY, maxY, ref n, waterFmtCount);
        VkFluidCollectDynObsClass(s, AlloyClass.Water, waterPass: true, isCutout: false, minX, maxX, minY, maxY, ref n, waterFmtCount);
        nTotal = n;
    }

    private static void VkFluidCollectStaticCandSlice(VkFluidWaterState s, int from, int to, bool isCutout,
                                                      float minX, float maxX, float minY, float maxY,
                                                      ref int n, Span<int> fmtCount)
    {
        ObsStaticCand[] cands = s.ObsStaticCands;
        for (int k = from; k < to; k++)
        {
            ref readonly ObsStaticCand cand = ref cands[k];
            if (cand.Rad >= 0f
                && (cand.Cx + cand.Rad < minX || cand.Cx - cand.Rad > maxX
                    || cand.Cy + cand.Rad < minY || cand.Cy - cand.Rad > maxY))
                continue;
            int slot = cand.Slot;
            if (_oTri[slot] == IntPtr.Zero || _gate[slot].EnrollGen == 0 || _gate[slot].RecEnroll != _gate[slot].EnrollGen)
                continue;
            int part = cand.Part;
            if (!SceneDb.Parts.LiveAt(part) || !SceneDb.PartEnabled[part] || SceneDb.PartMerged[part] || SceneDb.PartFade[part] <= 0f)
                continue;
            int o = cand.Obj;
            if (!SceneDb.Objects.LiveAt(o) || !SceneDb.ObjVisible[o]) continue;
            if (SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[o])) continue;
            if (!MeshArenaDraw.Draw(cand.Range, 0, out int idxCount, out nint off, out int baseVert) || idxCount <= 0) continue;
            if (MeshArena.VkVbo((MeshArena.Fmt)cand.Fmt).IsNull) continue;
            VkFluidAppendObsDraw(s, slot, cand.Fmt, isCutout, cand.SliceEligible, cand.Rigid,
                                 idxCount, off, baseVert, ref n, fmtCount);
        }
    }

    private static void VkFluidCollectDynObsClass(VkFluidWaterState s, AlloyClass cls, bool waterPass, bool isCutout,
                                                  float minX, float maxX, float minY, float maxY,
                                                  ref int n, Span<int> fmtCount)
    {
        byte targetCls = (byte)cls;
        int[] dyn = _dynList;
        int dynN = _dynN;
        for (int k = 0; k < dynN; k++)
        {
            int slot = dyn[k];
            if (_oCls[slot] != targetCls || _oTri[slot] == IntPtr.Zero || !DbSlot(slot)) continue;
            if (!waterPass && FluidWater.IsCapturedWaterfallSlot(slot)) continue;
            int recipe = _oDbRecipe[slot];
            if (waterPass)
            {
                if (!VkWaterShedsCover(_oCls[slot], _oDst[slot])) continue;
                if (ContentPrograms.IsWaterWanted(DrawRecipe.Feat(recipe))) continue;
            }
            if (_gate[slot].EnrollGen == 0 || _gate[slot].RecEnroll != _gate[slot].EnrollGen) continue;
            int part = _oDbPart[slot];
            if (!SceneDb.Parts.LiveAt(part) || !SceneDb.PartEnabled[part] || SceneDb.PartMerged[part] || SceneDb.PartFade[part] <= 0f) continue;
            DbId obj = SceneDb.PartObj[part];
            if (!SceneDb.Objects.Valid(obj)) continue;
            int o = obj.Index;
            ObjFlag flags = SceneDb.ObjFlags[o];
            if (!SceneDb.ObjVisible[o]
                || (flags & (ObjFlag.Static | ObjFlag.Sky | ObjFlag.Creature | ObjFlag.Gui | ObjFlag.FogTint)) != 0)
                continue;
            DbId sc = SceneDb.ObjScene[o];
            if (!SceneDb.Scenes.Valid(sc) || !SceneDb.SceneIsWorld[sc.Index]) continue;
            if (SceneDb.LodHidden(SceneDb.PartLodTree[part], SceneDb.ObjLodShown[o])) continue;

            byte sliceEligible = 0;
            if (!waterPass)
            {
                RecipeFlag rf = DrawRecipe.Flags(recipe);
                if ((rf & RecipeFlag.Wash) != 0) continue;
                if (((SceneDb.PartModel[part]?.Classification ?? 0) & HitTest.ClassEffect) != 0) continue;
                sliceEligible = (!isCutout || (rf & (RecipeFlag.Coverage | RecipeFlag.TwoSided)) == 0) ? (byte)1 : (byte)0;
            }

            if (VkFluidTryPartWorldSphere(recipe, in SceneDb.PartWorld[part], out Vector3 center, out float rad))
            {
                if (center.X + rad < minX || center.X - rad > maxX || center.Y + rad < minY || center.Y - rad > maxY)
                    continue;
            }
            else
            {
                Vector4 objSph = SceneDb.ObjSphere[o];
                if (objSph.W > 0f
                    && (objSph.X + objSph.W < minX || objSph.X - objSph.W > maxX
                        || objSph.Y + objSph.W < minY || objSph.Y - objSph.W > maxY))
                    continue;
            }

            int range = DrawRecipe.Range(recipe);
            if (range < 0 || !MeshArenaDraw.Draw(range, 0, out int idxCount, out nint off, out int baseVert) || idxCount <= 0) continue;
            int fmt = (int)MeshArena.FormatOf(range);
            if ((uint)fmt >= MeshArena.Formats || MeshArena.VkVbo((MeshArena.Fmt)fmt).IsNull) continue;

            VkFluidAppendObsDraw(s, slot, fmt, isCutout, sliceEligible, staticRigid: 0,
                                 idxCount, off, baseVert, ref n, fmtCount);
        }
    }

    /// <summary>Record and flush the top-down reversed orthographic water elevation pass into <paramref name="target"/>.</summary>
    private static bool VkFluidFlushObsWaterDepth(VkBackend vk, CommandList cl, CommandList side, VkFluidWaterState s,
                                                  VkColourState c, VkProg depthProg, in Matrix4x4 vp, int* viewport,
                                                  int obsSize, bool hasDraws, ReadOnlySpan<int> fmtStart,
                                                  ReadOnlySpan<int> fmtCount, ImageId target)
    {
        side.Reset();
        int arena0 = c.ArenaUsed;
        bool retry = false;
        if (hasDraws)
        {
            var depth = new DepthState(true, true, WorldDepth.NearerOrEqual);
            var raster = new RasterState(CullMode.None, DepthClamp: false);
            var push = new VkBatchPush { AlphaCut = -1f };
            bool bound = false;
            VkPassStart(side, obsSize, obsSize);
            for (int f = 0; f < MeshArena.Formats; f++)
            {
                int len = fmtCount[f];
                if (len == 0) continue;
                PipelineId pipe = s.ObsPipes[f];
                if (pipe.IsNull)
                {
                    pipe = VkFluidObsPipe(vk, depthProg, f);
                    s.ObsPipes[f] = pipe;
                }
                if (pipe.IsNull) continue;
                if (!bound)
                {
                    if (!VkBindProgram(side, depthProg, vp, viewport, 0f, 0f, s.ObsSlots, 0))
                    {
                        side.Reset();
                        retry = true;
                        break;
                    }
                    bound = true;
                }
                side.SetPipeline(pipe);
                side.SetDepthState(depth);
                side.SetRasterState(raster);
                side.BindVertexBuffer(MeshArena.VkVbo((MeshArena.Fmt)f));
                int start = fmtStart[f];
                push.DrawBase = start;
                side.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkBatchPush>(in push)));
                side.DrawIndexedMulti(s.ObsOrderCount.AsSpan(start, len), s.ObsOrderFirst.AsSpan(start, len),
                                      s.ObsOrderBase.AsSpan(start, len));
            }
        }
        VkFluidObsFlush(cl, side, arena0, target);
        return retry;
    }

    /// <summary>Record and flush the waterline-clipped, alpha-tested solid depth pass into <paramref name="target"/>:
    /// draws <see cref="AlloyClass.Opaque"/> with <c>AlphaCut = -1</c> and <see cref="AlloyClass.Cutout"/> with
    /// <c>AlphaCut = 0.2</c>, keeping <c>DepthClamp = false</c> so overhead geometry clips cleanly.</summary>
    private static bool VkFluidFlushObsSolidDepth(VkBackend vk, CommandList cl, CommandList side, VkFluidWaterState s,
                                                  VkColourState c, VkProg solidProg, PipelineId[] pipes,
                                                  in Matrix4x4 vp, int* viewport, int obsSize,
                                                  bool hasOpaque, ReadOnlySpan<int> opaqueStart, ReadOnlySpan<int> opaqueCount,
                                                  bool hasCutout, ReadOnlySpan<int> cutoutStart, ReadOnlySpan<int> cutoutCount,
                                                  ImageId target)
    {
        side.Reset();
        int arena0 = c.ArenaUsed;
        bool retry = false;
        if (hasOpaque || hasCutout)
        {
            var depth = new DepthState(true, true, WorldDepth.NearerOrEqual);
            var raster = new RasterState(CullMode.None, DepthClamp: false);
            bool bound = false;
            VkPassStart(side, obsSize, obsSize);

            for (int sweep = 0; sweep < 2 && !retry; sweep++)
            {
                bool cut = sweep == 1;
                if (cut ? !hasCutout : !hasOpaque) continue;
                ReadOnlySpan<int> starts = cut ? cutoutStart : opaqueStart;
                ReadOnlySpan<int> counts = cut ? cutoutCount : opaqueCount;
                var push = new VkBatchPush { AlphaCut = cut ? AlloyClasses.Discard((int)AlloyClass.Cutout) : -1f };
                for (int f = 0; f < MeshArena.Formats; f++)
                {
                    int len = counts[f];
                    if (len == 0) continue;
                    PipelineId pipe = pipes[f];
                    if (pipe.IsNull)
                    {
                        pipe = VkFluidObsPipe(vk, solidProg, f);
                        pipes[f] = pipe;
                    }
                    if (pipe.IsNull) continue;
                    if (!bound)
                    {
                        if (!VkBindProgram(side, solidProg, vp, viewport, 0f, 0f, s.ObsSlots, 0))
                        {
                            side.Reset();
                            retry = true;
                            break;
                        }
                        bound = true;
                    }
                    side.SetPipeline(pipe);
                    side.SetDepthState(depth);
                    side.SetRasterState(raster);
                    side.BindVertexBuffer(MeshArena.VkVbo((MeshArena.Fmt)f));
                    int start = starts[f];
                    push.DrawBase = start;
                    side.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkBatchPush>(in push)));
                    side.DrawIndexedMulti(s.ObsOrderCount.AsSpan(start, len), s.ObsOrderFirst.AsSpan(start, len),
                                          s.ObsOrderBase.AsSpan(start, len));
                }
            }
        }
        VkFluidObsFlush(cl, side, arena0, target);
        return retry;
    }

    /// <summary>Solve smooth 2D Laplace/Screened-Poisson channel potential flow over the 128 m obstacle map
    /// (96 Jacobi iterations on 128x128 RG32F + gradient extraction to RGBA16F; runs only on obstacle capture).</summary>
    private static void VkFluidSolveChannelFlow(CommandList cl, VkFluidWaterState s, VkColourState c,
                                                long uboOffset, int uboBytes, Vector2 biasDir)
    {
        int iters = RustHost.FluidWaterFlowSolverIters(FluidWater.FlowFieldSize);
        int groups = FluidWater.FlowFieldSize / 16;

        cl.BeginLabel("fluid channel flow"u8);
        cl.ClearImage(s.FlowPotA);
        cl.ReadImages([s.FlowPotA]);

        cl.SetPipeline(s.FlowIterCs!.Pipe);
        for (int k = 0; k < iters; k++)
        {
            ImageId rd = (k & 1) == 0 ? s.FlowPotA : s.FlowPotB;
            ImageId wr = (k & 1) == 0 ? s.FlowPotB : s.FlowPotA;
            VkFluidBindCompute(cl, s.FlowIterCs, s, c, uboOffset, uboBytes, default, wr, readFlow: rd);
            cl.Dispatch(groups, groups);
            cl.ReadImages([wr]);
        }

        cl.SetPipeline(s.FlowGradCs!.Pipe);
        VkFluidBindCompute(cl, s.FlowGradCs, s, c, uboOffset, uboBytes, default, s.FlowField, readFlow: s.FlowPotA);
        cl.Dispatch(groups, groups);
        cl.ReadImages([s.FlowField]);
        cl.EndLabel();

        ref VkFluidArea a = ref s.Area.Current;
        a.FlowSolved = true;
        a.FlowSolvedBias = biasDir;
    }

    /// <summary>Bind set 0 for a fluid water compute stage (FFT ocean, channel flow, interactive ripple sim, ground wetness, or splash particles).</summary>
    private static void VkFluidBindCompute(CommandList cl, VkDefStage st, VkFluidWaterState s, VkColourState c,
                                           long uboOffset, int uboBytes, ImageId readSim,
                                           ImageId img0, ImageId img1 = default, ImageId img2 = default, ImageId img3 = default,
                                           ImageId readFlow = default, ImageId readWet = default,
                                           ImageId readVel = default, ImageId readPres = default, ImageId readDiv = default)
    {
        Span<BufferBinding> ubo = stackalloc BufferBinding[4];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[4];
        Span<ImageBinding> sampled = stackalloc ImageBinding[10];
        Span<ImageBinding> images = stackalloc ImageBinding[4];
        int nu = 0, ns = 0, nt = 0, ni = 0;
        SamplerId clampSmp = !s.LinearClamp.IsNull ? s.LinearClamp : c.Linear;
        SamplerId repeatSmp = !s.LinearRepeat.IsNull ? s.LinearRepeat : c.Linear;
        foreach (VkOpaque o in st.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock when nu < ubo.Length:
                    ubo[nu++] = o.Binding == UboSlots.Fluid ? new BufferBinding(o.Binding, s.Ubo, uboOffset, uboBytes)
                              : o.Binding == UboSlots.Impulses && !c.Impulses.IsNull ? new BufferBinding(o.Binding, c.Impulses)
                              : new BufferBinding(o.Binding, c.ZeroUbo);
                    break;
                case VkBindKind.StorageBlock when ns < ssbo.Length:
                    ssbo[ns++] = o.Binding == SsboSlots.FluidParts && !s.PartsBuf.IsNull ? new BufferBinding(o.Binding, s.PartsBuf)
                               : o.Binding == SsboSlots.FluidCmd && !s.CmdBuf.IsNull ? new BufferBinding(o.Binding, s.CmdBuf)
                               : o.Binding == SsboSlots.FluidBobIn && !s.BobInBuf.IsNull ? new BufferBinding(o.Binding, s.BobInBuf, s.BobBindOff, FluidBobSlotBytes)
                               : o.Binding == SsboSlots.FluidBobOut && !s.BobDevBuf.IsNull ? new BufferBinding(o.Binding, s.BobDevBuf)
                               : new BufferBinding(o.Binding, c.ZeroSsbo);
                    break;
                case VkBindKind.StorageImage when ni < images.Length:
                    ImageId target = o.Binding switch
                    {
                        0 => img0,
                        1 => img1,
                        2 => img2,
                        3 => img3,
                        _ => default,
                    };
                    if (target.IsNull) target = !s.SimB.IsNull ? s.SimB : s.H0;
                    images[ni++] = new ImageBinding(o.Binding, target);
                    break;
                case VkBindKind.Sampled when nt < sampled.Length:
                    sampled[nt++] = o.Name == "uFlWaterDep"
                                      ? new ImageBinding(o.Binding, !s.WaterDep.IsNull ? s.WaterDep : c.Tex2D, c.Raw)
                                  : o.Name == "uFlWallSlice"
                                      ? new ImageBinding(o.Binding, !s.WallSlice.IsNull ? s.WallSlice : c.Tex2D, c.Raw)
                                  : (o.Name == "uFlSim" || o.Binding == TextureSlots.FluidSim)
                                      ? new ImageBinding(o.Binding, !readSim.IsNull ? readSim : c.Tex2D, clampSmp)
                                  : (o.Name == "uFlOceanC0" || o.Binding == TextureSlots.FluidOceanC0)
                                      ? new ImageBinding(o.Binding, !s.OceanC0.IsNull && s.Area.Current.FftInitialized ? s.OceanC0 : c.Tex2D, repeatSmp)
                                  : (o.Name == "uFlOceanC0N" || o.Binding == TextureSlots.FluidOceanC0N)
                                      ? new ImageBinding(o.Binding, !s.OceanC0N.IsNull && s.Area.Current.FftInitialized ? s.OceanC0N : c.Tex2D, repeatSmp)
                                  : (o.Name == "uFlOceanC1" || o.Binding == TextureSlots.FluidOceanC1)
                                      ? new ImageBinding(o.Binding, !s.OceanC1.IsNull && s.Area.Current.FftInitialized ? s.OceanC1 : c.Tex2D, repeatSmp)
                                  : (o.Name == "uFlObstacle" || o.Binding == TextureSlots.FluidObstacle)
                                      ? new ImageBinding(o.Binding, !s.Obstacle.IsNull && s.Area.Current.ObsCaptured ? s.Obstacle : c.Tex2D, clampSmp)
                                  : (o.Name == "uFlSolidDep" || o.Binding == TextureSlots.FluidSolidDep)
                                      ? new ImageBinding(o.Binding, !s.SolidDep.IsNull ? s.SolidDep : c.Tex2D, c.Raw)
                                  : (o.Name == "uFlFlowField" || o.Binding == TextureSlots.FluidFlowField)
                                      ? (!readFlow.IsNull
                                          ? new ImageBinding(o.Binding, readFlow, c.Raw)
                                          : new ImageBinding(o.Binding, !s.FlowField.IsNull && s.Area.Current.FlowSolved ? s.FlowField : c.Tex2D, clampSmp))
                                  : (o.Name == "uFlVel" || o.Binding == TextureSlots.FluidVel)
                                      ? (!readVel.IsNull
                                          ? new ImageBinding(o.Binding, readVel, clampSmp)
                                          : new ImageBinding(o.Binding, s.Area.Current.NsReady && !s.NsVelA.IsNull && !s.NsVelB.IsNull
                                              ? (s.NsPing == 0 ? s.NsVelA : s.NsVelB) : c.Tex2D, clampSmp))
                                  : (o.Name == "uFlNsPres" || o.Binding == TextureSlots.FluidNsPres)
                                      ? new ImageBinding(o.Binding, !readPres.IsNull ? readPres : c.Tex2D, c.Raw)
                                  : (o.Name == "uFlNsDiv" || o.Binding == TextureSlots.FluidNsDiv)
                                      ? new ImageBinding(o.Binding, !readDiv.IsNull ? readDiv : c.Tex2D, c.Raw)
                                  : (o.Name == "uFlGroundWet" || o.Binding == TextureSlots.FluidGroundWet)
                                      ? new ImageBinding(o.Binding, !readWet.IsNull ? readWet : c.Tex2D, clampSmp)
                                  : VkSampled(in o, c, 0);
                    break;
            }
        }
        VkBindTally.Count(VkBindBy.Compute);
        cl.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], images[..ni]));
    }

    /// <summary>Get or build the subdivided fluid water graphics pipeline for (<paramref name="blendKey"/>, <paramref name="cull"/>).</summary>
    private static PipelineId VkFluidSubdivPipe(VkBackend vk, VkFluidWaterState s, VkProg p, int blendKey, CullMode cull)
    {
        int key = (blendKey << 2) | (int)cull;
        if (s.SubdivPipes.TryGetValue(key, out PipelineId pipe)) return pipe;
        var d = new PipelineDesc
        {
            Vs = p.Vs,
            Fs = p.Fs,
            Layout = s.SubdivLayout,
            Topo = Topology.Triangles,
            Raster = new RasterState(cull),
            Depth = new DepthState(true, true, WorldDepth.NearerOrEqual),
            Label = $"vk fluid subdiv blend {blendKey} {cull}",
        };
        d.Targets.ColorCount = 2;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R8;
        d.Targets.Depth = Format.D32F;
        d.Targets.Samples = 1;
        if (blendKey != 0)
        {
            BlendFactor src = VkFactor((blendKey - 1) >> 3), dst = VkFactor((blendKey - 1) & 7);
            d.Blend[0] = new AttachmentBlend(true, src, dst, src, dst);
        }
        d.Blend[1] = ReactiveBlend(p);
        pipe = vk.CreatePipeline(in d);
        s.SubdivPipes[key] = pipe;
        return pipe;
    }

    /// <summary>Extra world-space radius (metres) added to fluid water frustum culling for Gerstner/FFT wave displacement.</summary>
    private const float FluidWaveCullMargin = 3.0f;

    /// <summary>Compute a part's world-space bounding sphere from its part-local <see cref="DrawRecipe"/> bounds
    /// and composed <paramref name="world"/> matrix. Never transforms <see cref="SceneDb.PartCenter"/>, which is
    /// stored in the part's PARENT space by <see cref="PartTree.ComputeBBox"/> and would double-apply nonzero
    /// <see cref="SceneDb.PartPos"/>/<see cref="SceneDb.PartRot"/> on uncollapsed subtrees (e.g. multi-plane
    /// manually placed water tiles).</summary>
    private static bool VkFluidTryPartWorldSphere(int recipe, in Matrix4x4 world, out Vector3 center, out float radius)
    {
        float localRad = recipe >= 0 ? DrawRecipe.Radius(recipe) : 0f;
        if (!(localRad > 0f))
        {
            center = Vector3.Zero;
            radius = 0f;
            return false;
        }
        center = Vector3.Transform(DrawRecipe.Centre(recipe), world);
        float sx2 = world.M11 * world.M11 + world.M12 * world.M12 + world.M13 * world.M13;
        float sy2 = world.M21 * world.M21 + world.M22 * world.M22 + world.M23 * world.M23;
        float sz2 = world.M31 * world.M31 + world.M32 * world.M32 + world.M33 * world.M33;
        float maxScale = MathF.Sqrt(MathF.Max(sx2, MathF.Max(sy2, sz2)));
        radius = localRad * MathF.Max(maxScale, 1f);
        return float.IsFinite(center.X + center.Y + center.Z + radius);
    }

    /// <summary>Normalize one frustum plane equation <c>(a, b, c, d)</c> from a folded reversed-Z VP matrix.</summary>
    private static Vector4 FluidNormPlane(float a, float b, float c, float d)
    {
        float len = MathF.Sqrt(a * a + b * b + c * c);
        float inv = len > 1e-6f ? 1f / len : 0f;
        return new Vector4(a * inv, b * inv, c * inv, d * inv);
    }

    /// <summary>True iff world sphere (<paramref name="center"/>, <paramref name="radius"/>) intersects all 6 planes.</summary>
    private static bool FluidSphereInFrustum(ReadOnlySpan<Vector4> planes, Vector3 center, float radius)
    {
        if (radius <= 0f) return true;
        for (int i = 0; i < 6; i++)
        {
            Vector4 pl = planes[i];
            if (pl.X * center.X + pl.Y * center.Y + pl.Z * center.Z + pl.W < -radius)
                return false;
        }
        return true;
    }

    /// <summary>One draw of the fluid water or the waterfalls as its selection decided it: vertices
    /// <see cref="First"/>..+<see cref="Count"/> of <c>s.SubdivVbo</c>, diffuse <see cref="Tex"/> (0 none), engine blend
    /// pair <see cref="Blend"/> (0 none), faces culled by <see cref="Cull"/>, the flow map or the waterfall's alpha
    /// <see cref="FlowMap"/> (a null image none), and its <c>uFlFlow</c>, <c>uFlFlowTune</c> and <c>uFlMatter</c>.</summary>
    private struct FluidDraw
    {
        public int First, Count, Tex, Blend;
        public CullMode Cull;
        public ImageBinding FlowMap;
        public Vector4 Flow, Tune, Matter;
    }

    /// <summary>The fluid water's six frustum planes from a folded reversed-Z <paramref name="vp"/>.</summary>
    private static void FluidPlanes(in Matrix4x4 vp, Span<Vector4> planes)
    {
        planes[0] = FluidNormPlane(vp.M14 + vp.M11, vp.M24 + vp.M21, vp.M34 + vp.M31, vp.M44 + vp.M41); // Left
        planes[1] = FluidNormPlane(vp.M14 - vp.M11, vp.M24 - vp.M21, vp.M34 - vp.M31, vp.M44 - vp.M41); // Right
        planes[2] = FluidNormPlane(vp.M14 + vp.M12, vp.M24 + vp.M22, vp.M34 + vp.M32, vp.M44 + vp.M42); // Bottom
        planes[3] = FluidNormPlane(vp.M14 - vp.M12, vp.M24 - vp.M22, vp.M34 - vp.M32, vp.M44 - vp.M42); // Top
        planes[4] = FluidNormPlane(vp.M14 - vp.M13, vp.M24 - vp.M23, vp.M34 - vp.M33, vp.M44 - vp.M43); // Near (reversed Z <= W)
        planes[5] = FluidNormPlane(vp.M13, vp.M23, vp.M33, vp.M43);                                     // Far  (reversed Z >= 0)
    }

    /// <summary>Draw frustum-visible cached subdivided fluid water tiles into <c>c.Hdr</c> + FSR reactive mask <c>c.React</c>,
    /// coalescing contiguous visible runs with matching state so zero off-screen water vertices are shaded.</summary>
    private static void VkFluidWaterPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp, int* viewport,
                                         float near, float far, ExtenderLog log)
    {
        VkWaterState w = _vkWater;
        VkFluidWaterState s = _vkFluid;
        ref VkFluidArea a = ref s.Area.Current;
        if (_capturing || !FluidWater.Active || !w.Ready || !w.NoiseReady || s.Dev != vk
            || s.WaterProg is not { } p || s.SubdivVbo.IsNull || s.SubdivLayout.IsNull
            || !a.SubdivReady || a.SubdivRunCount <= 0)
            return;

        int vw = viewport[2], vh = viewport[3];
        if (vw <= 0 || vh <= 0) return;

        Span<Vector4> planes = stackalloc Vector4[6];
        FluidPlanes(in vp, planes);

        int boundTex = -1, boundBlend = -1, boundFlowMap = -1;
        CullMode boundCull = (CullMode)255;
        Vector4 boundFlow = new(float.NaN), boundFlowTune = new(float.NaN);
        Vector4 boundMatter = new(float.NaN);
        int n = 0;
        bool nearWater = FluidWater.CameraNearWater;
        float camWaterZ = FluidWater.CameraWaterZ;
        bool blend = AlloyClasses.Blends((byte)AlloyClass.Water);
        int fallbackTex = 0;
        for (int g = _gBlendEnd; g < _gWaterEnd; g++)
        {
            if (_gCls[g] == (byte)AlloyClass.Water && !VkWaterIsHostedContent(_gFeat[g]) && _gTex[g] > 0)
            {
                fallbackTex = _gTex[g];
                break;
            }
        }

        for (int r = 0; r < a.SubdivRunCount; r++)
        {
            ref SubdivRun run = ref s.SubdivRuns[r];
            if (run.IsWaterfall || run.VertCount <= 0) continue;
            if (!VkFluidRunVisible(run.Slot, out int part, out int recipe)) continue;
            bool hasSphere = VkFluidTryPartWorldSphere(recipe, in SceneDb.PartWorld[part], out Vector3 runCenter, out float runRad);
            if (hasSphere && !FluidSphereInFrustum(planes, runCenter, runRad + FluidWaveCullMargin))
                continue;

            int runTex = VkFluidResolveSlotTex(run.Slot, part, recipe, run.Tex > 0 ? run.Tex : fallbackTex);
            if (runTex > 0 && runTex != run.Tex) run.Tex = runTex;
            int runBlend = blend ? 1 + Math.Min((int)_oSrc[run.Slot], 7) * 8 + Math.Min((int)_oDst[run.Slot], 7) : 0;
            CullMode runCull = _oNoCull[run.Slot] ? CullMode.None : CullMode.Back;
            int runFlowMap = run.FlowMapTex;
            if (runFlowMap == 0 && !string.IsNullOrEmpty(run.FlowMapName))
            {
                runFlowMap = VkFluidResolveFlowMapTex(s, run.FlowMapName);
                if (runFlowMap != 0) run.FlowMapTex = runFlowMap;
            }
            Vector4 runTune = runFlowMap != 0 ? run.FlowTune : new Vector4(run.FlowTune.X, run.FlowTune.Y, run.FlowTune.Z, 0f);

            // Only disable backface culling on water runs near the camera's own water elevation so
            // looking up from a lower plunge pool never exposes undersides of upper-tier water planes.
            bool runNearCamWater = nearWater && (!hasSphere
                || (runCenter.Z - runRad <= camWaterZ + 0.85f && runCenter.Z + runRad >= camWaterZ - 0.85f));
            CullMode effCull = runNearCamWater ? CullMode.None : runCull;
            bool sameState = runTex == boundTex && runBlend == boundBlend && effCull == boundCull
                          && runFlowMap == boundFlowMap && run.Flow == boundFlow && runTune == boundFlowTune
                          && run.Matter == boundMatter;
            if (n > 0 && sameState && run.FirstVert == s.Draws[n - 1].First + s.Draws[n - 1].Count)
            {
                s.Draws[n - 1].Count += run.VertCount;
                continue;
            }
            if (!sameState)
            {
                boundTex = runTex;
                boundBlend = runBlend;
                boundCull = effCull;
                boundFlowMap = runFlowMap;
                boundFlow = run.Flow;
                boundFlowTune = runTune;
                boundMatter = run.Matter;
                boundMatter = run.Matter;
                Counters._batches++;
            }
            ImageBinding flowMap = default;
            if (runFlowMap != 0)
            {
                ImageId fImg = VkTextures.Image(runFlowMap);
                if (!fImg.IsNull) flowMap = new ImageBinding(TextureSlots.FluidFlowMap, fImg, VkTextures.SamplerId(runFlowMap));
            }
            VkRustRoom(ref s.Draws, n + 1);
            s.Draws[n++] = new FluidDraw
            {
                First = run.FirstVert, Count = run.VertCount, Tex = runTex, Blend = runBlend, Cull = effCull, FlowMap = flowMap,
                Flow = run.Flow, Tune = runTune, Matter = run.Matter,
            };
            Counters._draws++;
            Counters._drawsByClass[(byte)AlloyClass.Water]++;
        }

        if (n > 0) VkFluidWaterDraws(vk, cl, c, s, p, in vp, viewport, near, far, s.Draws.AsSpan(0, n), falls: false, log);

        if (a.WaterfallRunCount > 0)
            VkFluidWaterfallPass(vk, cl, c, s, p, in vp, viewport, near, far, planes, fallbackTex, log);
    }

    /// <summary>The draws <paramref name="draws"/> of the fluid water (written depth, each blend and cull its own) or,
    /// <paramref name="falls"/>, of the waterfalls (tested depth, alpha blended, both faces, every draw bound afresh) from
    /// <c>s.SubdivVbo</c> into <c>c.Hdr</c>, the mask and the scene depth, program <paramref name="p"/>'s terms staged
    /// once and its flow terms again where a draw's change.</summary>
    private static void VkFluidWaterDraws(VkBackend vk, CommandList cl, VkColourState c, VkFluidWaterState s, VkProg p,
                                          in Matrix4x4 vp, int* viewport, float near, float far, ReadOnlySpan<FluidDraw> draws,
                                          bool falls, ExtenderLog log)
    {
        int vw = viewport[2], vh = viewport[3];
        int arena0 = c.ArenaUsed;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try { VkFluidWaterTerms(p, in vp, viewport, near, far); }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        int pass = VkArenaPass();
        if (loose < 0 || pass < 0) return;
        PipelineId fallPipe = falls ? VkFluidWaterfallPipe(vk, s, p) : default;
        if (falls && fallPipe.IsNull) return;

        CommandList side = falls ? s.WaterfallSide ??= new CommandList("vulkan fluid waterfalls", WaterArenaBytes, log)
                                 : s.WaterSide ??= new CommandList("vulkan fluid water", WaterArenaBytes, log);
        side.Reset();
        side.SetViewport(0, 0, vw, vh);
        var push = new VkBatchPush { AlphaCut = AlloyClasses.Discard((byte)AlloyClass.Water) };
        side.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkBatchPush>(in push)));
        side.BindVertexBuffer(s.SubdivVbo);
        var depthState = new DepthState(true, !falls, WorldDepth.NearerOrEqual);
        // the terms staged the still flow; the waterfalls stage their own on their first draw
        Vector4 stagedFlow = falls ? new(float.NaN) : Vector4.Zero, stagedTune = falls ? new(float.NaN) : new(1f, 1f, 0f, 0f);
        Vector4 stagedMatter = falls ? new(float.NaN) : FluidWater.WaterMatter;
        Span<ImageBinding> own = stackalloc ImageBinding[1];
        bool haveBound = false, drewAny = false;
        FluidDraw bound = default;
        foreach (ref readonly FluidDraw d in draws)
        {
            if (falls || !haveBound || !FluidSameState(in bound, in d))
            {
                haveBound = false;
                PipelineId pipe = falls ? fallPipe : VkFluidSubdivPipe(vk, s, p, d.Blend, d.Cull);
                if (pipe.IsNull) continue;
                if (d.Flow != stagedFlow || d.Tune != stagedTune || d.Matter != stagedMatter)
                {
                    LooseBlock.Capture(p.Members, p.Block);
                    try
                    {
                        LooseBlock.Set(s.FlowLoc, d.Flow.X, d.Flow.Y, d.Flow.Z, d.Flow.W);
                        LooseBlock.Set(s.FlowTuneLoc, d.Tune.X, d.Tune.Y, d.Tune.Z, d.Tune.W);
                        LooseBlock.Set(s.MatterLoc, d.Matter.X, d.Matter.Y, d.Matter.Z, d.Matter.W);
                    }
                    finally { LooseBlock.EndCapture(); }
                    int nextLoose = VkArena(p.Block);
                    if (nextLoose < 0) continue;
                    loose = nextLoose;
                    stagedFlow = d.Flow;
                    stagedTune = d.Tune;
                    stagedMatter = d.Matter;
                }
                own[0] = d.FlowMap;
                VkBindSet(side, p, c, loose, pass, c.Slots, d.Tex, default, default, d.FlowMap.Image.IsNull ? default : own,
                          VkBindBy.Colour);
                side.SetPipeline(pipe);
                side.SetDepthState(depthState);
                side.SetRasterState(new RasterState(d.Cull));
                bound = d;
                haveBound = true;
            }
            side.Draw(d.Count, 1, d.First);
            drewAny = true;
        }

        if (drewAny)
        {
            ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
            var depth = new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
            VkFlushPass(cl, side, arena0, new RenderPassDesc(colors, depth), writesDepth: !falls);
        }
    }

    /// <summary>Two draws bind and draw alike: the same diffuse, blend, cull, flow map and flow terms.</summary>
    private static bool FluidSameState(in FluidDraw x, in FluidDraw y)
        => x.Tex == y.Tex && x.Blend == y.Blend && x.Cull == y.Cull && x.FlowMap.Image == y.FlowMap.Image
           && x.FlowMap.Sampler == y.FlowMap.Sampler && x.Flow == y.Flow && x.Tune == y.Tune && x.Matter == y.Matter;

    /// <summary>Ensure the ballistic splash particle graphics program exists and Rust holds it; Rust makes its pipeline
    /// the first frame it draws (<c>cx_alloy::fluid_fx</c>'s splash state).</summary>
    private static bool VkFluidSplashEnsure(VkBackend vk, VkFluidWaterState s, ExtenderLog log)
    {
        if (s.PartProg != null) return true;
        if (s.PartFailed) return false;
        string vsSrc = ShaderResource.Tokens(ShaderSource.Get(FluidWater.ShdPartVs + ".glsl"));
        string fsSrc = ShaderResource.Tokens(ShaderSource.Get(FluidWater.ShdPartFs + ".glsl"));
        VkProgramText t = WorldDepth.Translate(vsSrc, fsSrc, VkPrograms.Units);
        VkProg? p = VkBuild(vk, t, "fluid splash", false, log);
        if (p != null)
        {
            LooseBlock.Resolve(p.Names, () =>
            {
                s.PartVpLoc = LooseBlock.Loc("uVP");
                s.PartViewLoc = LooseBlock.Loc("uView");
                s.PartCamRightLoc = LooseBlock.Loc("uCamRight");
                s.PartCamUpLoc = LooseBlock.Loc("uCamUp");
                s.PartNearFarLoc = LooseBlock.Loc("uNearFar");
                s.PartCubesLoc = LooseBlock.Loc("uLocalCubes");
                s.PartFeat = Programs.FeatLocs();
            });
            if (VkRustProg(vk, p) != 0) { s.PartProg = p; return true; }
            VkProgFree(vk, p);
        }
        s.PartFailed = true;
        log.Always("AlloyRenderer: vk fluid splash particle graphics program did not build (logged above) -- splashes skipped");
        return false;
    }

    /// <summary>Draw GPU ballistic water splash particles indirect over <c>c.Hdr</c> right after the water pass.</summary>
    private static void VkFluidSplashPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 vp,
                                          in Matrix4x4 view, int* viewport, float near, float far, ExtenderLog log)
    {
        if (_capturing || !FluidWater.Active || !FluidWater.SplashesActive) return;
        VkFluidWaterState s = _vkFluid;
        if (s.Dev != vk || s.PartFailed || s.PartCs == null || s.PartsBuf.IsNull || s.CmdBuf.IsNull || s.Ubo.IsNull) return;
        if (!VkFluidSplashEnsure(vk, s, log)) return;
        int w = viewport[2], h = viewport[3];
        if (w <= 0 || h <= 0) return;
        if (!VkFluidCamBasis(in view, out Vector3 camRight, out Vector3 camUp)) return;

        // Splash particles read _vkWater.Dep (uFbDepth, already copied & in ShaderReadOnlyOptimal by VkWaterCopy),
        // avoiding a redundant full-screen D32F depth copy + barrier every frame.
        if (!_vkWater.Ready || _vkWater.Dep.IsNull) return;

        int arena0 = c.ArenaUsed;
        VkProg p = s.PartProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.PartVpLoc, vp);
            LooseBlock.Set(s.PartViewLoc, view);
            LooseBlock.Set(s.PartCamRightLoc, [camRight.X, camRight.Y, camRight.Z]);
            LooseBlock.Set(s.PartCamUpLoc, [camUp.X, camUp.Y, camUp.Z]);
            LooseBlock.Set(s.PartNearFarLoc, [near, far]);
            UploadFeatureTerms(s.PartFeat, viewport);
            LooseBlock.Set(s.PartFeat.Now, VkFrameNow);
            BindPass(s.PartCubesLoc, viewport, near, far);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        int pass = VkArenaPass();
        if (loose < 0 || pass < 0) return;
        VkFluidFxRecord(vk, cl, c, s, p, RustHost.FluidFxSplash, loose, pass, arena0, w, h);
    }

    /// <summary>The camera's right and up axes in world space from <paramref name="view"/>, unit length (the world X and
    /// Z axes for a degenerate one); false when the view does not invert.</summary>
    private static bool VkFluidCamBasis(in Matrix4x4 view, out Vector3 camRight, out Vector3 camUp)
    {
        camRight = camUp = default;
        if (!Matrix4x4.Invert(view, out Matrix4x4 camToWorld)) return false;
        camRight = new Vector3(camToWorld.M11, camToWorld.M12, camToWorld.M13);
        camUp = new Vector3(camToWorld.M21, camToWorld.M22, camToWorld.M23);
        float rl = camRight.Length(), ul = camUp.Length();
        camRight = rl > 1e-6f ? camRight / rl : Vector3.UnitX;
        camUp = ul > 1e-6f ? camUp / ul : Vector3.UnitZ;
        return true;
    }

    /// <summary>One step of the fluid effects recorded by Rust (<c>cx_alloy::fluid_fx</c>) once <paramref name="p"/>'s loose
    /// block is staged at <paramref name="loose"/> and the pass block at <paramref name="pass"/>: the splash's strips
    /// drawn indirect from <c>s.CmdBuf</c> over the scene colour, the mask and the scene depth, or the lens's triangle over
    /// the scene colour and the mask. <paramref name="warm"/> makes the step's pipeline and records nothing (the loading
    /// hold). False when the step sat out or the device refused the recording.</summary>
    private static bool VkFluidFxRecord(VkBackend vk, CommandList? cl, VkColourState c, VkFluidWaterState s, VkProg p, byte step,
                                        int loose, int pass, int arena0, int w, int h, bool warm = false)
    {
        bool splash = step == RustHost.FluidFxSplash;
        var f = new RustAlloyFluidFxFrame
        {
            Color = c.Hdr, React = c.React, Depth = splash ? c.Depth : default, W = w, H = h, DepthClear = WorldDepth.Clear,
            Prog = VkRustProg(vk, p), LooseAt = loose, LooseLen = p.Block.Length, Step = step,
            Compare = (byte)WorldDepth.NearerOrEqual, WritesReact = p.React ? (byte)1 : (byte)0, Warm = warm ? (byte)1 : (byte)0,
        };
        if (splash)
        {
            f.Parts = new BufferBinding(SsboSlots.FluidParts, s.PartsBuf);
            f.Cmd = new BufferBinding(SsboSlots.FluidCmd, s.CmdBuf);
            f.Commands = s.CmdBuf;
        }
        RustAlloyFrameBinds binds = default;
        if (!warm)
        {
            var reads = default(VkRustReads);
            VkRustRead(p, ref reads);
            int engine = (reads.Ubo & 1u << (int)VkUboKind.Engine) != 0 ? VkEngine() : -1;
            VkRustBinds(c, in reads, pass, engine, c.Slots, out binds);
        }

        RustAlloyFluidFxOut o;
        byte rec;
        fixed (byte* pa = c.ArenaBytes)
        {
            var arena = new RustAlloyArena { Bytes = pa, Cap = ArenaCap, From = arena0, Used = c.ArenaUsed, Align = c.Align, Buffer = c.Arena };
            rec = RustHost.cxrs_alloy_fluid_fx_record(vk.Handle, &f, &binds, &arena, &o);
            c.ArenaUsed = arena.Used;
        }
        if (rec != RustHost.PassRecorded || cl == null)
        {
            // a block staged for this call that no upload carried is staged again by its next reader
            if (c.PassAt >= arena0) c.PassAt = -1;
            if (c.EngineAt >= arena0) c.EngineAt = -1;
            return false;
        }
        cl.AppendRust(o.Bytes);
        VkBindTally.Count(splash ? VkBindBy.Effects : VkBindBy.Post);
        if (splash) c.WorldPasses++;
        return true;
    }

    /// <summary>Advance and draw body-drip droplets when no water tile is visible in the frustum so a character
    /// who walked away from a creek or turned away from water still drips smoothly while drying.</summary>
    private static void VkFluidDripOnlyPass(VkBackend vk, CommandList cl, VkColourState c, int w, int h,
                                            in Matrix4x4 vp, in Matrix4x4 view, int* viewport, float near, float far,
                                            ExtenderLog log)
    {
        if (_capturing || !FluidWater.Active || !FluidWater.SplashesActive) return;
        VkFluidWaterState s = _vkFluid;
        ref VkFluidArea a = ref s.Area.Current;
        if (FluidWater.HasActiveDrips) a.DripTailFrames = 120;
        else if (a.DripTailFrames > 0) a.DripTailFrames--;
        else return;

        if (s.Dev != vk || s.PartFailed || s.PartCs == null || s.PartsBuf.IsNull || s.CmdBuf.IsNull || s.Ubo.IsNull)
            return;

        int blockBytes = Std140.BlockBytes<FluidBlock>();
        int substeps = Math.Max(FluidWater.PendingSubsteps, 0);
        FluidWater.PackHeldBlock(out FluidBlock partFb);
        partFb.Time.X = substeps > 0 ? Math.Clamp(partFb.Time.X * substeps, 0f, 0.05f) : 0f;
        partFb.Counts.Z &= ~FluidWater.FlagReset;
        if (s.UboStage.Length < blockBytes) s.UboStage = new byte[blockBytes];
        Span<byte> partDst = s.UboStage.AsSpan(0, blockBytes);
        partDst.Clear();
        MemoryMarshal.Write(partDst, in partFb);
        a.UboBlockBytes = blockBytes;
        a.CurrentUboOffset = 0;
        a.UboFrame = _frameSeq;
        cl.UpdateBuffer(s.Ubo, 0, partDst);

        cl.BeginLabel("fluid drips cs"u8);
        ReadOnlySpan<uint> drawHdr = [4u, 0u, 0u, 0u];
        cl.UpdateBuffer(s.CmdBuf, 0, MemoryMarshal.AsBytes(drawHdr));
        int partCap = Math.Clamp(FluidWater.ParticleCap, 0, FluidWater.MaxParticles);
        if (partCap > 0)
        {
            ImageId curH = s.SimPing == 0 ? s.SimA : s.SimB;
            cl.SetPipeline(s.PartCs.Pipe);
            VkFluidBindCompute(cl, s.PartCs, s, c, 0, blockBytes, curH, default);
            cl.Dispatch((partCap + FluidPartGroup - 1) / FluidPartGroup);
        }
        cl.EndLabel();

        VkWaterState ws = VkWaterOn(vk);
        if (!VkWaterSnapshot(vk, cl, ws, RustHost.WaterCopyDepth | RustHost.WaterRead, w, h)) return;
        ws.Ready = true;

        cl.BeginLabel("fluid drips"u8);
        VkFluidSplashPass(vk, cl, c, in vp, in view, viewport, near, far, log);
        cl.EndLabel();
        VkWaterDone();
    }

    /// <summary>Sync cached water AABBs into <see cref="FluidWater"/> or clear them when the scene has no water slots.
    /// Returns true when <see cref="VkFluidSubdivSync"/> still needs to build subdivided water meshes for this area.</summary>
    private static bool VkFluidSyncCachedWaterBoxes(VkFluidWaterState s)
    {
        ref VkFluidArea a = ref s.Area.Current;
        if (_clsEnd[(int)AlloyClass.Water] <= _clsStart[(int)AlloyClass.Water])
        {
            if (a.SubdivReady || a.WaterBoxCount > 0)
            {
                a.SubdivReady = false;
                a.SubdivSig = 0;
                a.SubdivRunCount = 0;
                a.WaterfallRunCount = 0;
                a.SubdivVertCount = 0;
                a.WaterBoxCount = 0;
            }
            if (FluidWater.WaterBoxCount > 0) FluidWater.SetWaterBoxes(default);
            if (FluidWater.WaterfallCount > 0 || FluidWater.HasCapturedWaterfalls) FluidWater.ClearWaterfalls();
            a.OwnedSlotCount = 0;
            if (FluidWater.FluidOwnedCount > 0) FluidWater.ClearFluidOwned();
            return false;
        }
        if (a.SubdivReady && FluidWater.WaterBoxCount == 0 && a.WaterBoxCount > 0)
            FluidWater.SetWaterBoxes(s.WaterBoxScratch.AsSpan(0, a.WaterBoxCount));
        if (a.SubdivReady) VkFluidRepublishOwnedSlots(s);
        return !a.SubdivReady || a.WaterTableVer != FluidWater.WaterTableVersion;
    }

    /// <summary>Ensure subdivided water AABBs are synced into <see cref="FluidWater"/> even before any water draw runs,
    /// so underwater camera detection is live on frame 1 when looking straight down beneath the surface.</summary>
    private static void VkFluidEnsureWaterBoxes(VkBackend vk, CommandList cl, VkColourState c, ExtenderLog log)
    {
        VkFluidWaterState s = _vkFluid;
        if (s.Dev != vk) _vkFluid = s = new VkFluidWaterState { Dev = vk };
        if (VkFluidSyncCachedWaterBoxes(s))
            VkFluidSubdivSync(vk, s, _gBlendEnd, _gWaterEnd, log);
    }

    /// <summary>The fullscreen lens uses fixed targets and needs no visible surface. Try once
    /// during the hold, without simulating water or suppressing a later on-demand retry: the program is built and Rust
    /// makes its pipeline.</summary>
    private static void VkPrewarmUnderwater(VkBackend vk, ExtenderLog log)
    {
        VkFluidWaterState s = _vkFluid;
        if (s.Dev != vk) _vkFluid = s = new VkFluidWaterState { Dev = vk };
        if (s.UnderProg != null || s.UnderFailed || s.UnderWarmAttempted) return;
        s.UnderWarmAttempted = true;
        if (!VkFluidUnderwaterEnsure(vk, s, log)) { s.UnderFailed = false; return; }
        VkColourState c = _vkc;
        VkFluidFxRecord(vk, null, c, s, s.UnderProg!, RustHost.FluidFxLens, -1, -1, c.ArenaUsed, 0, 0, warm: true);
    }

    /// <summary>Ensure the fullscreen underwater and split-lens meniscus graphics program exists and Rust holds it; Rust
    /// makes its pipeline (<c>cx_alloy::fluid_fx</c>'s lens state).</summary>
    private static bool VkFluidUnderwaterEnsure(VkBackend vk, VkFluidWaterState s, ExtenderLog log)
    {
        if (s.UnderProg != null) return true;
        if (s.UnderFailed) return false;
        string vsSrc = ShaderResource.Tokens(ShaderStages.Source(PostChain.ShdPostVs));
        string fsSrc = ShaderResource.Tokens(ShaderSource.Get(FluidWater.ShdUnderFs + ".glsl"));
        VkProgramText t = WorldDepth.Translate(vsSrc, fsSrc, VkPrograms.Units);
        VkProg? p = VkBuild(vk, t, "fluid underwater", false, log);
        if (p != null)
        {
            LooseBlock.Resolve(p.Names, () =>
            {
                s.UnderInvVpLoc = LooseBlock.Loc("uInvVp");
                s.UnderEyeLoc = LooseBlock.Loc("uEye");
                s.UnderNearFarLoc = LooseBlock.Loc("uNearFar");
                s.UnderParamsLoc = LooseBlock.Loc("uUnderParams");
                s.UnderCamRightLoc = LooseBlock.Loc("uUnderCamRight");
                s.UnderCamUpLoc = LooseBlock.Loc("uUnderCamUp");
            });
            if (VkRustProg(vk, p) != 0) { s.UnderProg = p; return true; }
            VkProgFree(vk, p);
        }
        s.UnderFailed = true;
        log.Always("AlloyRenderer: vk fluid underwater graphics program did not build (logged above) -- underwater lens skipped");
        return false;
    }

    /// <summary>Composite physically-based underwater absorption, caustics, god-rays, suspended motes,
    /// split-lens dome meniscus, and emerging wet-lens droplets into <c>c.Hdr</c> + <c>c.React</c>.</summary>
    private static void VkFluidUnderwaterPass(VkBackend vk, CommandList cl, VkColourState c, int w, int h,
                                              in Matrix4x4 view, int* viewport, float near, float far, ExtenderLog log)
    {
        if (_capturing || !FluidWater.Active || !FluidWater.CameraUnderwaterActive || c.MainInvVp == default)
            return;
        if (w <= 0 || h <= 0) return;
        VkFluidWaterState s = _vkFluid;
        if (s.Dev != vk) _vkFluid = s = new VkFluidWaterState { Dev = vk };
        if (!VkFluidWaterProgramEnsure(vk, log) || !VkFluidUnderwaterEnsure(vk, s, log))
            return;

        VkWaterState ws = VkWaterOn(vk);
        if (!VkWaterSamplers(vk, ws)) return;

        // Ensure CxFluid UBO is fresh this frame even when no water tile ran earlier (e.g. looking straight down or surfacing).
        ref VkFluidArea a = ref s.Area.Current;
        if (s.Ubo.IsNull || a.UboBlockBytes == 0 || a.UboFrame != _frameSeq)
        {
            int blockBytes = Std140.BlockBytes<FluidBlock>();
            if (HeldBuffer.Doubled(vk, ref s.Ubo, ref s.UboCap, blockBytes, BufferUse.Uniform, MemoryKind.Upload, "vk fluid ubo"))
            {
                if (s.UboStage.Length < blockBytes) s.UboStage = new byte[blockBytes];
                FluidWater.PackHeldBlock(out FluidBlock fb);
                fb.Counts.Z &= ~FluidWater.FlagReset;
                Span<byte> dst = s.UboStage.AsSpan(0, blockBytes);
                dst.Clear();
                MemoryMarshal.Write(dst, in fb);
                a.UboBlockBytes = blockBytes;
                a.CurrentUboOffset = 0;
                a.UboFrame = _frameSeq;
                cl.UpdateBuffer(s.Ubo, 0, dst);
            }
        }

        if (!VkFluidCamBasis(in view, out Vector3 camRight, out Vector3 camUp)) return;

        cl.BeginLabel("fluid underwater"u8);
        if (!VkWaterSnapshot(vk, cl, ws, RustHost.WaterCopyColour | RustHost.WaterCopyDepth | RustHost.WaterRead, w, h))
        {
            cl.EndLabel();
            return;
        }
        ws.Ready = true;

        int arena0 = c.ArenaUsed;
        VkProg p = s.UnderProg!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.UnderInvVpLoc, c.MainInvVp);
            LooseBlock.Set(s.UnderEyeLoc, EyePos);
            LooseBlock.Set(s.UnderNearFarLoc, [near, far]);
            LooseBlock.Set(s.UnderParamsLoc,
                           FluidWater.CameraWaterZ,
                           FluidWater.CameraLensWet,
                           FluidWater.CameraOverWater ? 1f : 0f,
                           FluidWater.CameraSubmergeFrac);
            LooseBlock.Set(s.UnderCamRightLoc, camRight);
            LooseBlock.Set(s.UnderCamUpLoc, camUp);
            StagePass(viewport, near, far);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        int pass = VkArenaPass();
        if (loose >= 0 && pass >= 0)
            VkFluidFxRecord(vk, cl, c, s, p, RustHost.FluidFxLens, loose, pass, arena0, w, h);
        VkWaterDone();
        cl.EndLabel();
    }
}
