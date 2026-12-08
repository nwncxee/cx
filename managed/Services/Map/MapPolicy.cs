using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Globalization;
using System.Text.Json;
using CX.Framework;

namespace CX.Services.Map;

/// <summary>Geometric marker shapes for server-pushed <c>map.marker.&lt;id&gt;</c> entries.</summary>
internal enum MapMarkerShape : byte
{
    Diamond = 0,
    Circle = 1,
    Star = 2,
    Triangle = 3,
    Flag = 4,
    Skull = 5,
}

/// <summary>Server-pushed custom map marker parsed from <c>map.marker.&lt;id&gt;={...}</c>.</summary>
internal sealed class ServerMapMarker
{
    public string Id = "";
    public string Area = "*";
    public float Wx, Wy;
    public string Label = "";
    public string Note = "";
    public string Icon = "";
    public MapMarkerShape Shape = MapMarkerShape.Diamond;
    public (float R, float G, float B, float A) Color = (0.95f, 0.78f, 0.28f, 1f);
    public float Radius;
    public bool Pulse;
    public bool Reveal = true;
    public bool Edge = true;
    public bool Clickable;
}

/// <summary>Server-pushed custom illustrated map overlay parsed from <c>map.overlay</c> / <c>map.overlay.&lt;resref&gt;</c>.</summary>
internal sealed class ServerMapOverlay
{
    public string Key = "";
    public string ResRef = "";
    public float Alpha = 1f;
    public bool Fog = true;
}

/// <summary>Transient sonar ping shown on the map (either local player ping or server-pushed <c>map.ping</c>).</summary>
internal struct MapPing
{
    public string Area;
    public float Wx, Wy;
    public string Label;
    public (float R, float G, float B, float A) Color;
    public double StartSec;
    public float DurationSec;
}

/// <summary>
/// Server policy integration for CX Map: registers <c>cx_cap_map=1</c> and parses session-scoped
/// <c>map.marker.&lt;id&gt;</c>, <c>map.overlay[.&lt;resref&gt;]</c>, and <c>map.ping</c> lines.
/// Built-in <c>map.title</c>, <c>map.subtitle</c>, <c>map.click.route</c>, and <c>map.&lt;knob&gt;</c>
/// flow directly through <see cref="ServerPolicy"/>.
/// </summary>
internal static class MapPolicy
{
    internal const int MaxMarkers = 128;
    internal const int MaxOverlays = 32;
    internal const int MaxPings = 16;

    // Built from the group prefix so knob-refs distinguishes ServerPolicy namespaces from map.* knobs.
    private const string PolicyGroup = "map";
    private const string MarkerPrefix = PolicyGroup + ".marker.";
    private const string OverlayPrefix = PolicyGroup + ".overlay";
    private const string OverlayDotPrefix = PolicyGroup + ".overlay.";
    private const string PingKey = PolicyGroup + ".ping";

    private sealed class PolicyState
    {
        public readonly object Lock = new();
        public readonly Dictionary<string, ServerMapMarker> Markers = new(StringComparer.OrdinalIgnoreCase);
        public readonly Dictionary<string, ServerMapOverlay> Overlays = new(StringComparer.OrdinalIgnoreCase);
        public readonly List<MapPing> Pings = new(MaxPings);
        public int Version;
        public bool Registered;
    }

    private static readonly PolicyState _s = new();

    internal static int Version => _s.Version;

    internal static void Register(Func<bool> capabilityLive)
    {
        if (_s.Registered) return;
        _s.Registered = true;
        Capabilities.Register("map", 1, capabilityLive);
        ServerPolicy.Handle("map.marker.", SetMarker, ReleaseMarkers, ReportMarkers);
        ServerPolicy.Handle("map.overlay", SetOverlay, ReleaseOverlays, ReportOverlays);
        ServerPolicy.Handle("map.ping", SetPing, ReleasePings, ReportPings);
        ServerPolicy.OnClear(ClearAll);
    }

