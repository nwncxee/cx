using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The precipitation after the temporal resolve: this frame's cull records and crowns drawn onto the display-size frame
/// after FSR 3.1's upscale, or into an overlay the taa stage composites after its resolve, unjittered, with no depth
/// target. A drop behind the scene fades out against the render-size depth copy the way every drop meets geometry, and
/// a crown behind it is discarded against the same copy, so neither resolve holds them in the history it reconstructs from.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fall, the drips and the crowns the weather pass held back, onto <paramref name="into"/> at
    /// <paramref name="w"/> by <paramref name="h"/>: the upscaled frame, the taa overlay (<paramref name="clear"/>), or the
    /// scene's own frame when neither resolve ran after the scene held them. False only when the arena is full.</summary>
    internal static bool VkWeatherLate(VkBackend vk, CommandList cl, ImageId into, bool clear, int w, int h, float near, float far,
                                       ExtenderLog log)
    {
        VkWxState s = _vkWx;
        if (!VkWxHeld(vk, s)) return true;
        VkColourState c = _vkc;
        int* full = stackalloc int[4] { 0, 0, w, h };
        Matrix4x4 view = s.View, proj = s.Proj;
        // the resolved frame is unjittered, so the drops draw through the camera with the jitter taken back out
        proj.M31 -= PostChain.JitterX * proj.M34; proj.M32 -= PostChain.JitterY * proj.M34;
        VkCopyDepth(cl, c);
        if (!c.DepthRead.IsNull)
        {
            ReadOnlySpan<ImageId> read = [c.DepthRead, c.G3];
            cl.ReadImages(c.G3Written ? read : read[..1]);
        }
        int preN = 0; bool preRan = false;
        if (s.Splashed && !VkSplashPre(vk, cl, s, c, view, proj, full, near, far, s.Lit, log, out preN, out preRan)) return false;
        if (!clear && !s.Fell && !s.Dripped && (!s.Splashed || (preRan && preN == 0))) return true;
        cl.BeginLabel("weather late"u8);
        bool ok = VkWxLateDraws(vk, cl, s, c, into, clear, w, h, view, proj, full, near, far, preN, preRan, log);
        cl.EndLabel();
        if (!ok) return false;
        // the taa stage samples the overlay inside its own render pass, where no barrier can be placed
        if (clear) cl.ReadImages([into]);
        Weather.Site site = clear ? Weather.Site.AfterTaa : Weather.Site.AfterUpscale;
        if (s.LateSaid != site)
        {
            s.LateSaid = site;
            log.Always($"AlloyRenderer: the Vulkan precipitation draws after the {(clear ? "TAA resolve" : "FSR upscale")} -- {w}x{h}, "
                     + "unjittered, out of its history");
        }
        return true;
    }

    /// <summary>The display-size overlay the precipitation draws into for the taa stage to composite, made with the device and
    /// resized with the display; null when nothing was held back this frame, or when the image was refused, which is said once
    /// and draws the precipitation in the scene from the next frame.</summary>
    internal static ImageId VkWeatherOverlay(VkBackend vk, int w, int h, ExtenderLog log)
    {
        VkWxState s = _vkWx;
        if (!VkWxHeld(vk, s)) return default;
        if (!s.Over.IsNull && s.OverW == w && s.OverH == h) return s.Over;
        vk.Destroy(s.Over);
        s.Over = VkTarget(vk, Format.Rgba16F, w, h, "vk precipitation after taa");
        s.OverW = w; s.OverH = h;
        if (s.Over.IsNull) VkWxLateRefused(s, $"its {w}x{h} overlay after the TAA resolve was REFUSED (logged above)", log);
        return s.Over;
    }

    /// <summary>The taa stage this frame composites no precipitation (an override without <c>uWxOn</c>): said once, and the
    /// precipitation draws in the scene, with its own motion, from the next frame.</summary>
    internal static void VkWeatherNoOverlay(ExtenderLog log)
    {
        VkWxState s = _vkWx;
        if (s.Late && !s.LateFailed)
            VkWxLateRefused(s, "the taa stage composites none (an override without uWxOn)", log);
    }

    /// <summary>A late path refused for <paramref name="why"/>: said once, and the precipitation draws in the scene for the
    /// rest of the session.</summary>
    private static void VkWxLateRefused(VkWxState s, string why, ExtenderLog log)
    {
        log.Always($"AlloyRenderer: the Vulkan precipitation after the resolve stands down -- {why}; from the next frame it "
                 + "draws in the scene, where FSR and TAA smear it over the ground");
        s.LateFailed = true;
    }

    /// <summary>Whether this frame's weather pass held anything back for after the resolve.</summary>
    private static bool VkWxHeld(VkBackend vk, VkWxState s)
        => s.Dev == vk && s.Late && (s.Fell || s.Dripped || s.Splashed) && !_capturing;

    /// <summary>The held fall, drips and crowns onto <paramref name="into"/>: the mesh path's fall and drips in a pass of
    /// their own (the world pass records no task and mesh stages), then the rest through the world pass. A
    /// <paramref name="clear"/> with nothing to draw still clears. False only when the arena is full.</summary>
    private static bool VkWxLateDraws(VkBackend vk, CommandList cl, VkWxState s, VkColourState c, ImageId into, bool clear, int w,
                                      int h, Matrix4x4 view, Matrix4x4 proj, int* full, float near, float far, int preN, bool preRan,
                                      ExtenderLog log)
    {
        int arena0 = c.ArenaUsed;
        int k = s.Kind == 2 ? 1 : 0;
        LoadOp load = clear ? LoadOp.Clear : LoadOp.Load;
        if (s.Mesh && (s.Fell || s.Dripped))
        {
            CommandList side = s.LateSide ??= new CommandList("vulkan weather mesh after the resolve", 1 << 12, log);
            side.Reset();
            side.SetViewport(0, 0, w, h);
            if (s.Fell && !VkWxMeshDraw(vk, side, s, c, k, s.Kind, s.Count, true, &view, &proj, full, near, far, s.Lit, log)) return false;
            if (s.Dripped && !VkWxMeshDraw(vk, side, s, c, 0, 3, s.Drips, true, &view, &proj, full, near, far, s.Lit, log)) return false;
            ReadOnlySpan<ColorAttachment> first = [new(into, 0, 0, load, StoreOp.Store, default)];
            VkFlushPass(cl, side, arena0, new RenderPassDesc(first), writesDepth: false);
            arena0 = c.ArenaUsed;
            load = LoadOp.Load;
        }
        VkWorldBegin(WorldKindWeatherLate);
        if ((!s.Mesh && s.Fell && VkWxLateReady(vk, s, k, log) && !VkWxDraw(s, k, s.Kind, 0, view, proj, full, near, far, s.Lit, true))
            || (!s.Mesh && s.Dripped && VkWxLateReady(vk, s, 0, log) && !VkWxDraw(s, 0, 3, 1, view, proj, full, near, far, s.Lit, true))
            || (s.Splashed && VkWxLateReady(vk, s, VkSplashProg, log)
                && !VkSplashDraw(s, c, view, proj, full, near, far, s.Lit, true, preN, preRan)))
        {
            VkWorldAbandon(arena0);
            return false;
        }
        if (_vkWorld.NBatches == 0 && load != LoadOp.Clear)
        {
            VkWorldAbandon(arena0);
            return true;
        }
        ReadOnlySpan<ColorAttachment> colors = [new(into, 0, 0, load, StoreOp.Store, default)];
        return VkWorldFlush(cl, c, arena0, colors, default, w, h, indirect: false, phase: 0, writesDepth: false, commands: s.Cmd);
    }

    /// <summary>Whether program <paramref name="k"/> has its world pass pipeline after the resolve, made the first time it
    /// is asked; refused, it is said once and the precipitation draws in the scene from the next frame.</summary>
    private static bool VkWxLateReady(VkBackend vk, VkWxState s, int k, ExtenderLog log)
    {
        if (s.LateMade[k]) return true;
        if (s.Prog[k] is not { } p || s.LateFailed) return false;
        if (VkWorldPlainPipeline(vk, p, true, VkTargets.WeatherLate, VkWxBlend)) return s.LateMade[k] = true;
        VkWxLateRefused(s, $"its {VkWxLabel(k)} pipeline was REFUSED (logged above)", log);
        return false;
    }
}
