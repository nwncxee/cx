using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using Vortice.ShaderCompiler;

namespace CX.Alloy;

/// <summary>
/// Display-space blending bracket and fallback light-record isolation: verifies that <c>cx_hdrspace_cs</c> around
/// hardware <c>(SrcAlpha, OneMinusSrcAlpha)</c> blending on <see cref="Format.Rgba16F"/> matches vanilla's
/// display-space compositing for dark-over-light, light-over-dark, and stacked layers while preserving HDR &gt; 1
/// and alpha on untouched pixels, and that <c>uLightRec</c> is narrowed to fallback ground decals only.
/// Oracle: hand-worked gamma-2.2 display-space compositing equations.
/// </summary>
internal static partial class GpuGolden
{
    [StructLayout(LayoutKind.Sequential)]
    private struct DisplayBlendLayerPush { public Vector4 Color; }

    private const string DisplayBlendFs =
        "#version 460 core\n"
      + "layout(push_constant) uniform CxDispTest { vec4 uColor; };\n"
      + "layout(location = 0) out vec4 o;\n"
      + "void main() { o = uColor; }\n";

    /// <summary>Off-device checks for fallback light-record batch gating and HDR-bracket workgroup sizing.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static void DisplayBlendLogicSelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.DisplayBlendLogicSelfCheck");
        // Only a fallback plain-lit ground decal in the blended range may reuse uLightRec.
        check.Expect(AlloyRenderer.BatchUsesLightRec(fallbackDecalRecord: true, blend: true, decal: true, content: false, inBlendedRange: true),
                     "fallback plain-lit ground decal in blended range may sample uLightRec");
        check.Expect(!AlloyRenderer.BatchUsesLightRec(fallbackDecalRecord: true, blend: true, decal: false, content: true, inBlendedRange: true),
                     "hosted content hair must evaluate its own lighting, never uLightRec");
        check.Expect(!AlloyRenderer.BatchUsesLightRec(fallbackDecalRecord: true, blend: true, decal: true, content: true, inBlendedRange: true),
                     "a hosted content shader never borrows uLightRec even if flagged decal");
        check.Expect(!AlloyRenderer.BatchUsesLightRec(fallbackDecalRecord: true, blend: true, decal: false, content: false, inBlendedRange: true),
                     "an independent plain transparent mesh near an opaque surface must not inherit uLightRec");
        check.Expect(!AlloyRenderer.BatchUsesLightRec(fallbackDecalRecord: false, blend: true, decal: true, content: false, inBlendedRange: true),
                     "when the decal fold layer is live or lightrec is off, no batch samples uLightRec");
        check.Expect(!AlloyRenderer.BatchUsesLightRec(fallbackDecalRecord: true, blend: false, decal: true, content: false, inBlendedRange: true),
                     "a non-blended G-buffer/solid draw never samples uLightRec");
        check.Expect(!AlloyRenderer.BatchUsesLightRec(fallbackDecalRecord: true, blend: true, decal: true, content: false, inBlendedRange: false),
                     "batches outside the blended range never sample uLightRec");

        check.Expect(AlloyRenderer.VkHdrSpaceGroupFor(1024) == 16 && AlloyRenderer.VkHdrSpaceGroupFor(256) == 16,
                     "devices seating 256+ invocations pick the 16x16 HDR bracket tile");
        check.Expect(AlloyRenderer.VkHdrSpaceGroupFor(128) == 8,
                     "devices under 256 invocations fall back to the 8x8 HDR bracket tile");
        check.Expect(AlloyRenderer.GlowAlphaCut((byte)AlloyClass.Additive, Issue.AuroraSrcAlpha) == 0f
                     && AlloyRenderer.GlowAlphaCut((byte)AlloyClass.Additive, Issue.AuroraOne) < 0f,
                     "glow pass discards zero-alpha SrcAlpha additive fragments and keeps non-SrcAlpha sources uncut");

