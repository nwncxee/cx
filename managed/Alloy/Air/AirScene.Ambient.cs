using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>Unified ambient airborne grain pool shared across the desert, frost, ash, swamp, and coastal presets:
/// sand/ash flakes, 6-point frost crystals, glowing rising embers, blinking fireflies/spores, and sea spray.</summary>
internal sealed class AirAmbient() : AirGrains(AirScene.MaxAmbient)
{
    /// <summary>Per grain, preferred equilibrium height above its local floor, in metres.</summary>
    public readonly float[] HomeUp = new float[AirScene.MaxAmbient];

    /// <summary>Per grain, sub-kind selector within the active preset layer (e.g. ember vs ash, crystal vs glint, firefly vs spore).</summary>
    public readonly byte[] Variant = new byte[AirScene.MaxAmbient];

    /// <summary>Active ambient particle layer seeded for the current area (<see cref="AirLayer.None"/> when inactive).</summary>
    public AirLayer Layer;

    /// <summary>True when grains are active for the current area.</summary>
    public bool Seeded;
}

internal static partial class AirScene
{
    /// <summary>Capacity and player-centred horizontal wrap span (metres) for the ambient preset grain pool.</summary>
    internal const int MaxAmbient = 512;
    private const float AmbientHalf = 24f, AmbientEdge = 0.35f;
    private const uint AmbientSalt = 0x3C6EF372u; // not-an-offset: a hash salt

    private static bool AmbientEnabled(AirLayer layer) => layer switch
    {
        AirLayer.Sand => Air.Sand.V,
        AirLayer.Frost => Air.Frost.V,
        AirLayer.Embers => Air.Embers.V,
        AirLayer.Spores => Air.Spores.V,
        AirLayer.Spray => Air.Spray.V,
        _ => false,
    };

    private static bool AmbientOn(AirSceneState s) => s.Ambient.Seeded && AmbientEnabled(s.Ambient.Layer);

    /// <summary>True while ambient preset grains draw this frame.</summary>
    internal static bool HasAmbient => _s.Laid && On(_s) && AmbientOn(_s);

    private static AirLayer AmbientLayerOf(AirLook look, bool night)
        => look.Layers(night) & (AirLayer.Sand | AirLayer.Frost | AirLayer.Embers | AirLayer.Spores | AirLayer.Spray);

    private static byte AmbientLayerCode(AirLayer layer) => layer switch
    {
        AirLayer.Sand => 0,
        AirLayer.Frost => 1,
        AirLayer.Embers => 2,
        AirLayer.Spores => 3,
        _ => 4,
    };

    /// <summary>Seed ambient preset grains about <paramref name="feet"/> when the area's look calls for one.</summary>
    private static void SeedAmbient(AirSceneState s, Vector2 feet)
    {
        AirLayer layer = AmbientLayerOf(s.Look, s.Night);
        AirAmbient g = s.Ambient;
        g.Layer = layer;
        g.Seeded = layer != AirLayer.None;
        if (!g.Seeded) return;
        RustHost.P19TailsAirSeedAmbient(
            AmbientLayerCode(layer), feet, g.Clock, s.Laid, s.Indoors, s.Night,
            s.Ox, s.Oy, s.DarkW, s.DarkH, s.DarkOutside, s.DarkRows, s.Floor,
            g.Pos, g.Vel, g.Kick, g.Spin, g.Phase, g.Rate, g.Dark, g.Births, g.Born, g.HomeUp, g.Variant);
    }

    /// <summary>Toggle outdoor night fireflies when day breaks or night falls in a swamp.</summary>
    private static void RefreshAmbientNight(AirSceneState s)
    {
        AirAmbient g = s.Ambient;
        if (!g.Seeded || g.Layer != AirLayer.Spores || s.Indoors) return;
        byte target = s.Night ? (byte)1 : (byte)0;
        for (int i = 0; i < MaxAmbient; i += 4)
            g.Variant[i] = target;
    }

    /// <summary>Advance all active ambient preset grains by <paramref name="dt"/> seconds. Hot: allocates nothing.</summary>
    private static void StepAmbient(AirSceneState s, float dt)
    {
        AirAmbient g = s.Ambient;
        if (!AmbientOn(s) || !float.IsFinite(dt) || dt <= 0f) return;
        g.Clock += dt;
        AirFront f = s.Front;
        AirWindWave ww = s.Wave;
        GroundMist.Corner(out _, out _, out Vector2 feet);
        var p = new RustTailsAirGrainStepParams
        {
            Dt = dt,
            Clock = g.Clock,
            DriftX = s.Drift.X,
            DriftY = s.Drift.Y,
            WindDirX = s.Dir.X,
            WindDirY = s.Dir.Y,
            FrontDirX = f.Dir.X,
            FrontDirY = f.Dir.Y,
            FrontStrength = f.Strength,
            WaveAmp = ww.Amp,
            WaveDirX = ww.Dir.X,
            WaveDirY = ww.Dir.Y,
            WavePhase = ww.Phase,
            FeetX = feet.X,
            FeetY = feet.Y,
            Ox = s.Ox,
            Oy = s.Oy,
            DarkW = s.DarkW,
            DarkH = s.DarkH,
            Layer = AmbientLayerCode(g.Layer),
            FrontLive = f.Live ? (byte)1 : (byte)0,
            Indoors = s.Indoors ? (byte)1 : (byte)0,
            DarkOutside = s.DarkOutside ? (byte)1 : (byte)0,
            Laid = s.Laid ? (byte)1 : (byte)0,
        };
        if (ww.Amp > 0f && WorldImpulses.HasActive)
        {
            Span<float> gm = stackalloc float[MaxAmbient];
            for (int i = 0; i < MaxAmbient; i++)
                gm[i] = WorldImpulses.GustMaskAt(new Vector2(g.Pos[i].X, g.Pos[i].Y));
            RustHost.P19TailsAirStepAmbient(
                in p, s.Floor, s.DarkRows, gm, g.Pos, g.Vel, g.Kick, g.Spin, g.Phase, g.Rate, g.Dark, g.Born, g.HomeUp, g.Variant);
        }
        else
        {
            RustHost.P19TailsAirStepAmbient(
                in p, s.Floor, s.DarkRows, ReadOnlySpan<float>.Empty, g.Pos, g.Vel, g.Kick, g.Spin, g.Phase, g.Rate, g.Dark, g.Born, g.HomeUp, g.Variant);
        }
    }

    /// <summary>Radial edge fade within <see cref="AmbientHalf"/> of <paramref name="feet"/> so ambient particles
    /// dissolve smoothly without a square boundary seam.</summary>
    internal static float AmbientFade(Vector3 p, Vector2 feet)
        => RustHost.P19TailsAirEdgeFade(p, feet, AmbientHalf, AmbientEdge);
}
