using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The light halos through the world pass's halos kind (<see cref="AlloyRenderer.VkHaloFixture"/>): three untextured
/// elements in two runs, each run one instanced batch. The warm light in front of the scene must glow red over green
/// over blue at its centre and stack into the mask; the light behind the scene must draw its quad yet add no colour and
/// no mask, occluded against the depth copy; the second run's cool light, read through the base instance, must glow blue
/// over green over red. Nothing is drawn above the lights. Every target matched the C# halo recording (its side list and
/// its own pipeline) bit for bit before the halos stopped recording through it.
/// </summary>
internal static partial class GpuGolden
{
    /// <summary>A pixel of the fixture: an element's centre and the channel order its tint gives it.</summary>
    private readonly record struct HaloPassCentre(int X, int Y, string What, bool Warm);

    private static readonly HaloPassCentre[] HaloPassCentres =
    [
        new(7, 15, "the warm light's centre", true),
        new(8, 16, "the warm light's centre", true),
        new(21, 25, "the cool light's centre (the second run)", false),
        new(20, 26, "the cool light's centre (the second run)", false),
    ];

    private static void HaloPassSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given a warm and a cool light in front of the scene and a third behind it
        // When Alloy draws their halos
        // Then the two in front glow in their own colours over the scene and its mask, and the one behind adds nothing
        AlloyRenderer.HaloFixtureFrame? f = AlloyRenderer.VkHaloFixture(vk, log, out string why);
        check.Expect(f != null, $"halo golden: the fixture recorded through the world pass ({why})");
        if (f == null) return;
        const int side = AlloyRenderer.HaloFixtureSide;
        foreach (HaloPassCentre c in HaloPassCentres)
        {
            int i = c.Y * side + c.X;
            ulong w = f.Hdr[i];
            ushort r = (ushort)w, g = (ushort)(w >> 16), b = (ushort)(w >> 32);
            bool ordered = c.Warm ? r > g && g > b && b > 0 : b > g && g > r && r > 0;
            check.Expect(ordered && f.React[i] > 0,
                         $"halo golden: {c.What} ({c.X}, {c.Y}) holds hdr {w:x16}, reactive {f.React[i]}; "
                       + $"want {(c.Warm ? "red over green over blue" : "blue over green over red")} and a mask");
        }
        int quad = 0, coloured = 0;
        for (int y = 10; y < 16; y++)
            for (int x = 16; x < 24; x++)
            {
                int i = y * side + x;
                ulong w = f.Hdr[i];
                if (w >> 48 == 0x3c00) quad++;
                if ((w & 0xffff_ffff_ffffUL) != 0 || f.React[i] != 0) coloured++;
            }
        check.Expect(quad > 0, "halo golden: the light behind the scene drew no quad");
        check.Expect(coloured == 0, $"halo golden: {coloured} pixels of the light behind the scene took colour or mask");
        int touched = 0;
        for (int i = 0; i < side * 10; i++)
            if (f.Hdr[i] != 0 || f.React[i] != 0) touched++;
        check.Expect(touched == 0, $"halo golden: {touched} pixels above the lights were drawn");
    }
}
