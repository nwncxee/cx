using System;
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
/// The one framebuffer copy (<see cref="PassId.FbCopy"/>) and the water class (<see cref="PassId.WaterOwned"/>) on
/// Vulkan: the scene colour and depth snapshotted into a pair of their own, then the water batches drawn from them
/// through the same stage GL compiles. A refused snapshot or program stands the class down, which is the hole Vulkan
/// drew before this existed.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The water class's resources on one device, replaced whole with the device, plus this frame's camera
    /// (the stage marches in view space) and the snapshot's readiness.</summary>
    private sealed class VkWaterState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        /// <summary>The snapshot pair as Rust's last copy answered it: the scene colour and depth as everything up to
        /// the copy left them, at <c>W</c> x <c>H</c>.</summary>
        public ImageId Col, Dep;
        public int W, H;
        public bool Failed;
        /// <summary>The snapshot holds this frame's scene and the water / content binds may read it.</summary>
        public bool Ready;
        /// <summary>Stock <see cref="VkPrograms.Id.Water"/> has both its compiled program and <c>solid_noise</c>.</summary>
        public bool NoiseReady;
        /// <summary>This frame's env map is on Vulkan, so <c>uEnvOk</c> is honest.</summary>
        public bool EnvLive;
        /// <summary>Rust's samplers (<c>cx_alloy::water</c> owns them, and the pair): linear and clamped for the pair
        /// and the env map, linear and repeating for the noise.</summary>
        public SamplerId Snap, Noise;
        /// <summary>This frame's view and projection, latched at the frame's head: the Vulkan frame carries no
        /// matrices past its view-projection.</summary>
        public Matrix4x4 View, Proj;
        /// <summary>The stage's own locations, past the ones a plain program's build resolves.</summary>
        public int ViewLoc = -1, ProjLoc = -1, NearFar = -1, EnvOk = -1, CubeCount = -1, Splash = -1;
        public int PrewarmMask;
        /// <summary>Dedicated slot-index storage buffer and CPU scratch arrays for <c>VkWaterCover</c> so overhead
        /// static water roofs draw 360° unculled without mutating the colour frame's slot buffer or draw tallies.</summary>
        public BufferId CoverSlots;
        public long CoverSlotCap;
        public int[] CoverSlotList = [], CoverCount = [], CoverBase = [];
        public nint[] CoverOff = [];
        public byte[] CoverFmt = [];
        /// <summary>The cover's own draw table (<see cref="VkWorldOwnDraws"/>), ordered by format: entry k an index count,
        /// an index byte offset and a base vertex, its slot at k in <see cref="CoverSlots"/>.</summary>
        public int[] CoverOrderSlot = [], CoverOrderCount = [], CoverOrderBase = [];
        public nint[] CoverOrderOff = [];
    }

    private static VkWaterState _vkWater = new();

    /// <summary><c>cx_alloy::world::kind::WATER_COVER</c>.</summary>
    private const byte WorldKindWaterCover = 30;

    /// <summary>The cover's first <paramref name="n"/> ordered entries, <paramref name="fmtCount"/> of each arena format
    /// in turn, stamped into layer <paramref name="layer"/> of <paramref name="cascades"/> through the world pass's water
    /// cover kind: the depth program over GL's depth under <paramref name="coverVp"/>, both faces, clamped where the
    /// device clamps, kept nearer-or-equal. False when the slot buffer, the arena or the recording refused.</summary>
    private static bool VkWaterCoverRecord(VkBackend vk, CommandList cl, VkWaterState w, ReadOnlySpan<int> fmtCount, int n,
                                           ImageId cascades, int layer, int size, in Matrix4x4 coverVp)
    {
        VkColourState s = _vkc;
        if (s.Progs[(int)VkPrograms.Id.Depth] is not { } p) return false;
        ulong prog = VkRustProg(vk, p);
        if (prog == 0) return false;
        if (!HeldBuffer.Doubled(vk, ref w.CoverSlots, ref w.CoverSlotCap, (long)n * sizeof(int),
                                BufferUse.Storage, MemoryKind.Upload, "vk water cover slots"))
            return false;
        cl.UpdateBuffer(w.CoverSlots, 0, MemoryMarshal.AsBytes(w.CoverOrderSlot.AsSpan(0, n)));
        int arena0 = s.ArenaUsed;
        VkWorldBegin(WorldKindWaterCover);
        VkWorldOwnDraws(w.CoverOrderCount, w.CoverOrderOff, w.CoverOrderBase);
        int* viewport = stackalloc int[4] { 0, 0, size, size };
        Matrix4x4 vp = WorldDepth.FoldGl(coverVp);
        if (!VkWorldBind(_vkWorld, s, p, prog, 0, in vp, viewport, 0f, 0f))
        {
            VkWorldAbandon(arena0);
            return false;
        }
        var depth = new DepthState(true, true, GlDepth.NearerOrEqual);
        var raster = new RasterState(CullMode.None, DepthClamp: vk.HasDepthClamp);
        var push = new VkBatchPush { AlphaCut = -1f };
        for (int f = 0, start = 0; f < MeshArena.Formats; start += fmtCount[f++])
            if (fmtCount[f] > 0 && !MeshArena.VkVbo((MeshArena.Fmt)f).IsNull)
                VkWorldRun(f, start, fmtCount[f], w.CoverSlots, depth, raster, VkTargets.CoverDepth, in push);
        if (_vkWorld.NBatches == 0)
        {
            VkWorldAbandon(arena0);
            return true;
        }
        return VkWorldFlush(cl, s, arena0, default, new DepthAttachment(cascades, 0, layer, LoadOp.Load, StoreOp.Store, GlDepth.Clear),
                            size, size, indirect: false, phase: 0);
    }

    /// <summary>Drop the compiled Vulkan water stage on <paramref name="vk"/> while preserving snapshot targets and samplers.
    /// On a content edge, keep the standing water program and its warm pipelines when the spliced GLSL text is unchanged.</summary>
    private static void VkWaterDropPrograms(VkBackend vk, bool contentEdge = false)
    {
        VkWaterState s = _vkWater;
        if (s.Dev != vk) return;
        if (contentEdge && s.Prog != null && _log is ExtenderLog log)
        {
            VkProg? next = VkBuild(vk, VkPrograms.Id.Water, log, reuse: s.Prog);
            if (ReferenceEquals(next, s.Prog)) return;
            if (next != null) { VkProgFree(vk, s.Prog); s.Prog = next; s.Failed = false; VkWaterLocs(next, s); return; }
        }
        VkProgFree(vk, s.Prog);
        s.Prog = null;
        s.Failed = false;
    }

    /// <summary>The frame's camera for the Vulkan water stage, latched where GL's water pass takes it from its
    /// own arguments.</summary>
    internal static void VkFrameCamera(in Matrix4x4 view, in Matrix4x4 proj)
    {
        _vkWater.View = view;
        _vkWater.Proj = WorldDepth.Unfold(proj);   // the march is stock's, in GL's clip z
    }

    /// <summary>A snapshot or engine texture the water stage reads, or the null id when the class is not drawing:
    /// every other stage on Vulkan reads these slots as the stand-in of their type.</summary>
    private static ImageId VkWaterTex(string name)
    {
        VkWaterState w = _vkWater;
        if (!w.Ready) return default;
        return name switch
        {
            "uFbColor" => w.Col,
            "uFbDepth" => w.Dep,
            "uNoise" => VkTextures.Image(FrameSnapshot.Noise),
            _ => w.EnvLive ? VkTextures.Image(AlloyEnvMap.Tid()) : default,
        };
    }

    /// <summary>The sampler a water read takes: the colour copy filters linearly, the <c>D32F</c> depth copy uses
    /// nearest filtering (Vulkan 1.3 does not guarantee linear filtering on <c>D32F</c>), and noise repeats.</summary>
    private static SamplerId VkWaterSampler(string name)
        => name == "uNoise" ? _vkWater.Noise : name == "uFbDepth" ? _vkc.Raw : _vkWater.Snap;

    /// <summary>Does <paramref name="name"/> name one of the water stage's own reads?</summary>
    private static bool VkIsWaterTex(string name)
        => name is "uFbColor" or "uFbDepth" or "uNoise" or "uEnvMap";

    /// <summary>The scene colour and depth into the snapshot pair, recorded between the blended pass and the water
    /// one as <see cref="PassId.FbCopy"/> sits. False (logged) = no snapshot, so the class sits out this frame.</summary>
    private static bool VkWaterCopy(VkBackend vk, CommandList cl, int w, int h, ExtenderLog log)
    {
        VkWaterState s = VkWaterOn(vk);
        s.Ready = false;
        s.NoiseReady = false;
        if (!FluidWater.Active) VkFluidWaterRelease(vk);
        if (!FrameSnapshot.Usable || !_waterArmed) return false;
        bool anyHosted = false, anyStock = false;
        for (int g = _gBlendEnd; g < _gWaterEnd; g++)
        {
            if (_gCls[g] != (byte)AlloyClass.Water) continue;
            if (VkWaterIsHostedContent(_gFeat[g])) anyHosted = true;
            else anyStock = true;
        }
        if (!anyStock && FluidWater.Active && _vkFluid.Area.Current.WaterfallRunCount > 0)
            anyStock = true;
        bool fluidReady = anyStock && FluidWater.Active && VkFluidWaterProgramEnsure(vk, log) && VkWaterSamplers(vk, s);
        if (anyStock && !fluidReady && !s.Failed) VkWaterProgramEnsure(vk, s, log);
        bool env = !VkTextures.Image(AlloyEnvMap.Tid()).IsNull;
        // Rust gates the class (the wave field IS the solid_noise texture at four scales, so stock water sits out
        // without it, while sample_framebuffer 2 content needs only the snapshot), then copies and hands over the pair
        var f = new RustAlloyWaterFrame
        {
            W = w, H = h, Mode = RustHost.WaterCopyColour | RustHost.WaterCopyDepth | RustHost.WaterRead, Class = 1,
            AnyHosted = anyHosted ? (byte)1 : (byte)0, AnyStock = anyStock ? (byte)1 : (byte)0,
            StockProg = (fluidReady ? _vkFluid.WaterProg != null : !s.Failed && s.Prog != null) ? (byte)1 : (byte)0,
            Noise = FrameSnapshot.Noise != 0 ? (byte)1 : (byte)0, Env = env ? (byte)1 : (byte)0,
        };
        bool snapped = VkWaterSnap(vk, cl, s, f, out bool noiseReady);
        s.NoiseReady = noiseReady;
        if (!snapped) return false;
        if (fluidReady)
        {
            VkFluidWaterStep(vk, cl, _vkc, log);
            ref VkFluidArea fa = ref _vkFluid.Area.Current;
            if (!s.Failed && (!fa.SubdivReady || fa.SubdivRunCount <= 0 || VkWaterAnyStockGroup()))
                VkWaterProgramEnsure(vk, s, log);
        }
        s.EnvLive = env;
        s.Ready = true;
        return true;
    }

    /// <summary>The water state on <paramref name="vk"/>, replaced whole on a new device (the camera carries over).</summary>
    private static VkWaterState VkWaterOn(VkBackend vk)
    {
        VkWaterState s = _vkWater;
        if (s.Dev != vk) _vkWater = s = new VkWaterState { Dev = vk, View = s.View, Proj = s.Proj };
        return s;
    }

    /// <summary>Rust's two water samplers, asked once per device. False while one is refused.</summary>
    private static bool VkWaterSamplers(VkBackend vk, VkWaterState s)
    {
        if (!s.Snap.IsNull && !s.Noise.IsNull) return true;
        RustAlloyWaterOut o;
        if (RustHost.cxrs_alloy_water_samplers(vk.Handle, &o) != RustHost.PassWaterReady) return false;
        (s.Snap, s.Noise) = (new SamplerId(o.Snap), new SamplerId(o.Noise));
        return true;
    }

    /// <summary>A snapshot of the scene colour and depth into the pair for a drip, waterfall or underwater frame,
    /// <paramref name="mode"/> naming the halves (<c>RustHost.Water*</c>). False when there is none this frame.</summary>
    private static bool VkWaterSnapshot(VkBackend vk, CommandList cl, VkWaterState s, byte mode, int w, int h)
        => VkWaterSnap(vk, cl, s, new RustAlloyWaterFrame { W = w, H = h, Mode = mode }, out _);

    /// <summary>Rust's snapshot (<c>cx_alloy::water</c>): the pair at the frame's size, the copies over the whole
    /// frame, their hand-over for sampling, and for the class its gate. Spliced into <paramref name="cl"/>; the room
    /// it asks for is made here. False when no snapshot was recorded (gated out, refused, logged by Rust).</summary>
    private static bool VkWaterSnap(VkBackend vk, CommandList cl, VkWaterState s, RustAlloyWaterFrame f, out bool noiseReady)
    {
        VkColourState c = _vkc;
        (f.Hdr, f.Depth) = (c.Hdr.Value, c.Depth.Value);
        RustAlloyWaterOut o = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < WaterSnapRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            byte status = RustHost.cxrs_alloy_water_record(vk.Handle, &f, &o);
            noiseReady = o.NoiseReady != 0;
            if (status == RustHost.PassRecorded)
            {
                cl.AppendRust(o.Bytes);
                (s.Col, s.Dep, s.W, s.H) = (new ImageId(o.Col), new ImageId(o.Dep), f.W, f.H);
                (s.Snap, s.Noise) = (new SamplerId(o.Snap), new SamplerId(o.Noise));
                return true;
            }
            if (status != RustHost.PassNeedRoom || !vk.MakeRoom((long)f.W * f.H * 12, ref evictions, ref lastTry)) return false;
        }
        noiseReady = o.NoiseReady != 0;
        return false;
    }

    /// <summary>Rounds of room-making a snapshot takes before it gives up (each evicts, the last tries for good).</summary>
    private const int WaterSnapRounds = 72;

    /// <summary>The water stage and its samplers, independent of viewport target sizes. False when refused.</summary>
    private static bool VkWaterProgramEnsure(VkBackend vk, VkWaterState s, ExtenderLog log)
    {
        if (s.Failed) return false;
        if (s.Prog != null) return true;
        bool samplers = VkWaterSamplers(vk, s);
        s.Prog = VkBuild(vk, VkPrograms.Id.Water, log);
        if (s.Prog == null || !samplers)
        {
            VkWaterDropPrograms(vk);
            s.Failed = true;
            log.Always("AlloyRenderer: the Vulkan water stage did not build (logged above) -- the water class is "
                     + "NOT DRAWN this session, as it was before the stage ported");
            return false;
        }
        VkWaterLocs(s.Prog, s);
        return true;
    }

    /// <summary>Under the loading hold: build the water program and prewarm its forward pipelines across live arena
    /// formats within <paramref name="deadlineTicks"/> without creating viewport targets. True when done.</summary>
    internal static bool VkWaterPrewarmStep(VkBackend vk, long deadlineTicks, ExtenderLog log)
    {
        VkWaterState s = VkWaterOn(vk);
        bool needProg = s.Prog == null && !s.Failed;
        if (!VkWaterProgramEnsure(vk, s, log) || s.Prog == null) return true;
        if (needProg && Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        VkColourState c = _vkc;
        if (c.Dev != vk) return true;
        for (int f = 0; f < MeshArena.Formats; f++)
        {
            if ((s.PrewarmMask & (1 << f)) != 0 || MeshArena.VkVbo((MeshArena.Fmt)f).IsNull || c.Layouts[f].IsNull) continue;
            VkPipeline(s.Prog, f, VkTargets.Forward, 0);
            s.PrewarmMask |= 1 << f;
            if (Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        return true;
    }

    /// <summary>The stage's own uniforms, resolved against its loose block.</summary>
    private static void VkWaterLocs(VkProg p, VkWaterState s)
    {
        LooseBlock.Resolve(p.Names, () =>
        {
            s.ViewLoc = LooseBlock.Loc("uView");
            s.ProjLoc = LooseBlock.Loc("uProj");
            s.NearFar = LooseBlock.Loc("uNearFar");
            s.EnvOk = LooseBlock.Loc("uEnvOk");
            s.Splash = LooseBlock.Loc("uSplash");
            s.CubeCount = LooseBlock.Loc("uLocalCubes");
        });
    }

    /// <summary>The water stage's terms into the open capture, as <c>Issue</c>'s water arm sets them: this pass's
    /// own view and projection (the march is in view space), the near/far it linearises depth with, the env switch
    /// and the shared pass block. Inside <see cref="VkBindProgram"/>'s capture.</summary>
    private static void VkWaterTerms(VkProg p, in Matrix4x4 vp, int* viewport, float near, float far)
    {
        VkWaterState s = _vkWater;
        LooseBlock.Set(p.Vp, vp);
        LooseBlock.Set(s.ViewLoc, s.View);
        LooseBlock.Set(s.ProjLoc, s.Proj);
        LooseBlock.Set(s.NearFar, [near, far]);
        LooseBlock.Set(p.Viz, _capturing ? 0 : _lightViz);
        LooseBlock.Set(s.EnvOk, s.EnvLive ? 1 : 0);
        LooseBlock.Set(s.Splash, Weather.SplashRate(_capturing));
        UploadFeatureTerms(p.F, viewport);
        BindPass(s.CubeCount, viewport, near, far);
    }

    /// <summary>Is <paramref name="feat"/> a hosted <c>sample_framebuffer 2</c> custom content shader for
    /// <see cref="AlloyClass.Water"/>? Only pairs explicitly flagged by a <c>sample_framebuffer 2</c> material
    /// (<see cref="ContentPrograms.IsWaterWanted"/>) and not settled as plain/refused host here; regular
    /// <c>renderhint water</c> / <c>bumpyshinytexture</c> planes always draw stock water and never run custom
    /// shaders in forward stage.</summary>
    internal static bool VkWaterIsHostedContent(int feat)
        => ShaderFeatures.IsContent(feat) && ContentPrograms.IsWaterWanted(feat) && !ContentPrograms.IsPlain(feat);

    /// <summary>Whether a hosted <c>sample_framebuffer 2</c> content batch writes depth: additive effects
    /// (<c>blending additive</c>, dst = <see cref="Issue.AuroraOne"/>) leave depth untouched; non-additive
    /// refraction/volume shaders write depth (including rewritten <c>gl_FragDepth</c>).</summary>
    internal static bool VkWaterContentDepthWrite(byte dst) => dst != Issue.AuroraOne;

    /// <summary>The routing verdict for one <see cref="AlloyClass.Water"/> batch: stock water requires both the
    /// snapshot and <c>solid_noise</c>, whereas custom <c>sample_framebuffer 2</c> content shaders route strictly to
    /// <see cref="ContentPrograms"/> and skip rather than falling back to stock water while compiling. While the
    /// subdivided fluid surface draws, a batch it owns is left to it (<see cref="VkWaterRoute.Fluid"/>); a water batch
    /// it does not own (an upright bumpy-shiny pane, a slot past the vertex budget) still draws stock.</summary>
    internal enum VkWaterRoute : byte { Skip, HostedContent, StockWater, Fluid }

    /// <inheritdoc cref="VkWaterRoute"/>
    internal static VkWaterRoute VkWaterRouteFor(bool isContent, bool hostedReady, bool snapshotReady, bool noiseReady,
                                                 bool fluidDraws = false, bool fluidOwned = false)
        => !snapshotReady ? VkWaterRoute.Skip
         : isContent ? (hostedReady ? VkWaterRoute.HostedContent : VkWaterRoute.Skip)
         : fluidDraws && fluidOwned ? VkWaterRoute.Fluid
         : noiseReady ? VkWaterRoute.StockWater : VkWaterRoute.Skip;

    /// <summary>Does the subdivided fluid surface draw this frame? Then <see cref="FluidWater.IsFluidOwnedSlot"/>
    /// splits the water class between it and stock water.</summary>
    private static bool VkWaterFluidDraws(VkWaterState s)
        => FluidWater.Active && s.NoiseReady && _vkFluid.WaterProg != null
        && _vkFluid.Area.Current.SubdivReady && _vkFluid.Area.Current.SubdivRunCount > 0;

    /// <summary>Is water group <paramref name="g"/> one the fluid path owns? Batches cut water groups on ownership
    /// (<c>KeyFluid</c>), so the first draw's slot speaks for the group.</summary>
    private static bool VkWaterGroupFluidOwned(int g)
        => _gLen[g] > 0 && FluidWater.IsFluidOwnedSlot(_dSlot[_gStart[g]]);

    /// <summary>Is any non-hosted water group left for the stock program while the fluid surface draws?</summary>
    private static bool VkWaterAnyStockGroup()
    {
        for (int g = _gBlendEnd; g < _gWaterEnd; g++)
            if (_gCls[g] == (byte)AlloyClass.Water && !VkWaterIsHostedContent(_gFeat[g]) && !VkWaterGroupFluidOwned(g))
                return true;
        return false;
    }

    /// <summary>The water class, gathered for Rust's world pass: hosted <c>sample_framebuffer 2</c> content shaders draw
    /// through <see cref="ContentPrograms"/>, subdivided fluid water draws through <see cref="VkPrograms.Id.WaterFluid"/>,
    /// and plain stock water draws through <see cref="VkPrograms.Id.Water"/>.</summary>
    private static bool VkWaterIssue(ref VkBound b, int from, int to, in Matrix4x4 vp, int* viewport,
                                     float near, float far, bool indirect, out bool drew)
    {
        drew = false;
        VkWaterState s = _vkWater;
        VkColourState c = _vkc;
        if (!s.Ready) return true;
        BufferId slots = indirect ? CullPassVk.Slots(CullPassVk.PhaseColour) : c.Slots;
        var push = new VkBatchPush();
        bool drawFluidSubdiv = VkWaterFluidDraws(s);
        for (int g = from; g < to; g++)
        {
            byte cls = _gCls[g];
            if (cls != (byte)AlloyClass.Water) { c.Skipped += _gLen[g]; continue; }
            int feat = _gFeat[g];
            bool isContent = VkWaterIsHostedContent(feat);
            bool fluidOwned = drawFluidSubdiv && !isContent && VkWaterGroupFluidOwned(g);
            bool blend = AlloyClasses.Blends(cls);
            int blendKey = blend ? 1 + Math.Min((int)_gSrc[g], 7) * 8 + Math.Min((int)_gDst[g], 7) : 0;
            push.AlphaCut = AlloyClasses.Discard(cls);
            VkProg? cp = null;
            if (isContent && ContentPrograms.AskReady(feat))
                cp = VkContent(feat, ContentVariant.Forward);
            VkWaterRoute route = VkWaterRouteFor(isContent, cp != null, s.Ready, s.NoiseReady && s.Prog != null,
                                                 drawFluidSubdiv, fluidOwned);
            if (route == VkWaterRoute.Fluid) continue;
            if (route == VkWaterRoute.Skip) { c.Skipped += _gLen[g]; continue; }
            VkProg prog = route == VkWaterRoute.HostedContent ? cp! : s.Prog!;
            bool depthWrite = route == VkWaterRoute.HostedContent ? VkWaterContentDepthWrite(_gDst[g]) : true;
            int tex = route == VkWaterRoute.HostedContent ? (prog.TexBound ? _gTex[g] : 0) : _gTex[g];
            if (!VkWorldBatch(ref b, prog, g, VkTargets.Forward, blendKey,
                              new DepthState(true, depthWrite, WorldDepth.NearerOrEqual),
                              VkRaster(g), slots, tex, in push, in vp, viewport, near, far, indirect, WorldTagCounted))
                continue;
            drew = true;
            Counters._batches++;
            Counters._draws += _gLen[g];
            Counters._drawsByClass[cls] += _gLen[g];
        }
        return true;
    }

    /// <summary>Does a water-class batch occlude overhead rain/snow in the cover map (<c>weather.waterroof</c>)?
    /// Opaque/alpha water planes shed snow; additive distortion spells (<c>dst == AuroraOne</c>) do not.</summary>
    internal static bool VkWaterShedsCover(byte cls, byte dst)
        => cls == (byte)AlloyClass.Water && VkWaterContentDepthWrite(dst);

    /// <summary>The copy's readers and the class's draw are done: the snapshot is no longer bound.</summary>
    private static void VkWaterDone()
    {
        _vkWater.Ready = false;
        _vkWater.NoiseReady = false;
    }

    /// <summary>Off-device: the snapshot pair matches the scene targets it is copied from, the colour half filters
    /// linearly while the <c>D32F</c> depth half uses nearest filtering (Vulkan 1.3 does not guarantee linear
    /// filtering on <c>D32F</c>), and hosted content environments derive FOV from <c>uEngProj[1][1]</c>. Oracles:
    /// the embedded GLSL text and hand-written routing tables.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void VkWaterSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.VkWaterSelfCheck");
        check.Expect(RustHost.cxrs_alloy_water_abi_size(0) == (nuint)sizeof(RustAlloyWaterFrame)
                  && RustHost.cxrs_alloy_water_abi_size(1) == (nuint)sizeof(RustAlloyWaterOut),
            "the snapshot's frame and answer match cx_alloy::water's");
        // the frame binds' size is held to Rust's by SkyStage.SelfCheck; these hold the enums to that size
        check.Expect(sizeof(RustAlloyUboKinds) / sizeof(BufferBinding) == Enum.GetValues<VkUboKind>().Length
                  && sizeof(RustAlloySsboKinds) / sizeof(BufferBinding) == Enum.GetValues<VkSsboKind>().Length
                  && sizeof(RustAlloySampledKinds) / sizeof(ImageBinding) == Enum.GetValues<VkSampledKind>().Length
                  && sizeof(RustAlloyStandIns) / sizeof(ImageBinding) == Enum.GetValues<VkStandInKind>().Length
                  && (int)VkSampledKind.CustomName == Enum.GetValues<VkSampledKind>().Length - 1,
            "Rust's bind plan knows every binding kind this enum has (cx_alloy::colour::plan refuses a program that names another)");
        string head = ShaderSource.Get("cx_water_fhead.glsl"), main = ShaderSource.Get("cx_water_fmain.glsl");
        check.Expect(head.Contains("uniform sampler2D uFbColor;") && head.Contains("uniform sampler2D uFbDepth;"),
            "the stage reads the snapshot pair as two 2D samplers");
        check.Expect(main.Contains("texture(uFbColor, uv).rgb") && main.Contains("CxMarchZ(uFbDepth, uNearFar, uv)"),
            "...reading uFbColor linearly and uFbDepth through CxMarchZ with a nearest D32F sampler");
        string conFs = ShaderSource.Get("cx_content_f.glsl");
        check.Expect(conFs.Contains("#define fNDCToView (uEngProj[1][1]") && !conFs.Contains("#define fNDCToView 0.414214"),
            "hosted framebuffer content shaders (e.g. fsteleart) derive fNDCToView from live uEngProj[1][1]");
        check.Expect(head.Contains("uniform sampler2D uNoise;") && head.Contains("uniform int uEnvOk;"),
            "the wave field is the solid_noise texture and the env term is a switch, not a black texel");
        check.Expect(Weather.RippleLib.Contains("uniform float uSplash;"),
            "the rain impact rings on Vulkan: the water's rate is set and the ripple tile is bound by name");
        check.Expect(main.Contains("float CxWaterBodyShadow(")
                  && main.Contains("CxWaterBodyShadow(rawTr)")
                  && main.Contains("cxDiffShadow = bodyShW;")
                  && main.Contains("cxDiffShadow = 1.0;")
                  && main.Contains("sunWrap * sunBodyVis")
                  && main.Contains("sunRaw * sunVis")
                  && main.Contains("DiffuseLight = uAreaDiffuse * sunRaw + pointDiffuse;"),
            "water suppresses shallow and visible-bed double shadows on body scatter and env sky reflections using pre-fog transmittance while keeping direct glints shadowed");
        check.Expect(VkWaterRouteFor(isContent: true, hostedReady: true, snapshotReady: true, noiseReady: false) == VkWaterRoute.HostedContent,
            "hosted sample_framebuffer 2 content draws when the snapshot is ready even without solid_noise");
        check.Expect(VkWaterRouteFor(isContent: true, hostedReady: false, snapshotReady: true, noiseReady: true) == VkWaterRoute.Skip,
            "hosted sample_framebuffer 2 content skips while compiling instead of falling back to stock water");
        check.Expect(VkWaterRouteFor(isContent: true, hostedReady: true, snapshotReady: false, noiseReady: true) == VkWaterRoute.Skip,
            "hosted sample_framebuffer 2 content skips when the framebuffer snapshot was not captured");
        check.Expect(VkWaterRouteFor(isContent: false, hostedReady: false, snapshotReady: true, noiseReady: false) == VkWaterRoute.Skip
                  && VkWaterRouteFor(isContent: false, hostedReady: false, snapshotReady: true, noiseReady: true) == VkWaterRoute.StockWater,
            "stock water requires both the snapshot and solid_noise");
        check.Expect(VkWaterRouteFor(isContent: false, hostedReady: false, snapshotReady: true, noiseReady: true,
                                     fluidDraws: true, fluidOwned: true) == VkWaterRoute.Fluid,
            "a water batch the subdivided fluid surface owns is left to it while the surface draws");
        check.Expect(VkWaterRouteFor(isContent: false, hostedReady: false, snapshotReady: true, noiseReady: true,
                                     fluidDraws: true, fluidOwned: false) == VkWaterRoute.StockWater,
            "a water batch the fluid surface does not own (an upright bumpy-shiny pane) still draws stock water in fluid mode");
        check.Expect(VkWaterRouteFor(isContent: false, hostedReady: false, snapshotReady: true, noiseReady: true,
                                     fluidDraws: false, fluidOwned: true) == VkWaterRoute.StockWater
                  && VkWaterRouteFor(isContent: true, hostedReady: true, snapshotReady: true, noiseReady: false,
                                     fluidDraws: true, fluidOwned: true) == VkWaterRoute.HostedContent,
            "ownership only matters while the fluid surface draws, and hosted content ignores it");
        check.Expect(!VkWaterContentDepthWrite(Issue.AuroraOne) && VkWaterContentDepthWrite(Issue.AuroraOneMinusSrcAlpha),
            "additive sample_framebuffer 2 content disables depth write while non-additive refraction/volume content writes depth");
        check.Expect(VkWaterShedsCover((byte)AlloyClass.Water, Issue.AuroraOneMinusSrcAlpha)
                  && !VkWaterShedsCover((byte)AlloyClass.Water, Issue.AuroraOne)
                  && !VkWaterShedsCover((byte)AlloyClass.Blended, Issue.AuroraOneMinusSrcAlpha),
            "water planes shed overhead snow/rain cover while additive distortion volumes and non-water batches do not");
        var waterMtr = MtrDef.Parse(System.Text.Encoding.ASCII.GetBytes("customshadervs cx_sc_vkwater_v\ncustomshaderfs cx_sc_vkwater_f\n"), "selfcheck");
        int wFeat = ContentPrograms.Register(waterMtr);
        check.Expect(!VkWaterIsHostedContent(wFeat),
            "a regular water/world content pair without sample_framebuffer 2 is never hosted in the forward water pass");
        ContentPrograms.WantWater(wFeat);
        check.Expect(VkWaterIsHostedContent(wFeat) && !ContentPrograms.AskReady(wFeat)
                  && VkWaterRouteFor(VkWaterIsHostedContent(wFeat), false, snapshotReady: true, noiseReady: true) == VkWaterRoute.Skip,
            "unsettled sample_framebuffer 2 content pair treats batch as hosted and skips while compiling");
        ContentPrograms.SelfCheckSettle(wFeat, vsStock: true, cuts: false, setsAlpha: false);
        check.Expect(VkWaterIsHostedContent(wFeat) && ContentPrograms.AskReady(wFeat) && !Issue.HostedBody(false, wFeat)
                  && VkWaterRouteFor(VkWaterIsHostedContent(wFeat), ContentPrograms.AskReady(wFeat), snapshotReady: true, noiseReady: false) == VkWaterRoute.HostedContent,
            "unlit/additive sample_framebuffer 2 content pair hosts via AskReady without requiring RecipeFlag.Lit");
        ContentPrograms.SelfCheckSettle(wFeat, vsStock: true, cuts: false, setsAlpha: false, plain: true);
        check.Expect(!VkWaterIsHostedContent(wFeat)
                  && VkWaterRouteFor(VkWaterIsHostedContent(wFeat), false, snapshotReady: true, noiseReady: true) == VkWaterRoute.StockWater,
            "a sample_framebuffer 2 pair settled as Plain falls back to StockWater instead of skipping permanently");
        ContentPrograms.SelfCheckSettle(wFeat, vsStock: true, cuts: false, setsAlpha: false, failed: true);
        check.Expect(!VkWaterIsHostedContent(wFeat)
                  && VkWaterRouteFor(VkWaterIsHostedContent(wFeat), false, snapshotReady: true, noiseReady: true) == VkWaterRoute.StockWater,
            "a sample_framebuffer 2 pair settled as Failed falls back to StockWater instead of skipping permanently");
        log.Info(check.Ok ? "AlloyRenderer.VkWaterSelfCheck: passed" : "AlloyRenderer.VkWaterSelfCheck: FAILED");
    }
}
