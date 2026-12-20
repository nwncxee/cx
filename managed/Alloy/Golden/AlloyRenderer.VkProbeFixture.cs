using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The probe golden's fixture: the probe made as a capture's start makes it, and the filter recorded as the
/// capture's last slice records it, with the capture's six faces cleared in place of the face draws.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The colour state and the probe on <paramref name="vk"/>, as Rust made them; false when refused (logged).
    /// Runs on the goldens' own device, never in a session.</summary>
    internal static bool VkProbeFixture(VkBackend vk, ExtenderLog log, out RustAlloyProbeView view)
    {
        VkProbeState s = VkProbeOwner(vk);
        bool ok = VkEnsure(vk, 16, 16, log) && VkProbeEnsure(vk, s, log);
        view = s.View;
        return ok && view.Cap != 0 && view.Tex != 0 && view.Sh != 0;
    }

    /// <summary>Every face of the capture's top level cleared to <paramref name="radiance"/> into <paramref name="cl"/>,
    /// then the production filter of a capture at <paramref name="origin"/>; false when not recorded.</summary>
    internal static bool VkProbeFixtureRun(VkBackend vk, CommandList cl, Vector4 radiance, Vector3 origin)
    {
        VkProbeState s = _vkProbe;
        var cap = new ImageId(s.View.Cap);
        for (int face = 0; face < VkProbeFaceCount; face++)
        {
            ReadOnlySpan<ColorAttachment> colors = [new(cap, 0, face, LoadOp.Clear, StoreOp.Store, radiance)];
            cl.BeginRenderPass(new RenderPassDesc(colors));
            cl.EndRenderPass();
        }
        return VkProbeFilter(vk, cl, s, origin);
    }
}
