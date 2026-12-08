using System;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>air</c> group: what hangs in an area's air and how it moves -- dust, mist, motes, pollen, haze
/// and leaves, chosen by the area's place. Off by default and drawn with Volumetric fog on or off; every key is
/// one a server may hold. Touched from <see cref="RenderCommands.Register"/>.</summary>
internal static class Air
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled;
    internal static readonly Knob<string> Quality, Place;
    internal static readonly Knob<float> Dust;

    /// <summary>The <see cref="Quality"/> values, cheapest first.</summary>
    internal static readonly string[] Levels = { "low", "medium", "high" };

    /// <summary>Does the air lie still at the user's Air detail: at Low no gust, blast or walker stirs it.</summary>
    internal static bool Still => Quality.V == Levels[0];
    /// <summary>The <see cref="Place"/> values: <c>auto</c> reads the area, the rest name a place's look.</summary>
    internal static readonly string[] Places = ["auto", .. Array.ConvertAll(AirPlaces.Kinds, k => k.Name)];

    static Air()
    {
        G = KnobGroup.Declare("air", "Graphics", "Environment", master: "Air & dust effects", masterDefault: false,
            masterHelp: "Adds floating dust in crypts, night mist near water, warm lamplight motes, and outdoor pollen or leaves that drift and react to movement.",
            order: 646, title: "Air & dust", alloyOnly: true);
        Enabled = G.Master!.AllowServer();
        Quality = G.Dropdown("quality", "Air motion detail", Levels, "medium", new[] { "Low", "Medium", "High" },
                             tier: Tier.Advanced,
                             help: "How lively airborne particles are. Low drifts gently without reacting to gusts, spells, or footsteps.")
                  .Ladder(CX.Alloy.Quality.Effects, "low", "low", "medium", "high").AllowServer();
        Dust = G.Slider("dust", "Floor dust", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                        help: "Amount of settling floor dust in dusty indoor spaces such as crypts. 0 disables floor dust.").AllowServer();
        Place = G.Dropdown("place", "Place", Places, "auto",
                           new[] { "From the area", "None", "Crypt", "City", "Forest", "Meadow", "Desert", "Frost", "Ash", "Swamp", "Coastal" },
                           tier: Tier.ChatOnly, help: "Which place's air the area takes; From the area reads its tileset and tiles.").AllowServer();
    }
}
