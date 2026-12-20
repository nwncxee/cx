using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;

namespace CX.Alloy;

internal static unsafe partial class GuiPassVk
{
    /// <summary>Release the temporary fullscreen snapshot once idle so VRAM returns to zero between switches.</summary>
    private static void ReleaseThemeSnap(VkBackend vk, GuiVkState s)
    {
        if (s.ThemeSnap.IsNull) return;
        vk.Destroy(s.ThemeSnap);
        s.ThemeSnap = default;
        s.ThemeSnapW = 0;
        s.ThemeSnapH = 0;
    }

    /// <summary>Run the fullscreen theme reveal overlay and/or pre-change screen snapshot right after
    /// <see cref="UiLayer.Popup"/> and before the game's overlay/cursor scenes. Hot, zero-alloc when idle.</summary>
    private static bool ThemeTransitionStep(VkBackend vk, CommandList cl, ExtenderLog log)
    {
        ThemeTransition.MarkLive();
        GuiVkState s = _s;
        if (!ThemeTransition.IsRevealing && !ThemeTransition.NeedsCapture)
        {
            ReleaseThemeSnap(vk, s);
            return true;
        }
        ImageId screen = vk.Screen();
        if (screen.IsNull || s.Depth.IsNull || !vk.DescOf(screen, out ImageDesc sd) || sd.W != s.W || sd.H != s.H)
        {
            ThemeTransition.Cancel();
            ReleaseThemeSnap(vk, s);
            return true;
        }
        bool prog = RustHost.cxrs_alloy_gui_has(RustHost.GuiProgTheme) == 1;

        // Draw any active reveal BEFORE capturing a chained switch so rapid clicks sweep smoothly from the live composite.
        if (ThemeTransition.TrySample(sd.W, sd.H, out ThemeTransition.Frame tf))
        {
            if (!prog || s.ThemeSnap.IsNull || s.ThemeSnapW != sd.W || s.ThemeSnapH != sd.H)
            {
                ThemeTransition.Cancel();
            }
            else if (!DrawThemeReveal(vk, cl, s, screen, sd.Fmt, in tf, sd.W, sd.H, log))
            {
                return false;
            }
        }

        if (ThemeTransition.NeedsCapture)
        {
            if (!prog || (sd.Use & ImageUse.CopySrc) == 0)
            {
                ThemeTransition.Cancel();
                ReleaseThemeSnap(vk, s);
                return true;
            }
            if (s.ThemeSnap.IsNull || s.ThemeSnapW != sd.W || s.ThemeSnapH != sd.H || s.ThemeSnapFmt != sd.Fmt)
            {
                vk.Destroy(s.ThemeSnap);
                s.ThemeSnap = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, sd.Fmt, sd.W, sd.H, 1, 1, 1, 1,
                                                           ImageUse.Sampled | ImageUse.CopyDst, "vk gui theme snap"));
                s.ThemeSnapW = sd.W;
                s.ThemeSnapH = sd.H;
                s.ThemeSnapFmt = sd.Fmt;
            }
            if (s.ThemeSnap.IsNull)
            {
                ThemeTransition.Cancel();
                return true;
            }
            cl.CopyImage(new CopyImageCmd(screen, new ImageRegion(0, 0, 0, 0), s.ThemeSnap, new ImageRegion(0, 0, 0, 0), sd.W, sd.H, 1));
            // Commit only once FlushOn's Submit succeeds so a refused flush never exposes an unwritten snapshot.
            s.ThemeCapW = sd.W;
            s.ThemeCapH = sd.H;
            return true;
        }

        if (!ThemeTransition.IsRevealing) ReleaseThemeSnap(vk, s);
        return true;
    }

    /// <summary>One fullscreen theme reveal pass sampling the snapshot over <paramref name="target"/> with alpha
    /// blending and depth test off, recorded by the Rust pass.</summary>
    private static bool DrawThemeReveal(VkBackend vk, CommandList cl, GuiVkState s, ImageId target, Format fmt,
                                        in ThemeTransition.Frame tf, int w, int h, ExtenderLog log)
    {
        var t = new RustAlloyGuiTheme
        {
            Target = target, Depth = s.Depth, Snap = s.ThemeSnap, W = w, H = h,
            WaveX = tf.OriginX, WaveY = tf.OriginY, WaveZ = tf.Radius, WaveW = tf.Feather,
            GlowR = tf.AccentR, GlowG = tf.AccentG, GlowB = tf.AccentB, GlowA = tf.GlowAlpha, Fmt = (byte)fmt,
        };
        RustAlloyGuiOut o;
        RustHost.cxrs_alloy_gui_theme(vk.Handle, &t, &o);
        return Took(cl, in o, log);
    }
}
