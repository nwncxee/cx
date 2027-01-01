using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

internal static partial class GpuGolden
{
    // Given snow on an area's ground
    // When its map is worked out, then a frame passes, then its image moves back to device memory and holds nothing
    // Then the lit stage has the map from the frame it was sent until it was lost, and again the frame after
    // And in the next area it has none until that one's is sent
    private static void SnowGroundImageSelfCheck(VkBackend vk, Checker suite, ExtenderLog log)
    {
        var check = new Checker(log, "GpuGolden.SnowGround");
        Weather.WithSnowGround((scene, next) =>
        {
            bool moved = false;
            string got = AlloyRenderer.VkWxSnowGroundForCheck(vk, scene, next, i => moved = vk.MoveBackForCheck(i));
            check.Expect(moved, "the map's image did not move");
            check.Expect(got == "0220212", $"the lit stage has {got} (0 no image, 1 one that is not the area's, 2 the map), want 0220212: "
                                           + "before the first map, sent, a frame on, lost, sent again, in the next area, and with its map");
        });
        if (!check.Ok) suite.Ok = false;
        log.Info(check.Ok ? "GpuGolden.SnowGround: passed" : "GpuGolden.SnowGround: FAILED");
    }
}
