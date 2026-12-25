using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>Found tests on the weather's surface maps before anything wrote them: rain that started after a snowy session
/// made the shelter cache on a frame that could not bake it, the lit stage bound it inside its pass, and the refused bind
/// ended Alloy. Oracle: the flags below, written by hand, one per map: 1 offered to a stage, 0 not.</summary>
internal static partial class GpuGolden
{
    /// <summary>The found weather map tests, under a name of their own; a failure fails <paramref name="suite"/> too.</summary>
    private static void WeatherMapsFoundSelfCheck(VkBackend vk, Checker suite, ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.WeatherMapsFound");
        ShelterWithoutCover(vk, check);
        UnwrittenMapsUnoffered(vk, check);
        if (!check.Ok) suite.Ok = false;
        log.Info(check.Ok ? "GpuGolden.WeatherMapsFound: passed" : "GpuGolden.WeatherMapsFound: FAILED");
    }

    // Given a snow field held from earlier snow, and no cover view because rain's first tick is a density of 0
    // When the shelter cache is owed on that frame
    // Then no cache image is made, since nothing would write it
    private static void ShelterWithoutCover(VkBackend vk, Checker check)
    {
        ImageId cover = MoveImage(vk, ImageUse.Sampled | ImageUse.CopyDst, "golden rain start cover");
        if (cover.IsNull) { check.Expect(false, "rain start: the cover image was refused"); return; }
        try
        {
            check.Expect(!AlloyRenderer.VkWxShelterMakesForCheck(vk, cover, MovedSide),
                         "rain start: a shelter cache was made on a frame with no cover view to bake it from");
        }
        finally { vk.Destroy(cover); }
    }

    // Given the snow field pair, the wetness map, the shelter cache and the ripple tile, newly made
    // When nothing wrote them yet, then a dispatch wrote each, then one of them moved back to device memory
    // Then none is offered to a stage, then all are, then all but the one that moved
    private static void UnwrittenMapsUnoffered(VkBackend vk, Checker check)
    {
        (int Image, string After)[] cases = [(-1, "1111"), (0, "0111"), (1, "0111"), (2, "1011"), (3, "1101"), (4, "1110")];
        foreach ((int at, string after) in cases)
        {
            ImageId[]? ids = MoveImages(vk, check, ImageUse.Sampled | ImageUse.Storage, 5, "weather maps");
            if (ids == null) return;
            try
            {
                bool moved = false;
                (string made, string written, string then) =
                    AlloyRenderer.VkWxOffersForCheck(vk, ids, () => moved = at >= 0 && vk.MoveBackForCheck(ids[at]));
                check.Expect(moved == (at >= 0), $"weather maps: case {at} moved back {moved}");
                check.Expect(made == "0000", $"weather maps: new maps are offered {made}, want 0000");
                check.Expect(written == "1111", $"weather maps: written maps are offered {written}, want 1111");
                check.Expect(then == after, $"weather maps: after image {at} moved back they are offered {then}, want {after}");
            }
            finally
            {
                foreach (ImageId i in ids) vk.Destroy(i);
            }
        }
    }
}
