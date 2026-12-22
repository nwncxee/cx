using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU golden for the hosted chain's stage (<c>fbpost</c>, <c>cx_alloy::stack::hosted</c>): a program loaded into the
/// chain's stack slot and recorded by the frame's own Rust path (<see cref="PostStack.DrawGoldenVk"/>) reads the
/// engine's terms under the engine's names, each with its own lanes, and a term the frame could not read stays zero.
/// Oracle: the hand-set terms below and the hand-written fragment stage, which puts four of them in the four channels.
/// </summary>
internal static partial class GpuGolden
{
    private const int FbHostW = 64, FbHostH = 32;

    /// <summary>R: <c>scriptableFloat1</c>; G: <c>clipParams.z</c>; B: the source's green scaled by half of
    /// <c>pixelParams.z</c>; A: a quarter of <c>targetShape</c> plus <c>uFogColor.w</c>.</summary>
    private const string FbHostFs = """
        #version 460 core
        in vec2 vUV;
        out vec4 frag;
        uniform sampler2D uSrc;
        uniform float uDither;
        uniform float scriptableFloat1;
        uniform int targetShape;
        uniform vec3 clipParams;
        uniform vec3 pixelParams;
        uniform vec4 uFogColor;
        void main()
        {
            frag = vec4(scriptableFloat1, clipParams.z, texture(uSrc, vUV).g * (pixelParams.z * 0.5),
                        float(targetShape) * 0.25 + uFogColor.w + uDither);
        }
        """;

    private static unsafe void FbPostHostedSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        if (!PostChainVk.Ensure(vk, log))
        {
            check.Expect(false, "FbPost hosted golden: PostChainVk.Ensure refused (logged above)");
            return;
        }
        bool loaded = PostChainVk.LoadReflected(vk, RustHost.PassStack, PostStack.FbPostSlot,
                                                new(PostChain.FullscreenVs, FbHostFs, "golden fbpost"), last: true, log) == 0;
        ImageId src = PostImage(vk, Format.Rgba8, FbHostW, FbHostH, ImageUse.Sampled | ImageUse.CopyDst, "golden fbpost src");
        ImageId into = PostImage(vk, Format.Rgba8, FbHostW, FbHostH, ImageUse.ColorTarget | ImageUse.CopySrc, "golden fbpost out");
        BufferId rb = vk.CreateBuffer(new BufferDesc(FbHostW * FbHostH * 4, BufferUse.CopyDst | BufferUse.CopySrc,
                                                     MemoryKind.Device, "golden fbpost read"));
        try
        {
            bool made = loaded && !src.IsNull && !into.IsNull && !rb.IsNull;
            check.Expect(made, "FbPost hosted golden: program or targets were refused (logged above)");
            if (!made) return;
            var srcPx = new uint[FbHostW * FbHostH];
            Array.Fill(srcPx, 0xFF00_6600u);   // green 102 (0.4), alpha 255
            if (!vk.Upload(src, 0, 0, MemoryMarshal.AsBytes(srcPx.AsSpan())))
            {
                check.Expect(false, "FbPost hosted golden: fixture upload failed");
                return;
            }

            byte[]? Draw(uint has)
            {
                RustAlloyHostTerms h = default;
                h.Feat.Has = has;
                h.Feat.ScriptFloat[0] = 0.25f;
                h.Feat.TargetInt[0] = 2;
                h.Feat.FogColor = new Vector4(0.1f, 0.2f, 0.3f, 0.25f);
                h.Feat.Pixel = new Vector3(9f, 9f, 9f);   // the feature terms' own pixel triple: another name, never read here
                h.PixelParams = new Vector3(1f / FbHostW, 1f / FbHostH, (float)FbHostW / FbHostH);
                h.Clip = new Vector3(1f, 4f, 1f - 1f / 4f);
                h.View = h.ViewInv = Matrix4x4.Identity;
                var cl = new CommandList("golden fbpost", 1 << 13, log);
                PostChainVk.BeginFrame();
                RustAlloyStageFrame f = default;
                f.Slot = PostStack.FbPostSlot;
                f.Images = PostChainVk.PostImages(new PostChainVk.Inputs(src));
                bool drew = PostStack.DrawGoldenVk(vk, cl, ref f, &h, into, Format.Rgba8, new Rect(0, 0, FbHostW, FbHostH), log);
                return drew && vk.Submit(cl) ? PostRead(vk, log, into, FbHostW, FbHostH, 4, rb) : null;
            }

            void Expect(byte[]? img, string what, float r, float g, float b, float a)
            {
                check.Expect(img != null, $"FbPost hosted golden ({what}): drew and read back");
                if (img == null) return;
                foreach ((int x, int y) in new[] { (1, 1), (FbHostW / 2, FbHostH / 2), (FbHostW - 2, FbHostH - 2) })
                {
                    int at = (y * FbHostW + x) * 4;
                    float pr = img[at] / 255f, pg = img[at + 1] / 255f, pb = img[at + 2] / 255f, pa = img[at + 3] / 255f;
                    check.Expect(MathF.Abs(pr - r) <= 2f / 255f && MathF.Abs(pg - g) <= 2f / 255f
                              && MathF.Abs(pb - b) <= 2f / 255f && MathF.Abs(pa - a) <= 2f / 255f,
                        FormattableString.Invariant(
                            $"FbPost hosted golden ({what}) at ({x},{y}): ({pr:F3},{pg:F3},{pb:F3},{pa:F3}), expected ({r:F3},{g:F3},{b:F3},{a:F3})"));
                }
            }

            // every term read: the scriptable, the clip and pixel triples, the target shape and the fog colour
            Expect(Draw(RustHost.FeatHasScript | RustHost.FeatHasTarget), "all terms", 0.25f, 0.75f, 0.4f, 0.75f);
            // the frame could read neither the scriptables nor the target shape: both stay zero, the rest are written
            Expect(Draw(0), "no scriptables or target", 0f, 0.75f, 0.4f, 0.25f);
            log.Info("GpuGolden: the hosted chain's stage reads its terms by name through the Rust stack record");
        }
        finally
        {
            RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassStack);
            vk.Destroy(rb);
            vk.Destroy(into);
            vk.Destroy(src);
        }
    }
}
