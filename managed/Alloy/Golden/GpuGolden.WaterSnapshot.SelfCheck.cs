using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The water snapshot (<see cref="AlloyRenderer.VkWaterFixture"/>): the scene colour and depth copied into the pair as
/// the live frame copies them, then texel-fetched as the water stages read them. Every texel of the pair must hold
/// the scene's at that texel: both halves for the class's snapshot, the depth alone (the colour left as it was) for a
/// drip frame's, and a pair made again at a new size. Oracle: the drawn pattern, each texel's own place.
/// </summary>
internal static partial class GpuGolden
{
    private static void WaterSnapshotSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given a scene whose colour and depth hold each texel's own place
        // When the water snapshot copies it (both halves; then, over a second pattern, the depth alone; then at a new size)
        // Then each copy holds the scene's texel at every texel, and a half not asked for keeps what it held
        var first = new AlloyRenderer.WaterFixturePattern(0.25f, 0.25f);
        var second = new AlloyRenderer.WaterFixturePattern(0.75f, 0.125f);
        var third = new AlloyRenderer.WaterFixturePattern(0.5f, 0.375f);
        var got = AlloyRenderer.VkWaterFixture(vk, log, 8, 16, first, second, third, out string why);
        check.Expect(got != null, $"water snapshot golden: the fixture recorded ({why})");
        if (got is not { } r) return;
        int bad = WaterSnapshotMisses(r.Both, first, first) + WaterSnapshotMisses(r.DepthOnly, first, second)
                + WaterSnapshotMisses(r.Resized, third, third);
        ulong hash = 14695981039346656037UL;
        foreach (AlloyRenderer.WaterFixtureRead f in (ReadOnlySpan<AlloyRenderer.WaterFixtureRead>)[r.Both, r.DepthOnly, r.Resized])
            foreach (Half h in f.Texels)
                hash = (hash ^ BitConverter.HalfToUInt16Bits(h)) * 1099511628211UL;
        log.Always($"GpuGolden: water snapshot {hash:x16}, {bad} texels off");
        check.Expect(WaterSnapshotMisses(r.Both, first, first) == 0, "water snapshot golden: both halves hold the scene");
        check.Expect(WaterSnapshotMisses(r.DepthOnly, first, second) == 0,
            "water snapshot golden: a depth-only snapshot copies the depth and leaves the colour copy as it was");
        check.Expect(WaterSnapshotMisses(r.Resized, third, third) == 0, "water snapshot golden: the pair made again at a new size holds the scene");
    }

    /// <summary>Texels of <paramref name="f"/> that differ from the colour of <paramref name="col"/> and the depth of
    /// <paramref name="dep"/>.</summary>
    private static int WaterSnapshotMisses(AlloyRenderer.WaterFixtureRead f, AlloyRenderer.WaterFixturePattern col,
                                           AlloyRenderer.WaterFixturePattern dep)
    {
        int n = f.Side, bad = 0;
        for (int y = 0; y < n; y++)
            for (int x = 0; x < n; x++)
            {
                float qx = (x + 0.5f) / n, qy = (y + 0.5f) / n;
                int at = (y * n + x) * 4;
                if (MathF.Abs((float)f.Texels[at] - qx) > 1e-3f || MathF.Abs((float)f.Texels[at + 1] - qy) > 1e-3f
                    || MathF.Abs((float)f.Texels[at + 2] - (qx * 0.5f + dep.DepthBias)) > 1e-3f
                    || MathF.Abs((float)f.Texels[at + 3] - col.Blue) > 1e-3f)
                    bad++;
            }
        return bad;
    }
}
