using System;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>air</c> group: what hangs in an area's air and how it moves -- floor dust, forest haze, ground
/// mist, wind wisps and streaks, motes, pollen, leaves, and biome particles, chosen by the area's place. Off by
/// default and drawn with Volumetric fog on or off; every key is one a server may hold. Touched from
/// <see cref="RenderCommands.Register"/>.</summary>
internal static class Air
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<bool> FloorDust, Haze, Mist, Wisps, Streaks, WindWaves,
                                        Motes, Pollen, Leaves, Sand, Frost, Embers, Spores, Spray;
    internal static readonly Knob<string> Quality, Place;
    internal static readonly Knob<float> Dust;

    /// <summary>Every individual effect toggle under <see cref="Enabled"/>.</summary>
    internal static readonly Knob<bool>[] EffectToggles;

    /// <summary>The <see cref="Quality"/> values, cheapest first.</summary>
    internal static readonly string[] Levels = { "low", "medium", "high" };

    /// <summary>Does the air lie still at the user's Air detail: at Low no gust, blast or walker stirs it.</summary>
    internal static bool Still => Quality.V == Levels[0];
    /// <summary>The <see cref="Place"/> values: <c>auto</c> reads the area, the rest name a place's look.</summary>
    internal static readonly string[] Places = ["auto", .. Array.ConvertAll(AirPlaces.Kinds, k => k.Name)];

    static Air()
    {
        G = KnobGroup.Declare("air", "Graphics", "Environment", master: "Air & dust effects", masterDefault: false,
            masterHelp: "Adds atmospheric air effects per biome: floor dust, forest haze, ground mist, wind wisps, lamplight motes, pollen, leaves, and ambient particles.",
            order: 646, title: "Air & dust", alloyOnly: true);
        Enabled = G.Master!.AllowServer();

        G.Accordion("Air effects");
        G.Section("Ground & mist");
        FloorDust = G.Toggle("floordust", "Floor dust & ground veils", true,
                             help: "Low volumetric dust on crypt floors and ground-hugging sand, snow, ash, or sea mist veils in outdoor biomes.",
                             changed: AirScene.MarkGroundDirty).AllowServer();
        Haze = G.Toggle("haze", "Forest haze", true,
                        help: "Soft volumetric atmospheric haze drifting among trees in forested areas.",
                        changed: AirScene.MarkGroundDirty).AllowServer();
        Mist = G.Toggle("mist", "Ground & night mist", true,
                        help: "Low-lying mist that gathers over outdoor water at night, lingers in swamps, and pools from mist emitters.",
                        changed: AirScene.MarkGroundDirty).AllowServer();

        G.Section("Wind");
        Wisps = G.Toggle("wisps", "Wind wisps", true,
                         help: "Curling translucent wind ribbons that sweep and swirl across outdoor areas in the breeze.").AllowServer();
        Streaks = G.Toggle("streaks", "Wind streaks", true,
                           help: "Fast wispy spindrift streaks that race across outdoor terrain during breezy weather and gusts.").AllowServer();
        WindWaves = G.Toggle("windwaves", "Wind waves", true,
                             help: "Travelling gusts and breathing wind waves that ripple through outdoor grass and surge airborne particles.").AllowServer();

        G.Section("Particles");
        Motes = G.Toggle("motes", "Lamp dust motes", true,
                         help: "Fine floating dust specks drifting through torchlight and lamp pools in dusty interiors.").AllowServer();
        Pollen = G.Toggle("pollen", "Pollen & seed fluff", true,
                          help: "Sunlit golden pollen specks and floating dandelion fluff drifting over outdoor meadows by day.").AllowServer();
        Leaves = G.Toggle("leaves", "Forest leaves", true,
                          help: "Tumbling leaves drifting down from forest trees and skittering along the ground in the wind.").AllowServer();
        Sand = G.Toggle("sand", "Desert sand", true,
                        help: "Blowing sand grains drifting across desert areas.").AllowServer();
        Frost = G.Toggle("frost", "Frost crystals", true,
                         help: "Falling ice crystals and shimmering frost glints in frozen areas.").AllowServer();
        Embers = G.Toggle("embers", "Embers & ash", true,
                          help: "Rising glowing embers and falling ash flakes in volcanic and lava areas.").AllowServer();
        Spores = G.Toggle("spores", "Swamp spores & fireflies", true,
                          help: "Drifting spores and blinking night fireflies in swamps and sewers.").AllowServer();
        Spray = G.Toggle("spray", "Coastal sea spray", true,
                         help: "Wind-blown sea spray droplets drifting over coastal areas and ships.").AllowServer();
        G.Accordion(null);
        G.Section("");

        EffectToggles =
        [
            FloorDust, Haze, Mist, Wisps, Streaks, WindWaves,
            Motes, Pollen, Leaves, Sand, Frost, Embers, Spores, Spray,
        ];

        Quality = G.Dropdown("quality", "Air motion detail", Levels, "medium", new[] { "Low", "Medium", "High" },
                             tier: Tier.Advanced,
                             help: "How lively airborne particles are. Low drifts gently without reacting to gusts, spells, or footsteps.")
                  .Ladder(CX.Alloy.Quality.Effects, "low", "low", "medium", "high").AllowServer();
        Dust = G.Slider("dust", "Floor dust amount", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                        help: "Amount of settling floor dust in dusty indoor spaces such as crypts. 0 disables floor dust.",
                        changed: AirScene.MarkGroundDirty).AllowServer();
        Place = G.Dropdown("place", "Place", Places, "auto",
                           new[] { "From the area", "None", "Crypt", "City", "Forest", "Meadow", "Desert", "Frost", "Ash", "Swamp", "Coastal" },
                           tier: Tier.ChatOnly, help: "Which place's air the area takes; From the area reads its tileset and tiles.").AllowServer();
    }
}
