using System;
using System.Collections.Generic;
using CX.Framework;

namespace CX.Services.Map;

/// <summary>Off-device self-check suite for CX Map knobs, server policy, model transforms,
/// Rust tile discovery wavefront choreography, disabled panel tracking, and multiline pin editor.</summary>
internal static class MapSelfCheck
{
    internal static void Run(ExtenderLog log)
    {
        var check = new Checker(log, "MapSelfCheck");

        // 1. Knobs bind with expected defaults and server-hold policies (DisableOnly vs AllowServer)
        check.Expect(KnobGroup.Find("map.enabled") == MapKnobs.Enabled && !MapKnobs.Enabled.Default,
                     "map.enabled ships off by default");
        check.Expect(MapKnobs.Enabled.ServerHold == ServerHoldPolicy.Allow,
                     "map.enabled is server-holdable");
        check.Expect(MapKnobs.Minimap.Default && MapKnobs.Minimap.ServerHold == ServerHoldPolicy.DisableOnly,
                     "map.minimap defaults on and is DisableOnly for servers");
        check.Expect(MapKnobs.Coords.ServerHold == ServerHoldPolicy.DisableOnly
                     && MapKnobs.Transitions.ServerHold == ServerHoldPolicy.DisableOnly
                     && MapKnobs.Trail.ServerHold == ServerHoldPolicy.DisableOnly
                     && MapKnobs.ClickWalk.ServerHold == ServerHoldPolicy.DisableOnly,
                     "gameplay-assist knobs (coords/transitions/trail/clickwalk) are server DisableOnly");
        check.Expect(MapKnobs.Shape.Default == MapKnobs.ShapeCircle && MapKnobs.Anim.Default == MapKnobs.AnimWave
                     && MapKnobs.LabelPos.Default == MapKnobs.LabelBelow && MapKnobs.LabelPos.ServerHold == ServerHoldPolicy.Allow,
                     "minimap defaults to circle shape, label below, and wavefront animation");

        // 2. MapPolicy: markers, overlays, pings, refusals, session clear
        MapPolicy.ClearAll();
        check.Expect(MapPolicy.SetMarker("boss1", "{\"area\":\"ar_crypt\",\"x\":42.5,\"y\":18.0,\"label\":\"Lich\",\"shape\":\"skull\",\"color\":\"#FF3344\",\"radius\":15,\"pulse\":true,\"clickable\":true}"),
                     "valid JSON marker parses cleanly");
        check.Expect(!MapPolicy.SetMarker("bad1", "{\"x\":10}"),
                     "marker missing y is refused");
        check.Expect(!MapPolicy.SetMarker("bad2", "not-json"),
                     "malformed marker JSON is refused");

        var list = new List<ServerMapMarker>();
        MapPolicy.CopyMarkersForArea("ar_crypt", list);
        check.Expect(list.Count == 1 && list[0].Id == "boss1" && list[0].Shape == MapMarkerShape.Skull
                     && list[0].Radius == 15f && list[0].Pulse && list[0].Clickable,
                     "marker lookup matches area resref with parsed fields");
        MapPolicy.CopyMarkersForArea("other_area", list);
        check.Expect(list.Count == 0, "area-scoped marker does not leak into other areas");

        check.Expect(MapPolicy.SetOverlay(".ar_crypt", "{\"resref\":\"map_crypt_art\",\"alpha\":0.85,\"fog\":true}"),
                     "JSON area overlay parses cleanly");
        ServerMapOverlay? ov = MapPolicy.FindOverlayForArea("ar_crypt");
        check.Expect(ov != null && ov.ResRef == "map_crypt_art" && MathF.Abs(ov.Alpha - 0.85f) < 1e-4f && ov.Fog,
                     "area overlay resolves for matching area");
        check.Expect(MapPolicy.FindOverlayForArea("other_area") == null,
                     "area overlay does not apply to unmatched area");

        check.Expect(MapPolicy.SetPing("", "{\"area\":\"ar_crypt\",\"x\":20,\"y\":30,\"label\":\"Regroup\",\"duration\":5}"),
                     "valid ping JSON parses cleanly");
        var pings = new List<MapPing>();
        MapPolicy.CopyActivePings("ar_crypt", (double)System.Diagnostics.Stopwatch.GetTimestamp() / System.Diagnostics.Stopwatch.Frequency, pings);
        check.Expect(pings.Count == 1 && pings[0].Label == "Regroup", "active ping appears for target area");

        MapPolicy.ClearAll();
        MapPolicy.CopyMarkersForArea("ar_crypt", list);
        check.Expect(list.Count == 0 && MapPolicy.FindOverlayForArea("ar_crypt") == null,
                     "session clear wipes all server map markers and overlays");

        // 2b. End-to-end ServerPolicy dispatch & DisableOnly enforcement
        int applied = ServerPolicy.Apply("map.minimap=0\nmap.marker.q1={\"area\":\"ar_town\",\"x\":10,\"y\":20,\"label\":\"Inn\"}\n");
        check.Expect(applied == 2 && !MapKnobs.Minimap.V, "ServerPolicy holds map.minimap off and routes marker prefix");
        check.Expect(!ServerPolicy.Set("map.minimap", "1"), "ServerPolicy refuses to force map.minimap on (DisableOnly)");
        MapPolicy.CopyMarkersForArea("ar_town", list);
        check.Expect(list.Count == 1 && list[0].Label == "Inn", "ServerPolicy.Apply populates MapPolicy marker");
        ServerPolicy.Clear();
        check.Expect(MapKnobs.Minimap.V, "ServerPolicy.Clear releases map.minimap back to player default");

        // 2c. Wire-format UiEvent emission via ServerPolicy.Send hook
        var emitted = new List<string>();
        var prevSend = ServerPolicy.Send;
        try
        {
            ServerPolicy.Send = (minor, ev) => { if (minor == ServerPolicy.EventMinor) emitted.Add(ev); };
            ServerPolicy.Set("map.click.route", "server");
            check.Expect(MapPolicy.EmitClick("ar_crypt", 12.5f, 34.25f) && emitted.Count == 1
                         && emitted[0] == "map;click;ar_crypt;12.50;34.25",
                         "MapPolicy.EmitClick emits exact map;click wire string");
            check.Expect(MapPolicy.EmitMarkerClick("boss1") && emitted.Count == 2
                         && emitted[1] == "map;marker;boss1",
                         "MapPolicy.EmitMarkerClick emits exact map;marker wire string");
            MapPolicy.EmitPing("ar_crypt", 10f, 20f);
            check.Expect(emitted.Count == 3 && emitted[2] == "map;ping;ar_crypt;10.00;20.00",
                         "MapPolicy.EmitPing emits exact map;ping wire string");
        }
        finally
        {
            ServerPolicy.Send = prevSend;
            ServerPolicy.Clear();
            MapPolicy.ClearAll();
        }

        // 3. MapViewTransform roundtrip (North-Up and rotated minimap)
        foreach (float rot in new[] { 0f, MathF.PI * 0.5f, -MathF.PI * 0.5f, 1.15f })
        {
            var xf = new MapViewTransform(35f, 48f, 200f, 150f, 3.5f, rot);
            xf.WorldToScreen(52.3f, 21.7f, out float sx, out float sy);
            xf.ScreenToWorld(sx, sy, out float rx, out float ry);
            check.Expect(MathF.Abs(rx - 52.3f) < 1e-3f && MathF.Abs(ry - 21.7f) < 1e-3f,
                         $"MapViewTransform roundtrip matches at rot={rot:F2}");
        }

        // 4. Disabled panel tracking (global vs area-specific + CGuiInGame reset)
        var model = new MapModel();
        model.EnsureNativeHandles();
        IntPtr guiA = new(4096);
        IntPtr guiB = new(8192);
        model.SetPanelDisabled(guiA, 101u, true);
        check.Expect(model.IsMapDisabled(101u) && !model.IsMapDisabled(102u),
                     "area-specific DisableGuiPanel disables only target area");
        model.SetPanelDisabled(guiA, MapSnapshot.ObjectInvalid, true);
        check.Expect(model.IsMapDisabled(102u), "global DisableGuiPanel disables all areas");
        model.SetPanelDisabled(guiA, MapSnapshot.ObjectInvalid, false);
        check.Expect(!model.IsMapDisabled(102u) && model.IsMapDisabled(101u),
                     "clearing global disable preserves area-specific disable");
        model.SyncGuiInstance(guiB);
        check.Expect(!model.IsMapDisabled(101u), "new CGuiInGame instance clears prior session's disabled set");

        // 5. Rust ExploreAnimator wavefront & graceful disabled-state recovery via MapModel
        model.Snap.Valid = true;
        model.Snap.HasTileData = true;
        model.Snap.AreaId = 55;
        model.Snap.TileW = 6;
        model.Snap.TileH = 6;
        model.Snap.PlayerX = 15f;
        model.Snap.PlayerY = 15f;
        Array.Clear(model.Snap.ExploredBits, 0, 36);
        model.Tick(1.0); // establish unexplored baseline
        check.Expect(model.ActiveAnimCount == 0 && !model.IsMapUnavailable, "baseline area entry starts no animations and map is available");

        Array.Fill(model.Snap.ExploredBits, (byte)1, 0, 36); // mass explore all 36 tiles
        model.Tick(2.0);
        model.Tick(2.18);
        check.Expect(model.ActiveAnimCount > 0 && model.WaveRingCount == 1,
                     "mass tile discovery triggers radial wavefront and shockwave ring");
        model.Tick(5.0);
        check.Expect(model.ActiveAnimCount == 0 && model.WaveRingCount == 0
                     && model.TileVisuals[35].Visible == 1 && MathF.Abs(model.TileVisuals[35].Alpha - 1f) < 1e-4f,
                     "wavefront settles cleanly to full opacity");

        // 5b. Server declines map display -> unavailable state -> graceful recovery on re-enable
        model.SetPanelDisabled(guiB, 55u, true);
        model.Tick(6.0);
        check.Expect(model.IsMapUnavailable && model.ActiveAnimCount == 0 && model.WaveRingCount == 0,
                     "disabled area marks map unavailable and halts animations");
        model.SetPanelDisabled(guiB, 55u, false);
        model.Tick(7.0); // re-establishes clean baseline on recovery (no spurious wave on already-explored tiles)
        check.Expect(!model.IsMapUnavailable && model.ActiveAnimCount == 0 && model.WaveRingCount == 0,
                     "re-enabling map recovers cleanly with zero spurious discovery flash");

        // 5c. Minimap default placement is bottom-right, and label-above flips pill above map
        var mm = new MinimapWindow();
        bool savedPlaced = MapKnobs.MmPlaced.V;
        string savedLabel = MapKnobs.LabelPos.V;
        try
        {
            MapKnobs.MmPlaced.V = false;
            MapKnobs.LabelPos.V = MapKnobs.LabelBelow;
            mm.EnsurePlaced(1920, 1080);
            check.Expect(mm.X > 1920f * 0.5f && mm.Y > 1080f * 0.5f,
                         "default minimap placement anchors to bottom-right");
            MapKnobs.LabelPos.V = MapKnobs.LabelAbove;
            mm.EnsurePlaced(1920, 1080);
            check.Expect(mm.LabelAbove && mm.X > 1920f * 0.5f && mm.Y > 1080f * 0.5f,
                         "label-above mode stays cleanly anchored in bottom-right");
        }
        finally
        {
            MapKnobs.MmPlaced.V = savedPlaced;
            MapKnobs.LabelPos.V = savedLabel;
        }

        // 6. PinEditorModal multiline long-text contract (legacy server free-text pin parity)
        model.ReleaseNativeHandles();
        var modal = new PinEditorModal();
        string? savedText = null;
        bool? savedIsEdit = null;
        modal.OnSave = (isEdit, _, _, _, _, text) => { savedIsEdit = isEdit; savedText = text; };
        string bigBio = new string('X', 5000) + "\nLine 2\n" + new string('Y', 3000);
        modal.OpenAdd(12f, 34f, 0f, bigBio);
        check.Expect(modal.Open && modal.Text.Length == bigBio.Length,
                     "PinEditorModal preserves 8KB multiline note verbatim");
        modal.Commit();
        check.Expect(!modal.Open && savedIsEdit == false && savedText == bigBio,
                     "PinEditorModal commits full untruncated multiline text cleanly");

        log.Info(check.Ok ? "MapSelfCheck: passed" : "MapSelfCheck: FAILED");
    }
}
