using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The reflections golden's fixture: the pass armed and its record pair made as a frame makes them, and the
/// run recorded as a frame records it, with the record pair and the mirror's draw cleared in place of the colour pass's
/// and the mirror's batches.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The scene targets at <paramref name="w"/> x <paramref name="h"/> and the reflections armed on
    /// <paramref name="vk"/>, with the scene colour and depth the run reads; false when refused (logged).</summary>
    internal static bool VkSsrFixture(VkBackend vk, int w, int h, ExtenderLog log, out ImageId hdr, out ImageId depth)
    {
        bool was = Lighting.Ssr.V;
        Lighting.Ssr.V = true;
        try
        {
            bool ok = VkEnsure(vk, w, h, log) && VkSsrArm(vk, w, h, gbuf: true, viz: 0, log);
            hdr = ok ? _vkc.Hdr : default;
            depth = ok ? _vkc.Depth : default;
            return ok;
        }
        finally { Lighting.Ssr.V = was; }
    }

    /// <summary>The run into <paramref name="cl"/> under an identity camera: the record pair cleared to
    /// <paramref name="recN"/> and <paramref name="recW"/>, the mirror's draw at 1/2 cleared to <paramref name="mirror"/>
    /// on the plane at <paramref name="planeZ"/>, no probe; false when not recorded.</summary>
    internal static bool VkSsrFixtureRun(VkBackend vk, CommandList cl, int w, int h, Vector4 recN, Vector4 recW, Vector4 mirror,
                                         float near, float far, float planeZ)
    {
        VkSsrState s = _vkSsr;
        ReadOnlySpan<ColorAttachment> rec = [new(s.RecN, 0, 0, LoadOp.Clear, StoreOp.Store, recN),
                                             new(s.RecW, 0, 0, LoadOp.Clear, StoreOp.Store, recW)];
        cl.BeginRenderPass(new RenderPassDesc(rec));
        cl.EndRenderPass();
        Matrix4x4 id = Matrix4x4.Identity;
        if (!VkSsrOpen(vk, cl, id, id, id, near, far, out RustAlloySsrFrame f)
            || !VkPlanarTargets(vk, w, h, 2, out RustAlloySsrOut t)) return false;
        ReadOnlySpan<ColorAttachment> drawn = [new(new ImageId(t.PlCol), 0, 0, LoadOp.Clear, StoreOp.Store, mirror)];
        cl.BeginRenderPass(new RenderPassDesc(drawn));
        cl.EndRenderPass();
        f.PlOn = 1;
        f.PlZ = planeZ;
        f.ProbeMips = 0f;
        return VkSsrClose(vk, cl, ref f);
    }
}
