using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary><see cref="PostChain"/> on Vulkan: the same bloom chain and resolve, from the same overridable stages,
/// over the Vulkan frame's scene colour and depth, into the post stack's first image or the screen. Each bloom
/// level is an image of its own rather than a mip, so no pass samples the image it writes. Also the full-screen
/// helpers every post program on Vulkan draws through.</summary>
internal static unsafe partial class PostChainVk
{
    /// <summary>Everything on one device, replaced whole when the device is.</summary>
    private sealed class PostVkState
    {
        public VkBackend? Dev;
        public bool Tried;
        /// <summary>The levels' format on this device, settled once: both chains write it, and
        /// <c>cx_bloom_cs</c>'s storage qualifier is built against it.</summary>
        public Format BloomFmt;
        /// <summary>The last bloom record's answer: the levels Rust holds and their sizes, read by the fragment chain,
        /// the resolve and the log without asking again.</summary>
        public RustAlloyBloomOut Out;
        /// <summary>Post frames begun on this device: the Rust post passes' uniform arenas start over on a new one.</summary>
        public uint Gen;
        public SamplerId Linear, Nearest, Repeat;
        public bool Said, VizSaid, ResolveSaid;
        /// <summary>Both bloom stages are the embedded texts: no content override reached either, so the chain may run
        /// as compute. Rust draws them as fragments otherwise.</summary>
        public bool BloomStock;
        /// <summary>The resolve stage built from the embedded texts: no content override reached it.</summary>
        public bool ResolveStock;
        /// <summary>The bloom has said how it runs on this device: as compute, stood down, or refused.</summary>
        public bool ComputeSaid;
    }

    private static PostVkState _s = new();

