using System;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Binds and self-checks the behaviour arithmetic (<see cref="BehaviorSolvers"/>,
/// <see cref="BehaviorMath"/>) backed by <c>cx_host::services::alloy_sims::BehaviorRustService</c>.</summary>
public sealed class BehaviorService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        RustHost.P17AsBehaviorInit(hooks);
        SelfCheckGuard.Run("BehaviorService", log, () =>
        {
            BehaviorMath.SelfCheck(log);
            BehaviorSolvers.SelfCheck(log);
        });
    }
}
