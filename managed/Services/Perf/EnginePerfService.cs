using CX.Framework;

namespace CX.Services.Perf;

/// <summary>Thin managed host service that registers the <c>perf</c> knob group and initializes the
/// Tier 1 &amp; Tier 2 Rust engine CPU acceleration services in <c>cx_host</c>.</summary>
public sealed class EnginePerfService : IExtenderService
{
    public int InitOrder => 200;

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        if (!EnginePerfKnobs.Enabled.Boot)
        {
            log.Info("perf: disabled (perf.enabled=0)");
            return;
        }
        uint mask = RustHost.PerfEngineInit(hooks);
        log.Info($"perf: CPU optimizations active (mask=0x{mask:x2})");
    }
}
