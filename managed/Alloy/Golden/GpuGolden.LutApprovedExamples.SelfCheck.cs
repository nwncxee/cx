using System;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU golden for 3D LUT colour grading through the shipped <c>cx_resolve_f.glsl</c>: verifies identity LUT parity,
/// <c>.cube</c> channel-swap grading, <c>.tga</c> strip and Hald CLUT decoding on GPU, partial strength blending,
/// two-LUT crossfading, and custom <c>DOMAIN_MIN</c>/<c>DOMAIN_MAX</c> remapping.
/// Oracle: hand-calculated 8-bit RGB levels from the known input display colour <c>(0.2, 0.5, 0.8)</c>.
/// </summary>
internal static partial class GpuGolden
{
    private const int LutW = 16, LutH = 16;

    private static unsafe void LutApprovedSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        float savedBloom = Post.Bloom.V, savedExposure = Post.Exposure.V, savedKnee = Post.TmKnee.V, savedDither = Post.Dither.V;
        int savedTonemap = Post.Tonemap.V, savedViz = Post.Viz.V;
        bool savedSkyRaw = Post.SkyRaw.V;

        ImageId hdr = PostImage(vk, Format.Rgba16F, LutW, LutH, ImageUse.Sampled | ImageUse.CopyDst, "golden lut hdr");
        ImageId depth = PostImage(vk, Format.R32F, LutW, LutH, ImageUse.Sampled | ImageUse.CopyDst, "golden lut depth");
        ImageId into = PostImage(vk, Format.Rgba8, LutW, LutH, ImageUse.ColorTarget | ImageUse.CopySrc, "golden lut out");
        BufferId rb = vk.CreateBuffer(new BufferDesc(LutW * LutH * 4, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, "golden lut read"));
        ImageId idImg = default, swapImg = default, stripImg = default, haldImg = default, domImg = default;

        try
        {
            Post.Bloom.V = 0f;
            Post.Exposure.V = 1f;
            Post.Tonemap.V = PostChain.TonemapShoulder;
            Post.TmKnee.V = 1f;
            Post.Dither.V = 0f;
            Post.Viz.V = 0;
            Post.SkyRaw.V = false;

            bool made = AlloyRenderer.VkFixtureEnsure(vk, LutW, LutH, log)
                     && !hdr.IsNull && !depth.IsNull && !into.IsNull && !rb.IsNull;
            check.Expect(made, "LUT golden: fixture images created");
            if (!made) return;

            // Choose display-space RGB = (0.2, 0.5, 0.8); pre-invert CxEncode (pow(c, 1/2.2)) so HDR linear input
            // resolves to exact display-space (0.2, 0.5, 0.8) under shoulder knee=1, exposure=1.
            const float dispR = 0.2f, dispG = 0.5f, dispB = 0.8f;
            var lin = new LutTexel
            {
                R = (Half)MathF.Pow(dispR, 2.2f),
                G = (Half)MathF.Pow(dispG, 2.2f),
                B = (Half)MathF.Pow(dispB, 2.2f),
                A = (Half)1f,
            };
            var frame = new LutTexel[LutW * LutH];
            Array.Fill(frame, lin);
            var z = new float[LutW * LutH];
            Array.Fill(z, 0.5f); // non-sky reversed depth

            if (!vk.Upload(hdr, 0, 0, MemoryMarshal.AsBytes<LutTexel>(frame))
                || !vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(z.AsSpan())))
            {
                check.Expect(false, "LUT golden: HDR/depth upload failed");
                return;
            }

            // Build LUTs through the shipped LutFormat decoders.
            LutFormat.TryParseCube("id", Encoding.UTF8.GetBytes(
                "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n"), out LutCube? idCube, out _);
            LutFormat.TryParseCube("swap", Encoding.UTF8.GetBytes(
                "LUT_3D_SIZE 2\n0 0 0\n0 1 0\n0 0 1\n0 1 1\n1 0 0\n1 1 0\n1 0 1\n1 1 1\n"), out LutCube? swapCube, out _);
            LutFormat.TryParseTga("strip", LutPass.BuildStripTga(4, 24, topDown: false), out LutCube? stripCube, out _);
            LutFormat.TryParseTga("hald", LutPass.BuildHaldTga(2, topDown: true), out LutCube? haldCube, out _);
            // Custom domain [0.2, 0.8] identity -> maps 0.2->0.0, 0.5->0.5, 0.8->1.0!
            LutFormat.TryParseCube("dom", Encoding.UTF8.GetBytes(
                "DOMAIN_MIN 0.2 0.2 0.2\nDOMAIN_MAX 0.8 0.8 0.8\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n"),
                out LutCube? domCube, out _);

            if (idCube == null || swapCube == null || stripCube == null || haldCube == null || domCube == null)
            {
                check.Expect(false, "LUT golden: test LUT parse failed");
                return;
            }

            idImg = LutPass.UploadCube(vk, idCube, log);
            swapImg = LutPass.UploadCube(vk, swapCube, log);
            stripImg = LutPass.UploadCube(vk, stripCube, log);
            haldImg = LutPass.UploadCube(vk, haldCube, log);
            domImg = LutPass.UploadCube(vk, domCube, log);

            if (idImg.IsNull || swapImg.IsNull || stripImg.IsNull || haldImg.IsNull || domImg.IsNull)
            {
                check.Expect(false, "LUT golden: 3D LUT upload failed");
                return;
            }

