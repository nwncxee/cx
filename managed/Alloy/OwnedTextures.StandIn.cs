using System;
using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>The one-texel pictures that stand for a texture that is not there. The numbers are Rust's (<c>cx_core::alloy::db::stand_in</c>),
/// where the rule is by which a part draws one of the first three.</summary>
internal enum StandIn
{
    /// <summary>For no texture at all, and one that failed: vanilla draws both so.</summary>
    White,
    /// <summary>For one that is still loading, on what may be a wall.</summary>
    Grey,
    /// <summary>...and on what will be seen through: nothing shows there before the picture does.</summary>
    Clear,
    /// <summary>For an empty bindless map slot: <c>(0, 0, 0, 1)</c>, OpenGL's unbound <c>GL_TEXTURE_2D</c> sample, so that a custom shader
    /// reading a missing map's alpha, such as <c>fs_plt_hair</c>, does not discard the whole part.</summary>
    Black,
}

internal static unsafe partial class OwnedTextures
{
    /// <summary>RGBA8, by <see cref="StandIn"/>. The clear one is grey as well, for a draw that reads no alpha.</summary>
    private static ReadOnlySpan<uint> StandInTexels => [0xFFFFFFFF, 0xFF808080, 0x00808080, 0xFF000000];   // not-an-offset: texels

    private static readonly string[] StandInSays =
        ["white, for a diffuse that is null or failed, as vanilla draws it", "mid grey, for a diffuse that is still loading",
         "clear, for a diffuse that is still loading on a part that will be seen through", "opaque black, for an empty map slot"];

    /// <summary>The name of a stand-in, made the first time it is asked for; 0 without a device. Main thread.</summary>
    internal static int StandInTid(StandIn which)
    {
        int name = StandInName(which);
        return name != 0 ? name : VkTextures.Device(_log) is VkBackend vk ? StandInTidOn(vk, which) : 0;
    }

    internal static int StandInTidOn(VkBackend vk, StandIn which)
    {
        int name = StandInName(which);
        if (name != 0) return name;
        uint t = VkTextures.NewName();
        if (t == 0) return 0;
        MirrorSolid(vk, t, 1, 1, StandInTexels[(int)which], NearestSampler);
        if (!VkTextures.Has(t)) return 0;
        RustHost.P19TexStandInSet((int)which, t);
        _log?.Info($"OwnedTextures: made the stand-in that is {StandInSays[(int)which]} (tid {t})");
        return (int)t;
    }

    /// <summary>The name of a stand-in, 0 until it is made; a read, never a mint (stage workers call it).</summary>
    internal static int StandInName(StandIn which) => (int)RustHost.P19TexStandIn((int)which);

    /// <summary>What an empty map slot points at.</summary>
    internal static int NullTid() => StandInTid(StandIn.Black);
}
