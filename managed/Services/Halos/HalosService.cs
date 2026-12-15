using CX.Framework;

namespace CX.Services.Halos;

/// <summary>The <c>halos</c> group: cross-renderer light halo toggle (<c>halos.enabled</c>).
/// Works live in both Alloy (gating <see cref="CX.Alloy.Effects.HalosOn"/>) and the stock OpenGL
/// renderer (via <c>HalosRustService</c> hooking <c>LightManager::GetLensFlareLights</c>).</summary>
internal static class HalosKnobs
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;

    static HalosKnobs()
    {
        G = KnobGroup.Declare("halos", "General", "General",
            master: "Light halos",
            masterHelp: "Shows glowing halos and lens flares around torches and bright lights. Turn off to disable light halos in both Alloy and the stock OpenGL renderer.",
            masterDefault: true,
            masterChanged: Sync,
            order: 104,
            title: "Light halos");
        Enabled = G.Master!.AllowServer();
        G.Status = static () => $"halos {(Enabled.V ? "on" : "off")} (vanilla hook {(RustHost.HalosIsArmed() ? "armed" : "inactive")})";
        Sync();
    }

    internal static void Sync() => RustHost.HalosSetEnabled(Enabled.V);
}

/// <summary>Thin managed host bridge for <c>HalosRustService</c> (<c>rust/cx_host/src/services/world/halos.rs</c>).</summary>
public sealed class HalosService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        _ = HalosKnobs.G;
        HalosKnobs.Sync();
        RustHost.HalosInit(hooks);
    }

    [SelfCheckSuite(SuitePhase.AfterServices)]
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        bool orig = HalosKnobs.Enabled.V;
        float origGain = CX.Alloy.Effects.Halos.V;
        try
        {
            check.Expect(HalosKnobs.Enabled.Key == "halos.enabled" && HalosKnobs.Enabled.Default
                         && HalosKnobs.Enabled.EffectiveCategory == "General"
                         && HalosKnobs.Enabled.EffectiveSubmenu == "General"
                         && HalosKnobs.Enabled.AlloyDep == AlloyRequirement.None,
                         "halos.enabled is a stock-compatible toggle in General » General defaulting to on");
            check.Expect(ReferenceEquals(CX.Alloy.Effects.G.Parent, HalosKnobs.Enabled),
                         "effects group parents on halos.enabled so Alloy brightness greys out when halos are off");

            CX.Alloy.Effects.Halos.Set(1f);
            HalosKnobs.Enabled.Set(true);
            check.Expect(RustHost.HalosIsEnabled() && CX.Alloy.Effects.HalosOn,
                         "enabling halos.enabled enables both the vanilla hook and the Alloy halo pass");

            HalosKnobs.Enabled.Set(false);
            check.Expect(!RustHost.HalosIsEnabled() && !CX.Alloy.Effects.HalosOn,
                         "disabling halos.enabled disables both the vanilla hook and the Alloy halo pass");

            HalosKnobs.Enabled.Set(true);
            CX.Alloy.Effects.Halos.Set(0f);
            check.Expect(RustHost.HalosIsEnabled() && !CX.Alloy.Effects.HalosOn,
                         "effects.halos=0 still disables Alloy halos while halos.enabled stays on");
        }
        finally
        {
            CX.Alloy.Effects.Halos.Set(origGain);
            HalosKnobs.Enabled.Set(orig);
        }
        log.Info(check.Ok ? "HalosService.SelfCheck: passed" : "HalosService.SelfCheck: FAILED");
    }
}
