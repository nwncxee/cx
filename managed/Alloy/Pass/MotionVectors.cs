using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Text;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>The <c>CxMotionCam</c> block as the camera stage reads it; Rust fills it
/// (<c>cx_alloy::motion::MotionBlock</c>), so this struct is the GLSL's pin and the ABI check's size.</summary>
internal struct MotionCamBlock
{
    public Matrix4x4 Reproj;
    public Vector2 Size, Jitter;

    /// <summary>The GLSL against this struct: a member moved in either file reads the size as the jitter.</summary>
    internal static void Pin(Checker check)
    {
        var b = default(MotionCamBlock);
        Std140.Pin(check, ShaderSource.Get("cx_motioncam_f.glsl"), "CxMotionCam", UboSlots.MotionCam, Unsafe.SizeOf<MotionCamBlock>(),
        [
            ("uReproj", Std140.At(ref b, ref b.Reproj)), ("uSize", Std140.At(ref b, ref b.Size)),
            ("uJitter", Std140.At(ref b, ref b.Jitter)),
        ]);
    }
}

/// <summary>
/// The shim over the Rust velocity pass (<c>rust/cx_alloy/src/motion</c>): the camera velocity and the camera history
/// every velocity pass reprojects through. Once per frame the previous frame's unjittered view-projection is handed
/// out and this frame's queued, so a pixel whose model matrix did not move is exact and the mover, grass, weather and
/// particle sweeps correct the rest. Convention: <c>prev - cur</c>, in RENDER pixels, y-up, UNJITTERED, so a still
/// camera under TAA paints exactly zero. Rust owns the target, the block, the pipeline, the history and the recording;
/// this class compiles the stage, makes room, splices the camera stage and draws the sweeps after it.
/// </summary>
internal static unsafe class MotionVectors
{
    /// <summary><c>cx_alloy::motion::SLOT_CAMERA</c>.</summary>
    private const byte SlotCamera = 0;

    /// <summary>A record's rounds, as <c>SsaoPassVk</c>'s: a program load, the evictions, the last try, the record.</summary>
    private const int MaxRounds = 72;

    /// <summary>The <c>[alloy]</c> stats line's mover term is the sweep's (C#); the pass term is Rust's.</summary>
    private const string Idle = "motion idle";

    /// <summary>What the last record published, copied once per record: TAA, FSR, the glow resolve, the highlight
    /// and the grass sweep read it several times a frame, and a field read costs no FFI call and no lock.</summary>
    private sealed class MotionViewState
    {
        /// <summary>The frame <see cref="Vel"/> holds; -1 before the first.</summary>
        public int Seq = -1;
        public ImageId Vel;
        /// <summary>The field's previous clock the record took (<c>MotionOut.field_clock</c>).</summary>
        public int FieldClock;
        /// <summary>The device the pass stood down on, 0 for none: a new device gets its own try, as Rust's state.</summary>
        public nint FailedOn;
    }

    private static readonly MotionViewState _view = new();

    /// <summary>The world clock of the frame this frame's field is reprojected against: what the grass sweep evaluates
    /// the analytic sway at to put last frame's blade back. Taken once per frame by the velocity record.</summary>
    internal static int FieldPrevClock => _view.FieldClock;

    /// <summary>World edge or camera cut: drop the previous camera so the next frame paints zero motion.</summary>
    internal static void Revoke() => RustHost.cxrs_alloy_motion_revoke();

    /// <summary>Adopt this frame's clean view-projection as the next frame's history, once per frame.</summary>
    internal static void RollHistory() => RustHost.cxrs_alloy_motion_roll(AreaClock.Epoch);

    /// <summary>The velocity pass did not build on <paramref name="vk"/>: TAA and FSR sit the session out.</summary>
    internal static bool FailedOn(VkBackend vk) => _view.FailedOn != 0 && _view.FailedOn == vk.Handle;

    /// <summary>This frame's velocity, render size, with the movers in it; null on a frame nothing painted one.</summary>
    internal static ImageId Velocity => _view.Seq == AlloyRenderer.FrameSeq ? _view.Vel : default;

    /// <summary>Drop the pipeline on <paramref name="vk"/> (a shader reload) and lift a stand-down.</summary>
    internal static void DropPrograms(VkBackend vk)
    {
        RustHost.cxrs_alloy_programs_drop(vk.Handle, RustHost.PassMotion);
        _view.FailedOn = 0;
    }

