using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The glow layer resolved over frames on an FSR frame. The layer is drawn with the jittered camera at the render size and
/// joins after FSR's upscale, so nothing else averages its jitter out: a glow's edge against a wall, and every spark
/// thinner than a texel, would step between jitter phases. The highlight mask's resolve (<c>cx_hiliteres_f</c>) does
/// the averaging, over a history pair in the layer's format, as it does for the outline (Rust's record,
/// <c>cx_alloy::highlight</c>).
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>This frame's glow layer <paramref name="glow"/> (<paramref name="w"/> x <paramref name="h"/>, jittered) resolved
    /// into its history, unjittered; <paramref name="reset"/> drops the history, as FSR's own reset does. None when the pass
    /// was refused, so the caller reads the layer raw.</summary>
    internal static ImageId VkGlowResolve(VkBackend vk, CommandList cl, ImageId glow, ImageId depth, int w, int h,
                                          in Matrix4x4 vpClean, bool reset, ExtenderLog log)
        => VkGlowResolveAt(FrameSeq, vk, cl, glow, depth, w, h, vpClean, reset, log);

    /// <summary><see cref="VkGlowResolve"/> on frame <paramref name="seq"/>: the history carries over from the frame before it.</summary>
    internal static ImageId VkGlowResolveAt(int seq, VkBackend vk, CommandList cl, ImageId glow, ImageId depth, int w, int h,
                                            in Matrix4x4 vpClean, bool reset, ExtenderLog log)
    {
        if (glow.IsNull) return default;
        RustAlloyHlFrame f = VkHlFrame(RustHost.HlGlow, depth, in vpClean, null);
        f.Frame = seq;
        f.Glow = glow.Value;
        f.GlowFmt = (byte)(vk.DescOf(glow, out ImageDesc gd) ? gd.Fmt : Format.Rgba16F);
        f.W = w; f.H = h;
        f.Reset = reset ? (byte)1 : (byte)0;
        RustAlloyHlOut o = VkHlRun(vk, cl, ref f, default, log);
        return o.Status == RustHost.PassRecorded ? new ImageId(o.Image) : default;
    }
}
