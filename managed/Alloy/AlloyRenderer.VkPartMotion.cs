using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The particles' own motion on Vulkan: the groups this frame's particle pass drew, re-issued into the velocity field
/// from each record's last-frame centre, so TAA and FSR move a drifting plume's history with the plume. A sprite
/// writes its vector only where it is most of the pixel; elsewhere the field keeps what stands behind it. The groups
/// are recorded by the world pass (Rust), one direct plain batch a group into the velocity target.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>This frame's particle groups into <paramref name="vel"/>, over what the frame's other velocity writers
    /// left there. Nothing when the particle pass drew nothing this frame.</summary>
    internal static void VkParticleMotion(VkBackend vk, CommandList cl, ImageId vel, int w, int h, in Matrix4x4 prevVp,
                                          ExtenderLog log)
    {
        VkPartState s = _vkPart;
        if (s.Dev != vk || _capturing || s.DrewSeq != FrameSeq || s.DrewGroups == 0 || s.Recs.IsNull || s.Idx.IsNull) return;
        if (!VkPartMotionEnsure(vk, s, log)) return;
        VkColourState c = _vkc;
        VkProg p = s.Motion!;
        VkWorldBegin(WorldKindParticleMotion);
        int arena0 = c.ArenaUsed;
        // the block differs only by the additive switch: one of each, staged when a group first needs it
        int addBlock = -1, block = -1, prevLoose = -1;
        long prevTex = -1;
        bool bound = false;
        int drawn = 0;
        var depth = new DepthState(true, false, WorldDepth.NearerOrEqual);
        for (int gi = 0; gi < s.DrewGroups; gi++)
        {
            Particles.VkGroup g = Particles.VkGroupAt(gi);
            if (g.Parts == 0 || !Particles.VkFeedsUpscaler(g.Cls, PostChain.Jittered)) continue;
            bool additive = g.Cls == Particles.VkAdd;
            ref int at = ref additive ? ref addBlock : ref block;
            if (at < 0) at = VkPartMotionBlock(s, p, additive, prevVp, w, h);
            if (at < 0) { VkWorldAbandon(arena0); return; }
            if (at != prevLoose || (long)g.Tex != prevTex)
            {
                bound = VkPartWorldBind(s, p, s.MTexSlot, c, at, -1, g.Tex, false);
                prevLoose = at; prevTex = g.Tex;
            }
            if (!bound) continue;
            VkWorldDirect(g.Start * 6, g.Parts * 6, g.Cull, depth, VkTargets.Velocity, 0, VkPartCut(g.Cls));
            drawn++;
        }
        ReadOnlySpan<ColorAttachment> colors = [new(vel, 0, 0, LoadOp.Load, StoreOp.Store, default)];
        if (drawn == 0) { VkWorldAbandon(arena0); return; }
        if (!VkWorldFlush(cl, c, arena0, colors, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear), w, h,
                          indirect: false, phase: 0, writesDepth: false)) return;
        if (!s.MotionLive)
        {
            s.MotionLive = true;
            log.Always($"AlloyRenderer: the Vulkan particle velocity is LIVE -- {drawn} group(s) carry their own step over the camera field");
        }
    }

    /// <summary>The velocity arm's loose block: the camera the colour pass drew with, last frame's view-projection, the
    /// jitter and the render size, and the additive switch that picks the coverage rule.</summary>
    private static int VkPartMotionBlock(VkPartState s, VkProg p, bool additive, in Matrix4x4 prevVp, int w, int h)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.MView, s.DrewView);
            LooseBlock.Set(s.MProj, s.DrewProj);
            LooseBlock.Set(s.MEye, [s.DrewEye.X, s.DrewEye.Y, s.DrewEye.Z]);
            LooseBlock.Set(s.MAdd, additive ? 1 : 0);
            LooseBlock.Set(s.MPrevVp, prevVp);
            LooseBlock.Set(s.MJitter, [PostChain.JitterX, PostChain.JitterY]);
            LooseBlock.Set(s.MSize, [(float)w, h]);
        }
        finally { LooseBlock.EndCapture(); }
        return VkArena(p.Block);
    }

    /// <summary>The particle stages with the motion define, translated for Vulkan.</summary>
    internal static VkProgramText VkPartMotionText()
        => WorldDepth.Translate(ShaderResource.Tokens(ShaderStages.WithDefine(ShaderSource.Get("cx_part_v.glsl"), GrassField.MotionOn)),
                                ShaderResource.Tokens(ShaderStages.WithDefine(ShaderSource.Get("cx_part_f.glsl"), GrassField.MotionOn)),
                                VkPrograms.Units);

    /// <summary>The velocity program and its pipeline (the world pass's), made once per device; refused, particles keep the
    /// field of what stands behind them this session, said once.</summary>
    private static bool VkPartMotionEnsure(VkBackend vk, VkPartState s, ExtenderLog log)
    {
        if (s.MotionTried) return s.Motion != null;
        s.MotionTried = true;
        VkProg? p = VkBuild(vk, VkPartMotionText(), "particle velocity", false, log);
        if (p != null)
        {
            VkPartState t = s;
            LooseBlock.Resolve(p.Names, () =>
            {
                t.MView = LooseBlock.Loc("uView"); t.MProj = LooseBlock.Loc("uProj"); t.MEye = LooseBlock.Loc("uEye");
                t.MAdd = LooseBlock.Loc("uAdditive"); t.MPrevVp = LooseBlock.Loc("uPrevVP");
                t.MJitter = LooseBlock.Loc("uJitter"); t.MSize = LooseBlock.Loc("uSize");
            });
            s.MTexSlot = VkPartSlot(p, "uTex");
            if (!VkWorldPlainPipeline(vk, p, false, VkTargets.Velocity)) { VkProgFree(vk, p); p = null; }
        }
        s.Motion = p;
        if (p == null)
            log.Always("AlloyRenderer: the Vulkan particle velocity was REFUSED (logged above) -- particles keep the vectors of "
                     + "what stands behind them this session");
        return p != null;
    }
}
