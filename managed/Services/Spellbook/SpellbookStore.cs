using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Services.Spellbook;

/// <summary>Per-character persistence for Spellbook Memorization Loadouts, Quickbar Loadouts,
/// Multi-Page Spell Radial Profiles, and Quickcast Exclusions, backed by Verus-verified Rust codecs
/// and <see cref="KnobBag"/>.</summary>
internal static class SpellbookStore
{
    internal const int MaxRadialPages = 8;
    internal const int RadialWedges = 8;
    internal const int MaxLoadoutEntries = 256;
    internal const int MaxRadialSlots = MaxRadialPages * RadialWedges;
    internal const int CodecBufSize = 4096;

    /// <summary>Sanitize a character key or profile name into a safe <c>cx.cfg</c> bag key segment.</summary>
    internal static string SafeKey(string raw)
    {
        if (string.IsNullOrWhiteSpace(raw)) return "default";
        var sb = new StringBuilder(raw.Length);
        for (int i = 0; i < raw.Length && sb.Length < 48; i++)
        {
            char c = raw[i];
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c is '_' or '-')
                sb.Append(char.ToLowerInvariant(c));
            else if (sb.Length > 0 && sb[^1] != '_')
                sb.Append('_');
        }
        return sb.Length == 0 ? "default" : sb.ToString().TrimEnd('_');
    }

    private static string Prefix(string charKey) => SafeKey(charKey) + ".";

    // ---- KnobBag helpers (KnobBag exposes Pairs + Replace; keys inside bag include bag.Prefix) ----

    private static string? BagGet(KnobBag bag, string subKey)
    {
        string full = bag.Prefix + "." + subKey;
        foreach (var kv in bag.Pairs)
            if (string.Equals(kv.Key, full, StringComparison.OrdinalIgnoreCase))
                return kv.Value;
        return null;
    }

    private static void BagSet(KnobBag bag, string subKey, string value)
    {
        string full = bag.Prefix + "." + subKey;
        var list = new List<KeyValuePair<string, string>>(bag.Pairs.Length + 1);
        bool replaced = false;
        foreach (var kv in bag.Pairs)
        {
            if (string.Equals(kv.Key, full, StringComparison.OrdinalIgnoreCase))
            {
                list.Add(new KeyValuePair<string, string>(full, value));
                replaced = true;
            }
            else
            {
                list.Add(kv);
            }
        }
        if (!replaced) list.Add(new KeyValuePair<string, string>(full, value));
        bag.Replace(list);
    }

    private static void BagRemove(KnobBag bag, string subKey)
    {
        string full = bag.Prefix + "." + subKey;
        var list = new List<KeyValuePair<string, string>>(bag.Pairs.Length);
        bool removed = false;
        foreach (var kv in bag.Pairs)
        {
            if (string.Equals(kv.Key, full, StringComparison.OrdinalIgnoreCase)) removed = true;
            else list.Add(kv);
        }
        if (removed) bag.Replace(list);
    }

    private static List<string> BagSubKeysWithPrefix(KnobBag bag, string subPrefix)
    {
        string fullPrefix = bag.Prefix + "." + subPrefix;
        var names = new List<string>();
        foreach (var kv in bag.Pairs)
            if (kv.Key.StartsWith(fullPrefix, StringComparison.OrdinalIgnoreCase))
                names.Add(kv.Key[fullPrefix.Length..]);
        names.Sort(StringComparer.OrdinalIgnoreCase);
        return names;
    }

    // ---- Spellbook Memorization Loadouts ----

    internal static List<string> ListMemLoadouts(string charKey, byte classId)
        => BagSubKeysWithPrefix(SpellbookKnobs.MemLoadouts, $"{SafeKey(charKey)}.c{classId}.");

    internal static void SaveMemLoadout(string charKey, byte classId, string name, ReadOnlySpan<CxLoadoutEntry> entries, string? linkedQbName = null)
    {
        string key = $"{SafeKey(charKey)}.c{classId}.{SafeKey(name)}";
        Span<byte> buf = stackalloc byte[CodecBufSize];
        int n = RustHost.SpellEncodeLoadout(entries, buf);
        BagSet(SpellbookKnobs.MemLoadouts, key, Encoding.ASCII.GetString(buf[..n]));
        if (!string.IsNullOrWhiteSpace(linkedQbName))
            BagSet(SpellbookKnobs.LinkedQb, key, SafeKey(linkedQbName));
        else
            BagRemove(SpellbookKnobs.LinkedQb, key);
    }

    internal static int LoadMemLoadout(string charKey, byte classId, string name, Span<CxLoadoutEntry> dst, out string? linkedQbName)
    {
        string key = $"{SafeKey(charKey)}.c{classId}.{SafeKey(name)}";
        linkedQbName = BagGet(SpellbookKnobs.LinkedQb, key);
        string? raw = BagGet(SpellbookKnobs.MemLoadouts, key);
        if (string.IsNullOrEmpty(raw)) return 0;
        byte[] bytes = Encoding.ASCII.GetBytes(raw);
        return RustHost.SpellDecodeLoadout(bytes, dst);
    }

    internal static void DeleteMemLoadout(string charKey, byte classId, string name)
    {
        string key = $"{SafeKey(charKey)}.c{classId}.{SafeKey(name)}";
        BagRemove(SpellbookKnobs.MemLoadouts, key);
        BagRemove(SpellbookKnobs.LinkedQb, key);
    }

    // ---- Quickbar Loadouts ----

    internal static List<string> ListQbLoadouts(string charKey)
        => BagSubKeysWithPrefix(SpellbookKnobs.QbLoadouts, Prefix(charKey));

    internal static void SaveQbLoadout(string charKey, string name, ReadOnlySpan<CxQbSlotEntry> slots)
    {
        string key = Prefix(charKey) + SafeKey(name);
        Span<byte> buf = stackalloc byte[CodecBufSize];
        int n = RustHost.SpellEncodeQbLoadout(slots, buf);
        BagSet(SpellbookKnobs.QbLoadouts, key, Encoding.ASCII.GetString(buf[..n]));
    }

    internal static int LoadQbLoadout(string charKey, string name, Span<CxQbSlotEntry> dst)
    {
        string key = Prefix(charKey) + SafeKey(name);
        string? raw = BagGet(SpellbookKnobs.QbLoadouts, key);
        if (string.IsNullOrEmpty(raw)) return 0;
        byte[] bytes = Encoding.ASCII.GetBytes(raw);
        return RustHost.SpellDecodeQbLoadout(bytes, dst);
    }

    internal static void DeleteQbLoadout(string charKey, string name)
        => BagRemove(SpellbookKnobs.QbLoadouts, Prefix(charKey) + SafeKey(name));

    // ---- Multi-Page Spell Radial Profiles ----

    internal static readonly string[] DefaultPageNames =
        { "Damage", "Control", "Buffs", "Healing", "Utility", "Summons", "Defense", "Custom" };

    internal static List<string> ListRadialProfiles(string charKey)
    {
        var names = BagSubKeysWithPrefix(SpellbookKnobs.RadialProfiles, Prefix(charKey));
        if (names.Count == 0) names.Add("default");
        return names;
    }

    internal static void SaveRadialProfile(string charKey, string profile, ReadOnlySpan<CxRadialSlotEntry> slots, string[] pageNames)
    {
        string key = Prefix(charKey) + SafeKey(profile);
        Span<byte> buf = stackalloc byte[CodecBufSize];
        int n = RustHost.SpellEncodeRadial(slots, buf);
        BagSet(SpellbookKnobs.RadialProfiles, key, Encoding.ASCII.GetString(buf[..n]));
        var sb = new StringBuilder();
        for (int i = 0; i < MaxRadialPages; i++)
        {
            if (i > 0) sb.Append('|');
            string pn = i < pageNames.Length && !string.IsNullOrWhiteSpace(pageNames[i])
                ? pageNames[i].Replace('|', ' ').Trim()
                : DefaultPageNames[i];
            sb.Append(pn);
        }
        BagSet(SpellbookKnobs.RadialPages, key, sb.ToString());
    }

    internal static int LoadRadialProfile(string charKey, string profile, Span<CxRadialSlotEntry> dst, string[] pageNamesOut)
    {
        for (int i = 0; i < Math.Min(MaxRadialPages, pageNamesOut.Length); i++)
            pageNamesOut[i] = DefaultPageNames[i];

        string key = Prefix(charKey) + SafeKey(profile);
        string? pnames = BagGet(SpellbookKnobs.RadialPages, key);
        if (!string.IsNullOrEmpty(pnames))
        {
            string[] parts = pnames.Split('|');
            for (int i = 0; i < Math.Min(parts.Length, pageNamesOut.Length); i++)
                if (!string.IsNullOrWhiteSpace(parts[i])) pageNamesOut[i] = parts[i].Trim();
        }
        string? raw = BagGet(SpellbookKnobs.RadialProfiles, key);
        if (string.IsNullOrEmpty(raw)) return 0;
        byte[] bytes = Encoding.ASCII.GetBytes(raw);
        return RustHost.SpellDecodeRadial(bytes, dst);
    }

    internal static void DeleteRadialProfile(string charKey, string profile)
    {
        string key = Prefix(charKey) + SafeKey(profile);
        BagRemove(SpellbookKnobs.RadialProfiles, key);
        BagRemove(SpellbookKnobs.RadialPages, key);
    }

    // ---- Quickcast Exclusions (for Sorcerers/casters hiding adventure-irrelevant spells) ----

    internal static void LoadExclusions(string charKey, HashSet<uint> dst)
    {
        dst.Clear();
        string? raw = BagGet(SpellbookKnobs.Exclusions, SafeKey(charKey));
        if (string.IsNullOrEmpty(raw)) return;
        foreach (string part in raw.Split(',', StringSplitOptions.RemoveEmptyEntries))
            if (uint.TryParse(part, out uint id)) dst.Add(id);
    }

    internal static void SaveExclusions(string charKey, HashSet<uint> set)
    {
        string key = SafeKey(charKey);
        if (set.Count == 0) { BagRemove(SpellbookKnobs.Exclusions, key); return; }
        var sorted = new List<uint>(set);
        sorted.Sort();
        var sb = new StringBuilder(sorted.Count * 5);
        for (int i = 0; i < sorted.Count; i++)
        {
            if (i > 0) sb.Append(',');
            sb.Append(sorted[i]);
        }
        BagSet(SpellbookKnobs.Exclusions, key, sb.ToString());
    }
}
