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

    /// <summary>The draw's members of the loose block being resolved.</summary>
    internal static Loc VkLocs() => new()
    {
        View = LooseBlock.Loc("uView"), Proj = LooseBlock.Loc("uProj"), Eye = LooseBlock.Loc("uEye"),
        Centre = LooseBlock.Loc("uCentre"), Fall = LooseBlock.Loc("uFall"), Phase = LooseBlock.Loc("uPhase"),
        Time = LooseBlock.Loc("uTime"), Box = LooseBlock.Loc("uBox"), Size = LooseBlock.Loc("uQuad"),
        Kind = LooseBlock.Loc("uKind"), Drift = LooseBlock.Loc("uDrift"), Tint = LooseBlock.Loc("uTint"),
        Alpha = LooseBlock.Loc("uAlpha"), Soft = LooseBlock.Loc("uSoft"), Viz = LooseBlock.Loc("uViz"),
        CoverLayer = LooseBlock.Loc("uCoverLayer"), Lit = LooseBlock.Loc("uLit"), Back = LooseBlock.Loc("uBack"),
        CoverVp = LooseBlock.Loc("uCoverVp"), CoverSoft = LooseBlock.Loc("uCoverSoft"),
        Count = LooseBlock.Loc("uCount"), Slot = LooseBlock.Loc("uSlot"), FallStep = LooseBlock.Loc("uFallStep"), Screen = LooseBlock.Loc("uScreen"),
        Speed = LooseBlock.Loc("uSpeed"), Blur = LooseBlock.Loc("uBlur"), PxScale = LooseBlock.Loc("uPxScale"),
    };

    /// <summary>The cull's own terms into the open capture: the <paramref name="count"/> lattice points it walks, the
    /// draw command <paramref name="slot"/> its survivors count into, and the metres <paramref name="fallStep"/> the field
    /// fell since the last frame at speed 1.</summary>
    internal static void WriteCullVk(in Loc l, int count, int slot, float fallStep)
    {
        LooseBlock.Set(l.FallStep, fallStep);
        LooseBlock.Set(l.Count, count);
        LooseBlock.Set(l.Slot, slot);
    }

    /// <summary>The draw's terms for <paramref name="kind"/> (1 rain, 2 snow, 3 drips), drawn into a target
    /// <paramref name="screenH"/> pixels tall.</summary>
    internal static RustAlloyWeatherTerms Terms(int kind, Matrix4x4* view, Matrix4x4* proj, Vector3 eye, bool lit, float screenH)
    {
        bool snow = kind == 2, cover = Cover.V && CasterPass.CoverFresh;
        float c = snow ? Brightness.V * 1.67f : Brightness.V;
        return new RustAlloyWeatherTerms
        {
            View = *view, Proj = *proj, Eye = eye, Centre = eye, Fall = _hold?.Fall ?? _fall, Phase = (float)(_hold?.Phase ?? _phase),
            Time = _wobble, Speed = snow ? SnowSpeed.V : RainSpeed.V, Blur = Blur.V, PxScale = MathF.Abs(proj->M22) * screenH * 0.5f,
            Extent = new(Box), Quad = new(snow ? FlakeSize.V : 0f), Falls = kind, Drift = snow ? 0.4f : 0f, Tint = new(c),
            Lit = lit ? 1 : 0, Back = snow ? Backscatter.V : 0f,
            Alpha = snow ? 0.9f : kind == 3 ? MathF.Min(Opacity.V * 2f, 1f) : Opacity.V, Soft = Soft.V, Viz = Viz.V,
            CoverVp = _hold != null ? _hold.CoverVp : cover ? CasterPass.CoverVp : default,
            CoverLayer = _hold != null ? 0f : CasterPass.CoverLayer, CoverSoft = CoverSoft.V,
        };
    }

    /// <summary>Those terms into the open capture.</summary>
    internal static void WriteVk(in Loc l, int kind, Matrix4x4* view, Matrix4x4* proj, Vector3 eye, bool lit, float screenH)
    {
        RustAlloyWeatherTerms t = Terms(kind, view, proj, eye, lit, screenH);
        LooseBlock.Set(l.Speed, t.Speed);
        LooseBlock.Set(l.Blur, t.Blur);
        LooseBlock.Set(l.PxScale, t.PxScale);
        LooseBlock.Set(l.View, t.View);
        LooseBlock.Set(l.Proj, t.Proj);
        LooseBlock.Set(l.Eye, t.Eye);
        LooseBlock.Set(l.Centre, t.Centre);
        LooseBlock.Set(l.Fall, t.Fall);
        LooseBlock.Set(l.Phase, t.Phase);
        LooseBlock.Set(l.Time, t.Time);
        LooseBlock.Set(l.Box, t.Extent);
        LooseBlock.Set(l.Size, t.Quad);
        LooseBlock.Set(l.Kind, t.Falls);
        LooseBlock.Set(l.Drift, t.Drift);
        LooseBlock.Set(l.Tint, t.Tint);
        LooseBlock.Set(l.Lit, t.Lit);
        LooseBlock.Set(l.Back, t.Back);
        LooseBlock.Set(l.Alpha, t.Alpha);
        LooseBlock.Set(l.Soft, t.Soft);
        LooseBlock.Set(l.Viz, t.Viz);
        LooseBlock.Set(l.CoverVp, t.CoverVp);
        LooseBlock.Set(l.CoverLayer, t.CoverLayer);
        LooseBlock.Set(l.CoverSoft, t.CoverSoft);
    }

    /// <summary>The splash draw's members of the loose block being resolved.</summary>
    internal static SpLoc VkSplashLocs(string vizName = "uViz") => new()
    {
        View = LooseBlock.Loc("uView"), Proj = LooseBlock.Loc("uProj"), Eye = LooseBlock.Loc("uEye"),
        Lit = LooseBlock.Loc("uLit"), P = LooseBlock.Loc("uSplashP"), C = LooseBlock.Loc("uSplashC"),
        V = LooseBlock.Loc("uSplashV"), CoverVp = LooseBlock.Loc("uCoverVp"), CoverVpInv = LooseBlock.Loc("uCoverVpInv"),
        Tint = LooseBlock.Loc("uTint"), Alpha = LooseBlock.Loc("uAlpha"), Rain = LooseBlock.Loc("uSplashRain"),
        Foot = LooseBlock.Loc("uFoot"), FootW = LooseBlock.Loc("uFootW"),
        WxMapXf = LooseBlock.Loc("uWxMapXf"), WxMapP = LooseBlock.Loc("uWxMapP"),
        Late = LooseBlock.Loc("uLate"), Screen = LooseBlock.Loc("uScreen"), StandOn = LooseBlock.Loc("uStandOn"), Viz = LooseBlock.Loc(vizName),
    };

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

    /// <summary>The splash draw's terms into the open capture: its instance count,
    /// 0 when nothing lands this frame. Called after <see cref="StageVk"/>, which stepped the splash clock.</summary>
    internal static int WriteSplashVk(in SpLoc l, Matrix4x4* view, Matrix4x4* proj, int* viewport, Vector3 eye, bool lit)
    {
        _splashes = 0; _footSplashes = 0;
        int crowns = SplashCount(), feet = FootLive(TrackNow);
        Matrix4x4 vp = default, inv = default;
        bool cover = Cover.V && CasterPass.CoverFresh && CoverDepthOk && Matrix4x4.Invert(CasterPass.CoverVp, out inv);
        if (cover) vp = CasterPass.CoverVp;
        else crowns = 0;
        CrownGateSay(cover);
        if (crowns + feet <= 0 || !AlloyLights.TryPerspective(WorldDepth.Unfold(*proj), out _, out float p11, out _, out _)) return 0;
        LooseBlock.Set(l.View, *view);
        LooseBlock.Set(l.Proj, *proj);
        LooseBlock.Set(l.Eye, [eye.X, eye.Y, eye.Z]);
        Vector3 centre = FrameInputs.HasFocus ? FrameInputs.Focus : eye;
        LooseBlock.Set(l.C, [centre.X, centre.Y, CasterPass.CoverCentre.Z]);
        Vector2 vel = SplashVelocity(new Vector2(centre.X, centre.Y));
        LooseBlock.Set(l.V, [vel.X, vel.Y]);
        LooseBlock.Set(l.P, [_splashT, SplashLifeSec, ImpactRange.V, p11 * viewport[3] * 0.5f]);
        LooseBlock.Set(l.CoverVp, vp);
        LooseBlock.Set(l.CoverVpInv, inv);
        LooseBlock.Set(l.Rain, crowns * SplashParts);
        LooseBlock.Set(l.Foot, System.Runtime.InteropServices.MemoryMarshal.Cast<Vector4, float>(_footLive.AsSpan(0, feet)));
        LooseBlock.Set(l.FootW, [WetShown, FootSplash.V]);
        UploadMap(l.WxMapXf, l.WxMapP, false);
        float c = Brightness.V;
        LooseBlock.Set(l.Tint, [c, c, c]);
        LooseBlock.Set(l.Alpha, MathF.Min(Opacity.V * 1.5f, 1f));
        LooseBlock.Set(l.Lit, lit ? 1 : 0);
        _splashes = crowns; _footSplashes = feet;
        int n = (crowns + feet * FootCrowns) * SplashParts;
        _drawn += n;
        return n;
    }
}
