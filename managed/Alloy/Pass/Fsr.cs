using System;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// FSR 3.1 temporal upscaling on the Vulkan frame: the world renders at <c>post.scale</c>, FSR rebuilds it at the
/// display size before the resolve, and the resolve and the post stack then run at the display size. It replaces
/// TAA and SMAA while it draws. Its images, the upscale's record and the history's reset latch are Rust's
/// (<c>cx_alloy::fsr</c>); this keeps the setting, the session's refusal, the device check and what cx.log says.
/// </summary>
internal static partial class Fsr
{
    /// <summary>Session-lifetime FSR state: refusal reason, logged sizes, and cached phase counts.</summary>
    [SessionState]
    private sealed class FsrState
    {
        public string? Refused;
        public bool ScaleSaid;
        public (int, int, int, int) Said;
        public (int RenderW, int DisplayW, int Count) Phases;
    }

    private static FsrState _s = new();
    /// <summary>Rounds of the no-room protocol the images may take, as the other Rust passes allow.</summary>
    private const int MaxRounds = 72;

    /// <summary>FSR draws the world this frame: <c>post.aa</c> picks it, the render scale is at most 1, and nothing
    /// refused it.</summary>
    internal static bool On => Post.Aa.V == Post.AaFsr && _s.Refused == null && Post.Scale.V <= 1f;

    /// <summary>FSR's jitter sequence length for a <paramref name="renderW"/> frame on a <paramref name="displayW"/>
    /// display, as its library counts it, asked once per size.</summary>
    internal static int PhaseCount(int renderW, int displayW)
    {
        if (_s.Phases.RenderW != renderW || _s.Phases.DisplayW != displayW)
            _s.Phases = (renderW, displayW, Math.Max(VkBackend.FsrPhaseCount(renderW, displayW), 1));
        return _s.Phases.Count;
    }

    /// <summary>The cx.log line naming an upscale from <paramref name="rw"/> x <paramref name="rh"/> to
    /// <paramref name="dw"/> x <paramref name="dh"/>.</summary>
    internal static string Line(int rw, int rh, int dw, int dh) => $"PostStack: FSR 3.1 upscales the world from {rw}x{rh} to {dw}x{dh}";

    /// <summary>Say the upscale once per size, and once that a render scale above 1 leaves FSR off.</summary>
    internal static void Note(int rw, int rh, int dw, int dh, ExtenderLog log)
    {
        if (_s.Said == (rw, rh, dw, dh)) return;
        _s.Said = (rw, rh, dw, dh);
        log.Always(Line(rw, rh, dw, dh));
    }

    /// <summary><c>post.aa</c> picks FSR and a render scale above 1 keeps it off: said once a session.</summary>
    internal static void NoteScale(ExtenderLog log)
    {
        if (Post.Aa.V != Post.AaFsr || Post.Scale.V <= 1f || _s.ScaleSaid) return;
        _s.ScaleSaid = true;
        log.Always($"PostStack: FSR 3.1 is picked but the render scale is {Post.Scale.V:F2}; FSR only upscales, so TAA draws while it is above 1");
    }

    /// <summary>Stand FSR down for the session: <paramref name="why"/> said once, on cx.log and on the panel, and
    /// the frame goes back to TAA.</summary>
    internal static void Refuse(string why, ExtenderLog log)
    {
        if (_s.Refused != null) return;
        _s.Refused = why;
        log.Always($"PostStack: FSR 3.1 is OFF for the session -- {why}. The frame goes back to TAA.");
        TaaStage.Reset();
    }

    /// <summary>The <c>post</c> panel's line: why FSR is off for the session, or empty.</summary>
    internal static string PanelLine() => _s.Refused == null ? "" : $"FSR 3.1 is off for this session: {_s.Refused}.";

    /// <summary>True once in each area (<see cref="AreaClock.Epoch"/>) and once after a <see cref="Revoke"/>: the next
    /// dispatch starts FSR's history over.</summary>
    internal static bool TakeReset() => RustHost.cxrs_alloy_fsr_take_reset(AreaClock.Epoch) != 0;

