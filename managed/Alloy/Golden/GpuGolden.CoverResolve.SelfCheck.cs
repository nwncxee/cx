using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// GPU golden for the alpha-to-coverage layer's run as the frame records it (<c>cx_alloy::cover</c>): the pair armed
/// at 4x, the reads and the depth seed recorded ahead of and inside a pair's pass that clears the colour in place of
/// the tail's draws, then the resolve over the scene colour, read back. A covered rect lands its colour inside the
/// scissor and nowhere else; a pair that took no seed holds the far plane, so the resolve's nearer-or-equal test
/// keeps the background; an uncovered pair discards and keeps it too.
/// </summary>
internal static partial class GpuGolden
{
    private const int CoverW = 24, CoverH = 8;

    private static void CoverResolveSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        BufferId rb = vk.CreateBuffer(new BufferDesc(CoverW * CoverH * 8L, BufferUse.CopyDst | BufferUse.CopySrc,
                                                     MemoryKind.Device, "golden cover resolve read"));
        if (rb.IsNull)
        {
            check.Expect(false, "GpuGolden: the coverage layer's readback was refused (logged above)");
            return;
        }
        try
        {
            var bg = new Vector4(0.1f, 0.5f, 0.9f, 1f);
            var colour = new Vector4(0.6f, 0.3f, 0.15f, 1f);
            var rect = new Rect(5, 2, 10, 4);
            var c = new Vector3(colour.X, colour.Y, colour.Z);
            var whole = new Vector3(bg.X, bg.Y, bg.Z);
            CoverResolveCase(vk, check, log, rb, bg, rect, colour, seed: true, c, whole, "covered");
            CoverResolveCase(vk, check, log, rb, bg, rect, colour, seed: false, whole, whole, "unseeded");
            CoverResolveCase(vk, check, log, rb, bg, rect, Vector4.Zero, seed: true, whole, whole, "uncovered");
        }
        finally { vk.Destroy(rb); }
    }

    /// <summary>Seed the scene colour to <paramref name="bg"/> and its depth nearer than the far plane, record the run
    /// over <paramref name="rect"/> with the pair cleared to <paramref name="covered"/>, and expect
    /// <paramref name="inside"/> within the rect and <paramref name="outside"/> beyond it.</summary>
    private static void CoverResolveCase(VkBackend vk, Checker check, ExtenderLog log, BufferId rb, Vector4 bg, Rect rect,
                                         Vector4 covered, bool seed, Vector3 inside, Vector3 outside, string label)
    {
        vk.EndAliasFrame();
        if (!AlloyRenderer.VkCoverFixture(vk, CoverW, CoverH, 4, log, out ImageId hdr, out ImageId depth))
        {
            check.Expect(false, $"GpuGolden: cover resolve {label}, the layer or the scene targets were refused (logged above)");
            return;
        }
        var cl = new CommandList($"golden cover resolve {label}", 1 << 14, log);
        PostChainVk.BeginFrame();
        ReadOnlySpan<ColorAttachment> scene = [new(hdr, 0, 0, LoadOp.Clear, StoreOp.Store, bg)];
        cl.BeginRenderPass(new RenderPassDesc(scene, new DepthAttachment(depth, 0, 0, LoadOp.Clear, StoreOp.Store, 0.75f)));
        cl.EndRenderPass();
        bool recorded = AlloyRenderer.VkCoverFixtureRun(cl, CoverW, CoverH, rect, covered, seed);
        check.Expect(recorded, $"GpuGolden: cover resolve {label} records");
        if (!recorded || !vk.Submit(cl) || PostRead(vk, log, hdr, CoverW, CoverH, 8, rb) is not { } bytes)
        {
            check.Expect(false, $"GpuGolden: cover resolve {label}, the record or its readback was refused (logged above)");
            return;
        }
        ReadOnlySpan<(int X, int Y)> probes =
        [
            (rect.X, rect.Y), (rect.X + rect.W - 1, rect.Y + rect.H - 1), (rect.X + rect.W / 2, rect.Y + 1),
            (rect.X - 1, rect.Y), (rect.X + rect.W, rect.Y + 1), (rect.X, rect.Y - 1), (rect.X + 2, rect.Y + rect.H),
            (0, 0), (CoverW - 1, CoverH - 1),
        ];
        foreach ((int x, int y) in probes)
        {
            bool within = x >= rect.X && x < rect.X + rect.W && y >= rect.Y && y < rect.Y + rect.H;
            Vector3 want = within ? inside : outside;
            int at = (y * CoverW + x) * 8;
            var got = new Vector3((float)BitConverter.ToHalf(bytes, at), (float)BitConverter.ToHalf(bytes, at + 2),
                                  (float)BitConverter.ToHalf(bytes, at + 4));
            check.Expect(Vector3.Distance(got, want) < 3e-3f, $"GpuGolden: cover resolve {label} at ({x},{y}) is {got}, want {want}");
        }
    }
}
