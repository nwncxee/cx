using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Alloy;

/// <summary>Hardware-rasterized air particle record uploaded directly to <c>cx_airpart_v</c> (64 bytes, std430).</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct AirPartRec
{
    public Vector4 PosSize;   // xyz = world position, w = radius in metres
    public Vector4 VelKind;   // xyz = velocity or forward direction, w = kind (0 mote, 1 pollen, 2 fluff, 3 leaf, 4 spindrift)
    public Vector4 TintAlpha; // rgb = linear base tint, a = base opacity (0..1)
    public Vector4 RotPhase;  // x = yaw/roll, y = pitch/tumble, z = seed/phase, w = extra (streak half-len or roll)
}

internal static partial class AirScene
{
    /// <summary>Hardware-rasterized air particle shaders and SSBO record capacity.</summary>
    internal const string PartVs = "cx_airpart_v", PartFs = "cx_airpart_f";
    internal const int MaxPackedParts = 2048;

    private const float QualityLowScale = 0.35f, QualityMedScale = 0.75f, QualityHighScale = 1.0f;

    /// <summary>True when any visual particle class (motes, pollen/fluff, canopy/skitter leaves or spindrift) will draw.</summary>
    internal static bool HasParticles => _s.Laid && On(_s) && (Floats || Glinting || Falling || HasSkitter || HasDrift);

    private static float QualityScale
        => Air.Quality.V == Air.Levels[0] ? QualityLowScale
         : Air.Quality.V == Air.Levels[2] ? QualityHighScale : QualityMedScale;

