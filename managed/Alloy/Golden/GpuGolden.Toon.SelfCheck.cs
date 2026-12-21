using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU regression golden for <c>cx_toon_fs</c> (<see cref="ToonStage"/>): verifies that setting either edge threshold
/// slider to <c>0</c> disables that edge detector instead of clamping to a tiny divisor that inks textured surfaces
/// black, and that <c>uSrc</c> / <c>uDepth</c> resolution mismatch (as under FSR upscaling) keeps both detectors
/// aligned. Oracle: hand-built RGBA8 scene (striped flat-depth quadrant + uniform-colour depth silhouette) and
/// <see cref="ToonStage.ResolveDials"/>.
/// </summary>
internal static partial class GpuGolden
{
    private const int ToonSrcW = 64, ToonSrcH = 64, ToonDepthW = 48, ToonDepthH = 48;

    [StructLayout(LayoutKind.Sequential)]
    private readonly record struct ToonPixel(byte R, byte G, byte B, byte A);

    private static void ToonSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        if (!PostChainVk.Ensure(vk, log))
        {
            check.Expect(false, "Toon golden: PostChainVk.Ensure refused (logged above)");
            return;
        }
        int locDither = -1;
        ToonStage.VkLocs locs = default;
        GuiVkProg? prog = PostChainVk.Program(
            vk,
            ShaderStages.Source(PostChain.ShdPostVs),
            ShaderStages.Source(PostStack.ShdToonFs),
            "golden toon",
            p => { locDither = p.Loc("uDither"); locs = ToonStage.LocateVk(p); },
            log);
        ImageId src = PostImage(vk, Format.Rgba8, ToonSrcW, ToonSrcH, ImageUse.Sampled | ImageUse.CopyDst, "golden toon src");
        ImageId depth = PostImage(vk, Format.R32F, ToonDepthW, ToonDepthH, ImageUse.Sampled | ImageUse.CopyDst, "golden toon depth");
        ImageId into = PostImage(vk, Format.Rgba8, ToonSrcW, ToonSrcH, ImageUse.ColorTarget | ImageUse.CopySrc, "golden toon out");
        BufferId rb = vk.CreateBuffer(new BufferDesc(ToonSrcW * ToonSrcH * 4, BufferUse.CopyDst | BufferUse.CopySrc,
                                                     MemoryKind.Device, "golden toon read"));
        try
        {
            bool made = prog != null && !src.IsNull && !depth.IsNull && !into.IsNull && !rb.IsNull;
            check.Expect(made, "Toon golden: program or targets were refused (logged above)");
            if (!made) return;

            // Upper-left (x < 32, y < 32): high-contrast 1px vertical stripes on flat depth (large colour residual, zero depth residual).
            // Lower half (y >= 32): uniform colour 0.60 across the depth silhouette at x = 32 (zero colour residual, large depth residual).
            var srcPx = new ToonPixel[ToonSrcW * ToonSrcH];
            for (int y = 0, p = 0; y < ToonSrcH; y++)
                for (int x = 0; x < ToonSrcW; x++, p++)
                {
                    byte v = x < 32 && y < 32 ? ((x & 1) == 0 ? (byte)204 : (byte)51) : (byte)153;
                    srcPx[p] = new ToonPixel(v, v, v, 255);
                }

            (float depthA, float depthB) = WorldDepth.Decode(0.1f, 400f);
            float dNear = depthA / 5f - depthB;
            float dFar = depthA / 20f - depthB;
            var depthPx = new float[ToonDepthW * ToonDepthH];
            for (int y = 0, p = 0; y < ToonDepthH; y++)
                for (int x = 0; x < ToonDepthW; x++, p++)
                    depthPx[p] = x < ToonDepthW / 2 ? dNear : dFar;

            bool uploaded = vk.Upload(src, 0, 0, MemoryMarshal.AsBytes(srcPx.AsSpan()))
                         && vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(depthPx.AsSpan()));
            check.Expect(uploaded, "Toon golden: fixture upload failed");
            if (!uploaded) return;

            var proj = Matrix4x4.Identity;
            proj.M33 = depthB;
            proj.M43 = depthA;

            byte[]? Draw(float ink, float depthThresh, float colorThresh, float hard)
            {
                var cl = new CommandList("golden toon", 1 << 13, log);
                PostChainVk.BeginFrame();
                PostChainVk.Open(prog!);
                LooseBlock.Set(locDither, 0f);
                LooseBlock.Set(locs.Proj, proj);
                LooseBlock.Set(locs.Bands, 1f);
                LooseBlock.Set(locs.Ink, ink);
                LooseBlock.Set(locs.Edge, 1f);
                LooseBlock.Set(locs.DepthThresh, depthThresh);
                LooseBlock.Set(locs.ColorThresh, colorThresh);
                LooseBlock.Set(locs.Hardness, hard);
                int at = PostChainVk.Close(cl, prog!);
                PostChainVk.Draw(cl, prog!, Format.Rgba8, PostChainVk.Blend.None, into, LoadOp.DontCare,
                                 new Rect(0, 0, ToonSrcW, ToonSrcH), at,
                                 new PostChainVk.Inputs(src, Depth: depth), log);
                return vk.Submit(cl) ? PostRead(vk, log, into, ToonSrcW, ToonSrcH, 4, rb) : null;
            }

