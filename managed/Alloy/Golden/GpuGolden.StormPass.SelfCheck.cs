using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The thunderstorm's two passes (<see cref="AlloyRenderer.VkStormFixture"/>): clouds and a backlit flash over bare sky,
/// then the aerial flash scatter and a vertical bolt straight ahead. The sky must take colour everywhere above the
/// horizon (all but the frame's edge rows); the bolt's
/// column must outshine the sky beside it and stack into the mask. The frame's words are logged as a hash: on the
/// development host it read db76421b0c1944d5 from the C# recording (side lists and the passes' own pipelines) and the
/// same from the world pass's storm kinds, every word of both targets alike.
/// </summary>
internal static partial class GpuGolden
{
    private static void StormPassSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given a full storm over bare sky with a bolt straight ahead
        // When Alloy draws its clouds, its flash scatter and the bolt
        // Then the sky takes colour, and the bolt's column outshines the sky beside it and writes the mask
        AlloyRenderer.StormFixtureFrame? f = AlloyRenderer.VkStormFixture(vk, log, out string why);
        check.Expect(f != null, $"storm golden: the fixture recorded ({why})");
        if (f == null) return;
        const int side = AlloyRenderer.StormFixtureSide;
        ulong hash = 14695981039346656037UL;
        foreach (ulong w in f.Hdr) hash = (hash ^ w) * 1099511628211UL;
        foreach (byte r in f.React) hash = (hash ^ r) * 1099511628211UL;
        // the frame's bottom edge looks just below the horizon, which has no cloud; the rows inside it look above
        int bare = 0;
        for (int i = 2 * side; i < (side - 2) * side; i++)
            if ((f.Hdr[i] & 0xffff_ffff_ffffUL) == 0) bare++;
        const int mid = side / 2;
        ReadOnlySpan<ulong> hdr = f.Hdr.AsSpan(mid * side, side);
        ReadOnlySpan<byte> react = f.React.AsSpan(mid * side, side);
        float bolt = StormLum(hdr[mid]), sky = StormLum(hdr[2]);
        byte mask = Math.Max(react[mid], react[mid - 1]);
        log.Always($"GpuGolden: storm frame {hash:x16}, bolt {bolt:F3} over sky {sky:F3}, mask {mask}, {bare} bare pixels");
        check.Expect(bare == 0, $"storm golden: {bare} pixels of bare sky took no colour");
        check.Expect(bolt > sky * 1.5f, $"storm golden: the bolt's column reads {bolt:F3} against the sky's {sky:F3}");
        check.Expect(mask > 0, "storm golden: the bolt's column wrote no mask");
    }

    /// <summary>The luminance of a half-float HDR word.</summary>
    private static float StormLum(ulong w)
        => 0.2126f * (float)BitConverter.UInt16BitsToHalf((ushort)w) + 0.7152f * (float)BitConverter.UInt16BitsToHalf((ushort)(w >> 16))
           + 0.0722f * (float)BitConverter.UInt16BitsToHalf((ushort)(w >> 32));
}
