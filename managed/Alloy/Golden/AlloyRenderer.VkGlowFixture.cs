using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The highlight glow golden's fixture: three quads recorded the way the glow pass records its staged ones --
/// one instanced batch of the world pass's highlight glow kind -- added over a grey screen at a display rect offset
/// inside it, under a scene depth cleared to ten units out and an occluder mask cleared to half cover. One quad sits in
/// front of the scene, one behind it, and one in front again; the texture is one flat colour. The screen is read
/// back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture screen's side, in pixels.</summary>
    internal const int GlowFixtureSide = 32;

    /// <summary>The display rect inside the screen: its origin, then its size.</summary>
    internal static readonly int[] GlowFixtureDisplay = [4, 2, 24, 28];

    /// <summary>The screen's colour before the glow adds to it.</summary>
    internal static readonly Vector4 GlowFixtureGrey = new(0.25f, 0.25f, 0.25f, 1f);

    /// <summary>How far out the scene depth sits, in view units.</summary>
    private const float GlowFixtureScene = 10f;

    private static Matrix4x4 GlowFixtureProj => Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, 1f, 100f);

    /// <summary>The quads: a warm one in front of the scene, a white one behind it, a cool one in front.</summary>
    internal static readonly GlowRec[] GlowFixtureRecs =
    [
        new() { Centre = new(-2.5f, 0f, -5f, 1f), AxisU = new(1f, 0f, 0f, 0f), AxisV = new(0f, 1f, 0f, 0f), Colour = new(1f, 0.5f, 0.25f, 0f) },
        new() { Centre = new(2.5f, -2.5f, -12f, 1f), AxisU = new(2f, 0f, 0f, 0f), AxisV = new(0f, 2f, 0f, 0f), Colour = new(1f, 1f, 1f, 0f) },
        new() { Centre = new(1.5f, 3f, -5f, 1f), AxisU = new(1f, 0f, 0f, 0f), AxisV = new(0f, 1f, 0f, 0f), Colour = new(0.25f, 0.5f, 1f, 0f) },
    ];

    /// <summary>The fixture recorded through the world pass's highlight glow kind with the pass's own program and
    /// pipeline; the screen's pixels, one word each. Null (with <paramref name="why"/>) when a step was refused.</summary>
    internal static uint[]? VkGlowFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int n = GlowFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        var s = new VkGlowState { Dev = vk };
        ImageId screen = default, tex = default;
        BufferId rb = default;
        try
        {
            if (!VkFixtureEnsure(vk, n, n, log)) { why = "the colour pass refused"; return null; }
            if (!VkGlowEnsure(vk, s, Format.Rgba8, log)) { why = "the glow program was refused"; return null; }
            ReadOnlySpan<byte> recs = MemoryMarshal.AsBytes(GlowFixtureRecs.AsSpan());
            if (!HeldBuffer.Doubled(vk, ref s.Recs, ref s.RecCap, recs.Length, BufferUse.Storage, MemoryKind.Upload, "golden glow"))
            { why = "the record buffer was refused"; return null; }
            const ImageUse use = ImageUse.ColorTarget | ImageUse.Sampled | ImageUse.CopySrc;
            screen = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, n, n, 1, 1, 1, 1, use, "golden glow screen"));
            tex = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, 4, 4, 1, 1, 1, 1, use, "golden glow texture"));
            s.Mask = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba8, n, n, 1, 1, 1, 1, use, "golden glow mask"));
            rb = vk.CreateBuffer(new BufferDesc((long)n * n * 4, BufferUse.CopyDst, MemoryKind.Readback, "golden glow readback"));
            if (screen.IsNull || tex.IsNull || s.Mask.IsNull || rb.IsNull) { why = "a fixture resource was refused"; return null; }
            s.MaskW = s.MaskH = n;
            s.MaskDrawn = true;
            var cl = new CommandList("golden glow frame", 1 << 18, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            GlowFixtureClear(cl, s, screen, tex, recs);
            int* display = stackalloc int[4] { GlowFixtureDisplay[0], GlowFixtureDisplay[1], GlowFixtureDisplay[2], GlowFixtureDisplay[3] };
            Matrix4x4 proj = GlowFixtureProj;
            VkColourState c = _vkc;
            if (VkGlowRecord(vk, cl, s, c, screen, tex, c.Linear, true, GlowFixtureRecs.Length, Matrix4x4.Identity, in proj, display) <= 0)
            { why = "the recording was refused"; return null; }
            cl.CopyImageToBuffer(new CopyToBufferCmd(screen, new ImageRegion(0, 0, 0, 0), n, n, rb, 0));
            var bytes = new byte[n * n * 4];
            if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes)) { why = "the readback was refused"; return null; }
            return MemoryMarshal.Cast<byte, uint>(bytes).ToArray();
        }
        finally
        {
            vk.WaitSubmitted();
            _vkWorld.Collecting = false;
            vk.Destroy(screen); vk.Destroy(tex); vk.Destroy(rb); vk.Destroy(s.Mask); vk.Destroy(s.Recs);
            if (s.Prog != null) VkProgFree(vk, s.Prog);
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>The screen cleared grey, the texture to one warm white, the mask to half cover, the scene depth to
    /// <see cref="GlowFixtureScene"/> out; the records uploaded and the depth and mask made readable.</summary>
    private static void GlowFixtureClear(CommandList cl, VkGlowState g, ImageId screen, ImageId tex, ReadOnlySpan<byte> recs)
    {
        VkColourState s = _vkc;
        Matrix4x4 proj = GlowFixtureProj;
        float d = (-GlowFixtureScene * proj.M33 + proj.M43) / GlowFixtureScene;
        ReadOnlySpan<ColorAttachment> grey = [new(screen, 0, 0, LoadOp.Clear, StoreOp.Store, GlowFixtureGrey)];
        cl.BeginRenderPass(new RenderPassDesc(grey, new DepthAttachment(s.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, d)));
        cl.EndRenderPass();
        ReadOnlySpan<ColorAttachment> flat = [new(tex, 0, 0, LoadOp.Clear, StoreOp.Store, new Vector4(1f, 0.75f, 0.5f, 1f))];
        cl.BeginRenderPass(new RenderPassDesc(flat));
        cl.EndRenderPass();
        ReadOnlySpan<ColorAttachment> half = [new(g.Mask, 0, 0, LoadOp.Clear, StoreOp.Store, new Vector4(0f, 0f, 0f, 0.5f))];
        cl.BeginRenderPass(new RenderPassDesc(half));
        cl.EndRenderPass();
        cl.UpdateBuffer(g.Recs, 0, recs);
        s.Snapshot.Wrote();
        ReadOnlySpan<ImageId> read = [s.Depth, g.Mask, tex];
        cl.ReadImages(read);
    }
}
