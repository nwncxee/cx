using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The still-frame golden's fixture: the frame counter stepped as a frame steps it, and stand-ins for the
/// layers the scene passes draw (the glow layer, the reactive mask, the highlight mask) laid where the tail reads them.</summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The next frame starts, as the frame's own count steps it: each history then carries over from the last.</summary>
    internal static void VkFixtureNextFrame() => _frameSeq++;

    /// <summary>This frame's glow layer and reactive mask, render size, as the scene passes would have drawn them:
    /// <paramref name="glow"/> RGBA8 and <paramref name="react"/> R8. False when an upload was refused.</summary>
    internal static bool VkLayersFixture(VkBackend vk, ReadOnlySpan<byte> glow, ReadOnlySpan<byte> react)
    {
        VkColourState s = _vkc;
        if (!vk.Upload(s.Glow, 0, 0, glow) || !vk.Upload(s.React, 0, 0, react)) return false;
        s.GlowSeq = FrameSeq;
        return true;
    }

    /// <summary>This frame's highlight mask, <paramref name="w"/> x <paramref name="h"/> RGBA8, as the mask pass would have
    /// drawn it; the empty span leaves the frame with nothing highlighted. False (logged) when refused.</summary>
    internal static bool VkMaskFixture(VkBackend vk, int w, int h, ReadOnlySpan<byte> mask, ExtenderLog log)
    {
        VkHlState s = VkHlOwner(vk);
        s.Drawn = false;
        if (mask.IsEmpty) return true;
        if (!VkHlEnsure(vk, s, w, h, log) || !vk.Upload(s.Target, 0, 0, mask)) return false;
        s.Drawn = true;
        return true;
    }
}
