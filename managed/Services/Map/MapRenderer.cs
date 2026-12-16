using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;
using static CX.Ui.PanelChrome;

namespace CX.Services.Map;

/// <summary>
/// Shared zero-alloc map renderer & hit-tester used by both the Full Area Map and the HUD Minimap.
/// Draws seam-free lattice tiles via <see cref="TextRig.DrawSkin"/>, supports custom illustrated
/// <c>map.overlay</c> artwork with optional per-tile fog masking, discovery wavefront rings,
/// breadcrumb trails, transitions, area/player pins, party markers, custom server markers,
/// sonar pings, player arrow + camera cone, and clamped off-screen rim indicators.
/// </summary>
internal sealed class MapRenderer
{
    private readonly List<VertexBatch> _tileBuckets = new(64);
    private readonly List<int> _bucketTids = new(64);
    private readonly Dictionary<int, int> _tidToBucket = new(64);
    private readonly List<(int Tid, float X, float Y, float Size, float Alpha)> _markerIcons = new(16);
    private VertexBatch? _overlayBatch;

    /// <summary>Distinct tile texture buckets assembled on the most recent tile draw (for self-checks).</summary>
    internal int LastTileBucketCount => _bucketTids.Count;

    /// <summary>Draw the map content inside a rectangular or circular clip region.</summary>
    public void DrawMap(
        MapModel model,
        in MapViewTransform xf,
        VertexBatch bg,
        VertexBatch fg,
        GlyphAtlas small,
        float vx, float vy, float vw, float vh,
        bool isCircle,
        float circleCx, float circleCy, float circleR,
        float opacity,
        double nowSec,
        bool isMinimap,
        bool showGrid,
        bool showCameraCone,
        bool showEdgeIndicators,
        in MapHit hovered,
        bool draggingPin,
        uint draggingPinId,
        float dragPinWx,
        float dragPinWy)
    {
        MapSnapshot snap = model.Snap;
        if (!snap.Valid || !snap.HasTileData || opacity <= 0.01f || vw <= 4f || vh <= 4f) return;

        float s = Metrics.Scale;
        int clipX = (int)MathF.Floor(vx);
        int clipY = (int)MathF.Floor(vy);
        int clipW = Math.Max(1, (int)MathF.Ceiling(vw));
        int clipH = Math.Max(1, (int)MathF.Ceiling(vh));

        if (isCircle)
            TextRig.CircleClip(circleCx, circleCy, circleR);

        try
        {
            // ---- Pass 1: Fog-of-war backdrop (themed from active palette, preserving custom alpha) ----
            bg.Clear();
            var fog = C(ListBg, opacity);
            if (isCircle)
                bg.Disc(circleCx, circleCy, circleR + 2f, 48, fog.r, fog.g, fog.b, fog.a);
            else
                bg.Rect(vx, vy, vx + vw, vy + vh, fog.r, fog.g, fog.b, fog.a);

            // Subtle area boundary frame so players see the extent of the current area
            xf.WorldToScreen(0f, snap.AreaHeightM, out float a0x, out float a0y);
            xf.WorldToScreen(snap.AreaWidthM, snap.AreaHeightM, out float a1x, out float a1y);
            xf.WorldToScreen(snap.AreaWidthM, 0f, out float a2x, out float a2y);
            xf.WorldToScreen(0f, 0f, out float a3x, out float a3y);
            var areaBg = C(Input, opacity * 0.85f);
            bg.QuadSolid(a0x, a0y, a1x, a1y, a2x, a2y, a3x, a3y, areaBg.r, areaBg.g, areaBg.b, areaBg.a);
            var bCol = C(Border, opacity * 0.50f);
            bg.Line(a0x, a0y, a1x, a1y, 1f, bCol.r, bCol.g, bCol.b, bCol.a);
            bg.Line(a1x, a1y, a2x, a2y, 1f, bCol.r, bCol.g, bCol.b, bCol.a);
            bg.Line(a2x, a2y, a3x, a3y, 1f, bCol.r, bCol.g, bCol.b, bCol.a);
            bg.Line(a3x, a3y, a0x, a0y, 1f, bCol.r, bCol.g, bCol.b, bCol.a);

            if (bg.VertexCount > 0)
                TextRig.DrawBatch(bg.AsSpan(), bg.VertexCount, 1f, 0f, 0f, !isCircle, clipX, clipY, clipW, clipH);

            // ---- Pass 2: Explored tiles (seam-free shared lattice, batched per distinct tid) ----
            DrawTilesAndOverlay(model, in xf, opacity, isCircle, clipX, clipY, clipW, clipH);

            // ---- Pass 3+: Foreground vector layers (shimmer, rings, grid, zones, trail, markers, pins, player) ----
            fg.Clear();
            _markerIcons.Clear();

            var waveCol = C(Accent2, 1f);
            var waveHi = C(Hi, 1f);

            // 3a. Tile discovery shimmer glow (follows active theme Accent2)
            int tw = snap.TileW, th = snap.TileH;
            int total = tw * th;
            for (int idx = 0; idx < total; idx++)
            {
                CxMapTileVisual vis = model.TileVisuals[idx];
                if (vis.Visible == 0 || vis.Glow <= 0.005f) continue;
                int tx = idx % tw, ty = idx / tw;
                TileCorners(in xf, tx, ty, vis.Scale, out float x0, out float y0, out float x1, out float y1, out float x2, out float y2, out float x3, out float y3);
                float ga = vis.Glow * opacity * 0.40f;
                fg.QuadSolid(x0, y0, x1, y1, x2, y2, x3, y3, waveCol.r, waveCol.g, waveCol.b, ga);
                float ea = vis.Glow * opacity * 0.78f;
                fg.Line(x0, y0, x1, y1, 1.5f, waveHi.r, waveHi.g, waveHi.b, ea);
                fg.Line(x1, y1, x2, y2, 1.5f, waveHi.r, waveHi.g, waveHi.b, ea);
                fg.Line(x2, y2, x3, y3, 1.5f, waveHi.r, waveHi.g, waveHi.b, ea);
                fg.Line(x3, y3, x0, y0, 1.5f, waveHi.r, waveHi.g, waveHi.b, ea);
            }

            // 3b. Expanding wavefront shockwave rings
            for (int i = 0; i < model.WaveRingCount; i++)
            {
                CxMapWaveRing ring = model.WaveRings[i];
                if (ring.Alpha <= 0.005f) continue;
                xf.WorldToScreen(ring.OriginWx, ring.OriginWy, out float rx, out float ry);
                float outerR = ring.RadiusM * xf.PxPerMeter;
                float innerR = MathF.Max(0f, outerR - ring.WidthM * xf.PxPerMeter);
                if (outerR > 2f)
                {
                    fg.Ring(rx, ry, innerR, outerR, 48, waveCol.r, waveCol.g, waveCol.b, ring.Alpha * opacity * 0.45f);
                    fg.Ring(rx, ry, MathF.Max(0f, outerR - 2.2f * s), outerR, 48, waveHi.r, waveHi.g, waveHi.b, ring.Alpha * opacity * 0.80f);
                }
            }

            // 4. Optional 10m tile grid (full map)
            if (showGrid && xf.PxPerMeter >= 1.2f)
            {
                var gridCol = C(Border, opacity * 0.30f);
                for (int x = 1; x < tw; x++)
                {
                    xf.WorldToScreen(x * 10f, 0f, out float gx0, out float gy0);
                    xf.WorldToScreen(x * 10f, snap.AreaHeightM, out float gx1, out float gy1);
                    fg.Line(gx0, gy0, gx1, gy1, 1f, gridCol.r, gridCol.g, gridCol.b, gridCol.a);
                }
                for (int y = 1; y < th; y++)
                {
                    xf.WorldToScreen(0f, y * 10f, out float gx0, out float gy0);
                    xf.WorldToScreen(snap.AreaWidthM, y * 10f, out float gx1, out float gy1);
                    fg.Line(gx0, gy0, gx1, gy1, 1f, gridCol.r, gridCol.g, gridCol.b, gridCol.a);
                }
            }

            // 5. Server marker radius zones (quest/danger areas)
            for (int i = 0; i < model.AreaMarkers.Count; i++)
            {
                ServerMapMarker m = model.AreaMarkers[i];
                if (m.Radius <= 0.5f) continue;
                if (!m.Reveal && !snap.IsTileExplored(m.Wx, m.Wy)) continue;
                xf.WorldToScreen(m.Wx, m.Wy, out float mx, out float my);
                float rPx = m.Radius * xf.PxPerMeter;
                if (rPx < 2f) continue;
                fg.Disc(mx, my, rPx, 36, m.Color.R, m.Color.G, m.Color.B, m.Color.A * opacity * 0.14f);
                fg.Ring(mx, my, MathF.Max(0f, rPx - 1.5f * s), rPx, 36, m.Color.R, m.Color.G, m.Color.B, m.Color.A * opacity * 0.65f);
            }

            // 6. Breadcrumb trail
            if (MapKnobs.Trail.V && model.TrailCount >= 2)
            {
                var trailCol = C(Accent2, 1f);
                float prevX = 0f, prevY = 0f;
                for (int i = 0; i < model.TrailCount; i++)
                {
                    CxMapTrailPoint pt = model.TrailPoints[i];
                    xf.WorldToScreen(pt.Wx, pt.Wy, out float px, out float py);
                    if (i > 0 && pt.BreakBefore == 0)
                    {
                        float ageT = (float)i / (model.TrailCount - 1);
                        float ta = (0.14f + 0.56f * ageT) * opacity;
                        fg.Line(prevX, prevY, px, py, (1.5f + 0.8f * ageT) * s, trailCol.r, trailCol.g, trailCol.b, ta);
                    }
                    prevX = px;
                    prevY = py;
                }
            }

            // 7. Explored area transitions
            if (MapKnobs.Transitions.V)
            {
                for (int i = 0; i < snap.Transitions.Count; i++)
                {
                    TransitionMarker tr = snap.Transitions[i];
                    xf.WorldToScreen(tr.Wx, tr.Wy, out float tx, out float ty);
                    bool hot = hovered.Kind == MapHitKind.Transition && hovered.Index == i;
                    float r = (hot ? 5.2f : 4.0f) * s;
                    fg.QuadSolid(tx - r, ty - r, tx + r, ty - r, tx + r, ty + r, tx - r, ty + r, 0.08f, 0.12f, 0.16f, opacity * 0.90f);
                    float ir = r - 1.2f * s;
                    float cr = tr.IsDoor ? 0.92f : 0.45f;
                    float cg = tr.IsDoor ? 0.68f : 0.85f;
                    float cb = tr.IsDoor ? 0.30f : 0.80f;
                    fg.QuadSolid(tx - ir, ty - ir, tx + ir, ty - ir, tx + ir, ty + ir, tx - ir, ty + ir, cr, cg, cb, opacity * 0.95f);
                }
            }

            // 8. Area & player map pins (area pins require explored tile, matching vanilla MakeMapPinVisibleIfItsTileIsExplored)
            for (int i = 0; i < snap.Pins.Count; i++)
            {
                MapPinEntry pin = snap.Pins[i];
                if (!pin.IsPlayer && !snap.IsTileExplored(pin.Wx, pin.Wy)) continue;
                float pwx = (draggingPin && pin.IsPlayer && pin.PinId == draggingPinId) ? dragPinWx : pin.Wx;
                float pwy = (draggingPin && pin.IsPlayer && pin.PinId == draggingPinId) ? dragPinWy : pin.Wy;
                xf.WorldToScreen(pwx, pwy, out float px, out float py);

                bool hot = (hovered.Kind == (pin.IsPlayer ? MapHitKind.PlayerPin : MapHitKind.AreaPin) && hovered.Index == i)
                           || (model.HighlightKind == (pin.IsPlayer ? MapHitKind.PlayerPin : MapHitKind.AreaPin) && model.HighlightId == pin.PinId);
                float pr = (hot ? 6.8f : 5.2f) * s;

                if (hot)
                    fg.Ring(px, py, pr + 1.2f * s, pr + 2.8f * s, 18, waveCol.r, waveCol.g, waveCol.b, opacity * 0.90f);

                if (pin.IsPlayer)
                {
                    // Warm amber/emerald teardrop-style pin (distinct from area pins)
                    fg.Disc(px, py, pr, 16, 0.08f, 0.09f, 0.12f, opacity * 0.95f);
                    fg.Disc(px, py, pr - 1.3f * s, 16, 0.95f, 0.72f, 0.22f, opacity);
                    fg.Disc(px, py, pr * 0.36f, 12, 1.0f, 0.96f, 0.82f, opacity);
                }
                else
                {
                    // Classic NWN area waypoint diamond in luminous sapphire/cyan-gold
                    fg.Diamond(px, py, pr + 1.0f * s, pr + 1.0f * s, 0.06f, 0.10f, 0.16f, opacity * 0.95f);
                    fg.Diamond(px, py, pr - 0.8f * s, pr - 0.8f * s, 0.34f, 0.76f, 0.98f, opacity);
                    fg.Diamond(px, py, pr * 0.38f, pr * 0.38f, 0.88f, 0.97f, 1.0f, opacity);
                }
            }

            // 10. Custom server markers (map.marker.*)
            for (int i = 0; i < model.AreaMarkers.Count; i++)
            {
                ServerMapMarker m = model.AreaMarkers[i];
                if (!m.Reveal && !snap.IsTileExplored(m.Wx, m.Wy)) continue;
                xf.WorldToScreen(m.Wx, m.Wy, out float mx, out float my);
                bool hot = (hovered.Kind == MapHitKind.ServerMarker && hovered.Index == i)
                           || (model.HighlightKind == MapHitKind.ServerMarker && model.HighlightMarkerId == m.Id);

                if (m.Pulse)
                {
                    float pt = (float)((nowSec * 0.85) % 1.0);
                    float pr = (5f + pt * 11f) * s;
                    fg.Ring(mx, my, pr, pr + 1.8f * s, 20, m.Color.R, m.Color.G, m.Color.B, (1f - pt) * (1f - pt) * opacity * 0.85f);
                }
                if (hot)
                    fg.Ring(mx, my, 7.5f * s, 9.2f * s, 20, 1f, 0.95f, 0.7f, opacity * 0.9f);

                int iconTid = !string.IsNullOrEmpty(m.Icon) ? TextRig.ResolveTextureTid(m.Icon) : 0;
                if (iconTid != 0)
                {
                    float sz = (hot ? 18f : 15f) * s;
                    _markerIcons.Add((iconTid, mx - sz * 0.5f, my - sz * 0.5f, sz, opacity));
                }
                else
                {
                    DrawMarkerShape(fg, mx, my, (hot ? 6.8f : 5.5f) * s, m.Shape, m.Color.R, m.Color.G, m.Color.B, m.Color.A * opacity);
                }
            }

            // 11. Active sonar pings (player & server map.ping)
            for (int i = 0; i < model.AreaPings.Count; i++)
            {
                MapPing ping = model.AreaPings[i];
                float elapsed = (float)(nowSec - ping.StartSec);
                if (elapsed < 0f || elapsed > ping.DurationSec) continue;
                xf.WorldToScreen(ping.Wx, ping.Wy, out float px, out float py);
                float overallFade = Math.Clamp((ping.DurationSec - elapsed) / 0.8f, 0f, 1f);
                for (int wave = 0; wave < 2; wave++)
                {
                    float cyc = ((elapsed * 1.15f + wave * 0.5f) % 1.0f);
                    float r = (4f + cyc * 24f) * s;
                    float a = (1f - cyc) * (1f - cyc) * overallFade * opacity * 0.9f;
                    fg.Ring(px, py, r, r + 2.0f * s, 24, ping.Color.R, ping.Color.G, ping.Color.B, a);
                }
                fg.Disc(px, py, 3.2f * s, 12, ping.Color.R, ping.Color.G, ping.Color.B, overallFade * opacity);
            }

            // 12. Party & associate markers (always visible above fog, vanilla parity!)
            for (int i = 0; i < snap.Party.Count; i++)
            {
                PartyMarker pm = snap.Party[i];
                xf.WorldToScreen(pm.Wx, pm.Wy, out float px, out float py);
                bool hot = hovered.Kind == MapHitKind.PartyMember && hovered.Index == i;
                float r = (hot ? 6.0f : 4.8f) * s;
                fg.Disc(px, py, r + 1.2f * s, 16, 0.05f, 0.06f, 0.08f, opacity * 0.95f);
                if (pm.IsOwnAssociate)
                    fg.Disc(px, py, r, 16, 0.25f, 0.86f, 0.42f, opacity); // Green: own associate (CTL_MAP_PIN_GRN)
                else
                    fg.Disc(px, py, r, 16, 0.92f, 0.28f, 0.28f, opacity); // Red: party member (CTL_MAP_PIN_RED)
                fg.Disc(px, py, r * 0.35f, 10, 1f, 0.96f, 0.92f, opacity * 0.85f);
            }

            // 13. Player marker (optional adaptive camera view cone on regular map + crisp directional arrow on top)
            {
                xf.WorldToScreen(snap.PlayerX, snap.PlayerY, out float px, out float py);
                if (!isMinimap && showCameraCone)
                {
                    // Camera view-cone wedge (angle 0 = right, -PI/2 = Up/North on y-down screen)
                    float coneScreenAng = -MathF.PI * 0.5f + snap.CameraConeRad + xf.RotRad;
                    float coneR = Math.Clamp(12f * xf.PxPerMeter, 28f * s, 54f * s);
                    AdaptiveConeStyle coneStyle = MapTileTone.AdaptiveCone(
                        model.ConeBgR, model.ConeBgG, model.ConeBgB, model.ConeBgLuma, model.ConeDarkMode);
                    DrawCameraCone(fg, px, py, coneR, coneScreenAng, 0.54f, in coneStyle, s, opacity);
                }

                // Player directional chevron arrow
                float ang = snap.PlayerFacingRad + xf.RotRad;
                DrawDirectionalArrow(fg, px, py, (isMinimap ? 7.8f : 7.2f) * s, ang, opacity);
            }

            // 13. Minimap off-screen edge indicators (party and edge=true server markers)
            if (isMinimap && showEdgeIndicators)
            {
                float ecx = isCircle ? circleCx : vx + vw * 0.5f;
                float ecy = isCircle ? circleCy : vy + vh * 0.5f;
                float ehw = isCircle ? circleR : vw * 0.5f;
                float ehh = isCircle ? circleR : vh * 0.5f;
                float inset = 7f * s;

                for (int i = 0; i < snap.Party.Count; i++)
                {
                    PartyMarker pm = snap.Party[i];
                    xf.WorldToScreen(pm.Wx, pm.Wy, out float sx, out float sy);
                    var ind = RustHost.MapEdgeIndicator(sx, sy, ecx, ecy, ehw, ehh, isCircle, inset);
                    if (ind.Clamped != 0)
                    {
                        float r = pm.IsOwnAssociate ? 0.28f : 0.95f;
                        float g = pm.IsOwnAssociate ? 0.88f : 0.30f;
                        float b = pm.IsOwnAssociate ? 0.45f : 0.30f;
                        DrawRimPip(fg, ind.X, ind.Y, ind.Angle, 5.2f * s, r, g, b, opacity);
                    }
                }

                for (int i = 0; i < model.AreaMarkers.Count; i++)
                {
                    ServerMapMarker m = model.AreaMarkers[i];
                    if (!m.Edge) continue;
                    if (!m.Reveal && !snap.IsTileExplored(m.Wx, m.Wy)) continue;
                    xf.WorldToScreen(m.Wx, m.Wy, out float sx, out float sy);
                    var ind = RustHost.MapEdgeIndicator(sx, sy, ecx, ecy, ehw, ehh, isCircle, inset);
                    if (ind.Clamped != 0)
                        DrawRimPip(fg, ind.X, ind.Y, ind.Angle, 5.2f * s, m.Color.R, m.Color.G, m.Color.B, m.Color.A * opacity);
                }
            }

            if (fg.VertexCount > 0)
                TextRig.DrawBatch(fg.AsSpan(), fg.VertexCount, 1f, 0f, 0f, !isCircle, clipX, clipY, clipW, clipH);

            // Custom server marker icon sprites (drawn over vector halos)
            for (int i = 0; i < _markerIcons.Count; i++)
            {
                var ic = _markerIcons[i];
                TextRig.DrawIconTid(ic.Tid, ic.X, ic.Y, ic.Size, ic.Size, ic.Alpha, 1f, 0f, !isCircle, clipX, clipY, clipW, clipH);
            }
        }
        finally
        {
            if (isCircle)
                TextRig.UnclipCircle();
        }
    }