    /// <summary>World edge, or a camera cut: the next dispatch starts FSR's history over.</summary>
    internal static void Revoke() => RustHost.cxrs_alloy_fsr_revoke();

    /// <summary>Context loss: the session's refusal and history start over.</summary>
    internal static void Forget() { _s = new FsrState(); RustHost.cxrs_alloy_fsr_revoke(); }

    /// <summary>The game's frame delta in seconds, 0 while the engine's clock is unresolved.</summary>
    internal static float DeltaS() => FrameDelta.Ready ? FrameDelta.Delta(FrameDelta.DtFloor) : 0f;

    /// <summary>The game's frame delta in milliseconds, as FSR takes it: never past 100, and 16.7 while the engine's clock is unresolved.</summary>
    internal static float FrameMs() => RustHost.cxrs_alloy_fsr_frame_ms(FrameDelta.Ready ? (byte)1 : (byte)0, DeltaS());

    /// <summary>This frame's terms for <see cref="Begin"/> and <see cref="Record"/>: the render-size inputs, the
    /// <paramref name="dw"/> x <paramref name="dh"/> display, and the jitter, clock and area as they stand.</summary>
    internal static RustAlloyFsrFrame Frame(VkBackend vk, ImageId color, ImageId depth, ImageId motion, ImageId reactive,
                                            int rw, int rh, int dw, int dh, float near, float far, float fovY)
    {
        (int fw, int fh) = vk.FrameSize;
        return new RustAlloyFsrFrame
        {
            Color = color.Value, Depth = depth.Value, Motion = motion.Value, Reactive = reactive.Value,
            RenderW = rw, RenderH = rh, DisplayW = dw, DisplayH = dh, FrameW = fw, FrameH = fh,
            JitterX = PostChain.JitterX, JitterY = PostChain.JitterY, Near = near, Far = far, FovY = fovY,
            DeltaS = DeltaS(), Epoch = AreaClock.Epoch, ClockReady = FrameDelta.Ready ? (byte)1 : (byte)0,
        };
    }

    /// <summary>FSR's output and exposure images for frame <paramref name="f"/>, room made as asked; a refusal stands FSR
    /// down for the session. True when the upscale can record.</summary>
    internal static unsafe bool Begin(VkBackend vk, ref RustAlloyFsrFrame f, ExtenderLog log)
    {
        RustAlloyFsrOut o = default;
        int evictions = 0;
        bool lastTry = false;
        long bytes = (long)f.DisplayW * f.DisplayH * 8;
        fixed (RustAlloyFsrFrame* pf = &f)
            for (int round = 0; round < MaxRounds; round++)
            {
                pf->LastTry = lastTry ? (byte)1 : (byte)0;
                RustHost.cxrs_alloy_fsr_begin(vk.Handle, pf, &o);
                if (o.Status != RustHost.PassNeedRoom || !vk.MakeRoom(bytes, ref evictions, ref lastTry)) break;
            }
        if (o.Status == RustHost.PassFailed)
            Refuse(o.Why == RustHost.FsrWhyExposure ? "its exposure image was refused (logged above)"
                   : $"its {f.DisplayW}x{f.DisplayH} output image was refused (logged above)", log);
        return o.Status == RustHost.PassReady;
    }

    /// <summary>The upscale into the image <see cref="Begin"/> made, appended to <paramref name="cl"/>: <paramref name="hdr"/>
    /// becomes that image and <paramref name="reset"/> says whether this dispatch started FSR's history over. False, and
    /// <paramref name="hdr"/> as it was, when it did not record.</summary>
    internal static unsafe bool Record(VkBackend vk, CommandList cl, ref RustAlloyFsrFrame f, ExtenderLog log, out bool reset, ref ImageId hdr)
    {
        RustAlloyFsrOut o = default;
        fixed (RustAlloyFsrFrame* pf = &f) RustHost.cxrs_alloy_fsr_record(vk.Handle, pf, &o);
        reset = o.Reset != 0;
        if (o.Status != RustHost.PassRecorded) { Refuse("its upscale did not record", log); return false; }
        cl.AppendRust(o.Bytes);
        hdr = new ImageId(o.Output);
        return true;
    }

