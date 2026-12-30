using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;

namespace CX.Alloy;

/// <summary>The area-change effect's pictures (<see cref="AreaSwap"/>): with <c>ui.areaswap</c> on, each world frame is
/// kept before the interface goes over it, and the last one before a load is the area being left. Its cost while on
/// is one copy of the screen a frame.</summary>
internal static unsafe partial class GuiPassVk
{
    /// <summary>One kept picture of the world, with the camera and the player position it was drawn at.</summary>
    private sealed class WorldPicture
    {
        public ImageId Colour;
        public Matrix4x4 InvVp;
        public Vector3 Player;
    }

    private sealed class AreaSwapImages
    {
        public WorldPicture Old = new(), New = new();
        /// <summary>The left area's depth, copied once; the new area's is the scene's own, read where it stands.</summary>
        public ImageId OldDepth, SceneDepth;
        public int W, H, DepthW, DepthH;
        public Format Fmt;
    }

    private static void ReleaseAreaSwap(VkBackend vk, GuiVkState s)
    {
        AreaSwapImages a = s.Swap;
        if (a.New.Colour.IsNull && a.Old.Colour.IsNull) return;
        vk.Destroy(a.New.Colour); vk.Destroy(a.Old.Colour); vk.Destroy(a.OldDepth);
        s.Swap = new AreaSwapImages();
    }

    /// <summary>Before the flush draws: one step of the effect, and this frame's world kept for it. All it needs is made
    /// here in ordinary play, so that a load waits for none of it.</summary>
    private static void AreaSwapBefore(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        GuiVkState s = _s;
        if (!AreaSwap.On && !AreaSwap.Covering)
        {
            ReleaseAreaSwap(vk, s);
            return;
        }
        ImageId screen = vk.Screen();
        bool able = AreaSwap.On && vk.DescOf(screen, out ImageDesc sd) && sd.W == s.W && sd.H == s.H
                 && (sd.Use & ImageUse.CopySrc) != 0 && RustHost.cxrs_alloy_gui_swap_ready(vk.Handle, (byte)sd.Fmt) == 1
                 && EnsureAreaSwap(vk, s, in sd);
        Matrix4x4 inv = default;
        bool world = UiScene.GetVk(out Matrix4x4 vp, out _, out ImageId depth) && GuiPass.WorldPainted && Matrix4x4.Invert(vp, out inv);
        ref readonly RustAreaSwapOut o = ref AreaSwap.Step(able, LoadScreen.Bar(), world, log);
        AreaSwapImages a = s.Swap;
        if (o.Promote != 0)
        {
            (a.Old, a.New) = (a.New, a.Old);
            if (!KeepDepth(vk, cl, a)) { AreaSwap.Cancel(); return; }
        }
        if (o.Keep == 0) return;
        cl.CopyImage(new CopyImageCmd(screen, new ImageRegion(0, 0, 0, 0), a.New.Colour, new ImageRegion(0, 0, 0, 0), a.W, a.H, 1));
        a.New.InvVp = inv;
        a.New.Player = AlloyRenderer.PlayerPos;
        a.SceneDepth = depth;
        if (!AreaSwap.Covering) DepthRoom(vk, a, out _);
    }

    /// <summary>The two pictures at the screen's size and format; a new size drops what was kept.</summary>
    private static bool EnsureAreaSwap(VkBackend vk, GuiVkState s, in ImageDesc sd)
    {
        if (!s.Swap.New.Colour.IsNull && s.Swap.W == sd.W && s.Swap.H == sd.H && s.Swap.Fmt == sd.Fmt) return true;
        ReleaseAreaSwap(vk, s);
        AreaSwap.Cancel();
        AreaSwapImages a = s.Swap;
        var d = new ImageDesc(ImageKind.Tex2D, sd.Fmt, sd.W, sd.H, 1, 1, 1, 1, ImageUse.Sampled | ImageUse.CopyDst, "vk gui area swap");
        a.New.Colour = vk.CreateImage(d);
        a.Old.Colour = vk.CreateImage(d);
        (a.W, a.H, a.Fmt) = (sd.W, sd.H, sd.Fmt);
        if (!a.New.Colour.IsNull && !a.Old.Colour.IsNull) return true;
        ReleaseAreaSwap(vk, s);
        return false;
    }