    /// <summary>Draw a themed "No Map Data" placeholder when the server declined map display
    /// (via <c>DisableGuiPanel(2)</c>) or area tile data is unavailable.</summary>
    public void DrawNoData(
        VertexBatch bg,
        GlyphAtlas small,
        float vx, float vy, float vw, float vh,
        bool isCircle,
        float circleCx, float circleCy, float circleR,
        float opacity,
        string message = "No Map Data")
    {
        if (opacity <= 0.01f || vw <= 4f || vh <= 4f) return;

        float s = Metrics.Scale;
        int clipX = (int)MathF.Floor(vx);
        int clipY = (int)MathF.Floor(vy);
        int clipW = Math.Max(1, (int)MathF.Ceiling(vw));
        int clipH = Math.Max(1, (int)MathF.Ceiling(vh));

        if (isCircle)
            TextRig.CircleClip(circleCx, circleCy, circleR);

        try
        {
            bg.Clear();
            var fog = C(ListBg, opacity);
            if (isCircle)
                bg.Disc(circleCx, circleCy, circleR + 2f, 48, fog.r, fog.g, fog.b, fog.a);
            else
                bg.Rect(vx, vy, vx + vw, vy + vh, fog.r, fog.g, fog.b, fog.a);

            float cx = isCircle ? circleCx : vx + vw * 0.5f;
            float cy = isCircle ? circleCy : vy + vh * 0.5f;

            // Subtle crossed-compass emblem above the label
            float emY = cy - 11f * s;
            float emR = 11f * s;
            var ringCol = C(Border, opacity * 0.55f);
            bg.Ring(cx, emY, emR - 1.4f * s, emR, 28, ringCol.r, ringCol.g, ringCol.b, ringCol.a);
            var slashCol = C(Tx3, opacity * 0.72f);
            float d = emR * 0.68f;
            bg.Line(cx - d, emY - d, cx + d, emY + d, 1.5f * s, slashCol.r, slashCol.g, slashCol.b, slashCol.a);

            float tw = UiText.Measure(small, message);
            float textBase = cy + 6f * s + small.Ascent;
            UiText.Draw(bg, small, message, cx - tw * 0.5f, textBase, Tx2, vx + vw - 6f * s, opacity);

            if (bg.VertexCount > 0)
                TextRig.DrawBatch(bg.AsSpan(), bg.VertexCount, 1f, 0f, 0f, !isCircle, clipX, clipY, clipW, clipH);
        }
        finally
        {
            if (isCircle)
                TextRig.UnclipCircle();
        }
    }

