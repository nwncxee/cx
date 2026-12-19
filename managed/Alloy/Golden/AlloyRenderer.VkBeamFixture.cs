using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The light-shaft golden's fixture: one arena quad placed as four volumes and drawn by the beam program the
/// way the beam pass draws them -- each a direct indexed batch of its own loose block, read from the pass's own draw
/// table -- through the world pass's beams kind, over a scene depth cleared to a quarter. Two lit faces overlap, a
/// back face is pushed down to the clip plane behind the scene depth, and a lit face sits behind it by its minimum
/// offset; the scene colour, the depth and the reactive mask are read back.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fixture frame's side, in pixels.</summary>
    internal const int BeamFixtureSide = 32;

    /// <summary>What the scene depth is cleared to (the world's depth is reversed: larger is nearer).</summary>
    internal const float BeamFixtureDepth = 0.25f;

    /// <summary>The plane the volumes' back faces are pushed down to.</summary>
    private const float BeamFixtureZClip = 0.1f;

    /// <summary>The volumes' colour: the pass's white light at its alpha, here tinted so every channel tells.</summary>
    internal static readonly Vector4 BeamFixtureColor = new(0.5f, 0.25f, 1f, 0.5f);

    /// <summary>One volume: x0..x1 in clip space over a band y -0.5..0.5, at depth z, facing the light or away.</summary>
    internal readonly record struct BeamFixtureVolume(float X0, float X1, float Z, bool Back);

    /// <summary>Two lit faces overlapping on x -0.5..0, a back face at 0.9 pushed down to the clip plane, and a lit face
    /// at 0.3 offset to 0.2: both of the last behind the scene depth.</summary>
    internal static readonly BeamFixtureVolume[] BeamFixtureVolumes =
    [
        new(-1f, 0f, 0.6f, false),
        new(-0.5f, 0.5f, 0.6f, false),
        new(0.5f, 0.75f, 0.9f, true),
        new(0.75f, 1f, 0.3f, false),
    ];

    /// <summary>What one recording wrote: the HDR target's halves (one word a pixel), the scene depth, the mask.</summary>
    internal sealed class BeamFixtureFrame
    {
        public readonly ulong[] Hdr = new ulong[BeamFixtureSide * BeamFixtureSide];
        public readonly float[] Depth = new float[BeamFixtureSide * BeamFixtureSide];
        public readonly byte[] React = new byte[BeamFixtureSide * BeamFixtureSide];
    }

    private const ulong BeamFixtureContent = 0x6265_616d_6600_0000UL;   // not-an-offset: "beamf" -- a content key

    /// <summary>The fixture recorded through the world pass's beams kind, with the pass's own program and pipelines.
    /// Null (with <paramref name="why"/>) when a step was refused.</summary>
    internal static BeamFixtureFrame? VkBeamFixture(VkBackend vk, ExtenderLog log, out string why)
    {
        why = "";
        const int n = BeamFixtureSide;
        if (_capturing) { why = "a capture is running"; return null; }
        var s = new VkBeamState { Dev = vk };
        int range = 0;
        ImageId react = default;
        BufferId rb = default;
        try
        {
            if (!VkFixtureEnsure(vk, n, n, log) || !MeshArena.ResetForCheck()) { why = "the colour pass or the arena refused"; return null; }
            range = MeshArena.AcquireRaw(BeamFixtureContent, MeshArena.Fmt.Static, 4, WorldFixtureQuad(), WorldFixtureIdx, 6,
                                         null, 0, null, 0, Vector3.Zero, new Vector3(1f, 1f, 0f));
            if (range <= 0) { why = "the arena refused the quad"; return null; }
            MeshArena.VkPumpForCheck(vk);
            MeshArena.FakeResidentForCheck(MeshArena.Fmt.Static);
            if (!VkBeamEnsure(vk, s, log)) { why = "the beam program was refused"; return null; }
            react = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R8, n, n, 1, 1, 1, 1, ImageUse.ColorTarget | ImageUse.CopySrc,
                                                 "golden beam reactive"));
            rb = vk.CreateBuffer(new BufferDesc((long)n * n * 13, BufferUse.CopyDst, MemoryKind.Readback, "golden beam readback"));
            if (react.IsNull || rb.IsNull) { why = "a fixture resource was refused"; return null; }
            var f = new BeamFixtureFrame();
            var cl = new CommandList("golden beam frame", 1 << 18, log);
            if (!VkFixtureFrame(vk, cl)) { why = "the frame's uploads were refused"; return null; }
            BeamFixtureClear(cl, react);
            if (!BeamFixtureRecord(cl, s, range, react)) { why = "the recording was refused"; return null; }
            if (!BeamFixtureRead(vk, cl, react, rb, f)) { why = "the readback was refused"; return null; }
            return f;
        }
        finally
        {
            vk.WaitSubmitted();
            _vkWorld.Collecting = false;
            vk.Destroy(react); vk.Destroy(rb);
            if (s.Prog != null) VkProgFree(vk, s.Prog);
            if (range > 0) MeshArena.Release(range);
            MeshArena.FrameEdgeForCheck();
            MeshArena.VkForgetForCheck();
            MeshArena.ResetForCheck();
            _vkc.DirtyAll = true;
        }
    }

    /// <summary>The scene colour and the mask cleared to nothing, the scene depth to <see cref="BeamFixtureDepth"/>.</summary>
    private static void BeamFixtureClear(CommandList cl, ImageId react)
    {
        VkColourState s = _vkc;
        ReadOnlySpan<ColorAttachment> scene = [new(s.Hdr, 0, 0, LoadOp.Clear, StoreOp.Store, default),
                                               new(react, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
        cl.BeginRenderPass(new RenderPassDesc(scene, new DepthAttachment(s.Depth, 0, 0, LoadOp.Clear, StoreOp.Store, BeamFixtureDepth)));
        cl.EndRenderPass();
    }

    /// <summary>The volumes recorded as the beam pass records its staged ones: identity camera, the light straight down.</summary>
    private static bool BeamFixtureRecord(CommandList cl, VkBeamState s, int range, ImageId react)
    {
        const int n = BeamFixtureSide;
        VkColourState c = _vkc;
        int arena0 = c.ArenaUsed;
        VkBeamBegin(s, BeamFixtureVolumes.Length);
        var src = new Vector4(0f, 0f, -1f, -1f);
        int listed = 0;
        foreach (BeamFixtureVolume v in BeamFixtureVolumes)
        {
            Matrix4x4 model = Matrix4x4.CreateScale(v.X1 - v.X0, 1f, v.Back ? -1f : 1f) * Matrix4x4.CreateTranslation(v.X0, -0.5f, v.Z);
            int added = VkBeamAdd(s, listed, range, in model, Matrix4x4.Identity, Matrix4x4.Identity, src, BeamFixtureZClip, BeamFixtureColor);
            if (added <= 0) return false;
            listed += added;
        }
        return VkBeamFlush(cl, c, arena0, new ColorAttachment(react, 0, 0, LoadOp.Load, StoreOp.Store, default), n, n);
    }

    /// <summary>Every target copied out and read back into <paramref name="f"/>; the frame submitted.</summary>
    private static bool BeamFixtureRead(VkBackend vk, CommandList cl, ImageId react, BufferId rb, BeamFixtureFrame f)
    {
        const int n = BeamFixtureSide;
        VkColourState s = _vkc;
        long px = (long)n * n;
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Hdr, new ImageRegion(0, 0, 0, 0), n, n, rb, 0));
        cl.CopyImageToBuffer(new CopyToBufferCmd(s.Depth, new ImageRegion(0, 0, 0, 0), n, n, rb, px * 8));
        cl.CopyImageToBuffer(new CopyToBufferCmd(react, new ImageRegion(0, 0, 0, 0), n, n, rb, px * 12));
        var bytes = new byte[px * 13];
        if (!vk.Submit(cl) || !vk.ReadBack(rb, bytes)) return false;
        MemoryMarshal.Cast<byte, ulong>(bytes.AsSpan(0, (int)px * 8)).CopyTo(f.Hdr);
        MemoryMarshal.Cast<byte, float>(bytes.AsSpan((int)px * 8, (int)px * 4)).CopyTo(f.Depth);
        bytes.AsSpan((int)px * 12, (int)px).CopyTo(f.React);
        return true;
    }
}
