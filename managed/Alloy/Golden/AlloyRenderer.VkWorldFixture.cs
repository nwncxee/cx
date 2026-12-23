using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The world golden's fixture: a fixed scene of five batches -- an opaque pair, a keyhole one, a cutout, a
/// coverage-tail cutout and a split wash -- staged in the batch tables as the route stages them, then the depth
/// prepass and the G-buffer pass recorded through <see cref="VkPrepass"/> and <see cref="VkGbufPass"/> as a frame
/// records them, off the frame's draw order or off cull-shaped indirect lists, and every target the two write read
/// back. After them the opaque pair goes through <see cref="VkDecalPass"/> as ground decals lying on their own
/// prepassed surfaces, and the decal layer it writes is read back too. Last, three of the draws go through
/// <see cref="VkMoverMotion"/> as movers under a camera that stood half a unit to the right a frame ago, and the
/// velocity target it writes is read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture frame's side, in pixels.</summary>
    internal const int WorldFixtureSide = 64;

    /// <summary>Words a pixel's lanes read back as (<see cref="WorldFixtureTexel"/>).</summary>
    private const int WorldFixtureLanes = 11;

    /// <summary>The fixture's batches and draws.</summary>
    internal const int WorldFixtureGroups = 5, WorldFixtureDrawN = 6;

    /// <summary>The batches' boundaries as the route leaves them: cutouts from 2, the coverage tail from 3, the
    /// opaque set ending at 4, and the blended run (one split wash) at 5.</summary>
    internal const int WorldFixtureCutout = 2, WorldFixtureA2c = 3, WorldFixtureOpaqueEnd = 4;

    /// <summary>The draws the fixture moves (<see cref="VkMoverMotion"/>): the opaque pair, nearer-or-equal, and the
    /// cutout, equal; and where the camera stood a frame ago, on x.</summary>
    internal static readonly int[] WorldFixtureMovers = [0, 1, 3];
    internal const float WorldFixtureCameraWas = 0.5f;

    /// <summary>The first owned slot the fixture takes; one per draw from it, clear of the lightmap fixture's.</summary>
    private const int WorldFixtureSlot = 1200;

    /// <summary>The fixture quad's mesh content key.</summary>
    private const ulong WorldFixtureContent = 0x776f_726c_6466_0000UL;   // not-an-offset: "worldf" -- a content key

    /// <summary>Floats in a static arena vertex: position, normal, texture UV, chart UV, tangent and paint words.</summary>
    private const int WorldFixtureStride = 12;

    /// <summary>One draw of the fixture: its batch and the strip of the unit quad it is stretched over, x0..x1 at
    /// depth z, the full frame tall. The camera sits at z = 10 looking down -z; nearer is larger z.</summary>
    private readonly record struct WorldFixtureDraw(int Group, float X0, float X1, float Z);

    /// <summary>One velocity texel as the Rg16F target stores it.</summary>
    private readonly record struct WorldFixtureVelTexel(Half X, Half Y);

    /// <summary>One decal-readback texel: the layer's alpha, then its depth.</summary>
    private readonly record struct WorldFixtureDecalTexel(float A, float Z);

    /// <summary>The scene, in draw order. Batch 0's two draws overlap on x -6..-5, the second nearer; the cutout
    /// (2) and the coverage tail (3) sample the checker; the split wash (4) draws its solid texels as an interior.</summary>
    private static readonly WorldFixtureDraw[] WorldFixturePlan =
    [
        new(0, -9f, -5f, 0f), new(0, -6f, -2f, 2f), new(1, -2f, 1f, 0.5f), new(2, 1f, 4f, 1f), new(3, 4f, 7f, 0.5f),
        new(4, 7f, 9.5f, 0f),
    ];

    /// <summary>One pixel's lanes as the readback dispatch writes them: G0's four words, G1's four, G2's two, then
    /// the vis-ID.</summary>
    [StructLayout(LayoutKind.Sequential)]
    internal readonly record struct WorldFixtureTexel(uint G0X, uint G0Y, uint G0Z, uint G0W, uint G1X, uint G1Y, uint G1Z,
                                                      uint G1W, uint G2X, uint G2Y, uint Id);

    /// <summary>What one recording of the fixture wrote: the scene depth, the HDR target, each pixel's lanes
    /// (<see cref="WorldFixtureLanes"/> words), the draws the passes counted, and which batches the prepass drew.</summary>
    internal sealed class WorldFixtureFrame
    {
        public readonly float[] Depth = new float[WorldFixtureSide * WorldFixtureSide];
        /// <summary>Each pixel's four HDR halves as one word, compared by bits.</summary>
        public readonly ulong[] Hdr = new ulong[WorldFixtureSide * WorldFixtureSide];
        public readonly WorldFixtureTexel[] Lanes = new WorldFixtureTexel[WorldFixtureSide * WorldFixtureSide];
        public long Drawn, Skipped;
        /// <summary>Each pixel's decal layer alpha (what of the surface shows through: 1 with no decal) and its surface
        /// pair's decal view depth, after the decal pass drew the
        /// opaque pair into the layer; the draws it counted, and whether the layer went live.</summary>
        public readonly float[] DecalA = new float[WorldFixtureSide * WorldFixtureSide], DecalZ = new float[WorldFixtureSide * WorldFixtureSide];
        public long DecalDrawn;
        public bool DecalLive;
        /// <summary>Each pixel's velocity (previous minus current position, render pixels) after the mover sweep, and the
        /// movers it drew.</summary>
        public readonly Vector2[] Vel = new Vector2[WorldFixtureSide * WorldFixtureSide];
        public long MoverDrawn;
        /// <summary>The highlight mask over the frame's depth (one RGBA8 word a pixel), when the fixture was asked for it.</summary>
        public readonly uint[] Mask = new uint[WorldFixtureSide * WorldFixtureSide];
        /// <summary>The glow's occluder over the same depth, beside it.</summary>
        public readonly uint[] Occluder = new uint[WorldFixtureSide * WorldFixtureSide];

        /// <summary>Row <paramref name="y"/> of <see cref="Depth"/>, top first.</summary>
        public ReadOnlySpan<float> DepthRow(int y) => Depth.AsSpan(y * WorldFixtureSide, WorldFixtureSide);
        public readonly bool[] Prepassed = new bool[WorldFixtureGroups];
    }

    /// <summary>The fixture recorded once per entry of <paramref name="indirect"/>, each twice so the second sees
    /// built pipelines, the second kept. Null (with <paramref name="why"/>) when a step was refused. Every table, knob and slot the
    /// fixture touches is back when it returns.</summary>
    internal static WorldFixtureFrame?[]? VkWorldFixture(VkBackend vk, ExtenderLog log, ReadOnlySpan<bool> indirect, out string why,
                                                         bool mask = false)
    {
        why = "";
        const int side = WorldFixtureSide, groups = WorldFixtureGroups, draws = WorldFixtureDrawN;
        if (_capturing) { why = "a capture is running"; return null; }
        var saved = new WorldFixtureSaved();
        saved.Take();
        int range = 0;
        uint tex = 0;
        var placed = new bool[draws];
        BufferId cmd = default, cnt = default, slot = default, lanes = default, rb = default, decal = default, velRb = default;
        ImageId vel = default, maskImg = default, occlImg = default;
        BufferId maskRb = default;
        int recipe = -1;
        PipelineId lanePipe = default, decalPipe = default;
        Knob<bool>[] onKnobs = [Renderer.Prepass, Renderer.PrepassFeat, Renderer.PrepassKey, Renderer.DepthEqual, Renderer.IdTarget];
        var knobWas = new bool[onKnobs.Length];
        int a2cWas = Renderer.A2c.V;
        for (int i = 0; i < onKnobs.Length; i++) knobWas[i] = onKnobs[i].V;
        try
        {
            for (int i = 0; i < onKnobs.Length; i++) onKnobs[i].V = true;
            // the coverage layer stays unarmed, so the tail draws in the G-buffer pass, cut
            Renderer.A2c.V = 0;
            if (!VkFixtureEnsure(vk, side, side, log) || !MeshArena.ResetForCheck()) { why = "the colour pass or the arena refused"; return null; }
            range = MeshArena.AcquireRaw(WorldFixtureContent, MeshArena.Fmt.Static, 4, WorldFixtureQuad(), WorldFixtureIdx, 6,
                                         null, 0, null, 0, Vector3.Zero, new Vector3(1f, 1f, 0f));
            if (range <= 0) { why = "the arena refused the quad"; return null; }
            MeshArena.VkPumpForCheck(vk);
            MeshArena.FakeResidentForCheck(MeshArena.Fmt.Static);
            if (!MeshArena.Draw(range, 0, out int baseVertex, out nint off, out int count, out _)) { why = "the quad did not publish"; return null; }
            // a recipe drawing the quad, so the movers read as the database's slots the sweep takes
            recipe = DrawRecipe.FlagsForCheck(default);
            if (recipe < 0) { why = "the recipe table is full"; return null; }
            DrawRecipe.RangeForCheck(recipe, range);

            tex = VkTextures.NewName();
            ImageId img = VkTextures.Create(vk, tex, Format.Rgba8, 2, 8, 1, false,
                                            new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp), "golden world checker");
            if (img.IsNull || !vk.Upload(img, 0, 0, WorldFixtureChecker())) { why = "the checker texture was refused"; return null; }

            _recOwnCap = Math.Max(_recOwnCap, WorldFixtureSlot + draws);
            for (int g = 0; g < groups; g++) WorldFixtureBatch(g, (int)tex);
            var cmds = new uint[draws * CullPass.CmdUints];
            var slots = new uint[draws];
            for (int d = 0; d < draws; d++)
            {
                WorldFixtureDraw p = WorldFixturePlan[d];
                Matrix4x4 model = Matrix4x4.CreateScale(p.X1 - p.X0, 24f, 1f) * Matrix4x4.CreateTranslation(p.X0, -12f, p.Z);
                placed[d] = PlaceFixture(WorldFixtureSlot + d, 0, d, model);
                if (!placed[d]) { why = $"slot {WorldFixtureSlot + d} is taken"; return null; }
                WorldFixtureRecord(WorldFixtureSlot + d, p.Group, model, tex);
                if (mask && p.Group == WorldFixtureOpaqueEnd) _dData[WorldFixtureSlot + d].Alpha = WorldFixtureWashAlpha;
                _dCount[d] = count; _dOff[d] = off; _dBase[d] = baseVertex; _dSlot[d] = WorldFixtureSlot + d;
                cmds[d * CullPass.CmdUints] = (uint)count;
                cmds[d * CullPass.CmdUints + 1] = 1;
                cmds[d * CullPass.CmdUints + 2] = (uint)(off / sizeof(ushort));
                cmds[d * CullPass.CmdUints + 3] = (uint)baseVertex;
                // one level, so the mover sweep resolves the draw as the table holds it whether the cull ran or not
                _dSrc[d] = new CullSrcRec { IndexCount = (uint)count, FirstIndex = (uint)(off / sizeof(ushort)), BaseVertex = (uint)baseVertex };
                slots[d] = (uint)(WorldFixtureSlot + d);
            }
            var counts = new uint[groups];
            for (int g = 0; g < groups; g++) counts[g] = (uint)_gLen[g];
            cmd = WorldFixtureBuffer(vk, MemoryMarshal.AsBytes(cmds.AsSpan()), BufferUse.Storage | BufferUse.Indirect, "golden world commands");
            cnt = WorldFixtureBuffer(vk, MemoryMarshal.AsBytes(counts.AsSpan()), BufferUse.Storage | BufferUse.Indirect, "golden world counts");
            slot = WorldFixtureBuffer(vk, MemoryMarshal.AsBytes(slots.AsSpan()), BufferUse.Storage, "golden world slots");
            lanes = vk.CreateBuffer(new BufferDesc((long)side * side * WorldFixtureLanes * sizeof(uint), BufferUse.Storage | BufferUse.CopySrc,
                                                   MemoryKind.Device, "golden world lanes"));
            rb = vk.CreateBuffer(new BufferDesc((long)side * side * (sizeof(float) + 4 * 2), BufferUse.CopyDst, MemoryKind.Readback,
                                                "golden world readback"));
            lanePipe = vk.CreateCompute(WorldFixtureLaneCs, "golden world lanes");
            decal = vk.CreateBuffer(new BufferDesc((long)side * side * 2 * sizeof(float), BufferUse.Storage | BufferUse.CopySrc,
                                                   MemoryKind.Device, "golden world decal lanes"));
            decalPipe = vk.CreateCompute(WorldFixtureDecalCs, "golden world decal lanes");
            vel = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rg16F, side, side, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.CopySrc,
                                               "golden world velocity"));
            velRb = vk.CreateBuffer(new BufferDesc((long)side * side * 2 * sizeof(ushort), BufferUse.CopyDst, MemoryKind.Readback,
                                                   "golden world velocity readback"));
            if (cmd.IsNull || cnt.IsNull || slot.IsNull || lanes.IsNull || rb.IsNull || lanePipe.IsNull || decal.IsNull || decalPipe.IsNull
                || vel.IsNull || velRb.IsNull)
            {
                why = "a readback or list resource was refused";
                return null;
            }
            if (mask)
            {
                maskImg = WorldFixtureMaskImage(vk, "golden highlight mask");
                occlImg = WorldFixtureMaskImage(vk, "golden glow occluder");
                maskRb = vk.CreateBuffer(new BufferDesc((long)side * side * sizeof(uint) * 2, BufferUse.CopyDst, MemoryKind.Readback,
                                                        "golden highlight mask readback"));
                if (maskImg.IsNull || occlImg.IsNull || maskRb.IsNull || !VkHlPrograms(vk, VkHlOwner(vk), log)
                    || !VkGlowOccluder(vk, VkGlowOwner(vk), log))
                {
                    why = "the highlight mask's targets or programs were refused";
                    return null;
                }
            }
            // the cull's last batch sorted (drawn without a count), the rest compacted against their counts
            var block = new CullBlock { DrawN = draws, CompactBelow = groups - 1, SortEnd = groups };

            VkColourState s = _vkc;
            VkDeferredState def = _vkdef;
            s.GbufWritten = true; s.G3Written = false; s.MoverDebt = false;
            def.SunActive = def.SunGbufActive = def.NoSoftGbufActive = false;
            _mvN = 0;
            foreach (int d in WorldFixtureMovers)
                _mvDraw[_mvN++] = new MoverDraw { Draw = d, Test = WorldFixturePlan[d].Group == WorldFixtureCutout ? CompareOp.Equal : WorldDepth.NearerOrEqual };
            _mvDangly = false;
            _passFrustumOk = false;
            var frames = new WorldFixtureFrame?[indirect.Length];
            for (int m = 0; m < indirect.Length; m++)
            {
                bool ind = indirect[m];
                for (int pass = 0; pass < 2; pass++)
                {
                    var f = new WorldFixtureFrame();
                    var io = new WorldFixtureIo(lanes, rb, lanePipe, decal, decalPipe, vel, velRb, recipe, maskImg, occlImg, maskRb);
                    bool ok = ind ? CullPassVk.WithFixtureLists(cmd, cnt, slot, in block, () => WorldFixtureRecordFrame(vk, f, true, io, log))
                                  : WorldFixtureRecordFrame(vk, f, false, io, log);
                    if (!ok) { why = $"recording {(ind ? "indirect" : "direct")} was refused"; return null; }
                    frames[m] = f;
                }
            }
            return frames;
        }
        finally
        {
            _vkWorld.Collecting = false;
            vk.WaitSubmitted();
            vk.Destroy(cmd); vk.Destroy(cnt); vk.Destroy(slot); vk.Destroy(lanes); vk.Destroy(rb); vk.Destroy(lanePipe);
            vk.Destroy(decal); vk.Destroy(decalPipe); vk.Destroy(vel); vk.Destroy(velRb);
            vk.Destroy(maskImg); vk.Destroy(occlImg); vk.Destroy(maskRb);
            _vkDecals.LiveAt = -1;
            _vkDecals.Writing = false;
            for (int d = 0; d < draws; d++)
                if (placed[d]) ClearFixture(WorldFixtureSlot + d);
            if (recipe >= 0) { DrawRecipe.RangeForCheck(recipe, -1); DrawRecipe.ReleaseForCheck(recipe); }
            if (tex != 0) VkTextures.Forget(tex);
            if (range > 0) MeshArena.Release(range);
            MeshArena.FrameEdgeForCheck();
            MeshArena.VkForgetForCheck();
            MeshArena.ResetForCheck();
            saved.Restore();
            for (int i = 0; i < onKnobs.Length; i++) onKnobs[i].V = knobWas[i];
            Renderer.A2c.V = a2cWas;
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>The fixture's readback buffers and dispatches.</summary>
    private readonly record struct WorldFixtureIo(BufferId Lanes, BufferId Rb, PipelineId LanePipe, BufferId Decal, PipelineId DecalPipe,
                                                  ImageId Vel, BufferId VelRb, int Recipe, ImageId Mask = default,
                                                  ImageId Occluder = default, BufferId MaskRb = default);

    /// <summary>One frame of the fixture: the lead-in, the prepass, the depth copy and the G-buffer pass as
    /// <see cref="VkRecordFrame"/> records them, then the decal pass over the opaque pair, then the mover sweep into a
    /// cleared velocity target, then the targets read back
    /// into <paramref name="f"/>. The decal pass runs after the G-buffer pass (a frame runs it before), so the G-buffer
    /// folds no layer and reads as it does without one.</summary>
    private static bool WorldFixtureRecordFrame(VkBackend vk, WorldFixtureFrame f, bool indirect, in WorldFixtureIo io, ExtenderLog log)
    {
        BufferId lanes = io.Lanes, rb = io.Rb;
        PipelineId lanePipe = io.LanePipe;
        const int side = WorldFixtureSide;
        VkColourState s = _vkc;
        var cl = new CommandList("golden world frame", 1 << 18, log);
        if (!VkFixtureFrame(vk, cl)) return false;
        s.Drawn = s.Skipped = 0;
        s.Snapshot.BeginFrame();
        Matrix4x4 view = Matrix4x4.CreateLookAt(new Vector3(0f, 0f, 10f), Vector3.Zero, Vector3.UnitY);
        Matrix4x4 proj = WorldDepth.Fold(Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, 0.5f, 100f));
        Matrix4x4 vp = view * proj;
        int* viewport = stackalloc int[4] { 0, 0, side, side };
        bool ids = VkIdBegin(vk, side, side, log);
        _vkDecals.LiveAt = -1;
        if (!VkPrepass(cl, s, vp, viewport, 0.5f, 100f, indirect, CullPassVk.PhasePrepass)) return false;
        VkCopyDepth(cl, s);
        if (!VkGbufPass(vk, cl, s, vp, viewport, 0.5f, 100f, indirect, VkTargets.ColourDry, gbuf: true, wantG3: false, refl: false,
                        keep: true, out _))
            return false;
        long drawn = s.Drawn, skipped = s.Skipped;
        // the opaque pair as ground decals, each on its own prepassed surface where it is the nearest
        _gDecal[0] = true;
        float z0 = DecalLayer.Z0, z1 = DecalLayer.Z1;
        DecalLayer.SetCamera(proj);
        bool decalOk = VkDecalPass(vk, cl, 0, 1, vp, viewport, 0.5f, 100f, can: true, indirect, log);
        DecalLayer.SetCamera(new Matrix4x4 { M33 = z0, M43 = z1 });
        _gDecal[0] = false;
        if (!decalOk) return false;
        VkDecalState d = _vkDecals;
        f.DecalLive = d.Live;
        f.DecalDrawn = s.Drawn - drawn;
        if (f.DecalLive)
        {
            ReadOnlySpan<ImageId> pair = [d.Layer, d.Surf];
            cl.ReadImages(pair, Access.StorageRead);
            cl.SetPipeline(io.DecalPipe);
            cl.BindSet(0, new BindSet(default, [new BufferBinding(SsboSlots.GoldenOut, io.Decal)], default,
                                      [new ImageBinding(0, d.Layer), new ImageBinding(1, d.Surf)]));
            cl.Dispatch(side / 8, side / 8);
        }
        // the movers over a velocity target the camera field left at rest
        long moved = _mvDrawn;
        ReadOnlySpan<ColorAttachment> velAt = [new(io.Vel, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(velAt));
        cl.EndRenderPass();
        Matrix4x4 prevVp = Matrix4x4.CreateLookAt(new Vector3(WorldFixtureCameraWas, 0f, 10f), new Vector3(WorldFixtureCameraWas, 0f, 0f),
                                                  Vector3.UnitY) * proj;
        // the sweep takes only the database's slots: the movers read as one for its recording
        foreach (int m in WorldFixtureMovers) { _oDbPart[WorldFixtureSlot + m] = 0; _oDbRecipe[WorldFixtureSlot + m] = io.Recipe; }
        VkMoverMotion(vk, cl, io.Vel, side, side, &vp, in prevVp, log);
        foreach (int m in WorldFixtureMovers) { _oDbPart[WorldFixtureSlot + m] = -1; _oDbRecipe[WorldFixtureSlot + m] = -1; }
        f.MoverDrawn = _mvDrawn - moved;
        long px = (long)side * side;
        cl.CopyImageToBuffer(new CopyToBufferCmd(io.Vel, new ImageRegion(0, 0, 0, 0), side, side, io.VelRb, 0));
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Depth, new ImageRegion(0, 0, 0, 0), side, side, rb, 0));
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Hdr, new ImageRegion(0, 0, 0, 0), side, side, rb, px * sizeof(float)));
        ImageId idImg = ids ? _vkIds.Tex : s.TexU2D;
        ReadOnlySpan<ImageId> read = [s.G0, s.G1, s.G2, idImg];
        cl.ReadImages(read);
        cl.SetPipeline(lanePipe);
        cl.BindSet(0, new BindSet(default, [new BufferBinding(SsboSlots.GoldenOut, lanes)],
                                  [new ImageBinding(0, s.G0), new ImageBinding(1, s.G1), new ImageBinding(2, s.G2), new ImageBinding(3, idImg)],
                                  default));
        cl.Dispatch(side / 8, side / 8);
        if (!io.MaskRb.IsNull && !WorldFixtureMask(vk, cl, s, in vp, viewport, in io)) return false;
        var bytes = new byte[px * (sizeof(float) + 4 * 2)];
        var vel = new WorldFixtureVelTexel[px];
        if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes) || !vk.ReadBack(lanes, MemoryMarshal.AsBytes(f.Lanes.AsSpan()))
            || !vk.ReadBack(io.VelRb, MemoryMarshal.AsBytes(vel.AsSpan())))
            return false;
        for (int i = 0; i < px; i++) f.Vel[i] = new Vector2((float)vel[i].X, (float)vel[i].Y);
        if (!io.MaskRb.IsNull)
        {
            var both = new uint[px * 2];
            if (!vk.ReadBack(io.MaskRb, MemoryMarshal.AsBytes(both.AsSpan()))) return false;
            both.AsSpan(0, (int)px).CopyTo(f.Mask);
            both.AsSpan((int)px).CopyTo(f.Occluder);
        }
        if (f.DecalLive)
        {
            var dec = new WorldFixtureDecalTexel[px];
            if (!vk.ReadBack(io.Decal, MemoryMarshal.AsBytes(dec.AsSpan()))) return false;
            for (int i = 0; i < px; i++) { f.DecalA[i] = dec[i].A; f.DecalZ[i] = dec[i].Z; }
        }
        MemoryMarshal.Cast<byte, float>(bytes.AsSpan(0, (int)px * sizeof(float))).CopyTo(f.Depth);
        MemoryMarshal.Cast<byte, ulong>(bytes.AsSpan((int)px * sizeof(float))).CopyTo(f.Hdr);
        f.Drawn = drawn;
        f.Skipped = skipped;
        Array.Copy(_gPrepassed, f.Prepassed, WorldFixtureGroups);
        return true;
    }

    /// <summary>The highlighted draws of the mask golden: the far quad, the near quad over it and the cut quad, each its own
    /// root; the near quad is gathered first, so a far one drawn through it would show.</summary>
    internal static readonly int[] WorldFixtureMaskDraws = [1, 0, 3];
    internal static readonly Vector3[] WorldFixtureMaskColours = [new(0f, 1f, 0f), new(1f, 0f, 0f), new(0f, 0f, 1f)];

    /// <summary>The occluder golden's draws: the mask's own, then the wash twice, at the alpha its record is given.</summary>
    internal static readonly int[] WorldFixtureOccluderDraws = [1, 0, 3, 5, 5];
    internal const float WorldFixtureWashAlpha = 0.5f;

    private static ImageId WorldFixtureMaskImage(VkBackend vk, string label)
        => vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, WorldFixtureSide, WorldFixtureSide, 1, 1, 1, 1,
                                        ImageUse.ColorTarget | ImageUse.CopySrc, label));

    /// <summary>The highlight mask of <see cref="WorldFixtureMaskDraws"/> over the frame's depth into
    /// <see cref="WorldFixtureIo.Mask"/>, and the glow occluder of <see cref="WorldFixtureOccluderDraws"/> into
    /// <see cref="WorldFixtureIo.Occluder"/>, copied out one after the other.</summary>
    private static bool WorldFixtureMask(VkBackend vk, CommandList cl, VkColourState s, in Matrix4x4 vp, int* viewport, in WorldFixtureIo io)
    {
        const int side = WorldFixtureSide;
        int n = WorldFixtureMaskDraws.Length;
        var groups = new int[n];
        var cut = new bool[n];
        for (int k = 0; k < n; k++)
        {
            groups[k] = WorldFixturePlan[WorldFixtureMaskDraws[k]].Group;
            cut[k] = _gCls[groups[k]] == (byte)AlloyClass.Cutout;
        }
        VkHlState h = VkHlOwner(vk);
        Highlight.MaskDrawsSaved was = Highlight.MaskDrawsForCheck(WorldFixtureMaskDraws, groups, WorldFixtureMaskColours, cut);
        try
        {
            if (!VkRecordMaskPass(cl, s, h, io.Mask, in vp, viewport, 0.5f, 100f, n, occluder: null, out _)) return false;
        }
        finally
        {
            Highlight.RestoreMaskDrawsForCheck(was);
        }
        cl.CopyImageToBuffer(new CopyToBufferCmd(io.Mask, new ImageRegion(0, 0, 0, 0), side, side, io.MaskRb, 0));
        int[] occluders = WorldFixtureOccluderDraws;
        (int[], int[], int) glowWas = Highlight.GlowDrawsForCheck(occluders, Array.ConvertAll(occluders, d => WorldFixturePlan[d].Group));
        try
        {
            if (!VkRecordMaskPass(cl, s, h, io.Occluder, in vp, viewport, 0.5f, 100f, occluders.Length, VkGlowOwner(vk).Occl, out _)) return false;
        }
        finally
        {
            Highlight.RestoreGlowDrawsForCheck(glowWas);
        }
        cl.CopyImageToBuffer(new CopyToBufferCmd(io.Occluder, new ImageRegion(0, 0, 0, 0), side, side, io.MaskRb, (long)side * side * sizeof(uint)));
        return true;
    }

    /// <summary>Batch <paramref name="g"/> of the fixture, as the route stages it: lit, static, culled except the keyhole
    /// batch, the checker on the cut and wash ones.</summary>
    private static void WorldFixtureBatch(int g, int tex)
    {
        int start = -1, len = 0;
        for (int d = 0; d < WorldFixtureDrawN; d++)
            if (WorldFixturePlan[d].Group == g) { if (start < 0) start = d; len++; }
        _gStart[g] = start; _gLen[g] = len;
        _gVao[g] = (int)MeshArena.Fmt.Static;
        _gCls[g] = (byte)(g < WorldFixtureCutout ? AlloyClass.Opaque : g < WorldFixtureOpaqueEnd ? AlloyClass.Cutout : AlloyClass.Blended);
        _gTex[g] = g >= WorldFixtureCutout ? tex : 0;
        _gTexN.AsSpan(g * MapSlots, MapSlots).Clear();
        _gMode[g] = 0;
        _gLit[g] = true;
        _gFeat[g] = (int)ShaderFeature.None;
        _gDis[g] = g == 1;
        _gA2c[g] = g == WorldFixtureA2c;
        _gPrepassed[g] = false;
        _gNoCull[g] = g == 1;
        _gDecal[g] = false;
        _gSrc[g] = Issue.AuroraSrcAlpha;
        _gDst[g] = Issue.AuroraOneMinusSrcAlpha;
        _gWash[g] = g == WorldFixtureOpaqueEnd ? WashSplit : (byte)0;
        _gGob[g] = IntPtr.Zero;
        _gCutoutStart = WorldFixtureCutout;
        _gA2cStart = WorldFixtureA2c;
        _gOpaqueEnd = WorldFixtureOpaqueEnd;
        _gBlendEnd = _gWaterEnd = WorldFixtureGroups;
        _drawN = WorldFixtureDrawN;
    }

    /// <summary>Draw record <paramref name="i"/> for a draw of batch <paramref name="g"/>: a colour of the batch's own,
    /// and the checker as its diffuse on the batches that sample it.</summary>
    private static void WorldFixtureRecord(int i, int g, in Matrix4x4 model, uint tex)
    {
        float k = 0.2f + 0.15f * g;
        _dData[i] = new DrawRecordBlock
        {
            Model = model, Prev = model, Cos = 1f, Sin = 0f, Alpha = 1f,
            AmbR = 0.2f, AmbG = 0.2f, AmbB = 0.2f, DifR = k, DifG = 1f - k, DifB = 0.5f,
            FeatY = -1f, FeatZ = -1f, FeatW = DrawRecordBlock.EncodeFeatW(false, false),
        };
        _dTexH[i] = default;
        if (g >= WorldFixtureCutout) _dTexH[i][0] = tex;
    }

    /// <summary>A device buffer holding <paramref name="bytes"/>.</summary>
    private static BufferId WorldFixtureBuffer(VkBackend vk, ReadOnlySpan<byte> bytes, BufferUse use, string label)
    {
        BufferId b = vk.CreateBuffer(new BufferDesc(bytes.Length, use | BufferUse.CopyDst, MemoryKind.Device, label));
        if (b.IsNull) return b;
        var cl = new CommandList(label, bytes.Length + 4096);
        cl.UpdateBuffer(b, 0, bytes);
        if (vk.Submit(cl) && vk.WaitSubmitted()) return b;
        vk.Destroy(b);
        return default;
    }

    /// <summary>The unit quad in the static arena's layout, facing +z, its texture UV over 0..1.</summary>
    private static float[] WorldFixtureQuad()
    {
        var v = new float[4 * WorldFixtureStride];
        for (int i = 0; i < 4; i++)
        {
            float x = i & 1, y = i >> 1;
            Span<float> o = v.AsSpan(i * WorldFixtureStride, WorldFixtureStride);
            o[0] = x; o[1] = y;
            o[5] = 1f;
            o[6] = x; o[7] = y;
            o[11] = BitConverter.UInt32BitsToSingle(MeshArena.PaintDefault);
        }
        return v;
    }

    /// <summary>The quad's two triangles, counter-clockwise seen from +z.</summary>
    private static readonly ushort[] WorldFixtureIdx = [0, 1, 2, 2, 1, 3];

    /// <summary>A 2 x 8 RGBA checker: opaque warm texels beside fully transparent cool ones, alternating each row,
    /// so a cut batch shows holes and a split wash an interior with gaps.</summary>
    private static byte[] WorldFixtureChecker()
    {
        var t = new byte[2 * 8 * 4];
        for (int y = 0; y < 8; y++)
            for (int x = 0; x < 2; x++)
            {
                bool solid = ((x + y) & 1) == 0;
                int o = (y * 2 + x) * 4;
                t[o] = solid ? (byte)200 : (byte)30;
                t[o + 1] = solid ? (byte)120 : (byte)60;
                t[o + 2] = solid ? (byte)60 : (byte)90;
                t[o + 3] = solid ? (byte)255 : (byte)0;
            }
        return t;
    }

    /// <summary>Every lane of a pixel into <see cref="SsboSlots.GoldenOut"/>: the G-buffer's three integer targets
    /// and the vis-ID carry no copy flag (it would cost them compression), so a dispatch reads them.</summary>
    private static readonly string WorldFixtureLaneCs = ShaderStages.Version + $$"""
        layout(local_size_x = 8, local_size_y = 8) in;
        layout(binding = 0) uniform usampler2D uG0;
        layout(binding = 1) uniform usampler2D uG1;
        layout(binding = 2) uniform usampler2D uG2;
        layout(binding = 3) uniform usampler2D uIds;
        layout(std430, binding = {{SsboSlots.GoldenOut}}) writeonly buffer CxGoldenOut { uint uOut[]; };
        void main()
        {
            ivec2 p = ivec2(gl_GlobalInvocationID.xy);
            uint o = uint(p.y * {{WorldFixtureSide}} + p.x) * {{WorldFixtureLanes}}u;
            uvec4 a = texelFetch(uG0, p, 0), b = texelFetch(uG1, p, 0);
            uvec2 c = texelFetch(uG2, p, 0).xy;
            uOut[o] = a.x; uOut[o + 1u] = a.y; uOut[o + 2u] = a.z; uOut[o + 3u] = a.w;
            uOut[o + 4u] = b.x; uOut[o + 5u] = b.y; uOut[o + 6u] = b.z; uOut[o + 7u] = b.w;
            uOut[o + 8u] = c.x; uOut[o + 9u] = c.y;
            uOut[o + 10u] = texelFetch(uIds, p, 0).x;
        }
        """;

    /// <summary>The decal layer's alpha and its surface pair's decal view depth into <see cref="SsboSlots.GoldenOut"/>:
    /// both are storage images with no copy or sampled use, so a dispatch loads them.</summary>
    private static readonly string WorldFixtureDecalCs = ShaderStages.Version + $$"""
        layout(local_size_x = 8, local_size_y = 8) in;
        layout(rgba16f, binding = 0) readonly uniform image2D uLayer;
        layout(rg32f, binding = 1) readonly uniform image2D uSurf;
        layout(std430, binding = {{SsboSlots.GoldenOut}}) writeonly buffer CxGoldenOut { float uOut[]; };
        void main()
        {
            ivec2 p = ivec2(gl_GlobalInvocationID.xy);
            uint o = uint(p.y * {{WorldFixtureSide}} + p.x) * 2u;
            uOut[o] = imageLoad(uLayer, p).a;
            uOut[o + 1u] = imageLoad(uSurf, p).g;
        }
        """;

    /// <summary>The batch tables, draw arrays and frame state the fixture overwrites, as they stood.</summary>
    private sealed class WorldFixtureSaved
    {
        private const int G = WorldFixtureGroups, D = WorldFixtureDrawN;
        private readonly int[] _start = new int[G], _len = new int[G], _vao = new int[G], _tex = new int[G], _feat = new int[G];
        private readonly int[] _texN = new int[G * MapSlots];
        private readonly uint[] _mode = new uint[G];
        private readonly bool[] _lit = new bool[G], _dis = new bool[G], _a2c = new bool[G], _pre = new bool[G], _noCull = new bool[G],
                                _decal = new bool[G];
        private readonly byte[] _cls = new byte[G], _src = new byte[G], _dst = new byte[G], _wash = new byte[G];
        private readonly IntPtr[] _gob = new IntPtr[G];
        private readonly int[] _count = new int[D], _base = new int[D], _slot = new int[D];
        private readonly nint[] _off = new nint[D];
        private readonly CullSrcRec[] _cullSrc = new CullSrcRec[D];
        private readonly MoverDraw[] _mv = new MoverDraw[WorldFixtureMovers.Length];
        private int _mvN;
        private bool _mvDangly, _frustumOk;
        private int _opaqueEnd, _blendEnd, _waterEnd, _a2cStart, _cutoutStart, _drawN, _recOwnCap;
        private bool _gbuf, _g3, _moverDebt, _sun, _sunGbuf, _noSoft;

        public void Take()
        {
            _gStart.AsSpan(0, G).CopyTo(_start); _gLen.AsSpan(0, G).CopyTo(_len); _gVao.AsSpan(0, G).CopyTo(_vao);
            _gTex.AsSpan(0, G).CopyTo(_tex); _gFeat.AsSpan(0, G).CopyTo(_feat); _gTexN.AsSpan(0, G * MapSlots).CopyTo(_texN);
            _gMode.AsSpan(0, G).CopyTo(_mode); _gLit.AsSpan(0, G).CopyTo(_lit); _gDis.AsSpan(0, G).CopyTo(_dis);
            _gA2c.AsSpan(0, G).CopyTo(_a2c); _gPrepassed.AsSpan(0, G).CopyTo(_pre); _gNoCull.AsSpan(0, G).CopyTo(_noCull);
            _gDecal.AsSpan(0, G).CopyTo(_decal); _gCls.AsSpan(0, G).CopyTo(_cls); _gSrc.AsSpan(0, G).CopyTo(_src);
            _gDst.AsSpan(0, G).CopyTo(_dst); _gWash.AsSpan(0, G).CopyTo(_wash); _gGob.AsSpan(0, G).CopyTo(_gob);
            _dCount.AsSpan(0, D).CopyTo(_count); _dBase.AsSpan(0, D).CopyTo(_base); _dSlot.AsSpan(0, D).CopyTo(_slot);
            _dOff.AsSpan(0, D).CopyTo(_off); _dSrc.AsSpan(0, D).CopyTo(_cullSrc); _mvDraw.AsSpan(0, _mv.Length).CopyTo(_mv);
            _mvN = AlloyRenderer._mvN; _mvDangly = AlloyRenderer._mvDangly; _frustumOk = _passFrustumOk;
            _opaqueEnd = _gOpaqueEnd; _blendEnd = _gBlendEnd; _waterEnd = _gWaterEnd; _a2cStart = _gA2cStart;
            _cutoutStart = _gCutoutStart; _drawN = AlloyRenderer._drawN; _recOwnCap = AlloyRenderer._recOwnCap;
            VkColourState s = _vkc;
            _gbuf = s.GbufWritten; _g3 = s.G3Written; _moverDebt = s.MoverDebt;
            _sun = _vkdef.SunActive; _sunGbuf = _vkdef.SunGbufActive; _noSoft = _vkdef.NoSoftGbufActive;
        }

        public void Restore()
        {
            _start.CopyTo(_gStart.AsSpan()); _len.CopyTo(_gLen.AsSpan()); _vao.CopyTo(_gVao.AsSpan()); _tex.CopyTo(_gTex.AsSpan());
            _feat.CopyTo(_gFeat.AsSpan()); _texN.CopyTo(_gTexN.AsSpan()); _mode.CopyTo(_gMode.AsSpan()); _lit.CopyTo(_gLit.AsSpan());
            _dis.CopyTo(_gDis.AsSpan()); _a2c.CopyTo(_gA2c.AsSpan()); _pre.CopyTo(_gPrepassed.AsSpan()); _noCull.CopyTo(_gNoCull.AsSpan());
            _decal.CopyTo(_gDecal.AsSpan()); _cls.CopyTo(_gCls.AsSpan()); _src.CopyTo(_gSrc.AsSpan()); _dst.CopyTo(_gDst.AsSpan());
            _wash.CopyTo(_gWash.AsSpan()); _gob.CopyTo(_gGob.AsSpan());
            _count.CopyTo(_dCount.AsSpan()); _base.CopyTo(_dBase.AsSpan()); _slot.CopyTo(_dSlot.AsSpan()); _off.CopyTo(_dOff.AsSpan());
            _cullSrc.CopyTo(_dSrc.AsSpan()); _mv.CopyTo(_mvDraw.AsSpan());
            AlloyRenderer._mvN = _mvN; AlloyRenderer._mvDangly = _mvDangly; _passFrustumOk = _frustumOk;
            _gOpaqueEnd = _opaqueEnd; _gBlendEnd = _blendEnd; _gWaterEnd = _waterEnd; _gA2cStart = _a2cStart;
            _gCutoutStart = _cutoutStart; AlloyRenderer._drawN = _drawN; AlloyRenderer._recOwnCap = _recOwnCap;
            VkColourState s = _vkc;
            s.GbufWritten = _gbuf; s.G3Written = _g3; s.MoverDebt = _moverDebt;
            _vkdef.SunActive = _sun; _vkdef.SunGbufActive = _sunGbuf; _vkdef.NoSoftGbufActive = _noSoft;
        }
    }
}
