using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU golden for the OIT composite as the frame records it (<c>cx_alloy::oit</c>): the weighted pair seeded to one
/// layer, then the production record over the colour pass's scene colour, read back. The fused compute stage (nothing
/// sat the pair out), the graphics pass (a batch sat it out) and either of them blending in display space each land
/// the analytic weighted mean <c>c * (1 - reveal) + bg * reveal</c>; a pixel the pair left whole, and a frame whose
/// pair drew nothing, keep the background.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>Odd past a group, so the fused stage's last row and column of groups are partial.</summary>
    private const int OitCompSide = 37;

    private static void OitCompositeSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        BufferId rb = vk.CreateBuffer(new BufferDesc(OitCompSide * OitCompSide * 8L, BufferUse.CopyDst | BufferUse.CopySrc,
                                                     MemoryKind.Device, "golden oit composite read"));
        if (rb.IsNull || !AlloyRenderer.VkOitFixture(vk, OitCompSide, OitCompSide, log, out _, out _, out _))
        {
            check.Expect(false, "GpuGolden: the OIT composite's pair, programs or scene colour were refused (logged above)");
            vk.Destroy(rb);
            return;
        }
        try
        {
            // one layer of colour (0.4, 0.2, 0.1) at weight 1.5, a quarter of the background showing through
            var bg = new Vector4(0.1f, 0.5f, 0.9f, 1f);
            var accum = new Vector4(0.6f, 0.3f, 0.15f, 1.5f);
            const float reveal = 0.25f;
            Vector3 c = new Vector3(accum.X, accum.Y, accum.Z) / accum.W;
            Vector3 linear = c * (1f - reveal) + new Vector3(bg.X, bg.Y, bg.Z) * reveal;
            float g = AlloyLights.SrgbGamma;
            var shown = new Vector3(MathF.Pow(bg.X, 1f / g), MathF.Pow(bg.Y, 1f / g), MathF.Pow(bg.Z, 1f / g));
            Vector3 mixed = c * (1f - reveal) + shown * reveal;
            var display = new Vector3(MathF.Pow(mixed.X, g), MathF.Pow(mixed.Y, g), MathF.Pow(mixed.Z, g));
            var whole = new Vector3(bg.X, bg.Y, bg.Z);

            OitCompositeCase(vk, check, log, rb, bg, accum, reveal, drew: true, oitOut: 0, oitDisp: false, linear, "fused");
            OitCompositeCase(vk, check, log, rb, bg, accum, reveal, drew: true, oitOut: 1, oitDisp: false, linear, "graphics");
            OitCompositeCase(vk, check, log, rb, bg, accum, reveal, drew: true, oitOut: 0, oitDisp: true, display, "fused display");
            OitCompositeCase(vk, check, log, rb, bg, accum, reveal, drew: true, oitOut: 1, oitDisp: true, display, "graphics display");
            OitCompositeCase(vk, check, log, rb, bg, accum, 1f, drew: true, oitOut: 0, oitDisp: false, whole, "fused uncovered");
            OitCompositeCase(vk, check, log, rb, bg, accum, 1f, drew: true, oitOut: 1, oitDisp: false, whole, "graphics uncovered");
            OitCompositeCase(vk, check, log, rb, bg, accum, reveal, drew: false, oitOut: 0, oitDisp: false, whole, "nothing drew");
        }
        finally { vk.Destroy(rb); }
    }

    /// <summary>Seed the scene colour to <paramref name="bg"/> and the pair to one layer, record the composite as the
    /// frame does, and expect every probed pixel at <paramref name="want"/>. The graphics pass in display space leaves the
    /// scene colour there for the batches that sat out, and the frame takes it back after them.</summary>
    private static void OitCompositeCase(VkBackend vk, Checker check, ExtenderLog log, BufferId rb, Vector4 bg, Vector4 accumAt,
                                         float revealAt, bool drew, int oitOut, bool oitDisp, Vector3 want, string label)
    {
        const int side = OitCompSide;
        vk.EndAliasFrame();
        if (!AlloyRenderer.VkOitFixture(vk, side, side, log, out ImageId accum, out ImageId reveal, out ImageId hdr))
        {
            check.Expect(false, $"GpuGolden: oit composite {label}, the pair was refused (logged above)");
            return;
        }
        var cl = new CommandList($"golden oit composite {label}", 1 << 14, log);
        PostChainVk.BeginFrame();
        // the frame asks for display space only once its bracket is armed
        if (oitDisp) check.Expect(AlloyRenderer.VkHdrSpaceReady(vk, log), $"GpuGolden: oit composite {label}, the display bracket arms");
        ReadOnlySpan<ColorAttachment> seed =
        [
            new(hdr, 0, 0, LoadOp.Clear, StoreOp.Store, bg),
            new(accum, 0, 0, LoadOp.Clear, StoreOp.Store, accumAt),
            new(reveal, 0, 0, LoadOp.Clear, StoreOp.Store, new Vector4(revealAt, 0f, 0f, 0f)),
        ];
        cl.BeginRenderPass(new RenderPassDesc(seed));
        cl.EndRenderPass();
        bool recorded = AlloyRenderer.VkOitFixtureResolve(vk, cl, side, side, drew, oitOut, oitDisp, log,
                                                          out bool disp, out bool hdrDisplayed);
        check.Expect(recorded, $"GpuGolden: oit composite {label} records");
        bool shown = oitDisp && oitOut > 0;
        check.Expect(disp == shown && hdrDisplayed == shown,
                     $"GpuGolden: oit composite {label} leaves the scene colour {(shown ? "in display space" : "linear")} for the hosted batches (disp {disp}, step {hdrDisplayed})");
        if (disp) AlloyRenderer.VkHdrSpaceDispatch(vk, cl, hdr, side, side, toDisplay: false);
        if (!recorded || !vk.Submit(cl) || PostRead(vk, log, hdr, side, side, 8, rb) is not { } bytes)
        {
            check.Expect(false, $"GpuGolden: oit composite {label}, the record or its readback was refused (logged above)");
            return;
        }
        ReadOnlySpan<(int X, int Y)> probes = [(0, 0), (side / 2, side / 2), (side - 1, 0), (0, side - 1), (side - 1, side - 1)];
        foreach ((int x, int y) in probes)
        {
            int at = (y * side + x) * 8;
            var got = new Vector3((float)BitConverter.ToHalf(bytes, at), (float)BitConverter.ToHalf(bytes, at + 2),
                                  (float)BitConverter.ToHalf(bytes, at + 4));
            check.Expect(Vector3.Distance(got, want) < 3e-3f,
                         $"GpuGolden: oit composite {label} at ({x},{y}) is {got}, want {want}");
        }
    }
}
