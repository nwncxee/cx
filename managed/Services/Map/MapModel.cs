using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;

namespace CX.Services.Map;

/// <summary>What kind of map entity a pointer hit or list row refers to.</summary>
internal enum MapHitKind : byte
{
    None = 0,
    PlayerPin = 1,
    AreaPin = 2,
    ServerMarker = 3,
    PartyMember = 4,
}

/// <summary>Result of hit-testing a map viewport.</summary>
internal struct MapHit
{
    public MapHitKind Kind;
    public int Index;
    public uint Id;
    public float Wx, Wy, Wz;
    public string Title;
    public string Detail;
    public string MarkerId;
    public bool Clickable;
}

/// <summary>Pure 2D affine transform between NWN world coordinates and UI screen pixels.</summary>
internal readonly struct MapViewTransform
{
    public readonly float CenterWx, CenterWy;
    public readonly float ViewCx, ViewCy;
    public readonly float PxPerMeter;
    public readonly float RotRad;
    public readonly float CosRot, SinRot;

    public MapViewTransform(float centerWx, float centerWy, float viewCx, float viewCy, float pxPerMeter, float rotRad)
    {
        CenterWx = centerWx;
        CenterWy = centerWy;
        ViewCx = viewCx;
        ViewCy = viewCy;
        PxPerMeter = pxPerMeter > 1e-4f ? pxPerMeter : 1f;
        RotRad = rotRad;
        CosRot = MathF.Cos(rotRad);
        SinRot = MathF.Sin(rotRad);
    }

    public void WorldToScreen(float wx, float wy, out float sx, out float sy)
    {
        float dx = (wx - CenterWx) * PxPerMeter;
        float dy = -(wy - CenterWy) * PxPerMeter;
        sx = ViewCx + dx * CosRot - dy * SinRot;
        sy = ViewCy + dx * SinRot + dy * CosRot;
    }

    public void ScreenToWorld(float sx, float sy, out float wx, out float wy)
    {
        float rx = sx - ViewCx;
        float ry = sy - ViewCy;
        float dx = rx * CosRot + ry * SinRot;
        float dy = -rx * SinRot + ry * CosRot;
        float inv = 1f / PxPerMeter;
        wx = CenterWx + dx * inv;
        wy = CenterWy - dy * inv;
    }
}

/// <summary>
/// Shared runtime state for CX Map: owns Rust <c>ExploreAnimator</c> and <c>TrailRing</c> handles,
/// full-map camera pan/zoom, active pings,
/// and server-policy marker snapshots.
/// </summary>
internal sealed class MapModel
{
    public const float MinFullZoom = 0.5f;
    public const float MaxFullZoom = 14.0f;

    public readonly MapSnapshot Snap = new();
    public readonly CxMapTileVisual[] TileVisuals = new CxMapTileVisual[MapSnapshot.MaxTiles];
    public readonly CxMapWaveRing[] WaveRings = new CxMapWaveRing[4];
    public readonly CxMapTrailPoint[] TrailPoints = new CxMapTrailPoint[128];
    public readonly List<ServerMapMarker> AreaMarkers = new(32);
    public readonly List<MapPing> AreaPings = new(16);
    public ServerMapOverlay? ActiveOverlay;

    public int ActiveAnimCount;
    public int WaveRingCount;
    public int TrailCount;

    // Smoothly damped background tone under the camera view cone (luminance + hue adaptation)
    public float ConeBgR = 0.22f, ConeBgG = 0.22f, ConeBgB = 0.22f, ConeBgLuma = 0.22f;
    public bool ConeDarkMode;
    private bool _coneToneInit;

    // Rust handles
    private nint _animHandle;
    private nint _trailHandle;
    private bool _wasDisabled;

    // Full-map camera state
    public float CenterWx, CenterWy;
    public float Zoom = 3.0f;
    public float TargetZoom = 3.0f;
    public bool FollowPlayer = true;
    public bool NeedsFit = true;
    public uint LastCameraAreaId;

    // Highlighted pin/marker from sidebar hover or click
    public MapHitKind HighlightKind;
    public uint HighlightId;
    public string HighlightMarkerId = "";

    // Cached policy version to avoid re-scanning markers unnecessarily
    private int _policyVer = -1;
    private string _policyArea = "";
    private double _lastTickSec;

    // Precomputed tile UVs for orientations 0..3 from Rust single source of truth
    public readonly CxMapTileUvs[] TileUvs = new CxMapTileUvs[4];