    private void DrawTilesAndOverlay(
        MapModel model,
        in MapViewTransform xf,
        float opacity,
        bool isCircle,
        int clipX, int clipY, int clipW, int clipH)
    {
        MapSnapshot snap = model.Snap;
        int tw = snap.TileW, th = snap.TileH;
        int total = tw * th;

        // Check if a custom illustrated server overlay replaces or layers over tiles.
        ServerMapOverlay? ov = model.ActiveOverlay;
        int ovTid = (ov != null && !string.IsNullOrEmpty(ov.ResRef)) ? TextRig.ResolveTextureTid(ov.ResRef) : 0;

        if (ovTid != 0 && ov != null && !ov.Fog)
        {
            // Full unmasked custom illustrated map over area world bounds (0..AreaWidthM, 0..AreaHeightM).
            _overlayBatch ??= new VertexBatch(0f, 0f);
            _overlayBatch.Clear();
            xf.WorldToScreen(0f, snap.AreaHeightM, out float x0, out float y0);
            xf.WorldToScreen(snap.AreaWidthM, snap.AreaHeightM, out float x1, out float y1);
            xf.WorldToScreen(snap.AreaWidthM, 0f, out float x2, out float y2);
            xf.WorldToScreen(0f, 0f, out float x3, out float y3);
            _overlayBatch.TexQuad4(x0, y0, 0f, 1f, x1, y1, 1f, 1f, x2, y2, 1f, 0f, x3, y3, 0f, 0f, 1f, 1f, 1f, ov.Alpha * opacity);
            TextRig.DrawSkin(ovTid, _overlayBatch.AsSpan(), _overlayBatch.VertexCount, 1f, !isCircle, clipX, clipY, clipW, clipH);
            return;
        }

        if (ovTid != 0 && ov != null && ov.Fog)
        {
            // Fog-masked custom illustrated map: reveals tile-by-tile using the exact discovery animation!
            _overlayBatch ??= new VertexBatch(0f, 0f);
            _overlayBatch.Clear();
            float invW = 1f / tw, invH = 1f / th;
            for (int idx = 0; idx < total; idx++)
            {
                CxMapTileVisual vis = model.TileVisuals[idx];
                if (vis.Visible == 0 || vis.Alpha <= 0.004f) continue;
                int tx = idx % tw, ty = idx / tw;
                TileCorners(in xf, tx, ty, vis.Scale, out float x0, out float y0, out float x1, out float y1, out float x2, out float y2, out float x3, out float y3);
                float u0 = tx * invW, u1 = (tx + 1) * invW;
                float vBot = ty * invH, vTop = (ty + 1) * invH;
                _overlayBatch.TexQuad4(x0, y0, u0, vTop, x1, y1, u1, vTop, x2, y2, u1, vBot, x3, y3, u0, vBot, 1f, 1f, 1f, vis.Alpha * ov.Alpha * opacity);
            }
            if (_overlayBatch.VertexCount > 0)
                TextRig.DrawSkin(ovTid, _overlayBatch.AsSpan(), _overlayBatch.VertexCount, 1f, !isCircle, clipX, clipY, clipW, clipH);
            return;
        }

        // Standard NWN tileset minimap tiles: batch by distinct resolved tid (seam-free lattice corners!).
        // Unbounded per-tid bucket table handles rich custom tilesets with >128 distinct minimap textures.
        _tidToBucket.Clear();
        _bucketTids.Clear();
        for (int idx = 0; idx < total; idx++)
        {
            CxMapTileVisual vis = model.TileVisuals[idx];
            if (vis.Visible == 0 || vis.Alpha <= 0.004f) continue;
            short iconIdx = snap.TileIconIdx[idx];
            if (iconIdx < 0 || iconIdx >= snap.UniqueIcons.Count) continue;
            int tid = snap.UniqueIconTids[iconIdx];
            if (tid == 0) continue;

            if (!_tidToBucket.TryGetValue(tid, out int bIdx))
            {
                bIdx = _bucketTids.Count;
                _tidToBucket[tid] = bIdx;
                _bucketTids.Add(tid);
                while (_tileBuckets.Count <= bIdx)
                    _tileBuckets.Add(new VertexBatch(0f, 0f));
                _tileBuckets[bIdx].Clear();
            }

            int tx = idx % tw, ty = idx / tw;
            TileCorners(in xf, tx, ty, vis.Scale, out float x0, out float y0, out float x1, out float y1, out float x2, out float y2, out float x3, out float y3);
            CxMapTileUvs uv = model.TileUvs[snap.TileOrient[idx] & 3];
            _tileBuckets[bIdx].TexQuad4(
                x0, y0, uv.U0, uv.V0,
                x1, y1, uv.U1, uv.V1,
                x2, y2, uv.U2, uv.V2,
                x3, y3, uv.U3, uv.V3,
                1f, 1f, 1f, vis.Alpha * opacity);
        }

        int bucketCount = _bucketTids.Count;
        for (int k = 0; k < bucketCount; k++)
        {
            VertexBatch tb = _tileBuckets[k];
            if (tb.VertexCount > 0)
                TextRig.DrawSkin(_bucketTids[k], tb.AsSpan(), tb.VertexCount, 1f, !isCircle, clipX, clipY, clipW, clipH);
        }
    }

