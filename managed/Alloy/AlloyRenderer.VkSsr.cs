using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;
using Vortice.Vulkan;

namespace CX.Alloy;

/// <summary>
/// The screen-space reflections (<see cref="PassId.Reflections"/>) on Vulkan: the colour pass writes <see cref="Ssr"/>'s
/// record pair, then after the deferred walk compute builds the hi-Z pyramid and colour mips, the trace finds a hit per
/// block, the full-res resolve weighs its own and its neighbours' hits against the probe and the planar mirror, and the
/// temporal pass blends that over its own history and adds it onto the scene colour.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>The pass's programs and targets on one device, replaced whole with the device.</summary>
    private sealed class VkSsrState
    {
        public VkBackend? Dev;
        public PipelineId HiZ, HiZHalf, Mip;
        public GuiVkProg? Trace, Res, Hist;
        public bool Tried, Live, Armed;
        public ImageId RecN, RecW, Pyr, Col, Out, Resolved;
        public int W, H, Levels, ColLevels, ColShift, BlkShift, Ow, Oh;
        /// <summary>The history pair, <see cref="HistAt"/> the one last frame wrote; <see cref="HistValid"/> = it holds
        /// that frame's, seen through <see cref="PrevVp"/>.</summary>
        public ImageId Hist0, Hist1;
        public int HistAt;
        public bool HistValid;
        /// <summary>The history pair's move-backs as last seen.</summary>
        public int HistMoves;
        public Matrix4x4 PrevVp;
        /// <summary>The mirror: its draw target and depth, the mip chain the trace samples, at <see cref="PlW"/> x
        /// <see cref="PlH"/>; <see cref="PlOn"/> = this frame's chain holds the mirror at <see cref="PlZ"/>.</summary>
        public ImageId PlCol, PlDepth, PlMip;
        public int PlW, PlH, PlLevels;
        public bool PlOn, PlFailed, PlLive, PlCulled, PlSourceSaid;
        public float PlZ;
        public SamplerId Point, Trilinear;
        public PipelineId TracePipe, ResPipe, HistPipe;
        public int TProj = -1, TInvProj = -1, TView = -1, TNf = -1, TSsr = -1, TFrame = -1;
        public int RInvProj = -1, RView = -1, RInvView = -1, RNf = -1, RCap = -1, RProbeMips = -1, RShift = -1, RPlane = -1, RColShift = -1, RFrame = -1;
        /// <summary>The history pass's cx.shader "tblend" inputs: the view-projection, the inverse view, the capture flag and the
        /// loose plugin parameters.</summary>
        public int PCurVp = -1, PInvView = -1, PCapture = -1, PPlug = -1;
        public int PInvProj = -1, PPrevVpView = -1, PHistOn = -1;
        /// <summary>Asynchronous 1-word ring scanning <c>RecW</c>/<c>RecN</c> so completely dry frames skip the SSR passes.</summary>
        public PipelineId DryPipe;
        public BufferId DryDev, DryRead;
        public int DryGroup, DryEpoch, DryCursor;
        public readonly bool[] DryPending = new bool[SsrDrySlots];
        public uint DryCount;
        public bool DryValid;
        public float DryCap = -1f;
    }

    private const int SsrDrySlots = 4;

    [StructLayout(LayoutKind.Sequential)]
    private struct SsrDryPush { public float Cap; }

    private static readonly Action<int, bool> VkSsrDryLanded = OnVkSsrDryLanded;

    private static VkSsrState _vkSsr = new();

    /// <summary>Drop all compiled Vulkan SSR programs and pipelines on <paramref name="vk"/> while preserving targets and samplers.</summary>
    private static void VkSsrDropPrograms(VkBackend vk)
    {
        VkSsrState s = _vkSsr;
        if (s.Dev != vk) return;
        vk.Destroy(s.HiZ); vk.Destroy(s.Mip);
        vk.Destroy(s.TracePipe); vk.Destroy(s.ResPipe); vk.Destroy(s.HistPipe);
        s.HiZ = s.Mip = s.TracePipe = s.ResPipe = s.HistPipe = default;
        s.Trace?.Destroy(vk); s.Res?.Destroy(vk); s.Hist?.Destroy(vk);
        s.Trace = s.Res = s.Hist = null;
        s.Tried = false;
    }

    /// <summary>How the record pair and the stages after it are reached: the colour pass attaches each, and the trace
    /// and resolve sample them.</summary>
    internal const ImageUse SsrAttach = ImageUse.Sampled | ImageUse.ColorTarget;

    /// <summary>The two features <see cref="SsrAttach"/> stands for that the record pair asks of no format: every
    /// stage reads it through <c>Point</c>, and the colour pass writes it with blend off.</summary>
    internal const VkFormatFeatureFlags SsrRecUnneeded = VkFormatFeatureFlags.SampledImageFilterLinear
                                                       | VkFormatFeatureFlags.ColorAttachmentBlend;

    /// <summary>The weight half of the record pair, whose format <see cref="VkColourState.SsrRecW"/> settles.</summary>
    internal const string SsrRecWLabel = "vk ssr record w";

    /// <summary>Ahead of the colour pass: the programs and targets at the frame's size, armed when the reflections are
    /// on and the pass writes the G-buffer -- the record pair rides that attachment set. False = no records this frame.</summary>
    private static bool VkSsrArm(VkBackend vk, int w, int h, bool gbuf, int viz, ExtenderLog log)
    {
        VkSsrState s = _vkSsr;
        if (s.Dev != vk) _vkSsr = s = new VkSsrState { Dev = vk };
        s.Armed = false;
        // a capture draws into a cube between this frame's and the next: the history stays the screen's
        if (_capturing) return false;
        bool want = gbuf && viz == 0 && Lighting.Ssr.V;
        // a frame without the pass leaves the history a frame behind
        s.HistValid &= want;
        if (!want) { s.DryValid = false; s.DryEpoch = (s.DryEpoch + 1) & 0x0FFFFFFF; }
        if (!want || !VkSsrEnsure(vk, s, log)) return false;
        if (!VkSsrTargets(vk, s, w, h, Lighting.SsrDetail.V, log)) return false;
        VkSsrFollow(vk, s);
        s.Armed = true;
        return true;
    }

    /// <summary>The record pair's two colour attachments, cleared: a zero view depth is "no record".</summary>
    private static void VkSsrAttachments(Span<ColorAttachment> colors)
    {
        VkSsrState s = _vkSsr;
        colors[SsrRecFirst] = new ColorAttachment(s.RecN, 0, 0, LoadOp.Clear, StoreOp.Store, default);
        colors[SsrRecFirst + 1] = new ColorAttachment(s.RecW, 0, 0, LoadOp.Clear, StoreOp.Store, default);
    }

    /// <summary>After the deferred walk: the pyramid, the colour copy's chain, the trace, the resolve, and the temporal
    /// pass into its history and the scene colour. Nothing unless <see cref="VkSsrArm"/> armed this frame.</summary>
    private static void VkSsrRun(VkBackend vk, CommandList cl, in Matrix4x4 vp, in Matrix4x4 view, in Matrix4x4 proj, int* viewport,
                                 float near, float far, bool mirror, ExtenderLog log)
    {
        VkSsrState s = _vkSsr;
        if (!s.Armed) return;
        s.Armed = false;
        if (!Matrix4x4.Invert(proj, out Matrix4x4 invProj) || !Matrix4x4.Invert(view, out Matrix4x4 invView)) return;
        float cap = Lighting.SsrRough.V;
        if (MathF.Abs(s.DryCap - cap) > 1e-4f) { s.DryCap = cap; s.DryValid = false; s.DryEpoch = (s.DryEpoch + 1) & 0x0FFFFFFF; }
        // While reflective pixels are present, sample 1-in-8 frames to detect when the view goes dry;
        // once dry, scan every frame so newly wetted areas activate immediately.
        if (!s.DryValid || s.DryCount == 0u || (_frameSeq & 7) == 0)
            VkSsrDryScan(cl, s, cap);
        s.PlOn = mirror && VkPlanarPass(vk, cl, s, vp, viewport, near, far, log);
        if (s.DryValid && s.DryCount == 0u && !s.PlOn)
        {
            s.HistValid = false;
            return;
        }
        VkColourState c = _vkc;
        int arena0 = c.ArenaUsed;
        GuiVkProg tr = s.Trace!, rs = s.Res!, hs = s.Hist!;
        int frame = _frameSeq;
        Array.Clear(tr.Block);
        LooseBlock.Capture(tr.Members, tr.Block);
        LooseBlock.Set(s.TProj, proj);
        LooseBlock.Set(s.TInvProj, invProj);
        LooseBlock.Set(s.TView, view);
        LooseBlock.Set(s.TNf, [near, far]);
        LooseBlock.Set(s.TSsr, [Lighting.SsrRough.V, Ssr.Steps[s.BlkShift], s.BlkShift, s.BlkShift]);
        LooseBlock.Set(s.TFrame, frame);
        LooseBlock.EndCapture();
        int trAt = VkArena(tr.Block);
        Array.Clear(rs.Block);
        LooseBlock.Capture(rs.Members, rs.Block);
        LooseBlock.Set(s.RInvProj, invProj);
        LooseBlock.Set(s.RView, view);
        LooseBlock.Set(s.RInvView, invView);
        LooseBlock.Set(s.RNf, [near, far]);
        LooseBlock.Set(s.RCap, Lighting.SsrRough.V);
        LooseBlock.Set(s.RProbeMips, (float)VkProbeMips);
        LooseBlock.Set(s.RShift, s.BlkShift);
        LooseBlock.Set(s.RColShift, s.ColShift);
        LooseBlock.Set(s.RPlane, [s.PlOn ? s.PlZ : 0f, s.PlOn ? 1f : 0f, 0f, 0f]);
        LooseBlock.Set(s.RFrame, frame);
        LooseBlock.EndCapture();
        int rsAt = VkArena(rs.Block);
        Array.Clear(hs.Block);
        LooseBlock.Capture(hs.Members, hs.Block);
        LooseBlock.Set(s.PInvProj, invProj);
        LooseBlock.Set(s.PPrevVpView, invView * s.PrevVp);
        LooseBlock.Set(s.PInvView, invView);
        LooseBlock.Set(s.PHistOn, s.HistValid ? 1 : 0);
        LooseBlock.Set(s.PCapture, _capturing ? 1 : 0);
        LooseBlock.Set(s.PCurVp, vp);
        UploadPlugLoose(s.PPlug);
        LooseBlock.EndCapture();
        int hsAt = VkArena(hs.Block);
        if (trAt < 0 || rsAt < 0 || hsAt < 0) return;
        int len = (c.ArenaUsed - arena0 + 3) & ~3;
        cl.UpdateBuffer(c.Arena, arena0, c.ArenaBytes.AsSpan(arena0, Math.Min(len, ArenaCap - arena0)));

        var nf = new Vector2(near, far);
        int hiShift = Math.Min(s.BlkShift, 1);
        VkSpdChain(cl, hiShift > 0 ? s.HiZHalf : s.HiZ, c.Depth, s.Point, s.Pyr,
                   Math.Max(s.W >> hiShift, 1), Math.Max(s.H >> hiShift, 1), s.Levels, nf);
        VkSpdChain(cl, s.Mip, c.Hdr, c.Linear, s.Col, Math.Max(s.W >> s.ColShift, 1), Math.Max(s.H >> s.ColShift, 1),
                   s.ColLevels, nf);
        // the mirror's chain off its draw, through the colour copy's downsampler: never more levels than that copy
        if (s.PlOn) VkSpdChain(cl, s.Mip, s.PlCol, c.Linear, s.PlMip, s.PlW, s.PlH, s.PlLevels, nf);
        ImageId prev = s.HistAt == 0 ? s.Hist0 : s.Hist1, next = s.HistAt == 0 ? s.Hist1 : s.Hist0;
        ReadOnlySpan<ImageId> read = [s.Pyr, s.Col, s.RecN, s.RecW, c.Depth, s.PlOn ? s.PlMip : s.Col, prev];
        cl.ReadImages(read);
        VkSsrDraw(cl, tr, s.TracePipe, trAt, [new(s.Out, 0, 0, LoadOp.DontCare, StoreOp.Store, default)], s.Ow, s.Oh);
        cl.ReadImages([s.Out]);
        VkSsrDraw(cl, rs, s.ResPipe, rsAt, [new(s.Resolved, 0, 0, LoadOp.DontCare, StoreOp.Store, default)], s.W, s.H);
        cl.ReadImages([s.Resolved]);
        VkSsrDraw(cl, hs, s.HistPipe, hsAt, [new(next, 0, 0, LoadOp.Clear, StoreOp.Store, default),
                                            new(c.Hdr, 0, 0, LoadOp.Load, StoreOp.Store, default)], s.W, s.H);
        s.HistAt ^= 1;
        s.HistValid = true;
        s.PrevVp = vp;
        if (!s.Live)
        {
            s.Live = true;
            log.Always($"AlloyRenderer: the Vulkan screen-space reflections are LIVE -- {s.W}x{s.H} records, a {s.Levels}-level "
                     + $"hi-Z in {SpdPasses(s.Levels)} dispatch(es), the colour copy at 1/{1 << s.ColShift} with {s.ColLevels} mips in "
                     + $"{SpdPasses(s.ColLevels)}, a ray per {1 << s.BlkShift}x{1 << s.BlkShift} "
                     + $"block ({s.Ow}x{s.Oh}), resolved and kept over frames at {s.W}x{s.H}");
        }
        if (s.PlOn && !s.PlLive)
        {
            s.PlLive = true;
            log.Always($"AlloyRenderer: the Vulkan planar mirror is LIVE -- the opaque set mirrored across the ground at the "
                     + $"player's feet into {s.PlW}x{s.PlH}, {s.PlLevels} mips");
        }
    }

    /// <summary>One full-screen triangle of <paramref name="p"/> into <paramref name="colors"/>, each sampler on the image
    /// its name says, the history on last frame's, the probe on the live cube and the mirror on its chain (else their
    /// stand-ins).</summary>
    private static void VkSsrDraw(CommandList cl, GuiVkProg p, PipelineId pipe, int at, ReadOnlySpan<ColorAttachment> colors,
                                  int w, int h)
    {
        if (pipe.IsNull) return;
        VkSsrState s = _vkSsr;
        VkColourState c = _vkc;
        Span<BufferBinding> ubo = stackalloc BufferBinding[4];
        Span<ImageBinding> img = stackalloc ImageBinding[10];
        int nu = 0, n = 0;
        foreach (VkOpaque o in p.Opaques)
        {
            if (o.Set != 0) continue;
            if (o.Kind == VkBindKind.UniformBlock)
            {
                ubo[nu++] = VkProbeSh(o.Binding) is { } sh ? sh
                          : o.Binding == UboSlots.Loose ? new BufferBinding(o.Binding, c.Arena, at, p.Block.Length)
                                                        : new BufferBinding(o.Binding, c.ZeroUbo);
                continue;
            }
            if (o.Kind != VkBindKind.Sampled || n == img.Length) continue;
            img[n++] = o.Name switch
            {
                "uDepth" => new ImageBinding(o.Binding, c.Depth, s.Point),
                "uColor" => new ImageBinding(o.Binding, s.Col, s.Trilinear),
                "uHiZ" => new ImageBinding(o.Binding, s.Pyr, s.Point),
                "uRecN" => new ImageBinding(o.Binding, s.RecN, s.Point),
                "uRecW" => new ImageBinding(o.Binding, s.RecW, s.Point),
                "uTrace" => new ImageBinding(o.Binding, s.Out, s.Point),
                "uRes" => new ImageBinding(o.Binding, s.Resolved, s.Point),
                "uHist" => new ImageBinding(o.Binding, s.HistAt == 0 ? s.Hist0 : s.Hist1, c.Linear),
                "uProbe" => VkProbeImage(o) ?? new ImageBinding(o.Binding, c.TexCube, c.Linear),
                "uPlanar" when s.PlOn => new ImageBinding(o.Binding, s.PlMip, s.Trilinear),
                _ => new ImageBinding(o.Binding, c.Tex2D, c.Linear),
            };
        }
        cl.BeginRenderPass(new RenderPassDesc(colors));
        cl.SetPipeline(pipe);
        cl.SetViewport(0, 0, w, h);
        VkBindTally.Count(VkBindBy.Post);
        cl.BindSet(0, new BindSet(ubo[..nu], default, img[..n], default));
        cl.Draw(3);
        cl.EndRenderPass();
    }

    /// <summary>The five programs, two samplers and three pipelines, once per device; a refusal is said once and the
    /// reflections sit the session out on Vulkan.</summary>
    private static bool VkSsrEnsure(VkBackend vk, VkSsrState s, ExtenderLog log)
    {
        if (s.Tried) return s.Hist != null;
        s.Tried = true;
        s.HiZ = VkSpdPipe(vk, true, "vk ssr hi-Z", log);
        s.HiZHalf = VkSsrHiZHalfPipe(vk, log);
        s.Mip = VkSpdPipe(vk, false, "vk ssr colour chain", log);
        s.Trace = PostChainVk.Program(vk, PostChain.FullscreenVs, ShaderSource.Get("cx_ssrtrace_f.glsl"), "ssr trace", p =>
        {
            s.TProj = p.Loc("uProj"); s.TInvProj = p.Loc("uInvProj"); s.TView = p.Loc("uView");
            s.TNf = p.Loc("uNf"); s.TSsr = p.Loc("uSsr"); s.TFrame = p.Loc("uFrame");
        }, log);
        s.Res = PostChainVk.Program(vk, PostChain.FullscreenVs, ShaderSource.Get("cx_ssrres_f.glsl"), "ssr resolve", p =>
        {
            s.RInvProj = p.Loc("uInvProj"); s.RView = p.Loc("uView"); s.RInvView = p.Loc("uInvView"); s.RNf = p.Loc("uNf"); s.RCap = p.Loc("uCap"); s.RProbeMips = p.Loc("uProbeMips"); s.RShift = p.Loc("uShift");
            s.RPlane = p.Loc("uPlane"); s.RColShift = p.Loc("uColShift"); s.RFrame = p.Loc("uFrame");
        }, log);
        s.Hist = PostChainVk.Program(vk, PostChain.FullscreenVs, ShaderSource.Get("cx_ssrhist_f.glsl"), "ssr history", p =>
        {
            s.PInvProj = p.Loc("uInvProj"); s.PPrevVpView = p.Loc("uPrevVpView"); s.PHistOn = p.Loc("uHistOn");
            s.PInvView = p.Loc("uInvView"); s.PCapture = p.Loc("uCapture"); s.PCurVp = p.Loc("uCurVp"); s.PPlug = p.Loc("uCxPlug");
        }, log);
        if (s.Point.IsNull) s.Point = vk.CreateSampler(new SamplerDesc(Filter.Nearest, Filter.Nearest, MipMode.Nearest, Wrap.Clamp));
        if (s.Trilinear.IsNull) s.Trilinear = vk.CreateSampler(new SamplerDesc(Filter.Linear, Filter.Linear, MipMode.Linear, Wrap.Clamp));
        if (s.Trace != null) s.TracePipe = VkSsrPipe(vk, s.Trace, Format.Rgba32F, false);
        if (s.Res != null) s.ResPipe = VkSsrPipe(vk, s.Res, Format.Rgba16F, false);
        if (s.Hist != null) s.HistPipe = VkSsrPipe(vk, s.Hist, Format.Rgba16F, true);
        if (s.HiZ.IsNull || s.HiZHalf.IsNull || s.Mip.IsNull || s.Trace == null || s.Res == null || s.Hist == null || s.TracePipe.IsNull
            || s.ResPipe.IsNull || s.HistPipe.IsNull || s.Point.IsNull || s.Trilinear.IsNull)
        {
            bool tried = s.Tried;
            VkSsrDropPrograms(vk);
            s.Tried = tried;
            log.Always("AlloyRenderer: a Vulkan screen-space reflection program or pipeline was REFUSED (logged above) -- "
                     + "surfaces keep their own lighting alone on Vulkan this session");
            return false;
        }
        if (s.DryPipe.IsNull)
        {
            s.DryPipe = VkSsrDryPipe(vk, out s.DryGroup);
            s.DryDev = vk.CreateBuffer(new BufferDesc(sizeof(uint), BufferUse.Storage | BufferUse.CopySrc | BufferUse.CopyDst, MemoryKind.Device, "vk ssr dry count"));
            s.DryRead = vk.CreateBuffer(new BufferDesc(SsrDrySlots * sizeof(uint), BufferUse.CopyDst, MemoryKind.Readback, "vk ssr dry readback"));
        }
        return true;
    }

    /// <summary>Half-resolution SPD hi-Z variant: reduces the full-res depth buffer by 2x2 max straight into
    /// half-res level 0 when SSR operates at half/quarter block detail, skipping the unused full-res pyramid level.</summary>
    private static PipelineId VkSsrHiZHalfPipe(VkBackend vk, ExtenderLog log)
    {
        const string oldBase = "CxV CxBase(ivec2 p, ivec2 sz)\n{\n    float d = texelFetch(uSrc, p, 0).r;\n    return (uNf.x + d * (uNf.y - uNf.x)) / (uNf.x * uNf.y);\n}";
        const string newBase = "CxV CxInvZ(float d) { return (uNf.x + d * (uNf.y - uNf.x)) / (uNf.x * uNf.y); }\n"
                             + "CxV CxBase(ivec2 p, ivec2 sz)\n"
                             + "{\n"
                             + "    ivec2 lim = textureSize(uSrc, 0) - ivec2(1);\n"
                             + "    ivec2 sp = p * 2;\n"
                             + "    return max(max(CxInvZ(texelFetch(uSrc, min(sp, lim), 0).r),\n"
                             + "                   CxInvZ(texelFetch(uSrc, min(sp + ivec2(1, 0), lim), 0).r)),\n"
                             + "               max(CxInvZ(texelFetch(uSrc, min(sp + ivec2(0, 1), lim), 0).r),\n"
                             + "                   CxInvZ(texelFetch(uSrc, min(sp + ivec2(1, 1), lim), 0).r)));\n"
                             + "}";
        string embedded = ShaderStages.WithDefine(ShaderStages.Source(SpdCs), "CX_SPD_HIZ 1").Replace("\r\n", "\n");
        string? over = ShaderResource.Override(SpdCs, log);
        if (over != null)
        {
            string overHi = ShaderStages.WithDefine(over, "CX_SPD_HIZ 1").Replace("\r\n", "\n");
            if (overHi.Contains(oldBase, StringComparison.Ordinal))
            {
                PipelineId p = vk.CreateCompute(overHi.Replace(oldBase, newBase, StringComparison.Ordinal), "vk ssr hi-Z half");
                if (!p.IsNull) return p;
                log.Always($"AlloyRenderer: vk ssr hi-Z half's {SpdCs} override did not build (logged above) -- building the embedded stage");
            }
        }
        return vk.CreateCompute(embedded.Replace(oldBase, newBase, StringComparison.Ordinal), "vk ssr hi-Z half");
    }

    /// <summary>Tiny compute scan checking whether any pixel wrote a reflective weight above threshold and under roughness cap.</summary>
    private static PipelineId VkSsrDryPipe(VkBackend vk, out int group)
    {
        group = vk.Caps.MaxComputeInvocations >= 256 ? 16 : 8;
        string cs = VkGlsl.Version
                  + $"layout(local_size_x = {group}, local_size_y = {group}) in;\n"
                  + "layout(binding = 0) uniform sampler2D uRecN;\n"
                  + "layout(binding = 1) uniform sampler2D uRecW;\n"
                  + $"layout(std430, binding = {SsboSlots.ReadbackOut}) writeonly buffer CxReadbackOut {{ uint uOut[]; }};\n"
                  + "layout(push_constant) uniform CxSsrDryPush { float uCap; };\n"
                  + "shared uint sHit;\n"
                  + "void main()\n"
                  + "{\n"
                  + "    if (gl_LocalInvocationIndex == 0u) sHit = 0u;\n"
                  + "    barrier();\n"
                  + "    ivec2 p = ivec2(gl_GlobalInvocationID.xy), sz = textureSize(uRecW, 0);\n"
                  + "    if (all(lessThan(p, sz)) && sHit == 0u)\n"
                  + "    {\n"
                  + "        vec3 w = texelFetch(uRecW, p, 0).rgb;\n"
                  + "        if (max(w.r, max(w.g, w.b)) > 0.005)\n"
                  + "        {\n"
                  + "            vec4 r = texelFetch(uRecN, p, 0);\n"
                  + "            if (r.w > 0.0 && r.z < uCap) atomicOr(sHit, 1u);\n"
                  + "        }\n"
                  + "    }\n"
                  + "    barrier();\n"
                  + "    if (gl_LocalInvocationIndex == 0u && sHit != 0u) atomicOr(uOut[0], 1u);\n"
                  + "}\n";
        return vk.CreateCompute(cs, "vk ssr dry scan");
    }

    /// <summary>Queue a non-blocking scan of this frame's reflection record into the ring slot next read back asynchronously.</summary>
    private static void VkSsrDryScan(CommandList cl, VkSsrState s, float cap)
    {
        if (s.DryPipe.IsNull || s.DryDev.IsNull || s.DryRead.IsNull || s.Point.IsNull) return;
        int slot = s.DryCursor;
        if (s.DryPending[slot]) return;
        s.DryCursor = (slot + 1) & (SsrDrySlots - 1);
        s.DryPending[slot] = true;
        cl.ZeroBuffer(s.DryDev, 0, sizeof(uint));
        ReadOnlySpan<ImageId> scanRead = [s.RecN, s.RecW];
        cl.ReadImages(scanRead);
        cl.SetPipeline(s.DryPipe);
        VkBindTally.Count(VkBindBy.Compute);
        cl.BindSet(0, new BindSet(default, [new(SsboSlots.ReadbackOut, s.DryDev)],
                                  [new(0, s.RecN, s.Point), new(1, s.RecW, s.Point)], default));
        var p = new SsrDryPush { Cap = cap };
        cl.PushConstants(0, MemoryMarshal.AsBytes(new ReadOnlySpan<SsrDryPush>(in p)));
        cl.Dispatch((s.W + s.DryGroup - 1) / s.DryGroup, (s.H + s.DryGroup - 1) / s.DryGroup);
        cl.CopyBuffer(new CopyBufferCmd(s.DryDev, 0, s.DryRead, (long)slot * sizeof(uint), sizeof(uint)));
        cl.WhenDone(VkSsrDryLanded, (s.DryEpoch << 2) | slot);
    }

    private static void OnVkSsrDryLanded(int arg, bool ran)
    {
        VkSsrState s = _vkSsr;
        int slot = arg & (SsrDrySlots - 1), epoch = arg >> 2;
        s.DryPending[slot] = false;
        if (epoch != s.DryEpoch) return;
        uint hit = 1u;
        if (!ran || s.Dev == null || !s.Dev.ReadMapped(s.DryRead, (long)slot * sizeof(uint), MemoryMarshal.AsBytes(new Span<uint>(ref hit))))
            return;
        s.DryCount = hit;
        s.DryValid = true;
    }

    /// <summary>A stage into one <paramref name="f"/> image, or with <paramref name="add"/> the temporal stage's pair:
    /// the history replaced, the frame's half-float colour added onto.</summary>
    private static PipelineId VkSsrPipe(VkBackend vk, GuiVkProg p, Format f, bool add)
    {
        var d = new PipelineDesc { Vs = p.Vs, Fs = p.Fs, Label = $"vk {p.Label}" };
        d.Targets.ColorCount = add ? 2 : 1;
        d.Targets.Colors[0] = f;
        d.Targets.Samples = 1;
        if (add)
        {
            d.Targets.Colors[1] = Format.Rgba16F;
            d.Blend[1] = new AttachmentBlend(true, BlendFactor.One, BlendFactor.One, BlendFactor.One, BlendFactor.One);
        }
        return vk.CreatePipeline(in d);
    }

    /// <summary>The records, pyramid, resolve and history pair at the frame's size, the colour copy from level
    /// min(<paramref name="shift"/>, 1) of it with its full chain, and the trace a texel per 1 &lt;&lt; <paramref name="shift"/>
    /// block; remade, and the history dropped, on a resize or a detail change.</summary>
    private static bool VkSsrTargets(VkBackend vk, VkSsrState s, int w, int h, int shift, ExtenderLog log)
    {
        if (!s.Out.IsNull && s.W == w && s.H == h && s.BlkShift == shift) return true;
        vk.Destroy(s.RecN); vk.Destroy(s.RecW); vk.Destroy(s.Pyr); vk.Destroy(s.Col); vk.Destroy(s.Out);
        vk.Destroy(s.Resolved); vk.Destroy(s.Hist0); vk.Destroy(s.Hist1);
        int hiShift = Math.Min(shift, 1), colShift = Math.Min(shift, 1);
        int hw = Math.Max(w >> hiShift, 1), hh = Math.Max(h >> hiShift, 1);
        int cw = Math.Max(w >> colShift, 1), ch = Math.Max(h >> colShift, 1), blk = 1 << shift;
        s.Levels = SsrLevels(hw, hh);
        s.ColLevels = SsrLevels(cw, ch);
        s.Ow = (w + blk - 1) >> shift; s.Oh = (h + blk - 1) >> shift;
        const ImageUse attach = SsrAttach, store = ImageUse.Sampled | ImageUse.Storage;
        s.RecN = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1, attach, "vk ssr record n", AliasLanes.Record));
        s.RecW = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, _vkc.SsrRecW, w, h, 1, 1, 1, 1, attach, SsrRecWLabel, AliasLanes.Weight));
        s.Pyr = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.R32F, hw, hh, 1, s.Levels, 1, 1, store, "vk ssr hi-Z", AliasLanes.Second));
        s.Col = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, cw, ch, 1, s.ColLevels, 1, 1, store, "vk ssr colour", AliasLanes.Small));
        s.Out = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba32F, s.Ow, s.Oh, 1, 1, 1, 1, attach, "vk ssr trace", AliasLanes.Narrow));
        s.Resolved = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1, attach, "vk ssr resolve", AliasLanes.Wide));
        s.Hist0 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1, attach, "vk ssr history 0"));
        s.Hist1 = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1, attach, "vk ssr history 1"));
        s.W = w; s.H = h; s.ColShift = colShift; s.BlkShift = shift;
        s.HistValid = false;
        s.DryValid = false;
        s.DryEpoch = (s.DryEpoch + 1) & 0x0FFFFFFF;
        if (!s.RecN.IsNull && !s.RecW.IsNull && !s.Pyr.IsNull && !s.Col.IsNull && !s.Out.IsNull && !s.Resolved.IsNull
            && !s.Hist0.IsNull && !s.Hist1.IsNull) return true;
        log.Always($"AlloyRenderer: a {w}x{h} Vulkan screen-space reflection target was REFUSED (logged above) -- no reflections this frame");
        s.Out = default;
        return false;
    }

    /// <summary>The world edge and a camera cut: the reflection history shows another place, so the next frame's
    /// resolve stands alone.</summary>
    internal static void VkSsrRevoke()
    {
        VkSsrState s = _vkSsr;
        s.HistValid = false;
        s.DryValid = false;
        s.DryEpoch = (s.DryEpoch + 1) & 0x0FFFFFFF;
    }

    /// <summary>A history image moved back to device memory and holds nothing: the next resolve stands alone.</summary>
    private static void VkSsrFollow(VkBackend vk, VkSsrState s)
    {
        if (vk.MovedBack(ref s.HistMoves, s.Hist0, s.Hist1)) s.HistValid = false;
    }

    /// <summary>The reflection history over <paramref name="h0"/> and <paramref name="h1"/> is dropped once
    /// <paramref name="moved"/> has run between two frames' follows.</summary>
    internal static bool VkSsrDropsForCheck(VkBackend vk, ImageId h0, ImageId h1, Action moved)
    {
        var s = new VkSsrState { Dev = vk, Hist0 = h0, Hist1 = h1 };
        VkSsrFollow(vk, s);
        s.HistValid = true;
        moved();
        VkSsrFollow(vk, s);
        return !s.HistValid;
    }

    /// <summary>The planar mirror -- the opaque set mirrored across the ground at the player's feet into a
    /// 1/<c>light.ssrplanarres</c> target, winding flipped, the lit stage dropping what lies under the plane, and the
    /// cull's own mirror phase deciding what is issued. False = no mirror this frame. ponytail: one plane, the
    /// player's.</summary>
    private static bool VkPlanarPass(VkBackend vk, CommandList cl, VkSsrState s, in Matrix4x4 vp, int* viewport, float near,
                                     float far, ExtenderLog log)
    {
        VkColourState c = _vkc;
        if (!Lighting.SsrPlanar.V || s.PlFailed || _runtime == null || ArenaCap - c.ArenaUsed < VkProbeArenaNeed) return false;
        int div = Lighting.SsrPlanarRes.V;
        int pw = Math.Max(viewport[2] / div, 1), ph = Math.Max(viewport[3] / div, 1);
        if (!VkPlanarTargets(vk, s, pw, ph, log)) return false;
        float z = PlayerPos.Z;
        // the reflection across z = h, row vectors (p' = p M): z' = 2h - z
        Matrix4x4 m = Matrix4x4.Identity;
        m.M33 = -1f; m.M43 = 2f * z;
        Matrix4x4 mVp = m * vp;
        long draws = Counters._draws, batches = Counters._batches;
        Vector3 eye = _eyePos;
        int* pvp = stackalloc int[4] { 0, 0, pw, ph };
        _capturing = _planar = true;
        _mirrorZ = z;
        _eyePos = new Vector3(eye.X, eye.Y, 2f * z - eye.Z);
        bool ok;
        try
        {
            // the mirror's own verdicts, recorded ahead of the draws that read them; a stood-down cull draws the list
            bool indirect = CullPassVk.RecordMirror(cl, mVp, _eyePos, z, _lodScale / div);
            CommandList side = c.Side!;
            side.Reset();
            int arena0 = c.ArenaUsed;
            var b = new VkBound { Fmt = -1, Tex = -1 };
            VkPassStart(side, pw, ph);
            if (!s.PlSourceSaid || s.PlCulled != indirect)
            {
                s.PlSourceSaid = true;
                s.PlCulled = indirect;
                log.Always(indirect
                    ? "AlloyRenderer: the planar mirror draws what its own cull phase kept"
                    : "AlloyRenderer: the planar mirror draws the staged opaque list -- the cull has nothing staged for this frame");
            }
            ok = VkIssue(side, ref b, 0, _gOpaqueEnd, new VkRange(false, true, false, false, VkTargets.Forward, false), mVp, pvp,
                         near, far, indirect, CullPassVk.PhaseMirror);
            // alpha 0 where nothing mirrored: the trace keeps its own answer there
            ReadOnlySpan<ColorAttachment> colors = [new(s.PlCol, 0, 0, LoadOp.Clear, StoreOp.Store, default)];
            VkFlushPass(cl, side, arena0, new RenderPassDesc(colors, new DepthAttachment(s.PlDepth, 0, 0, LoadOp.Clear, StoreOp.DontCare, WorldDepth.Clear)));
        }
        finally
        {
            _capturing = _planar = false;
            _eyePos = eye;
            Counters._draws = draws; Counters._batches = batches;
        }
        s.PlZ = z;
        return ok;
    }

    /// <summary>The mirror's draw target, depth and chain at <paramref name="w"/> x <paramref name="h"/>, remade on a resize;
    /// a refusal is said once and the mirror sits the session out.</summary>
    private static bool VkPlanarTargets(VkBackend vk, VkSsrState s, int w, int h, ExtenderLog log)
    {
        if (!s.PlMip.IsNull && s.PlW == w && s.PlH == h) return true;
        vk.Destroy(s.PlCol); vk.Destroy(s.PlDepth); vk.Destroy(s.PlMip);
        s.PlLevels = Math.Min(SsrLevels(w, h), s.ColLevels);
        s.PlCol = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, 1, 1, 1,
                                               ImageUse.Sampled | ImageUse.ColorTarget, "vk ssr mirror"));
        s.PlDepth = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.D32F, w, h, 1, 1, 1, 1, ImageUse.DepthTarget | ImageUse.Transient, "vk ssr mirror depth"));
        s.PlMip = vk.CreateImage(new ImageDesc(ImageKind.Tex2D, Format.Rgba16F, w, h, 1, s.PlLevels, 1, 1,
                                               ImageUse.Sampled | ImageUse.Storage, "vk ssr mirror chain"));
        s.PlW = w; s.PlH = h;
        if (!s.PlCol.IsNull && !s.PlDepth.IsNull && !s.PlMip.IsNull) return true;
        s.PlFailed = true;
        s.PlMip = default;
        log.Always($"AlloyRenderer: the {w}x{h} Vulkan planar mirror target was REFUSED (logged above) -- mirror reflections "
                 + "are off on Vulkan this session");
        return false;
    }

    /// <summary>Levels down to 1x1 from <paramref name="w"/> x <paramref name="h"/>, as GL's pyramid counts them.</summary>
    private static int SsrLevels(int w, int h)
    {
        int levels = 1;
        while ((w >> levels) > 0 || (h >> levels) > 0) levels++;
        return levels;
    }

    /// <summary>The first of the colour pass's two attachments the record pair rides: draw buffers 2 and 3, as on GL.</summary>
    private const int SsrRecFirst = 2;
}
