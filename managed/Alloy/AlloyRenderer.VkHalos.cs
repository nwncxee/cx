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
/// light's slot in a GPU fade buffer toward what it can see; the draw reads the slot the same frame. The draw records
/// through the world pass (its halos kind), each texture run one instanced plain batch; the probe stays here.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pass's program, its loose block's locations, its sampler slots and its buffers on one device.</summary>
    private sealed class VkHaloState
    {
        public VkBackend? Dev;
        public VkProg? Prog;
        public bool Tried, Live;
        public BufferId Recs;
        public long RecCap;
        public SamplerId Samp;
        public PipelineId Occ;
        public BufferId Fade;
        public long FadeCap;
        public int View = -1, Proj = -1, Viz = -1, Gain = -1, Textured = -1;
        /// <summary>The program's bindings of the flare texture and the depth copy; -1 when it declares none.</summary>
        public int FlareSlot = -1, DepthSlot = -1;
    }

    private static VkHaloState _vkHalo = new();

    /// <summary>The halos' blend: engine pair One, One -- added over the scene.</summary>
    private const int VkHaloBlend = 19;

    /// <summary>The halos test no depth (they have none): each is occluded per pixel against the copy it samples.</summary>
    private static DepthState VkHaloDepth => new(false, false, CompareOp.Always);

    /// <summary>Drop the compiled halo program and occlusion compute stage on <paramref name="vk"/> while preserving buffers
    /// and sampler (Rust holds the draw's pipeline).</summary>
    private static void VkHaloDropPrograms(VkBackend vk)
    {
        VkHaloState s = _vkHalo;
        if (s.Dev != vk) return;
        vk.Destroy(s.Occ); s.Occ = default;
        VkProgFree(vk, s.Prog); s.Prog = null;
        s.Tried = false;
    }

    /// <summary>The probe's workgroup: <c>local_size_x</c> in <c>cx_haloocc_c</c>.</summary>
    private const int VkHaloOccGroup = 64;
    /// <summary>The fade buffer's first size, in slots. ponytail: growing it makes a new, zeroed buffer, so every flare
    /// fades in again once; copy the old slots across if an area ever outgrows this.</summary>
    private const int VkHaloFadeSlots = 1024;

    /// <summary>The halos into <paramref name="cl"/> as their own pass, recorded through the world pass (its halos kind):
    /// each texture run of the staged elements one instanced plain batch. False only when the device refused an upload
    /// or the arena is full.</summary>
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
        int arena0 = c.ArenaUsed;
        VkWorldBegin(WorldKindHalos);
        int groups = 0, listed = 0, bare = 0, textured = -1, untextured = -1;
        for (int at = 0; at < n;)
        {
            uint tex = Halos.VkTex(at);
            int run = 1;
            while (at + run < n && Halos.VkTex(at + run) == tex) run++;
            ImageId img = tex != 0 ? VkTextures.Image((int)tex) : default;
            int added = VkHaloAdd(s, c, at, run, img, in view, in proj, ref textured, ref untextured);
            if (added < 0) { VkWorldAbandon(arena0); return false; }
            if (added > 0)
            {
                groups++;
                listed += run;
                if (img.IsNull) bare += run;
            }
            at += run;
        }
        if (groups == 0) { VkWorldAbandon(arena0); return true; }
        if (!VkHaloFlush(cl, c, arena0, VkReactiveAttach(c), viewport[2], viewport[3])) return true;
        Halos.VkDrawn(listed, groups, bare);
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan halos are LIVE -- {listed} flare element(s) in {groups} texture group(s), "
                     + $"occluded per pixel and faded by the occlusion probe over {Halos.FadeSlots} light slot(s)");
        }
        return true;
    }

    /// <summary>Elements <paramref name="at"/>..+<paramref name="run"/>, which share flare <paramref name="img"/> (null:
    /// the untextured disc), join the pass as one instanced batch with its own bind: the loose block of their kind,
    /// staged on its first use this frame into <paramref name="textured"/> or <paramref name="untextured"/>, the record
    /// and fade buffers, the flare and the depth copy. 1 when it joined, 0 when the program was refused, -1 when the
    /// arena is full.</summary>
    private static int VkHaloAdd(VkHaloState s, VkColourState c, int at, int run, ImageId img, in Matrix4x4 view,
                                 in Matrix4x4 proj, ref int textured, ref int untextured)
    {
        VkProg p = s.Prog!;
        ref int loose = ref img.IsNull ? ref untextured : ref textured;
        if (loose < 0) loose = VkHaloLoose(p, s, view, proj, textured: !img.IsNull);
        if (loose < 0) return -1;
        Span<ImageBinding> own = stackalloc ImageBinding[2];
        int k = 0;
        if (!img.IsNull && s.FlareSlot >= 0) own[k++] = new ImageBinding((uint)s.FlareSlot, img, s.Samp);
        if (s.DepthSlot >= 0) own[k++] = new ImageBinding((uint)s.DepthSlot, c.DepthRead);
        ReadOnlySpan<BufferBinding> storage = [new(Halos.VkBind, s.Recs), new(SsboSlots.HaloFade, s.Fade)];
        if (!VkWorldOwnBind(p, loose, storage, -1, 0, own[..k])) return 0;
        VkWorldInstanced(at, run, 4, VkHaloDepth, VkTargets.Halos, VkHaloBlend);
        return 1;
    }

    /// <summary>The gathered halos recorded into <paramref name="cl"/> over the scene colour and the mask
    /// <paramref name="react"/>, with no depth: false (logged by Rust) when the recording was refused.</summary>
    private static bool VkHaloFlush(CommandList cl, VkColourState c, int arena0, in ColorAttachment react, int w, int h)
    {
        ReadOnlySpan<ColorAttachment> colors = [new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default), react];
        return VkWorldFlush(cl, c, arena0, colors, default, w, h, indirect: false, phase: 0, writesDepth: false);
    }

    /// <summary>The halos' loose block for a draw with or without an authored texture, staged in this frame's arena
    /// on first use of its kind. The group's first element rides the draw's <c>firstInstance</c>, so nothing else in
    /// the block varies by group and a pass stages one slice per kind it draws. Negative when the arena is full.</summary>
    private static int VkHaloLoose(VkProg p, VkHaloState s, in Matrix4x4 view, in Matrix4x4 proj, bool textured)
    {
        Array.Clear(p.Block);
        LooseBlock.Capture(p.Members, p.Block);
        try
        {
            LooseBlock.Set(s.View, view);
            LooseBlock.Set(s.Proj, proj);
            LooseBlock.Set(s.Viz, Effects.HaloViz.V);
            LooseBlock.Set(s.Gain, Effects.Halos.V);
            LooseBlock.Set(s.Textured, textured ? 1 : 0);
        }
        finally { LooseBlock.EndCapture(); }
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

    /// <summary>The program, its additive, depth-less pipeline (in Rust's cache) and the occlusion probe, made once per
    /// device; a refusal of either sits the halos out.</summary>
    private static bool VkHaloEnsure(VkBackend vk, VkHaloState s, ExtenderLog log)
    {
        if (s.Tried) return s.Prog != null;
        s.Tried = true;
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
            if (s.Occ.IsNull) { VkProgFree(vk, p); p = null; }
        }
        s.Prog = p;
        if (p == null) log.Always("AlloyRenderer: the Vulkan halo program or its occlusion probe was REFUSED (logged above) -- no halos on Vulkan this session");
        return p != null;
    }

    /// <summary>The world's sampler units with the halo's flare on the diffuse one.</summary>
    private static System.Collections.Generic.Dictionary<string, uint> VkHaloUnits()
    {
        var units = new System.Collections.Generic.Dictionary<string, uint>(VkPrograms.Units) { ["uFlare"] = TextureSlots.Diffuse };
        units.Remove("uTex");
        return units;
    }

    /// <summary>The halo program from its two stages' text.</summary>
    private static VkProgramText VkHaloText(string vs, string fs) => VkPrograms.Own(vs, fs, VkHaloUnits());

    private static VkProg? BuildHaloProg(VkBackend vk, VkHaloState s, string vs, string fs, ExtenderLog log)
    {
        VkProg? p = VkBuild(vk, VkHaloText(vs, fs), "halos", false, log);
        if (p == null) return null;
        LooseBlock.Resolve(p.Names, () =>
        {
            s.View = LooseBlock.Loc("uView"); s.Proj = LooseBlock.Loc("uProj"); s.Viz = LooseBlock.Loc("uViz");
            s.Gain = LooseBlock.Loc("uGain"); s.Textured = LooseBlock.Loc("uTextured");
        });
        s.FlareSlot = VkPartSlot(p, "uFlare");
        s.DepthSlot = VkPartSlot(p, "uSceneDepth");
        if (VkWorldPlainPipeline(vk, p, strip: true, VkTargets.Halos, VkHaloBlend)) return p;
        VkProgFree(vk, p);
        return null;
    }
}