    /// <summary>Drop every compiled Vulkan post-chain program so the next resolve rebuilds from updated `.shd` sources.</summary>
    internal static void DropPrograms(VkBackend vk)
    {
        if (_s.Dev != vk) return;
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassBloom);
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassResolve);
        _s.Tried = false;
        _s.BloomStock = false;
        _s.ResolveStock = false;
        _s.Said = false;
        _s.ComputeSaid = false;
    }

    /// <summary>True when the resolve program built from embedded sources with no content override.</summary>
    internal static bool ResolveStock => _s.ResolveStock;

    /// <summary>Every way a bloom level is reached: a draw blends into it or a dispatch stores into it, the next
    /// level samples it filtered, and level 0 is copied out. One ask over the union settles the levels' format;
    /// Rust makes each level with the uses it has of it.</summary>
    private const ImageUse BloomUse = ImageUse.Sampled | ImageUse.ColorTarget | ImageUse.Storage | ImageUse.CopySrc;

    /// <summary>What a level asks of no format though <see cref="BloomUse"/> stands for it: level 0 is copied out
    /// whole into a buffer and nothing blits it, so a device that cannot scale the format need not be refused.</summary>
    private const uint BloomUnneeded = VkNumbers.VK_FORMAT_FEATURE_BLIT_SRC_BIT;

    /// <summary>What a post draw samples, by the role its declaration names: <c>uSrc</c>/<c>uHdr</c>/<c>uCur</c>
    /// read <see cref="Src"/>, then <c>uBloom</c>, <c>uDepth</c>, <c>uHist</c>, <c>uVel</c>, <c>uReact</c>, <c>uWx</c> and SMAA's four;
    /// any other sampler, or a null image, takes a stand-in. <see cref="Storage"/> is the one storage buffer a draw may read.</summary>
    internal readonly record struct Inputs(ImageId Src, ImageId Bloom = default, ImageId Depth = default,
                                           ImageId Hist = default, ImageId Vel = default, bool HistLinear = false,
                                           ImageId Mask = default, ImageId Edges = default, ImageId Area = default,
                                           ImageId Search = default, ImageId Weights = default,
                                           BufferBinding Storage = default, ImageId React = default, ImageId Wx = default,
                                           ImageId Glow = default, ImageId Lut = default, ImageId LutPrev = default);

    /// <summary>What the resolve tells sky from scene by: the world depth, sky where it is 0, or (<paramref name="Cover"/>)
    /// a sky coverage from 0 to 1 laid on the colour it grades. <paramref name="Fogged"/>: the fog already lies on bare sky.</summary>
    internal readonly record struct SkyInput(ImageId Image, bool Cover = false, bool Fogged = false);

    /// <summary>The additive layer the resolve adds on top, and where it holds a pixel: <paramref name="Uv"/> ahead of the
    /// frame's own uv. Built only by its two factories, which say how the layer's jitter was undone.</summary>
    [ComposedLayer]
    internal readonly record struct GlowInput(ImageId Layer, Vector2 Uv = default)
    {
        /// <summary>A layer resolved over frames: by its own resolve, or by the TAA resolve the frame meets after it.</summary>
        internal static GlowInput Resolved(ImageId layer) => new(layer);

        /// <summary>A raw layer, shifted by the frame's jitter onto the unjittered frame it joins (no shift on a still one).</summary>
        internal static GlowInput Shifted(ImageId raw) => new(raw, PostChain.JitterUv);

        /// <summary>No layer: a frame with nothing to add on top.</summary>
        internal static GlowInput None => default;
    }

    /// <summary>Bloom, then the resolve of <paramref name="hdr"/> into <paramref name="into"/> at
    /// <paramref name="rect"/>, telling sky from scene by <paramref name="sky"/>, with the additive layer <paramref name="glow"/> on top, dithered only when it is the frame's last write; <c>/post viz 4</c> paints <paramref name="vel"/>
    /// instead. False (logged) when a program or target was refused: the frame has no other way to the screen.
    /// <paramref name="load"/> is <see cref="LoadOp.DontCare"/> only where <paramref name="rect"/> is the whole of <paramref name="into"/>: a rect inside a larger target needs the clear for its margin.</summary>
    internal static bool Record(VkBackend vk, CommandList cl, ImageId hdr, SkyInput sky, GlowInput glow, ImageId into, bool last,
                                int* viewport, int* rect, ImageId vel, ExtenderLog log, LoadOp load = LoadOp.Clear,
                                float gamma = PostStack.EngineGamma, float vibrance = 0f, bool upscaled = false,
                                LutPass.LutBind? lutOverride = null)
    {
        Ensure(vk, log);
        PostVkState s = _s;
        int srcW = viewport[2], srcH = viewport[3];
        bool bloom = Post.Bloom.V > 0f && StockConfig.HdrBloom;
        ImageId level0 = default;
        if (bloom)
        {
            cl.BeginLabel("bloom"u8);
            level0 = Chain(vk, cl, s, hdr, srcW, srcH, rect[2], rect[3], Post.HalfRes.V, upscaled, s.BloomStock, log);
            bool compute = s.Out.Computed != 0;
            if (!level0.IsNull && !s.ComputeSaid && (compute || !s.BloomStock))
            {
                log.Always(compute ? $"PostChainVk: the compute bloom is LIVE -- one dispatch per level over a {s.Out.Group}x{s.Out.Group} tile, no render pass"
                                   : "PostChainVk: the compute bloom STOOD DOWN for the content override of a bloom stage -- it draws as fragments");
                s.ComputeSaid = true;
            }
            cl.EndLabel();
            // a level refused for good resolves the frame without bloom (Rust said so)
            bloom = !level0.IsNull;
        }

        LutPass.LutBind lut = lutOverride ?? LutPass.PrepareVk(vk, LutPass.NowSec, log);
        Matrix4x4 skyInvVp = AlloyRenderer.SkyInvVp;
        bool hasSky = skyInvVp != default;
        bool motion = Post.Viz.V == PostChain.VizMotion;
        if (motion && vel.IsNull && !s.VizSaid)
        {
            s.VizSaid = true;
            log.Always("PostChainVk: /post viz 4 shows NOTHING -- the velocity target is the taa stage's, and taa is not "
                     + "drawing this frame; the frame resolves as viz 0");
        }
        PostChain.GradeTerms grade = PostChain.GradeTerms.Now;
        var f = new RustAlloyResolveFrame
        {
            InvVp = hasSky ? skyInvVp : AlloyRenderer.MainInvVp,
            LutScale = lut.CurScaleW, LutBias = lut.CurBias, LutPrevScale = lut.PrevScaleW, LutPrevBias = lut.PrevBias,
            VFog = FogVolume.Terms(capture: false, out Matrix4x4 vfogVp),
            Eye = AlloyRenderer.EyePos,
            SkyBand = FrameInputs.FogOn && hasSky ? SceneFog.SkyBand : 0f,
            GlowUv = glow.Uv,
            Push = new RustAlloyResolvePush
            {
                SkyRaw = Post.SkyRaw.V && hasSky ? 1 : 0,
                SkyBare = hasSky ? 0 : 1,
                SkyCover = sky.Cover ? 1 : 0,
                SkyFogged = sky.Fogged ? 1 : 0,
                Strength = bloom ? Post.Bloom.V : 0f,
                Mode = grade.Mode, Knee = grade.Knee, Exposure = grade.Exposure, AcesMix = grade.AcesMix,
                Dither = last ? PostChain.DitherLsb : 0f,
                Viz = motion && vel.IsNull ? 0 : Post.Viz.V,
                OverlayOn = StageResources.VkOverlay.IsNull ? 0 : 1,
                GlowOn = glow.Layer.IsNull ? 0 : 1,
                Gamma = gamma,
                Vibrance = vibrance,
            },
            Seq = Gen,
            RectX = rect[0], RectY = rect[1], RectW = rect[2], RectH = rect[3],
            // the velocity viz rides the bloom input: the two views are exclusive by construction
            Images = PostImages(new Inputs(hdr, motion && !vel.IsNull ? vel : level0, sky.Image, Glow: glow.Layer,
                                           Lut: lut.Cur, LutPrev: lut.Prev)),
            Impulses = AlloyRenderer.VkImpulsesBuf().Value,
            Into = into.Value,
            Fmt = (byte)FormatOf(into),
            Load = (byte)load,
        };
        f.VFogVp = vfogVp;
        // the stock stage reads no engine block; an override may, so it is staged for one
        if (!s.ResolveStock && AlloyRenderer.VkStageEngine(cl, out BufferId engine, out int engineLen) is int e and >= 0)
            f.Engine = new BufferBinding(UboSlots.Engine, engine, e, engineLen);
        cl.BeginLabel("resolve"u8);
        bool resolved = Resolve(vk, cl, ref f, srcW, srcH, log);
        cl.EndLabel();
        if (!resolved) return false;
        if (!s.Said)
        {
            s.Said = true;
            log.Always($"PostChainVk: LIVE -- {(bloom ? $"{s.Out.Levels}-level bloom ({LevelW(s, 0)}x{LevelH(s, 0)}), " : "no bloom, ")}the resolve's tonemap "
                     + $"(mode {Post.Tonemap.V}) and encode at {rect[2]}x{rect[3]} from {srcW}x{srcH}");
        }
        return true;
    }

    /// <summary>The golden's handle on the bloom chain: over <paramref name="hdr"/>, a <paramref name="w"/> x
    /// <paramref name="h"/> scene, as compute or (<paramref name="compute"/> false) as the fragment draws, which
    /// <see cref="Record"/> picks between itself. Its level 0, or the null id (logged) when refused -- compute
    /// asked for and drawn as fragments is refused, so the golden never compares the fragments with themselves.</summary>
    internal static ImageId BloomVk(VkBackend vk, CommandList cl, ImageId hdr, int w, int h, bool compute, ExtenderLog log)
    {
        Ensure(vk, log);
        PostVkState s = _s;
        ImageId level0 = Chain(vk, cl, s, hdr, w, h, w, h, halfRes: false, upscaled: false, compute, log);
        return compute && s.Out.Computed == 0 ? default : level0;
    }

    /// <summary>A record's rounds, as <c>SsaoPassVk</c>'s: a program load, the evictions, the last try, the record.</summary>
    private const int MaxRounds = 72;

    /// <summary>The bloom chain over <paramref name="hdr"/>, a <paramref name="srcW"/> x <paramref name="srcH"/> scene
    /// resolving into <paramref name="dstW"/> x <paramref name="dstH"/>: Rust makes the levels and, with
    /// <paramref name="compute"/>, records the chain into them as dispatches; else (or when the compute stage was
    /// refused) the overridable fragment stages draw it here. Its level 0, with <see cref="PostVkState.Out"/> holding
    /// the levels; the null id when a level was refused for good, which Rust said.</summary>
    private static ImageId Chain(VkBackend vk, CommandList cl, PostVkState s, ImageId hdr, int srcW, int srcH, int dstW, int dstH,
                                 bool halfRes, bool upscaled, bool compute, ExtenderLog log)
    {
        var f = new RustAlloyBloomFrame
        {
            Src = hdr.Value,
            SrcW = srcW, SrcH = srcH, DstW = dstW, DstH = dstH,
            MaxInvocations = (uint)Math.Max(vk.Caps.MaxComputeInvocations, 0),
            Fmt = (byte)s.BloomFmt,
            Half = halfRes ? (byte)1 : (byte)0,
            Upscaled = upscaled ? (byte)1 : (byte)0,
            Compute = compute ? (byte)1 : (byte)0,
            Thresh = new Vector2(Post.Threshold.V, MathF.Max(Post.Knee.V, 1e-4f)),
            Exposure = Post.Exposure.V,
            Seq = Gen,
            StandIn2D = AlloyRenderer.VkStandIn2D.Value,
            StandIn3D = AlloyRenderer.VkStandIn3D.Value,
        };
        RustAlloyBloomOut o;
        int evictions = 0;
        bool lastTry = false;
        s.Out = default;
        for (int round = 0; round < MaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            switch (RustHost.cxrs_alloy_bloom_record(vk.Handle, &f, &o))
            {
                case RustHost.PassRecorded:
                    s.Out = o;
                    if (o.Bytes > 0)
                    {
                        cl.AppendRust(o.Bytes);
                        VkBindTally.Count(VkBindBy.Post, o.Binds);
                    }
                    vk.WakeLinkerIfQueued();   // the fragment chain makes its pipelines as it records
                    return LevelImg(s, 0);
                case RustHost.PassNeedPrograms:
                    if ((o.Need & 1 << RustHost.BloomSlotChain) != 0) LoadChain(vk, s.BloomFmt, o.Group, log);
                    if ((o.Need & 1 << RustHost.BloomSlotDown) != 0) SlotPrograms.Load(vk, RustHost.PassBloom, RustHost.BloomSlotDown);
                    if ((o.Need & 1 << RustHost.BloomSlotUp) != 0) SlotPrograms.Load(vk, RustHost.PassBloom, RustHost.BloomSlotUp);
                    break;
                case RustHost.PassNeedRoom:
                    // the levels come to a third of level 0 past it, which is a quarter of the base
                    if (!vk.MakeRoom((long)Math.Max(srcW, 1) * Math.Max(srcH, 1) * 2, ref evictions, ref lastTry)) return default;
                    break;
                default:
                    return default;
            }
        }
        return default;
    }

    /// <summary>Records the resolve of <paramref name="f"/> in Rust and splices it, loading its stage when Rust asks.
    /// False (logged) when the stage or its block was refused for good: the frame has no other way to the screen.</summary>
    private static bool Resolve(VkBackend vk, CommandList cl, ref RustAlloyResolveFrame f, int srcW, int srcH, ExtenderLog log)
    {
        PostVkState s = _s;
        RustAlloyResolveOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < MaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            fixed (RustAlloyResolveFrame* pf = &f)
            {
                switch (RustHost.cxrs_alloy_resolve_record(vk.Handle, pf, &o))
                {
                    case RustHost.PassRecorded:
                        if (o.Bytes > 0)
                        {
                            cl.AppendRust(o.Bytes);
                            VkBindTally.Count(VkBindBy.Post, o.Binds);
                        }
                        vk.WakeLinkerIfQueued();   // the resolve makes its pipeline per target format as it records
                        return true;
                    case RustHost.PassNeedPrograms:
                        SlotPrograms.Load(vk, RustHost.PassResolve, 0);
                        break;
                    case RustHost.PassNeedRoom:
                        if (!vk.MakeRoom(ResolveBlockBytes, ref evictions, ref lastTry)) return Refused(s, log);
                        break;
                    default:
                        return Refused(s, log);
                }
            }
        }
        return Refused(s, log);

        static bool Refused(PostVkState s, ExtenderLog log)
        {
            if (!s.ResolveSaid) log.Always("PostChainVk: the resolve or its block was REFUSED (logged above) -- the Vulkan frame cannot reach the screen");
            s.ResolveSaid = true;
            return false;
        }
    }

    /// <summary>What a resolve record asks room for: its one uniform arena.</summary>
    private const long ResolveBlockBytes = 32 << 10;

    /// <summary><paramref name="t"/> by role for a Rust post pass, with the frame's noise, fog volume and overlay, this
    /// device's samplers and the stand-ins.</summary>
    internal static RustAlloyPostImages PostImages(in Inputs t)
    {
        PostVkState s = _s;
        var p = new RustAlloyPostImages
        {
            Linear = s.Linear.Value, Nearest = s.Nearest.Value, Repeat = s.Repeat.Value,
            StandIn2D = AlloyRenderer.VkStandIn2D.Value, StandIn3D = AlloyRenderer.VkStandIn3D.Value,
            HistLinear = t.HistLinear ? 1u : 0u,
        };
        p.Image[RustHost.PostRoleSrc] = t.Src.Value;
        p.Image[RustHost.PostRoleBloom] = t.Bloom.Value;
        p.Image[RustHost.PostRoleDepth] = t.Depth.Value;
        p.Image[RustHost.PostRoleNoise] = VkTextures.Image(FrameSnapshot.Noise).Value;
        p.Image[RustHost.PostRoleHist] = t.Hist.Value;
        p.Image[RustHost.PostRoleVel] = t.Vel.Value;
        p.Image[RustHost.PostRoleReact] = t.React.Value;
        p.Image[RustHost.PostRoleWx] = t.Wx.Value;
        p.Image[RustHost.PostRoleGlow] = t.Glow.Value;
        p.Image[RustHost.PostRoleLut] = t.Lut.Value;
        p.Image[RustHost.PostRoleLutPrev] = t.LutPrev.Value;
        p.Image[RustHost.PostRoleMask] = t.Mask.Value;
        p.Image[RustHost.PostRoleEdges] = t.Edges.Value;
        p.Image[RustHost.PostRoleArea] = t.Area.Value;
        p.Image[RustHost.PostRoleSearch] = t.Search.Value;
        p.Image[RustHost.PostRoleWeights] = t.Weights.Value;
        p.Image[RustHost.PostRoleVFogVol] = AlloyRenderer.VkFogVolume.Value;
        p.Image[RustHost.PostRoleOverlay] = StageResources.VkOverlay.Value;
        return p;
    }

    /// <summary>The defines that hand <c>cx_bloom_cs</c> the tile the dispatch counts groups by and, where the
    /// levels are packed, the storage qualifier that agrees with them.</summary>
    private const string BloomGroupDefine = "CX_BLOOM_GROUP", BloomPackedDefine = "CX_BLOOM_PACKED";

    /// <summary><c>cx_bloom_cs</c> for one device, built with the tile <paramref name="group"/> Rust counts its groups by
    /// and the storage qualifier of the levels' format <paramref name="fmt"/>, and handed to Rust. The override is read
    /// here rather than left to the pipeline, since the defines have to reach the text that is built; one that does not
    /// take its group from the define, or that does not build, falls back to the embedded stage, logged. Cold: once per
    /// device, shader reload and tile.</summary>
    internal static void LoadChain(VkBackend vk, Format fmt, int group, ExtenderLog log)
    {
        string embedded = ShaderStages.Source(PostChain.ShdBloomCs);
        string over = ShaderResource.Override(PostChain.ShdBloomCs, log) ?? embedded;
        if (!ReferenceEquals(over, embedded) && !over.Contains(BloomGroupDefine, StringComparison.Ordinal))
        {
            log.Always($"PostChainVk: the compute bloom's {PostChain.ShdBloomCs} override names no {BloomGroupDefine} -- a group "
                     + "size of its own covers part of each level and leaves the rest unwritten, so the embedded stage builds");
            AlloyRenderer.NotePassShaderFallback("bloom compute");
            over = embedded;
        }
        if (fmt == PackedColour.Packed && !over.Contains(BloomPackedDefine, StringComparison.Ordinal))
        {
            log.Always($"PostChainVk: the compute bloom's {PostChain.ShdBloomCs} override names no {BloomPackedDefine} -- the "
                     + "levels are packed on this device and a storage qualifier that disagrees with them stores nothing "
                     + "defined, so the embedded stage builds");
            AlloyRenderer.NotePassShaderFallback("bloom compute");
            over = embedded;
        }
        bool stock = ReferenceEquals(over, embedded);
        if (LoadCs(vk, BloomText(over, fmt, group), stock, log) || stock) return;
        log.Always($"PostChainVk: the compute bloom's {PostChain.ShdBloomCs} override did not build (logged above) -- building the embedded stage");
        AlloyRenderer.NotePassShaderFallback("bloom compute");
        LoadCs(vk, BloomText(embedded, fmt, group), true, log);
    }

    /// <summary><paramref name="text"/> compiled and loaded into Rust's chain slot; empty SPIR-V for a text that did
    /// not compile, which Rust takes as refused (for good under <paramref name="last"/>).</summary>
    private static bool LoadCs(VkBackend vk, string text, bool last, ExtenderLog log)
    {
        const string Label = "bloom compute";
        byte[]? cs = VulkanToolchain.Compile(VkBackend.Translate(text), Label, ShaderStage.Compute, out string error);
        if (cs == null) log.Always($"PostChainVk: {Label} did not compile -- {error}");
        return SlotPrograms.LoadCompute(vk, RustHost.PassBloom, RustHost.BloomSlotChain, Label, cs ?? [], last);
    }

    /// <summary><paramref name="src"/> with the tile and, where the levels are packed, the qualifier spliced in. A
    /// qualifier that disagrees with the view makes the store undefined, so the define follows the image.</summary>
    internal static string BloomText(string src, Format fmt, int group)
    {
        string t = ShaderStages.WithDefine(src, $"{BloomGroupDefine} {group}");
        return fmt == PackedColour.Packed ? ShaderStages.WithDefine(t, $"{BloomPackedDefine} 1") : t;
    }

    /// <summary>The attachment format a post draw into <paramref name="into"/> renders: the image's own (the screen's
    /// is the window's 8-bit format), half-float for an image the device does not know.</summary>
    internal static Format FormatOf(ImageId into)
        => _s.Dev is { } vk && vk.DescOf(into, out ImageDesc d) ? d.Fmt : Format.Rgba16F;

    /// <summary>Off-device: the stage the levels' format builds declares that format, and the bloom structs match
    /// Rust's. Oracles: the two storage qualifiers Vulkan spells the two formats, by hand; the sizes Rust reports. The tile and the chain's sizes are Rust's (<c>cx_core::alloy::pass::post</c> tests).</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "PostChainVk.SelfCheck");
        string src = ShaderStages.Source(PostChain.ShdBloomCs);
        string packed = BloomText(src, PackedColour.Packed, 16);
        string wide = BloomText(src, PackedColour.Wide, 16);
        check.Expect(packed.Contains($"#define {BloomPackedDefine} ", StringComparison.Ordinal)
                  && !wide.Contains($"#define {BloomPackedDefine} ", StringComparison.Ordinal),
            $"the compute bloom is built with {BloomPackedDefine} where the levels are {PackedColour.Packed} and without "
          + $"it where they are {PackedColour.Wide}");
        check.Expect(Declares(src, $"#ifdef {BloomPackedDefine}", "r11f_g11f_b10f") && Declares(src, "#else", "rgba16f"),
            $"the compute bloom declares uDst r11f_g11f_b10f under {BloomPackedDefine} and rgba16f without it, so the "
          + "define the levels' format splices picks the qualifier that agrees with them");
        check.Expect(RustHost.cxrs_alloy_bloom_abi_size(0) == (nuint)sizeof(RustAlloyBloomFrame)
                  && RustHost.cxrs_alloy_bloom_abi_size(1) == (nuint)sizeof(RustAlloyBloomOut),
            $"the bloom frame and answer are {sizeof(RustAlloyBloomFrame)} and {sizeof(RustAlloyBloomOut)} bytes here and "
          + $"{RustHost.cxrs_alloy_bloom_abi_size(0)} and {RustHost.cxrs_alloy_bloom_abi_size(1)} in Rust");
        check.Expect(RustHost.cxrs_alloy_resolve_abi_size(0) == (nuint)sizeof(RustAlloyResolveFrame)
                  && RustHost.cxrs_alloy_resolve_abi_size(1) == (nuint)sizeof(RustAlloyResolveOut)
                  && RustHost.cxrs_alloy_resolve_abi_size(2) == (nuint)sizeof(RustAlloyResolvePush)
                  && RustHost.cxrs_alloy_resolve_abi_size(3) == (nuint)sizeof(RustAlloyPostImages),
            $"the resolve frame, answer, push and images are {sizeof(RustAlloyResolveFrame)}, {sizeof(RustAlloyResolveOut)}, "
          + $"{sizeof(RustAlloyResolvePush)} and {sizeof(RustAlloyPostImages)} bytes here and "
          + $"{RustHost.cxrs_alloy_resolve_abi_size(0)}, {RustHost.cxrs_alloy_resolve_abi_size(1)}, "
          + $"{RustHost.cxrs_alloy_resolve_abi_size(2)} and {RustHost.cxrs_alloy_resolve_abi_size(3)} in Rust");
        check.Expect(RustHost.cxrs_alloy_post_aux_abi_size() == (nuint)sizeof(RustAlloyPostAuxFrame),
            $"the post programs' frame is {sizeof(RustAlloyPostAuxFrame)} bytes here and {RustHost.cxrs_alloy_post_aux_abi_size()} in Rust");
        check.Expect(RustHost.cxrs_alloy_stack_abi_size() == (nuint)sizeof(RustAlloyStageFrame),
            $"the stack stage frame is {sizeof(RustAlloyStageFrame)} bytes here and {RustHost.cxrs_alloy_stack_abi_size()} in Rust");
        check.Expect(PostStack.StageCount <= RustHost.StackSharpVib,
            $"the stack's {PostStack.StageCount} stages run into Rust's fused slot {RustHost.StackSharpVib}");
        return check.Ok;
    }

    /// <summary>The first <c>uDst</c> declaration after <paramref name="after"/> in <paramref name="src"/> carries
    /// <paramref name="qualifier"/>, and no other declaration comes between.</summary>
    private static bool Declares(string src, string after, string qualifier)
    {
        int at = src.IndexOf(after, StringComparison.Ordinal);
        if (at < 0) return false;
        int decl = src.IndexOf("uniform image2D uDst;", at, StringComparison.Ordinal);
        return decl > 0 && src[at..decl].Contains($"layout({qualifier}, binding = 0) ", StringComparison.Ordinal);
    }

    /// <summary>The frame's post uniforms start over; once per Vulkan frame, ahead of the first post draw.</summary>
    internal static void BeginFrame()
    {
        _s.Gen++;
    }

    /// <summary>The post frame being recorded, the sequence the Rust post passes start their uniform arenas over by. A
    /// golden records several in one engine frame.</summary>
    internal static uint Gen => _s.Gen;

    /// <summary>The last record's level <paramref name="i"/>: its image and its sides.</summary>
    private static ImageId LevelImg(PostVkState s, int i) => new(s.Out.Level[i]);
    private static int LevelW(PostVkState s, int i) => s.Out.Size[i].W;
    private static int LevelH(PostVkState s, int i) => s.Out.Size[i].H;

    /// <summary>The device's samplers, the levels' format and which stages stand as shipped, settled once a device and shader
    /// reload.</summary>
    internal static void Ensure(VkBackend vk, ExtenderLog log)
    {
        PostVkState s = _s;
        if (s.Dev != vk) _s = s = new PostVkState { Dev = vk };
        if (s.Tried) return;
        s.Tried = true;
        if (s.Linear.IsNull) s.Linear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Nearest, Wrap.Clamp));
        if (s.Nearest.IsNull) s.Nearest = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.Nearest, Wrap.Clamp));
        if (s.Repeat.IsNull) s.Repeat = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Linear, Wrap.Repeat));
        // the chain carries three never-negative channels and no alpha: the threshold floors it and the tent adds
        if (s.BloomFmt == Format.Unknown) s.BloomFmt = PackedColour.Or16F(vk, BloomUse, "the bloom levels", log, BloomUnneeded);
        s.BloomStock = StockStage(PostChain.ShdBloomDownFs, "bloom downsample", log) && StockStage(PostChain.ShdBloomUpFs, "bloom upsample", log);
        s.ResolveStock = StockStage(PostChain.ShdResolveFs, "resolve", log) && ShaderResource.Override(PostChain.ShdResolveFs, null) == null;
    }

    /// <summary>No content override reaches post stage <paramref name="fsRef"/> or the full-screen vertex stage, as a load
    /// would read the pair.</summary>
    private static bool StockStage(string fsRef, string label, ExtenderLog log)
        => RustHost.ShdPair(PostChain.ShdPostVs, ShaderStages.Source(PostChain.ShdPostVs), fsRef, ShaderStages.Source(fsRef),
                            $"PostChainVk {label}", quiet: false, check: true) is (null, null, _);

    /// <summary>A post image of <paramref name="f"/> a pass renders and a later one samples, with
    /// <paramref name="extra"/> uses.</summary>
    internal static ImageId Target(VkBackend vk, int w, int h, Format f, string label, ImageUse extra = ImageUse.None, string? alias = null)
        => vk.CreateImage(new ImageDesc(ImageKind.Tex2D, f, w, h, 1, 1, 1, 1,
                                       ImageUse.Sampled | ImageUse.ColorTarget | extra, label, alias));
}
