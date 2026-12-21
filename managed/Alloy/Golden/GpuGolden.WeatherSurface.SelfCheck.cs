using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>
/// The weather's surface maps (<see cref="AlloyRenderer.VkWxSurfaceFixture"/>): a cover layer copied out of a sun array
/// and filtered into the bimodal snow field, the noise tile and a ripple tile. Over a flat cover every snow field texel
/// must hold the same finite moments, the noise must vary across its tile and the ripple tile must stay finite. Each
/// map's words are logged as a hash, the parity oracle between recorders.
/// </summary>
internal static partial class GpuGolden
{
    private static void WeatherSurfaceSelfCheck(VkBackend vk, Checker check, ExtenderLog log)
    {
        // Given a flat cover layer, a noise tile owed and the rain ringing
        // When Alloy records the surface stages
        // Then the snow field is flat and finite, the noise varies and the ripples are finite
        AlloyRenderer.WxSurfaceFixtureFrame? f = AlloyRenderer.VkWxSurfaceFixture(vk, log, out string why);
        check.Expect(f != null, $"weather surface golden: the fixture recorded ({why})");
        if (f == null) return;
        ulong esm = 14695981039346656037UL, noise = esm, rip = esm;
        bool flat = true, finite = true;
        for (int i = 0; i < f.Esm.Length; i++)
        {
            esm = (esm ^ BitConverter.SingleToUInt32Bits(f.Esm[i])) * 1099511628211UL;
            finite &= float.IsFinite(f.Esm[i]);
            flat &= f.Esm[i] == f.Esm[i & 3];
        }
        int varied = 0;
        foreach (ulong w in f.Noise)
        {
            noise = (noise ^ w) * 1099511628211UL;
            if (w != f.Noise[0]) varied++;
        }
        int bad = 0;
        foreach (uint w in f.Ripple)
        {
            rip = (rip ^ w) * 1099511628211UL;
            if (!Half.IsFinite(BitConverter.UInt16BitsToHalf((ushort)w)) || !Half.IsFinite(BitConverter.UInt16BitsToHalf((ushort)(w >> 16)))) bad++;
        }
        log.Always($"GpuGolden: weather surface snow field {esm:x16} (moments {f.Esm[0]:F4} {f.Esm[1]:F4} {f.Esm[2]:F4} {f.Esm[3]:F4}), "
                 + $"noise {noise:x16} ({varied} texels apart from the first), ripples {rip:x16} ({bad} not finite)");
        check.Expect(finite && flat, "weather surface golden: the snow field over a flat cover is not flat and finite");
        check.Expect(f.Esm[0] != 0f, "weather surface golden: the snow field took no moments");
        check.Expect(varied > f.Noise.Length / 2, $"weather surface golden: only {varied} noise texels differ from the first");
        check.Expect(bad == 0, $"weather surface golden: {bad} ripple texels are not finite");
    }
}
