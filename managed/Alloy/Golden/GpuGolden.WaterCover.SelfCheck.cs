using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The water cover (<see cref="AlloyRenderer.VkWaterCoverFixture"/>): water planes stamped into one layer of a GL-depth
/// cover array through the world pass, as the frame stamps the static water into the freshly baked cover layer. The
/// stamped layer must hold each plane's GL window depth wherever it is nearer than what the layer held, whichever face
/// the view sees, and the other layer must keep its clear. Oracle: a top-down orthographic view's window depth is the
/// plane's distance from the eye, near to far, as 0 to 1.
/// </summary>
internal static partial class GpuGolden
{
    private static void WaterCoverSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given two water planes, the nearer turned away from the view, and a cover array whose layers hold their own clears
        // When the water cover stamps them into one layer, twice (the second over built pipelines)
        // Then that layer holds the nearest of the planes and its clear at every texel, and the other layer its clear
        var got = AlloyRenderer.VkWaterCoverFixture(vk, log, out string why);
        check.Expect(got != null, $"water cover golden: the fixture recorded ({why})");
        if (got is not { } frames) return;
        AlloyRenderer.WaterCoverFixtureFrame f = frames[^1];
        int n = AlloyRenderer.WaterCoverFixtureSide;
        int[] bad = new int[2];
        ulong hash = 14695981039346656037UL;
        for (int l = 0; l < 2; l++)
            for (int i = 0; i < n * n; i++)
            {
                // row-major: the column alone sets a texel's plane
                float d = f.Layers[l][i];
                hash = (hash ^ BitConverter.SingleToUInt32Bits(d)) * 1099511628211UL;
                if (MathF.Abs(d - WaterCoverExpected(l, i % n)) > 1e-5f) bad[l]++;
            }
        log.Always($"GpuGolden: water cover {hash:x16}, {bad[0] + bad[1]} texels off");
        check.Expect(bad[AlloyRenderer.WaterCoverFixtureLayer] == 0,
            "water cover golden: the stamped layer holds the nearest plane's GL depth, faced or not, over its clear");
        check.Expect(bad[1 - AlloyRenderer.WaterCoverFixtureLayer] == 0, "water cover golden: the other layer keeps its clear");
        bool same = true;
        for (int l = 0; l < 2; l++) same &= frames[0].Layers[l].AsSpan().SequenceEqual(f.Layers[l]);
        check.Expect(same, "water cover golden: the second recording, over built pipelines, matches the first");
    }

    /// <summary>Layer <paramref name="l"/>'s depth at column <paramref name="x"/>: the nearest plane over the texel's
    /// centre that passes the layer's clear, or the clear.</summary>
    private static float WaterCoverExpected(int l, int x)
    {
        float clear = AlloyRenderer.WaterCoverFixtureClear[l];
        if (l != AlloyRenderer.WaterCoverFixtureLayer) return clear;
        int n = AlloyRenderer.WaterCoverFixtureSide;
        float wx = x + 0.5f - n * 0.5f, best = clear;
        foreach ((float x0, float x1, float z) in AlloyRenderer.WaterCoverFixturePlan)
        {
            if (wx < MathF.Min(x0, x1) || wx > MathF.Max(x0, x1)) continue;
            float d = (AlloyRenderer.WaterCoverFixtureEye - z - AlloyRenderer.WaterCoverFixtureNear)
                    / (AlloyRenderer.WaterCoverFixtureFar - AlloyRenderer.WaterCoverFixtureNear);
            best = MathF.Min(best, d);
        }
        return best;
    }
}
