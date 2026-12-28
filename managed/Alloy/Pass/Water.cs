using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>water</c> group (spec §4.3): the storage <see cref="FrameSnapshot"/> reads. The master is
/// ChatOnly (ADR 0030): off means no water anywhere, which is nobody's setting. Touched from
/// <see cref="RenderCommands.Register"/> so the group declares at Initialize on the main thread.</summary>
internal static class Water
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Fluid, FluidMaterials, Splashes, WetLens, Spills, Blood, ForceBuoyancy;
    internal static readonly Knob<string> FluidQuality, Area;
    internal static readonly Knob<float> Caustics, Foam, Clarity, ForceBuoyancyLevel;

    /// <summary>The <see cref="FluidQuality"/> dropdown values, cheapest first.</summary>
    internal static readonly string[] QualityLevels = ["Low", "Medium", "High"];

    private const string SurfaceFailedNote = "Fluid water shader failed to build — falling back to stock water (see cx.log).";

    static Water()
    {
        G = KnobGroup.Declare("water", "Graphics", "Environment", master: "Water",
            masterHelp: "Draw water (the stock water shader, reflecting the finished frame). Off, no water is drawn "
                      + "at all: there is no stock water pass left behind it, so this is a cfg-only switch.",
            masterTier: Tier.ChatOnly, order: 648, title: "Water", alloyOnly: true);
        Enabled = G.Master!.AllowServer();
        G.Status = Describe;

        Fluid = G.Toggle("fluid", "Fluid water simulation", false, Tier.User, Effect.Live,
            help: "Replaces stock water with GPU shallow-water fluid simulation: physical waves, shore foam, refracted seabed caustics, subsurface scattering, wakes, and splashes. Off keeps stock water, except where the module marks its water as fluid.",
            changed: AlloyRenderer.VkFluidWaterOnToggle)
            .AllowServer();
        Fluid.Note = static () => !Fluid.V ? null
            : AlloyRenderer.VkFluidWaterSurfaceFailed
                ? SurfaceFailedNote
            : AlloyGate.Alloy && PartTable.BumpyWaterResolved && !PartTable.BumpyWaterOn
                ? "NWN's Shiny Water option is off — classic water tiles will not use fluid simulation."
            : null;
        FluidMaterials = G.Toggle("fluid_materials", "Fluid water chosen by the module", true, Tier.User, Effect.Live,
            help: "Simulates the water a module marks as fluid in its material files, even while Fluid water simulation is off. Off keeps stock water there too.",
            changed: AlloyRenderer.VkFluidWaterOnToggle)
            .AllowServer();
        FluidMaterials.ShowIf = static () => !Fluid.V;
        FluidMaterials.Note = static () => !Fluid.V && FluidMaterials.V && AlloyRenderer.VkFluidWaterSurfaceFailed ? SurfaceFailedNote : null;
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
        Spills = G.Toggle("spills", "Spilled fluids", true, Tier.User, Effect.Live,
            help: "Pours the objects a module names as fluids: they splash, run over the ground, fill its cracks and dry. Off draws the objects' own models instead.")
            .AllowServer();
        Blood = G.Toggle("blood", "Dripping blood", true, Tier.User, Effect.Live,
            help: "A hit that draws blood in combat throws drops that stain the ground and the weapon, and the wound drips for a while. Off shows the game's own splash instead. Independent of Spilled fluids.")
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
        ForceBuoyancy = G.Toggle("force_buoyancy", "Force object buoyancy", false,
            Tier.Advanced, Effect.Live,
            help: "Applies one buoyancy level to every swimming creature and water-touching placeable, overriding per-instance, placeables.2da, and cx_water.2da values. Off at every launch and never saved.")
            .Session();
        ForceBuoyancyLevel = G.Slider("force_buoyancy_level", "Forced buoyancy level", 0f, 2f, 0.05f, 1f,
            tier: Tier.Advanced, effect: Effect.Live,
            help: "Buoyancy level applied to every object touching water while Force object buoyancy is on. 0 = still, 1 = normal, 2 = strong.")
            .Session();
        Area = G.Text("area", "Water area alias", "",
            tier: Tier.ChatOnly, effect: Effect.Live,
            help: "Optional template area resref for instanced areas (CreateArea/CopyArea) so they inherit cx_water.2da rows. Empty uses the live area resref.",
            changed: FluidWater.OnAreaAliasChanged)
            .AllowServer();

        static bool FluidOn() => Fluid.V || FluidMaterials.V;
        FluidQuality.ShowIf = FluidOn;
        Splashes.ShowIf = FluidOn;
        WetLens.ShowIf = FluidOn;
        Caustics.ShowIf = FluidOn;
        Foam.ShowIf = FluidOn;
        Clarity.ShowIf = FluidOn;
        ForceBuoyancy.ShowIf = FluidOn;
        ForceBuoyancyLevel.ShowIf = static () => FluidOn() && ForceBuoyancy.V;
    }

    private static string Describe()
        => FluidWater.Active ? $"{FrameSnapshot.Describe()}  |  {FluidWater.Describe()}" : FrameSnapshot.Describe();
}
