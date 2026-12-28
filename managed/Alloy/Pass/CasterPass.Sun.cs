using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;
using CX.Alloy.Db;
using CX.Graphics;

namespace CX.Alloy;

/// <summary>The sun cascades: the cascade array the receiver samples, the fit the player drags behind it, the
/// static/dynamic split that lets a texel-snapped layer stand, and the readouts that say which half went
/// stale.</summary>
public sealed unsafe partial class CasterPass
{
    /// <summary>Cascade ceiling. The receiver's <c>uSunVp</c> array is sized from this, so raising it means
    /// raising both -- <see cref="SelfCheck"/> pins them together.</summary>
    internal const int MaxCascades = CasterBakes.Cascades;
    /// <summary>Cascades rendered per frame (<c>shadow.cascades</c>, Boot).</summary>
    private static int _cascades = 4;
    /// <summary>Per-cascade face size in texels (<c>shadow.size</c>, Boot).</summary>
    private static int _mapSize = 2048;
    /// <summary>World units the outermost cascade reaches (<c>/shadow dist</c>). Sun shadow cost is bound by
    /// this and nothing else: the fit follows the player, so an area ten times the size costs the same.</summary>
    private static float _maxDist => Shadows.Dist.V;

    /// <summary>Cascades successfully rendered on the last pass, innermost first.</summary>
    internal static ref int CascadeCount => ref CasterBakes.Maps.Cascades;
    /// <summary>Row-major light view-projection per cascade -- the matrix each layer was
    /// actually RENDERED with, snapshotted at submit. Map contents are world-space, so a frame of lag is
    /// invisible; a recomputed matrix that disagreed with the render would not be.</summary>
    internal static Col<Matrix4x4> CascadeVp => CasterBakes.CascadeVp;
    /// <summary>World units per shadow texel per cascade -- the receiver's normal-offset scale.</summary>
    internal static Col<float> CascadeTexel => CasterBakes.CascadeTexel;
    /// <summary>Depth range per cascade in world units (<c>2 * radius</c>: the upstream margin is depth-clamped,
    /// not ranged, see <see cref="ShadowMath.DirectionalLightViewProj"/>) -- what turns the receiver's world-unit depth bias
    /// into the device units its comparison runs in.</summary>
    internal static Col<float> CascadeRange => CasterBakes.CascadeRange;

    /// <summary>The LIVE fit focus of the current sun pass -- what the receiver's cascade cross-fade keys
    /// on, precisely because it moves smoothly where the latched centres step.</summary>
    internal static ref Vector3 SunFocusLive => ref CasterBakes.Maps.Focus;
    /// <summary>Per-cascade fit radius, published for the receiver's cross-fade band.</summary>
    internal static Col<float> CascadeFitRadius => CasterBakes.CascadeFit;
    /// <summary>Per cascade layer: 1 = the dynamic half holds a fresh mover bake this frame, 0 = sample the
    /// static half alone. The receiver's <c>uSunDyn</c>; zero is what a program that never sets it reads.</summary>
    internal static Col<float> SunDynMask => CasterBakes.CascadeMoving;
    /// <summary><c>shadow.sundyn</c>: 0 = no sun dynamic array, the cascades keep the combined bake.</summary>
    private static bool _sunSplitCfg = true;

    /// <summary>The receiver epoch. The frustum a per-frame view was culled against goes stale as the camera
    /// moves, and a dyn face with no event in it HOLDS -- so the planes are built from the EPOCH's camera
    /// pose, pushed out by its worst-case drift, and the frame the live camera moves past that step or turns
    /// past that angle opens a new epoch and forces every dyn view until a frame's scans reach them all.</summary>
    private const float RxPosStep = 4f, RxAngle = 5f * MathF.PI / 180f, RxFarStep = 8f;
    private static Vector3 _rxPos, _rxFwd;
    private static float _rxFar, _rxFov, _rxAspect;
    private static bool _rxValid, _rxForce, _rxPending;
    /// <summary>Receiver epochs this period -- forced dyn re-bakes charged to the camera.</summary>
    private static long _rxEpochs;

