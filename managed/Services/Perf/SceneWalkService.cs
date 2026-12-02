using CX.Framework;

namespace CX.Services.Perf;

/// <summary>Engine per-frame scene-walk bypass thin wrapper backed by <c>cx_host::services::scene_walk</c>.</summary>
public sealed class SceneWalkService : IExtenderService
{
    internal readonly record struct Decision(bool SkipBsp, bool SkipBuckets, bool Cadence);

    internal static Decision Decide(int skip)
    {
        RustSceneWalkDecision d = RustHost.SceneWalkDecide(skip);
        return new Decision(d.SkipBsp != 0, d.SkipBuckets != 0, d.Cadence != 0);
    }

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        SelfCheckGuard.Run("SceneWalk.SelfCheck", log, () => SelfCheck(log));
        RustHost.SceneWalkInit(hooks, Alloy.Renderer.SkipBuckets.Boot, Alloy.Renderer.EngineZones.Boot);
    }

    private static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "SceneWalk.SelfCheck");
        check.Expect(Decide(0) == new Decision(false, false, false), "0 runs both engine walks: the A/B");
        check.Expect(Decide(1) == new Decision(false, true, false), "1 skips only the bucket build");
        check.Expect(Decide(2) == new Decision(false, false, true), "2 keeps both walks and thins the bucket build's tile loops");
        check.Expect(Decide(3) == new Decision(true, true, false), "3, the default, stands both walks down");
        check.Expect(Decide(Alloy.Renderer.SkipBuckets.Default) == new Decision(true, true, false), "the knob's default is 3");
        log.Info(check.Ok ? "SceneWalk.SelfCheck: passed" : "SceneWalk.SelfCheck: FAILED");
    }
}