    /// <summary>Compute a tile's four screen corners (TL, TR, BR, BL) from exact shared lattice coordinates
    /// so adjacent steady tiles share bitwise-identical vertices with zero seams.</summary>
    private static void TileCorners(
        in MapViewTransform xf, int tx, int ty, float scale,
        out float x0, out float y0, out float x1, out float y1, out float x2, out float y2, out float x3, out float y3)
    {
        float wx0 = tx * 10f, wx1 = (tx + 1) * 10f;
        float wy0 = ty * 10f, wy1 = (ty + 1) * 10f;
        xf.WorldToScreen(wx0, wy1, out x0, out y0); // TL
        xf.WorldToScreen(wx1, wy1, out x1, out y1); // TR
        xf.WorldToScreen(wx1, wy0, out x2, out y2); // BR
        xf.WorldToScreen(wx0, wy0, out x3, out y3); // BL

        if (MathF.Abs(scale - 1f) > 1e-4f)
        {
            float cx = (x0 + x1 + x2 + x3) * 0.25f;
            float cy = (y0 + y1 + y2 + y3) * 0.25f;
            x0 = cx + (x0 - cx) * scale; y0 = cy + (y0 - cy) * scale;
            x1 = cx + (x1 - cx) * scale; y1 = cy + (y1 - cy) * scale;
            x2 = cx + (x2 - cx) * scale; y2 = cy + (y2 - cy) * scale;
            x3 = cx + (x3 - cx) * scale; y3 = cy + (y3 - cy) * scale;
        }
    }

