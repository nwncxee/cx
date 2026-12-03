using CX.Framework;

namespace CX.Services.Anim;

/// <summary>
/// Eased animation crossfades (<c>anim.crossfade</c>), backed by Rust (`cx_host::services::crossfade`).
/// </summary>
public sealed class CrossfadeService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _ = AnimKnobs.G;
        SelfCheckGuard.Run("CrossfadeService.SelfCheck", log, () =>
        {
            var check = new Checker(log);
            check.Expect(SelfCheck(), "a crossfade weight eases in and out: 0 and 1 kept, rising, level at both ends, anything outside (0, 1) untouched");
            log.Info(check.Ok ? "CrossfadeService.SelfCheck: passed" : "CrossfadeService.SelfCheck: FAILED");
        });
        _ = RustHost.AnimCrossfadeInit(hooks);
    }

    /// <summary>Smoothstep inside (0, 1); the weights the engine sets outright (0, 1) pass unchanged.</summary>
    internal static float Ease(float w) => RustHost.AnimCrossfadeEase(w);

    /// <summary>The weight the hierarchy walk should be handed, knob included.</summary>
    internal static float Weight(float w) => RustHost.AnimCrossfadeWeight(w);

    /// <summary>The remap keeps the ends, never falls, starts and ends level, and leaves 0, 1, outside values and NaN alone.</summary>
    internal static bool SelfCheck()
    {
        const int N = 100;
        float prev = 0f;
        bool rising = true;
        for (int i = 1; i <= N; i++)
        {
            float e = Ease(i / (float)N);
            rising &= e >= prev;
            prev = e;
        }
        float h = 1f / N, first = Ease(h), last = 1f - Ease(1f - h);
        bool level = first < 4f * h * h && last < 4f * h * h;
        return rising && level && Ease(0f) == 0f && Ease(1f) == 1f && Ease(0.5f) == 0.5f
               && Ease(-0.25f) == -0.25f && Ease(1.5f) == 1.5f && float.IsNaN(Ease(float.NaN));
    }
}
