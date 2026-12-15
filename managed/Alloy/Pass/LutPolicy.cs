using System;
using System.Collections.Generic;
using System.Text.Json;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Server policy integration for 3D color LUTs: advertises <c>cx_cap_lut=1</c> and parses session-scoped
/// <c>lut.area.&lt;area_resref&gt;</c> overrides (bare resref, <c>none</c>, or JSON
/// <c>{"resref":"...","strength":0.85,"fade":1.0}</c>). Session-wide <c>lut.enabled</c>, <c>lut.name</c>,
/// <c>lut.strength</c>, and <c>lut.fade</c> flow directly through <see cref="ServerPolicy"/> as holdable knobs.
/// </summary>
internal static class LutPolicy
{
    /// <summary>Maximum per-area LUT policy rules held at once.</summary>
    internal const int MaxAreaEntries = 256;

    // Built from the group prefix so knob-refs distinguishes ServerPolicy namespaces from lut.* knobs.
    private const string PolicyGroup = "lut";
    private const string AreaPrefix = PolicyGroup + ".area.";

    private sealed class LutPolicyState
    {
        public readonly object Lock = new();
        public readonly Dictionary<string, LutAreaRule> Areas = new(StringComparer.OrdinalIgnoreCase);
        public int Version;
        public bool Registered;
    }

    private static readonly LutPolicyState _s = new();

    internal static int Version => System.Threading.Volatile.Read(ref _s.Version);

    internal static int Count
    {
        get { lock (_s.Lock) return _s.Areas.Count; }
    }

    internal static void Register(Func<bool> capabilityLive)
    {
        if (_s.Registered) return;
        _s.Registered = true;
        Capabilities.Register("lut", 1, capabilityLive);
        ServerPolicy.Handle(AreaPrefix, SetArea, ReleaseAreas, ReportAreas);
        ServerPolicy.OnClear(ClearAll);
    }

    /// <summary>Look up a server-pushed per-area LUT rule for <paramref name="areaResRef"/>. Zero alloc.</summary>
    internal static bool TryFindForArea(string areaResRef, out LutAreaRule rule)
    {
        if (string.IsNullOrEmpty(areaResRef)) { rule = default; return false; }
        lock (_s.Lock) return _s.Areas.TryGetValue(areaResRef, out rule);
    }

    /// <summary>Full policy key for an area rule (for <see cref="PolicyRefusals"/>).</summary>
    internal static string AreaPolicyKey(string areaResRef) => AreaPrefix + areaResRef;

    internal static bool SetArea(string areaRaw, string value)
    {
        string fullKey = AreaPrefix + areaRaw;
        string areaKey = LutFormat.SanitizeResRef(areaRaw);
        if (areaKey.Length == 0)
            return Refuse(fullKey, value, "area resref must be 1..16 letters, digits, or _");

        if (value.Length == 0)
        {
            lock (_s.Lock)
            {
                if (_s.Areas.Remove(areaKey)) _s.Version++;
            }
            return true;
        }

        string resref;
        float? strength = null, fade = null;
        if (value[0] == '{')
        {
            try
            {
                using JsonDocument doc = JsonDocument.Parse(value);
                if (doc.RootElement.ValueKind != JsonValueKind.Object)
                    return Refuse(fullKey, value, "value must be a LUT resref, 'none', or a JSON object");
                JsonElement root = doc.RootElement;
                if (!TryGetString(root, "resref", out string? rr))
                    return Refuse(fullKey, value, "JSON object requires string field 'resref'");

                if (LutFormat.IsNone(rr)) resref = "";
                else
                {
                    resref = LutFormat.SanitizeResRef(rr);
                    if (resref.Length == 0)
                        return Refuse(fullKey, value, "LUT resref must be 1..16 letters, digits, or _ (or 'none')");
                }

                if (root.TryGetProperty("strength", out JsonElement sEl) && sEl.ValueKind != JsonValueKind.Null)
                {
                    if (!TryReadFinite(sEl, out float sf) || sf < 0f || sf > 1f)
                        return Refuse(fullKey, value, "strength must be a number in 0..1");
                    strength = sf;
                }
                if (root.TryGetProperty("fade", out JsonElement fEl) && fEl.ValueKind != JsonValueKind.Null)
                {
                    if (!TryReadFinite(fEl, out float ff) || ff < 0f || ff > 10f)
                        return Refuse(fullKey, value, "fade must be a number in 0..10");
                    fade = ff;
                }
            }
            catch (Exception ex) when (ex is JsonException or InvalidOperationException)
            {
                return Refuse(fullKey, value, $"invalid JSON: {ex.Message}");
            }
        }
        else if (LutFormat.IsNone(value))
        {
            resref = "";
        }
        else
        {
            resref = LutFormat.SanitizeResRef(value);
            if (resref.Length == 0)
                return Refuse(fullKey, value, "LUT resref must be 1..16 letters, digits, or _ (or 'none')");
        }

        lock (_s.Lock)
        {
            if (!RustHost.P18PassLightLutPolicyCanInsert(_s.Areas.ContainsKey(areaKey), _s.Areas.Count))
                return Refuse(fullKey, value, $"area LUT limit ({MaxAreaEntries}) reached");
            _s.Areas[areaKey] = new LutAreaRule(resref, strength, fade);
            _s.Version++;
        }
        return true;
    }

    internal static void ReleaseAreas(string prefix)
    {
        lock (_s.Lock)
        {
            if (prefix.Length == 0 || AreaPrefix.StartsWith(prefix, StringComparison.OrdinalIgnoreCase))
            {
                if (_s.Areas.Count > 0) { _s.Areas.Clear(); _s.Version++; }
                return;
            }
            if (prefix.StartsWith(AreaPrefix, StringComparison.OrdinalIgnoreCase))
            {
                string sub = prefix[AreaPrefix.Length..];
                var drop = new List<string>();
                foreach (string k in _s.Areas.Keys)
                    if (k.StartsWith(sub, StringComparison.OrdinalIgnoreCase)) drop.Add(k);
                foreach (string k in drop) _s.Areas.Remove(k);
                if (drop.Count > 0) _s.Version++;
            }
        }
    }

    internal static void ClearAll()
    {
        lock (_s.Lock)
        {
            if (_s.Areas.Count > 0) { _s.Areas.Clear(); _s.Version++; }
        }
    }

    internal static string ReportAreas()
    {
        lock (_s.Lock)
            return $"{PolicyGroup} area rules: {_s.Areas.Count}";
    }

    private static bool Refuse(string key, string value, string reason)
    {
        PolicyRefusals.Add(RefusalKind.Property, key, value, reason);
        return false;
    }

    /// <summary>A JSON string field. A lone surrogate escape (in the value or a property name) parses but throws
    /// <see cref="InvalidOperationException"/> here; <see cref="SetArea"/> catches it and refuses the line.</summary>
    private static bool TryGetString(JsonElement obj, string name, out string? value)
    {
        if (obj.TryGetProperty(name, out JsonElement el) && el.ValueKind == JsonValueKind.String)
        {
            value = el.GetString();
            return true;
        }
        value = null;
        return false;
    }

    private static bool TryReadFinite(JsonElement el, out float value)
    {
        if (el.ValueKind == JsonValueKind.Number && el.TryGetSingle(out value) && float.IsFinite(value))
            return true;
        value = 0f;
        return false;
    }
}
