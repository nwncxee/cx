using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The precipitation's own motion on Vulkan: this frame's cull records drawn again into the velocity field after the camera,
/// the movers and the grass, each drop or flake writing its fall only in its core, so TAA moves a drop's history with
/// the drop and the ground's with the ground. It runs only when TAA resolves a frame the rain was drawn into: the rain
/// otherwise draws after the resolve and writes no motion.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The fall and the drips this frame's weather pass kept into <paramref name="vel"/>, over what the frame's
    /// other velocity writers left there. Nothing when nothing fell or no temporal resolve reads it.</summary>
    internal static void VkWeatherMotion(VkBackend vk, CommandList cl, ImageId vel, int w, int h, Matrix4x4* vp,
                                         in Matrix4x4 prevVp, ExtenderLog log)
    {
        VkWxState s = _vkWx;
        if (s.Dev != vk || (!s.Fell && !s.Dripped) || _capturing || !Weather.MotionWanted(Fsr.On, PostChain.TaaOn, s.Late)) return;
        if (!VkWxMotionEnsure(vk, s, log)) return;
        VkColourState c = _vkc;
        int arena0 = c.ArenaUsed;
        VkWorldBegin(WorldKindWeatherMotion);
        if ((s.Fell && !VkWxMotionDraw(s, s.Kind, 0, w, h, vp, prevVp)) || (s.Dripped && !VkWxMotionDraw(s, 3, 1, w, h, vp, prevVp))
            || _vkWorld.NBatches == 0)
        {
            VkWorldAbandon(arena0);
            return;
        }
        ReadOnlySpan<ColorAttachment> colors = [new(vel, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        var depth = new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear);
        if (!VkWorldFlush(cl, c, arena0, colors, in depth, w, h, indirect: false, phase: 0, writesDepth: VkWxDepth.Write, commands: s.Cmd))
            return;
        if (!s.MotionLive)
        {
            s.MotionLive = true;
            log.Always("AlloyRenderer: the Vulkan precipitation velocity is LIVE -- each drop's core carries its own fall");
        }
    }

    /// <summary>One kind's records again, indirect from the cull's command <paramref name="slot"/>, through the velocity
    /// program, joining the world pass being gathered; false only when the arena is full.</summary>
    private static bool VkWxMotionDraw(VkWxState s, int kind, int slot, int w, int h, Matrix4x4* vp, in Matrix4x4 prevVp)
    {
        VkProg p = s.Motion!;
        Matrix4x4 view = s.View, proj = s.Proj;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            Weather.WriteVk(in s.ML, kind, &view, &proj, _eyePos, false, h);
            LooseBlock.Set(s.MVp, *vp);
            LooseBlock.Set(s.MPrevVp, prevVp);
            LooseBlock.Set(s.MJitter, [PostChain.JitterX, PostChain.JitterY]);
            LooseBlock.Set(s.MSize, [(float)w, h]);
        }
        finally { LooseBlock.EndCapture(); }
        int loose = VkArena(p.Block);
        if (loose < 0) return false;
        ReadOnlySpan<BufferBinding> drops = [new(SsboSlots.WxDrops, s.Drops)];
        if (VkWorldOwnBind(p, loose, drops)) VkWorldPlain(slot, true, VkWxDepth, VkTargets.Velocity);
        return true;
    }

    /// <summary>The velocity program and its world pass pipeline, made once per device; refused, the rain keeps the ground's vectors
    /// this session, said once.</summary>
    private static bool VkWxMotionEnsure(VkBackend vk, VkWxState s, ExtenderLog log)
    {
        if (s.MotionTried) return s.Motion != null;
        if (!VkWxEnsure(vk, s, 0, log))
        {
            s.MotionTried = true;
            s.Motion = null;
            return false;
        }
        s.MotionTried = true;
        string vs = s.RainEmbedded
            ? Weather.VkTexts(false, log, embeddedOnly: true).Vs
            : Weather.VkTexts(false, log).Vs;
        VkProg? p = BuildWxMotionProg(vk, s, vs, log);
        s.Motion = p;
        if (p == null)
            log.Always("AlloyRenderer: the Vulkan precipitation velocity was REFUSED (logged above) -- rain keeps the ground's vectors this session");
        return p != null;
    }

    /// <summary>The velocity program over the rain's vertex stage <paramref name="vs"/>.</summary>
    private static VkProgramText VkWxMotionText(string vs)
        => VkPrograms.Own(ShaderStages.AfterVersion(vs, "#define CX_MOTION 1\n"), Weather.MotionFs);

    private static VkProg? BuildWxMotionProg(VkBackend vk, VkWxState s, string vs, ExtenderLog log)
    {
        VkProg? p = VkBuild(vk, VkWxMotionText(vs), "weather velocity", true, log);
        if (p == null) return null;
        VkWxState w = s;
        LooseBlock.Resolve(p.Names, () =>
        {
            w.ML = Weather.VkLocs();
            w.MVp = LooseBlock.Loc("uVp"); w.MPrevVp = LooseBlock.Loc("uPrevVP");
            w.MJitter = LooseBlock.Loc("uJitter"); w.MSize = LooseBlock.Loc("uSize");
        });
        if (!VkWorldPlainPipeline(vk, p, true, VkTargets.Velocity)) { VkProgFree(vk, p); return null; }
        return p;
    }
}