    public MapModel()
    {
        for (int i = 0; i < 4; i++)
            TileUvs[i] = RustHost.MapTileUvs((byte)i);
    }

    public void EnsureNativeHandles()
    {
        if (_animHandle == 0) _animHandle = RustHost.MapAnimNew();
        if (_trailHandle == 0) _trailHandle = RustHost.MapTrailNew();
    }

    public void ReleaseNativeHandles()
    {
        if (_animHandle != 0) { RustHost.MapAnimFree(_animHandle); _animHandle = 0; }
        if (_trailHandle != 0) { RustHost.MapTrailFree(_trailHandle); _trailHandle = 0; }
    }

    public void ResetSession()
    {
        if (_animHandle != 0) RustHost.MapAnimReset(_animHandle);
        if (_trailHandle != 0) RustHost.MapTrailClear(_trailHandle);
        _wasDisabled = false;
        NeedsFit = true;
        LastCameraAreaId = 0;
        ActiveAnimCount = 0;
        WaveRingCount = 0;
        TrailCount = 0;
        _coneToneInit = false;
        ConeDarkMode = false;
        Snap.Clear();
    }

    /// <summary>True when the server has the area map disabled (<c>SetGuiPanelDisabled</c> with
    /// <c>GUI_PANEL_MINIMAP</c>) for every area or for <paramref name="areaId"/>, read from the engine's own record
    /// (<see cref="GuiPanels"/>). The stock map button asks only about a disable that names no area; CX also honours
    /// one that names the area the player is in.</summary>
    public bool IsMapDisabled(uint areaId) => GuiPanels.Disabled(GuiPanel.Minimap, MapPanelTarget(areaId));

    /// <summary>The object a map window asks the server's panel switch about: the area, or no object when the
    /// snapshot has none.</summary>
    internal static uint MapPanelTarget(uint areaId) => areaId == 0 ? GuiPanels.AnyTarget : areaId;

    /// <summary>True when the current area has no displayable map (server declined via DisableGuiPanel(2)
    /// or area tile data is unavailable).</summary>
    public bool IsMapUnavailable => RustHost.MapIsUnavailable(Snap.Valid, Snap.HasTileData, IsMapDisabled(Snap.AreaId));