    /// <summary>The camera velocity, painted off the finished depth into the render-size velocity target, with the
    /// movers, the grass and the precipitation over it: what TAA and FSR both reproject through. A camera that will
    /// not invert paints zero motion for the frame. False when the pass did not build or its target was refused.</summary>
    internal static bool Record(VkBackend vk, CommandList cl, int* viewport, Matrix4x4* vp, Matrix4x4* vpClean, ImageId depth,
                                ExtenderLog log)
    {
        var f = new RustAlloyMotionFrame
        {
            Epoch = AreaClock.Epoch,
            Seq = AlloyRenderer.FrameSeq,
            Depth = depth.Value,
            W = viewport[2], H = viewport[3],
            Clock = AlloyRenderer.TimeOfDay,
            Jitter = new Vector2(PostChain.JitterX, PostChain.JitterY),
            Vp = *vp, VpClean = *vpClean,
        };
        RustAlloyMotionOut o;
        int evictions = 0;
        bool lastTry = false;
        for (int round = 0; round < MaxRounds; round++)
        {
            f.LastTry = lastTry ? (byte)1 : (byte)0;
            switch (RustHost.cxrs_alloy_motion_record(vk.Handle, &f, &o))
            {
                case RustHost.PassRecorded:
                    (_view.Seq, _view.Vel, _view.FieldClock, _view.FailedOn) = (f.Seq, new ImageId(o.Vel), o.FieldClock, 0);
                    cl.BeginLabel("velocity"u8);
                    cl.AppendRust(o.Bytes);
                    VkBindTally.Count(VkBindBy.Post, o.Binds);
                    if (o.Cleared == 0)
                    {
                        ImageId vel = _view.Vel;
                        int w = f.W, h = f.H;
                        AlloyRenderer.VkMoverMotion(vk, cl, vel, w, h, vp, o.Prev, log);
                        AlloyRenderer.VkGrassMotion(vk, cl, vel, w, h, vp, o.Prev);
                        AlloyRenderer.VkWeatherMotion(vk, cl, vel, w, h, vp, o.Prev, log);
                        AlloyRenderer.VkParticleMotion(vk, cl, vel, w, h, o.Prev, log);
                    }
                    cl.EndLabel();
                    return true;
                case RustHost.PassNeedPrograms:
                    LoadPrograms(vk, o.Need, log);
                    break;
                case RustHost.PassNeedRoom:
                    if (!vk.MakeRoom((long)f.W * f.H * 4, ref evictions, ref lastTry)) return false;
                    break;
                case RustHost.PassFailed:
                    if (RustHost.cxrs_alloy_motion_failed() != 0) _view.FailedOn = vk.Handle;
                    return false;
                default:
                    return false;
            }
        }
        return false;
    }

    /// <summary>The camera stage compiled and handed over; an empty pair for a text that did not compile, which Rust
    /// marks refused. Embedded only: the stage is no <c>.shd</c> override point. Cold: once per device and reload.</summary>
    private static void LoadPrograms(VkBackend vk, byte need, ExtenderLog log)
    {
        if ((need & (1 << SlotCamera)) == 0) return;
        Compile(log, out byte[] v, out byte[] f);
        fixed (byte* pa = v) fixed (byte* pb = f)
            RustHost.cxrs_alloy_program_load(vk.Handle, RustHost.PassMotion, SlotCamera, pa, (nuint)v.Length, pb, (nuint)f.Length, 1);
        vk.WakeLinkerIfQueued();
    }

    /// <summary>The camera stage's program.</summary>
    internal static VkProgramText CameraText() => VkGlsl.Translate(PostChain.FullscreenVs, CameraFs, VkPrograms.Units);

    private static bool Compile(ExtenderLog log, out byte[] vs, out byte[] fs)
    {
        const string Label = "vk camera velocity";
        vs = []; fs = [];
        VkProgramText t = CameraText();
        if (t.Error != null) { log.Always($"MotionVectors: {Label} did not translate -- {t.Error}"); return false; }
        if (t.Loose.Count > 0)
        {
            log.Always($"MotionVectors: {Label} declares {t.Loose.Count} loose uniforms ({t.Loose[0].Name} first) -- "
                     + "the pass fills the CxMotionCam block alone");
            return false;
        }
        byte[]? v = VulkanToolchain.Compile(VkBackend.Translate(t.Vs), $"{Label} vs", ShaderStage.Vertex, out string ve);
        byte[]? f = VulkanToolchain.Compile(VkBackend.Translate(t.Fs), $"{Label} fs", ShaderStage.Fragment, out string fe);
        if (v == null || f == null) { log.Always($"MotionVectors: {Label} did not compile -- {(v == null ? ve : fe)}"); return false; }
        vs = v; fs = f;
        return true;
    }

