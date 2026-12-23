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
/// two-LUT crossfading, and custom <c>DOMAIN_MIN</c>/<c>DOMAIN_MAX</c> remapping. Each case loads, uploads and fades
/// through the production path (<see cref="LutFormat.TryLoad"/>, <see cref="LutPass.Prepare"/>) on the golden's own lane,
/// so the frame's volumes are left alone.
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
        LutCube? idCube = null, swapCube = null, stripCube = null, haldCube = null, domCube = null;
        RustHost.cxrs_alloy_lut_release(vk.Handle, RustHost.LutLaneCheck);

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
            var frame = new Half[LutW * LutH * 4];
            for (int p = 0; p < frame.Length; p += 4)
            {
                frame[p] = (Half)MathF.Pow(dispR, 2.2f);
                frame[p + 1] = (Half)MathF.Pow(dispG, 2.2f);
                frame[p + 2] = (Half)MathF.Pow(dispB, 2.2f);
                frame[p + 3] = (Half)1f;
            }
            var z = new float[LutW * LutH];
            Array.Fill(z, 0.5f); // non-sky reversed depth

            if (!vk.Upload(hdr, 0, 0, MemoryMarshal.AsBytes(frame.AsSpan()))
                || !vk.Upload(depth, 0, 0, MemoryMarshal.AsBytes(z.AsSpan())))
            {
                check.Expect(false, "LUT golden: HDR/depth upload failed");
                return;
            }

            // Build LUTs through the shipped decoders.
            LutFormat.TryLoad("id", Encoding.UTF8.GetBytes(
                "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n"), tga: false, out idCube, out _);
            LutFormat.TryLoad("swap", Encoding.UTF8.GetBytes(
                "LUT_3D_SIZE 2\n0 0 0\n0 1 0\n0 0 1\n0 1 1\n1 0 0\n1 1 0\n1 0 1\n1 1 1\n"), tga: false, out swapCube, out _);
            LutFormat.TryLoad("strip", LutPass.BuildStripTga(4, 24, topDown: false), tga: true, out stripCube, out _);
            LutFormat.TryLoad("hald", LutPass.BuildHaldTga(2, topDown: true), tga: true, out haldCube, out _);
            // Custom domain [0.2, 0.8] identity -> maps 0.2->0.0, 0.5->0.5, 0.8->1.0!
            LutFormat.TryLoad("dom", Encoding.UTF8.GetBytes(
                "DOMAIN_MIN 0.2 0.2 0.2\nDOMAIN_MAX 0.8 0.8 0.8\nLUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n"),
                tga: false, out domCube, out _);

            if (idCube == null || swapCube == null || stripCube == null || haldCube == null || domCube == null)
            {
                check.Expect(false, "LUT golden: test LUT parse failed");
                return;
            }

            // The check lane's volumes, as a frame at now wants them; fade 0 snaps.
            double now = 0;
            LutPass.LutBind Bind(LutCube cube, float strength, float fade = 0f, double step = 1.0)
            {
                now += step;
                var f = new RustAlloyLutFrame
                {
                    Now = now, Want = cube.Id, Strength = strength, Fade = fade, ContentGen = 1, Lane = RustHost.LutLaneCheck,
                };
                return LutPass.Prepare(vk, f);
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
                int at = ((LutH / 2) * LutW + (LutW / 2)) * 4;
                return (px[at], px[at + 1], px[at + 2]);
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
            LutPass.LutBind idBind = Bind(idCube, 1f);
            check.Expect(!idBind.Cur.IsNull && idBind.Prev.IsNull, "LUT golden: the identity cube's volume is made");
            var idPx = RunOne(idBind);
            check.Expect(idPx is { } ip && Close(ip, dispR, dispG, dispB),
                $"LUT golden identity .cube preserves (0.2, 0.5, 0.8) (got {idPx})");

            // 3. Channel-swap .cube LUT (r,g,b) -> (b, r, g) => (0.8, 0.2, 0.5)
            var swapPx = RunOne(Bind(swapCube, 1f));
            check.Expect(swapPx is { } sp && Close(sp, dispB, dispR, dispG),
                $"LUT golden channel-swap .cube produces (0.8, 0.2, 0.5) (got {swapPx})");

            // 4. Bottom-up TGA 2D strip (r,g,b) -> (b, r, g) => (0.8, 0.2, 0.5)
            var stripPx = RunOne(Bind(stripCube, 1f));
            check.Expect(stripPx is { } stp && Close(stp, dispB, dispR, dispG),
                $"LUT golden TGA 2D strip produces (0.8, 0.2, 0.5) (got {stripPx})");

            // 5. Hald CLUT TGA (r,g,b) -> (g, b, r) => (0.5, 0.8, 0.2)
            var haldPx = RunOne(Bind(haldCube, 1f));
            check.Expect(haldPx is { } hp && Close(hp, dispG, dispB, dispR),
                $"LUT golden Hald CLUT produces (0.5, 0.8, 0.2) (got {haldPx})");

            // 6. Partial strength 0.5 on channel-swap: 0.5*(0.2,0.5,0.8) + 0.5*(0.8,0.2,0.5) = (0.5, 0.35, 0.65)
            var halfPx = RunOne(Bind(swapCube, 0.5f));
            check.Expect(halfPx is { } hfp && Close(hfp, 0.5f, 0.35f, 0.65f),
                $"LUT golden 50% strength blends to (0.5, 0.35, 0.65) (got {halfPx})");

            // 7. Crossfade halfway from swap to hald: 0.1 s into a 0.2 s fade weighs each 0.5, so
            // 50% swap (0.8,0.2,0.5) + 50% hald (0.5,0.8,0.2) = (0.65, 0.5, 0.35)
            Bind(swapCube, 1f);
            LutPass.LutBind cross = Bind(haldCube, 1f, fade: 0.2f, step: 0.1);
            check.Expect(MathF.Abs(cross.CurScaleW.W - 0.5f) < 1e-4f && MathF.Abs(cross.PrevScaleW.W - 0.5f) < 1e-4f,
                $"LUT golden: halfway through the fade weighs each volume 0.5 (got {cross.CurScaleW.W}, {cross.PrevScaleW.W})");
            var crossPx = RunOne(cross);
            check.Expect(crossPx is { } cp && Close(cp, 0.65f, 0.5f, 0.35f),
                $"LUT golden 50/50 crossfade blends two 3D LUTs to (0.65, 0.5, 0.35) (got {crossPx})");

            // 8. Custom DOMAIN_MIN/MAX [0.2, 0.8] remaps (0.2, 0.5, 0.8) -> (0.0, 0.5, 1.0)
            var domPx = RunOne(Bind(domCube, 1f));
            check.Expect(domPx is { } dp && Close(dp, 0f, 0.5f, 1f),
                $"LUT golden custom DOMAIN_MIN/MAX remaps (0.2, 0.5, 0.8) -> (0.0, 0.5, 1.0) (got {domPx})");

            // 9. Photo mode's look: neutral it is the picture itself; its curve turned upside down (dark to light, light to
            // dark) the volume it already has is written over, and the same image draws 1 - (0.2, 0.5, 0.8)
            LutPass.LutBind BindLook()
            {
                now += 1.0;
                var f = new RustAlloyLutFrame
                {
                    Now = now, Want = RustHost.cxrs_color_bake(), Strength = 1f, ContentGen = 1, Lane = RustHost.LutLaneCheck,
                };
                return LutPass.Prepare(vk, f);
            }
            RustHost.cxrs_color_do(RustHost.ColorStartOver, 0);
            LutPass.LutBind plain = BindLook();
            var plainPx = RunOne(plain);
            check.Expect(plainPx is { } pp && Close(pp, dispR, dispG, dispB),
                $"LUT golden: a neutral look preserves (0.2, 0.5, 0.8) (got {plainPx})");
            RustHost.cxrs_color_curve_move(0, 0, 0f, 1f);
            RustHost.cxrs_color_curve_move(0, 1, 1f, 0f);
            LutPass.LutBind turned = BindLook();
            var turnedPx = RunOne(turned);
            check.Expect(!turned.Cur.IsNull && turned.Cur.Equals(plain.Cur), "LUT golden: a changed look keeps its volume");
            check.Expect(turnedPx is { } tp && Close(tp, 0.8f, 0.5f, 0.2f),
                $"LUT golden: the look's curve upside down produces (0.8, 0.5, 0.2) (got {turnedPx})");
        }
        finally
        {
            RustHost.cxrs_color_do(RustHost.ColorFollowNone, 0);
            RustHost.cxrs_alloy_lut_release(vk.Handle, RustHost.LutLaneCheck);
            foreach (LutCube? c in new[] { idCube, swapCube, stripCube, haldCube, domCube })
                if (c != null) RustHost.cxrs_alloy_lut_drop(c.Id);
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
