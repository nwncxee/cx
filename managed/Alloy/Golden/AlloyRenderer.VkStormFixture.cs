using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The storm golden's fixture: one frame of a thunderstorm over bare sky, drawn the way the live passes draw it
/// -- the clouds and backlit flash after the sky, then the aerial flash scatter and a forked bolt after the halos, each
/// through its world pass kind --
/// over a scene depth cleared to the far plane and copied for the effects to sample. The camera looks up the Y axis into
/// the sky; the bolt is one vertical trunk of four segments straight ahead. The scene colour and the reactive mask are
/// read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture frame's side, in pixels.</summary>
    internal const int StormFixtureSide = 32;

    /// <summary>The trunk: four segments from sixteen units up down to two, ten units ahead, a unit wide.</summary>
    private static readonly StormSegRec[] StormFixtureSegs =
    [
        new() { PosWidthA = new(0f, 10f, 16f, 1f), PosWidthB = new(0f, 10f, 12.5f, 1f), Meta = new(1f, 0f, 0f, 0.37f) },
        new() { PosWidthA = new(0f, 10f, 12.5f, 1f), PosWidthB = new(0f, 10f, 9f, 1f), Meta = new(1f, 0f, 0.25f, 0.37f) },
        new() { PosWidthA = new(0f, 10f, 9f, 1f), PosWidthB = new(0f, 10f, 5.5f, 1f), Meta = new(1f, 0f, 0.5f, 0.37f) },
        new() { PosWidthA = new(0f, 10f, 5.5f, 1f), PosWidthB = new(0f, 10f, 2f, 1f), Meta = new(1f, 0f, 0.75f, 0.37f) },
    ];

    /// <summary>What one recording wrote: the HDR target's halves (one word a pixel) and the mask.</summary>
    internal sealed class StormFixtureFrame
    {
        public readonly ulong[] Hdr = new ulong[StormFixtureSide * StormFixtureSide];
        public readonly byte[] React = new byte[StormFixtureSide * StormFixtureSide];
    }

    /// <summary>The fixture recorded with the storm passes' own programs and world pass pipelines. Null (with
    /// <paramref name="why"/>) when a step was refused.</summary>
    internal static StormFixtureFrame? VkStormFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int n = StormFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        var s = new VkStormState { Dev = vk };
        ImageId react = default;
        BufferId rb = default;
        try
        {
            if (!VkFixtureEnsure(vk, n, n, log)) { why = "the colour pass refused"; return null; }
            if (!VkStormEnsureSky(vk, s, log) || !VkStormEnsureBolt(vk, s, log)) { why = "a storm program was refused"; return null; }
            react = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R8, n, n, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.CopySrc,
                                                 "golden storm reactive"));
            rb = vk.CreateBuffer(new BufferDesc((long)n * n * 9, BufferUse.CopyDst, MemoryKind.Readback, "golden storm readback"));
            if (react.IsNull || rb.IsNull) { why = "a fixture resource was refused"; return null; }
            var cl = new CommandList("golden storm frame", 1 << 16, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            if (!StormFixtureRecord(cl, s, react)) { why = "the recording was refused"; return null; }
            var f = new StormFixtureFrame();
            if (!StormFixtureRead(vk, cl, react, rb, f)) { why = "the readback was refused"; return null; }
            return f;
        }
        finally
        {
            vk.WaitSubmitted();
            _vkWorld.Collecting = false;
            vk.Destroy(react); vk.Destroy(rb);
            VkStormFixtureFree(vk, s);
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>The scene colour, the mask and the depth cleared, the depth copied for the effects, the trunk uploaded,
    /// then the two storm passes.</summary>
    private static bool StormFixtureRecord(CommandList cl, VkStormState s, ImageId react)
    {
        const int n = StormFixtureSide;
        VkColourState c = _vkc;
        ReadOnlySpan<ColorAttachment> scene = [new(c.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, default),
                                               new(react, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(scene, new DepthAttachment(c.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear)));
        cl.EndRenderPass();
        cl.UpdateBuffer(s.SegBuf, 0, MemoryMarshal.AsBytes(StormFixtureSegs.AsSpan()));
        c.Snapshot.Wrote();
        VkCopyDepth(cl, c);
        ReadOnlySpan<ImageId> read = [c.DepthRead];
        cl.ReadImages(read);
        Matrix4x4 view = StormFixtureView;
        Matrix4x4 proj = Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, 0.5f, 200f);
        if (!Matrix4x4.Invert(view * proj, out Matrix4x4 invVp)) return false;
        StormLook look = StormFixtureLook;
        var mask = new ColorAttachment(react, 0, 0, LoadOp.Load, StoreOp.Store, default);
        return VkStormSkyRecord(cl, s, c, c.Hdr, c.Depth, invVp, proj, n, n, in look)
               && VkStormEffectsRecord(cl, s, c, c.Hdr, in mask, c.Depth, true, invVp, StormFixtureSegs.Length, view, proj, n, n,
                                       in look);
    }

    /// <summary>The scene colour and the mask copied out and read back into <paramref name="f"/>; the frame submitted.</summary>
    private static bool StormFixtureRead(VkBackend vk, CommandList cl, ImageId react, BufferId rb, StormFixtureFrame f)
    {
        const int n = StormFixtureSide;
        VkColourState s = _vkc;
        long px = (long)n * n;
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Hdr, new ImageRegion(0, 0, 0, 0), n, n, rb, 0));
        cl.CopyImageToBuffer(new CopyToBufferCmd(react, new ImageRegion(0, 0, 0, 0), n, n, rb, px * 8));
        var bytes = new byte[px * 9];
        if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes)) return false;
        MemoryMarshal.Cast<byte, ulong>(bytes.AsSpan(0, (int)px * 8)).CopyTo(f.Hdr);
        bytes.AsSpan((int)px * 8, (int)px).CopyTo(f.React);
        return true;
    }

    /// <summary>The fixture's own storm programs (their world pass pipelines go with them) and its bolt buffer.</summary>
    private static void VkStormFixtureFree(VkBackend vk, VkStormState s)
    {
        VkProgFree(vk, s.SkyProg); VkProgFree(vk, s.BoltProg);
        vk.Destroy(s.SegBuf);
    }
}
