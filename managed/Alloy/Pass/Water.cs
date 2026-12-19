using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>water</c> group (spec §4.3): the storage <see cref="FrameSnapshot"/> reads. The master is
/// ChatOnly (ADR 0030): off means no water anywhere, which is nobody's setting. Touched from
/// <see cref="RenderCommands.Register"/> so the group declares at Initialize on the main thread.</summary>
internal static class Water
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Fluid, Splashes, WetLens;
    internal static readonly Knob<string> FluidQuality, Buoyancy, Area;
    internal static readonly Knob<float> Caustics, Foam, Clarity;

    /// <summary>The <see cref="FluidQuality"/> dropdown values, cheapest first.</summary>
    internal static readonly string[] QualityLevels = ["Low", "Medium", "High"];

    /// <summary>The <see cref="Buoyancy"/> dropdown values.</summary>
    internal static readonly string[] BuoyancyModes = ["Off", "Creatures", "All"];

    static Water()
    {
        G = KnobGroup.Declare("water", "Graphics", "Environment", master: "Water",
            masterHelp: "Draw water (the stock water shader, reflecting the finished frame). Off, no water is drawn "
                      + "at all: there is no stock water pass left behind it, so this is a cfg-only switch.",
            masterTier: Tier.ChatOnly, order: 648, title: "Water", alloyOnly: true);
        Enabled = G.Master!.AllowServer();
        G.Status = Describe;

        Fluid = G.Toggle("fluid", "Fluid water simulation", false, Tier.User, Effect.Live,
            help: "Replaces stock water with GPU shallow-water fluid simulation: physical waves, shore foam, refracted seabed caustics, subsurface scattering, wakes, and splashes. Off keeps stock water.",
            changed: AlloyRenderer.VkFluidWaterOnToggle)
            .AllowServer();
        Fluid.Note = static () => !Fluid.V ? null
            : AlloyRenderer.VkFluidWaterSurfaceFailed
                ? "Fluid water shader failed to build — falling back to stock water (see cx.log)."
            : AlloyGate.Alloy && PartTable.BumpyWaterResolved && !PartTable.BumpyWaterOn
                ? "NWN's Shiny Water option is off — classic water tiles will not use fluid simulation."
            : null;
        FluidQuality = G.Dropdown("fluid_quality", "Fluid simulation detail", QualityLevels, "Medium",
            tier: Tier.Advanced, effect: Effect.Live,
            help: "Grid resolution, solver substeps, and splash particle budget for simulated fluid water.")
            .Ladder(Quality.Effects, "Low", "Medium", "High", "High").AllowServer();
        Splashes = G.Toggle("splashes", "Water splashes & spray", true, Tier.User, Effect.Live,
            help: "GPU ballistic water droplets and shore spray from wading creatures, spell impacts, and breaking waves, wetting nearby ground on landing.")
            .AllowServer();
        WetLens = G.Toggle("wet_lens", "Underwater wet-lens droplets", true, Tier.User, Effect.Live,
            help: "Water droplets and runoff streaks clinging to the camera lens for a few seconds after surfacing from underwater.")
            .AllowServer();
        Caustics = G.Slider("caustics", "Underwater caustics", 0f, 2f, 0.1f, 1f,
            tier: Tier.Advanced, effect: Effect.Live,
            help: "Brightness of animated light patterns refracted through waves onto submerged riverbeds and shores. 0 = off.")
            .AllowServer();
        Foam = G.Slider("foam", "Shore & crest foam", 0f, 2f, 0.1f, 1f,
            tier: Tier.Advanced, effect: Effect.Live,
            help: "Intensity of sea foam along shorelines, obstacles, wakes, and breaking wave crests. 0 = off.")
            .AllowServer();
        Clarity = G.Slider("clarity", "Water clarity", 0.2f, 3f, 0.1f, 1f,
            tier: Tier.Advanced, effect: Effect.Live,
            help: "How far light penetrates before deep-water absorption takes over. Lower = murky river or swamp; higher = clear coastal sea.")
            .AllowServer();
        Buoyancy = G.Dropdown("buoyancy", "Wave buoyancy", BuoyancyModes, "Creatures",
            tier: Tier.User, effect: Effect.Live,
            help: "Bobs swimming creatures (above 75% of standing height, never below ground) and optional placeables with simulated waves. Creatures = auto for creatures, placeables.2da CxBuoyancy opt-in for placeables; All = auto for both unless CxBuoyancy 0 pins them.")
            .AllowServer();
        Area = G.Text("area", "Water area alias", "",
            tier: Tier.ChatOnly, effect: Effect.Live,
            help: "Optional template area resref for instanced areas (CreateArea/CopyArea) so they inherit cx_water.2da rows. Empty uses the live area resref.",
            changed: FluidWater.OnAreaAliasChanged)
            .AllowServer();

        static bool FluidOn() => Fluid.V;
        FluidQuality.ShowIf = FluidOn;
        Splashes.ShowIf = FluidOn;
        WetLens.ShowIf = FluidOn;
        Caustics.ShowIf = FluidOn;
        Foam.ShowIf = FluidOn;
        Clarity.ShowIf = FluidOn;
        Buoyancy.ShowIf = FluidOn;
    }

    private static string Describe()
        => FluidWater.Active ? $"{FrameSnapshot.Describe()}  |  {FluidWater.Describe()}" : FrameSnapshot.Describe();
}
