using System;
using System.Numerics;

namespace CX.Alloy;

/// <summary>Spindrift wind streaks carried swiftly across outdoor terrain at wind >= 0.40 m/s or during gust fronts.
/// Visual-only atmosphere layer held on <see cref="AirSceneState"/>.</summary>
internal sealed class AirSpindrift
{
    public readonly Vector3[] Pos = new Vector3[AirScene.MaxDrift];
    public readonly Vector3[] Vel = new Vector3[AirScene.MaxDrift];
    public readonly float[] Age = new float[AirScene.MaxDrift];
    public readonly float[] Life = new float[AirScene.MaxDrift];
    public readonly float[] Seed = new float[AirScene.MaxDrift];
    public readonly bool[] Live = new bool[AirScene.MaxDrift];
    public float Due;
    public int Next;
    public uint Births;
    public bool Any;

    public void Reset()
    {
        Array.Clear(Live);
        Due = 0f;
        Any = false;
    }
}

internal static partial class AirScene
{
    /// <summary>Maximum concurrent outdoor spindrift wind streaks.</summary>
    internal const int MaxDrift = 192;

    private const uint DriftSalt = 0x94D049BBu; // not-an-offset: a hash salt

    /// <summary>Whether outdoor spindrift streaks are active this frame.</summary>
    internal static bool HasDrift => _s.Laid && On(_s) && !_s.Indoors && !Air.Still && Air.Streaks.V && _s.Spindrift.Any;

    /// <summary>Advance outdoor spindrift streaks along the live wind and coherent gust wave. Hot: allocates nothing.</summary>
    private static void StepDrift(AirSceneState s, float dt, Vector2 wind)
    {
        AirSpindrift d = s.Spindrift;
        AirPlace place = s.Look.Place;
        float minWind = place is AirPlace.Desert or AirPlace.Frost or AirPlace.Coastal ? 0.20f : 0.40f;
        bool active = !s.Indoors && !Air.Still && Air.Streaks.V && (s.Speed >= minWind || s.Front.Live);
        if (!active)
        {
            if (!Air.Streaks.V) d.Reset();
            else d.Any = false;
            return;
        }
        Vector2 feet = s.Feet;
        Vector2 dir = s.Wave.Dir.LengthSquared() > 1e-4f ? s.Wave.Dir : (s.Speed > 1e-4f ? wind / s.Speed : s.Dir);
        Vector2 lat = new(-dir.Y, dir.X);
        float intensity = Math.Clamp((s.Speed - minWind + 0.05f) / 1.8f, 0.20f, 1.0f);
        if (s.Front.Live) intensity = Math.Max(intensity, 0.90f);

        float spawnRate = 85f * intensity;
        for (d.Due = MathF.Min(d.Due + dt * spawnRate, 16f); d.Due >= 1f; d.Due -= 1f)
        {
            for (int tries = 0; tries < 8; tries++)
            {
                int slot = d.Next;
                d.Next = (d.Next + 1) % MaxDrift;
                if (d.Live[slot]) continue;
                uint key = ((uint)slot * 0x9E3779B1u ^ ++d.Births * 0x85EBCA77u) ^ DriftSalt;
                // Bias spawn upwind so streaks fly cleanly across the view.
                float along = -24f + 46f * Hash(key, 0);
                float side = (Hash(key, 1) - 0.5f) * 48f;
                float wx = feet.X + dir.X * along + lat.X * side;
                float wy = feet.Y + dir.Y * along + lat.Y * side;
                int c = Column(s, wx, wy);
                if (c < 0) break;
                if (WorldImpulses.GustMaskAt(new Vector2(wx, wy)) < 0.5f) continue;
                bool lowSkim = place is AirPlace.Desert or AirPlace.Frost;
                float zOff = lowSkim
                    ? 0.15f + 3.2f * MathF.Pow(Hash(key, 2), 1.6f)
                    : 0.35f + 6.5f * MathF.Pow(Hash(key, 2), 1.35f);
                d.Live[slot] = true;
                d.Pos[slot] = new Vector3(wx, wy, s.Floor[c] + zOff);
                d.Vel[slot] = new Vector3(wind * 1.4f, 0f);
                d.Age[slot] = 0f;
                d.Life[slot] = 0.55f + 0.65f * Hash(key, 3);
                d.Seed[slot] = Hash(key, 4);
                break;
            }
        }

        AirFront f = s.Front;
        bool any = false;
        for (int i = 0; i < MaxDrift; i++)
        {
            if (!d.Live[i]) continue;
            Vector3 p = d.Pos[i];
            float gustMask = WorldImpulses.GustMaskAt(new Vector2(p.X, p.Y));
            float age = d.Age[i] + dt * (gustMask < 0.35f ? 1f + 4f * (1f - gustMask) : 1f);
            if (age >= d.Life[i]) { d.Live[i] = false; continue; }
            d.Age[i] = age;
            float surge = WaveSurgeAt(new Vector2(p.X, p.Y));
            Vector2 flow = wind * 1.55f + dir * (surge * 2.2f) + (f.Live ? f.Dir * (f.Strength * 2.6f * gustMask) : Vector2.Zero);
            float swirl = MathF.Sin(age * 4.2f + d.Seed[i] * MathF.Tau);
            Vector3 targetVel = new(flow + lat * (swirl * 0.45f), 0.25f * MathF.Cos(age * 3.3f + d.Seed[i] * 11f));
            d.Vel[i] += (targetVel - d.Vel[i]) * Math.Min(1f, dt * 6f);
            p += d.Vel[i] * dt;
            int c = Column(s, p.X, p.Y);
            if (c < 0 || Vector2.DistanceSquared(new Vector2(p.X, p.Y), feet) > 36f * 36f)
            {
                d.Live[i] = false;
                continue;
            }
            if (p.Z < s.Floor[c] + 0.15f) p.Z = s.Floor[c] + 0.15f;
            d.Pos[i] = p;
            any = true;
        }
        d.Any = any;
    }

    /// <summary>Throw nearby outdoor spindrift streaks radially outward from a spell blast at <paramref name="at"/>.</summary>
    private static void DeflectDriftBlast(AirSceneState s, Vector3 at, float radius)
    {
        AirSpindrift d = s.Spindrift;
        if (!d.Any || Air.Still || !Air.Streaks.V || !(radius > 0f)) return;
        for (int i = 0; i < MaxDrift; i++)
        {
            if (!d.Live[i]) continue;
            Vector3 off = d.Pos[i] - at;
            float dist = off.Length();
            if (dist >= radius || dist < 1e-4f) continue;
            d.Vel[i] += Vector3.Normalize(off + new Vector3(0f, 0f, 0.25f * radius)) * (7.5f * (1f - dist / radius));
        }
    }
}
