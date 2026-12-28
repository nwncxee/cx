using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The particle groups whose material gives them a look (<see cref="EffectLook"/>): a program of their own, drawn in their place
/// among the scene layer's groups, and, for those that bend the air, a layer of their own ahead of it that reads a copy of the
/// scene. The stock groups' program, blocks and recording know nothing of them.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The engine's pair One / OneMinusSrcAlpha: a group's light and what it covers go out composed.</summary>
    internal const int VkPartFxBlend = 1 + 2 * 8 + 1;

    /// <summary>The program was refused on this device: their emitters draw as in vanilla.</summary>
    internal static bool VkPartEffectsRefused => _vkPart.FxTried && _vkPart.Fx == null;

    private static bool VkPartAnyLook(int groups)
    {
        for (int gi = 0; gi < groups; gi++)
            if (Particles.VkGroupAt(gi).Look > 0) return true;
        return false;
    }

    /// <summary>The program and its pipeline, made once per device. A refusal is said once and gives the emitters back.</summary>
    private static void VkPartFxEnsure(VkBackend vk, VkPartState s, ExtenderLog log)
    {
        if (s.FxTried) return;
        s.FxTried = true;
        VkProg? p = VkGet(vk, ProgEffect.ParticleEffect);
        if (p != null && !VkWorldPlainPipeline(vk, p, false, VkTargets.Particles, VkPartFxBlend)) { VkProgFree(vk, p); p = null; }
        s.Fx = p;
        if (p != null)
        {
            (s.FxTexSlot, s.FxDepthSlot, s.FxSceneSlot, s.FxNoiseSlot) =
                (VkPartSlot(p, "uTex"), VkPartSlot(p, "uSceneDepth"), VkPartSlot(p, "uFbColor"), VkPartSlot(p, "uFxNoise"));
            if (!s.FxNoise.IsNull) return;
            s.FxNoise = vk.CreateImage(new ImageDesc(ImageKind.Tex3D, Format.Rg8, AirNoise.Side, AirNoise.Side, AirNoise.Side, 1, 1, 1,
                                                     ImageUse.Sampled | ImageUse.CopyDst, "vk effect noise"));
            if (!s.FxNoise.IsNull) vk.Upload(s.FxNoise, 0, 0, AirNoise.RgBytes);
            s.FxNoiseSamp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Repeat));
            return;
        }
        log.Always("AlloyRenderer: the Vulkan particle effect program was REFUSED (logged above) -- materials with CxEffect draw as in "
                 + "vanilla this session");
    }

    private static void VkPartFxOwn(VkPartState s, int k, int look)
    {
        VkRustRoom(ref s.FxOwn, (k + 1) * EffectLook.Words);
        Particles.VkLook(look).Lanes.CopyTo(s.FxOwn.AsSpan(k * EffectLook.Words));
    }

    /// <summary>The loose blocks of the <paramref name="n"/> groups <see cref="VkPartFxOwn"/> listed, as
    /// <see cref="VkPartBlocks"/> stages the others'. False when the arena is full.</summary>
    private static bool VkPartFxBlocks(VkPartState s, Matrix4x4* view, Matrix4x4* proj, Vector3 eye, int n, bool haze, bool lit, bool soft,
                                       int* viewport, float near, float far)
    {
        if (n == 0) return true;
        VkRustRoom(ref s.FxBlockAt, n);
        var t = new RustAlloyParticleEffectTerms
        {
            View = *view, Proj = *proj, Eye = eye, Haze = haze ? 1 : 0, Lit = lit ? 1 : 0, Viz = Particles.VizMode, Soft = soft ? 1 : 0,
            SunMedia = 1f, LocalMedia = 1f, Has = lit ? 1u : 0u,
        };
        if (lit)
        {
            StagePass(viewport, near, far);
            t.Cubes = Particles.ShadowsOn ? PassCubes : 0;
        }
        RustAlloyFeatTerms fog = default;
        FogTerms(ref fog);
        return VkEffectEach(s.Fx!, in t, &fog, s.FxOwn.AsSpan(0, n * EffectLook.Words), s.FxBlockAt.AsSpan(0, n));
    }

    /// <summary>A bind of the look's program, as <see cref="VkPartWorldBind"/> makes one; <paramref name="copy"/> holds the scene
    /// a hazing group reads, null for one that glows and covers.</summary>
    private static bool VkPartFxBind(VkPartState s, VkColourState c, int loose, int pass, uint tex, bool soft, VkGlassState? copy)
    {
        Span<ImageBinding> own = stackalloc ImageBinding[4];
        int n = 0;
        if (s.FxTexSlot >= 0) own[n++] = tex != 0 ? VkPartTex(s, s.FxTexSlot, c, tex) : new ImageBinding((uint)s.FxTexSlot, c.Tex2D, s.Samp);
        if (soft && s.FxDepthSlot >= 0) own[n++] = new ImageBinding((uint)s.FxDepthSlot, c.DepthRead);
        if (s.FxSceneSlot >= 0) own[n++] = new ImageBinding((uint)s.FxSceneSlot, copy?.Col ?? c.Tex2D, copy?.Snap ?? s.Samp);
        if (s.FxNoiseSlot >= 0) own[n++] = new ImageBinding((uint)s.FxNoiseSlot, s.FxNoise, s.FxNoiseSamp);
        ReadOnlySpan<BufferBinding> storage = [new(Particles.BindRecs, s.Recs), new(Particles.BindIdx, s.Idx)];
        return VkWorldOwnBind(s.Fx!, loose, storage, pass, 0, own[..n]);
    }

    /// <summary>The groups that bend the air, over the scene and under every other particle, from the glass pass's copy taken here.
    /// Nothing without such a group, or without room for the copy (said there). False when the device refused the pass;
    /// <paramref name="full"/> when the arena had no room.</summary>
    private static bool VkPartHaze(CommandList cl, VkPartState s, VkColourState c, Matrix4x4* v, Matrix4x4* p, Vector3 eye, bool soft,
                                   int* viewport, float near, float far, int groups, out bool full)
    {
        full = false;
        if (s.Fx == null || Particles.VizMode != 0) return true;
        int n = 0;
        for (int gi = 0; gi < groups; gi++)
            if (VkPartHazes(gi, out Particles.VkGroup g)) VkPartFxOwn(s, n++, g.Look);
        if (n == 0) return true;
        VkGlassState copy = VkGlassOn(c.Dev!);
        if (!VkGlassCopy(c.Dev!, cl, copy, c, first: false)) return true;
        VkWorldBegin(WorldKindParticles);
        int arena0 = c.ArenaUsed;
        if (!VkPartFxBlocks(s, v, p, eye, n, true, false, soft, viewport, near, far)) return full = VkSitsOut(VkSit.Particles, arena0);
        n = 0;
        int drew = 0;
        for (int gi = 0; gi < groups; gi++)
        {
            if (!VkPartHazes(gi, out Particles.VkGroup g)) continue;
            if (!VkPartFxBind(s, c, s.FxBlockAt[n++], -1, g.Tex, soft, copy)) continue;
            VkWorldDirect(g.Start * 6, g.Parts * 6, g.Cull, VkPartDepth(Particles.VkBlend), VkTargets.Particles, VkPartFxBlend, Particles.VkNoCut);
            drew++;
        }
        if (drew == 0) { VkWorldAbandon(arena0); return true; }
        ReadOnlySpan<ColorAttachment> scene = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
        return VkWorldFlush(cl, c, arena0, scene, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear),
                            viewport[2], viewport[3], indirect: false, phase: 0, writesDepth: false);
    }

    private static bool VkPartHazes(int gi, out Particles.VkGroup g)
    {
        g = Particles.VkGroupAt(gi);
        return g.Parts != 0 && g.Look > 0 && Particles.VkLook(g.Look).Hazes;
    }
}