    /// <summary>Advance animator, trail, smooth full-map zoom/follow, and policy cache.</summary>
    public void Tick(double nowSec)
    {
        EnsureNativeHandles();
        float dt = _lastTickSec > 0 ? Math.Clamp((float)(nowSec - _lastTickSec), 0f, 0.2f) : 0.016f;
        _lastTickSec = nowSec;

        if (!Snap.Valid)
        {
            ActiveAnimCount = 0;
            WaveRingCount = 0;
            TrailCount = 0;
            return;
        }

        bool unavailable = !Snap.HasTileData || IsMapDisabled(Snap.AreaId);
        if (unavailable)
        {
            _wasDisabled = true;
            ActiveAnimCount = 0;
            WaveRingCount = 0;
            TrailCount = 0;
            return;
        }
        if (_wasDisabled)
        {
            // Recover gracefully from a disabled/no-data period: re-establish clean tile baseline
            // so returning to an allowed area does not trigger a spurious mass-discovery flash.
            _wasDisabled = false;
            if (_animHandle != 0) RustHost.MapAnimReset(_animHandle);
        }

        // Area transition camera reset.
        if (LastCameraAreaId != Snap.AreaId)
        {
            LastCameraAreaId = Snap.AreaId;
            NeedsFit = true;
            FollowPlayer = true;
            CenterWx = Snap.PlayerX;
            CenterWy = Snap.PlayerY;
            _coneToneInit = false;
        }

        // Sync explored tile grid -> Rust ExploreAnimator.
        byte style = UiMotion.Enabled ? MapKnobs.AnimStyleByte : (byte)0;
        int tileCount = Snap.TileW * Snap.TileH;
        RustHost.MapAnimSync(
            _animHandle, Snap.AreaId, Snap.TileW, Snap.TileH,
            Snap.ExploredBits.AsSpan(0, tileCount),
            Snap.PlayerX, Snap.PlayerY, nowSec, style);
        ActiveAnimCount = RustHost.MapAnimSample(
            _animHandle, nowSec, style,
            TileVisuals.AsSpan(0, tileCount),
            WaveRings.AsSpan(),
            out WaveRingCount);

        // Breadcrumb trail update.
        if (MapKnobs.Trail.V)
        {
            RustHost.MapTrailPush(_trailHandle, Snap.AreaId, Snap.PlayerX, Snap.PlayerY, 2.5f);
            TrailCount = RustHost.MapTrailCopy(_trailHandle, TrailPoints.AsSpan());
        }
        else
        {
            TrailCount = 0;
        }

        // Smooth full-map zoom & follow.
        float zoomRate = UiMotion.ScaleRate(14f);
        if (zoomRate <= 0f)
        {
            Zoom = TargetZoom;
        }
        else
        {
            float zoomAlpha = 1f - MathF.Exp(-dt * zoomRate);
            Zoom += (TargetZoom - Zoom) * zoomAlpha;
            if (MathF.Abs(TargetZoom - Zoom) < 0.002f) Zoom = TargetZoom;
        }

        if (FollowPlayer)
        {
            float followRate = UiMotion.ScaleRate(10f);
            if (followRate <= 0f)
            {
                CenterWx = Snap.PlayerX;
                CenterWy = Snap.PlayerY;
            }
            else
            {
                float followAlpha = 1f - MathF.Exp(-dt * followRate);
                CenterWx += (Snap.PlayerX - CenterWx) * followAlpha;
                CenterWy += (Snap.PlayerY - CenterWy) * followAlpha;
            }
        }

        // Refresh server-policy markers/overlay only when policy version or area changes.
        int pver = MapPolicy.Version;
        if (_policyVer != pver || !string.Equals(_policyArea, Snap.AreaResRef, StringComparison.OrdinalIgnoreCase))
        {
            _policyVer = pver;
            _policyArea = Snap.AreaResRef;
            MapPolicy.CopyMarkersForArea(Snap.AreaResRef, AreaMarkers);
            ActiveOverlay = MapPolicy.FindOverlayForArea(Snap.AreaResRef);
        }
        MapPolicy.CopyActivePings(Snap.AreaResRef, nowSec, AreaPings);

        // Adaptive camera cone tone: sample local tiles under/ahead of the player and damp smoothly.
        if (MapKnobs.CameraCone.V)
        {
            var fog = CX.Ui.PanelChrome.C(CX.Ui.PanelChrome.ListBg, 1f);
            TileTone targetTone = MapTileTone.SampleUnderCone(
                Snap, ActiveOverlay, Snap.PlayerX, Snap.PlayerY, Snap.CameraConeRad,
                fog.r, fog.g, fog.b);
            if (!_coneToneInit)
            {
                _coneToneInit = true;
                ConeBgR = targetTone.R;
                ConeBgG = targetTone.G;
                ConeBgB = targetTone.B;
                ConeBgLuma = targetTone.Luma;
                ConeDarkMode = RustHost.ToneDarkModeStep(ConeDarkMode, initialized: false, ConeBgLuma);
            }
            else
            {
                float toneRate = UiMotion.ScaleRate(7f);
                float toneAlpha = toneRate <= 0f ? 1f : 1f - MathF.Exp(-dt * toneRate);
                ConeBgR += (targetTone.R - ConeBgR) * toneAlpha;
                ConeBgG += (targetTone.G - ConeBgG) * toneAlpha;
                ConeBgB += (targetTone.B - ConeBgB) * toneAlpha;
                ConeBgLuma = MapTileTone.Luma(ConeBgR, ConeBgG, ConeBgB);
                ConeDarkMode = RustHost.ToneDarkModeStep(ConeDarkMode, initialized: true, ConeBgLuma);
            }
        }
        else
        {
            _coneToneInit = false;
        }
    }

    /// <summary>Trigger a local preview discovery wavefront across currently explored tiles (<c>/minimap wave</c>).</summary>
    public void PreviewWave(double nowSec)
    {
        if (!Snap.Valid || _animHandle == 0) return;
        int count = Snap.TileW * Snap.TileH;
        Span<byte> zeros = stackalloc byte[count];
        zeros.Clear();
        RustHost.MapAnimReset(_animHandle);
        RustHost.MapAnimSync(_animHandle, Snap.AreaId, Snap.TileW, Snap.TileH, zeros, Snap.PlayerX, Snap.PlayerY, nowSec - 0.05, MapKnobs.AnimStyleByte);
        RustHost.MapAnimSync(_animHandle, Snap.AreaId, Snap.TileW, Snap.TileH, Snap.ExploredBits.AsSpan(0, count), Snap.PlayerX, Snap.PlayerY, nowSec, MapKnobs.AnimStyleByte);
    }