            static float Luma(byte[] img, int x, int y)
            {
                int at = y * ToonSrcW + x;
                return MemoryMarshal.Cast<byte, ToonPixel>(img)[at].R / 255f;
            }

            // Case 1: reporter's exact sliders (depth 0.02, colour 0.00, hardness 1.00) -- depth edges only.
            (float ink1, float d1, float c1, float h1) = ToonStage.ResolveDials(1f, 0.02f, 0f, 1f);
            byte[]? depthOnly = Draw(ink1, d1, c1, h1);
            check.Expect(depthOnly != null, "Toon golden: depth-only pass read back");
            if (depthOnly != null)
            {
                float stripe = Luma(depthOnly, 16, 16);
                float flat = Luma(depthOnly, 16, 48);
                float sil = Luma(depthOnly, 31, 48);
                check.Expect(MathF.Abs(stripe - 204f / 255f) <= 2f / 255f,
                    FormattableString.Invariant($"Toon colour=0: striped flat-depth floor must not ink (got {stripe:F3}, expected 0.800)"));
                check.Expect(MathF.Abs(flat - 153f / 255f) <= 2f / 255f,
                    FormattableString.Invariant($"Toon colour=0: flat floor stayed unmodified (got {flat:F3}, expected 0.600)"));
                check.Expect(sil <= 0.12f,
                    FormattableString.Invariant($"Toon colour=0: depth silhouette still inks (got {sil:F3}, expected ~0.072)"));
            }

            // Case 2: both detectors active (depth 0.02, colour 0.20, hardness 1.00).
            (float ink2, float d2, float c2, float h2) = ToonStage.ResolveDials(1f, 0.02f, 0.20f, 1f);
            byte[]? bothOn = Draw(ink2, d2, c2, h2);
            check.Expect(bothOn != null, "Toon golden: depth+colour pass read back");
            if (bothOn != null)
            {
                float stripe = Luma(bothOn, 16, 16);
                float flat = Luma(bothOn, 16, 48);
                float sil = Luma(bothOn, 31, 48);
                check.Expect(stripe <= 0.15f && sil <= 0.12f && MathF.Abs(flat - 153f / 255f) <= 2f / 255f,
                    FormattableString.Invariant($"Toon depth+colour: stripe={stripe:F3} (inked), sil={sil:F3} (inked), flat={flat:F3} (unmodified)"));
            }

            // Case 3: depth disabled, colour active (depth 0.00, colour 0.20, hardness 1.00).
            (float ink3, float d3, float c3, float h3) = ToonStage.ResolveDials(1f, 0f, 0.20f, 1f);
            byte[]? colorOnly = Draw(ink3, d3, c3, h3);
            check.Expect(colorOnly != null, "Toon golden: colour-only pass read back");
            if (colorOnly != null)
            {
                float stripe = Luma(colorOnly, 16, 16);
                float sil = Luma(colorOnly, 31, 48);
                check.Expect(stripe <= 0.15f && MathF.Abs(sil - 153f / 255f) <= 2f / 255f,
                    FormattableString.Invariant($"Toon depth=0: stripe={stripe:F3} (inked), depth silhouette={sil:F3} (must not ink)"));
            }

            // Case 4: shader-level zero-threshold guard with uInk = 1.0 directly (must passthrough with no 0/0 NaN).
            byte[]? shaderZero = Draw(1f, 0f, 0f, 1f);
            check.Expect(shaderZero != null, "Toon golden: zero-threshold shader guard read back");
            if (shaderZero != null)
            {
                float stripe = Luma(shaderZero, 16, 16);
                float sil = Luma(shaderZero, 31, 48);
                check.Expect(MathF.Abs(stripe - 204f / 255f) <= 2f / 255f && MathF.Abs(sil - 153f / 255f) <= 2f / 255f,
                    FormattableString.Invariant($"Toon shader zero-guard: stripe={stripe:F3} (0.800), sil={sil:F3} (0.600)"));
            }

            log.Info("GpuGolden: Toon zero-threshold regressions (depth-only, depth+colour, colour-only, shader zero-guard)");
        }
        finally
        {
            prog?.Destroy(vk);
            vk.Destroy(rb);
            vk.Destroy(into);
            vk.Destroy(depth);
            vk.Destroy(src);
        }
    }
}
