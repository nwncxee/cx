using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Ui;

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
                     && MapKnobs.Trail.ServerHold == ServerHoldPolicy.DisableOnly
                     && MapKnobs.ClickWalk.ServerHold == ServerHoldPolicy.DisableOnly,
                     "gameplay-assist knobs (coords/trail/clickwalk) are server DisableOnly");
        check.Expect(MapKnobs.Shape.Default == MapKnobs.ShapeCircle && MapKnobs.Anim.Default == MapKnobs.AnimWave
                     && MapKnobs.LabelPos.Default == MapKnobs.LabelBelow && MapKnobs.LabelPos.ServerHold == ServerHoldPolicy.Allow,
                     "minimap defaults to circle shape, label below, and wavefront animation");
        check.Expect(MapKnobs.Clock.Default == MapKnobs.ClockLocal && MapKnobs.Clock.ServerHold == ServerHoldPolicy.Allow
                     && MapKnobs.ParseClock("1") == (true, MapKnobs.ClockLocal)
                     && MapKnobs.ParseClock("0") == (true, MapKnobs.ClockOff)
                     && MapKnobs.ParseClock("server") == (true, MapKnobs.ClockServer)
                     && MapKnobs.ParseClock("module") == (true, MapKnobs.ClockModule),
                     "map.clock defaults to local time, is server-holdable, and parses legacy/named forms");
        check.Expect(KnobGroup.Find("map.cameracone") == MapKnobs.CameraCone
                     && MapKnobs.CameraCone.Default
                     && MapKnobs.CameraCone.Tier == Tier.User
                     && MapKnobs.CameraCone.ServerHold == ServerHoldPolicy.Allow,
                     "map.cameracone defaults on, sits in User tier, and is server-holdable");

        // 2. MapPolicy: markers, overlays, pings, refusals, session clear
        MapPolicy.ClearAll();
        check.Expect(MapPolicy.SetMarker("boss1", "{\"area\":\"ar_crypt\",\"x\":42.5,\"y\":18.0,\"label\":\"Lich\",\"shape\":\"skull\",\"color\":\"#FF3344\",\"radius\":15,\"pulse\":true,\"clickable\":true}"),
                     "valid JSON marker parses cleanly");
        check.Expect(!MapPolicy.SetMarker("bad1", "{\"x\":10}"),
                     "marker missing y is refused");
        check.Expect(!MapPolicy.SetMarker("bad2", "not-json"),
                     "malformed marker JSON is refused");
        check.Expect(!MapPolicy.SetMarker("bad3", "{\"x\":0,\"y\":0,\"label\":\"\\udc00\"}")
                     && !MapPolicy.SetPing("", "{\"x\":0,\"y\":0,\"label\":\"\\udc00\"}")
                     && !MapPolicy.SetOverlay(".ar_x", "{\"resref\":\"\\ud800\"}"),
                     "a lone surrogate escape in a JSON string is refused, not thrown");
        bool nameThrew = false;
        try { MapPolicy.SetMarker("bad4", "{\"\\ud800\":1,\"x\":0,\"y\":0}"); }
        catch (Exception) { nameThrew = true; }
        check.Expect(!nameThrew, "a lone surrogate escape in a JSON property name does not throw out of the handler");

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

        // 2a. Server clock sync (map.time) with zero-polling timescale progression
        check.Expect(MapPolicy.SetTimeAt("", "{\"time\":\"23:50\",\"scale\":60,\"label\":\"IC\"}", 100.0),
                     "valid server time JSON with timescale and label parses cleanly");
        check.Expect(MapPolicy.TryGetServerTime(115.0, out int sh, out int sm, out string stag)
                     && sh == 0 && sm == 5 && stag == "IC",
                     "server clock infers midnight wraparound at 60x timescale without polling");
        check.Expect(MapPolicy.SetTimeAt("", "{\"hour\":12,\"minute\":30,\"scale\":0}", 50.0)
                     && MapPolicy.TryGetServerTime(1050.0, out sh, out sm, out stag) && sh == 12 && sm == 30,
                     "server clock with scale=0 stays frozen");
        check.Expect(MapPolicy.SetTimeAt("", "{\"unix\":1700000000,\"tz\":-300,\"scale\":1}", 200.0)
                     && MapPolicy.TryGetServerTime(200.0, out sh, out sm, out _) && sh == 17 && sm == 13,
                     "server clock unix + timezone offset parses cleanly");
        check.Expect(MapPolicy.SetTimeAt("", "08:15@30", 0.0)
                     && MapPolicy.TryGetServerTime(120.0, out sh, out sm, out _) && sh == 9 && sm == 15,
                     "server clock shorthand HH:MM@scale advances cleanly");
        check.Expect(!MapPolicy.SetTimeAt("", "{\"hour\":25}", 0.0) && !MapPolicy.SetTimeAt("", "12:00@-5", 0.0),
                     "invalid server clock payloads are refused");
        MapPolicy.ClearAll();
        check.Expect(!MapPolicy.TryGetServerTime(200.0, out _, out _, out _),
                     "session clear wipes server clock anchor");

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

        // 4. The server's map switch (global vs area-specific), read from the engine's record, which a new
        //    CGuiInGame starts empty
        var model = new MapModel();
        model.EnsureNativeHandles();
        using (var engineA = new FakeDisabledPanels())
        {
            engineA.Disable(GuiPanel.Minimap, 101u);
            check.Expect(model.IsMapDisabled(101u) && !model.IsMapDisabled(102u),
                         "area-specific DisableGuiPanel disables only target area");
            engineA.Disable(GuiPanel.Minimap);
            check.Expect(model.IsMapDisabled(102u) && model.IsMapDisabled(0u), "global DisableGuiPanel disables all areas");
            engineA.Enable(GuiPanel.Minimap);
            check.Expect(!model.IsMapDisabled(102u) && model.IsMapDisabled(101u),
                         "clearing global disable preserves area-specific disable");
            using (new FakeDisabledPanels())
                check.Expect(!model.IsMapDisabled(101u), "new CGuiInGame instance starts with nothing disabled");
        }
        using var engine = new FakeDisabledPanels();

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
        engine.Disable(GuiPanel.Minimap, 55u);
        model.Tick(6.0);
        check.Expect(model.IsMapUnavailable && model.ActiveAnimCount == 0 && model.WaveRingCount == 0,
                     "disabled area marks map unavailable and halts animations");
        engine.Enable(GuiPanel.Minimap, 55u);
        model.Tick(7.0); // re-establishes clean baseline on recovery (no spurious wave on already-explored tiles)
        check.Expect(!model.IsMapUnavailable && model.ActiveAnimCount == 0 && model.WaveRingCount == 0,
                     "re-enabling map recovers cleanly with zero spurious discovery flash");

        // 5c. Minimap default placement, label-above, inner-corner resize grabber, and edge/neighbour snapping
        var mm = new MinimapWindow();
        bool savedPlaced = MapKnobs.MmPlaced.V;
        bool savedLock = MapKnobs.Lock.V;
        string savedLabel = MapKnobs.LabelPos.V;
        string savedShape = MapKnobs.Shape.V;
        bool savedRotate = MapKnobs.Rotate.V;
        float savedSize = MapKnobs.MinimapSize.V;
        float savedEdge = CX.Ui.WindowSnap.EdgeThresh;
        float savedVpW = CX.Ui.WindowSnap.VpW;
        float savedVpH = CX.Ui.WindowSnap.VpH;
        // A drag gathers no live window: the neighbours are what each step injects.
        CX.Ui.WindowSnap.Inject(Array.Empty<NuiSnapRect>());
        try
        {
            MapKnobs.MmPlaced.V = false;
            MapKnobs.Lock.V = false;
            MapKnobs.MinimapSize.V = 210f;
            MapKnobs.Shape.V = MapKnobs.ShapeCircle;
            MapKnobs.Rotate.V = false;
            MapKnobs.LabelPos.V = MapKnobs.LabelBelow;
            mm.EnsurePlaced(1920, 1080);
            check.Expect(mm.X > 1920f * 0.5f && mm.Y > 1080f * 0.5f && mm.GripLeft && mm.GripTop,
                         "default minimap placement anchors to bottom-right with inner top-left resize grip");
            MapKnobs.LabelPos.V = MapKnobs.LabelAbove;
            mm.EnsurePlaced(1920, 1080);
            check.Expect(mm.LabelAbove && mm.X > 1920f * 0.5f && mm.Y > 1080f * 0.5f,
                         "label-above mode stays cleanly anchored in bottom-right");

            // Resize from inner top-left corner while anchored bottom-right: dragging up-left grows size
            // and keeps the outer bottom-right corner pinned.
            MapKnobs.LabelPos.V = MapKnobs.LabelBelow;
            mm.EnsurePlaced(1920, 1080);
            var origOuter = mm.OuterRect;
            float origOuterRight = origOuter.X + origOuter.W;
            float origOuterBot = origOuter.Y + origOuter.H;
            float origSize = mm.Size;
            float resizedTo = 0f;
            mm.OnResized = sz => resizedTo = sz;
            int gx = (int)MathF.Round(mm.X + 4f);
            int gy = (int)MathF.Round(mm.Y + 4f);
            check.Expect(mm.MouseButton(model, true, 1, gx, gy, 0, 1), "pressing top-left resize grip starts resize");
            mm.MouseMove(model, gx - 50, gy - 50, 1920, 1080, 0, 8.0);
            mm.MouseButton(model, false, 1, gx - 50, gy - 50, 0, 1);
            var resizedOuter = mm.OuterRect;
            check.Expect(mm.Size > origSize + 40f && resizedTo > 240f
                         && MathF.Abs((resizedOuter.X + resizedOuter.W) - origOuterRight) < 1.5f
                         && MathF.Abs((resizedOuter.Y + resizedOuter.H) - origOuterBot) < 1.5f,
                         "dragging inner resize grip grows minimap while keeping outer bottom-right corner pinned");

            // Locked minimap ignores resize grabber
            MapKnobs.MinimapSize.V = 210f;
            mm.EnsurePlaced(1920, 1080);
            MapKnobs.Lock.V = true;
            resizedTo = 0f;
            gx = (int)MathF.Round(mm.X + 4f);
            gy = (int)MathF.Round(mm.Y + 4f);
            mm.MouseButton(model, true, 1, gx, gy, 0, 1);
            mm.MouseMove(model, gx - 60, gy - 60, 1920, 1080, 0, 9.0);
            mm.MouseButton(model, false, 1, gx - 60, gy - 60, 0, 1);
            check.Expect(resizedTo == 0f && MathF.Abs(mm.Size - 210f * CX.Ui.Metrics.Scale) < 1f,
                         "locked minimap refuses resize-grip drag");

            // Drag-move snaps outer visual bounds (including rim micro-buttons & compass badges) to neighbour windows
            MapKnobs.Lock.V = false;
            CX.Ui.WindowSnap.EdgeThresh = 12;
            CX.Ui.WindowSnap.VpW = 1920;
            CX.Ui.WindowSnap.VpH = 1080;
            mm.X = 200f; mm.Y = 300f;
            mm.ComputeGeometry(1920, 1080);
            check.Expect(!mm.GripLeft && !mm.GripTop, "top-left minimap places resize grip in bottom-right");
            var mCircle = mm.OuterMargins(mm.Size);
            check.Expect(mCircle.Left > 0f && mCircle.Right > 0f && mCircle.Top > 0f && mCircle.Bottom == 0f,
                         "circle minimap with label below reserves top & side rim margins and keeps bottom flush");
            CX.Ui.WindowSnap.Inject(new[] { new NuiSnapRect { X = 500f, Y = 300f, W = 200f, H = 200f } });
            int dragX = (int)MathF.Round(mm.X + mm.Size * 0.5f);
            int dragY = (int)MathF.Round(mm.Y + mm.Size * 0.5f);
            mm.MouseButton(model, true, 1, dragX, dragY, 0, 1);
            // Drag so outer right edge is 5 px left of neighbour at x=500 -> outer right snaps flush to 500
            float wantX = 500f - mm.Size - mCircle.Right - 5f;
            int targetMx = (int)MathF.Round(dragX + (wantX - 200f));
            mm.MouseMove(model, targetMx, dragY, 1920, 1080, 0, 10.0);
            mm.MouseButton(model, false, 1, targetMx, dragY, 0, 1);
            var snappedOuter = mm.OuterRect;
            check.Expect(MathF.Abs((snappedOuter.X + snappedOuter.W) - 500f) < 1f
                         && mm.X + mm.Size < 500f - 1f,
                         "minimap drag-move snaps outer rim flush against neighbour window without clipping into it");

            // Drag-move snaps cleanly to viewport edges: top/left/right keep rim controls on-screen, bottom stays flush
            CX.Ui.WindowSnap.Inject(Array.Empty<NuiSnapRect>());
            void DragTo(float destX, float destY, double t)
            {
                mm.ComputeGeometry(1920, 1080);
                int sx0 = (int)MathF.Round(mm.X + mm.Size * 0.5f);
                int sy0 = (int)MathF.Round(mm.Y + mm.Size * 0.5f);
                mm.MouseButton(model, true, 1, sx0, sy0, 0, 1);
                int sx1 = (int)MathF.Round(sx0 + (destX - mm.X));
                int sy1 = (int)MathF.Round(sy0 + (destY - mm.Y));
                mm.MouseMove(model, sx1, sy1, 1920, 1080, 0, t);
                mm.MouseButton(model, false, 1, sx1, sy1, 0, 1);
            }

            mm.X = 500f; mm.Y = 500f;
            DragTo(1920f - mm.Size - mCircle.Right - 4f, mCircle.Top + 4f, 11.0);
            var trOuter = mm.OuterRect;
            check.Expect(MathF.Abs((trOuter.X + trOuter.W) - 1920f) < 1f && MathF.Abs(trOuter.Y) < 1f
                         && mm.X + mm.Size <= 1920f - mCircle.Right + 0.5f && mm.Y >= mCircle.Top - 0.5f,
                         "snapping circle minimap to top-right screen edges keeps rim buttons and N badge inside viewport");

            mm.X = 500f; mm.Y = 500f;
            DragTo(mCircle.Left + 4f, 1080f - mm.TotalH - 4f, 12.0);
            var blOuter = mm.OuterRect;
            check.Expect(MathF.Abs(blOuter.X) < 1f && MathF.Abs((blOuter.Y + blOuter.H) - 1080f) < 1f
                         && MathF.Abs((mm.Y + mm.TotalH) - 1080f) < 1f,
                         "snapping circle minimap to bottom-left keeps left rim inside viewport and pill flush with bottom");

            // Approved example: the minimap's body drag is WindowFrame's. It places (and shows the grid) past the threshold,
            // a right-button release mid-drag leaves it alone (it used to end the drag and run the left click), and the
            // left release saves the position once.
            mm.X = 500f; mm.Y = 500f;
            mm.ComputeGeometry(1920, 1080);
            int mmMoves = 0;
            mm.OnMoved = (_, _) => mmMoves++;
            int rx0 = (int)MathF.Round(mm.X + mm.Size * 0.5f);
            int ry0 = (int)MathF.Round(mm.Y + mm.Size * 0.5f);
            mm.MouseButton(model, true, 1, rx0, ry0, 0, 1);
            mm.MouseMove(model, rx0 + 3, ry0, 1920, 1080, 0, 12.5);
            bool heldUnderThreshold = !mm.Placing && MathF.Abs(mm.X - 500f) < 0.01f;
            mm.MouseMove(model, rx0 + 40, ry0, 1920, 1080, 0, 12.6);
            bool placingWithGrid = mm.Placing && CX.Ui.WindowFrame.AnyPlacing;
            mm.MouseButton(model, false, 3, rx0 + 40, ry0, 0, 1);
            bool survivesRight = mm.Placing && mmMoves == 0;
            mm.MouseButton(model, false, 1, rx0 + 40, ry0, 0, 1);
            check.Expect(heldUnderThreshold && placingWithGrid && survivesRight && !mm.Placing && mmMoves == 1,
                         $"minimap drag waits out its 5 px threshold, shows the grid, ignores a right release, and saves once on the left release (held={heldUnderThreshold}, grid={placingWithGrid}, right={survivesRight}, saves={mmMoves})");
            mm.OnMoved = null;

            // Label-above flips vertical rim clearance to the bottom; square north-up reserves only top N clearance
            MapKnobs.LabelPos.V = MapKnobs.LabelAbove;
            var mAbove = mm.OuterMargins(mm.Size);
            check.Expect(mAbove.Top == 0f && mAbove.Bottom > 0f && mAbove.Left == mCircle.Left,
                         "circle minimap with label above keeps top pill flush and reserves bottom compass margin");
            MapKnobs.LabelPos.V = MapKnobs.LabelBelow;
            MapKnobs.Shape.V = MapKnobs.ShapeSquare;
            var mSq = mm.OuterMargins(mm.Size);
            check.Expect(mSq.Left == 0f && mSq.Right == 0f && mSq.Bottom == 0f && mSq.Top > 0f,
                         "square north-up minimap reserves top N badge margin while keeping sides and bottom flush");

            // Info pill centers the area name when coords and clock are both off, and left-aligns when either joins it
            bool savedCoords = MapKnobs.Coords.V;
            string savedClock = MapKnobs.Clock.V;
            try
            {
                MapKnobs.Shape.V = MapKnobs.ShapeCircle;
                MapKnobs.LabelPos.V = MapKnobs.LabelAbove;
                MapKnobs.MinimapSize.V = 210f;
                MapKnobs.Lock.V = true;
                mm.X = 100f; mm.Y = 100f;
                mm.ComputeGeometry(1920, 1080);

                var atlas = new CX.Ui.GlyphAtlas { LineHeight = 16, Ascent = 12 };
                foreach (char ch in "Arcane Tower0123456789:, ·")
                    atlas.SetTestGlyph(ch, 8f, 6, 10);
                var pillSnap = new MapSnapshot
                {
                    Valid = true,
                    AreaName = "Arcane",
                    PlayerX = 12f,
                    PlayerY = 34f,
                    Hour = 9,
                };
                var vb = new CX.Ui.VertexBatch(atlas.SolidU, atlas.SolidV);
                float s = CX.Ui.Metrics.Scale;
                float px0 = mm.X + 4f * s;
                float px1 = mm.X + mm.Size - 4f * s;
                float nameW = CX.Ui.UiText.Measure(atlas, pillSnap.AreaName);
                int nameVerts = pillSnap.AreaName.Length * 6;

                MapKnobs.Coords.V = false;
                MapKnobs.Clock.V = MapKnobs.ClockOff;
                mm.DrawInfoPill(vb, CX.Ui.UiChrome.FlatOnly, atlas, pillSnap, unavailable: false, opacity: 1f, nowSec: 1.0);
                float[] soloVerts = vb.ToArray();
                int soloStart = (vb.VertexCount - nameVerts) * CX.Ui.VertexBatch.Floats;
                float soloX = soloStart >= 0 && soloStart < soloVerts.Length ? soloVerts[soloStart] : -1f;
                float expectedCenterX = RustHost.UiSnapCoord((px0 + px1 - nameW) * 0.5f, true);
                check.Expect(soloStart >= 0 && MathF.Abs(soloX - expectedCenterX) < 0.5f,
                             $"minimap header text centers when coords and clock are off (got {soloX}, expected {expectedCenterX})");

                // Enabling clock or coords returns the title to left-aligned beside the right readout
                MapKnobs.Clock.V = MapKnobs.ClockModule;
                vb.Clear();
                mm.DrawInfoPill(vb, CX.Ui.UiChrome.FlatOnly, atlas, pillSnap, unavailable: false, opacity: 1f, nowSec: 1.0);
                float[] pairedVerts = vb.ToArray();
                int pairedStart = (vb.VertexCount - nameVerts) * CX.Ui.VertexBatch.Floats;
                float pairedX = pairedStart >= 0 && pairedStart < pairedVerts.Length ? pairedVerts[pairedStart] : -1f;
                float expectedLeftX = RustHost.UiSnapCoord(px0 + 6f * s, true);
                check.Expect(pairedStart >= 0 && MathF.Abs(pairedX - expectedLeftX) < 0.5f,
                             $"minimap header text left-aligns when clock joins it (got {pairedX}, expected {expectedLeftX})");

                // Coords-only also keeps the title left-aligned
                MapKnobs.Clock.V = MapKnobs.ClockOff;
                MapKnobs.Coords.V = true;
                vb.Clear();
                mm.DrawInfoPill(vb, CX.Ui.UiChrome.FlatOnly, atlas, pillSnap, unavailable: false, opacity: 1f, nowSec: 1.0);
                float[] coordsVerts = vb.ToArray();
                int coordsStart = (vb.VertexCount - nameVerts) * CX.Ui.VertexBatch.Floats;
                float coordsX = coordsStart >= 0 && coordsStart < coordsVerts.Length ? coordsVerts[coordsStart] : -1f;
                check.Expect(coordsStart >= 0 && MathF.Abs(coordsX - expectedLeftX) < 0.5f,
                             $"minimap header text left-aligns when coords join it (got {coordsX}, expected {expectedLeftX})");

                // Oversized solo title falls back to left-aligned clipping rather than overflowing left
                MapKnobs.Coords.V = false;
                pillSnap.AreaName = "Arcane Tower Arcane Tower Arcane Tower";
                vb.Clear();
                int preVerts = vb.VertexCount;
                mm.DrawInfoPill(vb, CX.Ui.UiChrome.FlatOnly, atlas, pillSnap, unavailable: false, opacity: 1f, nowSec: 1.0);
                var overflowLayout = RustHost.MapMinimapPillLayout(px0, px1, s, false, true, CX.Ui.UiText.Measure(atlas, pillSnap.AreaName), 0f);
                check.Expect(overflowLayout.DrawName != 0 && MathF.Abs(overflowLayout.NameX - (px0 + 6f * s)) < 0.5f
                             && vb.VertexCount > preVerts,
                             $"oversized solo minimap title stays left-aligned at inner padding (nameX={overflowLayout.NameX})");

                // The clock alone: no map, no resize grip, the time centred in a pill its own width, and never blank
                MapKnobs.Shape.V = MapKnobs.ShapeClock;
                MapKnobs.Lock.V = false;
                MapKnobs.Coords.V = true;
                MapKnobs.Clock.V = MapKnobs.ClockModule;
                mm.X = 100f; mm.Y = 100f;
                mm.ComputeGeometry(1920, 1080);
                vb.Clear();
                mm.DrawInfoPill(vb, CX.Ui.UiChrome.FlatOnly, atlas, pillSnap, unavailable: true, opacity: 1f, nowSec: 1.0);
                float[] clockVerts = vb.ToArray();
                int clockStart = (vb.VertexCount - "09:00".Length * 6) * CX.Ui.VertexBatch.Floats;
                float clockX = clockStart >= 0 && clockStart < clockVerts.Length ? clockVerts[clockStart] : -1f;
                float expectedClockX = RustHost.UiSnapCoord(mm.X + (mm.Size - CX.Ui.UiText.Measure(atlas, "09:00")) * 0.5f, true);
                var clockOuter = mm.OuterRect;
                check.Expect(MathF.Abs(clockX - expectedClockX) < 0.5f && clockOuter.W == mm.Size && clockOuter.H == mm.TotalH && mm.TotalH < 40f * s
                             && mm.Contains(mm.X + mm.Size - 2f, mm.Y + mm.TotalH - 2f, 0) && !mm.Contains(mm.X + 20f, mm.Y + 100f * s, 0),
                             $"clock-only minimap is just a pill with the time centred in it (x={clockX}, expected {expectedClockX}, {clockOuter.W}x{clockOuter.H})");
                MapKnobs.Clock.V = MapKnobs.ClockOff;
                vb.Clear();
                mm.DrawInfoPill(vb, CX.Ui.UiChrome.FlatOnly, atlas, pillSnap, unavailable: false, opacity: 1f, nowSec: 1.0);
                check.Expect(vb.VertexCount == clockVerts.Length / CX.Ui.VertexBatch.Floats, "clock-only minimap still shows a time with the clock set off");
                MapKnobs.Shape.V = MapKnobs.ShapeCircle;
                MapKnobs.Lock.V = true;

                // Layout helper allocates nothing
                AllocMark pillMark = AllocMark.Start();
                for (int k = 0; k < 100; k++)
                    _ = RustHost.MapMinimapPillLayout(px0, px1, s, false, true, nameW, 0f);
                long pillAlloc = pillMark.Delta();
                check.Expect(pillAlloc == 0, $"MapMinimapPillLayout allocates nothing ({pillAlloc} bytes)");
            }
            finally
            {
                MapKnobs.Coords.V = savedCoords;
                MapKnobs.Clock.V = savedClock;
            }
        }
        finally
        {
            MapKnobs.MmPlaced.V = savedPlaced;
            MapKnobs.Lock.V = savedLock;
            MapKnobs.LabelPos.V = savedLabel;
            MapKnobs.Shape.V = savedShape;
            MapKnobs.Rotate.V = savedRotate;
            MapKnobs.MinimapSize.V = savedSize;
            CX.Ui.WindowSnap.EdgeThresh = savedEdge;
            CX.Ui.WindowSnap.VpW = savedVpW;
            CX.Ui.WindowSnap.VpH = savedVpH;
            CX.Ui.WindowSnap.EndInject();
        }

        CheckMinimapWithinArea(check, model);

        // 5c'. Approved example: the full map's move and resize are WindowFrame's. The header drag stays on screen and
        // shows the grid, a right-button release mid-drag leaves it alone, the corner resize stops at the floor and at
        // the screen edge without snapping, and each saves once on the left release.
        {
            var fm = new MapWindow { Open = true };
            float fs = CX.Ui.Metrics.Scale * MapKnobs.Scale.V;
            int fmMoves = 0, fmResizes = 0;
            fm.OnMoved = (_, _) => fmMoves++;
            fm.OnResized = (_, _) => fmResizes++;
            CX.Ui.WindowSnap.Inject(Array.Empty<NuiSnapRect>());
            try
            {
                fm.X = 100f; fm.Y = 100f; fm.W = 700f; fm.H = 540f;
                fm.ComputeLayout(1920, 1080);
                int hx = (int)MathF.Round(fm.X + 8f * fs), hy = (int)MathF.Round(fm.Y + 6f * fs);
                fm.MouseButton(model, true, 1, hx, hy, 0, 1, null);
                fm.MouseMove(model, hx + 40, hy + 30, 1920, 1080, null);
                bool fmGrid = fm.Placing && CX.Ui.WindowFrame.AnyPlacing;
                fm.MouseButton(model, false, 3, hx + 40, hy + 30, 0, 1, null);
                bool fmSurvivesRight = fm.Placing && fmMoves == 0;
                fm.MouseMove(model, hx + 5000, hy + 5000, 1920, 1080, null);
                fm.MouseButton(model, false, 1, hx + 5000, hy + 5000, 0, 1, null);
                check.Expect(fmGrid && fmSurvivesRight && !fm.Placing && fmMoves == 1
                             && MathF.Abs(fm.X - (1920f - fm.W)) < 0.01f && MathF.Abs(fm.Y - (1080f - fm.H)) < 0.01f,
                             $"full map header drag shows the grid, ignores a right release, clamps on screen and saves once (grid={fmGrid}, right={fmSurvivesRight}, saves={fmMoves}, at {fm.X},{fm.Y})");

                fm.X = 100f; fm.Y = 100f; fm.W = 700f; fm.H = 540f;
                fm.ComputeLayout(1920, 1080);
                int cx = (int)MathF.Round(fm.X + fm.W - 4f * fs), cy = (int)MathF.Round(fm.Y + fm.H - 4f * fs);
                fm.MouseButton(model, true, 1, cx, cy, 0, 1, null);
                fm.MouseMove(model, cx - 5000, cy - 5000, 1920, 1080, null);
                bool floored = MathF.Abs(fm.W - 380f * fs) < 0.01f && MathF.Abs(fm.H - 300f * fs) < 0.01f
                               && MathF.Abs(fm.X - 100f) < 0.01f && MathF.Abs(fm.Y - 100f) < 0.01f;
                fm.MouseMove(model, cx + 5000, cy + 5000, 1920, 1080, null);
                fm.MouseButton(model, false, 1, cx + 5000, cy + 5000, 0, 1, null);
                check.Expect(floored && fmResizes == 1 && fmMoves == 1 && !fm.Placing
                             && MathF.Abs(fm.W - 1820f) < 0.01f && MathF.Abs(fm.H - 980f) < 0.01f,
                             $"full map corner resize stops at its floor and the screen edge, and saves once (floored={floored}, saves={fmResizes}, {fm.W}x{fm.H})");
            }
            finally
            {
                CX.Ui.WindowSnap.EndInject();
                fm.CancelDrags();
            }
        }

        // 5d. Rich custom tileset with >128 distinct minimap tile textures batches all textures without dropping rows
        {
            var richModel = new MapModel();
            richModel.EnsureNativeHandles();
            try
            {
                MapSnapshot rs = richModel.Snap;
                rs.Valid = true;
                rs.HasTileData = true;
                rs.AreaId = 999;
                rs.TileW = 16;
                rs.TileH = 16;
                rs.UniqueIcons.Clear();
                rs.UniqueIconTids = new int[200];
                for (int i = 0; i < 200; i++)
                {
                    rs.UniqueIcons.Add($"tile_{i:D3}");
                    rs.UniqueIconTids[i] = 1000 + i;
                }
                for (int i = 0; i < 256; i++)
                {
                    rs.ExploredBits[i] = 1;
                    rs.TileIconIdx[i] = (short)(i % 200);
                    rs.TileOrient[i] = (byte)(i & 3);
                }
                richModel.Tick(1.0);
                var renderer = new MapRenderer();
                var bg = new CX.Ui.VertexBatch(0f, 0f);
                var fg = new CX.Ui.VertexBatch(0f, 0f);
                var xf = new MapViewTransform(80f, 80f, 200f, 200f, 2f, 0f);
                renderer.DrawMap(richModel, in xf, bg, fg, null!, 0f, 0f, 400f, 400f,
                                 false, 0f, 0f, 0f, 1f, 1.0, isMinimap: false, false, showCameraCone: true, false, default, false, 0, 0f, 0f);
                int fullFgVerts = fg.VertexCount;
                check.Expect(renderer.LastTileBucketCount == 200,
                             $"renderer batches all 200 distinct tile textures (got {renderer.LastTileBucketCount}, no 128 cap)");
                renderer.DrawMap(richModel, in xf, bg, fg, null!, 0f, 0f, 400f, 400f,
                                 false, 0f, 0f, 0f, 1f, 1.0, isMinimap: false, false, showCameraCone: false, false, default, false, 0, 0f, 0f);
                int fullNoConeVerts = fg.VertexCount;
                renderer.DrawMap(richModel, in xf, bg, fg, null!, 0f, 0f, 400f, 400f,
                                 false, 0f, 0f, 0f, 1f, 1.0, isMinimap: true, false, showCameraCone: true, false, default, false, 0, 0f, 0f);
                int mmFgVerts = fg.VertexCount;
                check.Expect(fullFgVerts > mmFgVerts && fullNoConeVerts == 12 && mmFgVerts == 12,
                             $"camera FOV cone draws on regular map only when enabled (full={fullFgVerts}, fullOff={fullNoConeVerts}, minimap={mmFgVerts})");
            }
            finally
            {
                richModel.ReleaseNativeHandles();
            }
        }

        // 5e. Adaptive camera cone tone computation & luminance/hue polarity adaptation
        {
            byte[] warmDark = new byte[4 * 4 * 3];
            byte[] coolDark = new byte[4 * 4 * 3];
            byte[] brightSnow = new byte[4 * 4 * 4];
            for (int i = 0, o3 = 0, o4 = 0; i < 16; i++, o3 += 3, o4 += 4)
            {
                warmDark[o3] = 95; warmDark[o3 + 1] = 70; warmDark[o3 + 2] = 35;
                coolDark[o3] = 35; coolDark[o3 + 1] = 65; coolDark[o3 + 2] = 105;
                // Half opaque snow, half transparent padding (alpha=0 must not darken mean!)
                bool opaque = i < 8;
                brightSnow[o4] = opaque ? (byte)230 : (byte)0;
                brightSnow[o4 + 1] = opaque ? (byte)235 : (byte)0;
                brightSnow[o4 + 2] = opaque ? (byte)245 : (byte)0;
                brightSnow[o4 + 3] = opaque ? (byte)255 : (byte)0;
            }
            TileTone tWarm = MapTileTone.ComputeTone(warmDark, 4, 4, 3);
            TileTone tCool = MapTileTone.ComputeTone(coolDark, 4, 4, 3);
            TileTone tSnow = MapTileTone.ComputeTone(brightSnow, 4, 4, 4);
            check.Expect(tWarm.Known && tWarm.Luma < 0.4f && tWarm.R > tWarm.B,
                         "ComputeTone detects warm dark terrain RGB and luminance");
            check.Expect(tCool.Known && tCool.Luma < 0.4f && tCool.B > tCool.R,
                         "ComputeTone detects cool dark terrain RGB and luminance");
            check.Expect(tSnow.Known && tSnow.Luma > 0.85f,
                         "ComputeTone skips transparent RGBA padding and detects bright snow");

            AdaptiveConeStyle cWarm = MapTileTone.AdaptiveCone(tWarm.R, tWarm.G, tWarm.B, tWarm.Luma, darkMode: false);
            AdaptiveConeStyle cCool = MapTileTone.AdaptiveCone(tCool.R, tCool.G, tCool.B, tCool.Luma, darkMode: false);
            AdaptiveConeStyle cSnow = MapTileTone.AdaptiveCone(tSnow.R, tSnow.G, tSnow.B, tSnow.Luma, darkMode: true);
            check.Expect(MapTileTone.Luma(cWarm.FillR, cWarm.FillG, cWarm.FillB) > 0.85f
                         && MapTileTone.Luma(cWarm.ContrastR, cWarm.ContrastG, cWarm.ContrastB) < 0.15f
                         && cWarm.FillB > cWarm.FillR,
                         "warm dark map selects luminous cool-shifted cone with dark contrast halo");
            check.Expect(MapTileTone.Luma(cCool.FillR, cCool.FillG, cCool.FillB) > 0.85f
                         && cCool.FillR > cCool.FillB,
                         "cool dark map selects luminous warm-shifted ivory-gold cone");
            check.Expect(MapTileTone.Luma(cSnow.FillR, cSnow.FillG, cSnow.FillB) < 0.20f
                         && MapTileTone.Luma(cSnow.ContrastR, cSnow.ContrastG, cSnow.ContrastB) > 0.90f,
                         "bright snow map flips polarity to deep ink cone with luminous white contrast halo");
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

        // 6b. Escape (Window.OnEscape): the editor closes unsaved, the full map closes; shut, both leave Escape alone
        savedText = null;
        modal.OpenAdd(1f, 2f, 0f, "draft");
        check.Expect(modal.Escape() && !modal.Open && savedText == null && !modal.Escape(),
                     "Escape closes the pin editor unsaved once, then falls through");
        var escMap = new MapWindow { Open = true };
        bool escClosed = false;
        escMap.OnClose = () => escClosed = true;
        check.Expect(escMap.Escape() && escClosed && !new MapWindow().Escape(),
                     "Escape closes an open full map with the search idle; a shut map lets it through");

        // 7. Map & Minimap position, size, orientation, and setting persistence (arms cx.cfg via Set / WindowPlacement)
        {
            float sX = MapKnobs.X.V, sY = MapKnobs.Y.V, sW = MapKnobs.W.V, sH = MapKnobs.H.V;
            bool sPlaced = MapKnobs.Placed.V, sSidebar = MapKnobs.Sidebar.V, sGrid = MapKnobs.Grid.V;
            string sAp = MapKnobs.FullPlacement.AnchorPoint.V;
            float sOx = MapKnobs.FullPlacement.OffX.V, sOy = MapKnobs.FullPlacement.OffY.V;
            float sFullZoom = MapKnobs.FullZoom.V;
            float sMmX = MapKnobs.MmX.V, sMmY = MapKnobs.MmY.V, sMmSize = MapKnobs.MinimapSize.V, sMmZoom = MapKnobs.MinimapZoom.V;
            bool sMmPlaced = MapKnobs.MmPlaced.V, sRotate = MapKnobs.Rotate.V, sLock = MapKnobs.Lock.V, sMinimap = MapKnobs.Minimap.V;
            string sMmAnchor = MapKnobs.MinimapPlacement.AnchorMode.V, sMmAp = MapKnobs.MinimapPlacement.AnchorPoint.V;
            float sMmOx = MapKnobs.MinimapPlacement.OffX.V, sMmOy = MapKnobs.MinimapPlacement.OffY.V;
            string sShape = MapKnobs.Shape.V, sLabel = MapKnobs.LabelPos.V, sClock = MapKnobs.Clock.V;
            try
            {
                MapKnobs.X.V = MapKnobs.X.Default; MapKnobs.Y.V = MapKnobs.Y.Default;
                MapKnobs.W.V = MapKnobs.W.Default; MapKnobs.H.V = MapKnobs.H.Default;
                MapKnobs.Placed.V = false; MapKnobs.Sidebar.V = false; MapKnobs.Grid.V = false; MapKnobs.FullZoom.V = 0f;
                MapKnobs.FullPlacement.AnchorPoint.V = MapKnobs.FullPlacement.AnchorPoint.Default;
                MapKnobs.FullPlacement.OffX.V = MapKnobs.FullPlacement.OffX.Default;
                MapKnobs.FullPlacement.OffY.V = MapKnobs.FullPlacement.OffY.Default;
                MapKnobs.MmX.V = MapKnobs.MmX.Default; MapKnobs.MmY.V = MapKnobs.MmY.Default;
                MapKnobs.MmPlaced.V = false; MapKnobs.MinimapSize.V = MapKnobs.MinimapSize.Default;
                MapKnobs.MinimapPlacement.AnchorMode.V = MapKnobs.MinimapPlacement.AnchorMode.Default;
                MapKnobs.MinimapPlacement.AnchorPoint.V = MapKnobs.MinimapPlacement.AnchorPoint.Default;
                MapKnobs.MinimapPlacement.OffX.V = MapKnobs.MinimapPlacement.OffX.Default;
                MapKnobs.MinimapPlacement.OffY.V = MapKnobs.MinimapPlacement.OffY.Default;
                MapKnobs.MinimapZoom.V = MapKnobs.MinimapZoom.Default; MapKnobs.Rotate.V = false;
                MapKnobs.Lock.V = false; MapKnobs.Minimap.V = true;
                MapKnobs.Shape.V = MapKnobs.ShapeCircle; MapKnobs.LabelPos.V = MapKnobs.LabelBelow; MapKnobs.Clock.V = MapKnobs.ClockLocal;

                // Full map: resize before ever moving saves current X/Y too (no jump to 0,0) and arms KnobFile
                var full = new MapWindow { Open = true };
                full.EnsurePlaced(1920, 1080);
                float centeredX = full.X, centeredY = full.Y;
                full.OnMoved = MapKnobs.FullPlacement.SavePosition;
                full.OnResized = (w, h) => MapKnobs.FullPlacement.SaveBounds(full.X, full.Y, w, h);

                int arms0 = KnobFile.HeldArms;
                full.OnResized(860f, 620f);
                int armsAfterFullResize = KnobFile.HeldArms;
                var freshFull = new MapWindow { Open = true };
                freshFull.EnsurePlaced(1920, 1080);
                check.Expect(armsAfterFullResize > arms0 && MapKnobs.Placed.V
                             && MathF.Abs(freshFull.X - centeredX) < 1f && MathF.Abs(freshFull.Y - centeredY) < 1f
                             && MathF.Abs(freshFull.W - 860f) < 1f && MathF.Abs(freshFull.H - 620f) < 1f,
                             $"full map resize persists bounds without jumping to (0,0) (arms {arms0}->{armsAfterFullResize}, {freshFull.X},{freshFull.Y},{freshFull.W},{freshFull.H})");

                // Minimap: move, resize, scroll zoom, and rotate all arm KnobFile and restore on a fresh window
                var mmPersist = new MinimapWindow();
                mmPersist.EnsurePlaced(1920, 1080);
                mmPersist.OnMoved = MapKnobs.MinimapPlacement.SavePosition;
                mmPersist.OnResized = sz => { MapKnobs.MinimapPlacement.SavePosition(mmPersist.X, mmPersist.Y); MapKnobs.MinimapSize.Set(sz); };

                int arms1 = KnobFile.HeldArms;
                mmPersist.X = 1240f; mmPersist.Y = 64f;
                mmPersist.OnMoved(1240f, 64f);
                mmPersist.OnResized(280f);
                int arms2 = KnobFile.HeldArms;

                // Wheel zoom over minimap arms KnobFile
                mmPersist.ComputeGeometry(1920, 1080);
                var zoomModel = new MapModel();
                zoomModel.Snap.Valid = true;
                zoomModel.Snap.HasTileData = true;
                zoomModel.Snap.TileW = 4;
                zoomModel.Snap.TileH = 4;
                mmPersist.MouseMove(zoomModel, (int)(mmPersist.X + mmPersist.Size * 0.5f), (int)(mmPersist.Y + mmPersist.Size * 0.5f), 1920, 1080, 0, 1.0);
                bool wheeled = mmPersist.MouseWheel(zoomModel, 1);
                int arms3 = KnobFile.HeldArms;

                // Rotate/orientation and display settings arm KnobFile
                MapKnobs.Rotate.Set(true);
                MapKnobs.Shape.Set(MapKnobs.ShapeSquare);
                MapKnobs.LabelPos.Set(MapKnobs.LabelAbove);
                int arms4 = KnobFile.HeldArms;

                string cfg = KnobFile.Compose();
                var freshMm = new MinimapWindow();
                freshMm.EnsurePlaced(1920, 1080);
                check.Expect(arms2 > arms1 && wheeled && arms3 > arms2 && arms4 > arms3
                             && MathF.Abs(freshMm.X - 1240f) < 1f && MathF.Abs(freshMm.Y - 64f) < 1f
                             && MathF.Abs(freshMm.Size - 280f * CX.Ui.Metrics.Scale) < 1f
                             && MapKnobs.Rotate.V && MapKnobs.MinimapZoom.V > 3.0f
                             && cfg.Contains("\nmap.mm_placed=1\n", StringComparison.Ordinal)
                             && cfg.Contains("\nmap.minimapsize=280\n", StringComparison.Ordinal)
                             && cfg.Contains("\nmap.rotate=1\n", StringComparison.Ordinal)
                             && cfg.Contains("\nmap.shape=square\n", StringComparison.Ordinal)
                             && cfg.Contains("\nmap.label=above\n", StringComparison.Ordinal),
                             $"minimap placement, size, zoom, orientation, and settings arm cx.cfg and restore (arms {arms1}->{arms2}->{arms3}->{arms4})");
            }
            finally
            {
                MapKnobs.X.V = sX; MapKnobs.Y.V = sY; MapKnobs.W.V = sW; MapKnobs.H.V = sH;
                MapKnobs.Placed.V = sPlaced; MapKnobs.Sidebar.V = sSidebar; MapKnobs.Grid.V = sGrid; MapKnobs.FullZoom.V = sFullZoom;
                MapKnobs.FullPlacement.AnchorPoint.V = sAp;
                MapKnobs.FullPlacement.OffX.V = sOx; MapKnobs.FullPlacement.OffY.V = sOy;
                MapKnobs.MmX.V = sMmX; MapKnobs.MmY.V = sMmY; MapKnobs.MinimapSize.V = sMmSize; MapKnobs.MinimapZoom.V = sMmZoom;
                MapKnobs.MmPlaced.V = sMmPlaced; MapKnobs.Rotate.V = sRotate; MapKnobs.Lock.V = sLock; MapKnobs.Minimap.V = sMinimap;
                MapKnobs.MinimapPlacement.AnchorMode.V = sMmAnchor; MapKnobs.MinimapPlacement.AnchorPoint.V = sMmAp;
                MapKnobs.MinimapPlacement.OffX.V = sMmOx; MapKnobs.MinimapPlacement.OffY.V = sMmOy;
                MapKnobs.Shape.V = sShape; MapKnobs.LabelPos.V = sLabel; MapKnobs.Clock.V = sClock;
            }
        }

        // 8. Panel layering: persistent minimap stays permanently in UiLayer.UnderGui (above
        // world-anchored nameplates/combat text, below native GUI panels, CX panels, NUI, and
        // vanilla radials) even when map.abovenui is enabled, and never steals hover/clicks/cursor.
        {
            check.Expect(MapService.ShouldShowMinimap(ready: true, enabled: true, minimapOn: true, inGame: true, hudToggledOff: false)
                         && !MapService.ShouldShowMinimap(ready: true, enabled: true, minimapOn: true, inGame: false, hudToggledOff: false)
                         && !MapService.ShouldShowMinimap(ready: true, enabled: true, minimapOn: true, inGame: true, hudToggledOff: true),
                         "ShouldShowMinimap shows in-game and hides on ESC/menu or H-toggled HUD");
            check.Expect(MapService.ShouldInteractMinimap(show: true, modalUp: false, editorOpen: false, ctxOpen: false)
                         && !MapService.ShouldInteractMinimap(show: true, modalUp: true, editorOpen: false, ctxOpen: false),
                         "ShouldInteractMinimap yields pointer input while a stock modal or vanilla radial is open");
            check.Expect(MapService.ShouldShowMapTip(surfaceVisible: true, modalUp: false, editorOpen: false, ctxOpen: false)
                         && !MapService.ShouldShowMapTip(surfaceVisible: true, modalUp: true, editorOpen: false, ctxOpen: false),
                         "ShouldShowMapTip suppresses Popup-band tooltips while a stock modal or vanilla radial is open");
            check.Expect(MapService.ShouldShowFullMap(open: true, enabled: true, inGame: true)
                         && !MapService.ShouldShowFullMap(open: true, enabled: true, inGame: false),
                         "ShouldShowFullMap stays visible in-game and hides when leaving in-game");

            static bool Under(string frame, char below, char above)
            {
                int b = frame.IndexOf(below, StringComparison.Ordinal);
                int a = frame.IndexOf(above, StringComparison.Ordinal);
                return b >= 0 && a >= 0 && b < a;
            }

            bool savedAbove = MapKnobs.AboveNui.V;
            try
            {
                MapKnobs.AboveNui.V = true;

                // 8a. Draw order across Alloy and GL paths: p/d < minimap/tip < S (native) < inv < N < OM
                CX.Ui.UiHost.Alone(() =>
                {
                    bool modalUp = false;
                    var drawn = new System.Text.StringBuilder();
                    CX.Ui.Window p = CX.Services.Nameplate.NameplateService.NewWindow();
                    p.DrawContent = () => drawn.Append('p');
                    CX.Ui.Window d = CX.Services.CombatText.CombatTextService.NewWindow();
                    d.DrawContent = () => drawn.Append('d');
                    CX.Ui.Window mm = MapService.NewMinimapWindow(
                        canInteract: () => MapService.ShouldInteractMinimap(true, modalUp, editorOpen: false, ctxOpen: false),
                        drawContent: () =>
                        {
                            if (MapService.ShouldShowMinimap(ready: true, enabled: true, minimapOn: true, inGame: true, hudToggledOff: false))
                                drawn.Append('m');
                        },
                        drawOver: () =>
                        {
                            if (MapService.ShouldShowMapTip(true, modalUp, editorOpen: false, ctxOpen: false))
                                drawn.Append('t');
                        },
                        hitTest: (px, py) => MapService.ShouldInteractMinimap(true, modalUp, editorOpen: false, ctxOpen: false)
                                             && px >= 0f && px <= 100f && py >= 0f && py <= 100f);
                    CX.Ui.Window inv = CX.Services.Inventory.InventoryService.NewWindow();
                    inv.DropUnderGui = () => modalUp;
                    inv.RaiseAboveNui = static () => false;
                    inv.DrawContent = () => drawn.Append('i');
                    inv.HitTestOverride = (px, py) => !modalUp && px >= 0f && px <= 100f && py >= 0f && py <= 100f;

                    string alloy = CX.Ui.FrameLetters.Alloy(drawn, "S", "OM");
                    string gl = CX.Ui.FrameLetters.Gl(drawn, "S", "OM");
                    bool alloyOk = Under(alloy, 'p', 'm') && Under(alloy, 'd', 'm')
                                   && Under(alloy, 'm', 'S') && Under(alloy, 't', 'S')
                                   && Under(alloy, 'S', 'i') && Under(alloy, 'i', 'N') && Under(alloy, 'N', 'O');
                    bool glOk = Under(gl, 'p', 'm') && Under(gl, 'd', 'm')
                                && Under(gl, 'm', 'S') && Under(gl, 't', 'S')
                                && Under(gl, 'S', 'i') && Under(gl, 'i', 'N') && Under(gl, 'N', 'O');
                    check.Expect(mm.Layer == CX.Ui.UiLayer.UnderGui && alloyOk && glOk,
                                 $"minimap stays in UnderGui above p/d and below S/i/N/OM even with map.abovenui=1 (alloy={alloy}, gl={gl})");

                    modalUp = true;
                    string alloyModal = CX.Ui.FrameLetters.Alloy(drawn, "S", "OM");
                    bool hitModal = CX.Ui.UiHost.HitTest(50f, 50f) == mm;
                    check.Expect(Under(alloyModal, 'p', 'm') && Under(alloyModal, 'd', 'm')
                                 && Under(alloyModal, 'm', 'i') && Under(alloyModal, 'i', 'S')
                                 && !alloyModal.Contains('t') && !hitModal,
                                 $"with modal up, minimap stays in UnderGui above p/d and below dropped inv and S without tooltip or hit steal (alloy={alloyModal}, hit={hitModal})");
                });

                // 8b. Pointer, wheel, cursor, and drag handoff against native GUI panels
                CX.Ui.UiHost.Alone(() =>
                {
                    int mmBtns = 0, mmMotions = 0, mmWheels = 0;
                    bool exposed = true;
                    CX.Ui.Window mm = MapService.NewMinimapWindow(
                        canInteract: () => exposed,
                        onMouseButton: (down, btn, x, y) => { mmBtns++; return true; },
                        onMouseMotion: (x, y) => { mmMotions++; return true; },
                        onMouseWheel: dy => { mmWheels++; return true; },
                        hitTest: (px, py) => exposed && px >= 0f && px <= 100f && py >= 0f && py <= 100f);

                    var nativePanel = new CX.Ui.UiInputService.PointerUnder(Nui: false, Gui: true, MenuOurs: false);
                    var bare = new CX.Ui.UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);

                    var pNative = CX.Ui.UiInputService.RoutePress(1, 50, 50, nativePanel);
                    var mNative = CX.Ui.UiInputService.RouteMotion(50, 50, nativePanel);
                    var rNative = CX.Ui.UiInputService.RouteRelease(1, 50, 50, nativePanel);
                    var wNative = CX.Ui.UiInputService.RouteWheel(1, 50, 50, nativePanel);
                    bool curNative = CX.Ui.UiInputService.CursorOverUi(50, 50, vanillaGui: true);
                    bool curBare = CX.Ui.UiInputService.CursorOverUi(50, 50, vanillaGui: false);
                    check.Expect(pNative == CX.Ui.UiInputService.PointerOutcome.Engine
                                 && mNative == CX.Ui.UiInputService.PointerOutcome.Engine
                                 && rNative == CX.Ui.UiInputService.PointerOutcome.Engine
                                 && wNative == CX.Ui.UiInputService.PointerOutcome.Engine
                                 && mmBtns == 0 && mmMotions == 0 && mmWheels == 0
                                 && !curNative && curBare,
                                 $"native panel covering minimap yields press/motion/release/wheel/cursor (p={pNative} m={mNative} r={rNative} w={wNative} calls={mmBtns}/{mmMotions}/{mmWheels} cur={curNative}/{curBare})");

                    bool topBare = MapService.IsMinimapTopAt(mm, 50, 50, nuiCovers: false, vanillaGui: false, vanillaRadial: false);
                    bool topNui = MapService.IsMinimapTopAt(mm, 50, 50, nuiCovers: true, vanillaGui: false, vanillaRadial: false);
                    bool topGui = MapService.IsMinimapTopAt(mm, 50, 50, nuiCovers: false, vanillaGui: true, vanillaRadial: false);
                    bool topRadial = MapService.IsMinimapTopAt(mm, 50, 50, nuiCovers: false, vanillaGui: false, vanillaRadial: true);
                    check.Expect(topBare && !topNui && !topGui && !topRadial,
                                 $"IsMinimapTopAt yields to NUI, native GUI, and vanilla radial (bare={topBare} nui={topNui} gui={topGui} rad={topRadial})");

                    // Exposed minimap grabs press, keeps drag motion across a native panel, and finishes on release.
                    var pExp = CX.Ui.UiInputService.RoutePress(1, 50, 50, bare);
                    var mDrag = CX.Ui.UiInputService.RouteMotion(60, 60, nativePanel);
                    var rExp = CX.Ui.UiInputService.RouteRelease(1, 60, 60, nativePanel);
                    check.Expect(pExp == CX.Ui.UiInputService.PointerOutcome.Taken
                                 && mDrag == CX.Ui.UiInputService.PointerOutcome.Taken
                                 && rExp == CX.Ui.UiInputService.PointerOutcome.Taken
                                 && mmBtns == 2 && mmMotions == 1,
                                 $"exposed minimap takes press, drags across native panel via grab, and releases (p={pExp} m={mDrag} r={rExp} calls={mmBtns}/{mmMotions})");
                });

                // 8c. CX Inventory and declining BelowNui panel covering minimap
                CX.Ui.UiHost.Alone(() =>
                {
                    int mmPresses = 0, invPresses = 0;
                    CX.Ui.Window mm = MapService.NewMinimapWindow(
                        canInteract: static () => true,
                        onMouseButton: (down, btn, x, y) => { if (down) mmPresses++; return true; },
                        hitTest: (px, py) => px >= 0f && px <= 100f && py >= 0f && py <= 100f);

                    CX.Ui.Window inv = CX.Services.Inventory.InventoryService.NewWindow();
                    inv.RaiseAboveNui = static () => false;
                    inv.HitTestOverride = (px, py) => px >= 0f && px <= 100f && py >= 0f && py <= 100f;
                    inv.OnMouseButton = (down, btn, x, y) => { if (down) invPresses++; return true; };

                    var bare = new CX.Ui.UiInputService.PointerUnder(Nui: false, Gui: false, MenuOurs: false);
                    bool invTop = CX.Ui.UiHost.HitTest(50f, 50f) == inv
                                  && !MapService.IsMinimapTopAt(mm, 50, 50, false, false, false);
                    var pInv = CX.Ui.UiInputService.RoutePress(1, 50, 50, bare);
                    _ = CX.Ui.UiInputService.RouteRelease(1, 50, 50, bare);
                    check.Expect(invTop && pInv == CX.Ui.UiInputService.PointerOutcome.Taken && invPresses == 1 && mmPresses == 0,
                                 $"CX Inventory covering minimap takes click and IsMinimapTopAt is false (invTop={invTop} inv={invPresses} mm={mmPresses})");

                    // Declining overlapping BelowNui window must not let press fall through to minimap.
                    inv.OnMouseButton = (_, _, _, _) => false;
                    var pDecline = CX.Ui.UiInputService.RoutePress(1, 50, 50, bare);
                    _ = CX.Ui.UiInputService.RouteRelease(1, 50, 50, bare);
                    check.Expect(pDecline == CX.Ui.UiInputService.PointerOutcome.Unclaimed && mmPresses == 0,
                                 $"declining overlapping BelowNui panel does not fall through to minimap (p={pDecline} mm={mmPresses})");
                });
            }
            finally
            {
                MapKnobs.AboveNui.V = savedAbove;
            }
        }

        log.Info(check.Ok ? "MapSelfCheck: passed" : "MapSelfCheck: FAILED");
    }

    /// <summary>map.withinarea over a 60 x 60 m area with the player at (15, 15): where the middle of the minimap points
    /// (a right click there reports it) and what one wheel notch does. Oracle: hand-computed positions.</summary>
    private static void CheckMinimapWithinArea(Checker check, MapModel model)
    {
        check.Expect(KnobGroup.Find("map.withinarea") == MapKnobs.WithinArea && !MapKnobs.WithinArea.Default
                     && MapKnobs.WithinArea.ServerHold == ServerHoldPolicy.Allow,
                     "map.withinarea ships off and is server-holdable");

        bool savedWithin = MapKnobs.WithinArea.V, savedRotate = MapKnobs.Rotate.V, savedPlaced = MapKnobs.MmPlaced.V;
        string savedShape = MapKnobs.Shape.V;
        float savedZoom = MapKnobs.MinimapZoom.V, savedSize = MapKnobs.MinimapSize.V;
        try
        {
            MapKnobs.MmPlaced.V = false;
            MapKnobs.Rotate.V = false;
            MapKnobs.Shape.V = MapKnobs.ShapeSquare;
            MapKnobs.MinimapSize.V = 210f;
            var mm = new MinimapWindow();
            mm.EnsurePlaced(1920, 1080);
            int mx = (int)MathF.Round(mm.X + mm.Size * 0.5f);
            int my = (int)MathF.Round(mm.OuterRect.Y + mm.OuterMargins(mm.Size).Top + mm.Size * 0.5f);
            float wx = 0f, wy = 0f;
            mm.OnContextMenu = (_, _, x, y, _) => { wx = x; wy = y; };
            bool MiddleIs(float x, float y)
            {
                mm.MouseButton(model, true, 3, mx, my, 0, 1);
                mm.MouseButton(model, false, 3, mx, my, 0, 1);
                return MathF.Abs(wx - x) < 0.5f && MathF.Abs(wy - y) < 0.5f;
            }

            MapKnobs.WithinArea.V = false;
            MapKnobs.MinimapZoom.V = 4f;
            check.Expect(MiddleIs(15f, 15f), $"map.withinarea off centers the minimap on the player ({wx}, {wy})");

            // 92 design px from the middle to the inset rim: 23 m at 4 px/m.
            MapKnobs.WithinArea.V = true;
            check.Expect(MiddleIs(23f, 23f), $"map.withinarea stops the minimap at the area's edges ({wx}, {wy})");

            MapKnobs.MinimapZoom.V = 1f;
            check.Expect(MiddleIs(30f, 30f), $"map.withinarea centers an area that fits ({wx}, {wy})");

            // The whole area is on screen at 184 / 60 = 3.07 px/m, so a notch in goes to 3.57, not to 1.5.
            mm.MouseMove(model, mx, my, 1920, 1080, 0, 10.0);
            mm.MouseWheel(model, 1);
            check.Expect(MathF.Abs(MapKnobs.MinimapZoom.V - 3.57f) < 0.13f,
                         $"zooming in starts from the zoom on screen ({MapKnobs.MinimapZoom.V})");
        }
        finally
        {
            MapKnobs.WithinArea.V = savedWithin; MapKnobs.Rotate.V = savedRotate; MapKnobs.MmPlaced.V = savedPlaced;
            MapKnobs.Shape.V = savedShape; MapKnobs.MinimapZoom.V = savedZoom; MapKnobs.MinimapSize.V = savedSize;
        }
    }
}
