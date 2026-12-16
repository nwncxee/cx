using CX.Framework;
using CX.Graphics.Rhi;

namespace CX.Alloy;

/// <summary>Where Alloy's frame lands: Vulkan's screen, sized to the window here and presented by Vulkan
/// itself. The world frame marks it composed; the GUI flush that draws over it hands it back.</summary>
internal static class PresentTarget
{
    private static ExtenderLog? _log;

    internal static void Attach(ExtenderLog log) => _log = log;

    /// <summary>The framebuffer GL code would bind for the screen. ponytail: GL paths still compiled in bind 0;
    /// none runs on Vulkan, and they go with the GL backend.</summary>
    internal static uint Fbo46 => 0;

    /// <summary>Is there a GL target for a frame to land on? Never: the frame is Vulkan's.</summary>
    internal static bool Usable => false;

    /// <summary>The screen's size.</summary>
    internal static int Width => RustHost.P19RendererPresentStats().Width;
    /// <inheritdoc cref="Width"/>
    internal static int Height => RustHost.P19RendererPresentStats().Height;

    /// <summary>Size Vulkan's screen to the window, once per size; a refusal fails Alloy, said once.
    /// Dimensions are committed to Rust state strictly AFTER resize succeeds so a refusal never latches stale sizes.</summary>
    internal static void Ensure(int w, int h)
    {
        RustRendererPresentEnsurePlan plan = RustHost.P19RendererPresentPlanEnsure(w, h);
        if (plan.Action != RustHost.P19PresentActResize) return;
        int cw = plan.ClampedW, ch = plan.ClampedH;
        if (_log == null || AlloyDevice.Vulkan(_log) is not VkBackend vk || !vk.Resize(cw, ch))
            AlloyGate.Fail($"Vulkan's {cw}x{ch} screen was refused (logged above)");
        else if (RustHost.P19RendererPresentCommitResize(cw, ch))
        {
            _log.Info($"PresentTarget: Vulkan's frame is {cw}x{ch}, drawn straight into the window's image");
            if (Fsr.On) vk.PrewarmFsr(PostChain.RenderSize(cw), PostChain.RenderSize(ch), cw, ch);
            AlloyRenderer.PrewarmColdAsync(vk, _log);
        }
    }

    /// <summary>The world frame is about to composite into the image: the GUI flush draws over it as it is.</summary>
    internal static void MarkComposed() => RustHost.P19RendererPresentMarkComposed();

    /// <summary>Has the world composited this frame? Its frame then ran the deferred work already.</summary>
    internal static bool Composed => RustHost.P19RendererPresentStats().Composed != 0;

    /// <summary>The frame is finished: the next GUI flush starts a new one.</summary>
    internal static void HandBack() => RustHost.P19RendererPresentHandBack(onlyIfComposed: false);

    /// <summary><see cref="HandBack"/> when the world composited and nothing has handed it back yet.</summary>
    internal static void HandBackIfOwed() => RustHost.P19RendererPresentHandBack(onlyIfComposed: true);

    /// <summary>The screen's size and its hand-backs this session.</summary>
    internal static string Stats()
    {
        RustRendererPresentStatsOut s = RustHost.P19RendererPresentStats();
        return s.Width == 0 ? "present: no screen yet" : $"present: {s.Width}x{s.Height} Vulkan screen, {s.HandBacks} hand-backs";
    }

    /// <summary>A lost device takes the screen with it; the next <see cref="Ensure"/> sizes a fresh one.</summary>
    internal static void ContextLost() => RustHost.P19RendererPresentContextLost();
}
