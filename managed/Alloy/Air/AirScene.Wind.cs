using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Framework;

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
        var pod = new RustTailsAirWindWavePod
        {
            DirX = w.Dir.X, DirY = w.Dir.Y,
            PrevDirX = w.PrevDir.X, PrevDirY = w.PrevDir.Y,
            Phase = w.Phase, PrevPhase = w.PrevPhase,
            Amp = w.Amp, PrevAmp = w.PrevAmp,
            Clock = w.Clock,
        };
        bool active = On(s) && !Air.Still && Air.WindWaves.V && !s.Indoors;
        RustHost.P19TailsAirStepWindWave(ref pod, dt, wind, active, s.Front.Live, s.Front.Strength);
        w.Dir = new Vector2(pod.DirX, pod.DirY);
        w.PrevDir = new Vector2(pod.PrevDirX, pod.PrevDirY);
        w.Phase = pod.Phase; w.PrevPhase = pod.PrevPhase;
        w.Amp = pod.Amp; w.PrevAmp = pod.PrevAmp;
        w.Clock = pod.Clock;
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
        return RustHost.P19TailsAirWaveSurgeRaw(w.Amp, w.Dir, w.Phase, xy.X, xy.Y, mask);
    }

    /// <summary>Hot-loop crest surge using pre-hoisted <see cref="AirWindWave"/> terms (<paramref name="step"/> = <c>Dir * WaveFreq</c>).</summary>
    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    private static float WaveSurgeAt(float amp, Vector2 step, float phase, float x, float y)
    {
        float mask = WorldImpulses.GustMaskAt(new Vector2(x, y));
        if (mask <= 0f) return 0f;
        return RustHost.P19TailsAirWaveSurgeRaw(amp, step * (1f / WaveFreq), phase, x, y, mask);
    }
}
