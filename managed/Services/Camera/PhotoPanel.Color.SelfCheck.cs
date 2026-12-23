using System;
using CX.Alloy;
using CX.Framework;

namespace CX.Services.Camera;

internal static unsafe partial class PhotoPanel
{
    /// <summary>Off-device proof of the Color tab: the mirrors' sizes, a table whose every slider the tab has a place for, ids
    /// that do not run into each other, the way in from the settings, and what photo mode makes the LUT pass draw. The look's
    /// maths and files are held by Rust's tests, its picture by <c>GpuGolden.LutApprovedExamples</c>.</summary>
    private static void CheckColor(Checker check)
    {
        check.Expect(RustHost.cxrs_color_abi_size(0) == (nuint)sizeof(RustHost.ColorRow)
                     && RustHost.cxrs_color_abi_size(1) == (nuint)sizeof(RustColorLoad),
                     "the Color tab's row and load mirrors match Rust's sizes");

        ReadColorTable();
        PhotoColorState c = S.Color;
        bool placed = c.Rows.Length > 0, ranged = true, named = true;
        for (int i = 0; i < c.Rows.Length; i++)
        {
            RustHost.ColorRow r = c.Rows[i];
            uint parts = r.Group switch
            {
                RustHost.ColorTones => (uint)c.Tones.Length,
                RustHost.ColorHues => (uint)c.Bands.Length,
                RustHost.ColorLight or RustHost.ColorColor or RustHost.ColorBase => 1u,
                _ => 0u,
            };
            placed &= r.Sub < parts;
            ranged &= r.Lo < r.Hi && r.Def >= r.Lo && r.Def <= r.Hi;
            named &= c.Labels[i].Length > 0 && c.Tips[i].Length > 0;
        }
        check.Expect(placed, "every slider of the look belongs to a section the Color tab draws");
        check.Expect(ranged && named, "every slider has a name, a tip and a range that holds its neutral value");
        check.Expect(c.Tones.Length == 3 && c.Bands.Length == 8 && c.CurveNames.Length == Curves && c.Presets.Length > 0
                     && c.Presets.Length == c.PresetTips.Length && c.Groups.Length > (int)RustHost.ColorBase,
                     "three tones, eight colors, four curves and the starting points have names");
        // red, pure green and blue, a third of the wheel apart
        check.Expect(c.BandRgb[0] == 0xFF0000u && c.BandRgb[3] == 0x00FF00u, $"the swatches show the color they move ({c.BandRgb[0]:X6}, {c.BandRgb[3]:X6})");
        check.Expect(c.Rows.Length < 1 << 24 && (IdColorSlider & KindMask) != (IdCurvePoint & KindMask)
                     && (IdColorSlider & KindMask) != IdStrength && (IdCurvePoint & KindMask) != IdCompare,
                     "a drag's id says what it drags");

        (float a, float _) = Cell(0, 3, 10f, 310f);
        (float _, float e) = Cell(2, 3, 10f, 310f);
        check.Expect(a == 10f && MathF.Abs(e - 310f) <= 1f, $"a row's cells span it ({a}..{e})");
        check.Expect(Lut.Build.Name == "build" && Lut.G.Name == "lut", "the settings' LUT group has the way in");
        check.Expect(LutPass.ShownFrame(LutPass.LookShown.Off) == (7u, 0.5f) && LutPass.ShownFrame(LutPass.LookShown.Plain) == (0u, 0f)
                     && LutPass.ShownFrame(LutPass.LookShown.Look) is (uint.MaxValue, 0f),
                     "photo mode draws the look or no LUT at once, and out of it the frame's own LUT with its fade");
    }
}
