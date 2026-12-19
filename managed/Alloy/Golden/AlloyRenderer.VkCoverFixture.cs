using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The coverage layer golden's fixture: the layer armed and its pair made as a frame makes them, and the run
/// recorded as a frame records it around a pair's pass the golden fills in place of the tail.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The scene targets at <paramref name="w"/> x <paramref name="h"/> and the layer armed on
    /// <paramref name="vk"/> at <paramref name="samples"/>, with the scene colour the resolve lands in; false when
    /// refused (logged).</summary>
    internal static bool VkCoverFixture(VkBackend vk, int w, int h, int samples, ExtenderLog log, out ImageId hdr, out ImageId depth)
    {
        int was = Renderer.A2c.V;
        Renderer.A2c.V = samples;
        try
        {
            bool ok = VkEnsure(vk, w, h, log) && VkCoverReady(vk, w, h, capturing: false, hasTail: true, log);
            hdr = ok ? _vkc.Hdr : default;
            depth = ok ? _vkc.Depth : default;
            return ok;
        }
        finally { Renderer.A2c.V = was; }
    }

    /// <summary>The run into <paramref name="cl"/> over <paramref name="rect"/>, its pair's pass clearing the colour to
    /// <paramref name="covered"/> in place of the tail's draws and its depth to the far plane, the seed dropped unless
    /// <paramref name="seed"/>; false when not recorded.</summary>
    internal static bool VkCoverFixtureRun(CommandList cl, int w, int h, Rect rect, Vector4 covered, bool seed)
    {
        VkColourState s = _vkc;
        VkCoverState c = _vkCover;
        (c.Rx, c.Ry, c.Rw, c.Rh) = (rect.X, rect.Y, rect.W, rect.H);
        if (!VkCoverOpen(cl, s, w, h, out RustAlloyCoverFrame f, out int arena0)) return false;
        if (!seed) s.Side!.Reset();
        ReadOnlySpan<ColorAttachment> ms = [new(c.Col, 0, 0, LoadOp.Clear, StoreOp.Store, covered)];
        var msDepth = new DepthAttachment(c.Dep, 0, 0, LoadOp.Clear, StoreOp.Store, WorldDepth.Clear);
        VkFlushPass(cl, s.Side!, arena0, new RenderPassDesc(ms, msDepth));
        return VkCoverClose(cl, s, ref f, w, h);
    }
}