    /// <summary>Once per frame, ahead of the passes -- publish this frame's receiver planes and decide
    /// whether the epoch moved.</summary>
    private static void ReceiverFrame()
    {
        Vector3 pos = FrameInputs.SceneCamPos, fwd = FrameInputs.SceneCamFwd;
        float far = FrameInputs.CamFar, fov = FrameInputs.CamFovy, aspect = FrameInputs.CamAspect;
        if (!FrameInputs.HasSceneCam || !FrameInputs.HasPerspective || fwd.LengthSquared() < 1e-8f) fwd = Vector3.Zero;
        else fwd = Vector3.Normalize(fwd);
        bool moved = !_rxValid || (pos - _rxPos).LengthSquared() > RxPosStep * RxPosStep
                     || Vector3.Dot(fwd, _rxFwd) < MathF.Cos(RxAngle) || RxFarLeft(far, _rxFar) || fov != _rxFov || aspect != _rxAspect;
        if (moved) { _rxPos = pos; _rxFwd = fwd; _rxFar = far + RxFarStep; _rxFov = fov; _rxAspect = aspect; _rxValid = true; _rxEpochs++; _rxPending = true; }
        _rxForce = _rxPending;
        // a degenerate (no-camera) forward writes planes that keep everything
        ShadowMath.ReceiverPlanes(_rxPos, _rxFwd, _rxFov, _rxAspect, FrameInputs.CamNear, _rxFar, RxPosStep + _rxFar * RxAngle, CasterGather.Planes);
    }

    /// <summary>Has the live far plane left the band around an epoch's? The epoch keeps its plane <see cref="RxFarStep"/>
    /// past the camera's, which moves with the eye-to-player distance: a longer live plane would leave receivers
    /// outside the epoch's cull, and one two steps nearer makes that cull needlessly wide.</summary>
    private static bool RxFarLeft(float far, float epochFar) => !(far <= epochFar && far >= epochFar - 2f * RxFarStep);

    /// <summary>Every pass that ran reached all of its views, so the epoch is spent. A pass that slept through it
    /// drops its dynamic stamps instead, and bakes whole when it next wakes: an interior has no sun pass to wait for.</summary>
    private static void ReceiverSpent()
    {
        if (!_rxPending) return;
        CasterBakes.Happened(CasterBakes.Edge.Unseen);
        _rxPending = false;
    }

    /// <summary>May the colour pass sample the cascades right now? Only when the array was rendered on the
    /// most recent frame tick. That one test covers every way the maps go stale at once: an interior (no sun
    /// -&gt; no render), a vanilla stretch (the pass is gated on <see cref="AlloyGate.Alloy"/>, so the toggle
    /// reverts sun shadows on the very next frame), and a disarm.</summary>
    internal static bool CascadesFresh
        => CascadeCount > 0 && !_vk.Cascades.IsNull && _cascadeStamp == _frameSeq;

    /// <summary>The sun cascades: one concentric fit per layer around the shadow focus, of which <see cref="CasterBakes.BakeSun"/> says the ones that
    /// are baked again. They go innermost first, so a fence stall costs the FAR ones, whose absence is a missing distant shadow rather than a missing
    /// one at the player's feet.</summary>
    private static void SunPass(CasterBakes.Ask* ask)
    {
        CasterBakes.SunDid did = CasterBakes.BakeSun(ask);
        _vk.GrassStatic |= (int)did.Grass;
        _vk.GrassDyn |= (int)did.GrassMoving;
        if (did.Fitted != 0) FrameZones.Count(FrameZones.Ev.SunLatch, did.Fitted);
        if (did.Baked != 0) FrameZones.Count(FrameZones.Ev.SunStatic, did.Baked);
        BakeAnswers();
        TraceFit(ask->Focus, ask->Sun, did.Fitted);
    }