            int* full = stackalloc int[4] { 0, 0, LutW, LutH };
            (byte R, byte G, byte B)? RunOne(LutPass.LutBind bind)
            {
                var cl = new CommandList("golden lut", 1 << 14, log);
                PostChainVk.BeginFrame();
                if (!PostChainVk.Record(vk, cl, hdr, new PostChainVk.SkyInput(depth), PostChainVk.GlowInput.None,
                                        into, false, full, full, default, log, lutOverride: bind)
                    || !vk.Submit(cl))
                    return null;
                byte[]? px = PostRead(vk, log, into, LutW, LutH, 4, rb);
                if (px == null) return null;
                ReadOnlySpan<LutRgba32> pixels = MemoryMarshal.Cast<byte, LutRgba32>(px);
                int centerIdx = (LutH / 2) * LutW + (LutW / 2);
                LutRgba32 center = pixels[centerIdx];
                return (center.R, center.G, center.B);
            }

            static bool Close((byte R, byte G, byte B) got, float er, float eg, float eb, int tol = 2)
                => Math.Abs(got.R - (int)MathF.Round(er * 255f)) <= tol
                && Math.Abs(got.G - (int)MathF.Round(eg * 255f)) <= tol
                && Math.Abs(got.B - (int)MathF.Round(eb * 255f)) <= tol;

            // 1. Baseline (no LUT): (0.2, 0.5, 0.8)
            var basePx = RunOne(LutPass.LutBind.None);
            check.Expect(basePx is { } bp && Close(bp, dispR, dispG, dispB),
                $"LUT golden baseline ungraded matches (0.2, 0.5, 0.8) (got {basePx})");

            // 2. Identity .cube LUT at strength 1.0: matches ungraded within 2/255
            var idPx = RunOne(LutPass.BuildBind(idCube, idImg, 1f, null, default, 0f));
            check.Expect(idPx is { } ip && Close(ip, dispR, dispG, dispB),
                $"LUT golden identity .cube preserves (0.2, 0.5, 0.8) (got {idPx})");

            // 3. Channel-swap .cube LUT (r,g,b) -> (b, r, g) => (0.8, 0.2, 0.5)
            var swapPx = RunOne(LutPass.BuildBind(swapCube, swapImg, 1f, null, default, 0f));
            check.Expect(swapPx is { } sp && Close(sp, dispB, dispR, dispG),
                $"LUT golden channel-swap .cube produces (0.8, 0.2, 0.5) (got {swapPx})");

            // 4. Bottom-up TGA 2D strip (r,g,b) -> (b, r, g) => (0.8, 0.2, 0.5)
            var stripPx = RunOne(LutPass.BuildBind(stripCube, stripImg, 1f, null, default, 0f));
            check.Expect(stripPx is { } stp && Close(stp, dispB, dispR, dispG),
                $"LUT golden TGA 2D strip produces (0.8, 0.2, 0.5) (got {stripPx})");

            // 5. Hald CLUT TGA (r,g,b) -> (g, b, r) => (0.5, 0.8, 0.2)
            var haldPx = RunOne(LutPass.BuildBind(haldCube, haldImg, 1f, null, default, 0f));
            check.Expect(haldPx is { } hp && Close(hp, dispG, dispB, dispR),
                $"LUT golden Hald CLUT produces (0.5, 0.8, 0.2) (got {haldPx})");

            // 6. Partial strength 0.5 on channel-swap: 0.5*(0.2,0.5,0.8) + 0.5*(0.8,0.2,0.5) = (0.5, 0.35, 0.65)
            var halfPx = RunOne(LutPass.BuildBind(swapCube, swapImg, 0.5f, null, default, 0f));
            check.Expect(halfPx is { } hfp && Close(hfp, 0.5f, 0.35f, 0.65f),
                $"LUT golden 50% strength blends to (0.5, 0.35, 0.65) (got {halfPx})");

            // 7. Crossfade 50% swap (0.8,0.2,0.5) + 50% hald (0.5,0.8,0.2) = (0.65, 0.5, 0.35)
            var crossPx = RunOne(LutPass.BuildBind(haldCube, haldImg, 0.5f, swapCube, swapImg, 0.5f));
            check.Expect(crossPx is { } cp && Close(cp, 0.65f, 0.5f, 0.35f),
                $"LUT golden 50/50 crossfade blends two 3D LUTs to (0.65, 0.5, 0.35) (got {crossPx})");

            // 8. Custom DOMAIN_MIN/MAX [0.2, 0.8] remaps (0.2, 0.5, 0.8) -> (0.0, 0.5, 1.0)
            var domPx = RunOne(LutPass.BuildBind(domCube, domImg, 1f, null, default, 0f));
            check.Expect(domPx is { } dp && Close(dp, 0f, 0.5f, 1f),
                $"LUT golden custom DOMAIN_MIN/MAX remaps (0.2, 0.5, 0.8) -> (0.0, 0.5, 1.0) (got {domPx})");
        }
        finally
        {
            vk.Destroy(idImg);
            vk.Destroy(swapImg);
            vk.Destroy(stripImg);
            vk.Destroy(haldImg);
            vk.Destroy(domImg);
            vk.Destroy(hdr);
            vk.Destroy(depth);
            vk.Destroy(into);
            vk.Destroy(rb);
            Post.Bloom.V = savedBloom;
            Post.Exposure.V = savedExposure;
            Post.Tonemap.V = savedTonemap;
            Post.TmKnee.V = savedKnee;
            Post.Dither.V = savedDither;
            Post.Viz.V = savedViz;
            Post.SkyRaw.V = savedSkyRaw;
        }
    }
}
