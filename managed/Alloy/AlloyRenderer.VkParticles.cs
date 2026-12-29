using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The emitter pass (<see cref="PassId.ParticlesOwned"/>) on Vulkan: <see cref="Particles"/>' own records and
/// draw-order list, drawn through the same stages GL compiles, six vertices a particle expanded from the vertex
/// index, over the scene colour after the water and additive classes. The groups are recorded by the world pass
/// (Rust), one direct plain batch a group on the particle layers' targets; C# stages the blocks and the buffers.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pass's resources on one device, replaced whole with the device.</summary>
    private sealed class VkPartState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        public bool Tried, Live;
        public int PrewarmStep;
        public BufferId Recs, Idx;
        public long RecCap, IdxCap;
        /// <summary>A class whose pipeline the world pass made: punch-through writes depth, blended and additive blend over.</summary>
        public readonly bool[] ClassLive = new bool[3];
        public SamplerId Samp;
        /// <summary>The bindings of the program's texture and scene depth, and of the velocity program's texture (-1 none).</summary>
        public int TexSlot = -1, DepthSlot = -1, MTexSlot = -1;
        /// <summary>The velocity arm: the same stages with the motion define, re-issuing this frame's groups.</summary>
        public VkProg? Motion;
        public bool MotionTried, MotionLive;
        /// <summary>The frame the pass last drew in, its group count, and the camera it drew with.</summary>
        public int DrewSeq = -1, DrewGroups;
        public Matrix4x4 DrewView, DrewProj;
        public Vector3 DrewEye;
        public long NoTex;
        /// <summary>The first texture names that drew on the stand-in, each said once.</summary>
        public readonly uint[] NoTexSaid = new uint[8];
        public int NoTexSaidN;
        /// <summary>One layer's groups, the unlit from the front and the lit from <see cref="Lit"/>: each one's emissive, and
        /// where its loose block was staged.</summary>
        public float[] Emissive = new float[128];
        public int[] BlockAt = new int[128];
        public int Lit;
        /// <summary>The program of the groups whose material gives them a look, made when one first draws or is known to come.</summary>
        public VkProg? Fx;
        public bool FxTried;
        public int FxTexSlot = -1, FxDepthSlot = -1, FxSceneSlot = -1, FxNoiseSlot = -1;
        public ImageId FxNoise;
        public SamplerId FxNoiseSamp;
        /// <summary>The lanes of a layer's such groups, one after the other, and where each one's block was staged.</summary>
        public float[] FxOwn = new float[16 * EffectLook.Words];
        public int[] FxBlockAt = new int[16];
    }

    private static VkPartState _vkPart = new();

    /// <summary>Drop compiled Vulkan particle and particle-velocity programs and pipelines on <paramref name="vk"/> while preserving buffers and sampler.</summary>
    private static void VkPartDropPrograms(VkBackend vk)
    {
        VkPartState s = _vkPart;
        if (s.Dev != vk) return;
        Array.Clear(s.ClassLive);
        VkProgFree(vk, s.Prog); s.Prog = null;
        s.Tried = false;
        s.PrewarmStep = 0;
        VkProgFree(vk, s.Motion); s.Motion = null;
        s.MotionTried = false;
        VkProgFree(vk, s.Fx); s.Fx = null;
        s.FxTried = false;
    }

    /// <summary>Class <paramref name="cls"/>'s depth: every class tests the scene's target and only punch-through
    /// writes it. The per-group state and the flush both read it here.</summary>
    private static DepthState VkPartDepth(int cls) => new(true, cls == Particles.VkPunch, WorldDepth.NearerOrEqual);

    /// <summary>Class <paramref name="cls"/>'s engine blend pair (<c>1 + src * 8 + dst</c>): blended over by its alpha,
    /// additive added by it, punch-through none.</summary>
    internal static int VkPartBlend(int cls) => cls == Particles.VkPunch ? 0 : cls == Particles.VkAdd ? 1 + 0 * 8 + 2 : 1 + 0 * 8 + 1;

    /// <summary>The layer class <paramref name="cls"/> draws into: the glow layer for the additive class, else the scene.</summary>
    private static VkTargets VkPartTargets(int cls) => Particles.VkInGlow(cls) ? VkTargets.ParticlesGlow : VkTargets.Particles;

    /// <summary>The emitter pass into <paramref name="cl"/>. Nothing when no emitter placed a particle; false only when
    /// the device refused an upload (the frame then refuses, as every other Vulkan pass does).</summary>
    private static bool VkParticlePass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj,
                                       int* viewport, float near, float far, bool lightingOn, ExtenderLog log)
    {
        VkPartState s = _vkPart;
        if (s.Dev != vk) _vkPart = s = new VkPartState { Dev = vk };
        if (_capturing || !Particles.VkOn || !VkPartEnsure(vk, s, log)) return true;
        Matrix4x4 v = view, p = proj;
        int at = Particles.StageVk(&v, lightingOn, out Vector3 eye, out bool lit, out int groups);
        if (at == 0) return true;
        if (!s.FxTried && VkPartAnyLook(groups)) VkPartFxEnsure(vk, s, log);
        ReadOnlySpan<byte> recs = MemoryMarshal.AsBytes(Particles.VkRecords);
        ReadOnlySpan<byte> idx = MemoryMarshal.AsBytes(Particles.VkIndices(at));
        if (!HeldBuffer.Doubled(vk, ref s.Recs, ref s.RecCap, Math.Max(recs.Length, 64), BufferUse.Storage, MemoryKind.Upload, "vk particle records")
            || !HeldBuffer.Doubled(vk, ref s.Idx, ref s.IdxCap, Math.Max(idx.Length, 64), BufferUse.Storage, MemoryKind.Upload, "vk particle order")) return false;
        cl.UpdateBuffer(s.Recs, 0, recs);
        cl.UpdateBuffer(s.Idx, 0, idx);
        // the soft fade reads the depth as everything before this pass left it, the blended and water classes included
        bool soft = Particles.SoftOn && !c.DepthRead.IsNull;
        if (soft)
        {
            VkCopyDepth(cl, c);
            ReadOnlySpan<ImageId> read = [c.DepthRead];
            cl.ReadImages(read);
        }
        if (!VkPartLayers(cl, s, c, &v, &p, eye, lit, soft, viewport, near, far, groups, out bool full)) return false;
        if (full) return true;
        s.DrewSeq = FrameSeq; s.DrewGroups = groups; s.DrewView = v; s.DrewProj = p; s.DrewEye = eye;
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan particle pass is LIVE -- {groups} group(s), {at} particle(s), blended groups "
                     + "sorted back to front on the CPU" + (soft ? ", soft against the scene depth" : ""));
        }
        return true;
    }

    /// <summary>The staged <paramref name="groups"/> into <paramref name="cl"/>: the scene's layer, then the glow layer. False
    /// when the device refused a pass; <paramref name="full"/> when the arena had no room and they sit the frame out.</summary>
    private static bool VkPartLayers(CommandList cl, VkPartState s, VkColourState c, Matrix4x4* v, Matrix4x4* p, Vector3 eye, bool lit, bool soft,
                                     int* viewport, float near, float far, int groups, out bool full)
    {
        full = false;
        if (!VkPartHaze(cl, s, c, v, p, eye, soft, viewport, near, far, groups, out full)) return false;
        if (full) return true;
        ReadOnlySpan<ColorAttachment> scene = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
        // the additive meshes' pass opened the layer this frame when it ran
        LoadOp glowOpen = c.GlowSeq == FrameSeq ? LoadOp.Load : LoadOp.Clear;
        ReadOnlySpan<ColorAttachment> glow = [new(c.Glow, 0, 0, glowOpen, StoreOp.Store, default), VkReactiveAttach(c)];
        for (int layer = 0; layer < 2; layer++)
        {
            bool additive = layer == 1;
            VkWorldBegin(additive ? WorldKindParticlesGlow : WorldKindParticles);
            int arena0 = c.ArenaUsed;
            int drew = VkPartGroups(s, c, v, p, eye, lit, soft, viewport, near, far, groups, additive, out bool punched);
            if (drew < 0) return full = VkSitsOut(VkSit.Particles, arena0);
            if (drew == 0) { VkWorldAbandon(arena0); continue; }
            if (additive) c.GlowSeq = FrameSeq;
            if (!VkWorldFlush(cl, c, arena0, additive ? glow : scene, new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear),
                              viewport[2], viewport[3], indirect: false, phase: 0, writesDepth: punched)) return false;
        }
        return true;
    }

    /// <summary>Does group <paramref name="g"/> draw into the layer, the additive one or the scene's?</summary>
    private static bool VkPartInLayer(VkPartState s, in Particles.VkGroup g, bool additive)
        => g.Parts != 0 && Particles.VkInGlow(g.Cls) == additive && (g.Look > 0 ? s.Fx != null : s.ClassLive[g.Cls]);

    /// <summary>This frame's groups of one layer as world batches: the additive class alone (<paramref name="additive"/>),
    /// which draws into the glow layer, or every other class, which draws into the scene. A bind is listed when a
    /// group's blocks or texture differ from the group before. The count of groups listed, or -1 when the arena is
    /// full; <paramref name="punched"/> says a group writes depth.</summary>
    private static int VkPartGroups(VkPartState s, VkColourState c, Matrix4x4* v, Matrix4x4* p, Vector3 eye,
                                    bool lit, bool soft, int* viewport, float near, float far, int groups, bool additive,
                                    out bool punched)
    {
        int drew = 0, prevLoose = -1, prevPass = -1;
        long prevTex = -1;
        bool bound = false;
        punched = false;
        VkRustRoom(ref s.Emissive, 2 * groups);
        VkRustRoom(ref s.BlockAt, 2 * groups);
        s.Lit = groups;
        int unlitN = 0, litN = 0, fxN = 0;
        for (int gi = 0; gi < groups; gi++)
        {
            Particles.VkGroup g = Particles.VkGroupAt(gi);
            if (!VkPartInLayer(s, in g, additive)) continue;
            if (g.Look > 0) VkPartFxOwn(s, fxN++, g.Look);
            else if (lit && g.Cls == Particles.VkBlend) s.Emissive[s.Lit + litN++] = g.Emissive;
            else s.Emissive[unlitN++] = g.Emissive;
        }
        if (!VkPartBlocks(s, v, p, eye, 0, unlitN, false, additive, soft, viewport, near, far)
            || !VkPartBlocks(s, v, p, eye, s.Lit, litN, true, additive, soft, viewport, near, far)
            || !VkPartFxBlocks(s, v, p, eye, fxN, false, lit, soft, viewport, near, far)) return -1;
        unlitN = litN = fxN = 0;
        for (int gi = 0; gi < groups; gi++)
        {
            Particles.VkGroup g = Particles.VkGroupAt(gi);
            if (!VkPartInLayer(s, in g, additive)) continue;
            int cls = g.Cls;
            bool groupLit = lit && cls == Particles.VkBlend, fx = g.Look > 0;
            int loose = fx ? s.FxBlockAt[fxN++] : s.BlockAt[groupLit ? s.Lit + litN++ : unlitN++];
            int pass = groupLit ? VkArenaPass() : -1;
            if (groupLit && pass < 0) return -1;
            if (loose != prevLoose || pass != prevPass || (long)g.Tex != prevTex)
            {
                bound = fx ? VkPartFxBind(s, c, loose, pass, g.Tex, soft, null) : VkPartWorldBind(s, s.Prog!, s.TexSlot, c, loose, pass, g.Tex, soft);
                prevLoose = loose; prevPass = pass; prevTex = g.Tex;
            }
            if (!bound) continue;
            VkWorldDirect(g.Start * 6, g.Parts * 6, g.Cull, VkPartDepth(cls), VkPartTargets(cls), fx ? VkPartFxBlend : VkPartBlend(cls), VkPartCut(cls));
            punched |= VkPartDepth(cls).Write;
            drew++;
        }
        return drew;
    }

    /// <summary>A class's alpha cut: GL's fAlphaDiscardValue, 0.2 for punch-through and off for every other. It rides in the
    /// batch's push block, where the translation puts uAlphaCut: a loose-block write would land nowhere.</summary>
    internal static float VkPartCut(int cls) => cls == Particles.VkPunch ? Particles.VkPunchCut : Particles.VkNoCut;

    /// <summary>The loose blocks of <paramref name="n"/> groups of a layer that differ in <c>uEmissive</c> alone, theirs from
    /// <paramref name="at"/> on in <see cref="VkPartState.Emissive"/> and <see cref="VkPartState.BlockAt"/>: one call, groups
    /// that are alike sharing a slice. False when the arena is full.</summary>
    private static bool VkPartBlocks(VkPartState s, Matrix4x4* view, Matrix4x4* proj, Vector3 eye, int at, int n, bool lit, bool additive,
                                     bool soft, int* viewport, float near, float far)
    {
        if (n == 0) return true;
        var t = new RustAlloyParticleTerms
        {
            View = *view, Proj = *proj, Eye = eye, Additive = additive ? 1 : 0, React = !(PostChain.Jittered && additive) ? 1 : 0,
            Lit = lit ? 1 : 0, Viz = Particles.VizMode, Soft = soft ? 1 : 0, SunMedia = 1f, LocalMedia = 1f, Has = lit ? 1u : 0u,
        };
        if (lit)
        {
            StagePass(viewport, near, far);
            t.Cubes = Particles.ShadowsOn ? PassCubes : 0;
        }
        RustAlloyFeatTerms fog = default;
        FogTerms(ref fog);
        return VkEffectEach(s.Prog!, in t, &fog, s.Emissive.AsSpan(at, n), s.BlockAt.AsSpan(at, n));
    }

    /// <summary>Say, once per texture and for the first few, that a group's texture has no Vulkan copy: its sprites
    /// draw nothing meanwhile.</summary>
    private static void VkPartNoTex(VkPartState s, uint tex)
    {
        if (s.NoTexSaidN >= s.NoTexSaid.Length || Array.IndexOf(s.NoTexSaid, tex, 0, s.NoTexSaidN) >= 0) return;
        s.NoTexSaid[s.NoTexSaidN++] = tex;
        _log?.Always($"AlloyRenderer: particle texture {tex} has NO Vulkan copy -- its sprites draw nothing until it has one "
                   + $"({s.NoTex} such bind(s) so far)");
    }

    /// <summary>A bind for the groups after it (<see cref="VkWorldOwnBind"/>): the loose and pass blocks, the record and
    /// order buffers, the group's texture at <paramref name="texSlot"/> (the clear stand-in, counted, for one Vulkan has
    /// no copy of), and the depth copy when <paramref name="soft"/>; the frame's light table and froxel lists, and the
    /// stand-ins for the rest, are the world's. False for a program Rust refused.</summary>
    private static bool VkPartWorldBind(VkPartState s, VkProg p, int texSlot, VkColourState c, int loose, int pass, uint tex, bool soft)
    {
        Span<ImageBinding> own = stackalloc ImageBinding[2];
        int n = 0;
        if (texSlot >= 0) own[n++] = VkPartTex(s, texSlot, c, tex);
        if (soft && s.DepthSlot >= 0) own[n++] = new ImageBinding((uint)s.DepthSlot, c.DepthRead);
        ReadOnlySpan<BufferBinding> storage = [new(Particles.BindRecs, s.Recs), new(Particles.BindIdx, s.Idx)];
        return VkWorldOwnBind(p, loose, storage, pass, 0, own[..n]);
    }

    /// <summary>A group's texture at <paramref name="slot"/>, or the clear stand-in, counted: a sprite's shape is its texture's alpha, and any
    /// colour in its place is a square.</summary>
    private static ImageBinding VkPartTex(VkPartState s, int slot, VkColourState c, uint tex)
    {
        ImageId img = tex != 0 ? VkTextures.Image((int)tex) : default;
        SamplerId own = img.IsNull ? default : VkTextures.SamplerId((int)tex);
        if (img.IsNull) { s.NoTex++; VkPartNoTex(s, tex); img = VkTextures.Image(OwnedTextures.StandInTid(StandIn.Clear)); }
        return new ImageBinding((uint)slot, img.IsNull ? c.Tex2D : img, VkPartSampler(Particles.OwnedSampler, s.Samp, own));
    }

    /// <summary>The binding of program <paramref name="p"/>'s sampler <paramref name="name"/>, -1 when it declares none.</summary>
    private static int VkPartSlot(VkProg p, string name)
    {
        foreach (VkOpaque o in p.Opaques)
            if (o.Set == 0 && o.Kind == VkBindKind.Sampled && o.Name == name) return (int)o.Binding;
        return -1;
    }

    /// <summary>The sampler a group's texture is read through: its own (its levels and its wrap), or the pass's
    /// un-mipmapped clamp one under <c>particles.sampler</c> or for a texture that has none (the stand-in).</summary>
    internal static SamplerId VkPartSampler(bool owned, SamplerId pass, SamplerId texture)
        => owned || texture.IsNull ? pass : texture;

    /// <summary>Under the loading hold: step the particle program and its three class pipelines (the world pass's) within
    /// <paramref name="deadlineTicks"/>. True when done (or disabled/refused).</summary>
    internal static bool VkPartPrewarmStep(VkBackend vk, long deadlineTicks, ExtenderLog log)
    {
        if (!Particles.VkOn) return true;
        VkPartState s = _vkPart;
        if (s.Dev != vk) _vkPart = s = new VkPartState { Dev = vk };
        if (!s.Tried && !VkPartAdvance(vk, s, deadlineTicks, log)) return false;
        // or the first spell with an effect material would wait for its program
        if (!s.FxTried && s.Prog != null) VkPartFxEnsure(vk, s, log);
        return true;
    }

    /// <summary>The program, its three pipelines and the un-mipmapped clamp sampler, made once per device. A refusal is
    /// said once and the pass sits the session out (GL's own refusal stands it down the same way).</summary>
    private static bool VkPartEnsure(VkBackend vk, VkPartState s, ExtenderLog log)
    {
        if (!s.Tried) VkPartAdvance(vk, s, long.MaxValue, log);
        return s.Prog != null;
    }

    private static bool VkPartAdvance(VkBackend vk, VkPartState s, long deadlineTicks, ExtenderLog log)
    {
        if (s.PrewarmStep == 0)
        {
            if (s.Samp.IsNull) s.Samp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
            VkProg? p = VkGet(vk, ProgEffect.Particles);
            s.Prog = p;
            if (p != null) { s.TexSlot = VkPartSlot(p, "uTex"); s.DepthSlot = VkPartSlot(p, "uSceneDepth"); }
            if (p == null)
            {
                s.Tried = true;
                s.PrewarmStep = 4;
                log.Always("AlloyRenderer: the Vulkan particle program or a pipeline was REFUSED (logged above) -- no particles are "
                         + "drawn on Vulkan this session");
                return true;
            }
            s.PrewarmStep = 1;
            if (Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        while (s.PrewarmStep <= s.ClassLive.Length)
        {
            int cls = s.PrewarmStep - 1;
            VkProg p = s.Prog!;
            s.ClassLive[cls] = VkWorldPlainPipeline(vk, p, false, VkPartTargets(cls), VkPartBlend(cls));
            if (!s.ClassLive[cls])
            {
                Array.Clear(s.ClassLive);
                VkProgFree(vk, p);
                s.Prog = null;
                s.Tried = true;
                s.PrewarmStep = 4;
                log.Always("AlloyRenderer: the Vulkan particle program or a pipeline was REFUSED (logged above) -- no particles are "
                         + "drawn on Vulkan this session");
                return true;
            }
            s.PrewarmStep++;
            if (s.PrewarmStep <= s.ClassLive.Length && Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        s.Tried = true;
        return true;
    }
}