    /// <summary>Hit-test markers, pins, party members, and transitions at screen point (<paramref name="mx"/>, <paramref name="my"/>),
    /// rejecting items clipped outside the visible viewport.</summary>
    public static MapHit HitTest(
        MapModel model, in MapViewTransform xf, float mx, float my,
        float vx, float vy, float vw, float vh,
        bool isCircle = false, float circleCx = 0f, float circleCy = 0f, float circleR = 0f)
    {
        MapSnapshot snap = model.Snap;
        if (!snap.Valid) return default;
        bool InClip(float sx, float sy)
        {
            if (isCircle)
            {
                float cdx = sx - circleCx, cdy = sy - circleCy;
                return cdx * cdx + cdy * cdy <= circleR * circleR;
            }
            return sx >= vx && sx <= vx + vw && sy >= vy && sy <= vy + vh;
        }
        if (!InClip(mx, my)) return default;

        float hitR = 10f * Metrics.Scale;
        float bestD2 = hitR * hitR;
        MapHit best = default;

        // Priority: Player pins -> Server markers -> Area pins -> Party -> Transitions
        for (int i = 0; i < snap.Pins.Count; i++)
        {
            MapPinEntry p = snap.Pins[i];
            if (!p.IsPlayer) continue;
            xf.WorldToScreen(p.Wx, p.Wy, out float sx, out float sy);
            if (!InClip(sx, sy)) continue;
            float d2 = (mx - sx) * (mx - sx) + (my - sy) * (my - sy);
            if (d2 <= bestD2)
            {
                bestD2 = d2;
                best = new MapHit
                {
                    Kind = MapHitKind.PlayerPin, Index = i, Id = p.PinId,
                    Wx = p.Wx, Wy = p.Wy, Wz = p.Wz,
                    Title = p.TitleLine, Detail = p.DisplayNote,
                };
            }
        }
        if (best.Kind != MapHitKind.None) return best;

        for (int i = 0; i < model.AreaMarkers.Count; i++)
        {
            ServerMapMarker m = model.AreaMarkers[i];
            if (!m.Reveal && !snap.IsTileExplored(m.Wx, m.Wy)) continue;
            xf.WorldToScreen(m.Wx, m.Wy, out float sx, out float sy);
            if (!InClip(sx, sy)) continue;
            float d2 = (mx - sx) * (mx - sx) + (my - sy) * (my - sy);
            if (d2 <= bestD2)
            {
                bestD2 = d2;
                best = new MapHit
                {
                    Kind = MapHitKind.ServerMarker, Index = i, MarkerId = m.Id,
                    Wx = m.Wx, Wy = m.Wy, Wz = snap.PlayerZ,
                    Title = m.Label, Detail = m.Note, Clickable = m.Clickable,
                };
            }
        }
        if (best.Kind != MapHitKind.None) return best;

        for (int i = 0; i < snap.Pins.Count; i++)
        {
            MapPinEntry p = snap.Pins[i];
            if (p.IsPlayer || !snap.IsTileExplored(p.Wx, p.Wy)) continue;
            xf.WorldToScreen(p.Wx, p.Wy, out float sx, out float sy);
            if (!InClip(sx, sy)) continue;
            float d2 = (mx - sx) * (mx - sx) + (my - sy) * (my - sy);
            if (d2 <= bestD2)
            {
                bestD2 = d2;
                best = new MapHit
                {
                    Kind = MapHitKind.AreaPin, Index = i, Id = p.PinId,
                    Wx = p.Wx, Wy = p.Wy, Wz = p.Wz,
                    Title = p.TitleLine, Detail = p.DisplayNote,
                };
            }
        }
        if (best.Kind != MapHitKind.None) return best;

        for (int i = 0; i < snap.Party.Count; i++)
        {
            PartyMarker pm = snap.Party[i];
            xf.WorldToScreen(pm.Wx, pm.Wy, out float sx, out float sy);
            if (!InClip(sx, sy)) continue;
            float d2 = (mx - sx) * (mx - sx) + (my - sy) * (my - sy);
            if (d2 <= bestD2)
            {
                bestD2 = d2;
                string detail = pm.MaxHp > 0
                    ? $"{pm.Name} ({pm.Hp}/{pm.MaxHp} HP)"
                    : pm.Name;
                best = new MapHit
                {
                    Kind = MapHitKind.PartyMember, Index = i, Id = pm.ObjectId,
                    Wx = pm.Wx, Wy = pm.Wy, Wz = pm.Wz,
                    Title = pm.Name, Detail = detail,
                };
            }
        }
        if (best.Kind != MapHitKind.None) return best;

        if (MapKnobs.Transitions.V)
        {
            for (int i = 0; i < snap.Transitions.Count; i++)
            {
                TransitionMarker tr = snap.Transitions[i];
                xf.WorldToScreen(tr.Wx, tr.Wy, out float sx, out float sy);
                if (!InClip(sx, sy)) continue;
                float d2 = (mx - sx) * (mx - sx) + (my - sy) * (my - sy);
                if (d2 <= bestD2)
                {
                    bestD2 = d2;
                    best = new MapHit
                    {
                        Kind = MapHitKind.Transition, Index = i, Id = tr.ObjectId,
                        Wx = tr.Wx, Wy = tr.Wy, Wz = snap.PlayerZ,
                        Title = tr.Name, Detail = tr.IsDoor ? "Area Transition (Door)" : "Area Transition",
                    };
                }
            }
        }
        return best;
    }

