using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;
using CX.Ui;

namespace CX.Alloy;

internal static unsafe partial class GuiPassVk
{
    /// <summary>The theme reveal pass's loose terms: wave origin/radius/feather, accent glow, and viewport size.</summary>
    private readonly record struct ThemeFill(int Wave, int Glow, int View, ThemeTransition.Frame F, int W, int H) : IFill
    {
        public void Write()
        {
            LooseBlock.Set(Wave, [F.OriginX, F.OriginY, F.Radius, F.Feather]);
            LooseBlock.Set(Glow, [F.AccentR, F.AccentG, F.AccentB, F.GlowAlpha]);
            LooseBlock.Set(View, [(float)W, (float)H]);
        }
    }

    /// <summary>Build the fullscreen theme reveal program on <paramref name="vk"/>; null on refusal (logged, non-fatal).</summary>
    private static GuiVkProg? BuildThemeProg(VkBackend vk, ExtenderLog log, out int wave, out int glow, out int view, out bool fellBack)
    {
        int w = -1, g = -1, v = -1;
        var none = new Dictionary<string, uint>(StringComparer.Ordinal);
        GuiVkProg? prog = BuildProg(vk, "cx_fullscreen_v.glsl", "cx_theme_f.glsl", none, "Alloy theme transition",
                                    p => { w = p.Loc("uWave"); g = p.Loc("uGlow"); v = p.Loc("uView"); }, log, out fellBack);
        wave = w; glow = g; view = v;
        return prog;
    }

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

        // Draw any active reveal BEFORE capturing a chained switch so rapid clicks sweep smoothly from the live composite.
        if (ThemeTransition.TrySample(sd.W, sd.H, out ThemeTransition.Frame tf))
        {
            if (s.ThemeProg == null || s.ThemeSnap.IsNull || s.ThemeSnapW != sd.W || s.ThemeSnapH != sd.H)
            {
                ThemeTransition.Cancel();
            }
            else if (!DrawThemeReveal(cl, s, screen, s.ThemeSnap, in tf, sd.W, sd.H, log))
            {
                return false;
            }
        }

        if (ThemeTransition.NeedsCapture)
        {
            if (s.ThemeProg == null || (sd.Use & ImageUse.CopySrc) == 0)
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

    /// <summary>Draw one fullscreen theme reveal pass sampling <paramref name="snap"/> over <paramref name="target"/>
    /// with alpha blending and depth test off.</summary>
    private static bool DrawThemeReveal(CommandList cl, GuiVkState s, ImageId target, ImageId snap,
                                        in ThemeTransition.Frame tf, int w, int h, ExtenderLog log)
    {
        if (s.ThemeProg == null) return true;
        cl.ReadImages([snap]);
        var pass = new Pass();
        var b = new Bound();
        Open(cl, ref pass, ref b, target, s.Depth, w, h, false, false);
        int loose = Block(s.ThemeProg, new ThemeFill(s.ThemeWave, s.ThemeGlow, s.ThemeView, tf, w, h), log);
        if (loose < 0) return false;
        PipelineId pipe = Pipeline(s.ThemeProg, default, WinBlend, Topology.Triangles, log);
        if (!pipe.IsNull)
        {
            CommandList side = s.Side!;
            side.SetPipeline(pipe);
            side.SetViewport(0, 0, w, h);
            side.SetScissor(0, 0, w, h);
            side.SetDepthRange(0f, 1f);
            side.SetDepthState(default);
            side.SetRasterState(default);
            ReadOnlySpan<BufferBinding> ubo = [new(UboSlots.Loose, s.Loose, loose, s.ThemeProg.Block.Length)];
            ReadOnlySpan<ImageBinding> img = [new(0, snap, s.Linear)];
            VkBindTally.Count(VkBindBy.Gui);
            side.BindSet(0, new BindSet(ubo, default, img, default));
            side.Draw(3);
            s.Drawn++;
        }
        Close(cl, ref pass);
        return true;
    }
}
