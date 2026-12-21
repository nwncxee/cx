using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The halo golden's fixture: three untextured flare elements in two runs, drawn by the halo program the way
/// the halo pass draws its staged elements -- each run an instanced plain batch whose first element rides the base
/// instance -- through the world pass's halos kind, over a scene depth cleared to ten units out and copied for the draw
/// to sample. One element sits in front of the scene, one behind it, and the second run's one in front again; every
/// light's fade is full. The scene colour and the reactive mask are read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture frame's side, in pixels.</summary>
    internal const int HaloFixtureSide = 32;

    /// <summary>How far out the scene depth sits, in view units.</summary>
    private const float HaloFixtureScene = 10f;

    /// <summary>The camera: a right angle across, one to a hundred units out.</summary>
    private static Matrix4x4 HaloFixtureProj => Matrix4x4.CreatePerspectiveFieldOfView(MathF.PI / 2f, 1f, 1f, 100f);

    /// <summary>The elements: two lights in front of the scene and one behind it, each its own fade slot.</summary>
    internal static readonly HaloRec[] HaloFixtureRecs =
    [
        new() { Pos = new(-2.5f, 0f, -5f), Softness = 0.5f, Tint = new(1f, 0.5f, 0.25f), FlareRadius = 20f, Size = 10f, FlarePosition = 1f, Probe = new(1f, 0f) },
        new() { Pos = new(2.5f, -2.5f, -12f), Softness = 0.5f, Tint = new(1f, 1f, 1f), FlareRadius = 20f, Size = 10f, FlarePosition = 1f, Probe = new(1f, 1f) },
        new() { Pos = new(1.5f, 3f, -5f), Softness = 0.5f, Tint = new(0.25f, 0.5f, 1f), FlareRadius = 20f, Size = 10f, FlarePosition = 1f, Probe = new(1f, 2f) },
    ];

    /// <summary>What one recording wrote: the HDR target's halves (one word a pixel) and the mask.</summary>
    internal sealed class HaloFixtureFrame
    {
        public readonly ulong[] Hdr = new ulong[HaloFixtureSide * HaloFixtureSide];
        public readonly byte[] React = new byte[HaloFixtureSide * HaloFixtureSide];
    }

    /// <summary>The fixture recorded through the world pass's halos kind with the pass's own program and pipeline.
    /// Null (with <paramref name="why"/>) when a step was refused.</summary>
    internal static HaloFixtureFrame? VkHaloFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int n = HaloFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        var s = new VkHaloState { Dev = vk };
        ImageId react = default;
        BufferId rb = default;
        try
        {
            if (!VkFixtureEnsure(vk, n, n, log)) { why = "the colour pass refused"; return null; }
            if (!VkHaloEnsure(vk, s, log)) { why = "the halo program was refused"; return null; }
            ReadOnlySpan<byte> recs = MemoryMarshal.AsBytes(HaloFixtureRecs.AsSpan());
            if (!HeldBuffer.Doubled(vk, ref s.Recs, ref s.RecCap, Math.Max(recs.Length, 64), BufferUse.Storage, MemoryKind.Upload, "golden halos"))
            { why = "the record buffer was refused"; return null; }
            s.Fade = vk.CreateBuffer(new BufferDesc(64, BufferUse.Storage, MemoryKind.Upload, "golden halo fades"));
            react = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R8, n, n, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.CopySrc,
                                                 "golden halo reactive"));
            rb = vk.CreateBuffer(new BufferDesc((long)n * n * 9, BufferUse.CopyDst, MemoryKind.Readback, "golden halo readback"));
            if (s.Fade.IsNull || react.IsNull || rb.IsNull) { why = "a fixture resource was refused"; return null; }
            var f = new HaloFixtureFrame();
            var cl = new CommandList("golden halo frame", 1 << 18, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            HaloFixtureClear(cl, s, react, recs);
            if (!HaloFixtureRecord(cl, s, react)) { why = "the recording was refused"; return null; }
            if (!HaloFixtureRead(vk, cl, react, rb, f)) { why = "the readback was refused"; return null; }
            return f;
        }
        finally
        {
            vk.WaitSubmitted();
            _vkWorld.Collecting = false;
            vk.Destroy(react); vk.Destroy(rb);
            vk.Destroy(s.Recs); vk.Destroy(s.Fade); vk.Destroy(s.Occ); vk.Destroy(s.Samp);
            if (s.Prog != null) VkProgFree(vk, s.Prog);
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>The scene colour and the mask cleared to nothing, the scene depth to <see cref="HaloFixtureScene"/> out
    /// and copied for the draw; the records and full fades uploaded.</summary>
    private static void HaloFixtureClear(CommandList cl, VkHaloState h, ImageId react, ReadOnlySpan<byte> recs)
    {
        VkColourState s = _vkc;
        Matrix4x4 proj = HaloFixtureProj;
        float d = (-HaloFixtureScene * proj.M33 + proj.M43) / HaloFixtureScene;
        ReadOnlySpan<ColorAttachment> scene = [new(s.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, default),
                                               new(react, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(scene, new DepthAttachment(s.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, d)));
        cl.EndRenderPass();
        cl.UpdateBuffer(h.Recs, 0, recs);
        ReadOnlySpan<float> fades = [1f, 1f, 1f, 1f];
        cl.UpdateBuffer(h.Fade, 0, MemoryMarshal.AsBytes(fades));
        s.Snapshot.Wrote();
        VkCopyDepth(cl, s);
        ReadOnlySpan<ImageId> read = [s.DepthRead];
        cl.ReadImages(read);
    }

    /// <summary>The elements recorded as the halo pass records its staged ones: two runs, both untextured.</summary>
    private static bool HaloFixtureRecord(CommandList cl, VkHaloState s, ImageId react)
    {
        const int n = HaloFixtureSide;
        VkColourState c = _vkc;
        int arena0 = c.ArenaUsed;
        Matrix4x4 proj = HaloFixtureProj;
        VkWorldBegin(WorldKindHalos);
        int textured = -1, untextured = -1;
        if (VkHaloAdd(s, c, 0, 2, default, Matrix4x4.Identity, in proj, ref textured, ref untextured) <= 0) return false;
        if (VkHaloAdd(s, c, 2, 1, default, Matrix4x4.Identity, in proj, ref textured, ref untextured) <= 0) return false;
        return VkHaloFlush(cl, c, arena0, new ColorAttachment(react, 0, 0, LoadOp.Load, StoreOp.Store, default), n, n);
    }

    /// <summary>The scene colour and the mask copied out and read back into <paramref name="f"/>; the frame submitted.</summary>
    private static bool HaloFixtureRead(VkBackend vk, CommandList cl, ImageId react, BufferId rb, HaloFixtureFrame f)
    {
        const int n = HaloFixtureSide;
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
}