    // ---- vector symbol helpers ----

    /// <summary>Adaptive dual-contrast camera FOV cone: opposite-polarity soft backing + luminance/hue-adapted
    /// radial wedge + crisp dual-stroke FOV boundary rays and delicate outer sweep arc.</summary>
    private static void DrawCameraCone(
        VertexBatch b, float cx, float cy, float radius, float centerAng, float halfAng,
        in AdaptiveConeStyle st, float scale, float opacity)
    {
        float a0 = centerAng - halfAng;
        float a1 = centerAng + halfAng;
        // 1. Soft opposite-polarity contrast backing lifts the cone cleanly off speckled terrain
        b.Wedge(cx, cy, radius + 2.2f * scale, a0 - 0.035f, a1 + 0.035f, 16,
                st.ContrastR, st.ContrastG, st.ContrastB,
                opacity * st.BackAlpha, 0f);
        // 2. Luminance- and hue-adapted main FOV wedge
        b.Wedge(cx, cy, radius, a0, a1, 16,
                st.FillR, st.FillG, st.FillB,
                opacity * st.InnerAlpha, opacity * st.OuterAlpha);
        // 3. Dual-stroke FOV boundary rays (contrast backing underneath, crisp adaptive stroke on top)
        float rStart = 5.5f * scale;
        float c0 = MathF.Cos(a0), s0 = MathF.Sin(a0);
        float c1 = MathF.Cos(a1), s1 = MathF.Sin(a1);
        float outW = 2.4f * scale, inW = 1.25f * scale;
        b.Line(cx + c0 * rStart, cy + s0 * rStart, cx + c0 * radius, cy + s0 * radius, outW,
               st.ContrastR, st.ContrastG, st.ContrastB, opacity * st.RayOuterAlpha);
        b.Line(cx + c1 * rStart, cy + s1 * rStart, cx + c1 * radius, cy + s1 * radius, outW,
               st.ContrastR, st.ContrastG, st.ContrastB, opacity * st.RayOuterAlpha);
        b.Line(cx + c0 * rStart, cy + s0 * rStart, cx + c0 * radius, cy + s0 * radius, inW,
               st.FillR, st.FillG, st.FillB, opacity * st.RayInnerAlpha);
        b.Line(cx + c1 * rStart, cy + s1 * rStart, cx + c1 * radius, cy + s1 * radius, inW,
               st.FillR, st.FillG, st.FillB, opacity * st.RayInnerAlpha);
        // 4. Subtle forward arc closing the FOV frustum cleanly
        const int arcSegs = 12;
        float step = (a1 - a0) / arcSegs;
        float px = cx + c0 * radius, py = cy + s0 * radius;
        float arcOutA = opacity * st.RayOuterAlpha * 0.55f;
        float arcInA = opacity * st.RayInnerAlpha * 0.62f;
        for (int i = 1; i <= arcSegs; i++)
        {
            float ang = a0 + step * i;
            float nx = cx + MathF.Cos(ang) * radius;
            float ny = cy + MathF.Sin(ang) * radius;
            b.Line(px, py, nx, ny, 2.0f * scale, st.ContrastR, st.ContrastG, st.ContrastB, arcOutA);
            b.Line(px, py, nx, ny, 1.05f * scale, st.FillR, st.FillG, st.FillB, arcInA);
            px = nx; py = ny;
        }
    }

