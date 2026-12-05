using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The emitter pass (<see cref="PassId.ParticlesOwned"/>) on Vulkan: <see cref="Particles"/>' own records and
/// draw-order list, drawn through the same stages GL compiles, six vertices a particle expanded from the vertex
/// index, over the scene colour after the water and additive classes.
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
        /// <summary>A pipeline per class: punch-through writes depth, blended and additive blend over.</summary>
        public readonly PipelineId[] Pipes = new PipelineId[3];
        public SamplerId Samp;
        public CommandList? Side;
        public int View = -1, Proj = -1, Eye = -1, Add = -1, React = -1, Lit = -1, Emis = -1, Viz = -1, Soft = -1;
        public int SunMedia = -1, LocalMedia = -1, Cubes = -1;
        /// <summary>The velocity arm: the same stages with the motion define, re-issuing this frame's groups.</summary>
        public VkProg? Motion;
        public PipelineId MotionPipe;
        public CommandList? MotionSide;
        public bool MotionTried, MotionLive;
        public int MView = -1, MProj = -1, MEye = -1, MAdd = -1, MPrevVp = -1, MJitter = -1, MSize = -1;
        /// <summary>The frame the pass last drew in, its group count, and the camera it drew with.</summary>
        public int DrewSeq = -1, DrewGroups;
        public Matrix4x4 DrewView, DrewProj;
        public Vector3 DrewEye;
        public long NoTex;
        /// <summary>The first texture names that drew on the stand-in, each said once.</summary>
        public readonly uint[] NoTexSaid = new uint[8];
        public int NoTexSaidN;
        /// <summary>Cached per-layer invariant loose-block templates for unlit and lit particle groups.</summary>
        public byte[] BaseUnlit = [], BaseLit = [];
    }

    private static VkPartState _vkPart = new();

    /// <summary>Drop compiled Vulkan particle and particle-velocity programs and pipelines on <paramref name="vk"/> while preserving buffers and sampler.</summary>
    private static void VkPartDropPrograms(VkBackend vk)
    {
        VkPartState s = _vkPart;
        if (s.Dev != vk) return;
        for (int i = 0; i < s.Pipes.Length; i++) { vk.Destroy(s.Pipes[i]); s.Pipes[i] = default; }
        VkProgFree(vk, s.Prog); s.Prog = null;
        s.Tried = false;
        s.PrewarmStep = 0;
        vk.Destroy(s.MotionPipe); s.MotionPipe = default;
        VkProgFree(vk, s.Motion); s.Motion = null;
        s.MotionTried = false;
    }

    /// <summary>Room for the pass's binds and draws: a bind and a draw a group.</summary>
    private const int PartArenaBytes = 1 << 16;

    /// <summary>Class <paramref name="cls"/>'s depth: every class tests the scene's target and only punch-through
    /// writes it. The pipeline, the per-group state and the flush all read it here.</summary>
    private static DepthState VkPartDepth(int cls) => new(true, cls == Particles.VkPunch, WorldDepth.NearerOrEqual);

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
        CommandList side = s.Side!;
        ReadOnlySpan<ColorAttachment> scene = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
        // the additive meshes' pass opened the layer this frame when it ran
        LoadOp glowOpen = c.GlowSeq == FrameSeq ? LoadOp.Load : LoadOp.Clear;
        ReadOnlySpan<ColorAttachment> glow = [new(c.Glow, 0, 0, glowOpen, StoreOp.Store, default), VkReactiveAttach(c)];
        for (int layer = 0; layer < 2; layer++)
        {
            bool additive = layer == 1;
            side.Reset();
            int arena0 = c.ArenaUsed;
            side.SetViewport(0, 0, viewport[2], viewport[3]);
            int drew = VkPartGroups(side, s, c, &v, &p, eye, lit, soft, viewport, near, far, groups, additive, out bool punched);
            if (drew < 0) return false;
            if (drew == 0) continue;
            if (additive) c.GlowSeq = FrameSeq;
            VkFlushPass(cl, side, arena0, new RenderPassDesc(additive ? glow : scene,
                        new DepthAttachment(c.Depth, 0, 0, LoadOp.Load, StoreOp.Store, WorldDepth.Clear)), writesDepth: punched);
        }
        s.DrewSeq = FrameSeq; s.DrewGroups = groups; s.DrewView = v; s.DrewProj = p; s.DrewEye = eye;
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan particle pass is LIVE -- {groups} group(s), {at} particle(s), blended groups "
                     + "sorted back to front on the CPU" + (soft ? ", soft against the scene depth" : ""));
        }
        return true;
    }

    /// <summary>This frame's groups of one layer into <paramref name="side"/>: the additive class alone
    /// (<paramref name="additive"/>), which draws into the glow layer, or every other class, which draws into the scene.
    /// The count of groups drawn, or -1 when the arena is full; <paramref name="punched"/> says a group wrote depth.</summary>
    private static int VkPartGroups(CommandList side, VkPartState s, VkColourState c, Matrix4x4* v, Matrix4x4* p, Vector3 eye,
                                    bool lit, bool soft, int* viewport, float near, float far, int groups, bool additive,
                                    out bool punched)
    {
        int cls = -1, drew = 0, prevLoose = -1, prevPass = -1;
        long prevTex = -1;
        bool? cull = null;
        punched = false;
        // Hoist invariant per-layer loose block bytes: within one VkPartGroups call, only groupLit and Emissive vary.
        bool unlitBuilt = false, litBuilt = false;
        int unlitLastAt = -1, unlitEmis1At = -1, litLastAt = -1, litEmis1At = -1;
        float unlitLastEmis = float.NaN, litLastEmis = float.NaN;
        for (int gi = 0; gi < groups; gi++)
        {
            Particles.VkGroup g = Particles.VkGroupAt(gi);
            if (g.Parts == 0 || Particles.VkInGlow(g.Cls) != additive) continue;
            PipelineId pipe = s.Pipes[g.Cls];
            if (pipe.IsNull) continue;
            bool rebound = g.Cls != cls;
            if (rebound)
            {
                cls = g.Cls;
                side.SetPipeline(pipe);
                side.SetDepthState(VkPartDepth(cls));
                VkPartPushCut(side, cls);
            }
            if (VkPartCullMoves(ref cull, g.Cull, rebound))
                side.SetRasterState(new RasterState(g.Cull ? CullMode.Back : CullMode.None));
            bool groupLit = lit && cls == Particles.VkBlend;
            int loose = groupLit
                ? VkPartStageBlock(s, v, p, eye, g.Emissive, true, additive, soft, viewport, near, far,
                                   ref litBuilt, ref s.BaseLit, ref litLastAt, ref litEmis1At, ref litLastEmis)
                : VkPartStageBlock(s, v, p, eye, g.Emissive, false, additive, soft, viewport, near, far,
                                   ref unlitBuilt, ref s.BaseUnlit, ref unlitLastAt, ref unlitEmis1At, ref unlitLastEmis);
            int pass = groupLit ? VkArenaPass() : -1;
            if (loose < 0 || (groupLit && pass < 0)) return -1;
            if (loose != prevLoose || pass != prevPass || (long)g.Tex != prevTex)
            {
                VkPartBind(side, s, s.Prog!, c, loose, pass, g.Tex, soft);
                prevLoose = loose; prevPass = pass; prevTex = g.Tex;
            }
            side.Draw(g.Parts * 6, 1, g.Start * 6, 0);
            punched |= VkPartDepth(cls).Write;
            drew++;
        }
        return drew;
    }

    /// <summary>A class's alpha cut: GL's fAlphaDiscardValue, 0.2 for punch-through and off for every other.</summary>
    internal static float VkPartCut(int cls) => cls == Particles.VkPunch ? Particles.VkPunchCut : Particles.VkNoCut;

    /// <summary>A group's cut into the push block, where the translation puts uAlphaCut: a loose-block write would land
    /// nowhere, and the stage would discard by whatever cut the frame's last batch pushed (0.2 hard-cuts soft smoke).</summary>
    private static void VkPartPushCut(CommandList side, int cls)
    {
        var push = new VkBatchPush { AlphaCut = VkPartCut(cls) };
        side.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<VkBatchPush>(in push)));
    }

    /// <summary>Does a group set its cull? When it differs from the one last set, and after every pipeline bind: the bind
    /// restates the pipeline's own raster state, which culls nothing, so the cull set before it is gone.</summary>
    internal static bool VkPartCullMoves(ref bool? cull, bool groupCull, bool rebound)
    {
        if (rebound) cull = null;
        if (cull == groupCull) return false;
        cull = groupCull;
        return true;
    }

    /// <summary>Stage a particle group's loose block from a once-captured layer template, updating only <c>uEmissive</c>
    /// and reusing prior arena slices when emissive matches.</summary>
    private static int VkPartStageBlock(VkPartState s, Matrix4x4* view, Matrix4x4* proj, Vector3 eye,
                                        float emissive, bool lit, bool additive, bool soft, int* viewport, float near, float far,
                                        ref bool built, ref byte[] cache, ref int lastAt, ref int emis1At, ref float lastEmis)
    {
        VkProg p = s.Prog!;
        if (!built)
        {
            built = true;
            if (cache.Length != p.Block.Length) cache = new byte[p.Block.Length];
            VkPartFillBase(s, view, proj, eye, emissive, lit, additive, soft, viewport, near, far);
            p.Block.AsSpan().CopyTo(cache);
            lastAt = VkArena(cache);
            lastEmis = emissive;
            if (emissive == 1f) emis1At = lastAt;
            return lastAt;
        }
        if (emissive == lastEmis) return lastAt;
        if (emissive == 1f && emis1At >= 0) return emis1At;
        if (s.Emis >= 0)
            MemoryMarshal.Write(cache.AsSpan(p.Members[s.Emis].Offset), emissive);
        int at = VkArena(cache);
        lastAt = at; lastEmis = emissive;
        if (emissive == 1f) emis1At = at;
        return at;
    }

    /// <summary>Populate <see cref="VkProg.Block"/> once with the camera, fog, class switches and lit pass block for a
    /// particle layer's groups.</summary>
    private static void VkPartFillBase(VkPartState s, Matrix4x4* view, Matrix4x4* proj, Vector3 eye, float emissive,
                                       bool lit, bool additive, bool soft, int* viewport, float near, float far)
    {
        VkProg p = s.Prog!;
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.View, *view);
            LooseBlock.Set(s.Proj, *proj);
            LooseBlock.Set(s.Eye, [eye.X, eye.Y, eye.Z]);
            UploadFog(p.F);
            LooseBlock.Set(s.Add, additive ? 1 : 0);
            LooseBlock.Set(s.React, !(PostChain.Jittered && additive) ? 1 : 0);
            LooseBlock.Set(s.Lit, lit ? 1 : 0);
            LooseBlock.Set(s.Emis, emissive);
            LooseBlock.Set(s.Viz, Particles.VizMode);
            LooseBlock.Set(s.Soft, soft ? 1 : 0);
            if (lit)
            {
                BindPass(s.Cubes, viewport, near, far);
                if (!Particles.ShadowsOn) LooseBlock.Set(s.Cubes, 0);
                LooseBlock.Set(s.SunMedia, 1f);
                LooseBlock.Set(s.LocalMedia, 1f);
            }
        }
        finally { LooseBlock.EndCapture(); }
    }

    /// <summary>Say, once per texture and for the first few, that a group's texture has no Vulkan copy: its sprites
    /// draw on the white stand-in, as flat quads.</summary>
    private static void VkPartNoTex(VkPartState s, uint tex)
    {
        if (s.NoTexSaidN >= s.NoTexSaid.Length || Array.IndexOf(s.NoTexSaid, tex, 0, s.NoTexSaidN) >= 0) return;
        s.NoTexSaid[s.NoTexSaidN++] = tex;
        _log?.Always($"AlloyRenderer: particle texture {tex} has NO Vulkan copy -- its sprites draw on the white stand-in, as flat "
                   + $"untextured quads ({s.NoTex} such bind(s) so far)");
    }

    /// <summary>The pass's bind set: the loose and pass blocks, the record and order buffers, the group's texture (the
    /// white stand-in, counted, for one Vulkan has no copy of), the depth copy, and the stand-ins for the rest.</summary>
    private static void VkPartBind(CommandList side, VkPartState s, VkProg p, VkColourState c, int loose, int pass, uint tex, bool soft)
    {
        Span<BufferBinding> ubo = stackalloc BufferBinding[12];
        Span<BufferBinding> ssbo = stackalloc BufferBinding[16];
        Span<ImageBinding> sampled = stackalloc ImageBinding[48];
        int nu = 0, ns = 0, nt = 0;
        foreach (VkOpaque o in p.Opaques)
        {
            if (o.Set != 0) continue;
            switch (o.Kind)
            {
                case VkBindKind.UniformBlock:
                    ubo[nu++] = o.Binding == UboSlots.Loose ? new BufferBinding(o.Binding, c.Arena, loose, p.Block.Length)
                              : o.Binding == UboSlots.Pass && pass >= 0 ? new BufferBinding(o.Binding, c.Arena, pass, PassBytes)
                              : new BufferBinding(o.Binding, c.ZeroUbo);
                    break;
                case VkBindKind.StorageBlock:
                    ssbo[ns++] = new BufferBinding(o.Binding, VkPartStorage(o.Binding, _capturing, s.Recs, s.Idx, VkDeferredLights(),
                                                                            VkClusterCounts, VkClusterIdx, VkMovers) ?? c.ZeroSsbo);
                    break;
                case VkBindKind.Sampled when o.Name == "uTex":
                    ImageId img = tex != 0 ? VkTextures.Image((int)tex) : default;
                    SamplerId own = img.IsNull ? default : VkTextures.SamplerId((int)tex);
                    if (img.IsNull) { s.NoTex++; VkPartNoTex(s, tex); img = VkTextures.Image(OwnedTextures.WhiteTid()); }
                    sampled[nt++] = new ImageBinding(o.Binding, img.IsNull ? c.Tex2D : img, VkPartSampler(Particles.OwnedSampler, s.Samp, own));
                    break;
                case VkBindKind.Sampled when o.Name == "uSceneDepth" && soft:
                    sampled[nt++] = new ImageBinding(o.Binding, c.DepthRead);
                    break;
                case VkBindKind.Sampled:
                    sampled[nt++] = VkSampled(o, c, 0);
                    break;
            }
        }
        VkBindTally.Count(VkBindBy.Effects);
        side.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], default));
    }

    /// <summary>The particle stages as the colour pass draws them, translated for Vulkan.</summary>
    internal static VkProgramText VkPartText()
        => WorldDepth.Translate(ShaderResource.Tokens(ShaderSource.Get("cx_part_v.glsl")),
                                ShaderResource.Tokens(ShaderSource.Get("cx_part_f.glsl")), VkPrograms.Units);

    /// <summary>The buffer the particle stages read at storage <paramref name="binding"/>: the records, the draw order, and
    /// the frame's light table and froxel lists the lit vertex stage walks; null leaves the stand-in.</summary>
    internal static BufferId? VkPartStorage(uint binding, bool capturing, BufferId recs, BufferId idx, BufferId lights,
                                            BufferId counts, BufferId clIdx, BufferId movers)
        => binding switch
        {
            Particles.BindRecs => recs,
            Particles.BindIdx => idx,
            _ => VkLitTable(binding, capturing, lights, counts, clIdx, movers),
        };

    /// <summary>The sampler a group's texture is read through: its own (its levels and its wrap), or the pass's
    /// un-mipmapped clamp one under <c>particles.sampler</c> or for a texture that has none (the stand-in).</summary>
    internal static SamplerId VkPartSampler(bool owned, SamplerId pass, SamplerId texture)
        => owned || texture.IsNull ? pass : texture;

    /// <summary>Under the loading hold: step the particle program and its three class pipelines within
    /// <paramref name="deadlineTicks"/>. True when done (or disabled/refused).</summary>
    internal static bool VkPartPrewarmStep(VkBackend vk, long deadlineTicks, ExtenderLog log)
    {
        if (!Particles.VkOn) return true;
        VkPartState s = _vkPart;
        if (s.Dev != vk) _vkPart = s = new VkPartState { Dev = vk };
        if (s.Tried) return true;
        return VkPartAdvance(vk, s, deadlineTicks, log);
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
            s.Side ??= new CommandList("vulkan particles", PartArenaBytes, log);
            if (s.Samp.IsNull) s.Samp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.None, Wrap.Clamp));
            VkProg? p = VkBuild(vk, VkPartText(), "particles", false, log);
            if (p != null)
                LooseBlock.Resolve(p.Names, () =>
                {
                    s.View = LooseBlock.Loc("uView"); s.Proj = LooseBlock.Loc("uProj"); s.Eye = LooseBlock.Loc("uEye");
                    s.Add = LooseBlock.Loc("uAdditive"); s.React = LooseBlock.Loc("uReactOn"); s.Lit = LooseBlock.Loc("uLit");
                    s.Emis = LooseBlock.Loc("uEmissive"); s.Viz = LooseBlock.Loc("uViz"); s.Soft = LooseBlock.Loc("uSoftOn");
                    s.SunMedia = LooseBlock.Loc("uSunMedia"); s.LocalMedia = LooseBlock.Loc("uLocalMedia");
                    s.Cubes = LooseBlock.Loc("uLocalCubes");
                });
            s.Prog = p;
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
        while (s.PrewarmStep <= s.Pipes.Length)
        {
            int cls = s.PrewarmStep - 1;
            VkProg p = s.Prog!;
            var d = new PipelineDesc
            {
                Vs = p.Vs, Fs = p.Fs, Topo = Topology.Triangles, Raster = new RasterState(CullMode.None),
                Depth = VkPartDepth(cls), Label = $"{PipeFeatures.Particles}class {cls}",
            };
            d.Targets.ColorCount = 2;
            d.Targets.Colors[0] = Particles.VkInGlow(cls) ? Format.Rgba8 : Format.Rgba16F;
            d.Targets.Colors[1] = Format.R8;
            d.Targets.Depth = Format.D32F;
            d.Targets.Samples = 1;
            if (cls != Particles.VkPunch)
            {
                BlendFactor dst = cls == Particles.VkAdd ? BlendFactor.One : BlendFactor.OneMinusSrcAlpha;
                d.Blend[0] = new AttachmentBlend(true, BlendFactor.SrcAlpha, dst, BlendFactor.SrcAlpha, dst);
            }
            d.Blend[1] = ReactiveBlend(p);
            s.Pipes[cls] = vk.CreatePipeline(in d);
            if (s.Pipes[cls].IsNull)
            {
                for (int j = 0; j < s.Pipes.Length; j++) { vk.Destroy(s.Pipes[j]); s.Pipes[j] = default; }
                VkProgFree(vk, p);
                s.Prog = null;
                s.Tried = true;
                s.PrewarmStep = 4;
                log.Always("AlloyRenderer: the Vulkan particle program or a pipeline was REFUSED (logged above) -- no particles are "
                         + "drawn on Vulkan this session");
                return true;
            }
            s.PrewarmStep++;
            if (s.PrewarmStep <= s.Pipes.Length && Stopwatch.GetTimestamp() >= deadlineTicks) return false;
        }
        s.Tried = true;
        return true;
    }
}
