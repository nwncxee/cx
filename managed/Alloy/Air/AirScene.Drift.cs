using System;
using System.Numerics;
using CX.Framework;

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
        AirFront f = s.Front;
        AirWindWave ww = s.Wave;
        var dp = new RustTailsAirDriftStepParams
        {
            Dt = dt,
            WindX = wind.X,
            WindY = wind.Y,
            Speed = s.Speed,
            DirX = s.Dir.X,
            DirY = s.Dir.Y,
            FrontDirX = f.Dir.X,
            FrontDirY = f.Dir.Y,
            FrontStrength = f.Strength,
            WaveAmp = ww.Amp,
            WaveDirX = ww.Dir.X,
            WaveDirY = ww.Dir.Y,
            WavePhase = ww.Phase,
            FeetX = s.Feet.X,
            FeetY = s.Feet.Y,
            Due = d.Due,
            Ox = s.Ox,
            Oy = s.Oy,
            NextSlot = d.Next,
            Births = d.Births,
            Place = (byte)place,
            FrontLive = f.Live ? (byte)1 : (byte)0,
            Laid = s.Laid ? (byte)1 : (byte)0,
        };
        RustTailsAirDriftStepOut res;
        if (WorldImpulses.HasActive)
        {
            Span<float> gm = stackalloc float[MaxDrift];
            for (int i = 0; i < MaxDrift; i++)
                gm[i] = d.Live[i] ? WorldImpulses.GustMaskAt(new Vector2(d.Pos[i].X, d.Pos[i].Y)) : 1f;
            res = RustHost.P19TailsAirStepDrift(in dp, s.Floor, gm, d.Pos, d.Vel, d.Age, d.Life, d.Seed, d.Live);
        }
        else
        {
            res = RustHost.P19TailsAirStepDrift(
                in dp, s.Floor, ReadOnlySpan<float>.Empty, d.Pos, d.Vel, d.Age, d.Life, d.Seed, d.Live);
        }
        d.Due = res.Due;
        d.Next = res.NextSlot;
        d.Births = res.Births;
        d.Any = res.Any != 0;
    }

    /// <summary>Throw nearby outdoor spindrift streaks radially outward from a spell blast at <paramref name="at"/>.</summary>
    private static void DeflectDriftBlast(AirSceneState s, Vector3 at, float radius)
    {
        AirSpindrift d = s.Spindrift;
        if (!d.Any || Air.Still || !Air.Streaks.V || !(radius > 0f)) return;
        RustHost.P19TailsAirDeflectDrift(at, radius, d.Pos, d.Vel, d.Live);
    }
}