    private static void DrawDirectionalArrow(VertexBatch b, float cx, float cy, float size, float cwFromUpRad, float alpha)
    {
        float s = MathF.Sin(cwFromUpRad), c = MathF.Cos(cwFromUpRad);
        // Local y-down arrow pointing UP (0, -size)
        void Rot(float lx, float ly, out float rx, out float ry)
        {
            rx = cx + lx * c - ly * s;
            ry = cy + lx * s + ly * c;
        }
        // Dark border outline chevron
        float os = size + 1.8f;
        Rot(0f, -os, out float ox0, out float oy0);
        Rot(os * 0.72f, os * 0.75f, out float ox1, out float oy1);
        Rot(0f, os * 0.34f, out float ox2, out float oy2);
        Rot(-os * 0.72f, os * 0.75f, out float ox3, out float oy3);
        b.Tri(ox0, oy0, ox1, oy1, ox2, oy2, 0.05f, 0.06f, 0.09f, alpha * 0.96f);
        b.Tri(ox0, oy0, ox2, oy2, ox3, oy3, 0.05f, 0.06f, 0.09f, alpha * 0.96f);

        // Bright gold/ivory filled chevron (left/right facets subtly shaded for depth)
        Rot(0f, -size, out float fx0, out float fy0);
        Rot(size * 0.66f, size * 0.66f, out float fx1, out float fy1);
        Rot(0f, size * 0.24f, out float fx2, out float fy2);
        Rot(-size * 0.66f, size * 0.66f, out float fx3, out float fy3);
        b.Tri(fx0, fy0, fx1, fy1, fx2, fy2, 0.96f, 0.80f, 0.32f, alpha);
        b.Tri(fx0, fy0, fx2, fy2, fx3, fy3, 1.00f, 0.94f, 0.64f, alpha);
    }

