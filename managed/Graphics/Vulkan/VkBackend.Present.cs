using System;
using System.Runtime.InteropServices;
using CX.Framework;
using CX.Rhi;
using static CX.Graphics.Rhi.VkNative;

namespace CX.Graphics.Rhi;

/// <summary>The window: the screen image the frame draws into, the present, resizes, and low-latency pacing. Rust
/// owns the surface and the swapchain; the shim hands it the game window's native handles on each present.</summary>
internal sealed unsafe partial class VkBackend
{
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr GetModuleHandleW(string? name);

    /// <summary>The words <see cref="FsrReady"/> and <see cref="DofReady"/> answer with while the window settles to a
    /// new size, which a caller tells from a real refusal.</summary>
    internal const string Settling = "the window is changing size";

    /// <summary>What <see cref="FrameGenReady"/> answers for a frame that took a window image before it asked: not this
    /// frame, and no refusal. Rust's text (<c>cx_vk::execute::frame_gen::SCREEN_TAKEN</c>).</summary>
    internal const string ScreenTaken = "the frame already draws into a window image";

    /// <summary>Why the game's window last gave no handles (a <c>RustHost.SdlWm*</c> code), or 0 while it gives them
    /// or the engine has no window: the refusal is said once per reason, not once a frame.</summary>
    private byte _windowNo;

    /// <summary>The window as Rust's surface takes it: the X display and window, or on Windows the module and the HWND.
    /// A zero window before the engine has one, which is no refusal. True, with a zero window, when the engine has a
    /// window Vulkan cannot be given (SDL would not name its handles, or it is on another window system): said once
    /// here, and Rust refuses the frames drawn for it. Allocates only where it logs.</summary>
    private bool WindowOf(out NativeWindowFfi w, ExtenderLog log)
    {
        w = default;
        byte err = RustHost.P16SdlNativeHandles(out RustSdlWmResult res);
        if (err == RustHost.SdlWmErrNoWindow)
        {
            _windowNo = 0;
            return false;
        }
        if (err == RustHost.SdlWmOk)
        {
            _windowNo = 0;
            ulong display = OperatingSystem.IsWindows() ? (ulong)(nint)GetModuleHandleW(null) : (ulong)res.Display;
            w = new NativeWindowFfi { Display = display, Window = (ulong)res.Window };
            return false;
        }
        if (err != _windowNo)
        {
            _windowNo = err;
            string why = SdlWindow.Native(out _, out _) ?? "SDL named its handles a moment later";
            log.Always($"VkBackend: the game window cannot take Vulkan's present -- {why}");
        }
        return true;
    }

    /// <summary>End the frame: submit what is held for it with the screen's move to presentable and present it to the
    /// game window. <paramref name="interval"/> (0 off, 1 vsync, -1 adaptive) picks the next acquire's present mode.
    /// <paramref name="keepPairs"/>: frame generation is on, so the window keeps the images its pairs need. False
    /// (logged) when the window refused the frame.</summary>
    internal bool Present(int interval, ExtenderLog log, bool lowLatency = true, bool keepPairs = false)
    {
        if (!OnThread("Present")) return false;
        // no window yet (headless, or before the engine's first swap): a zero window, which Rust ends the frame for
        // with nothing shown -- the held work still submits and the frame-in-flight wait still turns. A window
        // Vulkan cannot reach ends the frame the same way, but a frame drawn for it is refused
        bool unpresentable = WindowOf(out NativeWindowFfi w, log);
        byte s = cxrs_vk_swap_present(_dev, interval, B(lowLatency), &w, B(unpresentable), B(keepPairs));
        // not yet: the frame ended, and a refused pipeline is queued to be built again
        bool again = s == (byte)VkStatus.NotYet, ok = again || Ok(s);
        if (again) WakeLinker();
        DrainWhenDone();
        // Rust ended the frame and ran its move-back check inside the present; the residents' turn at the frame's
        // end is managed, so it is taken here (MoveBackCheck gives it to a caller that ends a frame by hand)
        Residents?.FrameEnd();
        return ok;
    }

    /// <summary>The frame at <paramref name="w"/> x <paramref name="h"/>: the spare screen remade at that size in the
    /// window's format; false when the device refused it. The old image dies after the frames in flight.</summary>
    internal bool Resize(int w, int h) => OnThread("Resize") && Ok(cxrs_vk_swap_resize(_dev, w, h));