    internal static string TitleOverride => ServerPolicy.Str("map.title", "");
    internal static string SubtitleOverride => ServerPolicy.Str("map.subtitle", "");
    internal static PolicyRoute ClickRoute => ServerPolicy.Route("map.click");

    /// <summary>Emit a click event when <c>map.click.route=server</c>.</summary>
    internal static bool EmitClick(string areaResRef, float wx, float wy)
    {
        if (ClickRoute != PolicyRoute.Server || string.IsNullOrEmpty(areaResRef)) return false;
        return ServerPolicy.Emit("map", "click", areaResRef,
            wx.ToString("F2", CultureInfo.InvariantCulture),
            wy.ToString("F2", CultureInfo.InvariantCulture));
    }

    /// <summary>Emit a clickable custom marker event (<c>map;marker;&lt;id&gt;</c>).</summary>
    internal static bool EmitMarkerClick(string id)
        => !string.IsNullOrEmpty(id) && ServerPolicy.Emit("map", "marker", id);

    /// <summary>Add a local sonar ping immediately and notify the server (<c>map;ping;&lt;area&gt;;&lt;x&gt;;&lt;y&gt;</c>).</summary>
    internal static void EmitPing(string areaResRef, float wx, float wy, string label = "Ping")
    {
        AddPing(areaResRef, wx, wy, label, (0.35f, 0.85f, 1.0f, 1f), 4.0f, NowSec());
        if (!string.IsNullOrEmpty(areaResRef))
        {
            ServerPolicy.Emit("map", "ping", areaResRef,
                wx.ToString("F2", CultureInfo.InvariantCulture),
                wy.ToString("F2", CultureInfo.InvariantCulture));
        }
    }

    internal static void AddPing(string area, float wx, float wy, string label, (float, float, float, float) color, float durSec, double nowSec)
    {
        lock (_s.Lock)
        {
            if (_s.Pings.Count >= MaxPings) _s.Pings.RemoveAt(0);
            _s.Pings.Add(new MapPing
            {
                Area = string.IsNullOrEmpty(area) ? "*" : area,
                Wx = wx,
                Wy = wy,
                Label = label,
                Color = color,
                StartSec = nowSec,
                DurationSec = Math.Clamp(durSec, 1f, 15f),
            });
            _s.Version++;
        }
    }

    /// <summary>Snapshot active markers matching <paramref name="areaResRef"/> into caller-owned <paramref name="dst"/> (zero alloc).</summary>
    internal static void CopyMarkersForArea(string areaResRef, List<ServerMapMarker> dst)
    {
        dst.Clear();
        lock (_s.Lock)
        {
            foreach (var kv in _s.Markers)
            {
                ServerMapMarker m = kv.Value;
                if (m.Area == "*" || m.Area.Equals(areaResRef, StringComparison.OrdinalIgnoreCase))
                    dst.Add(m);
            }
        }
    }

    /// <summary>Find an active custom overlay for <paramref name="areaResRef"/> (exact area resref wins over global).</summary>
    internal static ServerMapOverlay? FindOverlayForArea(string areaResRef)
    {
        lock (_s.Lock)
        {
            if (!string.IsNullOrEmpty(areaResRef) && _s.Overlays.TryGetValue(areaResRef, out var exact))
                return exact;
            return _s.Overlays.TryGetValue("", out var global) ? global : null;
        }
    }

    /// <summary>Snapshot live non-expired pings matching <paramref name="areaResRef"/> into <paramref name="dst"/> and prune expired ones.</summary>
    internal static void CopyActivePings(string areaResRef, double nowSec, List<MapPing> dst)
    {
        dst.Clear();
        lock (_s.Lock)
        {
            for (int i = _s.Pings.Count - 1; i >= 0; i--)
            {
                MapPing p = _s.Pings[i];
                if (nowSec - p.StartSec > p.DurationSec)
                {
                    _s.Pings.RemoveAt(i);
                    continue;
                }
                if (p.Area == "*" || p.Area.Equals(areaResRef, StringComparison.OrdinalIgnoreCase))
                    dst.Add(p);
            }
        }
    }

