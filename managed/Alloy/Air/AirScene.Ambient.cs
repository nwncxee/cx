using System;
using System.Numerics;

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

    /// <summary>Seed ambient preset grains about <paramref name="feet"/> when the area's look calls for one.</summary>
    private static void SeedAmbient(AirSceneState s, Vector2 feet)
    {
        AirLayer layer = AmbientLayerOf(s.Look, s.Night);
        AirAmbient g = s.Ambient;
        g.Layer = layer;
        g.Seeded = layer != AirLayer.None;
        if (!g.Seeded) return;

        for (int i = 0; i < MaxAmbient; i++)
        {
            uint key = ((uint)i * 0x9E3779B1u ^ g.Births[i]++ * 0x85EBCA77u) ^ AmbientSalt;
            float x = feet.X + AmbientHalf * (2f * Hash(key, 0) - 1f);
            float y = feet.Y + AmbientHalf * (2f * Hash(key, 1) - 1f);
            float h = Hash(key, 2);
            float kindDraw = Hash(key, 9);
            (byte variant, float homeUp) = layer switch
            {
                AirLayer.Sand => (kindDraw < 0.70f ? (byte)0 : (byte)1, 0.08f + 2.72f * MathF.Pow(h, 2.2f)),
                AirLayer.Frost => (kindDraw < 0.65f ? (byte)0 : (byte)1, 0.25f + 7.25f * h),
                AirLayer.Embers => kindDraw < 0.45f
                    ? ((byte)0, 0.15f + 5.80f * h)
                    : ((byte)1, 0.30f + 6.20f * h),
                AirLayer.Spores => !s.Indoors && s.Night && (i & 3) == 0
                    ? ((byte)1, 0.45f + 2.35f * h)
                    : ((byte)0, 0.25f + 4.25f * h),
                _ => ((byte)0, 0.20f + 4.80f * MathF.Pow(h, 1.3f)),
            };
            g.Variant[i] = variant;
            g.HomeUp[i] = homeUp;
            int c = Column(s, x, y);
            Afloat(g, i, key, new Vector3(x, y, (c >= 0 ? s.Floor[c] : 0f) + homeUp));
            g.Dark[i] = c < 0 || (s.Indoors && IsDarkTile(s, x, y));
        }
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
        if (!AmbientOn(s)) return;
        g.Clock += dt;
        AirFront f = s.Front;
        AirLayer layer = g.Layer;
        Vector2 frontV = f.Live ? f.Dir * (RacePerSpeed * f.Strength) : Vector2.Zero;
        float follow = 1f - MathF.Exp(-dt / (f.Live ? RaceTau : FollowTau)), fade = MathF.Exp(-dt / KickTau);
        AirWindWave ww = s.Wave;
        float waveAmp = ww.Amp;
        bool waveOn = waveAmp > 0f;
        Vector2 waveStep = ww.Dir * WaveFreq, waveDir = ww.Dir;
        float wavePhase = ww.Phase;
        Vector2 baseSand = s.Drift * 1.45f + s.Dir * 0.35f + frontV;
        Vector2 baseFrost = s.Drift * 1.15f + frontV;
        Vector2 lat = new(-s.Dir.Y, s.Dir.X);
        Vector2 baseEmber0 = s.Drift * 0.90f + frontV;
        Vector2 baseEmber1 = s.Drift * 0.85f + frontV;
        Vector2 baseSpore0 = s.Drift * 0.55f + frontV * 0.65f;
        Vector2 baseSpore1 = s.Drift * 0.25f + frontV * 0.35f;
        Vector2 baseSpray = s.Drift * 1.35f + s.Dir * 0.45f + frontV;
        float frostClock = g.Clock * 1.8f, ember0Clock = g.Clock * 2.2f, ember1Clock = g.Clock * 1.3f, sporeClock = g.Clock * 1.4f;
        const float InvTau = 1f / MathF.Tau, Span = 2f * AmbientHalf;
        GroundMist.Corner(out _, out _, out Vector2 feet);
        float minX = feet.X - AmbientHalf, minY = feet.Y - AmbientHalf;

        for (int i = 0; i < MaxAmbient; i++)
        {
            Vector3 p = g.Pos[i];
            int c = Column(s, p.X, p.Y);
            float floor = c >= 0 ? s.Floor[c] : 0f;
            float seed = g.Phase[i].X * InvTau;
            byte variant = g.Variant[i];

            Vector3 air;
            switch (layer)
            {
                case AirLayer.Sand:
                {
                    float homeZ = c >= 0 ? (floor + g.HomeUp[i] - p.Z) * 0.45f : 0f;
                    float surge = waveOn ? WaveSurgeAt(waveAmp, waveStep, wavePhase, p.X, p.Y) : 0f;
                    Vector2 xy = waveOn ? baseSand + waveDir * (surge * 1.1f) : baseSand;
                    air = new Vector3(xy, homeZ + surge * 0.08f);
                    break;
                }
                case AirLayer.Frost:
                {
                    float fall = -(0.28f + 0.27f * seed);
                    float flutter = MathF.Sin(frostClock + g.Phase[i].Y) * 0.18f;
                    Vector2 xy = baseFrost + lat * flutter;
                    if (waveOn)
                    {
                        float surge = WaveSurgeAt(waveAmp, waveStep, wavePhase, p.X, p.Y);
                        xy += waveDir * (surge * 0.7f);
                    }
                    air = new Vector3(xy, fall);
                    break;
                }
                case AirLayer.Embers:
                {
                    if (variant == 0)
                    {
                        (float sH, float cH) = MathF.SinCos(ember0Clock + g.Phase[i].Y);
                        air = new Vector3(baseEmber0 + new Vector2(cH, sH) * 0.24f, 0.35f + 0.50f * seed);
                    }
                    else
                    {
                        float sway = MathF.Sin(ember1Clock + g.Phase[i].Y) * 0.22f;
                        air = new Vector3(baseEmber1 + new Vector2(sway, 0.5f * sway), -(0.12f + 0.16f * seed));
                    }
                    break;
                }
                case AirLayer.Spores:
                {
                    if (variant == 1)
                    {
                        float homeZ = c >= 0 ? (floor + g.HomeUp[i] + 0.35f * MathF.Sin(sporeClock + g.Phase[i].Z) - p.Z) * 0.65f : 0f;
                        air = new Vector3(baseSpore1, homeZ);
                    }
                    else
                    {
                        float homeZ = c >= 0 ? (floor + g.HomeUp[i] - p.Z) * 0.35f : 0f;
                        air = new Vector3(baseSpore0, homeZ);
                    }
                    break;
                }
                default: // AirLayer.Spray
                {
                    float surge = waveOn ? WaveSurgeAt(waveAmp, waveStep, wavePhase, p.X, p.Y) : 0f;
                    Vector2 xy = waveOn ? baseSpray + waveDir * (surge * 0.9f) : baseSpray;
                    air = new Vector3(xy, -0.18f + surge * 0.10f);
                    break;
                }
            }

            Float(g, i, air, follow, fade, dt);
            p = g.Pos[i];
            float wx = WrapSpan(p.X, minX, Span), wy = WrapSpan(p.Y, minY, Span);
            bool wrapped = MathF.Abs(wx - p.X) > 1f || MathF.Abs(wy - p.Y) > 1f;
            if (wrapped) (p.X, p.Y) = (wx, wy);

            int nc = Column(s, p.X, p.Y);
            if (nc >= 0)
            {
                float nf = s.Floor[nc];
                if (wrapped) p.Z = nf + g.HomeUp[i];
                if (layer == AirLayer.Frost && p.Z < nf + 0.12f)
                {
                    p.Z = nf + 5.5f + 2.0f * seed;
                    g.Born[i] = g.Clock;
                }
                else if (layer == AirLayer.Embers && variant == 0 && p.Z > nf + 6.5f)
                {
                    p.Z = nf + 0.15f + 0.60f * seed;
                    g.Born[i] = g.Clock;
                }
                else if (layer == AirLayer.Embers && variant == 1 && p.Z < nf + 0.12f)
                {
                    p.Z = nf + 5.0f + 1.8f * seed;
                    g.Born[i] = g.Clock;
                }
                else if (layer == AirLayer.Spray && p.Z < nf + 0.15f)
                {
                    p.Z = nf + 3.2f + 1.8f * seed;
                    g.Born[i] = g.Clock;
                }
                else if (p.Z < nf + 0.06f) p.Z = nf + 0.06f;
            }
            g.Pos[i] = p;
            g.Dark[i] = nc < 0 || (s.Indoors && IsDarkTile(s, p.X, p.Y));
        }
    }

    /// <summary>Radial edge fade within <see cref="AmbientHalf"/> of <paramref name="feet"/> so ambient particles
    /// dissolve smoothly without a square boundary seam.</summary>
    internal static float AmbientFade(Vector3 p, Vector2 feet)
    {
        float dx = p.X - feet.X, dy = p.Y - feet.Y;
        return (AmbientHalf - MathF.Sqrt(dx * dx + dy * dy)) / (AmbientEdge * AmbientHalf);
    }
}
