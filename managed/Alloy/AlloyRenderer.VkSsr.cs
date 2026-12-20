using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// The screen-space reflections (<see cref="PassId.Reflections"/>) on Vulkan: the colour pass writes <see cref="Ssr"/>'s
/// record pair, then after the deferred walk compute builds the hi-Z pyramid and colour mips, the trace finds a hit per
/// block, the full-res resolve weighs its own and its neighbours' hits against the probe and the planar mirror, and the
/// temporal pass blends that over its own history and adds it onto the scene colour. The targets, the programs, their
/// pipelines, the history, the dry ring and every record but the mirror's are <c>cx_alloy::ssr</c>'s; this shim hands
/// over the frame, the stages' text and the mirror's batches.
/// </summary>
public sealed unsafe partial class AlloyRenderer
{
    /// <summary>What the frame needs of Rust's pass on one device: the record pair it attaches, the dry ring a scan
    /// lands in, and the mirror's source line.</summary>
    private sealed class VkSsrState
    {
        public VkBackend? Dev;
        /// <summary><see cref="VkSsrArm"/> armed this frame, with the record pair the colour pass attaches.</summary>
        public bool Armed;
        public ImageId RecN, RecW;
        /// <summary>The readback ring the dry scans land in.</summary>
        public BufferId DryRead;
        /// <summary>Which list the mirror draws, as last said.</summary>
        public bool PlCulled, PlSourceSaid;
    }

    /// <summary>The dry scan's ring (<c>cx_core::alloy::pass::ssr::DRY_SLOTS</c>): a callback word's low bits name the
    /// slot its scan was copied into.</summary>
    private const int SsrDrySlots = 4;

    private static readonly Action<int, bool> VkSsrDryLanded = OnVkSsrDryLanded;

    private static VkSsrState _vkSsr = new();

    private static VkSsrState VkSsrOn(VkBackend vk)
    {
        if (_vkSsr.Dev != vk) _vkSsr = new VkSsrState { Dev = vk };
        return _vkSsr;
    }