    // ---- ServerPolicy handlers ----

    internal static bool SetMarker(string id, string value)
    {
        string key = MarkerPrefix + id;
        if (string.IsNullOrWhiteSpace(id) || id.Length > 64)
            return Refuse(key, value, "marker id must be 1..64 characters");
        if (value.Length == 0)
        {
            lock (_s.Lock) { _s.Markers.Remove(id); _s.Version++; }
            return true;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(value);
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
                return Refuse(key, value, "marker value must be a JSON object");
            JsonElement root = doc.RootElement;
            if (!TryGetFloat(root, "x", out float wx) || !TryGetFloat(root, "y", out float wy))
                return Refuse(key, value, "marker requires numeric x and y");

            var m = new ServerMapMarker
            {
                Id = id,
                Area = TryGetString(root, "area", out string? area) && !string.IsNullOrWhiteSpace(area) ? area.Trim() : "*",
                Wx = wx,
                Wy = wy,
                Label = TryGetString(root, "label", out string? lbl) ? Truncate(lbl ?? "", 96) : id,
                Note = TryGetString(root, "note", out string? note) ? Truncate(note ?? "", 512) : "",
                Icon = TryGetString(root, "icon", out string? icon) ? SanitizeResRef(icon ?? "") : "",
                Shape = TryGetString(root, "shape", out string? sh) ? ParseShape(sh) : MapMarkerShape.Diamond,
                Color = TryGetString(root, "color", out string? col) && TryParseHexColor(col, out var rgba)
                    ? rgba : (0.95f, 0.78f, 0.28f, 1f),
                Radius = TryGetFloat(root, "radius", out float rad) ? Math.Clamp(rad, 0f, 320f) : 0f,
                Pulse = TryGetBool(root, "pulse", out bool pulse) && pulse,
                Reveal = !TryGetBool(root, "reveal", out bool reveal) || reveal,
                Edge = !TryGetBool(root, "edge", out bool edge) || edge,
                Clickable = TryGetBool(root, "clickable", out bool click) && click,
            };

            lock (_s.Lock)
            {
                if (!_s.Markers.ContainsKey(id) && _s.Markers.Count >= MaxMarkers)
                    return Refuse(key, value, $"marker limit ({MaxMarkers}) reached");
                _s.Markers[id] = m;
                _s.Version++;
            }
            return true;
        }
        catch (JsonException ex)
        {
            return Refuse(key, value, $"invalid JSON: {ex.Message}");
        }
    }

    internal static bool SetOverlay(string rest, string value)
    {
        string areaKey;
        if (rest.Length == 0) areaKey = "";
        else if (rest[0] == '.' && rest.Length > 1) areaKey = SanitizeResRef(rest[1..]);
        else return Refuse(OverlayPrefix + rest, value, "expected overlay or overlay.<area_resref>");

        string fullKey = rest.Length == 0 ? OverlayPrefix : OverlayPrefix + rest;
        if (value.Length == 0)
        {
            lock (_s.Lock) { _s.Overlays.Remove(areaKey); _s.Version++; }
            return true;
        }

        // Accept either a bare resref string or a JSON object { "resref": "...", "alpha": 1.0, "fog": true }
        string resref;
        float alpha = 1f;
        bool fog = true;
        if (value[0] == '{')
        {
            try
            {
                using JsonDocument doc = JsonDocument.Parse(value);
                if (doc.RootElement.ValueKind != JsonValueKind.Object)
                    return Refuse(fullKey, value, "overlay value must be a resref or JSON object");
                JsonElement root = doc.RootElement;
                if (!TryGetString(root, "resref", out string? rr) || string.IsNullOrWhiteSpace(rr))
                    return Refuse(fullKey, value, "overlay JSON requires resref");
                resref = SanitizeResRef(rr);
                if (TryGetFloat(root, "alpha", out float a)) alpha = Math.Clamp(a, 0.1f, 1f);
                if (TryGetBool(root, "fog", out bool f)) fog = f;
            }
            catch (JsonException ex)
            {
                return Refuse(fullKey, value, $"invalid JSON: {ex.Message}");
            }
        }
        else
        {
            resref = SanitizeResRef(value);
        }

        if (resref.Length == 0)
            return Refuse(fullKey, value, "overlay resref is empty or invalid");

        lock (_s.Lock)
        {
            if (!_s.Overlays.ContainsKey(areaKey) && _s.Overlays.Count >= MaxOverlays)
                return Refuse(fullKey, value, $"overlay limit ({MaxOverlays}) reached");
            _s.Overlays[areaKey] = new ServerMapOverlay { Key = areaKey, ResRef = resref, Alpha = alpha, Fog = fog };
            _s.Version++;
        }
        return true;
    }

