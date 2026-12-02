using CX.Framework;

namespace CX.Services.Perf;

/// <summary>Per-frame draw-path histogram thin wrapper backed by <c>cx_host::services::draw_stats</c>.</summary>
public sealed class DrawStatsService : IExtenderService
{
    /// <summary>True when <c>alloy.drawhooks=stats</c> armed the hooks.</summary>
    public static bool Enabled => RustHost.DrawStatsEnabled;

    /// <summary>Chain priority on RenderVertexData: below the shadow cull and the draw funnels.</summary>
    internal const int DrawPriority = 10;

    public void Initialize(ExtenderLog log, HookService hooks)
        => RustHost.DrawStatsInit(hooks, Alloy.Renderer.DrawHooks.Boot == Alloy.DrawFunnelService.DrawModeStats);

    /// <summary>Frame tick, logs + resets every ~900 frames.</summary>
    public static void EndFrame() => RustHost.DrawStatsEndFrame();
}
