using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The near snow surface golden's fixture: a cover map made by hand -- level ground, a block a metre high beside it and
/// a roof over its far side, seen along a fall that leans -- filtered into the snow field as a frame filters it, a map of the same
/// ground from straight above without the roof, and the surface's vertices worked out over the two. Then the surface is drawn from straight above into an empty frame's prepass and
/// G-buffer, as a frame draws it, and what both wrote is read back beside the vertices.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The cover map's side in texels and in metres, and the height its depths 0..1 span.</summary>
    private const int SheetFixtureSide = 128;
    private const float SheetFixtureM = 32f, SheetFixtureTallM = 20f;
    /// <summary>How far the fall leans, in metres of x a metre it drops.</summary>
    internal const float SheetFixtureLean = 0.4f;
    /// <summary>Where in the cover map, in metres of it, the block begins along x and the roof along y; and their heights.</summary>
    internal const float SheetFixtureBlockX = 19f, SheetFixtureRoofY = 27f, SheetFixtureBlockZ = 1f, SheetFixtureRoofZ = 4f;
    /// <summary>A bag on the ground, and a square of water level with it.</summary>
    internal static readonly Vector4 SheetFixtureBag = new(14f, 14f, 0f, 0.3f), SheetFixturePond = new(10f, 10f, 12f, 12f);
    /// <summary>A spell's sprites four centimetres over the ground: two corners.</summary>
    internal static readonly Vector4 SheetFixtureSpell = new(16f, 22f, 17f, 23f);
    /// <summary>Where the map of the ground lies, and the height its depth begins at.</summary>
    private static readonly Vector3 SheetFixtureGround = new(0.5f * (SheetFixtureM - RustHost.SheetGroundSideM), 0.5f * (SheetFixtureM - RustHost.SheetGroundSideM), -1f);
    /// <summary>How deep the snow lies on open ground, as a share of what lies at full cover: with no noise tile the noise is 0
    /// everywhere, and CxSnowLie makes even drifts of it a quarter deep.</summary>
    internal const float SheetFixtureLies = 0.675f;
    /// <summary>How high the camera stands over the focus, looking down; its frame is <see cref="WorldFixtureSide"/> pixels a
    /// side.</summary>
    internal const float SheetFixtureEyeZ = 10f;

    /// <summary>What one recording wrote: the vertices, and where they were drawn the scene depth, the depth the focus's snow
    /// should have, and the G-buffer's words.</summary>
    internal sealed class SheetFixtureFrame
    {
        public readonly Vector4[] Vertices = new Vector4[RustHost.SheetImageW * RustHost.SheetImageH];
        public readonly float[] Depth = new float[WorldFixtureSide * WorldFixtureSide];
        public readonly WorldFixtureTexel[] Lanes = new WorldFixtureTexel[WorldFixtureSide * WorldFixtureSide];
        /// <summary>The camera the surface was drawn through.</summary>
        public Matrix4x4 Vp;

        /// <summary>A texel of the vertices' image.</summary>
        public Vector4 this[int x, int y] => MemoryMarshal.CreateReadOnlySpan(ref Vertices[y * RustHost.SheetImageW], RustHost.SheetImageW)[x];
    }

    /// <summary>The fixture's own resources.</summary>
    private sealed class SheetFixtureIo
    {
        public ImageId Cover, Heights, Block;
        public BufferId Vertices, Depth, Lanes;
        public PipelineId LanePipe;

        /// <summary>Makes them all. False when one was refused.</summary>
        public bool Make(VkBackend vk, VkSheetState s)
        {
            const int n = SheetFixtureSide, side = WorldFixtureSide;
            const ImageUse Depths = ImageUse.Sampled | ImageUse.DepthTarget | ImageUse.CopySrc | ImageUse.CopyDst;
            Cover = vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.D32F, n, n, 1, 1, 1, 1, Depths, "golden snow surface cover"));
            Heights = vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.D32F, n, n, 1, 1, 2, 1, Depths, "golden snow surface heights"));
            const int ground = RustHost.SheetGroundTexels;
            s.Ground = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, ground, ground, 1, 1, 1, 1, Depths, "golden snow surface ground"));
            Block = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, ground, ground, 1, 1, 1, 1, Depths, "golden snow surface block"));
            s.Vertices = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32F, RustHost.SheetImageW, RustHost.SheetImageH, 1, 1, 1, 1,
                                                      ImageUse.Sampled | ImageUse.Storage | ImageUse.CopySrc, "golden snow surface"));
            long vertices = (long)RustHost.SheetImageW * RustHost.SheetImageH * sizeof(Vector4);
            Vertices = vk.CreateBuffer(new BufferDesc(vertices, BufferUse.CopyDst, MemoryKind.Readback, "golden snow surface readback"));
            Depth = vk.CreateBuffer(new BufferDesc(side * side * sizeof(float), BufferUse.CopyDst, MemoryKind.Readback, "golden snow surface depth"));
            Lanes = vk.CreateBuffer(new BufferDesc(side * side * sizeof(WorldFixtureTexel), BufferUse.Storage | BufferUse.CopySrc, MemoryKind.Device,
                                                   "golden snow surface lanes"));
            LanePipe = vk.CreateCompute(WorldFixtureLaneCs, "golden snow surface lanes");
            return !(Cover.IsNull || Heights.IsNull || s.Ground.IsNull || Block.IsNull || s.Vertices.IsNull || Vertices.IsNull || Depth.IsNull || Lanes.IsNull || LanePipe.IsNull);
        }

        public void Free(VkBackend vk)
        {
            vk.Destroy(Cover); vk.Destroy(Heights); vk.Destroy(Block); vk.Destroy(Vertices); vk.Destroy(Depth); vk.Destroy(Lanes); vk.Destroy(LanePipe);
        }
    }

    /// <summary>The surface over the fixture's ground with snow <paramref name="fullM"/> deep; with
    /// <paramref name="spiltM"/>, under blood that lies on ground so far below its top. Null (with <paramref name="why"/>) when a step was
    /// refused.</summary>
    internal static SheetFixtureFrame? VkSnowSheetFixture(VkBackend vk, ExtenderLog log, float fullM, out string why, float? spiltM = null)
    {
        why = "";
        const int n = SheetFixtureSide, side = WorldFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        var wx = new VkWxSurfState { Dev = vk };
        var s = new VkSheetState { Dev = vk, Colour = VkTargets.ColourDry };
        var io = new SheetFixtureIo();
        var saved = new WorldFixtureSaved();
        saved.Take();
        using var pins = new UniformPins();
        try
        {
            pins.Hold(_log, v => _log = v, log);   // the programs are asked for by a renderer that is up
            pins.Hold(_vkSheet, v => _vkSheet = v, s);
            if (!VkFixtureEnsure(vk, side, side, log)) { why = "the colour pass refused"; return null; }
            if (!VkWxsEnsure(vk, wx, log)) { why = "a surface stage was refused"; return null; }
            VkWxCoverImages(vk, wx, n, Weather.EsmSizeFor(n), 0, log);
            if (wx.CoverDepth.IsNull || wx.Esm1.IsNull || !io.Make(vk, s)) { why = "a fixture resource was refused"; return null; }
            VkDeferredState d = VkDefOn(vk);
            (d.SunActive, d.SunGbufActive, d.NoSoftGbufActive) = (false, false, false);
            pins.Hold(_vkSpill.LiveAt, v => _vkSpill.LiveAt = v, -1);
            pins.Hold(_vkWxs, v => _vkWxs = v, wx);
            for (int t = 0; !VkSheetEnsure(vk, s); t++)
            {
                if (s.Stage != null && !s.Tried) { why = "a stage or a program was refused"; return null; }
                if (t == WorldFixtureTries) { why = "the programs were not built"; return null; }
                WorldFixtureNextFrame();
            }
            if (!SheetFixtureTerms(fullM, out RustAlloySnowSheetTerms terms)) { why = "the plan was refused"; return null; }
            var f = new SheetFixtureFrame();
            why = SheetFixtureRecord(vk, f, s, wx, io, in terms, log, spiltM);
            if (why.Length == 0) return f;
            why += $" ({vk.LastFault})";
            return null;
        }
        finally
        {
            _vkWorld.Collecting = false;
            vk.WaitSubmitted();
            VkDefStageFree(vk, ref s.Stage);
            VkSheetFreePrograms(vk, s);
            vk.Destroy(s.Vertices);
            vk.Destroy(s.Ground);
            io.Free(vk);
            VkWxsFixtureFree(vk, wx);
            saved.Restore();
            _vkDecals.LiveAt = -1;
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>The fixture's one frame, submitted and read back into <paramref name="f"/>; what was refused, or "".</summary>
    private static string SheetFixtureRecord(VkBackend vk, SheetFixtureFrame f, VkSheetState s, VkWxSurfState wx, SheetFixtureIo io,
                                             in RustAlloySnowSheetTerms terms, ExtenderLog log, float? spiltM)
    {
        const int n = SheetFixtureSide, side = WorldFixtureSide;
        const float Near = 0.5f, Far = 100f;
        VkColourState c = _vkc;
        var cl = new CommandList("golden snow surface", 1 << 20, log);
        if (!VkFixtureFrame(vk, cl)) return "the frame's uploads were refused";
        c.Snapshot.BeginFrame();
        cl.ClearDepthLayers(new ClearDepthCmd(io.Cover, 0, 1, SheetFixtureDepth(0f)));
        cl.ClearDepthLayers(new ClearDepthCmd(io.Heights, 0, 1, SheetFixtureDepth(SheetFixtureBlockZ)));
        cl.ClearDepthLayers(new ClearDepthCmd(io.Heights, 1, 1, SheetFixtureDepth(SheetFixtureRoofZ)));
        int bx = (int)(SheetFixtureBlockX / SheetFixtureM * n), ry = (int)(SheetFixtureRoofY / SheetFixtureM * n);
        cl.CopyImage(new CopyImageCmd(io.Heights, new ImageRegion(0, 0, 0, 0), io.Cover, new ImageRegion(0, bx, 0, 0), n - bx, n, 1));
        cl.CopyImage(new CopyImageCmd(io.Heights, new ImageRegion(0, 0, 0, 1), io.Cover, new ImageRegion(0, 0, ry, 0), n, n - ry, 1));
        const int ground = RustHost.SheetGroundTexels;
        cl.ClearDepthLayers(new ClearDepthCmd(s.Ground, 0, 1, GroundDepth(0f)));
        cl.ClearDepthLayers(new ClearDepthCmd(io.Block, 0, 1, GroundDepth(SheetFixtureBlockZ)));
        int gx = (int)MathF.Round((SheetFixtureBlockX - SheetFixtureGround.X) / RustHost.SheetGroundSideM * ground);
        cl.CopyImage(new CopyImageCmd(io.Block, new ImageRegion(0, 0, 0, 0), s.Ground, new ImageRegion(0, gx, 0, 0), ground - gx, ground, 1));
        cl.ReadImages([s.Ground]);
        if (!VkWxFilterRecord(cl, wx, io.Cover, 0, n, wx.EsmSize) || !VkWxFlush(cl, wx)) return "the snow field was refused";
        wx.EsmHolds = true;
        if (!VkSheetDispatch(cl, s, in terms)) return "the surface's dispatch was refused";
        VkSheetRecord(cl, c);
        s.Live = true;
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Vertices, new ImageRegion(0, 0, 0, 0), RustHost.SheetImageW, RustHost.SheetImageH, io.Vertices, 0));

        // no batch of the scene's: the frame holds the surface alone
        _gCutoutStart = _gA2cStart = _gOpaqueEnd = _gBlendEnd = 0;
        _passFrustumOk = false;
        var eye = new Vector3(terms.Plan.Focus.X, terms.Plan.Focus.Y, SheetFixtureEyeZ);
        f.Vp = Matrix4x4.CreateLookAt(eye, eye with { Z = 0f }, Vector3.UnitY)
             * WorldDepth.Fold(Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, Near, Far));
        int* viewport = stackalloc int[4] { 0, 0, side, side };
        bool ids = VkIdBegin(vk, side, side, log);
        _vkDecals.LiveAt = -1;
        if (!VkPrepass(cl, c, f.Vp, viewport, Near, Far, false, CullPassVk.PhasePrepass)) return "the prepass was refused";
        if (!VkSheetDepth(cl, c, f.Vp, viewport, Near, Far)) return "the surface's depth was refused";
        if (!s.Live) return "the surface's depth was not drawn";
        VkCopyDepth(cl, c);
        if (spiltM is { } under && !WorldFixturePool(vk, cl, c, log, under, raised: true)) return "the blood was refused";
        c.G3Written = false;
        if (!VkGbufPass(vk, cl, c, f.Vp, viewport, Near, Far, false, s.Colour, gbuf: true, wantG3: false, refl: false, keep: true, out _))
            return "the G-buffer pass was refused";
        if (!_vkWorld.AnyDrawn) return "the surface was not drawn into the G-buffer";
        cl.CopyImageToBuffer(new CopyToBufferCmd(c.Depth, new ImageRegion(0, 0, 0, 0), side, side, io.Depth, 0));
        ImageId idImg = ids ? _vkIds.Tex : c.TexU2D;
        ReadOnlySpan<ImageId> read = [c.G0, c.G1, c.G2, idImg, c.TexU2D];
        cl.ReadImages(read);
        cl.SetPipeline(io.LanePipe);
        cl.BindSet(0, new BindSet(default, [new BufferBinding(SsboSlots.GoldenOut, io.Lanes)],
                                  [new ImageBinding(0, c.G0), new ImageBinding(1, c.G1), new ImageBinding(2, c.G2), new ImageBinding(3, idImg), new ImageBinding(4, c.TexU2D)],
                                  default));
        cl.Dispatch(side / 8, side / 8);
        return vk.Submit(cl) && vk.ReadBack(io.Vertices, MemoryMarshal.AsBytes(f.Vertices.AsSpan())) && vk.ReadBack(io.Depth, MemoryMarshal.AsBytes(f.Depth.AsSpan()))
               && vk.ReadBack(io.Lanes, MemoryMarshal.AsBytes(f.Lanes.AsSpan())) ? "" : "the submit or a readback was refused";

        static float GroundDepth(float z) => (z - SheetFixtureGround.Z) / RustHost.SheetGroundDeepM;
    }

    /// <summary>The cover map's depth of a height.</summary>
    private static float SheetFixtureDepth(float z) => 0.5f - z / SheetFixtureTallM;

    /// <summary>The surface's terms round the middle of the map's ground: full cover, no prints, no map of the area.</summary>
    private static bool SheetFixtureTerms(float fullM, out RustAlloySnowSheetTerms t)
    {
        t = default;
        const float Half = 0.5f * SheetFixtureM;
        var ask = new RustAlloySheetAsk { Focus = new Vector3(Half, Half, 0f), Cover = 1f, FullM = fullM, Extent = new Vector2(64f, 64f), On = 1, View = 1, Maps = 1 };
        var r = new Vector3(SheetFixtureBag.W);
        var foot = new Vector3(SheetFixtureBag.X, SheetFixtureBag.Y, SheetFixtureBag.Z + SheetFixtureBag.W);
        ReadOnlySpan<RustAlloySheetBox> things =
        [
            new() { Min = foot - r, Max = foot + r },
            new() { Min = new(SheetFixtureSpell.X, SheetFixtureSpell.Y, 0f), Max = new(SheetFixtureSpell.Z, SheetFixtureSpell.W, 0.04f), Kind = RustAlloySheetKind.Sprites },
        ];
        var pond = new RustAlloySheetBox { Min = new(SheetFixturePond.X, SheetFixturePond.Y, 0f), Max = new(SheetFixturePond.Z, SheetFixturePond.W, 0f) };
        RustAlloySheetPlan plan;
        fixed (RustAlloySheetBox* at = things)
            if (RustHost.cxrs_alloy_snow_sheet_plan(&ask, at, (uint)things.Length, &pond, 1, &plan) == 0) return false;
        t.Plan = plan;
        t.CoverVp = new Matrix4x4(1f / Half, 0f, 0f, 0f, 0f, 1f / Half, 0f, 0f, SheetFixtureLean / Half, 0f, -2f / SheetFixtureTallM, 0f, -1f, -1f, 0f, 1f);
        t.Ground = new Vector4(SheetFixtureGround, RustHost.SheetGroundDeepM);
        t.Weather = new Vector4(0f, 1f, 0f, 0f);
        t.SnowLook = new Vector4(0f, 0f, 0f, 0.6f);
        t.CoverEsm = new Vector4(0.2f / SheetFixtureTallM, 0.15f / SheetFixtureTallM, 1f, 0.2f / SheetFixtureTallM);
        t.WxEdge = new Vector4(1f / SheetFixtureM, 0.3f, 0f, 4f);
        t.SnowForm = new Vector4(0f, 0f, fullM, 0f);
        t.Eye = new Vector3(Half, Half, SheetFixtureEyeZ);
        return true;
    }
}
