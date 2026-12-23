using System;
using System.Numerics;
using CX.Framework;
using CX.Graphics;
using CX.Graphics.Rhi;

namespace CX.Alloy;

internal static unsafe partial class Weather
{
    /// <summary>What falls this frame on Vulkan, under <see cref="Draw"/>'s gates, the fall and phase stepped: the
    /// instance count (-1 when nothing at all is drawn, not even a splash), and the roof drips (rain's program, kind 3)
    /// while a cover map finds the lips.</summary>
    internal static int StageVk(Vector2 wind, out bool snow, out int drips)
    {
        snow = CurrentKind == Kind.Snow;
        _count = 0; _drips = 0; drips = 0;
        if (_off || _failed || !Enabled.V) return -1;
        int count = CurrentKind != Kind.None && Density > 0f
            ? Math.Min((int)(MaxCount.V * Density * DensityScale.V * (snow ? 0.5f : 1f)), CountCap)
            : 0;
        drips = !snow && Cover.V && CasterPass.CoverFresh ? (int)(MaxCount.V * Drips.V * _wet) : 0;
        if (count <= 0 && drips <= 0 && SplashCount() + FootLive(TrackNow) <= 0) return -1;
        Tick(wind);
        _count = count; _drips = drips; _drawn += count + drips;
        return count;
    }

    /// <summary>For the mesh path golden: a field held still, its fall, phase and cover view written in place of the
    /// frame's, so the fixture draws one field the same way through either path.</summary>
    internal sealed class WxHoldState
    {
        public Vector3 Fall;
        public double Phase;
        public Matrix4x4 CoverVp;
    }

    private static WxHoldState? _hold;

    /// <summary>Holds the field at <paramref name="h"/>; null lets it fall with the frame again.</summary>
    internal static void Hold(WxHoldState? h) => _hold = h;

    internal const string ShdWxTask = "cx_wx_task", ShdWxMesh = "cx_wx_mesh";

    /// <summary>The draw's terms for <paramref name="kind"/> (1 rain, 2 snow, 3 drips), drawn into a target
    /// <paramref name="screenH"/> pixels tall.</summary>
    internal static RustAlloyWeatherTerms Terms(int kind, in Matrix4x4 view, in Matrix4x4 proj, Vector3 eye, bool lit, float screenH)
    {
        bool snow = kind == 2, cover = Cover.V && CasterPass.CoverFresh;
        float c = snow ? Brightness.V * 1.67f : Brightness.V;
        return new RustAlloyWeatherTerms
        {
            View = view, Proj = proj, Eye = eye, Centre = eye, Fall = _hold?.Fall ?? _fall, Phase = (float)(_hold?.Phase ?? _phase),
            Time = _wobble, Speed = snow ? SnowSpeed.V : RainSpeed.V, Blur = Blur.V, PxScale = MathF.Abs(proj.M22) * screenH * 0.5f,
            Extent = new(Box), Quad = new(snow ? FlakeSize.V : 0f), Falls = kind, Drift = snow ? 0.4f : 0f, Tint = new(c),
            Lit = lit ? 1 : 0, Back = snow ? Backscatter.V : 0f,
            Alpha = snow ? 0.9f : kind == 3 ? MathF.Min(Opacity.V * 2f, 1f) : Opacity.V, Soft = Soft.V, Viz = Viz.V,
            CoverVp = _hold != null ? _hold.CoverVp : cover ? CasterPass.CoverVp : default,
            CoverLayer = _hold != null ? 0f : CasterPass.CoverLayer, CoverSoft = CoverSoft.V,
        };
    }

    /// <summary>Logs the rain crowns' gates each time one flips while rain wants crowns: whether impacts can show, and
    /// which of the cover map and its filtered copy stands in the way.</summary>
    private static void CrownGateSay(bool cover)
    {
        if (SplashWanted() <= 0) return;
        int gate = (cover ? 1 : 0) | (CoverWanted ? 2 : 0) | (CasterPass.CoverFresh ? 4 : 0) | (CoverDepthOk ? 8 : 0);
        if (gate == _vks.CrownGate) return;
        _vks.CrownGate = gate;
        _log?.Always($"Weather: rain impacts {(cover ? "SHOW" : "HELD")} -- cover wanted {CoverWanted}, baked this frame {CasterPass.CoverFresh}, filtered {CoverDepthOk}");
    }

    /// <summary>Terms of the crowns for a stage that finds where they land: how many parts, 0 (and no landing term) when
    /// nothing lands this frame. Called after <see cref="StageVk"/>, which stepped the splash clock.</summary>
    internal static int CrownTerms(in Matrix4x4 view, in Matrix4x4 proj, int* viewport, Vector3 eye, bool lit, out RustAlloySplashTerms t)
    {
        t = default;
        _splashes = 0; _footSplashes = 0;
        int crowns = SplashCount(), feet = FootLive(TrackNow);
        Matrix4x4 vp = default, inv = default;
        bool cover = Cover.V && CasterPass.CoverFresh && CoverDepthOk && Matrix4x4.Invert(CasterPass.CoverVp, out inv);
        if (cover) vp = CasterPass.CoverVp;
        else crowns = 0;
        CrownGateSay(cover);
        if (crowns + feet <= 0) return 0;
        _splashes = crowns;
        if (!SplashSeen(in view, in proj, viewport, eye, lit, ref t)) { _splashes = 0; return 0; }
        t.Has = RustAlloySplashTerms.Lands;
        Vector3 centre = FrameInputs.HasFocus ? FrameInputs.Focus : eye;
        t.Centre = new(centre.X, centre.Y, CasterPass.CoverCentre.Z);
        t.Velocity = SplashVelocity(new Vector2(centre.X, centre.Y));
        (t.CoverVp, t.CoverVpInv) = (vp, inv);
        _footLive.AsSpan(0, feet).CopyTo(t.Foot);
        t.FootWet = new(WetShown, FootSplash.V);
        MapTerms(false, out t.MapXf, out t.MapP);
        _footSplashes = feet;
        int n = (crowns + feet * FootCrowns) * SplashParts;
        _drawn += n;
        return n;
    }

    /// <summary>The terms every stage of the crowns takes, for the crowns <see cref="CrownTerms"/> counted; none without a
    /// perspective view.</summary>
    internal static bool SplashSeen(in Matrix4x4 view, in Matrix4x4 proj, int* viewport, Vector3 eye, bool lit, ref RustAlloySplashTerms t)
    {
        if (!AlloyLights.TryPerspective(WorldDepth.Unfold(proj), out _, out float p11, out _, out _)) return false;
        (t.View, t.Proj, t.Eye) = (view, proj, eye);
        t.Clock = new(_splashT, SplashLifeSec, ImpactRange.V, p11 * viewport[3] * 0.5f);
        t.Rain = _splashes * SplashParts;
        t.Tint = new(Brightness.V);
        t.Alpha = MathF.Min(Opacity.V * 1.5f, 1f);
        t.Lit = lit ? 1 : 0;
        return true;
    }
}
