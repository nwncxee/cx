using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// <see cref="DecalLayer"/> on Vulkan: the frame's ground decals over-blended into an albedo layer and a surface
/// depth pair ahead of the colour pass, which folds that layer into the surfaces under them; a decal its content
/// pair's own body draws lays its normal and material beside them. A refusal stands the pass down, leaving the
/// blended-pass draw Vulkan made before it existed.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The decal layer's resources on one device, replaced whole with the device.</summary>
    private sealed class VkDecalState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        public ImageId Layer, Surf, Nrm, Pbr;
        public int W, H;
        public bool Failed, Logged;
        /// <summary>The frame whose decal pass filled the layer. Only that frame may bind it: the pass may destroy
        /// the layer on a resize, so a bind ahead of it would reach the submit naming a dead image.</summary>
        public int LiveAt = -1;
        /// <summary>This frame's decal pass filled the layer.</summary>
        public bool Live => LiveAt == _frameSeq;
        /// <summary>The writer is recording: its binds take the stand-ins, because a colour attachment of the pass
        /// being recorded cannot also be one of its storage images.</summary>
        public bool Writing;
        /// <summary>A content pair's own body drew into this frame's layer, so its normal and material images hold it.</summary>
        public bool Own;
        /// <summary>By batch: this frame's pass did not draw it, so the blended pass draws it whole. Its content pair
        /// alters coverage or alpha and that pair's writer is still compiling, or a bind was refused.</summary>
        public readonly bool[] Left = new bool[MaxOwned];
        /// <summary>This frame's scene depth, which the writer's <c>uSceneDepth</c> reads and nothing else on
        /// Vulkan does.</summary>
        public ImageId Depth;
    }

    private static VkDecalState _vkDecals = new();

    /// <summary>Drop the compiled decal writer program on <paramref name="vk"/> while preserving layer targets.
    /// On a content edge a standing program is <see cref="VkFollowChain"/>'s to replace.</summary>
    private static void VkDecalDropPrograms(VkBackend vk, bool contentEdge = false)
    {
        VkDecalState d = _vkDecals;
        if (d.Dev != vk || contentEdge && d.Prog != null) return;
        VkProgFree(vk, d.Prog);
        d.Prog = null;
        d.Failed = false;
    }

    /// <summary>The decal pass's attachments, in attachment order (Rust <c>colour::plan::decal</c>).</summary>
    internal enum DecalImage : byte { Albedo, Depths, Normal, Material }

    private const int DecalTargets = 4;

    /// <summary>Image <paramref name="k"/> of the layer as a bind sees it: the real one once the writer has filled
    /// it, and the one-texel stand-in while the writer is drawing into it or when the pass stood down -- both of
    /// which the stage reads as "no decal here".</summary>
    private static ImageId VkDecalImage(DecalImage k, VkColourState s)
    {
        VkDecalState d = _vkDecals;
        bool real = (d.Live || _vkSpill.Live) && !d.Writing;
        return k switch
        {
            DecalImage.Depths => real ? d.Surf : s.DecalSurf,
            DecalImage.Normal => real ? d.Nrm : s.DecalNrm,
            DecalImage.Material => real ? d.Pbr : s.DecalPbr,
            _ => real ? d.Layer : s.DecalLayer,
        };
    }

    /// <summary>The layer's images into a Rust pass's frame binds.</summary>
    private static void VkRustDecalImages(ref RustAlloyFrameBinds t, VkColourState s)
    {
        t.Decal = VkDecalImage(DecalImage.Albedo, s);
        t.DecalSurf = VkDecalImage(DecalImage.Depths, s);
        t.DecalNrm = VkDecalImage(DecalImage.Normal, s);
        t.DecalPbr = VkDecalImage(DecalImage.Material, s);
    }

    /// <summary>The scene depth the writer samples, the null id outside its pass.</summary>
    private static ImageId VkDecalDepth => _vkDecals.Writing ? _vkDecals.Depth : default;

    /// <summary>Hand the images the colour pass binds as storage images over, outside every render pass. Its first
    /// bind of one lands wherever the first program that DECLARES it is bound, which may be after a draw by one
    /// that does not -- and there a barrier cannot go. Unconditional: the stand-ins a frame without decals binds
    /// are never written at all, so they reach their first bind undefined.</summary>
    private static void VkDecalHandOver(CommandList cl, VkColourState s)
    {
        ReadOnlySpan<ImageId> images = [VkDecalImage(DecalImage.Albedo, s), VkDecalImage(DecalImage.Depths, s),
                                        VkDecalImage(DecalImage.Normal, s), VkDecalImage(DecalImage.Material, s)];
        cl.ReadImages(images, Access.StorageRead);
    }

    /// <summary>What a surface pass's lit draws push: fold the layer in, or nothing when there is no layer.</summary>
    private static int VkDecalFold => _vkSpill.Live ? _vkDecals.Live ? DecalLayer.ModeFoldSpill : DecalLayer.ModeSpill
                                    : !_vkDecals.Live ? DecalLayer.ModeNone : _vkDecals.Own ? DecalLayer.ModeFoldOwn : DecalLayer.ModeFold;

    /// <summary>What the blended pass's draws push: drop the fragments the layer already took, or nothing.</summary>
    private static int VkDecalSkip => _vkDecals.Live ? DecalLayer.ModeSkip : DecalLayer.ModeNone;

    /// <summary>The mode batch <paramref name="g"/> pushes in a range asking for <paramref name="mode"/>: only a decal the
    /// layer took may skip its fragments.</summary>
    private static int VkDecalMode(int mode, int g)
        => mode == DecalLayer.ModeSkip && !(_batch[g].Decal && !_vkDecals.Left[g]) ? DecalLayer.ModeNone : mode;

    /// <summary>What writes a decal batch into the layer.</summary>
    internal enum DecalWriter : byte { Plain, Own, None }

    /// <summary>The writer of a decal whose content pair, if any, has its own one <paramref name="ownReady"/>. The plain
    /// writer stands in only where the pair leaves coverage and alpha alone: elsewhere it would lay the sheet's edges wrong.</summary>
    internal static DecalWriter DecalWriterOf(bool ownReady, bool altersAlpha)
        => ownReady ? DecalWriter.Own : altersAlpha ? DecalWriter.None : DecalWriter.Plain;

    /// <summary>Batch <paramref name="g"/>'s content pair as a decal writer, null when it has none, or its program or
    /// pipeline is still compiling.</summary>
    private static VkProg? VkDecalOwn(int g)
    {
        int feat = _batch[g].Feat;
        return ShaderFeatures.IsContent(feat) && ContentPrograms.AskReady(feat) && ContentPrograms.WritesDecal(feat)
               ? VkContentReady(feat, ContentVariant.Decal, g, VkTargets.Decal, 0) : null;
    }

    /// <summary>Batches [<paramref name="from"/>, <paramref name="to"/>) -- the frame's ground decals, off the
    /// colour list the cull just compacted -- into the layer, recorded ahead of the colour pass that folds it.
    /// <paramref name="can"/> is the frame's own verdict, as GL's: a lit, perspective main view with a prepass
    /// depth at an unshifted viewport. False (logged) only when the arena refused a bind.</summary>
    private static bool VkDecalPass(VkBackend vk, CommandList cl, int from, int to, in Matrix4x4 vp, int* viewport,
                                    float near, float far, bool can, bool indirect, ExtenderLog log)
    {
        VkDecalState d = VkDecalOwner(vk);
        d.LiveAt = -1;
        if (!can || to <= from || d.Failed) return true;
        VkColourState s = _vkc;
        bool anyLit = false;
        for (int g = from; g < to; g++)
            if (_batch[g].Lit && _batch[g].Len > 0) { anyLit = true; break; }
        if (!anyLit)
        {
            for (int g = from; g < to; g++) s.Skipped += _batch[g].Len;
            return true;
        }
        if (!VkDecalEnsure(vk, d, s, viewport[2], viewport[3], log)) return true;
        d.Depth = s.Depth;
        int arena0 = s.ArenaUsed;
        var b = new VkBound { Tex = -1 };
        VkWorldBegin(WorldKindDecal);
        d.LiveAt = _frameSeq;
        d.Writing = true;
        d.Own = false;
        // the writer's own CxDecalOn against the prepass depth is the visibility test: no depth attachment, so
        // neither the test nor the write has anything to reach
        var depth = new DepthState(false, false);
        var push = new VkBatchPush { AlphaCut = -1f, Decal = DecalLayer.ModeWrite };
        BufferId slots = indirect ? CullPassVk.Slots(CullPassVk.PhaseColour) : s.Slots;
        for (int g = from; g < to; g++)
        {
            d.Left[g] = true;
            // every ground decal is lit by construction (AlloyRenderer.DbDecal); an unlit one has no writer here
            if (!_batch[g].Lit) { s.Skipped += _batch[g].Len; continue; }
            VkProg? own = VkDecalOwn(g);
            DecalWriter writer = DecalWriterOf(own != null, ContentPrograms.MayAlterAlpha(_batch[g].Feat));
            if (writer == DecalWriter.None) continue;
            VkProg p = writer == DecalWriter.Own ? own! : d.Prog!;
            if (!VkWorldBatch(ref b, p, g, VkTargets.Decal, 0, depth, VkRaster(g), slots, p.TexBound ? _batch[g].Tex : 0, in push,
                              in vp, viewport, near, far, indirect, WorldTagCounted | WorldTagUntallied)) continue;
            d.Left[g] = false;
            d.Own |= writer == DecalWriter.Own || VkBatchHasWallDecal(g);
            Counters._batches++;
            Counters._draws += _batch[g].Len;
        }
        if (_vkWorld.NBatches == 0)
        {
            VkWorldAbandon(arena0);
            d.Writing = false;
            d.LiveAt = -1;
            return true;
        }
        Span<ColorAttachment> colors = stackalloc ColorAttachment[DecalTargets];
        colors[0] = new ColorAttachment(d.Layer, 0, 0, LoadOp.Clear, StoreOp.Store, VkDecalClear(DecalImage.Albedo));
        colors[1] = new ColorAttachment(d.Surf, 0, 0, LoadOp.Clear, StoreOp.Store, VkDecalClear(DecalImage.Depths));
        colors[2] = new ColorAttachment(d.Nrm, 0, 0, LoadOp.Clear, StoreOp.Store, VkDecalClear(DecalImage.Normal));
        colors[3] = new ColorAttachment(d.Pbr, 0, 0, LoadOp.Clear, StoreOp.Store, VkDecalClear(DecalImage.Material));
        // recorded while the binds still resolve as the writer's (d.Writing); a layer no batch drew is not read
        bool recorded = VkWorldFlush(cl, s, arena0, colors, default, viewport[2], viewport[3], indirect, CullPassVk.PhaseColour);
        d.Writing = false;
        if (!recorded || !_vkWorld.AnyDrawn) { d.LiveAt = -1; return true; }
        if (!d.Logged)
        {
            d.Logged = true;
            log.Always($"AlloyRenderer: the Vulkan decal layer is LIVE at {d.W}x{d.H} -- ground decals fold into "
                     + "the surfaces under them and drop out of the blended pass");
        }
        return true;
    }

    /// <summary>True when any draw in decal batch <paramref name="g"/> carries <see cref="WallDecalBit"/>
    /// (<c>parameter int CxWallDecal 1</c>), so the writer records its normal and material into the decal layer.</summary>
    private static bool VkBatchHasWallDecal(int g)
    {
        int start = _batch[g].Start, end = start + _batch[g].Len;
        for (int k = start; k < end; k++)
        {
            int slot = BatchTable.Slots[k];
            if ((uint)slot < (uint)_oParam.Length && (_oParam[slot].SlotFlags & WallDecalBit) != 0) return true;
        }
        return false;
    }

    /// <summary>The layer's state on <paramref name="vk"/>, replaced whole when the device is another.</summary>
    private static VkDecalState VkDecalOwner(VkBackend vk)
    {
        VkDecalState d = _vkDecals;
        if (d.Dev != vk) _vkDecals = d = new VkDecalState { Dev = vk };
        return d;
    }

    /// <summary>The writer, made once per device: built by the loading hold's prewarm or the layer's first frame. False
    /// when it refused (logged), which stands the layer down for the session.</summary>
    private static bool VkDecalWriter(VkBackend vk, VkDecalState d, ExtenderLog log)
    {
        if (d.Prog != null) return true;
        if (d.Failed) return false;
        d.Prog = VkGet(vk, ProgId.Decal);
        if (d.Prog != null) return true;
        d.Failed = true;
        log.Always("AlloyRenderer: the Vulkan decal layer's writer did not build (logged above) -- ground "
                 + "decals draw in the blended pass for the session, as they did before the layer existed");
        return false;
    }

    /// <summary>The writer and the targets, made once per device and resized with the view. False = the pass
    /// stood down (logged), for the session when the writer refused and until the next size when a target did.</summary>
    private static bool VkDecalEnsure(VkBackend vk, VkDecalState d, VkColourState s, int w, int h, ExtenderLog log)
    {
        if (w <= 0 || h <= 0 || !VkDecalWriter(vk, d, log)) return false;
        if (d.W == w && d.H == h && !d.Layer.IsNull) return true;
        vk.Destroy(d.Layer);
        vk.Destroy(d.Surf);
        vk.Destroy(d.Nrm);
        vk.Destroy(d.Pbr);
        d.Layer = VkDecalTarget(vk, Format.Rgba16F, w, h, "vk decal albedo layer");
        d.Surf = VkDecalTarget(vk, Format.Rg32F, w, h, "vk decal surface depths");
        d.Nrm = VkDecalTarget(vk, Format.Rgba16F, w, h, "vk decal normals");
        d.Pbr = VkDecalTarget(vk, Format.Rgba8, w, h, "vk decal materials");
        d.W = w; d.H = h;
        if (d.Layer.IsNull || d.Surf.IsNull || d.Nrm.IsNull || d.Pbr.IsNull)
        {
            log.Always($"AlloyRenderer: the Vulkan decal layer's {w}x{h} targets were REFUSED (logged above) -- "
                     + "ground decals draw in the blended pass at this size");
            return false;
        }
        return true;
    }

    private static ImageId VkDecalTarget(VkBackend vk, Format f, int w, int h, string label)
        => vk.CreateImage(new ImageDesc(ImageKind.Tex2D, f, w, h, 1, 1, 1, 1,
                                        ImageUse.ColorTarget | ImageUse.Storage | ImageUse.CopyDst, label));

    /// <summary>One attachment's clear: the three weighted ones to transparent black, nothing taken yet, and the
    /// depths to a window depth of 1 with no decal depth behind it -- a surface at the far end of the range, which
    /// <c>CxDecalOn</c> refuses before it reads anything else.</summary>
    private static Vector4 VkDecalClear(DecalImage k)
        => k == DecalImage.Depths ? new Vector4(1f, DecalLayer.NoDecal, 0f, 0f) : new Vector4(0f, 0f, 0f, 1f);

    /// <summary>The decal pass's blends: the albedo, normal and material over-blend, and the surface pair takes a
    /// MIN, which keeps the nearest decal's depth beside the one prepass depth every writer stamps.</summary>
    private static void VkDecalBlend(ref PipelineDesc d)
    {
        d.Targets.ColorCount = DecalTargets;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.Rg32F;
        d.Targets.Colors[2] = Format.Rgba16F;
        d.Targets.Colors[3] = Format.Rgba8;
        d.Blend[0] = d.Blend[2] = d.Blend[3] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.OneMinusSrcAlpha,
                                         BlendFactor.Zero, BlendFactor.OneMinusSrcAlpha);
        // MIN ignores its factors in both APIs, so the pair carries the one GL left set
        d.Blend[1] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendFactor.One,
                                         BlendOp.Min);
    }

    /// <summary>The pass's targets, blends and clears are the ones the writer's outputs and the fold's arithmetic
    /// need. Oracles: those factors, formats and clears written by hand, and the embedded GLSL text.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void VkDecalSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "AlloyRenderer.VkDecalSelfCheck");
        var d = new PipelineDesc();
        VkDecalBlend(ref d);
        check.Expect(d.Targets.ColorCount == DecalTargets && d.Targets.Colors[0] == Format.Rgba16F
                     && d.Targets.Colors[1] == Format.Rg32F && d.Targets.Colors[2] == Format.Rgba16F && d.Targets.Colors[3] == Format.Rgba8,
            "the pass draws into the RGBA16F albedo, RG32F depths, RGBA16F normal and RGBA8 material VkDecalEnsure makes");
        check.Expect(d.Blend[0] is { Enable: true, SrcRgb: BlendFactor.One, DstRgb: BlendFactor.OneMinusSrcAlpha,
                                     SrcA: BlendFactor.Zero, DstA: BlendFactor.OneMinusSrcAlpha, Op: BlendOp.Add },
            "the albedo layer over-blends: ONE, ONE_MINUS_SRC_ALPHA, with ZERO, ONE_MINUS_SRC_ALPHA on alpha");
        check.Expect(d.Blend[2] == d.Blend[0] && d.Blend[3] == d.Blend[0],
            "a decal's normal and material blend by another weight than its albedo, so a road's edge shows the wrong relief");
        check.Expect(d.Blend[1].Enable && d.Blend[1].Op == BlendOp.Min,
            "the surface pair takes a MIN, so every writer's shared prepass depth and the nearest decal's depth survive");
        foreach (DecalImage k in (ReadOnlySpan<DecalImage>)[DecalImage.Albedo, DecalImage.Normal, DecalImage.Material])
            check.Expect(VkDecalClear(k) == new Vector4(0f, 0f, 0f, 1f),
                $"the {k} layer clears to transparent black -- no pixel has a decal yet (got {VkDecalClear(k)})");
        check.Expect(VkDecalClear(DecalImage.Depths).X == 1f
                     && ShaderSource.Get("cx_ownlit_head.glsl").Contains("if (!(z > 0.0 && z < CX_DECAL_UNWRITTEN)) return false;"),
            "the surface pair clears its window depth to the 1.0 CxDecalOn refuses outright, so a pixel no writer "
            + $"reached folds nothing (got {VkDecalClear(DecalImage.Depths).X})");
        check.Expect(ShaderSource.Get("cx_oitout.glsl").Contains("layout(location = 1) out vec2 oDecalSurf;"),
            "the writer's second output is the surface pair on location 1, the attachment this pass puts there");
        check.Expect(ShaderSource.Get("cx_oitout.glsl").Contains("layout(location = 2) out vec4 oDecalNrm;\nlayout(location = 3) out vec4 oDecalPbr;"),
            "the writer's normal and material are locations 2 and 3, the attachments this pass puts there");
        VkDecalState keep = _vkDecals;
        VkSpillState keepSpill = _vkSpill;
        try
        {
            var standIns = new VkColourState { DecalLayer = new ImageId(1), DecalSurf = new ImageId(2), DecalNrm = new ImageId(3), DecalPbr = new ImageId(4) };
            _vkDecals = new VkDecalState { Layer = new ImageId(5), Surf = new ImageId(6), Nrm = new ImageId(7), Pbr = new ImageId(8), LiveAt = _frameSeq + 1 };
            check.Expect(Bound(standIns) == (1, 2, 3, 4),
                "a pass ahead of this frame's decal pass was handed the real layer, which that pass may destroy on a resize");
            check.Expect(VkDecalFold == DecalLayer.ModeNone && VkDecalSkip == DecalLayer.ModeNone,
                "a draw ahead of this frame's decal pass was told to read last frame's layer");
            _vkDecals.LiveAt = _frameSeq;
            check.Expect(Bound(standIns) == (5, 6, 7, 8),
                "a pass after this frame's decal pass was not handed the layer it filled");
            check.Expect(VkDecalFold == DecalLayer.ModeFold, "a layer of stock decals alone pays for reading a normal and material none of them wrote");
            _vkDecals.Own = true;
            check.Expect(VkDecalFold == DecalLayer.ModeFoldOwn, "a road drawn by its own shader lost its normal and material in the fold");
            _vkSpill = new VkSpillState { LiveAt = _frameSeq };
            check.Expect(VkDecalFold == DecalLayer.ModeFoldSpill, "a fluid over a road is not folded in");
            _vkDecals.LiveAt = _frameSeq - 1;
            check.Expect(VkDecalFold == DecalLayer.ModeSpill && VkDecalSkip == DecalLayer.ModeNone && Bound(standIns) == (5, 6, 7, 8),
                "a fluid where no decal lies is not folded in, or has the blended pass drop decals nothing took");
        }
        finally { _vkDecals = keep; _vkSpill = keepSpill; }
        keep = _vkDecals;
        bool decal0 = _batch[0].Decal, decal1 = _batch[1].Decal;
        try
        {
            _vkDecals = new VkDecalState { LiveAt = _frameSeq };
            _batch[0].Decal = _batch[1].Decal = true;
            _vkDecals.Left[1] = true;
            check.Expect(VkDecalMode(DecalLayer.ModeSkip, 0) == DecalLayer.ModeSkip && VkDecalMode(DecalLayer.ModeFold, 0) == DecalLayer.ModeFold,
                "a decal the layer took drew again in the blended pass");
            check.Expect(VkDecalMode(DecalLayer.ModeSkip, 1) == DecalLayer.ModeNone,
                "a decal the pass left out skipped its fragments in the blended pass too, a hole in the road");
            _batch[0].Decal = false;
            check.Expect(VkDecalMode(DecalLayer.ModeSkip, 0) == DecalLayer.ModeNone, "a batch that is no decal skipped fragments");
        }
        finally { _vkDecals = keep; _batch[0].Decal = decal0; _batch[1].Decal = decal1; }
        check.Expect(DecalWriterOf(ownReady: true, altersAlpha: true) == DecalWriter.Own
                     && DecalWriterOf(ownReady: true, altersAlpha: false) == DecalWriter.Own
                     && DecalWriterOf(ownReady: false, altersAlpha: false) == DecalWriter.Plain
                     && DecalWriterOf(ownReady: false, altersAlpha: true) == DecalWriter.None,
            "a road cut by its own shader took the plain writer, which lays it uncut");
        check.Expect(!OitFrontDepthDrawsBatch(laysDepth: true, sitsOitOut: false, decal: true, decalsLive: true),
            "a folded ground decal anchored uOitDepth while VkDecalPass was live, burying underlying washes past CX_OIT_BURIED with zero OIT colour");
        check.Expect(OitFrontDepthDrawsBatch(laysDepth: true, sitsOitOut: false, decal: true, decalsLive: false),
            "a ground decal dropped out of uOitDepth when VkDecalPass was not live");
        check.Expect(OitFrontDepthDrawsBatch(laysDepth: true, sitsOitOut: false, decal: false, decalsLive: true),
            "a non-decal OIT batch (wash or foliage) dropped out of uOitDepth while VkDecalPass was live");
        check.Expect(!OitFrontDepthDrawsBatch(laysDepth: false, sitsOitOut: false, decal: false, decalsLive: false)
                     && !OitFrontDepthDrawsBatch(laysDepth: true, sitsOitOut: true, decal: false, decalsLive: false),
            "a non-depth-laying or OIT sit-out batch anchored uOitDepth");
        log.Info(check.Ok ? "AlloyRenderer.VkDecalSelfCheck: passed" : "AlloyRenderer.VkDecalSelfCheck: FAILED");

        // what each name the lit stage declares is bound to
        static (uint, uint, uint, uint) Bound(VkColourState s)
        {
            VkProgramText t = RustHost.GlslPair("void main() { gl_Position = vec4(0.0); }",
                "layout(rgba8, binding = 0) uniform readonly image2D uDecalLayer;\nlayout(rgba8, binding = 1) uniform readonly image2D uDecalSurf;\n"
                + "layout(rgba8, binding = 2) uniform readonly image2D uDecalNrm;\nlayout(rgba8, binding = 3) uniform readonly image2D uDecalPbr;\n"
                + "void main() { }", new Dictionary<string, uint>());
            uint At(string name) => Array.FindIndex(t.Plan, e => t.Opaques[e.Decl].Name == name) is >= 0 and int k
                ? VkDecalImage((DecalImage)t.Plan[k].Kind, s).Value : uint.MaxValue;
            return (At("uDecalLayer"), At("uDecalSurf"), At("uDecalNrm"), At("uDecalPbr"));
        }
    }
}
