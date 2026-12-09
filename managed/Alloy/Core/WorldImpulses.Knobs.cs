using CX.Framework;

namespace CX.Alloy;

/// <summary>The <c>impulses</c> knob group: global world shockwaves and wakes from spell blasts, projectiles,
/// creatures, and combat impacts across grass, cloth, water, particles, weather, volumetric fog, and air.</summary>
internal static partial class WorldImpulses
{
    internal static readonly KnobGroup G;
    internal static readonly Knob<bool> Enabled, Combat;
    internal static readonly Knob<float> Strength, Grass, Cloth, Water, Particles, Weather;

    static WorldImpulses()
    {
        G = KnobGroup.Declare("impulses", "Graphics", "Effects & Visuals", master: "World impulses",
            masterDefault: true,
            masterHelp: "Spell blasts, projectiles, and combat impacts send physical shockwaves and wakes through grass, cloth, water, particles, weather, fog, and mist.",
            order: 668, title: "World impulses", alloyOnly: true);
        Enabled = G.Master!.AllowServer();
        G.Status = Describe;

        Strength = G.Slider("strength", "Impulse strength", 0f, 2f, 0.05f, 1f,
                            help: "Overall intensity of physical world reactions to spell blasts, projectiles, and combat impacts.").AllowServer();

        G.Section("Per-system response");
        Grass = G.Slider("grass", "Grass & foliage", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                         help: "How strongly grass blades bend and flatten under spell shockwaves, projectiles, and swings.").AllowServer();
        Cloth = G.Slider("cloth", "Cloaks, banners & hair", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                         help: "How strongly cloaks, banners, hair, and swaying plants billow under nearby blasts and impacts.").AllowServer();
        Water = G.Slider("water", "Water ripples", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                         help: "Strength of expanding surface ripple rings on water from blasts, projectiles, and wading.").AllowServer();
        Particles = G.Slider("particles", "Particles & embers", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                             help: "How strongly nearby fire, smoke, and ambient emitter particles scatter when a shockwave sweeps past.").AllowServer();
        Weather = G.Slider("weather", "Rain, snow & fog", 0f, 2f, 0.05f, 1f, tier: Tier.Advanced,
                           help: "How strongly falling rain, snow, and volumetric fog part and swirl around spell blasts and wakes.").AllowServer();
        Combat = G.Toggle("combat", "Combat hit & swing impulses", true, tier: Tier.Advanced,
                          help: "Melee blows, critical hits, and weapon swings emit localized gusts into nearby grass, cloth, particles, and mist.").AllowServer();
    }
}
