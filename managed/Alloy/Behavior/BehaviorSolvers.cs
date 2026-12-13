using System;
using System.Numerics;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy;

/// <summary>The arithmetic every behaviour solve derives from -- the zoom curve, the shared lag factor, the
/// rig offset, the GUI-scale division, the viewport rounding, the navigate basis -- backed by
/// <c>cx_core::alloy_sims_core</c>.</summary>
internal static unsafe partial class BehaviorSolvers
{
    /// <summary>One solve's exponential zoom: <c>dist * pow(2, -zoomVel * dt * 0.5)</c>.</summary>
    internal static float Zoom(float dist, float zoomVel, float dt)
        => RustHost.P17AsBehZoom(dist, zoomVel, dt);

    /// <summary>The longest step the camera's velocity terms integrate.</summary>
    internal const float MaxStep = 0.1f;

    /// <summary><paramref name="dt"/> capped to <c>[0, MaxStep]</c>, for the yaw, pitch and zoom integrators.</summary>
    internal static float Step(float dt) => RustHost.P17AsBehStep(dt);

    /// <summary>Frame-rate independent lag factor: <c>1 - 0.5^(dt * rate)</c>.</summary>
    internal static float Lag(float rate, float dt) => RustHost.P17AsBehLag(rate, dt);

    /// <summary>One step of the camera focus toward its target plus the behaviour's own offset.</summary>
    internal static Vector3 FocusStep(in Vector3 focus, in Vector3 target, in Vector3 offset, float a)
        => RustHost.P17AsBehFocusStep(focus, target, offset, a);

    /// <summary>Where the camera sits: one <paramref name="dist"/> along <c>q * +Z</c> from the focus.</summary>
    internal static Vector3 Rig(in Vector3 focus, float dist, in Quat q)
        => RustHost.P17AsBehRig(focus, dist, new RustP17QuatWxyz { W = q.W, X = q.X, Y = q.Y, Z = q.Z });

    /// <summary>The GUI-scale attach's whole effect: x and y divided by the live scale, z left alone.</summary>
    internal static Vector3 GuiScaled(in Vector3 p, float scale) => RustHost.P17AsBehGuiScaled(p, scale);

    /// <summary>One side of the subwindow viewport, in pixels: rounded half-up and never allowed to collapse.</summary>
    internal static int ViewportSpan(float lo, float hi) => RustHost.P17AsBehViewportSpan(lo, hi);

    /// <summary>The navigate solver's basis at <paramref name="yawDeg"/>: forward, then right.</summary>
    internal static (Vector3 Forward, Vector3 Right) NavBasis(float yawDeg)
    {
        RustP17NavBasisResult r = RustHost.P17AsBehNavBasis(yawDeg);
        return (r.Forward, r.Right);
    }
}
