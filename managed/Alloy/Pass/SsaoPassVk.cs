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
    internal const byte SlotVisibility = 0, SlotBlur = 1, SlotAccumulate = 2, SlotHalfDepth = 3;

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
                    LoadPrograms(vk, o.Need);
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

    /// <summary>The programs Rust asked for: each slot ends loaded or refused, so the next record does not ask again. Cold:
    /// once per device and shader reload.</summary>
    private static void LoadPrograms(VkBackend vk, byte need)
    {
        for (byte slot = SlotVisibility; slot <= SlotHalfDepth; slot++)
            if ((need & (1 << slot)) != 0) SlotPrograms.Dispatch(vk, RustHost.PassSsao, slot);
        vk.WakeLinkerIfQueued();   // a pipeline linked from libraries left its optimised link queued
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
}