    /// <summary>The window is being destroyed: the swapchain and the surface over it go now, while its display is still
    /// open. A later present makes them again.</summary>
    internal void ReleaseWindow()
    {
        if (!OnThread("releasing the window")) return;
        cxrs_vk_swap_release_window(_dev);
        DrainWhenDone();
    }

    /// <summary>The image the frame's last writers draw, top row first in the window's format: this frame's window
    /// image, acquired on the first ask, or the spare screen while there is no window to draw. Null before
    /// <see cref="Resize"/> sized it.</summary>
    internal ImageId Screen() => OnThread("Screen") ? new ImageId(cxrs_vk_swap_screen(_dev)) : default;

    /// <summary>The screen already taken this frame, without acquiring one.</summary>
    internal ImageId ScreenNow => new(cxrs_vk_swap_screen_now(_dev));

    /// <summary>The present target is sized: <see cref="Screen()"/> has an answer. Asks for no window image.</summary>
    internal bool HasScreen => cxrs_vk_swap_has_screen(_dev) != 0;

    /// <summary>The screen's format, or <see cref="Format.Unknown"/> before it is sized.</summary>
    internal Format ScreenFormat => HasScreen ? (Format)cxrs_vk_swap_screen_format(_dev) : Format.Unknown;

    /// <summary>The height to flip <paramref name="i"/>'s rows at when it is stored top row first; 0 otherwise.</summary>
    internal int FlipHeight(ImageId i) => i.IsNull || Fake != null ? 0 : cxrs_vk_img_flip_height(_dev, i.Value);

    /// <summary>Why a surface whose images allow only <paramref name="usage"/> (raw <c>VkImageUsageFlags</c> bits) cannot
    /// be presented to, or null when it can: the swapchain draws into its images and blits the frame into them. Touches
    /// no device.</summary>
    internal static string? SurfaceRefusal(uint usage)
    {
        byte* why = stackalloc byte[WhyCap];
        nuint len = 0;
        return cxrs_vk_swap_surface_refusal(usage, why, WhyCap, &len) != 0 ? Refused(why, len) : null;
    }

    /// <summary>Rows <paramref name="y"/> up <paramref name="h"/> counted from the bottom of an image
    /// <paramref name="height"/> tall, as the rows from its top they cover, clipped at the top edge.</summary>
    internal static (int Y, int H) FlipRows(int height, int y, int h)
    {
        RustP16VkFlipRowsResult r = RustHost.P16VkFlipRows(height, y, h);
        return (r.Y, r.H);
    }

    /// <summary>The spare screen's size: the frame's, or (0, 0) before it is sized.</summary>
    internal (int W, int H) FrameSize
    {
        get
        {
            int w = 0, h = 0;
            return Ok(cxrs_vk_swap_frame_size(_dev, &w, &h)) ? (w, h) : (0, 0);
        }
    }

    /// <summary>Frames the window has shown.</summary>
    internal long Presents => (long)cxrs_vk_swap_presents(_dev);

    /// <summary>The low-latency extension this device paces with.</summary>
    internal LowLatencyKind LowLatency => (LowLatencyKind)cxrs_vk_lat_kind(_dev);

    /// <summary>Human-readable summary of low-latency state for boot and status lines.</summary>
    internal string LowLatencyStatus => Text(_dev, &cxrs_vk_lat_status);

    /// <summary>Mark the start of the frame's render submits for the driver's pacing.</summary>
    internal void BeginRenderSubmit(bool lowLatency)
    {
        if (OnThread("BeginRenderSubmit")) cxrs_vk_lat_begin_render_submit(_dev, B(lowLatency));
    }

    /// <summary>Pace the start of the next frame right before the engine loops back to input polling.</summary>
    internal void LowLatencySleep(bool lowLatency)
    {
        if (!OnThread("LowLatencySleep")) return;
        double ms = 0;
        cxrs_vk_lat_sleep(_dev, B(lowLatency), &ms);
    }

    /// <summary>Average driver-measured render latency and render-queue wait in milliseconds since the last take.
    /// False when no completed reports exist.</summary>
    internal bool TakeLatencyTimingsMs(out int count, out double renderMs, out double queueMs)
    {
        LatencyTakeFfi t = default;
        if (!Ok(cxrs_vk_lat_take(_dev, &t)) || t.Count <= 0)
        {
            count = 0;
            renderMs = queueMs = 0;
            return false;
        }
        count = t.Count;
        renderMs = t.RenderMs;
        queueMs = t.QueueMs;
        return true;
    }
}
