using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The grass's draws through the world pass's grass kinds (<see cref="AlloyRenderer.VkGrassFixture"/>): two blade strips
/// and two half-transparent cards, each a plain batch reading its own command. Across the band they cover, the colour
/// pass must show each blade's colour, the nearer card's fringe over its prepassed core where the cards overlap and
/// the farther one's elsewhere, and the scene depth the blades and the prepass wrote; the cascade layer the nearest
/// clamped GL depth of the four; the velocity target the colour of whichever quad the scene depth kept. Above the band
/// nothing is touched. Every target of an earlier layout of the fixture (the first blade on the cleared depth, the
/// second card behind it) matched the C# grass recording (its side list, a pipeline per state) bit for bit before the
/// grass stopped recording through it.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>One column run of the fixture's band: what each target must hold there. HDR and velocity are the
    /// targets' half-float words, red lowest.</summary>
    private readonly record struct GrassPassRun(int X0, int X1, string What, ulong Hdr, float Depth, float Cast, uint Vel);

    private static readonly GrassPassRun[] GrassPassRuns =
    [
        new(0, 8, "the first blade", 0x3c00_0000_0000_3c00UL, 0.1f, 0.1f, 0x0000_3c00u),
        new(8, 16, "the second blade", 0x3c00_0000_3c00_0000UL, 0.2f, 0.2f, 0x3c00_0000u),
        new(16, 20, "the far card alone", 0x3400_3800_0000_0000UL, 0.4f, 0.4f, 0u),
        new(20, 28, "the near card over the far one", 0x3400_0000_3800_3800UL, 0.6f, 0.4f, 0x3c00_3c00u),
        new(28, 32, "the near card alone", 0x3400_0000_3800_3800UL, 0.6f, 0.6f, 0x3c00_3c00u),
    ];

    private static void GrassPassSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given a meadow of grass blades and cards under the sun
        // When Alloy draws the grass, casts it into the sun cascades and writes its motion
        // Then the grass looks, shadows and moves as it did when the extender recorded it in C#
        AlloyRenderer.GrassFixtureFrame? f = AlloyRenderer.VkGrassFixture(vk, log, out string why);
        check.Expect(f != null, $"grass golden: the fixture recorded through the world pass ({why})");
        if (f == null) return;
        const int side = AlloyRenderer.GrassFixtureSide;
        foreach (GrassPassRun r in GrassPassRuns)
        {
            int bad = 0;
            string first = "";
            for (int y = side / 4 + 1; y < side * 3 / 4 - 1; y++)
                for (int x = r.X0; x < r.X1; x++)
                {
                    int i = y * side + x;
                    if (f.Hdr[i] == r.Hdr && MathF.Abs(f.Depth[i] - r.Depth) < 1e-6f && MathF.Abs(f.Cast[i] - r.Cast) < 1e-6f && f.Vel[i] == r.Vel)
                        continue;
                    if (bad++ == 0) first = $"({x}, {y}): hdr {f.Hdr[i]:x16}, depth {f.Depth[i]}, cast {f.Cast[i]}, velocity {f.Vel[i]:x8}";
                }
            check.Expect(bad == 0, $"grass golden: {bad} pixels of {r.What} are wrong, first {first}; want hdr {r.Hdr:x16}, depth {r.Depth}, "
                                 + $"cast {r.Cast}, velocity {r.Vel:x8}");
        }
        int touched = 0;
        for (int i = 0; i < side * (side / 4 - 1); i++)
            if (f.Hdr[i] != 0 || f.Depth[i] != 0f || f.Cast[i] != 1f || f.Vel[i] != 0) touched++;
        check.Expect(touched == 0, $"grass golden: {touched} pixels above the band were drawn");
    }
}