        // Verify Lit, LitBlended, and Fullbright expose uDisplayBlend in their translated Vulkan stages, while
        // LitDeferred compiles it out of the G-buffer writer.
        VkProgramText lit = VkPrograms.Text(VkPrograms.Id.Lit, log, embeddedOnly: true);
        VkProgramText litBlended = VkPrograms.Text(VkPrograms.Id.LitBlended, log, embeddedOnly: true);
        VkProgramText litDeferred = VkPrograms.Text(VkPrograms.Id.LitDeferred, log, embeddedOnly: true);
        VkProgramText fullbright = VkPrograms.Text(VkPrograms.Id.Fullbright, log, embeddedOnly: true);
        check.Expect(lit.Error == null && lit.Fs.Contains("if (uDisplayBlend != 0) outC.rgb = CxDisplay(outC.rgb);", StringComparison.Ordinal),
                     "Lit forward stage carries the uDisplayBlend display-space encode");
        check.Expect(litBlended.Error == null && litBlended.Fs.Contains("if (uDisplayBlend != 0) outC.rgb = CxDisplay(outC.rgb);", StringComparison.Ordinal),
                     "LitBlended carries the uDisplayBlend display-space encode");
        check.Expect(litDeferred.Error == null
                     && litDeferred.Fs.Contains("#define CX_DEFERRED 1", StringComparison.Ordinal)
                     && litDeferred.Fs.Contains("#elif !defined(CX_DEFERRED)\n    if (uDisplayBlend != 0) outC.rgb = CxDisplay(outC.rgb);", StringComparison.Ordinal),
                     "LitDeferred guards the uDisplayBlend branch out of the G-buffer writer");
        check.Expect(fullbright.Error == null && fullbright.Fs.Contains("uDisplayBlend", StringComparison.Ordinal),
                     "Fullbright exposes uDisplayBlend in its Vulkan fragment stage");
        log.Info(check.Ok ? "GpuGolden.DisplayBlendLogicSelfCheck: passed" : "GpuGolden.DisplayBlendLogicSelfCheck: FAILED");
    }

    private static void DisplayBlendSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        PipelineId space = AlloyRenderer.VkBuildHdrSpace(vk, out int group);
        byte[]? vsSpv = VulkanToolchain.Compile(BlendVs, "golden disp blend vs", ShaderKind.VertexShader, out string ve);
        byte[]? fsSpv = VulkanToolchain.Compile(DisplayBlendFs, "golden disp blend fs", ShaderKind.FragmentShader, out string fe);
        ShaderId vs = vsSpv == null ? default : vk.CreateShader(ShaderStage.Vertex, vsSpv, "golden disp blend vs");
        ShaderId fs = fsSpv == null ? default : vk.CreateShader(ShaderStage.Fragment, fsSpv, "golden disp blend fs");
        PipelineId draw = !vs.IsNull && !fs.IsNull
            ? BlendPipeline(vk, vs, fs, "golden disp blend", Format.Rgba16F, BlendFactor.SrcAlpha, BlendFactor.OneMinusSrcAlpha)
            : default;
        PipelineId oitDraw = !vs.IsNull && !fs.IsNull
            ? BlendPipeline(vk, vs, fs, "golden disp oit resolve", Format.Rgba16F, BlendFactor.OneMinusSrcAlpha, BlendFactor.SrcAlpha)
            : default;
        if (space.IsNull || draw.IsNull || oitDraw.IsNull)
        {
            check.Expect(false, $"display blend golden refused to build ({(vsSpv == null ? ve : fsSpv == null ? fe : vk.LastFault)})");
            vk.Destroy(space); vk.Destroy(draw); vk.Destroy(oitDraw); vk.Destroy(vs); vk.Destroy(fs);
            return;
        }

        try
        {
            const float gamma = AlloyLights.SrgbGamma;
            static float Enc(float x) => MathF.Pow(MathF.Max(x, 0f), 1f / gamma);
            static float Dec(float x) => MathF.Pow(MathF.Max(x, 0f), gamma);

            // Case 1: Dark hair (display 0.04, 0.02, 0.01; alpha 0.80) over lit skin (linear 0.40, 0.095, 0.012).
            // Hand-worked display blend: 0.80 * src_d + 0.20 * dst_d, decoded back to linear.
            var skinLin = new Vector4(0.40f, 0.095f, 0.012f, 0.75f);
            var darkHair = new Vector4(0.04f, 0.02f, 0.01f, 0.80f);
            Vector4? c1 = RunDisplayBracket(vk, log, space, group, draw, skinLin, [darkHair], "disp dark over skin");
            check.Expect(c1.HasValue, "dark-over-skin display bracket readback succeeded");
            if (c1 is Vector4 r1)
            {
                float wantR = Dec(0.80f * 0.04f + 0.20f * Enc(0.40f));
                float wantG = Dec(0.80f * 0.02f + 0.20f * Enc(0.095f));
                float wantB = Dec(0.80f * 0.01f + 0.20f * Enc(0.012f));
                Near(check, "disp dark-over-skin R", r1.X, wantR, 2e-3);
                Near(check, "disp dark-over-skin G", r1.Y, wantG, 2e-3);
                Near(check, "disp dark-over-skin B", r1.Z, wantB, 2e-3);
            }

            // Case 2: Blonde hair (display 0.80, 0.70, 0.40; alpha 0.50) over dark wall (linear 0.01).
            var darkWall = new Vector4(0.01f, 0.01f, 0.01f, 1.0f);
            var blondeHair = new Vector4(0.80f, 0.70f, 0.40f, 0.50f);
            Vector4? c2 = RunDisplayBracket(vk, log, space, group, draw, darkWall, [blondeHair], "disp light over dark");
            check.Expect(c2.HasValue, "light-over-dark display bracket readback succeeded");
            if (c2 is Vector4 r2)
            {
                float wantR = Dec(0.50f * 0.80f + 0.50f * Enc(0.01f));
                float wantG = Dec(0.50f * 0.70f + 0.50f * Enc(0.01f));
                float wantB = Dec(0.50f * 0.40f + 0.50f * Enc(0.01f));
                Near(check, "disp light-over-dark R", r2.X, wantR, 3e-3);
                Near(check, "disp light-over-dark G", r2.Y, wantG, 3e-3);
                Near(check, "disp light-over-dark B", r2.Z, wantB, 3e-3);
            }

            // Case 3: Two overlapping dark hair cards (alpha 0.70 then 0.60) in one bracketed pass over skin (0.40).
            var card1 = new Vector4(0.03f, 0.03f, 0.03f, 0.70f);
            var card2 = new Vector4(0.03f, 0.03f, 0.03f, 0.60f);
            Vector4? c3 = RunDisplayBracket(vk, log, space, group, draw, new Vector4(0.40f, 0.40f, 0.40f, 1f), [card1, card2], "disp stacked hair");
            check.Expect(c3.HasValue, "stacked-cards display bracket readback succeeded");
            if (c3 is Vector4 r3)
            {
                float d1 = 0.70f * 0.03f + 0.30f * Enc(0.40f);
                float d2 = 0.60f * 0.03f + 0.40f * d1;
                Near(check, "disp stacked-cards R", r3.X, Dec(d2), 2e-3);
            }

            // Case 4: Untouched HDR > 1 pixel round-trips cleanly and preserves alpha without clamping.
            var hdrBg = new Vector4(4.0f, 0.25f, 0.0f, 0.375f);
            Vector4? c4 = RunDisplayBracket(vk, log, space, group, draw, hdrBg, [], "disp hdr roundtrip");
            check.Expect(c4.HasValue, "HDR round-trip bracket readback succeeded");
            if (c4 is Vector4 r4)
            {
                Near(check, "disp hdr roundtrip R (>1)", r4.X, 4.0, 2e-2);
                Near(check, "disp hdr roundtrip G", r4.Y, 0.25, 2e-3);
                Near(check, "disp hdr roundtrip B (0)", r4.Z, 0.0, 1e-5);
                Near(check, "disp hdr roundtrip A", r4.W, 0.375, 1e-3);
            }

            // Case 5: OIT resolve blend (OneMinusSrcAlpha, SrcAlpha) with display-encoded average color and reveal=0.20
            // over lit skin matches the exact same vanilla display-space blend as Case 1.
            var oitDarkHair = new Vector4(0.04f, 0.02f, 0.01f, 0.20f);
            Vector4? c5 = RunDisplayBracket(vk, log, space, group, oitDraw, skinLin, [oitDarkHair], "disp oit resolve");
            check.Expect(c5.HasValue, "OIT resolve display bracket readback succeeded");
            if (c5 is Vector4 r5)
            {
                float wantR = Dec(0.80f * 0.04f + 0.20f * Enc(0.40f));
                float wantG = Dec(0.80f * 0.02f + 0.20f * Enc(0.095f));
                float wantB = Dec(0.80f * 0.01f + 0.20f * Enc(0.012f));
                Near(check, "disp oit resolve R", r5.X, wantR, 2e-3);
                Near(check, "disp oit resolve G", r5.Y, wantG, 2e-3);
                Near(check, "disp oit resolve B", r5.Z, wantB, 2e-3);
            }
            if (c1 is Vector4 l1 && c2 is Vector4 l2 && c3 is Vector4 l3 && c4 is Vector4 l4 && c5 is Vector4 l5)
                log.Info(FormattableString.Invariant(
                    $"GpuGolden: display blend, dark/skin {l1.X:F4}, light/dark {l2.X:F4}, stacked {l3.X:F4}, oit {l5.X:F4}, hdr {l4.X:F3} a={l4.W:F3}"));
        }
        finally
        {
            vk.Destroy(space);
            vk.Destroy(draw);
            vk.Destroy(oitDraw);
            vk.Destroy(vs);
            vk.Destroy(fs);
        }
    }

    private static Vector4? RunDisplayBracket(VkBackend vk, ExtenderLog log, PipelineId space, int group, PipelineId draw,
                                              Vector4 bgLinear, ReadOnlySpan<Vector4> displayLayers, string label)
    {
        const int side = BlendSide;
        const int bpp = 8;
        ImageId hdr = PostImage(vk, Format.Rgba16F, side, side, ImageUse.ColorTarget | ImageUse.Storage | ImageUse.CopySrc, label);
        BufferId rb = vk.CreateBuffer(new BufferDesc(side * side * bpp, BufferUse.CopyDst | BufferUse.CopySrc, MemoryKind.Device, label + " read"));
        Vector4? ans = null;
        if (!hdr.IsNull && !rb.IsNull)
        {
            var cl = new CommandList(label, 1 << 13, log);
            ReadOnlySpan<ColorAttachment> clearAt = [new ColorAttachment(hdr, 0, 0, LoadOp.Clear, StoreOp.Store, bgLinear)];
            cl.BeginRenderPass(new RenderPassDesc(clearAt));
            cl.EndRenderPass();

            AlloyRenderer.VkHdrSpaceDispatch(cl, space, group, hdr, side, side, toDisplay: true);

            if (displayLayers.Length > 0)
            {
                ReadOnlySpan<ColorAttachment> loadAt = [new ColorAttachment(hdr, 0, 0, LoadOp.Load, StoreOp.Store, default)];
                cl.BeginRenderPass(new RenderPassDesc(loadAt));
                cl.SetViewport(0, 0, side, side);
                cl.SetScissor(0, 0, side, side);
                cl.SetPipeline(draw);
                foreach (Vector4 layer in displayLayers)
                {
                    var push = new DisplayBlendLayerPush { Color = layer };
                    cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<DisplayBlendLayerPush>(in push)));
                    cl.Draw(3);
                }
                cl.EndRenderPass();
            }

            AlloyRenderer.VkHdrSpaceDispatch(cl, space, group, hdr, side, side, toDisplay: false);

            if (vk.Submit(cl) && PostRead(vk, log, hdr, side, side, bpp, rb) is { } bytes)
                ans = new Vector4((float)BitConverter.ToHalf(bytes, 0), (float)BitConverter.ToHalf(bytes, 2),
                                  (float)BitConverter.ToHalf(bytes, 4), (float)BitConverter.ToHalf(bytes, 6));
        }
        vk.Destroy(rb);
        vk.Destroy(hdr);
        return ans;
    }
}
