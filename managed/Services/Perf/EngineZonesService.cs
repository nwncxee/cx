using CX.Framework;

namespace CX.Services.Perf;

/// <summary>Engine main-loop &amp; resource-demand timing zones thin wrapper backed by <c>cx_host::services::engine_zones</c>.</summary>
public sealed class EngineZonesService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
        => RustHost.EngineZonesInit(hooks, Alloy.Renderer.EngineZones.Boot);

    /// <summary>Outermost demands since boot: ticks in all, in models, in other restypes, and calls.</summary>
    public static long DemandTicks => RustHost.EngineZonesDemandTicks;
    public static long DemandMdlTicks => RustHost.EngineZonesDemandMdlTicks;
    public static long DemandOtherTicks => RustHost.EngineZonesDemandOtherTicks;
    public static long DemandCalls => RustHost.EngineZonesDemandCalls;

    /// <summary>Ticks in texture demands at any depth, decode included, never reset.</summary>
    public static long DemandTexTicks => RustHost.EngineZonesDemandTexTicks;

    /// <summary>True while the game thread is inside <c>CExoResMan::Demand</c> or, with <paramref name="step"/>, <c>NetProcessReceivedFrames</c>.</summary>
    public static bool ForegroundIoActive(bool step) => RustHost.EngineZonesForegroundIoActive(step);
}
