using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Services.DayNight;

/// <summary>One of an area's two light palettes -- the four terms a dawn or dusk crossfades.</summary>
internal struct LightSet
{
    public Vector3 Ambient, Diffuse, Fog;
    /// <summary>The fog amount, a byte per palette in the area, an int at the engine's fog setter.</summary>
    public float FogAmount;
}

/// <summary>A palette plus the two render globals a transition drives: the shadow and beam-tint alphas.</summary>
internal struct LightFrame
{
    public LightSet Light;
    public float ShadowAlpha, ProjectionAlpha;
}

/// <summary>
/// Thin bridge to Rust <c>cx_core::day_night</c> light blending and turn arithmetic.
/// </summary>
internal static unsafe class DayNightBlend
{
    /// <summary>The beam-tint alpha by day. Night is 0, and a transition runs between the two.</summary>
    internal const float DayProjectionAlpha = 0.05f;
    /// <summary>A palette change that arrives as a cut carries no fade of its own, so owned mode glides it
    /// over this many seconds: long enough to read as a fade, short enough not to lag a correction.</summary>
    internal const float CutFade = 0.5f;

    internal static RustHost.RustVec3 ToRust(Vector3 v) => new() { X = v.X, Y = v.Y, Z = v.Z };
    internal static Vector3 FromRust(RustHost.RustVec3 v) => new(v.X, v.Y, v.Z);

    internal static RustHost.RustLightSet ToRust(in LightSet s) => new()
    {
        Ambient = ToRust(s.Ambient),
        Diffuse = ToRust(s.Diffuse),
        Fog = ToRust(s.Fog),
        FogAmount = s.FogAmount,
    };

    internal static LightSet FromRust(in RustHost.RustLightSet s) => new()
    {
        Ambient = FromRust(s.Ambient),
        Diffuse = FromRust(s.Diffuse),
        Fog = FromRust(s.Fog),
        FogAmount = s.FogAmount,
    };

    internal static RustHost.RustLightFrame ToRust(in LightFrame f) => new()
    {
        Light = ToRust(in f.Light),
        ShadowAlpha = f.ShadowAlpha,
        ProjectionAlpha = f.ProjectionAlpha,
    };

    internal static LightFrame FromRust(in RustHost.RustLightFrame f) => new()
    {
        Light = FromRust(in f.Light),
        ShadowAlpha = f.ShadowAlpha,
        ProjectionAlpha = f.ProjectionAlpha,
    };

    /// <summary>What the engine shows with no transition running: the live palette at full shadows.</summary>
    internal static LightFrame Steady(in LightSet live, bool isNight, byte opacity)
    {
        var r = ToRust(in live);
        RustHost.RustLightFrame outF = default;
        RustHost.DayNightSteady(&r, isNight, opacity, &outF);
        return FromRust(in outF);
    }

    /// <summary>The crossfade owned mode runs: every term of two frames mixed, the alphas with them.</summary>
    internal static LightFrame Mix(in LightFrame from, in LightFrame to, float t)
    {
        var rf = ToRust(in from);
        var rt = ToRust(in to);
        RustHost.RustLightFrame outF = default;
        RustHost.DayNightMix(&rf, &rt, t, &outF);
        return FromRust(in outF);
    }

    /// <summary>Vanilla's own shaping: reference for SelfCheck parity and mid-transition seeding.</summary>
    internal static LightFrame Vanilla(in LightSet from, in LightSet to, float t, DayNightPhase phase, byte opacity)
    {
        var rf = ToRust(in from);
        var rt = ToRust(in to);
        RustHost.RustLightFrame outF = default;
        RustHost.DayNightVanilla(&rf, &rt, t, (byte)phase, opacity, &outF);
        return FromRust(in outF);
    }

    /// <summary>The shortest-arc turn between two light directions.</summary>
    internal static Vector3 Turn(Vector3 from, Vector3 to, float t)
    {
        var rf = ToRust(from);
        var rt = ToRust(to);
        RustHost.RustVec3 outV = default;
        RustHost.DayNightTurn(&rf, &rt, t, &outV);
        return FromRust(outV);
    }
}
