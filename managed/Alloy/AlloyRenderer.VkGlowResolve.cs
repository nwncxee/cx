using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The glow layer resolved over frames on an FSR frame. The layer is drawn with the jittered camera at the render size and
/// joins after FSR's upscale, so nothing else averages its jitter out: a glow's edge against a wall, and every spark
/// thinner than a texel, would step between jitter phases. The highlight mask's resolve (<c>cx_hiliteres_f</c>) does
/// the averaging, over a half-float history pair, as it does for the outline.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The share of last frame's glow each pixel keeps, as the outline keeps its own.</summary>
    private const float GlowHistoryKeep = 0.9f;

    private sealed class VkGlowResState
    {
        public VkBackend? Dev;
        public GuiVkProg? Prog;
        public bool Tried, Live;
        public int LUnjitter = -1, LInvVp = -1, LPrevVp = -1, LKeep = -1, LVelOn = -1;
        /// <summary>The resolved layer, two frames' worth: <see cref="Cur"/> is the one this frame writes.</summary>
        public ImageId Hist0, Hist1;
        public int Cur, W, H, HistMoves;
        public Format Fmt;
        /// <summary>The frame the history was last written on; a frame between with no glow drops it.</summary>
        public int Seq = -1;
        public Matrix4x4 PrevVp;
    }

    private static VkGlowResState _vkGlowRes = new();

    /// <summary>Drop the compiled glow history resolve program on <paramref name="vk"/> while preserving history targets.</summary>
    private static void VkGlowResDropPrograms(VkBackend vk)
    {
        VkGlowResState s = _vkGlowRes;
        if (s.Dev != vk) return;
        s.Prog?.Destroy(vk); s.Prog = null;
        s.Tried = false;
    }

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
        VkGlowResState s = _vkGlowRes;
        if (s.Dev != vk) _vkGlowRes = s = new VkGlowResState { Dev = vk };
        Format fmt = vk.DescOf(glow, out ImageDesc gd) && gd.Fmt == Format.Rgba8 ? Format.Rgba8 : Format.Rgba16F;
        if (glow.IsNull || !VkGlowResEnsure(vk, s, w, h, fmt, log) || !Matrix4x4.Invert(vpClean, out Matrix4x4 inv)) return default;
        if (vk.MovedBack(ref s.HistMoves, s.Hist0, s.Hist1)) s.Seq = -1;
        bool had = !reset && s.Seq == seq - 1;
        GuiVkProg p = s.Prog!;
        ImageId into = s.Cur == 0 ? s.Hist0 : s.Hist1, last = s.Cur == 0 ? s.Hist1 : s.Hist0;
        PostChainVk.Open(p);
        LooseBlock.Set(s.LUnjitter, PostChain.JitterUv);
        LooseBlock.Set(s.LInvVp, inv);
        LooseBlock.Set(s.LPrevVp, had ? s.PrevVp : vpClean);
        LooseBlock.Set(s.LKeep, had ? GlowHistoryKeep : 0f);
        ImageId vel = PostStack.VkVelocity;
        LooseBlock.Set(s.LVelOn, vel.IsNull ? 0 : 1);
        int at = PostChainVk.Close(cl, p);
        bool drew = PostChainVk.Draw(cl, p, fmt, PostChainVk.Blend.None, into, LoadOp.DontCare, new Rect(0, 0, w, h), at,
                                     new PostChainVk.Inputs(default, Depth: depth, Hist: last, Vel: vel, HistLinear: true, Mask: glow), log);
        s.PrevVp = vpClean;
        if (!drew) { s.Seq = -1; return default; }
        s.Seq = seq;
        s.Cur ^= 1;
        if (!s.Live)
        {
            s.Live = true;
            log.Always("AlloyRenderer: the Vulkan glow resolve is LIVE -- on FSR frames the additive layer is averaged over "
                     + "frames before it joins the upscaled frame");
        }
        return into;
    }

    /// <summary>The program, and the history pair at the render size, made once per device and resized with the view; a
    /// resize drops the history. False once the program was refused, for the session.</summary>
    private static bool VkGlowResEnsure(VkBackend vk, VkGlowResState s, int w, int h, Format fmt, ExtenderLog log)
    {
        if (!s.Tried)
        {
            s.Tried = true;
            s.Prog = PostChainVk.Program(vk, PostChain.FullscreenVs, Highlight.HighlightResolveFs, "glow resolve", q =>
            {
                s.LUnjitter = q.Loc("uUnjitter"); s.LInvVp = q.Loc("uInvVP"); s.LPrevVp = q.Loc("uPrevVP");
                s.LKeep = q.Loc("uKeep"); s.LVelOn = q.Loc("uVelOn");
            }, log);
            if (s.Prog == null)
                log.Always("AlloyRenderer: the Vulkan glow resolve was REFUSED (logged above) -- on FSR frames the additive layer "
                         + "joins the upscaled frame raw, a jitter ahead, this session");
        }
        if (s.Prog == null) return false;
        if (!s.Hist0.IsNull && s.W == w && s.H == h && s.Fmt == fmt) return true;
        vk.Destroy(s.Hist0);
        vk.Destroy(s.Hist1);
        s.Hist0 = PostChainVk.Target(vk, w, h, fmt, "vk glow history a");
        s.Hist1 = PostChainVk.Target(vk, w, h, fmt, "vk glow history b");
        s.W = w; s.H = h; s.Fmt = fmt;
        s.Seq = -1;
        if (!s.Hist0.IsNull && !s.Hist1.IsNull) return true;
        s.Hist0 = default;
        return false;
    }
}
