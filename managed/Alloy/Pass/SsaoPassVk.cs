using System;
using System.Numerics;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The shim over the Rust SSAO pass (<c>rust/cx_alloy/src/ssao</c>): the horizon estimate, its blur and the
/// accumulator over its own history pair -- which is what the lit stage samples as <c>uSsao</c>. Rust owns the
/// targets, the block, the pipelines and the recording; this class compiles the stage texts Rust asks for (the
/// <c>.shd</c> override and its embedded fallback), makes room when Rust answers no-room, and splices the recorded
/// commands into the frame's list in place.</summary>
internal static unsafe class SsaoPassVk
{
    /// <summary><c>cx_alloy::ssao::SLOT_*</c>: the programs Rust asks for by bit.</summary>
    private const byte SlotVisibility = 0, SlotBlur = 1, SlotAccumulate = 2, SlotHalfDepth = 3;

    /// <summary>A record's rounds: a program load, the evictions <c>VkBackend.MakeRoom</c> may ask for (64), its last
    /// try, and the record that lands. A loop past it is a Rust answer that never settles: the frame goes without.</summary>
    private const int MaxRounds = 72;

    /// <summary>Drop the SSAO pipelines on <paramref name="vk"/> (a shader reload), keeping the targets, block and
    /// history, and lift a stand-down.</summary>
    internal static void DropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassSsao);
        Stale();
    }

    /// <summary>Did the device refuse this pass? The SSAO video option is then inert.</summary>
    internal static bool Failed => RustHost.cxrs_alloy_ssao_failed() != 0;

    /// <summary>The <c>[alloy]</c> period term: how often the estimate ran, and at what extent.</summary>
    internal static string Stats(int frames)
    {
        Span<byte> buf = stackalloc byte[256];
        nuint n;
        fixed (byte* p = buf) n = RustHost.cxrs_alloy_ssao_stats(frames, p, (nuint)buf.Length);
        return Encoding.UTF8.GetString(buf[..(int)Math.Min(n, (nuint)buf.Length)]);
    }

    /// <summary>The published view, read from Rust once per frame and after each record or program change: the lit
    /// binds read it up to twice a program, and each read was a call and the pass's lock.</summary>
    private sealed class ViewState
    {
        /// <summary>The frame <see cref="View"/> was read for; <see cref="int.MinValue"/> = read again.</summary>
        public int Seq = int.MinValue;
        public RustAlloySsaoView View;
    }

    private static readonly ViewState _view = new();

    /// <summary>The next read asks Rust again: a record (whatever it answered) or a program change may have moved
    /// what the lit stage reads.</summary>
    private static void Stale() => _view.Seq = int.MinValue;

    private static ref readonly RustAlloySsaoView View
    {
        get
        {
            ViewState s = _view;
            int seq = AlloyRenderer.FrameSeq;
            if (s.Seq != seq)
            {
                fixed (RustAlloySsaoView* v = &s.View) RustHost.cxrs_alloy_ssao_view(seq, v);
                s.Seq = seq;
            }
            return ref s.View;
        }
    }

    /// <summary>This frame's visibility is in <see cref="Visibility"/>: the lit stage may read it. False before the
    /// pass records, since a resize there destroys the target an earlier bind of this frame would hold.</summary>
    internal static bool Live => View.Live != 0;

    /// <summary>...at half the frame's extent, which the lit stage upsamples depth-aware (<c>uSsaoHalf</c>) when
    /// unaccumulated; the accumulated history pair is full resolution and reads with one fetch.</summary>
    internal static bool Half => View.Half != 0;

    /// <summary>The target the lit stage samples while <see cref="Live"/>: the history the accumulator just wrote
    /// (its red channel), or the blurred estimate on a frame that took the frame whole.</summary>
    internal static ImageId Visibility => new(View.Visibility);

    /// <summary>The world edge (an area transition) and a camera cut: the history is another place's, so the
    /// next frame's estimate stands alone.</summary>
    internal static void Revoke() => RustHost.cxrs_alloy_ssao_revoke();

    /// <summary>The occlusion history over <paramref name="h0"/> and <paramref name="h1"/> is dropped once
    /// <paramref name="moved"/> has run between two frames' follows (the pass's own follow, in Rust).</summary>
    internal static bool DropsForCheck(VkBackend vk, ImageId h0, ImageId h1, Action moved)
    {
        int seen = 0;
        byte valid = 0;
        RustHost.cxrs_alloy_ssao_history_follow(vk.Handle, h0.Value, h1.Value, &seen, &valid);
        valid = 1;
        moved();
        RustHost.cxrs_alloy_ssao_history_follow(vk.Handle, h0.Value, h1.Value, &seen, &valid);
        return valid == 0;
    }

    /// <summary>Is this the first world view of its present? The history pair holds ONE camera's visibility, and
    /// the pass records once per world view, so only the first view of a present may accumulate into it and
    /// publish the camera the next present reprojects through. A later view takes a single-frame estimate.</summary>
    internal static bool FirstViewOfFrame(int prevSeq, int seq) => RustHost.cxrs_alloy_ssao_first_view(prevSeq, seq) != 0;

    /// <summary>The frame's estimate into <paramref name="cl"/>, between the depth prepass and the colour pass,
    /// off <paramref name="depth"/> -- the sampled copy of the prepass depth, which is what the lit stage tests
    /// each pixel's ownership against. <paramref name="vp"/> and <paramref name="vpClean"/> are this frame's
    /// jittered and unjittered view-projections, which the accumulator reprojects its history through.</summary>
    internal static void Record(VkBackend vk, CommandList cl, ImageId depth, bool depthFilled, Matrix4x4* proj,
                                in Matrix4x4 vp, in Matrix4x4 vpClean, int* viewport, ExtenderLog log)
    {
        var f = new RustAlloySsaoFrame
        {
            Seq = AlloyRenderer.FrameSeq,
            Depth = depth.Value,
            DepthFilled = depthFilled ? (byte)1 : (byte)0,
            Active = SsaoPass.Active ? (byte)1 : (byte)0,
            Strength = SsaoPass.Strength,
            Jitter = new Vector2(PostChain.JitterX, PostChain.JitterY),
            Vx = viewport[0], Vy = viewport[1], Vw = viewport[2], Vh = viewport[3],
            Proj = *proj, Vp = vp, VpClean = vpClean,
        };
        RustAlloySsaoOut o;
        Stale();
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < MaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            switch (RustHost.cxrs_alloy_ssao_record(vk.Handle, &f, &o))
            {
                case RustHost.PassRecorded:
                    cl.AppendRust(o.Bytes);
                    VkBindTally.Count(VkBindBy.Compute, o.Binds);
                    return;
                case RustHost.PassNeedPrograms:
                    LoadPrograms(vk, o.Need, log);
                    break;
                case RustHost.PassNeedRoom:
                    // Rust's refusal left the bytes it wanted (cxrs_vk_res_evict_wanted); the fallback is one target's worth
                    if (!vk.MakeRoom((long)f.Vw * f.Vh * 4, ref evictions, ref lastTry)) return;
                    break;
                default:
                    return;
            }
        }
    }

    /// <summary>The programs Rust asked for, compiled and handed over: each slot ends loaded or refused, so the
    /// next record does not ask again. Cold: once per device and shader reload.</summary>
    private static void LoadPrograms(VkBackend vk, byte need, ExtenderLog log)
    {
        nint dev = vk.Handle;
        bool Load(byte slot, byte[] a, byte[] b, bool last)
        {
            fixed (byte* pa = a) fixed (byte* pb = b)
                return RustHost.cxrs_alloy_program_load(dev, RustHost.PassSsao, slot, pa, (nuint)a.Length, pb, (nuint)b.Length,
                                                        last ? (byte)1 : (byte)0) == 0;
        }
        if ((need & (1 << SlotVisibility)) != 0)
            Overridable(SsaoPass.ShdSsaoFs, "vk SSAO visibility", log, (v, f, last) => Load(SlotVisibility, v, f, last));
        if ((need & (1 << SlotBlur)) != 0)
            Overridable(SsaoPass.ShdSsaoBlurFs, "vk SSAO blur", log, (v, f, last) => Load(SlotBlur, v, f, last));
        if ((need & (1 << SlotAccumulate)) != 0)
        {
            Accum(log, out byte[] v, out byte[] f);
            Load(SlotAccumulate, v, f, true);
        }
        if ((need & (1 << SlotHalfDepth)) != 0)
        {
            const string Label = "vk ssao half depth";
            byte[]? cs = VulkanToolchain.Compile(VkBackend.Translate(HalfDepthCs()), Label, ShaderStage.Compute, out string error);
            if (cs == null) log.Always($"SsaoPassVk: {Label} did not compile -- {error}");
            Load(SlotHalfDepth, cs ?? [], [], true);
        }
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
    }

    /// <summary>The stage pair <paramref name="fsRef"/> names, as GL compiles it (its own override and library
    /// swaps), translated and compiled for Vulkan -- or a SPIR-V <c>&lt;fsRef&gt;.shd</c> as the fragment module --
    /// handed to <paramref name="take"/>; an override that does not compile or that the device refuses falls back to
    /// the embedded stage. Empty SPIR-V, as the last text, for a pair nothing compiled: Rust marks the slot refused.</summary>
    internal static bool Overridable(string fsRef, string label, ExtenderLog log, Func<byte[], byte[], bool, bool> take)
    {
        string embVs = ShaderStages.Source(PostChain.ShdPostVs);
        string embFs = ShaderStages.Source(fsRef);
        (string? ovVs, string? ovFs, _) = RustHost.ShdPair(PostChain.ShdPostVs, embVs, fsRef, embFs, label, quiet: false, check: true);
        bool stock = ovVs == null && ovFs == null;
        bool built = Compile(fsRef, ovVs ?? embVs, ovFs ?? embFs, label, log, out byte[] v, out byte[] f);
        if (built && take(v, f, stock)) return true;
        if (stock) return !built && take([], [], true);
        AlloyRenderer.NotePassShaderFallback(label);
        log.Always($"SsaoPassVk: {label}'s override did not build (logged above) -- falling back to the embedded stage");
        Compile(fsRef, embVs, embFs, label, log, out v, out f);
        return take(v, f, true);
    }

    /// <summary>The accumulator's embedded stage pair, compiled. Not a <c>.shd</c> override point.</summary>
    private static bool Accum(ExtenderLog log, out byte[] vs, out byte[] fs)
        => Compile(null, PostChain.FullscreenVs, SsaoPass.AccumFs, "vk SSAO accumulate", log, out vs, out fs);

    /// <summary>One of the pass's pairs translated.</summary>
    internal static VkProgramText Text(string vs, string fs) => VkGlsl.Translate(vs, fs, VkPrograms.Units);

    /// <summary>One pair translated and compiled; false, logged and with both outputs empty for a text the
    /// toolchain refused or one that declares a loose uniform (every term of these stages is a <c>CxSsao</c>
    /// member: a loose one would be a block this pass never fills). <paramref name="fsRef"/> null: an embedded
    /// fragment stage with no binary override.</summary>
    private static bool Compile(string? fsRef, string vsSrc, string fsSrc, string label, ExtenderLog log, out byte[] vs, out byte[] fs)
    {
        vs = []; fs = [];
        VkProgramText t = Text(vsSrc, fsSrc);
        if (t.Error != null) { log.Always($"SsaoPassVk: {label} did not translate -- {t.Error}"); return false; }
        if (t.Loose.Count > 0)
        {
            log.Always($"SsaoPassVk: {label} declares {t.Loose.Count} loose uniforms ({t.Loose[0].Name} first) -- "
                     + "the pass fills the CxSsao block alone, so it stands down rather than draw with zeros");
            return false;
        }
        byte[]? v = VulkanToolchain.Compile(VkBackend.Translate(t.Vs), $"{label} vs", ShaderStage.Vertex, out string ve);
        string fe;
        byte[]? f = fsRef == null
            ? VulkanToolchain.Compile(VkBackend.Translate(t.Fs), $"{label} fs", ShaderStage.Fragment, out fe)
            : ShaderBinary.Stage(fsRef, ShaderStage.Fragment, t.Opaques, VkBackend.Translate(t.Fs), $"{label} fs", log, out fe);
        if (v == null || f == null) { log.Always($"SsaoPassVk: {label} did not compile -- {(v == null ? ve : fe)}"); return false; }
        vs = v; fs = f;
        return true;
    }

    /// <summary>A pipeline the caller owns for the stage <paramref name="fsRef"/> names (the visibility or the
    /// blur), built as the pass builds it: the GPU golden drives the stages by hand. Null when refused.</summary>
    internal static PipelineId Pipeline(VkBackend vk, string fsRef, string label, ExtenderLog log)
    {
        byte slot = fsRef == SsaoPass.ShdSsaoBlurFs ? SlotBlur : SlotVisibility;
        PipelineId pipe = default;
        Overridable(fsRef, label, log, (v, f, _) => !(pipe = Build(vk, slot, v, f)).IsNull);
        vk.WakeLinkerIfQueued();
        return pipe;
    }

    /// <summary>The accumulator's pipeline for a caller that owns it; null, logged, when refused.</summary>
    internal static PipelineId AccumPipeline(VkBackend vk, ExtenderLog log)
    {
        PipelineId pipe = Accum(log, out byte[] v, out byte[] f) ? Build(vk, SlotAccumulate, v, f) : default;
        vk.WakeLinkerIfQueued();
        return pipe;
    }

    private static PipelineId Build(VkBackend vk, byte slot, byte[] a, byte[] b)
    {
        fixed (byte* pa = a) fixed (byte* pb = b)
            return new PipelineId(RustHost.cxrs_alloy_ssao_build(vk.Handle, slot, pa, (nuint)a.Length, pb, (nuint)b.Length));
    }

    /// <summary>The raw stage, then the blur when <paramref name="blur"/> is a pipeline, into <paramref name="target"/>
    /// over <paramref name="ubo"/> on the pass's block slot -- recorded by Rust exactly as the frame records them.</summary>
    internal static void RecordStages(CommandList cl, PipelineId prog, PipelineId blur, ImageId raw, ImageId target, ImageId depth,
                                      Rect vp, BufferId ubo)
        => cl.AppendRust((int)RustHost.cxrs_alloy_ssao_encode_stages(prog.Value, blur.Value, raw.Value, target.Value, depth.Value,
                                                                    vp.X, vp.Y, vp.W, vp.H, ubo.Value));

    /// <summary>The accumulator alone, over <paramref name="src"/> and <paramref name="hist"/> into
    /// <paramref name="write"/>, as the frame records it.</summary>
    internal static void RecordAccum(CommandList cl, PipelineId accum, ImageId write, ImageId src, ImageId hist, ImageId depth,
                                     SamplerId linear, Rect vp, BufferId ubo)
        => cl.AppendRust((int)RustHost.cxrs_alloy_ssao_encode_accum(accum.Value, write.Value, src.Value, hist.Value, depth.Value,
                                                                   linear.Value, vp.X, vp.Y, vp.W, vp.H, ubo.Value));

    /// <summary>Downsamples full-resolution prepass depth into the half-resolution depth target so both the SSAO
    /// horizon pass and the blur's <c>textureGather</c> fast path read aligned half-resolution depth.</summary>
    internal static string HalfDepthCs() =>
        VkGlsl.Version
      + "layout(local_size_x = 8, local_size_y = 8) in;\n"
      + "layout(binding = 0) uniform sampler2D uDepth;\n"
      + "layout(r32f, binding = 0) uniform writeonly image2D uHalf;\n"
      + "void main()\n"
      + "{\n"
      + "    ivec2 p = ivec2(gl_GlobalInvocationID.xy), sz = imageSize(uHalf);\n"
      + "    if (any(greaterThanEqual(p, sz))) return;\n"
      + "    ivec2 q = min(p * 2 + 1, textureSize(uDepth, 0) - 1);\n"
      + "    imageStore(uHalf, p, vec4(texelFetch(uDepth, q, 0).r, 0.0, 0.0, 0.0));\n"
      + "}\n";
}