    internal static string Stats(int frames)
    {
        Span<byte> buf = stackalloc byte[256];
        nuint n;
        fixed (byte* p = buf) n = RustHost.cxrs_alloy_motion_stats(frames, p, (nuint)buf.Length);
        string s = Encoding.UTF8.GetString(buf[..(int)Math.Min(n, (nuint)buf.Length)]);
        return s == Idle ? s : s + AlloyRenderer.MoverStats(frames);
    }

    /// <summary>Depth to NDC (default depth range, so z = 2d-1), through the inverse of this frame's
    /// view-projection and forward through the previous one. The world point stays homogeneous -- the
    /// previous clip w absorbs whatever w the inverse left -- and one divide gives the previous NDC.</summary>
    internal static string CameraFs => ShaderSource.Get("cx_motioncam_f.glsl");

    /// <summary>The convention as a LIBRARY, for the stages that correct the field while they draw their own
    /// class -- grass and particles. One text, so a late writer cannot disagree with the two stages above.</summary>
    internal static string MotionOut => ShaderSource.Get("cx_motionout.glsl");

    /// <summary>Off-device: the stage text carries its convention and its bounds, and the shared structs match
    /// Rust's. The history's literal sequences are Rust's tests (<c>cx_alloy::motion::tests</c>).</summary>
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(CameraFs.Contains("prev.xy / prev.w - (ndc.xy - uJitter)"), "motion is previous minus current (FSR2's convention), the current unjittered");
        check.Expect(AlloyRenderer.MotionFs.Contains("vPrev.xy / vPrev.w - (vCur.xy / vCur.w - uJitter)") && AlloyRenderer.MotionVs.Contains(AlloyRenderer.ClipExpr)
          && AlloyRenderer.MotionVs.Contains("invariant gl_Position;") && AlloyRenderer.MotionVs.Contains("uPrevVP * d.prev * vec4(p, 1.0)"),
          "the mover sweep (#392) shares the convention, and its clip position is the prepass's exact text");
        check.Expect(AlloyRenderer.MotionVs.Contains("if (bb >= 0) gl_Position = uVP * d.model * pos;")
          && AlloyRenderer.MotionVs.Contains($"binding = {AlloyRenderer.BindBonesPrev})")
          && AlloyRenderer.MotionVs.Contains("uPrevVP * d.prev * (CxPrevSkinMat(bb) * vec4(aPos, 1.0))"),
          "a skinned mover (CX-26) takes the prepass's skinned clip text and last frame's palette");
        check.Expect(AlloyRenderer.MotionVs.Contains($"binding = {AlloyRenderer.BindDanglyPrev})")
          && AlloyRenderer.MotionVs.Contains("int k = gl_VertexID - gl_BaseVertex;") && AlloyRenderer.MotionVs.Contains("k < uDangly.y"),
          "a dangly mover (CX-26) reads its own vertex's pre-solve position, bounded by the snapshot");
        check.Expect(RustHost.P17AcRecordSafe(AlloyRenderer.MotionVs, "CxDraw", AlloyRenderer.DrawFloats),
          "the mover stage's CxDraw declaration does not add up to the record stride C# stages");
        check.Expect(CameraFs.Contains("abs(prev.w) < 1e-6") && CameraFs.Contains("isnan(v)") && CameraFs.Contains("clamp(v, -uSize, uSize)"),
          "no NaN and no unbounded value leaves the stage");
        check.Expect(CameraFs.Contains("vec4(vUV * 2.0 - 1.0, d, 1.0)"), "the reversed depth is the folded projection's NDC z");
        check.Expect(MotionOut.Contains("(prev.xy / prev.w - (cur.xy / cur.w - uJitter)) * 0.5 * uSize")
          && MotionOut.Contains("isnan(v)") && MotionOut.Contains("clamp(v, -uSize, uSize)"),
          "the library the late writers share carries the two fullscreen stages' convention and their bounds");
        check.Expect((int)PassId.GrassOwned < (int)PassId.PostProcess && (int)PassId.ParticlesOwned < (int)PassId.PostProcess,
          "grass and particles draw before the one site that corrects the field, so the sweep there sees this frame's own");
        check.Expect(RustHost.cxrs_alloy_motion_abi_size(0) == (nuint)sizeof(RustAlloyMotionFrame)
          && RustHost.cxrs_alloy_motion_abi_size(1) == (nuint)sizeof(RustAlloyMotionOut)
          && RustHost.cxrs_alloy_motion_abi_size(2) == (nuint)Unsafe.SizeOf<MotionCamBlock>(),
          "the frame, the answer and the block are the size Rust reads and writes");
        log.Info(check.Ok ? "MotionVectors.SelfCheck: passed" : "MotionVectors.SelfCheck: FAILED");
        return check.Ok;
    }
}
