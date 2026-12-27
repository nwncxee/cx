using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>A golden's fixture for the Vulkan layered caster loop: one chunk of two views over a two-layer depth array,
/// its batches staged in the bake's own tables and recorded by <see cref="VkRecordChunk"/> as a bake records them.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>The fixture's depth array side, in texels.</summary>
    internal const int LayeredFixtureSide = 16;

    /// <summary>The fixture's views: the second mirrors the first left to right, into layer 1.</summary>
    internal const int LayeredFixtureViews = 2;

    /// <summary>The fixture's batches, one draw each, in the order the bake stages them: a solid column, a masked
    /// column cut by a checker, a content column with no twin (drawn solid), a blended content column with no twin
    /// (sat out), then three that sit out over the drawn columns, nearer: an idle batch under a still-only set, a
    /// masked batch past the cut blocks, and a batch with no arena format.</summary>
    private static readonly (int Stage, CasterCut Cut, float X0, float Z, bool Idle, bool NoFmt)[] LayeredFixturePlan =
    [
        (StageSolid, CasterCut.Cutout, 0f, 0f, false, false),
        (StageMask, CasterCut.Cutout, 0.25f, -0.2f, false, false),
        (StageContent, CasterCut.Opaque, 0.5f, -0.4f, false, false),
        (StageContentBlend, CasterCut.Graded, 0.75f, -0.6f, false, false),
        (StageSolid, CasterCut.Cutout, 0f, -0.8f, true, false),
        (StageMask, CasterCut.Opaque, 0.25f, -0.8f, false, false),
        (StageSolid, CasterCut.Cutout, 0.5f, -0.8f, false, true),
    ];

    /// <summary>The batches <see cref="LayeredFixturePlan"/> draws, and the ones it sits out.</summary>
    internal const int LayeredFixtureDrawn = 3, LayeredFixtureSkipped = 4;

    /// <summary>Each column's window-space depth where it draws: clip z folded to Vulkan's 0..1.</summary>
    internal static float LayeredFixtureDepth(int column) => (LayeredFixturePlan[column].Z + 1f) * 0.5f;

    /// <summary>The fixture's content key.</summary>
    private const ulong LayeredFixtureContent = 0x636c_6179_6572_0000UL;   // not-an-offset: "clayer" -- a content key

    /// <summary>One recording of the fixture: each layer's depth, row-major, and the batches drawn and sat out.</summary>
    internal sealed class LayeredFixtureFrame
    {
        public readonly float[][] Layers = [new float[LayeredFixtureSide * LayeredFixtureSide], new float[LayeredFixtureSide * LayeredFixtureSide]];
        public long Drawn, Skipped;
    }

    /// <summary>The fixture recorded twice, the second over the pipelines the first built; null (with
    /// <paramref name="why"/>) when a step was refused. The bake's state, tables and knob are back when it returns.</summary>
    internal static LayeredFixtureFrame[]? VkLayeredFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int side = LayeredFixtureSide, views = LayeredFixtureViews;
        int n = LayeredFixturePlan.Length;
        CasterVkState was = _vk;
        var fx = new CasterVkState { Dev = vk };
        int groupsWas = _gGroups;
        long callsWas = _mdiCalls, skippedWas = _mdiSkipped;
        int ditherWas = Shadows.MaskDither.V;
        int[] vao = _gVao[..n], start = _gStart[..n], len = _gLen[..n], dyn = _gDynN[..n], content = _gContent[..n];
        byte[] stage = _gStage[..n];
        CasterCut[] cut = _gCut[..n];
        int range = 0;
        uint tex = 0;
        BufferId records = default, texH = default, viewTbl = default, cmds = default, counts = default, rb = default;
        ImageId depth = default;
        _vk = fx;
        try
        {
            Shadows.MaskDither.V = 1;   // the shipped default: a hard cut-out's own alpha must not thin it
            if (!AlloyRenderer.VkFixtureEnsure(vk, side, side, log) || !MeshArena.ResetForCheck()) { why = "the colour pass or the arena refused"; return null; }
            range = MeshArena.AcquireRaw(LayeredFixtureContent, MeshArena.Fmt.Static, 4, LayeredFixtureQuad(), LayeredFixtureIdx, 6,
                                         null, 0, null, 0, Vector3.Zero, new Vector3(1f, 1f, 0f));
            if (range <= 0) { why = "the arena refused the quad"; return null; }
            MeshArena.VkPumpForCheck(vk);
            MeshArena.FakeResidentForCheck(MeshArena.Fmt.Static);
            if (!MeshArena.Draw(range, 0, out int baseVertex, out nint off, out int count, out _)) { why = "the quad did not publish"; return null; }

            fx.Plain = VkCastGet(vk, ProgEffect.CasterDepth);
            fx.Mask = VkCastGet(vk, ProgEffect.CasterMasked);
            int st = (int)MeshArena.Fmt.Static;
            fx.Layouts[st] = vk.CreateVertexLayout(MeshArena.VkLayout(MeshArena.Fmt.Static));
            if (fx.Plain == null || fx.Mask == null || fx.Layouts[st].IsNull || !VkEnsureCuts(vk, fx)
                || VkRustCast(vk, fx.Plain) == 0 || VkRustCast(vk, fx.Mask) == 0)
            {
                why = "a depth program or the cut blocks were refused";
                return null;
            }

            tex = VkTextures.NewName();
            ImageId img = VkTextures.Create(vk, tex, Format.Rgba8, 2, 8, 1, false,
                                            new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.None, Wrap.Clamp), "golden layered checker");
            if (img.IsNull || !vk.Upload(img, 0, 0, LayeredFixtureChecker())) { why = "the checker texture was refused"; return null; }

            // the table holds bindless indices, as the colour pass's upload turns names into them
            uint seat = VkTextures.Index((int)tex);
            if (seat == 0) { why = "the checker texture has no bindless index"; return null; }
            var recs = new DrawRecordBlock[n];
            var handles = new TexHandles[n];
            var cmd = new uint[n * views * 5];
            var cnt = new uint[n];
            for (int g = 0; g < n; g++)
            {
                (int stg, CasterCut c, float x0, float z, bool idle, bool noFmt) = LayeredFixturePlan[g];
                Matrix4x4 model = Matrix4x4.CreateScale(0.25f, 1f, 1f) * Matrix4x4.CreateTranslation(x0, 0f, z);
                recs[g] = new DrawRecordBlock
                {
                    Model = model, Prev = model, Cos = 1f, Sin = 0f, Alpha = 1f,
                    FeatY = -1f, FeatZ = -1f, FeatW = DrawRecordBlock.EncodeFeatW(false, false),
                };
                if (stg == StageMask) handles[g][0] = seat;
                for (int v = 0; v < views; v++)
                {
                    int at = (g * views + v) * 5;
                    cmd[at] = (uint)count;
                    cmd[at + 1] = 1;
                    cmd[at + 2] = (uint)(off / sizeof(ushort));
                    cmd[at + 3] = (uint)baseVertex;
                    cmd[at + 4] = ((uint)v << CasterGather.ViewShift) | (uint)g;
                }
                cnt[g] = views;
                _gVao[g] = noFmt ? 0 : AlloyRenderer.DbVaoBase + st;
                _gStart[g] = g; _gLen[g] = 1; _gDynN[g] = idle ? 1 : 0;
                _gStage[g] = (byte)stg; _gCut[g] = c; _gContent[g] = 0;
            }
            _gGroups = n;
            var tbl = new LayeredFixtureView[views];
            // view 0 maps the unit square onto the clip square; view 1 the same mirrored in x
            tbl[0] = new LayeredFixtureView { Vp = Matrix4x4.CreateScale(2f, 2f, 1f) * Matrix4x4.CreateTranslation(-1f, -1f, 0f), C = new Vector4(0f, 0f, 0f, 0f) };
            tbl[1] = new LayeredFixtureView { Vp = Matrix4x4.CreateScale(-2f, 2f, 1f) * Matrix4x4.CreateTranslation(1f, -1f, 0f), C = new Vector4(0f, 0f, 0f, 1f) };
            records = LayeredFixtureBuffer(vk, MemoryMarshal.AsBytes(recs.AsSpan()), BufferUse.Storage, "golden layered records");
            texH = LayeredFixtureBuffer(vk, MemoryMarshal.AsBytes(handles.AsSpan()), BufferUse.Storage, "golden layered handles");
            viewTbl = LayeredFixtureBuffer(vk, MemoryMarshal.AsBytes(tbl.AsSpan()), BufferUse.Storage, "golden layered views");
            cmds = LayeredFixtureBuffer(vk, MemoryMarshal.AsBytes(cmd.AsSpan()), BufferUse.Storage | BufferUse.Indirect, "golden layered commands");
            counts = LayeredFixtureBuffer(vk, MemoryMarshal.AsBytes(cnt.AsSpan()), BufferUse.Storage | BufferUse.Indirect, "golden layered counts");
            long px = (long)side * side;
            rb = vk.CreateBuffer(new BufferDesc(px * views * sizeof(float), BufferUse.CopyDst, MemoryKind.Readback, "golden layered readback"));
            depth = vk.CreateImage(new ImageDesc(ImageKind.Tex2DArray, Format.D32F, side, side, 1, 1, views, 1,
                                                 ImageUse.DepthTarget | ImageUse.Sampled | ImageUse.CopySrc | ImageUse.CopyDst, "golden layered depth"));
            if (records.IsNull || texH.IsNull || viewTbl.IsNull || cmds.IsNull || counts.IsNull || rb.IsNull || depth.IsNull)
            {
                why = "a list, table or target was refused";
                return null;
            }
            AlloyRenderer.VkRustCasterBindsForCheck(out fx.FrameBinds, records, texH);

            var frames = new LayeredFixtureFrame[2];
            for (int pass = 0; pass < frames.Length; pass++)
            {
                var f = new LayeredFixtureFrame();
                var cl = new CommandList("golden layered frame", 1 << 16, log);
                // both layers through the bake's own clear, queued out of order and once twice
                Span<int> stale = [1, 0, 1];
                if (!VkClearLayers(cl, depth, stale) || !VkCutBlocks(cl))
                {
                    why = "Rust refused the layer clears or the cut blocks";
                    return null;
                }
                long drawn = _mdiCalls, skipped = _mdiSkipped;
                if (!VkRecordChunk(vk, cl, depth, side, views, 1 << CasterGather.SetStatic, false, cmds, counts, viewTbl))
                {
                    why = "Rust refused the chunk";
                    return null;
                }
                f.Drawn = _mdiCalls - drawn;
                f.Skipped = _mdiSkipped - skipped;
                for (int l = 0; l < views; l++)
                    cl.CopyImageToBuffer(new CopyToBufferCmd(depth, new ImageRegion(0, 0, 0, l), side, side, rb, l * px * sizeof(float)));
                var bytes = new byte[px * views * sizeof(float)];
                if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes)) { why = "the recording or its readback was refused"; return null; }
                for (int l = 0; l < views; l++)
                    MemoryMarshal.Cast<byte, float>(bytes.AsSpan((int)(l * px * sizeof(float)), (int)px * sizeof(float))).CopyTo(f.Layers[l]);
                frames[pass] = f;
            }
            return frames;
        }
        finally
        {
            vk.WaitSubmitted();
            vk.Destroy(records); vk.Destroy(texH); vk.Destroy(viewTbl); vk.Destroy(cmds); vk.Destroy(counts); vk.Destroy(rb);
            vk.Destroy(depth); vk.Destroy(fx.Cuts);
            VkCastFree(vk, ref fx.Plain);
            VkCastFree(vk, ref fx.Mask);
            if (tex != 0) VkTextures.Forget(tex);
            if (range > 0) MeshArena.Release(range);
            MeshArena.FrameEdgeForCheck();
            MeshArena.VkForgetForCheck();
            MeshArena.ResetForCheck();
            vao.CopyTo(_gVao.AsSpan()); start.CopyTo(_gStart.AsSpan()); len.CopyTo(_gLen.AsSpan()); dyn.CopyTo(_gDynN.AsSpan());
            content.CopyTo(_gContent.AsSpan()); stage.CopyTo(_gStage.AsSpan()); cut.CopyTo(_gCut.AsSpan());
            _gGroups = groupsWas;
            _mdiCalls = callsWas; _mdiSkipped = skippedWas;
            Shadows.MaskDither.V = ditherWas;
            _vk = was;
        }
    }

    /// <summary>One <c>CxView</c> of the fixture's view table (std430, 128 bytes): <c>c.w</c> is the layer it draws to.</summary>
    [StructLayout(LayoutKind.Sequential)]
    private struct LayeredFixtureView
    {
        public Matrix4x4 Vp;
        public Vector4 A, B, C, D;
    }

    /// <summary>A device buffer holding <paramref name="bytes"/>.</summary>
    private static BufferId LayeredFixtureBuffer(VkBackend vk, ReadOnlySpan<byte> bytes, BufferUse use, string label)
    {
        BufferId b = vk.CreateBuffer(new BufferDesc(bytes.Length, use | BufferUse.CopyDst, MemoryKind.Device, label));
        if (b.IsNull) return b;
        var cl = new CommandList(label, bytes.Length + 4096);
        cl.UpdateBuffer(b, 0, bytes);
        if (vk.Submit(cl) && vk.WaitSubmitted()) return b;
        vk.Destroy(b);
        return default;
    }

    /// <summary>Floats in a static arena vertex: position, normal, texture UV, chart UV, tangent and paint words.</summary>
    private const int LayeredFixtureStride = 12;

    /// <summary>The unit quad in the static arena's layout, its texture UV over 0..1.</summary>
    private static float[] LayeredFixtureQuad()
    {
        var v = new float[4 * LayeredFixtureStride];
        for (int i = 0; i < 4; i++)
        {
            float x = i & 1, y = i >> 1;
            Span<float> o = v.AsSpan(i * LayeredFixtureStride, LayeredFixtureStride);
            o[0] = x; o[1] = y;
            o[5] = 1f;
            o[6] = x; o[7] = y;
            o[11] = BitConverter.UInt32BitsToSingle(MeshArena.PaintDefault);
        }
        return v;
    }

    /// <summary>The quad's two triangles.</summary>
    private static readonly ushort[] LayeredFixtureIdx = [0, 1, 2, 2, 1, 3];

    /// <summary>A 2 x 8 RGBA checker of kept and fully transparent texels, alternating each row, so the masked column
    /// shows holes. A kept texel's alpha is 64, just past the 0.2 cut: what a leaf's mips hold once their coverage is
    /// rescaled to it, and what a dither on that alpha would throw three quarters of away.</summary>
    private static byte[] LayeredFixtureChecker()
    {
        var t = new byte[2 * 8 * 4];
        for (int y = 0; y < 8; y++)
            for (int x = 0; x < 2; x++)
            {
                int o = (y * 2 + x) * 4;
                t[o] = t[o + 1] = t[o + 2] = 128;
                t[o + 3] = ((x + y) & 1) == 0 ? (byte)64 : (byte)0;
            }
        return t;
    }
}