    internal static bool SetPing(string rest, string value)
    {
        if (rest.Length != 0)
            return Refuse(PingKey + rest, value, "unexpected ping key suffix");
        if (value.Length == 0)
        {
            lock (_s.Lock) { _s.Pings.Clear(); _s.Version++; }
            return true;
        }
        try
        {
            using JsonDocument doc = JsonDocument.Parse(value);
            if (doc.RootElement.ValueKind != JsonValueKind.Object)
                return Refuse(PingKey, value, "ping value must be a JSON object");
            JsonElement root = doc.RootElement;
            if (!TryGetFloat(root, "x", out float wx) || !TryGetFloat(root, "y", out float wy))
                return Refuse(PingKey, value, "ping requires numeric x and y");
            string area = TryGetString(root, "area", out string? a) && !string.IsNullOrWhiteSpace(a) ? a.Trim() : "*";
            string label = TryGetString(root, "label", out string? l) ? Truncate(l ?? "", 64) : "Ping";
            var color = TryGetString(root, "color", out string? c) && TryParseHexColor(c, out var rgba)
                ? rgba : (1.0f, 0.80f, 0.25f, 1f);
            float dur = TryGetFloat(root, "duration", out float d) ? Math.Clamp(d, 1f, 15f) : 4.5f;
            AddPing(area, wx, wy, label, color, dur, NowSec());
            return true;
        }
        catch (JsonException ex)
        {
            return Refuse(PingKey, value, $"invalid JSON: {ex.Message}");
        }
    }

    private static void ReleaseMarkers(string prefix)
    {
        lock (_s.Lock)
        {
            if (prefix.Length == 0 || MarkerPrefix.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                _s.Markers.Clear();
                _s.Version++;
                return;
            }
            if (prefix.StartsWith(MarkerPrefix, StringComparison.OrdinalIgnoreCase))
            {
                string sub = prefix[MarkerPrefix.Length..];
                var drop = new List<string>();
                foreach (string k in _s.Markers.Keys)
                    if (k.StartsWith(sub, StringComparison.OrdinalIgnoreCase)) drop.Add(k);
                foreach (string k in drop) _s.Markers.Remove(k);
                if (drop.Count > 0) _s.Version++;
            }
        }
    }

    private static void ReleaseOverlays(string prefix)
    {
        lock (_s.Lock)
        {
            if (prefix.Length == 0 || OverlayPrefix.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                _s.Overlays.Clear();
                _s.Version++;
                return;
            }
            if (prefix.StartsWith(OverlayDotPrefix, StringComparison.OrdinalIgnoreCase))
            {
                string sub = prefix[OverlayDotPrefix.Length..];
                var drop = new List<string>();
                foreach (string k in _s.Overlays.Keys)
                    if (k.StartsWith(sub, StringComparison.OrdinalIgnoreCase)) drop.Add(k);
                foreach (string k in drop) _s.Overlays.Remove(k);
                if (drop.Count > 0) _s.Version++;
            }
        }
    }

