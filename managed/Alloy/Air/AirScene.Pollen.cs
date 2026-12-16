using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The pollen a meadow holds about the player by day: each grain wanders a path of its own low over the grass,
/// drifts with the air, and is lit by the sun or the moon.</summary>
internal static partial class AirScene
{
    /// <summary>The grains of pollen about the player, and the records <see cref="PackPollen"/> writes at most: a head and one a grain.</summary>
    internal const int MaxPollen = 2048, PollenPacked = MaxPollen + 1;

    /// <summary>How far either side of the player's feet the pollen floats, metres, and the share of its radius it fades out over at the edge.</summary>
    private const float PollenHalf = 22f, PollenEdge = 0.35f;

    /// <summary>How high over the floor the lowest and the highest grain rests, metres.</summary>
    private const float PollenLow = 0.35f, PollenHigh = 7.0f;

    /// <summary>The share of the air's drift a grain takes, and how fast a grain thrown up or down drifts back to its height, seconds.</summary>
    private const float PollenShare = 1f, PollenSettle = 3f;

    /// <summary>Turns the pollen's draws from the motes', so a grain and a mote of one index take different paths.</summary>
    private const uint PollenSalt = 0x5BD1E995u; // not-an-offset: a hash salt

    /// <summary>Does the area float pollen: was it seeded on entry and is the pollen toggle on?</summary>
    private static bool Glints(AirSceneState s) => Air.Pollen.V && s.Pollen.Seeded;

    /// <summary>Set every grain afloat about <paramref name="feet"/>, each at its own height over the floor under it; a place
    /// with no pollen seeds none.</summary>
    private static void SeedPollen(AirSceneState s, Vector2 feet)
    {
        if ((s.Look.Layers(s.Night) & AirLayer.Pollen) == 0) return;
        AirPollen g = s.Pollen;
        g.Seeded = true;
        RustHost.P19TailsAirSeedPollen(
            feet, g.Clock, s.Laid, s.Ox, s.Oy, s.Floor,
            g.Pos, g.Vel, g.Kick, g.Spin, g.Phase, g.Rate, g.Dark, g.Births, g.Born, g.HomeUp);
    }

    /// <summary>Move every grain on by <paramref name="dt"/>: its own wander, the air's drift and a live front's rush, back
    /// toward its height over the floor; a grain that leaves the square about the player comes in at its far side. Hot:
    /// allocates nothing.</summary>
    private static void StepPollen(AirSceneState s, float dt)
    {
        if (!Glints(s) || !float.IsFinite(dt) || dt <= 0f) return;
        AirPollen g = s.Pollen;
        g.Clock += dt;
        AirFront f = s.Front;
        AirWindWave ww = s.Wave;
        GroundMist.Corner(out _, out _, out Vector2 feet);
        var p = new RustTailsAirGrainStepParams
        {
            Dt = dt,
            Clock = g.Clock,
            DriftX = s.Drift.X * PollenShare,
            DriftY = s.Drift.Y * PollenShare,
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
            FrontLive = f.Live ? (byte)1 : (byte)0,
            Laid = s.Laid ? (byte)1 : (byte)0,
        };
        if (ww.Amp > 0f && WorldImpulses.HasActive)
        {
            Span<float> gm = stackalloc float[MaxPollen];
            for (int i = 0; i < MaxPollen; i++)
                gm[i] = WorldImpulses.GustMaskAt(new Vector2(g.Pos[i].X, g.Pos[i].Y));
            RustHost.P19TailsAirStepPollen(
                in p, s.Floor, gm, g.Pos, g.Vel, g.Kick, g.Spin, g.Phase, g.Rate, g.Dark, g.HomeUp);
        }
        else
        {
            RustHost.P19TailsAirStepPollen(
                in p, s.Floor, ReadOnlySpan<float>.Empty, g.Pos, g.Vel, g.Kick, g.Spin, g.Phase, g.Rate, g.Dark, g.HomeUp);
        }
    }

    /// <summary><paramref name="v"/> wrapped into the half-open interval [<paramref name="min"/>, <paramref name="min"/> + <paramref name="span"/>).</summary>
    private static float WrapSpan(float v, float min, float span)
        => RustHost.P19TailsAirWrapSpan(v, min, span);

    /// <summary>Radial edge fade within <see cref="PollenHalf"/> of <paramref name="feet"/> so pollen dissolves smoothly with no square seam.</summary>
    private static float PollenFade(Vector3 p, Vector2 feet)
        => RustHost.P19TailsAirEdgeFade(p, feet, PollenHalf, PollenEdge);

    /// <summary>Does pollen glint this frame: the air on, in a place that floats it?</summary>
    internal static bool Glinting => _s.Laid && On(_s) && Glints(_s);

    /// <summary>Write the lit pollen into <paramref name="into"/> as the mote stage's sky-lit build reads it: a head holding
    /// their count, then each grain's place and how brightly it
    /// shows, fading in once set afloat and out toward the disc's edge. Returns the records written, 0 when none
    /// glints. Hot: allocates nothing.</summary>
    internal static int PackPollen(Span<Vector4> into)
    {
        if (!Glinting || into.Length < 1) return 0;
        AirPollen g = _s.Pollen;
        GroundMist.Corner(out _, out _, out Vector2 feet);
        return RustHost.P19TailsAirPackPollen(g.Clock, feet, g.Pos, g.Dark, g.Born, into);
    }
}

/// <summary>One area's pollen about the player, and each grain's height over the floor it rests at.</summary>
internal sealed class AirPollen() : AirGrains(AirScene.MaxPollen)
{
    /// <summary>Per grain, metres over the floor it drifts back to.</summary>
    public readonly float[] HomeUp = new float[AirScene.MaxPollen];

    /// <summary>Whether the area's pollen was set afloat.</summary>
    public bool Seeded;
}
