using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Map;

/// <summary>What kind of map entity a pointer hit or list row refers to.</summary>
internal enum MapHitKind : byte
{
    None = 0,
    PlayerPin = 1,
    AreaPin = 2,
    ServerMarker = 3,
    PartyMember = 4,
    Transition = 5,
    Waypoint = 6,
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
/// tracks server <c>DisableGuiPanel(2)</c> targets, full-map camera pan/zoom, local waypoint,
/// active pings, and server-policy marker snapshots.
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

    // Rust handles
    private nint _animHandle;
    private nint _trailHandle;

    // Server DisableGuiPanel(2, target) tracking (reset whenever CGuiInGame* changes)
    private readonly HashSet<uint> _disabledTargets = new();
    private IntPtr _disabledGuiPtr;

    // Full-map camera state
    public float CenterWx, CenterWy;
    public float Zoom = 3.0f;
    public float TargetZoom = 3.0f;
    public bool FollowPlayer = true;
    public bool NeedsFit = true;
    public uint LastCameraAreaId;

    // Local client-only waypoint (auto-clears on arrival)
    public bool HasWaypoint;
    public uint WaypointAreaId;
    public float WaypointWx, WaypointWy;
    public string WaypointLabel = "Waypoint";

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
        _disabledTargets.Clear();
        _disabledGuiPtr = IntPtr.Zero;
        HasWaypoint = false;
        NeedsFit = true;
        LastCameraAreaId = 0;
        ActiveAnimCount = 0;
        WaveRingCount = 0;
        TrailCount = 0;
        Snap.Clear();
    }

    public void SetPanelDisabled(IntPtr guiPtr, uint target, bool disabled)
    {
        if (guiPtr != IntPtr.Zero && guiPtr != _disabledGuiPtr)
        {
            _disabledGuiPtr = guiPtr;
            _disabledTargets.Clear();
        }
        if (disabled) _disabledTargets.Add(target);
        else _disabledTargets.Remove(target);
    }

    public void SyncGuiInstance(IntPtr guiPtr)
    {
        if (guiPtr != IntPtr.Zero && _disabledGuiPtr != IntPtr.Zero && guiPtr != _disabledGuiPtr)
        {
            _disabledGuiPtr = guiPtr;
            _disabledTargets.Clear();
        }
    }

    public bool IsMapDisabled(uint areaId)
        => _disabledTargets.Contains(MapSnapshot.ObjectInvalid)
           || (areaId != 0 && _disabledTargets.Contains(areaId));

    public void SetWaypoint(uint areaId, float wx, float wy, string label = "Waypoint")
    {
        HasWaypoint = areaId != 0;
        WaypointAreaId = areaId;
        WaypointWx = wx;
        WaypointWy = wy;
        WaypointLabel = string.IsNullOrWhiteSpace(label) ? "Waypoint" : label;
    }

    public void ClearWaypoint()
    {
        HasWaypoint = false;
        WaypointAreaId = 0;
    }

    /// <summary>Advance animator, trail, smooth full-map zoom/follow, waypoint arrival, and policy cache.</summary>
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

        SyncGuiInstance(Snap.GuiPtr);

        // Area transition camera & waypoint reset.
        if (LastCameraAreaId != Snap.AreaId)
        {
            LastCameraAreaId = Snap.AreaId;
            NeedsFit = true;
            FollowPlayer = true;
            CenterWx = Snap.PlayerX;
            CenterWy = Snap.PlayerY;
            if (HasWaypoint && WaypointAreaId != Snap.AreaId)
                ClearWaypoint();
        }

        // Auto-clear local waypoint when player reaches it.
        if (HasWaypoint && WaypointAreaId == Snap.AreaId)
        {
            float dx = Snap.PlayerX - WaypointWx;
            float dy = Snap.PlayerY - WaypointWy;
            if (dx * dx + dy * dy <= 16f) // within 4m
                ClearWaypoint();
        }

        // Sync explored tile grid -> Rust ExploreAnimator.
        byte style = MapKnobs.AnimStyleByte;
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
        float zoomAlpha = 1f - MathF.Exp(-dt * 14f);
        Zoom += (TargetZoom - Zoom) * zoomAlpha;
        if (MathF.Abs(TargetZoom - Zoom) < 0.002f) Zoom = TargetZoom;

        if (FollowPlayer)
        {
            float followAlpha = 1f - MathF.Exp(-dt * 10f);
            CenterWx += (Snap.PlayerX - CenterWx) * followAlpha;
            CenterWy += (Snap.PlayerY - CenterWy) * followAlpha;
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
}
