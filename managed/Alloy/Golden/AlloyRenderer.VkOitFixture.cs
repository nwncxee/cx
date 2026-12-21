using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The OIT composite golden's fixture: the pair and the composite as a frame makes them, and the composite
/// recorded as a frame records it over the colour pass's scene colour.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pair at <paramref name="w"/> x <paramref name="h"/> and the composite's programs on
    /// <paramref name="vk"/>, with the scene colour it lands in; false when refused (logged).</summary>
    internal static bool VkOitFixture(VkBackend vk, int w, int h, ExtenderLog log, out ImageId accum, out ImageId reveal,
                                      out ImageId hdr)
    {
        bool ok = VkEnsure(vk, w, h, log) && VkOitReady(vk, w, h, log);
        accum = ok ? _vkOit.Accum : default;
        reveal = ok ? _vkOit.Reveal : default;
        hdr = ok ? _vkc.Hdr : default;
        return ok;
    }

    /// <summary>The composite into <paramref name="cl"/> as the frame's blended range records it, after a pass that
    /// <paramref name="drew"/> into the pair and sat <paramref name="oitOut"/> batches out of it, blending in display space
    /// under <paramref name="oitDisp"/>; false when not recorded.</summary>
    internal static bool VkOitFixtureResolve(VkBackend vk, CommandList cl, int w, int h, bool drew, int oitOut, bool oitDisp,
                                             ExtenderLog log, out bool disp, out bool hdrDisplayed)
    {
        VkColourState s = _vkc;
        int keep = s.OitOut;
        s.OitOut = oitOut;
        disp = false;
        hdrDisplayed = false;
        try { return VkOitResolve(vk, cl, s, w, h, drew, oitDisp, ref disp, ref hdrDisplayed, log); }
        finally { s.OitOut = keep; }
    }
}