    /// <summary>The cascade fit's inputs, logged only when one of them MOVES (<c>shadow.trace</c>). A still
    /// scene changes none of them, so a line here per frame names what the shadows are following; the
    /// <c>still</c> count is the cadence, which is what separates "it alternates every other frame" from "it
    /// drifts".</summary>
    private static void TraceFit(Vector3 focus, Vector3 dir, int latched)
    {
        if (!Shadows.Trace.V || _traceLines >= TraceCap) return;
        ref CasterBakes.Cascade first = ref CasterBakes.CascadeOf[0];
        Vector3 c0 = first.Centre;
        if ((focus - _traceFocus).LengthSquared() < 1e-10f && (dir - _traceDir).LengthSquared() < 1e-12f
            && (c0 - _traceC0).LengthSquared() < 1e-10f && _traceMovers == _moverCount + _dMoverCount)
        { _traceStill++; return; }
        _traceLines++;
        _log?.Info($"CasterPass: [fit] f={_frameSeq} still={_traceStill} focus=({focus.X:F3},{focus.Y:F3},{focus.Z:F3}) "
                   + $"dir=({dir.X:F4},{dir.Y:F4},{dir.Z:F4}) c0=({c0.X:F3},{c0.Y:F3},{c0.Z:F3}) latched={latched} "
                   + $"cam=({FrameInputs.CameraPos.X:F2},{FrameInputs.CameraPos.Y:F2},{FrameInputs.CameraPos.Z:F2}) "
                   + $"fwd=({FrameInputs.SceneCamFwd.X:F3},{FrameInputs.SceneCamFwd.Y:F3},{FrameInputs.SceneCamFwd.Z:F3}) "
                   + $"fovy={FrameInputs.CamFovy:F1} movers={_moverCount}/{_sMoverCount}/{_dMoverCount} ghosts={_ghostCount} "
                   + $"dyn0={SunDynMask[0]:F0} baked0={first.Baked} comb0={first.Combined}");
        _traceFocus = focus; _traceDir = dir; _traceC0 = c0; _traceMovers = _moverCount + _dMoverCount;
        _traceStill = 0;
    }

    private const int TraceCap = 600;
    private static int _traceLines, _traceStill, _traceMovers;
    private static Vector3 _traceFocus, _traceDir, _traceC0;

    /// <summary>The two live numbers the fit decision rests on, both off the LATCHED scene camera and never
    /// the present-time capture: the scene's field of view, and the view DEPTH of the shadow focus. Concentric
    /// cascades centre cascade 0 ON the focus, while any frustum-split fit must spend cascade 0 on the slab
    /// nearest the camera -- the empty ground behind the PC. This line re-opens the question if it changes.</summary>
    private static string FitReadout()
    {
        if (!FrameInputs.HasSceneCam || !FrameInputs.HasFocus || !(FrameInputs.SceneCamP11 > 0f)) return "";
        float depth = Vector3.Dot(FrameInputs.Focus - FrameInputs.SceneCamPos, FrameInputs.SceneCamFwd);
        float fovy = 2f * MathF.Atan(1f / FrameInputs.SceneCamP11) * 180f / MathF.PI;
        return $" (scene cam fov {fovy:F0}deg, focus at view depth {depth:F1}u, concentric cascade 0 " +
               $"half-extent {ShadowMath.CascadeRadius(0, _cascades, _maxDist):F0}u)";
    }

    /// <summary>The sun RECEIVER's side of the publish, cold and once per period: the one clause that
    /// separates "no cascade was baked" from "the cascades were published and the receiver read none of
    /// them". A publication the receiver did not take is a gate fault; one it took against an empty map is a
    /// bake fault, and nothing else tells the two apart. It compares the PREVIOUS frame's stamp.</summary>
    private static string SunRxReadout()
    {
        ref CasterBakes.Cascade c = ref CasterBakes.CascadeOf[0];
        Matrix4x4 vp = CascadeVp[0];
        return $" | [sunrx] published={_cascadeStamp == _frameSeq - 1} count={CascadeCount} " +
               $"stamp={_cascadeStamp} seq={_frameSeq} interior={FrameInputs.Interior} hasSun={FrameInputs.HasSun} " +
               $"| c0 baked={c.Baked} fit={c.Fitted} mover={c.Event} " +
               $"c=({c.Centre.X:F1},{c.Centre.Y:F1},{c.Centre.Z:F1}) r={CascadeFitRadius[0]:F1} " +
               $"vpcol3=({vp.M41:F3},{vp.M42:F3},{vp.M43:F3},{vp.M44:F3}) " +
               $"dyn={SunDynMask[0]:F0} | {AlloyRenderer.SunRxNote()}";
    }

    /// <summary>The per-layer static re-bake rates, "L0 0,2/L1 0,1/..." -- cold, period line only.</summary>
    private static string SunLayerReadout()
    {
        string s = "";
        for (int i = 0; i < _cascades; i++)
            s += (i > 0 ? "/" : "") + $"L{i} {(float)_tally.ByCascade[i] / _frames:F1}";
        return s;
    }

    /// <summary>Which layers are currently degraded to the combined bake, e.g. "CC--".</summary>
    private static string SunCombinedReadout()
    {
        string s = "";
        for (int i = 0; i < _cascades; i++) s += CasterBakes.CascadeOf[i].Combined ? "C" : "-";
        return s;
    }
}
