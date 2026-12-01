using CX.Framework;

namespace CX.Services.DayNight;

/// <summary>
/// Owned day/night. Delegates all engine layout/symbol checks, native hooks, policy reading, and light/clock
/// shaping to the pure-Rust <c>DayNightRustService</c> via <see cref="RustHost"/>.
/// </summary>
public sealed class DayNightService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        SelfCheckGuard.Run("DayNightSelfCheck", log, () => DayNightSelfCheck.Run(log));
        RustHost.DayNightInit(hooks);
    }
}
