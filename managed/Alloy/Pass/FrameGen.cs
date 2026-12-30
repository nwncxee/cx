using System.Numerics;
using CX.Framework;
using CX.Graphics.Rhi;
using CX.Rhi;

namespace CX.Alloy;

/// <summary>
/// FSR 3.1 frame generation: between every two frames the game draws, AMD's frame interpolation makes one more, and the
/// present shows both (<c>cx_vk::execute::frame_gen</c>). This keeps the setting, the session's refusal, what cx.log says
/// and the velocity on a frame nothing else painted it for.
/// </summary>
internal static class FrameGen
{
    /// <summary>Session-lifetime state: why it is off, the size last said, and the screen last prepared from with the
    /// presents before it.</summary>
    [SessionState]
    private sealed class FrameGenState
    {
        public string? Refused;
        public (int, int, int, int) Said;
        public (ImageId Screen, long Presents) Prepared;
    }

    private static FrameGenState _s = new();

    /// <summary>The setting is on and nothing refused it.</summary>
    internal static bool On => Post.FrameGen.V && _s.Refused == null;

    /// <summary>This frame's <paramref name="screen"/> was prepared from: its alpha entered the UI at 1, and the UI's draws
    /// keep in it how much of the world still shows.</summary>
    internal static bool WorldAlpha(VkBackend vk, ImageId screen) => !screen.IsNull && _s.Prepared == (screen, vk.Presents);

    /// <summary>World edge, or a camera cut: nothing is interpolated across it.</summary>
    internal static void Revoke() => RustHost.cxrs_alloy_frame_gen_revoke();

    /// <summary>Context loss: the session's refusal and history start over.</summary>
    internal static void Forget() { _s = new FrameGenState(); Revoke(); }

    /// <summary>The <c>post</c> panel's line: why frame generation is off for the session, or empty.</summary>
    internal static string PanelLine() => _s.Refused == null ? "" : $"Frame generation is off for this session: {_s.Refused}.";

    /// <summary>Generated frames per frame drawn over the last <paramref name="frames"/>, 0 to 1, from the count at their
    /// start, which <paramref name="count"/> moves on to now.</summary>
    internal static float Share(ref ulong count, int frames)
    {
        ulong now = AlloyDevice.VulkanMade is VkBackend vk ? vk.GeneratedFrames : 0, before = count;
        count = now;
        return now > before ? Math.Min(1f, (now - before) / (float)frames) : 0f;
    }

    /// <summary>The <c>[alloy]</c> stats term: generated frames shown so far, and how many were made with FSR's depth and
    /// motion.</summary>
    internal static string Stats(VkBackend vk) => On ? $", {vk.GeneratedFrames} generated frames ({vk.SharedFrames} with FSR's motion)" : "";

    /// <summary>Does the full-window world view at <paramref name="dw"/> x <paramref name="dh"/> generate a frame? Asked
    /// before the frame takes its screen: a ready one draws into the spare screen.</summary>
    internal static bool Ready(VkBackend vk, int rw, int rh, int dw, int dh, bool perspective, ExtenderLog log)
    {
        // under the area-change effect or the load's cover no one sees the world: the effect's pictures are the ones to
        // keep coming, and the pacer would hold back the frames that finish the load
        if (!On || !perspective || !GameGate.InWorld || AlloyRenderer.Capturing || CX.Ui.AreaSwap.Covering || LightmapBake.Covering
            || vk.FrameSize != (dw, dh)) return false;
        if (vk.FrameGenReady(rw, rh, dw, dh) is string why)
        {
            if (why is not (VkBackend.Settling or VkBackend.ScreenTaken)) Refuse(why, log);
            return false;
        }
        if (_s.Said != (rw, rh, dw, dh))
        {
            _s.Said = (rw, rh, dw, dh);
            log.Always($"FrameGen: a frame is generated between every two at {dw}x{dh}, from the world's depth and motion at {rw}x{rh}");
        }
        return true;
    }

    /// <summary>The finished world on <paramref name="screen"/>, before any UI, handed to frame generation with its depth and
    /// velocity. TAA and FSR paint the velocity and roll its history; on a frame neither drew, this does.</summary>
    internal static unsafe void Record(VkBackend vk, CommandList cl, ImageId screen, ImageId depth, Matrix4x4* vp, Matrix4x4* vpClean,
                                       int* viewport, float near, float far, float fovY, ExtenderLog log)
    {
        if (MotionVectors.Velocity.IsNull)
        {
            if (!MotionVectors.Record(vk, cl, viewport, vp, vpClean, depth, log)) { Refuse("the velocity pass did not build", log); return; }
            MotionVectors.RollHistory();
        }
        AlloyRenderer.VkSpillMotion(vk, cl, MotionVectors.Velocity, viewport, in MotionVectors.Prev, near, far, log);
        var f = new RustAlloyFrameGenFrame
        {
            Screen = screen.Value, Depth = depth.Value, Motion = MotionVectors.Velocity.Value,
            RenderW = viewport[2], RenderH = viewport[3], Near = near, Far = far, FovY = fovY,
            DeltaS = Fsr.DeltaS(), ClockReady = FrameDelta.Ready ? (byte)1 : (byte)0, View = (byte)Post.FrameGenView.V,
            Epoch = AreaClock.Epoch,
        };
        (int w, int h) = vk.FrameSize;
        if (!PostStack.OpaqueVk(vk, cl, screen, w, h, log, out bool stands))
        {
            if (stands) Refuse("the world's alpha could not be set", log);
            return;
        }
        int bytes = RustHost.cxrs_alloy_frame_gen_record(&f);
        if (bytes <= 0) return;
        cl.AppendRust(bytes);
        _s.Prepared = (screen, vk.Presents);
    }

    private static void Refuse(string why, ExtenderLog log)
    {
        if (_s.Refused != null) return;
        _s.Refused = why;
        log.Always($"FrameGen: frame generation is OFF for the session -- {why}. Every frame shown is one the game drew.");
    }

    /// <summary>Off-device: the mirror's size.</summary>
    internal static unsafe void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "FrameGen.SelfCheck");
        check.Expect(RustHost.cxrs_alloy_frame_gen_abi_size() == (nuint)sizeof(RustAlloyFrameGenFrame),
            $"the Rust mirror keeps its size ({sizeof(RustAlloyFrameGenFrame)})");
        log.Info(check.Ok ? "FrameGen.SelfCheck: passed" : "FrameGen.SelfCheck: FAILED");
    }
}
