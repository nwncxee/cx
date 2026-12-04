using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The light halos (<see cref="PassId.HalosOwned"/>) on Vulkan: <see cref="Halos"/>' staged flare elements, one
/// instanced quad each, added over the scene colour with no depth test, each occluded per pixel against a depth copy
/// as GL's stage does. Each light's chain is faded by the occlusion probe, a compute over the same copy that walks the
/// light's slot in a GPU fade buffer toward what it can see; the draw reads the slot the same frame.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pass's program, pipeline and buffer on one device.</summary>
    private sealed class VkHaloState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        public PipelineId Pipe;
        public bool Tried, Live;
        public BufferId Recs;
        public long RecCap;
        public SamplerId Samp;
        public CommandList? Side;
        public PipelineId Occ;
        public BufferId Fade;
        public long FadeCap;
        public int View = -1, Proj = -1, Viz = -1, Gain = -1, Textured = -1;
    }

    private static VkHaloState _vkHalo = new();

    /// <summary>Drop the compiled halo program, occlusion compute stage and pipeline on <paramref name="vk"/> while preserving buffers and sampler.</summary>
    private static void VkHaloDropPrograms(VkBackend vk)
    {
        VkHaloState s = _vkHalo;
        if (s.Dev != vk) return;
        vk.Destroy(s.Pipe); s.Pipe = default;
        vk.Destroy(s.Occ); s.Occ = default;
        VkProgFree(vk, s.Prog); s.Prog = null;
        s.Tried = false;
    }

    /// <summary>The probe's workgroup: <c>local_size_x</c> in <c>cx_haloocc_c</c>.</summary>
    private const int VkHaloOccGroup = 64;
    /// <summary>The fade buffer's first size, in slots. ponytail: growing it makes a new, zeroed buffer, so every flare
    /// fades in again once; copy the old slots across if an area ever outgrows this.</summary>
    private const int VkHaloFadeSlots = 1024;

    /// <summary>The halos into <paramref name="cl"/> as their own pass; false only when the device refused an upload or
    /// the arena is full.</summary>
    private static bool VkHaloPass(VkBackend vk, CommandList cl, VkColourState c, in Matrix4x4 view, in Matrix4x4 proj,
                                   int* viewport, ExtenderLog log)
    {
        VkHaloState s = _vkHalo;
        if (s.Dev != vk) _vkHalo = s = new VkHaloState { Dev = vk };
        ReadOnlySpan<HaloRec> recs = Halos.VkRecords;
        int n = recs.Length;
        if (_capturing || n == 0 || !Effects.HalosOn || c.DepthRead.IsNull || !VkHaloEnsure(vk, s, log)) return true;
        ReadOnlySpan<byte> bytes = MemoryMarshal.AsBytes(recs);
        if (!HeldBuffer.Doubled(vk, ref s.Recs, ref s.RecCap, Math.Max(bytes.Length, 64), BufferUse.Storage, MemoryKind.Upload, "vk halos")) return false;
        cl.UpdateBuffer(s.Recs, 0, bytes);
        VkCopyDepth(cl, c);
        ReadOnlySpan<ImageId> read = [c.DepthRead];
        cl.ReadImages(read);
        if (!VkHaloOcclude(vk, cl, s, c, view, proj, n)) return false;
        CommandList side = s.Side!;
        side.Reset();
        int arena0 = c.ArenaUsed;
        side.SetViewport(0, 0, viewport[2], viewport[3]);
        side.SetPipeline(s.Pipe);
        VkProg p = s.Prog!;
        int groups = 0, bare = 0, textured = -1, untextured = -1;
        for (int at = 0; at < n;)
        {
            uint tex = Halos.VkTex(at);
            int run = 1;
            while (at + run < n && Halos.VkTex(at + run) == tex) run++;
            ImageId img = tex != 0 ? VkTextures.Image((int)tex) : default;
            if (img.IsNull && untextured < 0) untextured = VkHaloLoose(p, s, view, proj, textured: false);
            if (!img.IsNull && textured < 0) textured = VkHaloLoose(p, s, view, proj, textured: true);
            int loose = img.IsNull ? untextured : textured;
            if (loose < 0) return false;
            Span<ImageBinding> sampled = stackalloc ImageBinding[8];
            Span<BufferBinding> ubo = stackalloc BufferBinding[4];
            Span<BufferBinding> ssbo = stackalloc BufferBinding[4];
            int nt = 0, nu = 0, ns = 0;
            foreach (VkOpaque o in p.Opaques)
            {
                if (o.Set != 0) continue;
                if (o.Kind == VkBindKind.UniformBlock && nu < ubo.Length)
                    ubo[nu++] = o.Binding == UboSlots.Loose ? new BufferBinding(o.Binding, c.Arena, loose, p.Block.Length) : new BufferBinding(o.Binding, c.ZeroUbo);
                else if (o.Kind == VkBindKind.StorageBlock && ns < ssbo.Length)
                    ssbo[ns++] = new BufferBinding(o.Binding, o.Binding == Halos.VkBind ? s.Recs
                                                            : o.Binding == SsboSlots.HaloFade ? s.Fade : c.ZeroSsbo);
                else if (o.Kind == VkBindKind.Sampled && nt < sampled.Length)
                    sampled[nt++] = o.Name == "uSceneDepth" ? new ImageBinding(o.Binding, c.DepthRead)
                                  : o.Name == "uFlare" && !img.IsNull ? new ImageBinding(o.Binding, img, s.Samp)
                                  : VkSampled(o, c, 0);
            }
            VkBindTally.Count(VkBindBy.Effects);
            side.BindSet(0, new BindSet(ubo[..nu], ssbo[..ns], sampled[..nt], default));
            // the group's first element IS the draw's firstInstance: the stage reads it as gl_BaseInstance
            side.Draw(4, run, 0, at);
            if (img.IsNull) bare += run;
            groups++;
            at += run;
        }
        ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), VkReactiveAttach(c)];
        VkFlushPass(cl, side, arena0, new RenderPassDesc(colors));
        Halos.VkDrawn(n, groups, bare);
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan halos are LIVE -- {n} flare element(s) in {groups} texture group(s), "
                     + $"occluded per pixel and faded by the occlusion probe over {Halos.FadeSlots} light slot(s)");
        }
        return true;
    }

    /// <summary>The halos' loose block for a draw with or without an authored texture, staged in this frame's arena
    /// on first use of its kind. The group's first element rides the draw's <c>firstInstance</c>, so nothing else in
    /// the block varies by group and a pass stages one slice per kind it draws. Negative when the arena is full.</summary>
    private static int VkHaloLoose(VkProg p, VkHaloState s, in Matrix4x4 view, in Matrix4x4 proj, bool textured)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        LooseBlock.Set(s.View, view);
        LooseBlock.Set(s.Proj, proj);
        LooseBlock.Set(s.Viz, Effects.HaloViz.V);
        LooseBlock.Set(s.Gain, Effects.Halos.V);
        LooseBlock.Set(s.Textured, textured ? 1 : 0);
        LooseBlock.EndCapture();
        return VkArena(p.Block);
    }

    /// <summary>The occlusion probe over this frame's <paramref name="n"/> elements, ahead of the draw that reads its
    /// fades; false only when the device refused the fade buffer.</summary>
    private static bool VkHaloOcclude(VkBackend vk, CommandList cl, VkHaloState s, VkColourState c, in Matrix4x4 view,
                                      in Matrix4x4 proj, int n)
    {
        long bytes = (long)Math.Max(Halos.FadeSlots, VkHaloFadeSlots) * sizeof(float);
        if (s.Fade.IsNull || bytes > s.FadeCap)
        {
            vk.Destroy(s.Fade);
            s.FadeCap = Math.Max(bytes, s.FadeCap * 2);
            s.Fade = vk.CreateBuffer(new BufferDesc(s.FadeCap, BufferUse.Storage, MemoryKind.Device, "vk halo fades"));
            if (s.Fade.IsNull) { s.FadeCap = 0; return false; }
        }
        if (Halos.TakeFadeReset()) cl.ZeroBuffer(s.Fade);
        Halos.OccConsts push = Halos.OccPush(view, proj, n, Halos.FadeStep(FrameDelta.Delta(FrameDelta.DtFloor)));
        ReadOnlySpan<BufferBinding> ssbo = [new(SsboSlots.Halos, s.Recs), new(SsboSlots.HaloFade, s.Fade)];
        cl.SetPipeline(s.Occ);
        VkBindTally.Count(VkBindBy.Effects);
        cl.BindSet(0, new BindSet(default, ssbo, [new ImageBinding(0, c.DepthRead)], default));
        cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<Halos.OccConsts>(in push)));
        cl.Dispatch((n + VkHaloOccGroup - 1) / VkHaloOccGroup);
        return true;
    }

    /// <summary>The program, its additive, depth-less pipeline and the occlusion probe, made once per device; a refusal
    /// of either sits the halos out.</summary>
    private static bool VkHaloEnsure(VkBackend vk, VkHaloState s, ExtenderLog log)
    {
        if (s.Tried) return s.Prog != null;
        s.Tried = true;
        s.Side ??= new CommandList("vulkan halos", 1 << 14, log);
        if (s.Samp.IsNull) s.Samp = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Linear, Wrap.Clamp));
        (string vs, string fs) = Halos.VkTexts(log);
        VkProg? p = BuildHaloProg(vk, s, vs, fs, log);
        if (p == null)
        {
            (string ev, string ef) = Halos.VkTexts(log, embeddedOnly: true);
            if (ev != vs || ef != fs)
            {
                log.Always("AlloyRenderer: halos' shader override did not build (logged above) -- falling back to the embedded stage");
                NotePassShaderFallback("halos");
                p = BuildHaloProg(vk, s, ev, ef, log);
            }
        }
        if (p != null)
        {
            s.Occ = vk.CreateCompute(ShaderSource.Get(Halos.OccCs + ".glsl"), "vk halo occlusion");
            if (s.Occ.IsNull) { vk.Destroy(s.Pipe); s.Pipe = default; VkProgFree(vk, p); p = null; }
        }
        s.Prog = p;
        if (p == null) log.Always("AlloyRenderer: the Vulkan halo program or its occlusion probe was REFUSED (logged above) -- no halos on Vulkan this session");
        return p != null;
    }

    private static VkProg? BuildHaloProg(VkBackend vk, VkHaloState s, string vs, string fs, ExtenderLog log)
    {
        var units = new System.Collections.Generic.Dictionary<string, uint>(VkPrograms.Units) { ["uFlare"] = TextureSlots.Diffuse };
        units.Remove("uTex");
        VkProgramText t = WorldDepth.Translate(ShaderResource.Tokens(vs), ShaderResource.Tokens(fs), units);
        VkProg? p = VkBuild(vk, t, "halos", false, log);
        if (p == null) return null;
        LooseBlock.Resolve(p.Names, () =>
        {
            s.View = LooseBlock.Loc("uView"); s.Proj = LooseBlock.Loc("uProj"); s.Viz = LooseBlock.Loc("uViz");
            s.Gain = LooseBlock.Loc("uGain"); s.Textured = LooseBlock.Loc("uTextured");
        });
        var d = new PipelineDesc
        {
            Vs = p.Vs, Fs = p.Fs, Topo = Topology.TriangleStrip, Raster = new RasterState(CullMode.None),
            Depth = new DepthState(false, false, CompareOp.Always), Label = "vk halos",
        };
        d.Targets.ColorCount = 2;
        d.Targets.Colors[0] = Format.Rgba16F;
        d.Targets.Colors[1] = Format.R8;
        d.Targets.Samples = 1;
        d.Blend[0] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendFactor.One);
        d.Blend[1] = ReactiveBlend(p);
        s.Pipe = vk.CreatePipeline(in d);
        if (s.Pipe.IsNull) { VkProgFree(vk, p); return null; }
        return p;
    }
}