    private static void ReleasePings(string prefix)
    {
        if (prefix.Length == 0 || PingKey.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
        {
            lock (_s.Lock) { _s.Pings.Clear(); _s.Version++; }
        }
    }

    internal static void ClearAll()
    {
        lock (_s.Lock)
        {
            _s.Markers.Clear();
            _s.Overlays.Clear();
            _s.Pings.Clear();
            _s.Version++;
        }
    }

    private static string ReportMarkers()
    {
        lock (_s.Lock) return $"{MarkerPrefix}*: {_s.Markers.Count} active marker(s)";
    }

    private static string ReportOverlays()
    {
        lock (_s.Lock) return $"{OverlayPrefix}: {_s.Overlays.Count} active overlay(s)";
    }

    private static string ReportPings()
    {
        lock (_s.Lock) return $"{PingKey}: {_s.Pings.Count} active ping(s)";
    }

    private static bool Refuse(string key, string value, string reason)
    {
        ServerPolicy.Log?.Info($"MapPolicy: refused '{key}': {reason}");
        PolicyRefusals.Add(PolicyRefusals.KindOf(key), key, value, reason);
        return false;
    }

    // ---- parsing helpers ----

    private static double NowSec() => (double)Stopwatch.GetTimestamp() / Stopwatch.Frequency;

    private static bool TryGetFloat(JsonElement obj, string name, out float value)
    {
        value = 0f;
        if (!obj.TryGetProperty(name, out JsonElement el)) return false;
        if (el.ValueKind == JsonValueKind.Number && el.TryGetSingle(out float f) && float.IsFinite(f))
        {
            value = f;
            return true;
        }
        return false;
    }

    private static bool TryGetString(JsonElement obj, string name, out string? value)
    {
        value = null;
        if (!obj.TryGetProperty(name, out JsonElement el) || el.ValueKind != JsonValueKind.String) return false;
        value = el.GetString();
        return true;
    }

    private static bool TryGetBool(JsonElement obj, string name, out bool value)
    {
        value = false;
        if (!obj.TryGetProperty(name, out JsonElement el)) return false;
        if (el.ValueKind == JsonValueKind.True) { value = true; return true; }
        if (el.ValueKind == JsonValueKind.False) { value = false; return true; }
        return false;
    }

    private static string Truncate(string s, int max) => s.Length <= max ? s : s[..max];

    internal static string SanitizeResRef(string raw)
    {
        Span<char> buf = stackalloc char[16];
        int n = 0;
        foreach (char c in raw.Trim())
        {
            if (n >= 16) break;
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_' || c == '-')
                buf[n++] = char.ToLowerInvariant(c);
        }
        return n == 0 ? "" : new string(buf[..n]);
    }

    private static MapMarkerShape ParseShape(string? s) => (s ?? "").Trim().ToLowerInvariant() switch
    {
        "circle" or "dot" => MapMarkerShape.Circle,
        "star" => MapMarkerShape.Star,
        "triangle" or "tri" => MapMarkerShape.Triangle,
        "flag" or "quest" => MapMarkerShape.Flag,
        "skull" or "boss" => MapMarkerShape.Skull,
        _ => MapMarkerShape.Diamond,
    };

    internal static bool TryParseHexColor(string? s, out (float R, float G, float B, float A) rgba)
    {
        rgba = (1f, 1f, 1f, 1f);
        if (string.IsNullOrWhiteSpace(s)) return false;
        ReadOnlySpan<char> hex = s.AsSpan().Trim();
        if (hex.Length > 0 && hex[0] == '#') hex = hex[1..];
        if (hex.Length != 6 && hex.Length != 8) return false;
        if (!uint.TryParse(hex, NumberStyles.HexNumber, CultureInfo.InvariantCulture, out uint v)) return false;
        if (hex.Length == 6)
        {
            rgba = (((v >> 16) & 0xFF) / 255f, ((v >> 8) & 0xFF) / 255f, (v & 0xFF) / 255f, 1f);
        }
        else
        {
            rgba = (((v >> 24) & 0xFF) / 255f, ((v >> 16) & 0xFF) / 255f, ((v >> 8) & 0xFF) / 255f, (v & 0xFF) / 255f);
        }
        return true;
    }
}
