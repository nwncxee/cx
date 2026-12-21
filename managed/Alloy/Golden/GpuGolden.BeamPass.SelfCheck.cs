using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The light shafts through the world pass's beams kind (<see cref="AlloyRenderer.VkBeamFixture"/>): four volumes of one
/// arena quad, each a direct indexed batch with its own loose block, drawn by the beam program over a scene depth
/// cleared to a quarter. Across the band they cover, the scene colour must show one shaft added by its alpha, two shafts
/// added twice where the lit faces overlap, and nothing where a back face is pushed down to the clip plane or a lit face
/// sits behind the scene depth by its minimum offset; the mask each shaft's share stacked; the depth never written. Above
/// the band nothing is touched. Every target matched the C# beam recording (its side list, a pipeline per arena format)
/// bit for bit before the shafts stopped recording through it.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>One column run of the fixture's band: what the HDR target's word (red lowest) and the mask hold there.</summary>
    private readonly record struct BeamPassRun(int X0, int X1, string What, ulong Hdr, byte React);

    private static readonly BeamPassRun[] BeamPassRuns =
    [
        new(0, 8, "the first lit face alone", 0x3400_3800_3000_3400UL, 229),
        new(8, 16, "the two lit faces overlapping", 0x3800_3c00_3400_3800UL, 252),
        new(16, 24, "the second lit face alone", 0x3400_3800_3000_3400UL, 229),
        new(24, 28, "the back face pushed down behind the scene depth", 0UL, 0),
        new(28, 32, "the lit face offset behind the scene depth", 0UL, 0),
    ];

    private static void BeamPassSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given sunlight falling through windows, some of them behind a wall
        // When Alloy draws the light shafts
        // Then they add over the scene and its mask as they did when the extender recorded them in C#
        AlloyRenderer.BeamFixtureFrame? f = AlloyRenderer.VkBeamFixture(vk, log, out string why);
        check.Expect(f != null, $"beam golden: the fixture recorded through the world pass ({why})");
        if (f == null) return;
        const int side = AlloyRenderer.BeamFixtureSide;
        foreach (BeamPassRun r in BeamPassRuns)
        {
            int bad = 0;
            string first = "";
            for (int y = side / 4 + 1; y < side * 3 / 4 - 1; y++)
                for (int x = r.X0; x < r.X1; x++)
                {
                    int i = y * side + x;
                    if (f.Hdr[i] == r.Hdr && f.React[i] == r.React) continue;
                    if (bad++ == 0) first = $"({x}, {y}): hdr {f.Hdr[i]:x16}, reactive {f.React[i]}";
                }
            check.Expect(bad == 0, $"beam golden: {bad} pixels of {r.What} are wrong, first {first}; want hdr {r.Hdr:x16}, reactive {r.React}");
        }
        int touched = 0, deep = 0;
        for (int i = 0; i < side * side; i++)
        {
            if (f.Depth[i] != AlloyRenderer.BeamFixtureDepth) deep++;
            if (i < side * (side / 4 - 1) && (f.Hdr[i] != 0 || f.React[i] != 0)) touched++;
        }
        check.Expect(deep == 0, $"beam golden: {deep} pixels of the scene depth were written");
        check.Expect(touched == 0, $"beam golden: {touched} pixels above the band were drawn");
    }
}
