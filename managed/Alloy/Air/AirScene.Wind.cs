using System;
using System.Numerics;
using System.Runtime.CompilerServices;

namespace CX.Alloy;

/// <summary>A coherent, breathing wave field sweeping downwind across the area and feeding grass gusts, particle
/// surges and hero wind ribbons together. Held on <see cref="AirSceneState"/>.</summary>
internal sealed class AirWindWave
{
    public Vector2 Dir, PrevDir;
    public float Phase, PrevPhase;
    public float Amp, PrevAmp;
    public float Clock;

    public void Reset()
    {
        Dir = PrevDir = default;
        Phase = PrevPhase = 0f;
        Amp = PrevAmp = 0f;
        Clock = 0f;
    }
}

internal static partial class AirScene
{

    /// <summary>Spatial frequency (rad/m) of the coherent wave crest across the ground, matched in <c>cx_gsway.glsl</c>.</summary>
    private const float WaveFreq = 0.32f;

    /// <summary>Advance the travelling ambient wind wave without altering gusts or dust scour.</summary>
    private static void StepWindWave(AirSceneState s, float dt, Vector2 wind)
    {
        AirWindWave w = s.Wave;
        w.PrevDir = w.Dir;
        w.PrevPhase = w.Phase;
        w.PrevAmp = w.Amp;
        if (dt <= 0f) return;

        float speed = wind.Length();
        if (!On(s) || Air.Still || !Air.WindWaves.V || s.Indoors || speed <= Calm)
        {
            float decay = MathF.Exp(-dt * 2.5f);
            w.Amp *= decay;
            if (w.Amp < 1e-4f)
            {
                w.Amp = 0f;
                w.Dir = default;
            }
            return;
        }

        Vector2 dir = wind / speed;
        if (w.Dir.LengthSquared() < 1e-4f) w.Dir = dir;
        else
        {
            float curAng = MathF.Atan2(w.Dir.Y, w.Dir.X);
            float dstAng = MathF.Atan2(dir.Y, dir.X);
            float diff = dstAng - curAng;
            if (diff > MathF.PI) diff -= MathF.Tau;
            else if (diff < -MathF.PI) diff += MathF.Tau;
            float turn = 1f - MathF.Exp(-dt * 2.5f);
            (float sin, float cos) = MathF.SinCos(curAng + diff * turn);
            w.Dir = new Vector2(cos, sin);
        }

        w.Clock = (w.Clock + dt) % (MathF.Tau * 256f);
        w.Phase = (w.Phase + dt * (1.2f + speed * 0.55f)) % (MathF.Tau * 64f);

        // Multi-frequency slow breathing envelope so wind comes in organic swells rather than metronomic sine waves.
        float breath = 0.55f + 0.30f * MathF.Sin(w.Clock * 0.85f) + 0.15f * MathF.Sin(w.Clock * 0.37f + 1.3f);
        float frontBoost = s.Front.Live ? 0.35f * Math.Clamp(s.Front.Strength, 0f, 1.5f) : 0f;
        float targetAmp = Math.Clamp(Math.Clamp(speed / 2.2f, 0.12f, 1.0f) * breath + frontBoost, 0f, 1.25f);
        float ramp = 1f - MathF.Exp(-dt * 2.2f);
        w.Amp += (targetAmp - w.Amp) * ramp;
    }

    /// <summary>This frame's coherent wind-wave uniform: (dir.x, dir.y, phase, strength).</summary>
    internal static Vector4 GustUniform => new(_s.Wave.Dir.X, _s.Wave.Dir.Y, _s.Wave.Phase, _s.Wave.Amp);

    /// <summary>Previous frame's coherent wind-wave uniform for grass motion vectors.</summary>
    internal static Vector4 GustPrevUniform => new(_s.Wave.PrevDir.X, _s.Wave.PrevDir.Y, _s.Wave.PrevPhase, _s.Wave.PrevAmp);

    /// <summary>Current normalized wave direction, falling back to outdoor wind heading when wind waves are off (zero when calm).</summary>
    internal static Vector2 WindDir => _s.Wave.Dir.LengthSquared() > 1e-4f ? _s.Wave.Dir : (_s.Speed > Calm && !_s.Indoors ? _s.Dir : default);

    /// <summary>Last stepped wind speed in metres a second.</summary>
    internal static float WindSpeed => _s.Speed;

    /// <summary>Coherent wave crest surge (0..~1.25) at world (<paramref name="xy"/>), in phase with grass bend,
    /// suppressed inside active <see cref="WorldImpulses"/> zones.</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static float WaveSurgeAt(Vector2 xy)
    {
        AirWindWave w = _s.Wave;
        if (w.Amp <= 0f) return 0f;
        float mask = WorldImpulses.GustMaskAt(xy);
        if (mask <= 0f) return 0f;
        float u = 0.5f + 0.5f * MathF.Sin(Vector2.Dot(xy, w.Dir) * WaveFreq - w.Phase);
        return w.Amp * (u * u) * mask;
    }

    /// <summary>Hot-loop crest surge using pre-hoisted <see cref="AirWindWave"/> terms (<paramref name="step"/> = <c>Dir * WaveFreq</c>).</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static float WaveSurgeAt(float amp, Vector2 step, float phase, float x, float y)
    {
        float mask = WorldImpulses.GustMaskAt(new Vector2(x, y));
        if (mask <= 0f) return 0f;
        float u = 0.5f + 0.5f * MathF.Sin(x * step.X + y * step.Y - phase);
        return amp * (u * u) * mask;
    }
}