    /// <summary>Room for a copy of the scene's depth, at its size.</summary>
    private static bool DepthRoom(VkBackend vk, AreaSwapImages a, out ImageDesc dd)
    {
        dd = default;
        ImageId src = a.SceneDepth;
        if (src.IsNull || src != AlloyRenderer.VkSceneDepth || !vk.DescOf(src, out dd) || (dd.Use & ImageUse.CopySrc) == 0) return false;
        if (!a.OldDepth.IsNull && a.DepthW == dd.W && a.DepthH == dd.H) return true;
        vk.Destroy(a.OldDepth);
        a.OldDepth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, dd.Fmt, dd.W, dd.H, 1, 1, 1, 1,
                                                  ImageUse.Sampled | ImageUse.CopyDst, "vk gui area swap depth"));
        (a.DepthW, a.DepthH) = (dd.W, dd.H);
        return !a.OldDepth.IsNull;
    }

    /// <summary>The scene's depth as the last world frame left it, copied: the next area draws over the original.</summary>
    private static bool KeepDepth(VkBackend vk, CommandList cl, AreaSwapImages a)
    {
        if (!DepthRoom(vk, a, out ImageDesc dd)) return false;
        cl.CopyImage(new CopyImageCmd(a.SceneDepth, new ImageRegion(0, 0, 0, 0), a.OldDepth, new ImageRegion(0, 0, 0, 0), dd.W, dd.H, 1));
        return true;
    }

    /// <summary>The effect has something to draw this flush.</summary>
    private static bool AreaSwapShown => AreaSwap.Now.Shown != 0 && !_s.Swap.New.Colour.IsNull;

    /// <summary>The effect in the world's place, under the interface: whole, unless the interface is hidden anyway.</summary>
    private static bool AreaSwapUnder(VkBackend vk, CommandList cl, ExtenderLog log)
        => !AreaSwapShown || AreaSwap.Now.Veil >= 1f || AreaSwapDraw(vk, cl, 1f, log);

    /// <summary>The overlay scenes in a frame without the engine's load screen: with the effect, while it stands, over what
    /// it hides of the interface but under the cursor.</summary>
    private static bool AreaSwapOverlays(VkBackend vk, CommandList cl, int front, int to, ExtenderLog log)
    {
        int at = front;
        bool hide = LoadScreen.PanelUp;
        for (; at < to && !GuiCapture.Layers[at].Cursor; at++)
            if (!(hide && GuiCapture.Layers[at].LoadScreen) && !Record(vk, cl, at, at + 1, log)) return false;
        float veil = AreaSwap.Now.Veil;
        if (!AreaSwapShown || veil <= 0f) return Record(vk, cl, at, to, log);
        // the frames shown between the game's own while it loads have no cursor of CX's, so neither do those; under the load's
        // words none is shown between
        bool alone = veil >= 1f && AreaSwap.Now.Arrive <= 0f && !LightmapBake.WordsOverSwap;
        return AreaSwapDraw(vk, cl, veil, log) && (alone || Record(vk, cl, at, to, log));
    }

    /// <summary>The effect over the screen as it stands, recorded by the Rust pass.</summary>
    private static bool AreaSwapDraw(VkBackend vk, CommandList cl, float opacity, ExtenderLog log)
    {
        GuiVkState s = _s;
        ref readonly RustAreaSwapOut n = ref AreaSwap.Now;
        AreaSwapImages a = s.Swap;
        bool seen = !a.SceneDepth.IsNull && a.SceneDepth == AlloyRenderer.VkSceneDepth;
        var t = new RustAlloyGuiSwap
        {
            Target = vk.Screen(), Depth = s.Depth, Old = a.Old.Colour, OldDepth = a.OldDepth, New = a.New.Colour,
            NewDepth = seen ? a.SceneDepth : s.StandIn, W = a.W, H = a.H, OldInvVp = a.Old.InvVp, NewInvVp = a.New.InvVp,
            OldAt = new Vector4(a.Old.Player, 0f), NewAt = new Vector4(a.New.Player, 0f),
            When = new Vector4(n.Time, n.Leave, n.Arrive, n.Progress), Seed = n.Seed, Alpha = opacity, Fmt = (byte)a.Fmt, Style = n.Style,
            Words = LightmapBake.WordsOverSwap ? (byte)1 : (byte)0,
        };
        RustAlloyGuiOut o;
        RustHost.cxrs_alloy_gui_swap(vk.Handle, &t, &o);
        return Took(cl, in o, log);
    }
}