    /// <summary>Pack all active air particle classes into <paramref name="into"/>. Hot: allocates nothing.</summary>
    internal static int PackAllParticles(Span<AirPartRec> into)
    {
        AirSceneState s = _s;
        if (!s.Laid || !On(s) || into.Length == 0) return 0;
        int cap = Math.Min(into.Length, MaxPackedParts);
        float q = QualityScale;
        Vector2 feet = GroundMist.Corner(out _, out _, out Vector2 liveFeet) ? liveFeet : s.Feet;
        int n = 0;

        // 0: Fine matte lamp dust specks
        if (Floats)
        {
            AirMotes m = s.Motes;
            int keepPerLamp = Math.Max(1, (int)MathF.Round(PerLamp * q));
            for (int i = 0; i < m.Lamps * PerLamp && n < cap; i++)
            {
                if (m.Dark[i] || (i % PerLamp) >= keepPerLamp) continue;
                if (s.Indoors && IsDarkTile(s, m.Pos[i].X, m.Pos[i].Y)) continue;
                int l = i / PerLamp;
                float edge = (m.LampReach[l] - Vector3.Distance(m.Pos[i], m.LampAt[l])) / (MoteEdge * m.LampReach[l]);
                float glow = Math.Clamp(MathF.Min((m.Clock - m.Born[i]) / MoteFadeIn, edge), 0f, 1f);
                if (glow <= 0.005f) continue;
                float seed = Hash((uint)i * 0x9E3779B1u ^ 0x4B1C3u, 0);
                float tone = Hash((uint)i * 0x9E3779B1u ^ 0x4B1C3u, 1);
                Vector3 tint = Vector3.Lerp(new Vector3(0.68f, 0.68f, 0.66f), new Vector3(0.78f, 0.74f, 0.68f), tone);
                into[n++] = new AirPartRec
                {
                    PosSize = new Vector4(m.Pos[i], 0.008f + 0.015f * seed * seed),
                    VelKind = new Vector4(m.Vel[i] + m.Kick[i], 0f),
                    TintAlpha = new Vector4(tint, (0.24f + 0.22f * seed) * glow),
                    RotPhase = new Vector4(0f, 0f, seed, m.LampReach[l]),
                };
            }
        }

        // 1 & 2: Golden pollen specks and downy floating seed fluff
        if (Glinting)
        {
            AirPollen g = s.Pollen;
            int bucket = Math.Max(1, (int)MathF.Round(6f * q));
            for (int i = 0; i < MaxPollen && n < cap; i++)
            {
                if (g.Dark[i] || (i % 20) >= bucket) continue;
                Vector3 p = g.Pos[i];
                float edge = PollenFade(p, feet);
                float glow = Math.Clamp(MathF.Min((g.Clock - g.Born[i]) / MoteFadeIn, edge), 0f, 1f);
                if (glow <= 0.005f) continue;
                uint key = (uint)i * 0x9E3779B1u ^ g.Births[i] * 0x85EBCA77u;
                float seed = Hash(key, 6);
                bool fluff = seed < 0.28f;
                Vector3 tint = fluff
                    ? new Vector3(0.95f, 0.93f, 0.87f)
                    : Vector3.Lerp(new Vector3(0.98f, 0.84f, 0.36f), new Vector3(0.96f, 0.93f, 0.70f), seed);
                into[n++] = new AirPartRec
                {
                    PosSize = new Vector4(p, fluff ? 0.048f + 0.026f * Hash(key, 7) : 0.018f + 0.015f * Hash(key, 7)),
                    VelKind = new Vector4(g.Vel[i] + g.Kick[i], fluff ? 2f : 1f),
                    TintAlpha = new Vector4(tint, (fluff ? 0.46f : 0.48f) * glow),
                    RotPhase = new Vector4(seed * MathF.Tau, 0f, seed, 0f),
                };
            }
        }

        // 3: 3D tumbling forest leaves + visual ground skitter leaves
        if (Falling)
        {
            AirLeaves l = s.Leaves;
            for (int i = 0; i < MaxLeaves && n < cap; i++)
            {
                if (l.Dark[i]) continue;
                float fade = Math.Clamp((l.Clock - l.Born[i]) / MoteFadeIn, 0f, 1f);
                if (fade <= 0.005f) continue;
                float seed = l.ColorSeed[i];
                into[n++] = new AirPartRec
                {
                    PosSize = new Vector4(l.Pos[i], 0.075f + 0.042f * seed),
                    VelKind = new Vector4(l.Vel[i] + l.Kick[i], 3f),
                    TintAlpha = new Vector4(LeafTint(seed), 0.84f * fade),
                    RotPhase = new Vector4(l.Yaw[i], l.Pitch[i], seed, l.Roll[i]),
                };
            }
            if (l.SkitterAny)
            {
                for (int i = 0; i < MaxSkitter && n < cap; i++)
                {
                    if (!l.SkitterLive[i]) continue;
                    float u = l.SkitterAge[i] / Math.Max(l.SkitterLife[i], 0.01f);
                    float fade = Math.Clamp(u / 0.15f, 0f, 1f) * Math.Clamp((1f - u) / 0.25f, 0f, 1f)
                               * Math.Clamp((28f - Vector2.Distance(new Vector2(l.SkitterPos[i].X, l.SkitterPos[i].Y), feet)) / 8f, 0f, 1f);
                    if (fade <= 0.005f) continue;
                    float seed = l.SkitterSeed[i];
                    into[n++] = new AirPartRec
                    {
                        PosSize = new Vector4(l.SkitterPos[i], 0.068f + 0.036f * seed),
                        VelKind = new Vector4(l.SkitterVel[i], 3f),
                        TintAlpha = new Vector4(LeafTint(seed), 0.80f * fade),
                        RotPhase = new Vector4(l.SkitterYaw[i], l.SkitterPitch[i], seed, seed * 3.1f),
                    };
                }
            }
        }

        // 4: Subtle breezy spindrift streaks
        if (HasDrift)
        {
            AirSpindrift d = s.Spindrift;
            int stride = q < 0.5f ? 3 : q < 0.9f ? 4 : 1;
            int keepMod = q < 0.5f ? 1 : 3;
            for (int i = 0; i < MaxDrift && n < cap; i++)
            {
                if (!d.Live[i]) continue;
                if (stride > 1 && (i % stride) >= keepMod) continue;
                float u = d.Age[i] / Math.Max(d.Life[i], 0.01f);
                float fade = Math.Clamp(u / 0.18f, 0f, 1f) * Math.Clamp((1f - u) / 0.28f, 0f, 1f)
                           * Math.Clamp((36f - Vector2.Distance(new Vector2(d.Pos[i].X, d.Pos[i].Y), feet)) / 10f, 0f, 1f);
                if (fade <= 0.005f) continue;
                float seed = d.Seed[i];
                float halfLen = 0.42f + 0.55f * seed;
                into[n++] = new AirPartRec
                {
                    PosSize = new Vector4(d.Pos[i], 0.013f + 0.009f * seed),
                    VelKind = new Vector4(d.Vel[i], 4f),
                    TintAlpha = new Vector4(0.86f, 0.91f, 0.97f, (0.09f + 0.06f * seed) * fade),
                    RotPhase = new Vector4(0f, 0f, seed, halfLen),
                };
            }
        }

        return n;
    }

    private static Vector3 LeafTint(float seed) => seed switch
    {
        < 0.42f => Vector3.Lerp(new Vector3(0.09f, 0.16f, 0.05f), new Vector3(0.15f, 0.21f, 0.06f), seed / 0.42f),
        < 0.72f => Vector3.Lerp(new Vector3(0.24f, 0.18f, 0.06f), new Vector3(0.18f, 0.13f, 0.05f), (seed - 0.42f) / 0.30f),
        < 0.90f => Vector3.Lerp(new Vector3(0.26f, 0.11f, 0.04f), new Vector3(0.20f, 0.09f, 0.04f), (seed - 0.72f) / 0.18f),
        _ => new Vector3(0.14f, 0.09f, 0.04f),
    };
}
