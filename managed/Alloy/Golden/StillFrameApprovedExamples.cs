using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// E26: the still-frame golden's view through the frame's own post tail under TAA, judged kind by kind against the same
/// view under SMAA, which draws no jitter. Oracle: a still view under SMAA.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>The render scale TAA draws at: above 1, where FSR 3.1, which only upscales, hands the frame to TAA.</summary>
    private const float StillTaaScale = 1.25f;

    private static void StillFrameApprovedSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        StillRun? smaa = StillDraw(vk, check, log, Post.AaSmaa, 1f);
        StillRun? taa = StillDraw(vk, check, log, Post.AaFsr, StillTaaScale);
        if (smaa == null || taa == null) return;
        log.Info($"GpuGolden: still frame, pixels flickering between two frames under TAA: {StillSteps(taa)}");
        string bad = StillVerdict(taa, smaa, StillTol);
        // Given the same still view, under TAA, with the camera still
        // When the self-checks draw it through every jitter phase
        // Then each frame draws the same pixels as the frame before it, as it does with SMAA
        check.Expect(bad.Length == 0, $"E26: under TAA every kind holds still as it does with SMAA ({(bad.Length == 0 ? "it does" : bad)})");
    }
}