    public void FitArea(float canvasW, float canvasH)
    {
        if (!Snap.Valid || canvasW <= 20f || canvasH <= 20f) return;
        float areaW = MathF.Max(10f, Snap.AreaWidthM);
        float areaH = MathF.Max(10f, Snap.AreaHeightM);
        float fit = MathF.Min((canvasW - 24f) / areaW, (canvasH - 24f) / areaH);
        fit = Math.Clamp(fit, MinFullZoom, MaxFullZoom);
        Zoom = TargetZoom = fit;
        CenterWx = areaW * 0.5f;
        CenterWy = areaH * 0.5f;
        FollowPlayer = false;
        NeedsFit = false;
    }

    public void CenterOnPlayer(bool keepZoom = true)
    {
        if (!Snap.Valid) return;
        CenterWx = Snap.PlayerX;
        CenterWy = Snap.PlayerY;
        FollowPlayer = true;
        if (!keepZoom)
        {
            TargetZoom = Math.Clamp(3.5f, MinFullZoom, MaxFullZoom);
        }
    }

    public void ZoomAboutScreen(float factor, float mouseX, float mouseY, float canvasX, float canvasY, float canvasW, float canvasH)
    {
        var xfBefore = BuildFullTransform(canvasX, canvasY, canvasW, canvasH);
        xfBefore.ScreenToWorld(mouseX, mouseY, out float anchorWx, out float anchorWy);

        float nextZoom = Math.Clamp(TargetZoom * factor, MinFullZoom, MaxFullZoom);
        TargetZoom = nextZoom;
        Zoom = nextZoom;
        FollowPlayer = false;

        var xfAfter = new MapViewTransform(CenterWx, CenterWy, canvasX + canvasW * 0.5f, canvasY + canvasH * 0.5f, nextZoom, 0f);
        xfAfter.ScreenToWorld(mouseX, mouseY, out float afterWx, out float afterWy);
        CenterWx += anchorWx - afterWx;
        CenterWy += anchorWy - afterWy;
        ClampCenter();
    }

    public void PanByScreenDelta(float dxPx, float dyPx)
    {
        if (Zoom <= 1e-4f) return;
        FollowPlayer = false;
        CenterWx -= dxPx / Zoom;
        CenterWy += dyPx / Zoom;
        ClampCenter();
    }

    public void ClampCenter()
    {
        if (!Snap.Valid) return;
        float pad = 20f;
        CenterWx = Math.Clamp(CenterWx, -pad, Snap.AreaWidthM + pad);
        CenterWy = Math.Clamp(CenterWy, -pad, Snap.AreaHeightM + pad);
    }

    public MapViewTransform BuildFullTransform(float canvasX, float canvasY, float canvasW, float canvasH)
        => new(CenterWx, CenterWy, canvasX + canvasW * 0.5f, canvasY + canvasH * 0.5f, Zoom, 0f);

    public MapViewTransform BuildMinimapTransform(float cx, float cy, float pxPerMeter, bool rotate)
        => new(Snap.PlayerX, Snap.PlayerY, cx, cy, pxPerMeter, rotate ? Snap.CameraRotRad : 0f);

    /// <summary>The minimap transform that stops at the area's edges and never zooms out past the whole area.</summary>
    public MapViewTransform BuildMinimapAreaTransform(
        float cx, float cy, float halfW, float halfH, float inset, bool isCircle,
        float pxPerMeter, float maxPxPerMeter, bool rotate)
    {
        float rot = rotate ? Snap.CameraRotRad : 0f;
        CxMinimapView view = RustHost.MapMinimapAreaView(new CxMinimapViewInput
        {
            PlayerWx = Snap.PlayerX, PlayerWy = Snap.PlayerY,
            AreaW = Snap.AreaWidthM, AreaH = Snap.AreaHeightM,
            HalfW = halfW, HalfH = halfH, Inset = inset,
            PxPerMeter = pxPerMeter, MaxPxPerMeter = maxPxPerMeter,
            RotRad = rot,
            IsCircle = isCircle ? (byte)1 : (byte)0,
            Rotates = rotate ? (byte)1 : (byte)0,
        });
        return new MapViewTransform(view.CenterWx, view.CenterWy, cx, cy, view.PxPerMeter, rot);
    }
}
