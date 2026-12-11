using System;
using CX.Framework;

namespace CX.Ui;

/// <summary>What draws one step of the frame's 2D order. Each answers false to refuse the rest of the frame.</summary>
internal interface IGuiFrameSink
{
    /// <summary>CX's own windows on <paramref name="layer"/>.</summary>
    bool Windows(UiLayer layer);
    /// <summary>The game's own panels, bottom to top.</summary>
    bool Panels();
    /// <summary>Every NUI window.</summary>
    bool Nui();
    /// <summary>The game's two overlay scenes, <c>sceneGUI_Overlay</c> then the cursor's <c>sceneGUI_MouseOverlay</c>.</summary>
    bool Overlays();
}

/// <summary>The frame's 2D order, bottom to top, backed by Verus-verified <c>cx_core::ui_host_core::gui_frame_plan</c>.</summary>
internal static class GuiFrame
{
    private const byte StepUnderGui = 0;
    private const byte StepPanels = 1;
    private const byte StepBelowNui = 2;
    private const byte StepNui = 3;
    private const byte StepAboveNui = 4;
    private const byte StepPopup = 5;
    private const byte StepOverlays = 6;

    /// <summary>Walk the verified bottom-to-top 2D order. <paramref name="windows"/> false leaves CX's windows out.</summary>
    internal static bool Draw<T>(in T sink, bool windows) where T : struct, IGuiFrameSink
    {
        Span<byte> steps = stackalloc byte[7];
        int n = RustHost.UiHostGuiFramePlan(windows, steps);
        for (int i = 0; i < n; i++)
        {
            bool ok = steps[i] switch
            {
                StepUnderGui => sink.Windows(UiLayer.UnderGui),
                StepPanels => sink.Panels(),
                StepBelowNui => sink.Windows(UiLayer.BelowNui),
                StepNui => sink.Nui(),
                StepAboveNui => sink.Windows(UiLayer.AboveNui),
                StepPopup => sink.Windows(UiLayer.Popup),
                StepOverlays => sink.Overlays(),
                _ => true,
            };
            if (!ok) return false;
        }
        return true;
    }
}

/// <summary>What draws one step of the Alloy-off frame, whose 2D the engine draws around CX's two draw sites.</summary>
internal interface INkFrameSink
{
    /// <summary>CX's own windows on the layers <paramref name="from"/> to <paramref name="to"/>, drawn at once.</summary>
    void Windows(UiLayer from, UiLayer to);
    /// <summary>The rest of nuklear's chain and its own flush: every NUI window.</summary>
    void Nui();
}

/// <summary>The Alloy-off frame's 2D order, backed by Verus-verified <c>nk_frame_world_step</c> and <c>nk_frame_flush_from_layer</c>.</summary>
internal static class NkFrame
{
    /// <summary>The world view's tail: the world-anchored windows, under every panel. Only the frame's first world
    /// view draws them; <paramref name="drawn"/> says so to the flush.</summary>
    internal static void World<T>(in T sink, ref bool drawn) where T : struct, INkFrameSink
    {
        if (!RustHost.UiHostNkWorldStep(ref drawn)) return;
        sink.Windows(UiLayer.UnderGui, UiLayer.UnderGui);
    }

    /// <summary>Nuklear's flush: the world-anchored windows when no world view drew them (a menu), then CX's layers
    /// below NUI, NUI, the layer over it and the popups.</summary>
    internal static void Flush<T>(in T sink, bool worldDrawn) where T : struct, INkFrameSink
    {
        sink.Windows((UiLayer)RustHost.UiHostNkFlushFrom(worldDrawn), UiLayer.BelowNui);
        sink.Nui();
        sink.Windows(UiLayer.AboveNui, UiLayer.Popup);
    }
}