    /// <summary>One dispatch in FSR's terms from Alloy's. Alloy's targets hold rows bottom-up, the way NDC y runs, so
    /// a jitter of j NDC is j x size / 2 render pixels along the rows with no flip, and the velocity target (render
    /// pixels, <c>prev - cur</c>, the same rows) is FSR's motion as it stands. <paramref name="reactive"/> trails the
    /// list because the approved FSR golden calls this, and the guard locks that file whole.</summary>
    internal static unsafe UpscaleCmd Command(ImageId color, ImageId depth, ImageId motion, ImageId exposure, ImageId output,
                                              int rw, int rh, float jitterNdcX, float jitterNdcY, float frameMs,
                                              float near, float far, float fovY, bool reset, ImageId reactive = default)
    {
        uint* images = stackalloc uint[] { color.Value, depth.Value, motion.Value, exposure.Value, reactive.Value, output.Value };
        UpscaleCmd cmd = default;
        RustHost.cxrs_alloy_fsr_command(images, rw, rh, jitterNdcX, jitterNdcY, frameMs, near, far, fovY, reset ? (byte)1 : (byte)0, &cmd);
        return cmd;
    }

    /// <summary>Off-device: the approved examples, and FSR off leaving the frame as it was.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "Fsr.SelfCheck");
        string aa = Post.Aa.V;
        float scale = Post.Scale.V;
        int skipped = Checker.Skipped;
        try
        {
            unsafe
            {
                check.Expect(RustHost.cxrs_alloy_fsr_abi_size(0) == (nuint)sizeof(RustAlloyFsrFrame)
                             && RustHost.cxrs_alloy_fsr_abi_size(1) == (nuint)sizeof(RustAlloyFsrOut) && sizeof(UpscaleCmd) == 68,
                    $"the Rust mirrors keep their sizes (frame {sizeof(RustAlloyFsrFrame)}, out {sizeof(RustAlloyFsrOut)}, upscale {sizeof(UpscaleCmd)})");
            }
            OffSelfCheck(check);
            // the examples log a test refusal and read cx.log back: run-demo's own log, never a player's
            if (Native.Sym(SymbolMap.AppManager) != IntPtr.Zero) check.Skip("in a session: the FSR examples run in run-demo");
            else Examples(check, log);
        }
        finally { Post.Aa.V = aa; Post.Scale.V = scale; }
        log.Info(!check.Ok ? "Fsr.SelfCheck: FAILED" : Checker.Skipped > skipped ? "Fsr.SelfCheck: ran the rest (a skip above)" : "Fsr.SelfCheck: passed");
    }

    /// <summary>The approved examples.</summary>
    static partial void Examples(Checker check, ExtenderLog log);

    /// <summary>E3, a regression: FSR 3.1 picked but refused draws the frame as TAA did -- TAA, its 8-frame jitter, no FSR.</summary>
    private static void OffSelfCheck(Checker check)
    {
        Post.Aa.V = Post.AaFsr; Post.Scale.V = 0.67f;
        FsrState keep = _s;
        _s = new FsrState { Refused = "the self-check stands FSR down" };
        try
        {
            check.Expect(!On, "E3: FSR refused, FSR does not draw");
            PostStack.StockGettersFixture(true);
            check.Expect(PostChain.TaaOn, "E3: FSR refused, TAA runs in the post stack");
            PostStack.StockGettersFixture(false);
            check.Expect(PostChain.JitterPhases(2560) == 8, $"E3: FSR refused, the jitter repeats after 8 (got {PostChain.JitterPhases(2560)})");
        }
        finally { _s = keep; }
    }
}