    /// <summary>Drop all compiled Vulkan SSR programs and pipelines on <paramref name="vk"/> while preserving targets and samplers.</summary>
    private static void VkSsrDropPrograms(VkBackend vk)
    {
        if (_vkSsr.Dev != vk) return;
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassSsr);
    }

    /// <summary>How the record pair and the stages after it are reached: the colour pass attaches each, and the trace
    /// and resolve sample them.</summary>
    internal const ImageUse SsrAttach = ImageUse.Sampled | ImageUse.ColorTarget;

    /// <summary>The two features <see cref="SsrAttach"/> stands for that the record pair asks of no format: every
    /// stage reads it through <c>Point</c>, and the colour pass writes it with blend off.</summary>
    internal const uint SsrRecUnneeded = VkNumbers.VK_FORMAT_FEATURE_SAMPLED_IMAGE_FILTER_LINEAR_BIT
                                       | VkNumbers.VK_FORMAT_FEATURE_COLOR_ATTACHMENT_BLEND_BIT;

    /// <summary>The weight half of the record pair, whose format <see cref="VkColourState.SsrRecW"/> settles.</summary>
    internal const string SsrRecWLabel = "vk ssr record w";

    /// <summary>Ahead of the colour pass: Rust's programs and targets at the frame's size, armed when the reflections
    /// are on and the pass writes the G-buffer -- the record pair rides that attachment set. False = no records this
    /// frame.</summary>
    private static bool VkSsrArm(VkBackend vk, int w, int h, bool gbuf, int viz, ExtenderLog log)
    {
        VkSsrState s = VkSsrOn(vk);
        s.Armed = false;
        var a = new RustAlloySsrArm
        {
            W = w, H = h, Shift = Lighting.SsrDetail.V, Viz = viz, MaxInv = (uint)vk.Caps.MaxComputeInvocations,
            RecWFmt = (byte)_vkc.SsrRecW, Gbuf = gbuf ? (byte)1 : (byte)0, Knob = Lighting.Ssr.V ? (byte)1 : (byte)0,
            Capturing = _capturing ? (byte)1 : (byte)0,
        };
        RustAlloySsrOut r = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            a.LastTry = lastTry ? (byte)1 : (byte)0;
            RustHost.cxrs_alloy_ssr_arm(vk.Handle, &a, &r);
            if (r.Status == RustHost.PassNeedPrograms) VkSsrLoad(vk, r.Need, r.DryGroup, log);
            else if (r.Status != RustHost.PassNeedRoom || !vk.MakeRoom((long)w * h * 64, ref evictions, ref lastTry)) break;
        }
        if (r.Status != RustHost.PassReady) return false;
        s.RecN = new ImageId(r.RecN);
        s.RecW = new ImageId(r.RecW);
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

    /// <summary>After the deferred walk: Rust's dry scan when one is due, the planar mirror's draw, then Rust's pyramid,
    /// colour chains, trace, resolve and temporal pass into its history and the scene colour. Nothing unless
    /// <see cref="VkSsrArm"/> armed this frame.</summary>
    private static void VkSsrRun(VkBackend vk, CommandList cl, in Matrix4x4 vp, in Matrix4x4 view, in Matrix4x4 proj, int* viewport,
                                 float near, float far, bool mirror, ExtenderLog log)
    {
        if (!VkSsrOpen(vk, cl, vp, view, proj, near, far, out RustAlloySsrFrame f)) return;
        if (mirror && VkPlanarPass(vk, cl, _vkSsr, vp, viewport, near, far, out float z, log))
        {
            f.PlOn = 1;
            f.PlZ = z;
        }
        VkSsrClose(vk, cl, ref f);
    }

    /// <summary>The frame's terms, and Rust's begin into <paramref name="cl"/>: the dry scan when one is due, its landing
    /// queued on the frame. False when the pass was not armed this frame or a camera does not invert.</summary>
    private static bool VkSsrOpen(VkBackend vk, CommandList cl, in Matrix4x4 vp, in Matrix4x4 view, in Matrix4x4 proj, float near,
                                  float far, out RustAlloySsrFrame f)
    {
        VkSsrState s = _vkSsr;
        f = default;
        if (!s.Armed || s.Dev != vk) return false;
        s.Armed = false;
        VkColourState c = _vkc;
        bool probe = VkProbeLive;
        BufferBinding sh = VkProbeSh(UboSlots.ProbeSh) ?? default;
        f = new RustAlloySsrFrame
        {
            View = view, Proj = proj, Vp = vp, Near = near, Far = far, Cap = Lighting.SsrRough.V, ProbeMips = VkProbeMips,
            Depth = c.Depth.Value, Hdr = c.Hdr.Value, Linear = c.Linear.Value,
            StandIn2D = VkStandIn2D.Value, StandIn3D = VkStandIn3D.Value,
            Probe = probe ? _vkProbe.Tex.Value : c.TexCube.Value, ProbeSmp = probe ? _vkProbe.Trilinear.Value : c.Linear.Value,
            ZeroUbo = c.ZeroUbo.Value,
            ShSlot = sh.Slot, ShBuffer = sh.Buffer.Value, ShOffset = sh.Offset, ShBytes = sh.Bytes,
            Frame = _frameSeq, Seq = PostChainVk.Gen,
        };
        RustAlloySsrOut r = default;
        fixed (RustAlloySsrFrame* pf = &f)
            if (RustHost.cxrs_alloy_ssr_begin(vk.Handle, pf, &r) != RustHost.PassReady) return false;
        cl.AppendRust(r.Bytes);
        VkBindTally.Count(VkBindBy.Compute, r.ComputeBinds);
        if (r.DryArg >= 0)
        {
            s.DryRead = new BufferId(r.DryRead);
            cl.WhenDone(VkSsrDryLanded, r.DryArg);
        }
        return true;
    }

    /// <summary>Rust's record after the mirror into <paramref name="cl"/>, room made for its blocks as asked: the chains,
    /// the trace, the resolve and the temporal pass. False when nothing was recorded (a dry view, a refusal).</summary>
    private static bool VkSsrClose(VkBackend vk, CommandList cl, ref RustAlloySsrFrame f)
    {
        RustAlloySsrOut r = default;
        int evictions = 0;
        bool lastTry = false;
        fixed (RustAlloySsrFrame* pf = &f)
            for (int round = 0; round < VkFogMaxRounds; round++)
            {
                pf->LastTry = lastTry ? (byte)1 : (byte)0;
                RustHost.cxrs_alloy_ssr_record(vk.Handle, pf, &r);
                if (r.Status != RustHost.PassNeedRoom || !vk.MakeRoom(64 << 10, ref evictions, ref lastTry)) break;
            }
        if (r.Status != RustHost.PassRecorded) return false;
        cl.AppendRust(r.Bytes);
        VkBindTally.Count(VkBindBy.Compute, r.ComputeBinds);
        VkBindTally.Count(VkBindBy.Post, r.PostBinds);
        return true;
    }

    /// <summary>A dry scan's frame finished: its word read back out of its ring slot and handed to Rust, which drops
    /// one of an older epoch.</summary>
    private static void OnVkSsrDryLanded(int arg, bool ran)
    {
        VkSsrState s = _vkSsr;
        uint hit = 1u;
        bool read = ran && s.Dev != null && !s.DryRead.IsNull
                 && s.Dev.ReadMapped(s.DryRead, (long)(arg & (SsrDrySlots - 1)) * sizeof(uint), MemoryMarshal.AsBytes(new Span<uint>(ref hit)));
        RustHost.cxrs_alloy_ssr_landed(arg, read ? (byte)1 : (byte)0, hit);
    }

    /// <summary>The stages Rust asked for, built and handed over: each slot ends loaded or refused, so the next arm does
    /// not ask again. The downsamplers take a content override of <c>cx_spd_c</c> first and fall back, logged, to the
    /// embedded stage; the dry scan is compiled at Rust's <paramref name="dryGroup"/>. Cold: once per device and shader
    /// reload.</summary>
    private static void VkSsrLoad(VkBackend vk, byte need, int dryGroup, ExtenderLog log)
    {
        if ((need & (1 << RustHost.SsrSlotHiZ)) != 0)
            VkSsrLoadSpd(vk, RustHost.SsrSlotHiZ, "vk ssr hi-Z", t => ShaderStages.WithDefine(t, SpdHiZ), true, log);
        if ((need & (1 << RustHost.SsrSlotHiZHalf)) != 0)
            VkSsrLoadSpd(vk, RustHost.SsrSlotHiZHalf, "vk ssr hi-Z half", VkSsrHiZHalfText, false, log);
        if ((need & (1 << RustHost.SsrSlotMip)) != 0)
            VkSsrLoadSpd(vk, RustHost.SsrSlotMip, "vk ssr colour chain", t => t, true, log);
        if ((need & (1 << RustHost.SsrSlotDry)) != 0)
            VkSsrLoadCs(vk, RustHost.SsrSlotDry, VkSsrDryText(dryGroup), "vk ssr dry scan", true, log);
        if ((need & (1 << RustHost.SsrSlotTrace)) != 0)
            PostChainVk.LoadReflected(vk, RustHost.PassSsr, RustHost.SsrSlotTrace, PostChain.FullscreenVs,
                                      ShaderSource.Get("cx_ssrtrace_f.glsl"), "ssr trace", last: true, log);
        if ((need & (1 << RustHost.SsrSlotResolve)) != 0)
            PostChainVk.LoadReflected(vk, RustHost.PassSsr, RustHost.SsrSlotResolve, PostChain.FullscreenVs,
                                      ShaderSource.Get("cx_ssrres_f.glsl"), "ssr resolve", last: true, log);
        if ((need & (1 << RustHost.SsrSlotHist)) != 0)
            PostChainVk.LoadReflected(vk, RustHost.PassSsr, RustHost.SsrSlotHist, PostChain.FullscreenVs,
                                      ShaderSource.Get("cx_ssrhist_f.glsl"), "ssr history", last: true, log);
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary>A downsampler into <paramref name="slot"/>: the override's text through <paramref name="shape"/> first,
    /// then the embedded stage's. <paramref name="noted"/> counts an override that did not build as a pass's shader
    /// fallback, as <see cref="VkSpdPipe"/> does.</summary>
    private static void VkSsrLoadSpd(VkBackend vk, byte slot, string label, Func<string, string?> shape, bool noted, ExtenderLog log)
    {
        if (ShaderResource.Override(SpdCs, log) is { } over && shape(over) is { } text)
        {
            if (VkSsrLoadCs(vk, slot, text, label, false, log)) return;
            log.Always($"AlloyRenderer: {label}'s {SpdCs} override did not build (logged above) -- building the embedded stage");
            if (noted) NotePassShaderFallback(label);
        }
        VkSsrLoadCs(vk, slot, shape(ShaderStages.Source(SpdCs)) ?? "", label, true, log);
    }

    /// <summary><paramref name="text"/> compiled and loaded into Rust's <paramref name="slot"/>: false when it did not
    /// compile or Rust refused it (for good under <paramref name="last"/>).</summary>
    private static bool VkSsrLoadCs(VkBackend vk, byte slot, string text, string label, bool last, ExtenderLog log)
    {
        string error = "the stage's text has no base to replace";
        byte[]? cs = text.Length == 0 ? null : VulkanToolchain.Compile(VkBackend.Translate(text), label, ShaderStage.Compute, out error);
        if (cs == null) log.Always($"AlloyRenderer: {label} did not compile -- {error}");
        cs ??= [];
        fixed (byte* p = cs)
            return RustHost.cxrs_alloy_program_load(vk.Handle, RustHost.PassSsr, slot, p, (nuint)cs.Length, null, 0,
                                                    last ? (byte)1 : (byte)0) == 0;
    }

    /// <summary>The half-resolution hi-Z: the SPD hi-Z <paramref name="src"/> whose base reduces the full-res depth by a
    /// 2x2 max straight into half-res level 0, for the coarser block details that never read the full-res level; null
    /// when the text has no base of the stock shape to replace.</summary>
    private static string? VkSsrHiZHalfText(string src)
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
        string hi = ShaderStages.WithDefine(src, SpdHiZ).Replace("\r\n", "\n");
        return hi.Contains(oldBase, StringComparison.Ordinal) ? hi.Replace(oldBase, newBase, StringComparison.Ordinal) : null;
    }

    /// <summary>The dry scan at <paramref name="group"/>: does any texel of the record carry a reflective weight above
    /// the threshold under the roughness cap? One word ORed into the ring's device word.</summary>
    private static string VkSsrDryText(int group)
        => VkGlsl.Version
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

    /// <summary>The world edge and a camera cut: the reflection history shows another place, so the next frame's
    /// resolve stands alone, and the dry ring's answers another view.</summary>
    internal static void VkSsrRevoke() => RustHost.cxrs_alloy_ssr_revoke();

    /// <summary>The reflection history over <paramref name="h0"/> and <paramref name="h1"/> is dropped once
    /// <paramref name="moved"/> has run between two frames' follows (the pass's own follow, in Rust).</summary>
    internal static bool VkSsrDropsForCheck(VkBackend vk, ImageId h0, ImageId h1, Action moved)
    {
        int seen = 0;
        byte valid = 0;
        RustHost.cxrs_alloy_ssao_history_follow(vk.Handle, h0.Value, h1.Value, &seen, &valid);
        valid = 1;
        moved();
        RustHost.cxrs_alloy_ssao_history_follow(vk.Handle, h0.Value, h1.Value, &seen, &valid);
        return valid == 0;
    }

    /// <summary>The planar mirror -- the opaque set mirrored across the ground at the player's feet into a
    /// 1/<c>light.ssrplanarres</c> target, winding flipped, the lit stage dropping what lies under the plane, and the
    /// cull's own mirror phase deciding what is issued. False = no mirror this frame. ponytail: one plane, the
    /// player's.</summary>
    private static bool VkPlanarPass(VkBackend vk, CommandList cl, VkSsrState s, in Matrix4x4 vp, int* viewport, float near,
                                     float far, out float z, ExtenderLog log)
    {
        VkColourState c = _vkc;
        z = 0f;
        if (!Lighting.SsrPlanar.V || _runtime == null || ArenaCap - c.ArenaUsed < VkProbeArenaNeed) return false;
        int div = Lighting.SsrPlanarRes.V;
        if (!VkPlanarTargets(vk, viewport[2], viewport[3], div, out RustAlloySsrOut t)) return false;
        int pw = t.PlW, ph = t.PlH;
        z = PlayerPos.Z;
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
            int arena0 = c.ArenaUsed;
            var b = new VkBound { Tex = -1 };
            // the mirror's batches gather for Rust, recorded while _capturing and _planar still steer their binds
            VkWorldBegin(WorldKindMirror);
            if (!s.PlSourceSaid || s.PlCulled != indirect)
            {
                s.PlSourceSaid = true;
                s.PlCulled = indirect;
                log.Always(indirect
                    ? "AlloyRenderer: the planar mirror draws what its own cull phase kept"
                    : "AlloyRenderer: the planar mirror draws the staged opaque list -- the cull has nothing staged for this frame");
            }
            ok = VkIssue(ref b, 0, _gOpaqueEnd, new VkRange(false, true, false, false, VkTargets.Forward, false), mVp, pvp,
                         near, far, indirect, CullPassVk.PhaseMirror);
            // alpha 0 where nothing mirrored: the trace keeps its own answer there
            ReadOnlySpan<ColorAttachment> colors = [new(new ImageId(t.PlCol), 0, 0, LoadOp.Clear, StoreOp.Store, default)];
            var mirrorDepth = new DepthAttachment(new ImageId(t.PlDepth), 0, 0, LoadOp.Clear, StoreOp.DontCare, WorldDepth.Clear);
            ok &= VkWorldFlush(cl, c, arena0, colors, in mirrorDepth, pw, ph, indirect, CullPassVk.PhaseMirror);
        }
        finally
        {
            _capturing = _planar = false;
            _eyePos = eye;
            Counters._draws = draws; Counters._batches = batches;
        }
        return ok;
    }

    /// <summary>The mirror's draw target and depth from Rust at 1/<paramref name="div"/> of <paramref name="vw"/> x
    /// <paramref name="vh"/>, room made for them as asked; a refusal is said once there and the mirror sits the session
    /// out.</summary>
    private static bool VkPlanarTargets(VkBackend vk, int vw, int vh, int div, out RustAlloySsrOut r)
    {
        r = default;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < VkFogMaxRounds; round++)
        {
            fixed (RustAlloySsrOut* pr = &r)
                RustHost.cxrs_alloy_ssr_planar(vk.Handle, vw, vh, div, lastTry ? (byte)1 : (byte)0, pr);
            if (r.Status != RustHost.PassNeedRoom
                || !vk.MakeRoom((long)Math.Max(vw / Math.Max(div, 1), 1) * Math.Max(vh / Math.Max(div, 1), 1) * 32, ref evictions, ref lastTry)) break;
        }
        return r.Status == RustHost.PassReady;
    }

    /// <summary>The first of the colour pass's two attachments the record pair rides: draw buffers 2 and 3, as on GL.</summary>
    private const int SsrRecFirst = 2;
}