    private static void DrawRimPip(VertexBatch b, float x, float y, float outAngleRad, float size, float r, float g, float bl, float a)
    {
        float c = MathF.Cos(outAngleRad), s = MathF.Sin(outAngleRad);
        float tx = x + c * size, ty = y + s * size;
        float bx = x - c * size * 0.65f, by = y - s * size * 0.65f;
        float px = -s * size * 0.65f, py = c * size * 0.65f;
        // Shadow
        b.Tri(tx + c * 1.2f, ty + s * 1.2f, bx + px * 1.25f, by + py * 1.25f, bx - px * 1.25f, by - py * 1.25f, 0.04f, 0.05f, 0.08f, a * 0.9f);
        // Colored pip
        b.Tri(tx, ty, bx + px, by + py, bx - px, by - py, r, g, bl, a);
    }

    private static void DrawMarkerShape(VertexBatch b, float cx, float cy, float r, MapMarkerShape shape, float cr, float cg, float cb, float ca)
    {
        float or = r + 1.3f;
        switch (shape)
        {
            case MapMarkerShape.Circle:
                b.Disc(cx, cy, or, 16, 0.05f, 0.06f, 0.09f, ca * 0.92f);
                b.Disc(cx, cy, r, 16, cr, cg, cb, ca);
                break;
            case MapMarkerShape.Triangle:
                b.Tri(cx, cy - or, cx + or * 0.95f, cy + or * 0.8f, cx - or * 0.95f, cy + or * 0.8f, 0.05f, 0.06f, 0.09f, ca * 0.92f);
                b.Tri(cx, cy - r, cx + r * 0.86f, cy + r * 0.72f, cx - r * 0.86f, cy + r * 0.72f, cr, cg, cb, ca);
                break;
            case MapMarkerShape.Star:
                b.Diamond(cx, cy, or * 1.05f, or * 1.05f, 0.05f, 0.06f, 0.09f, ca * 0.92f);
                b.Diamond(cx, cy, r * 0.45f, r * 1.15f, cr, cg, cb, ca);
                b.Diamond(cx, cy, r * 1.15f, r * 0.45f, cr, cg, cb, ca);
                break;
            case MapMarkerShape.Flag:
                b.Line(cx - r * 0.45f, cy - or, cx - r * 0.45f, cy + or, 2.0f, 0.05f, 0.06f, 0.09f, ca);
                b.Tri(cx - r * 0.35f, cy - r, cx + r, cy - r * 0.4f, cx - r * 0.35f, cy + r * 0.25f, cr, cg, cb, ca);
                b.Line(cx - r * 0.45f, cy - r, cx - r * 0.45f, cy + r, 1.3f, 0.95f, 0.95f, 0.95f, ca);
                break;
            case MapMarkerShape.Skull:
                b.Disc(cx, cy - r * 0.1f, or, 16, 0.05f, 0.05f, 0.08f, ca * 0.95f);
                b.Disc(cx, cy - r * 0.15f, r * 0.88f, 16, cr, cg, cb, ca);
                b.Rect(cx - r * 0.45f, cy + r * 0.25f, cx + r * 0.45f, cy + r * 0.82f, cr, cg, cb, ca);
                b.Disc(cx - r * 0.32f, cy - r * 0.15f, r * 0.22f, 8, 0.06f, 0.06f, 0.08f, ca);
                b.Disc(cx + r * 0.32f, cy - r * 0.15f, r * 0.22f, 8, 0.06f, 0.06f, 0.08f, ca);
                break;
            default: // Diamond
                b.Diamond(cx, cy, or, or, 0.05f, 0.06f, 0.09f, ca * 0.92f);
                b.Diamond(cx, cy, r, r, cr, cg, cb, ca);
                break;
        }
    }
}
