using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU golden for the screen-space reflections' run as the frame records it (<c>cx_alloy::ssr</c>): the pass armed,
/// its dry scan begun, the mirror's draw cleared in place of its batches, then the pyramid, both chains, the trace, the
/// resolve and the temporal pass over the scene colour, read back. Under an identity camera with the scene depth on
/// the mirror plane, a flat, smooth record at full weight takes the mirror's colour whole (the plane answers over the
/// screen and the probe), so the temporal pass adds exactly that colour; a record with no weight adds nothing.
/// Oracle: <c>cx_ssrres_f</c>'s plane-over-screen-over-probe mix and <c>CxSsrGate</c>, worked by hand.
/// </summary>
internal static partial class GpuGolden
{
    private const int SsrW = 32, SsrH = 16;

    /// <summary>The planes and the depth the scene holds: 1 / view depth there is (0.5 + 0.5 x 1.5) / (0.5 x 2) = 1.25,
    /// so a record that belongs there holds the view depth 0.8; the identity camera puts the surface at world z 0.5.</summary>
    private const float SsrNear = 0.5f, SsrFar = 2f, SsrDepth = 0.5f, SsrViewZ = 0.8f;

    private static void SsrRecordSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        BufferId rb = vk.CreateBuffer(new BufferDesc(SsrW * SsrH * 8L, BufferUse.CopyDst | BufferUse.CopySrc,
                                                     MemoryKind.Device, "golden ssr record read"));
        if (rb.IsNull)
        {
            check.Expect(false, "GpuGolden: the reflections' readback was refused (logged above)");
            return;
        }
        try
        {
            var bg = new Vector4(0.1f, 0.5f, 0.9f, 1f);
            var mirror = new Vector4(0.25f, 0.125f, 0.5f, 1f);
            // octahedral (0, 0) is the world's +z: flat ground; roughness 0 sits under any cap
            var flat = new Vector4(0f, 0f, 0f, SsrViewZ);
            var whole = new Vector3(bg.X, bg.Y, bg.Z);
            SsrRecordCase(vk, check, log, rb, bg, flat, Vector4.One, mirror, whole + new Vector3(mirror.X, mirror.Y, mirror.Z), "mirrored");
            SsrRecordCase(vk, check, log, rb, bg, flat, Vector4.Zero, mirror, whole, "weightless");
        }
        finally { vk.Destroy(rb); }
    }

    /// <summary>Seed the scene colour to <paramref name="bg"/> and its depth to the plane, record the run over the record
    /// pair <paramref name="recN"/>, <paramref name="recW"/> and the mirror's <paramref name="mirror"/>, and expect
    /// <paramref name="want"/> at every probed texel.</summary>
    private static void SsrRecordCase(VkBackend vk, Checker check, ExtenderLog log, BufferId rb, Vector4 bg, Vector4 recN,
                                      Vector4 recW, Vector4 mirror, Vector3 want, string label)
    {
        vk.EndAliasFrame();
        if (!AlloyRenderer.VkSsrFixture(vk, SsrW, SsrH, log, out ImageId hdr, out ImageId depth))
        {
            check.Expect(false, $"GpuGolden: ssr record {label}, the pass or the scene targets were refused (logged above)");
            return;
        }
        var cl = new CommandList($"golden ssr record {label}", 1 << 14, log);
        PostChainVk.BeginFrame();
        ReadOnlySpan<ColorAttachment> scene = [new(hdr, 0, 0, LoadOp.Clear, StoreOp.Store, bg)];
        cl.BeginRenderPass(new RenderPassDesc(scene, new DepthAttachment(depth, 0, 0, LoadOp.Clear, StoreOp.Store, SsrDepth)));
        cl.EndRenderPass();
        bool recorded = AlloyRenderer.VkSsrFixtureRun(vk, cl, SsrW, SsrH, recN, recW, mirror, SsrNear, SsrFar, SsrDepth);
        check.Expect(recorded, $"GpuGolden: ssr record {label} records");
        if (!recorded || !vk.Submit(cl) || PostRead(vk, log, hdr, SsrW, SsrH, 8, rb) is not { } bytes)
        {
            check.Expect(false, $"GpuGolden: ssr record {label}, the record or its readback was refused (logged above)");
            return;
        }
        ReadOnlySpan<(int X, int Y)> probes = [(0, 0), (SsrW - 1, SsrH - 1), (SsrW / 2, SsrH / 2), (5, SsrH - 3), (SsrW - 7, 2)];
        foreach ((int x, int y) in probes)
        {
            int at = (y * SsrW + x) * 8;
            var got = new Vector3((float)BitConverter.ToHalf(bytes, at), (float)BitConverter.ToHalf(bytes, at + 2),
                                  (float)BitConverter.ToHalf(bytes, at + 4));
            check.Expect(Vector3.Distance(got, want) < 3e-3f, $"GpuGolden: ssr record {label} at ({x},{y}) is {got}, want {want}");
        }
        log.Info($"GpuGolden: ssr record {label}, {probes.Length} texels");
    }
}
