using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// E22, which failed before the resolve read the glow layer where the jitter laid it: an additive sprite drawn into the
/// glow layer at render size with Alloy's jitter, resolved onto FSR's display-size frame through eight jitter phases.
/// Oracle: a still sprite on a still frame draws the same pixels every frame.
/// </summary>
internal static partial class GpuGolden
{
    private const int GlowRw = 288, GlowRh = 162, GlowDw = 320, GlowDh = 180, GlowPhases = 8;
    private const float GlowX = 160.3f, GlowY = 90.7f, GlowSigma = 4f, GlowPeak = 0.4f, GlowGround = 0.05f;

    /// <summary>Two 8-bit levels: the sprite rebuilt bilinearly from a different set of render samples each phase, one level
    /// each way of the rounding. The jitter left in moved it 14.</summary>
    private const float GlowTol = 2f;

    /// <summary>How far round the sprite's centre a step is looked for, in display pixels.</summary>
    private const float GlowReach = 14f;

    /// <summary>The sprite at a display point: a smooth spot, as an additive particle draws one.</summary>
    private static float GlowAt(float x, float y)
    {
        float dx = x - GlowX, dy = y - GlowY;
        return GlowPeak * MathF.Exp(-(dx * dx + dy * dy) / (2f * GlowSigma * GlowSigma));
    }

    private static unsafe void FsrGlowSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        float bloom = Post.Bloom.V;
        float keepJx = PostChain.JitterX, keepJy = PostChain.JitterY;
        ImageId hdr = PostImage(vk, Format.Rgba16F, GlowDw, GlowDh, ImageUse.Sampled | ImageUse.CopyDst, "golden glow frame");
        ImageId cover = PostImage(vk, Format.R32F, GlowDw, GlowDh, ImageUse.Sampled | ImageUse.CopyDst, "golden glow cover");
        ImageId glow = PostImage(vk, Format.Rgba16F, GlowRw, GlowRh, ImageUse.Sampled | ImageUse.CopyDst, "golden glow layer");
        ImageId into = PostImage(vk, Format.Rgba8, GlowDw, GlowDh, ImageUse.ColorTarget | ImageUse.CopySrc, "golden glow resolve");
        BufferId rb = vk.CreateBuffer(new BufferDesc(GlowDw * GlowDh * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden glow read"));
        try
        {
            Post.Bloom.V = 0f;
            bool made = AlloyRenderer.VkFixtureEnsure(vk, GlowDw, GlowDh, log) && !hdr.IsNull && !cover.IsNull && !glow.IsNull && !into.IsNull && !rb.IsNull;
            check.Expect(made, "FSR glow: the golden's images were made (logged above)");
            if (!made) return;
            var frame = new Half[GlowDw * GlowDh * 4];
            for (int i = 0; i < frame.Length; i += 4) { frame[i] = frame[i + 1] = frame[i + 2] = (Half)GlowGround; frame[i + 3] = (Half)1f; }
            if (!vk.Upload(hdr, 0, 0, MemoryMarshal.AsBytes(frame.AsSpan()))
                || !vk.Upload(cover, 0, 0, MemoryMarshal.AsBytes(new float[GlowDw * GlowDh].AsSpan()))) return;
            int* full = stackalloc int[4] { 0, 0, GlowDw, GlowDh };
            float sx = (float)GlowDw / GlowRw, sy = (float)GlowDh / GlowRh;
            var layer = new Half[GlowRw * GlowRh * 4];
            Vector3[]? prev = null;
            float worst = 0f;
            for (int n = 0; n < GlowPhases; n++)
            {
                PostChain.Jitter(n, GlowRw, GlowRh, PostChain.JitterPhases(GlowDw), out float jx, out float jy);
                PostChain.JitterX = jx; PostChain.JitterY = jy;
                float jxPx = jx * GlowRw / 2f, jyPx = jy * GlowRh / 2f;
                for (int j = 0; j < GlowRh; j++)
                    for (int i = 0; i < GlowRw; i++)
                    {
                        float g = GlowAt((i + 0.5f - jxPx) * sx, (j + 0.5f - jyPx) * sy);
                        int at = (j * GlowRw + i) * 4;
                        layer[at] = layer[at + 1] = layer[at + 2] = (Half)g; layer[at + 3] = (Half)1f;
                    }
                if (!vk.Upload(glow, 0, 0, MemoryMarshal.AsBytes(layer.AsSpan()))) return;
                var cl = new CommandList("golden glow", 1 << 14, log);
                PostChainVk.BeginFrame();
                if (!PostChainVk.Record(vk, cl, hdr, new PostChainVk.SkyInput(cover, Cover: true), glow, into, false, full, full, default, log)
                    || !vk.Submit(cl)) { check.Expect(false, "FSR glow: the resolve was refused (logged above)"); return; }
                byte[]? got = PostRead(vk, log, into, GlowDw, GlowDh, 4, rb);
                if (got == null) { check.Expect(false, "FSR glow: the read-back was refused (logged above)"); return; }
                Vector3[] now = SkyLevels(got);
                if (prev != null)
                    for (int y = 0; y < GlowDh; y++)
                        for (int x = 0; x < GlowDw; x++)
                        {
                            float dx = x + 0.5f - GlowX, dy = y + 0.5f - GlowY;
                            if (dx * dx + dy * dy > GlowReach * GlowReach) continue;
                            int at = y * GlowDw + x;
                            worst = MathF.Max(worst, SkyMax(now[at] - prev[at]));
                        }
                prev = now;
            }
            log.Info($"GpuGolden: FSR glow, a still additive sprite changes by up to {worst:F1} levels between frames");
            // Given FSR 3.1 at render scale 0.9
            // When a fireball's glow hangs still in front of a still camera
            // Then it draws the same pixels every frame
            check.Expect(worst <= GlowTol, $"E22: a still additive sprite changes by up to {worst:F1} levels between frames (at most {GlowTol})");
        }
        finally
        {
            vk.Destroy(rb); vk.Destroy(into); vk.Destroy(glow); vk.Destroy(cover); vk.Destroy(hdr);
            Post.Bloom.V = bloom;
            PostChain.JitterX = keepJx; PostChain.JitterY = keepJy;
        }
    }
}
