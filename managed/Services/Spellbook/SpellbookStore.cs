using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Services.Spellbook;

/// <summary>Per-(server, character) persistence (keyed by <see cref="PlayerIdentity.Key"/>, matching
/// <c>RadialPins</c> context menu reordering) for Spellbook Memorization Loadouts, Quickbar Loadouts,
/// Multi-Page Spell Radial Profiles, and Quickcast Exclusions, backed by Verus-verified Rust codecs
/// and <see cref="KnobBag"/>.</summary>
internal static class SpellbookStore
{
    internal const int MaxRadialPages = 8;
    internal const int RadialWedges = 8;
    internal const int MaxLoadoutEntries = 256;
    internal const int MaxRadialSlots = MaxRadialPages * RadialWedges;
    internal const int CodecBufSize = 4096;

    /// <summary>Sanitize a profile or loadout name into a safe <c>cx.cfg</c> bag key segment.</summary>
    internal static string SafeKey(string raw, int maxLen = 48)
    {
        if (string.IsNullOrWhiteSpace(raw)) return "default";
        var sb = new StringBuilder(Math.Min(raw.Length, maxLen));
        for (int i = 0; i < raw.Length && sb.Length < maxLen; i++)
        {
            char c = raw[i];
            if ((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c is '_' or '-')
                sb.Append(char.ToLowerInvariant(c));
            else if (sb.Length > 0 && sb[^1] != '_')
                sb.Append('_');
        }
        return sb.Length == 0 ? "default" : sb.ToString().TrimEnd('_');
    }

    /// <summary>Build a collision-free <c>cx.cfg</c> key segment preserving BOTH server and character from
    /// <see cref="PlayerIdentity.Key"/> (<c>server|character</c>), appending a short FNV-1a hash whenever either
    /// segment is truncated.</summary>
    internal static string IdentityKey(string charKey)
    {
        if (string.IsNullOrWhiteSpace(charKey)) return "default";
        int sep = charKey.IndexOf(PlayerIdentity.Sep, StringComparison.Ordinal);
        if (sep < 0)
            return SafeKey(charKey);
        string srv = charKey[..sep];
        string chr = charKey[(sep + PlayerIdentity.Sep.Length)..];
        string sSeg = SafeKey(srv, 24);
        string cSeg = SafeKey(chr, 24);
        string combined = sSeg + "__" + cSeg;
        if (srv.Length > 24 || chr.Length > 24)
            combined += "_" + Fnv1aHex(charKey);
        return combined;
    }

    private static string Fnv1aHex(string s)
    {
        uint h = 2166136261u;
        for (int i = 0; i < s.Length; i++)
        {
            h ^= s[i];
            h *= 16777619u;
        }
        return h.ToString("x8", System.Globalization.CultureInfo.InvariantCulture);
    }

    private static string Prefix(string charKey) => IdentityKey(charKey) + ".";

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

    internal readonly record struct StoredRadialProfile(string IdentityKey, string ProfileName, string DisplayLabel);

    internal static List<string> ListRadialProfiles(string charKey)
    {
        var names = BagSubKeysWithPrefix(SpellbookKnobs.RadialProfiles, Prefix(charKey));
        if (names.Count == 0) names.Add("default");
        return names;
    }

    /// <summary>List saved radial profiles belonging to other <c>(server, character)</c> identities in <c>cx.cfg</c>.</summary>
    internal static List<StoredRadialProfile> ListOtherRadialProfiles(string currentCharKey)
    {
        string myId = IdentityKey(currentCharKey);
        string bagPrefix = SpellbookKnobs.RadialProfiles.Prefix + ".";
        var results = new List<StoredRadialProfile>();
        foreach (var kv in SpellbookKnobs.RadialProfiles.Pairs)
        {
            if (!kv.Key.StartsWith(bagPrefix, StringComparison.OrdinalIgnoreCase)) continue;
            string rest = kv.Key[bagPrefix.Length..];
            int dot = rest.LastIndexOf('.');
            if (dot <= 0 || dot >= rest.Length - 1) continue;
            string id = rest[..dot];
            string prof = rest[(dot + 1)..];
            if (string.Equals(id, myId, StringComparison.OrdinalIgnoreCase)) continue;
            results.Add(new StoredRadialProfile(id, prof, FormatStoredLabel(id, prof)));
        }
        results.Sort((a, b) => string.Compare(a.DisplayLabel, b.DisplayLabel, StringComparison.OrdinalIgnoreCase));
        return results;
    }

    private static string FormatStoredLabel(string identityKey, string profile)
    {
        // Strip optional trailing _<8hex> truncation hash for display
        string clean = identityKey;
        if (clean.Length > 9 && clean[^9] == '_' && IsHex8(clean.AsSpan(clean.Length - 8)))
            clean = clean[..^9];

        int sep = clean.IndexOf("__", StringComparison.Ordinal);
        string charPart, srvPart;
        if (sep > 0 && sep + 2 < clean.Length)
        {
            srvPart = clean[..sep].Replace('_', ' ').Trim();
            charPart = clean[(sep + 2)..].Replace('_', ' ').Trim();
        }
        else
        {
            srvPart = "";
            charPart = clean.Replace('_', ' ').Trim();
        }
        if (charPart.Length == 0) charPart = clean;
        string who = srvPart.Length > 0 ? $"{charPart} ({srvPart})" : charPart;
        return string.Equals(profile, "default", StringComparison.OrdinalIgnoreCase)
            ? who
            : $"{who} · {profile}";
    }

    private static bool IsHex8(ReadOnlySpan<char> span)
    {
        if (span.Length != 8) return false;
        for (int i = 0; i < 8; i++)
        {
            char c = span[i];
            if (!((c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F'))) return false;
        }
        return true;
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
        => LoadRadialProfileByIdentity(IdentityKey(charKey), profile, dst, pageNamesOut);

    internal static int LoadRadialProfileByIdentity(string identityKey, string profile, Span<CxRadialSlotEntry> dst, string[] pageNamesOut)
    {
        for (int i = 0; i < Math.Min(MaxRadialPages, pageNamesOut.Length); i++)
            pageNamesOut[i] = DefaultPageNames[i];

        string key = identityKey + "." + SafeKey(profile);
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

    internal static string LoadActiveProfile(string charKey)
    {
        string? name = BagGet(SpellbookKnobs.RadialPages, IdentityKey(charKey));
        return string.IsNullOrWhiteSpace(name) ? "default" : SafeKey(name, 24);
    }

    internal static void SaveActiveProfile(string charKey, string profile)
    {
        BagSet(SpellbookKnobs.RadialPages, IdentityKey(charKey), SafeKey(profile, 24));
    }

    internal static void DeleteRadialProfile(string charKey, string profile)
    {
        string key = Prefix(charKey) + SafeKey(profile);
        BagRemove(SpellbookKnobs.RadialProfiles, key);
        BagRemove(SpellbookKnobs.RadialPages, key);
    }

    internal static bool RenameRadialProfile(string charKey, string oldProfile, string newProfile,
                                             ReadOnlySpan<CxRadialSlotEntry> slots, string[] pageNames)
    {
        string oldSafe = SafeKey(oldProfile, 24);
        string newSafe = SafeKey(newProfile, 24);
        if (string.Equals(oldSafe, newSafe, StringComparison.OrdinalIgnoreCase)) return false;
        SaveRadialProfile(charKey, newSafe, slots, pageNames);
        DeleteRadialProfile(charKey, oldSafe);
        SaveActiveProfile(charKey, newSafe);
        return true;
    }

    // ---- Quickcast Exclusions (for Sorcerers/casters hiding adventure-irrelevant spells) ----

    internal static void LoadExclusions(string charKey, HashSet<uint> dst)
    {
        dst.Clear();
        string? raw = BagGet(SpellbookKnobs.Exclusions, IdentityKey(charKey));
        if (string.IsNullOrEmpty(raw)) return;
        foreach (string part in raw.Split(',', StringSplitOptions.RemoveEmptyEntries))
            if (uint.TryParse(part, out uint id)) dst.Add(id);
    }

    internal static void SaveExclusions(string charKey, HashSet<uint> set)
    {
        string key = IdentityKey(charKey);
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
