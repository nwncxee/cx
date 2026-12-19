using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Services.Spellbook;

/// <summary>Per-character persistence for Spellbook Memorization Loadouts, Multi-Page Spell Radial Profiles,
/// Quickcast Exclusions, and Auto-buff Sequences, backed by Rust codecs and <see cref="KnobBag"/>. The key is
/// <see cref="PlayerIdentity.Key"/> (server and character) unless <c>spellbook.sharechar</c> drops the server.</summary>
internal static class SpellbookStore
{
    internal const int MaxRadialPages = 8;
    internal const int RadialWedges = 8;
    internal const int MaxLoadoutEntries = SpellbookSnapshot.MaxLevels * SpellbookSnapshot.MaxLevelSlots;
    internal const int MaxRadialSlots = MaxRadialPages * RadialWedges;
    internal const int CodecBufSize = 4096;
    internal const int MaxBuffSteps = 64;
    /// <summary>The server half of a key shared by every server; no address sanitizes to it.</summary>
    internal const string SharedServerSeg = "all_servers";
    /// <summary>What an empty sequence is stored as, so a bag entry never holds an empty value; it decodes to no steps.</summary>
    private const string EmptySeq = "-";

    private sealed class StoreState
    {
        /// <summary>The shared key whose first-use copy has already been looked at.</summary>
        public string AdoptedId = "";
    }

    private static readonly StoreState _st = new();

    /// <summary>Sanitize a profile or loadout name into a safe <c>cx.cfg</c> bag key segment.</summary>
    internal static string SafeKey(string raw, int maxLen = 48) => RustHost.SpellSafeKey(raw, maxLen);

    /// <summary>Build a collision-free <c>cx.cfg</c> key segment preserving BOTH server and character from
    /// <see cref="PlayerIdentity.Key"/> (<c>server|character</c>), appending a short FNV-1a hash whenever either
    /// segment is truncated.</summary>
    /// <remarks>With <c>spellbook.sharechar</c> on and a character in the key, the server half is
    /// <see cref="SharedServerSeg"/> for every server, and the first use of that key copies this server's entries to it.</remarks>
    internal static string IdentityKey(string charKey)
    {
        string own = ServerIdentityKey(charKey);
        if (!SpellbookKnobs.ShareServers.V) return own;
        string shared = SharedIdentityKey(charKey);
        if (shared.Length == 0) return own;
        if (!string.Equals(_st.AdoptedId, shared, StringComparison.Ordinal))
        {
            _st.AdoptedId = shared;
            AdoptInto(shared, own);
        }
        return shared;
    }

    /// <summary>The key every server shares for <paramref name="charKey"/>'s character, or "" when the key names none.</summary>
    internal static string SharedIdentityKey(string charKey)
    {
        if (string.IsNullOrWhiteSpace(charKey)) return "";
        int sep = charKey.IndexOf(PlayerIdentity.Sep, StringComparison.Ordinal);
        if (sep < 0) return "";
        string chr = charKey[(sep + PlayerIdentity.Sep.Length)..];
        if (string.IsNullOrWhiteSpace(chr)) return "";
        string combined = SharedServerSeg + "__" + SafeKey(chr, 24);
        if (chr.Length > 24)
            combined += "_" + Fnv1aHex(chr);
        return combined;
    }

    /// <summary>Forget which shared key was last looked at, so the next <see cref="IdentityKey"/> looks again.</summary>
    internal static void ResetAdoption() => _st.AdoptedId = "";

    /// <summary>Copy <paramref name="fromId"/>'s entries to <paramref name="toId"/> in every bag where
    /// <paramref name="toId"/> has none yet. The source keeps its entries, so turning sharing off loses nothing.</summary>
    internal static void AdoptInto(string toId, string fromId)
    {
        if (string.Equals(toId, fromId, StringComparison.OrdinalIgnoreCase)) return;
        AdoptBag(SpellbookKnobs.MemLoadouts, toId, fromId);
        AdoptRadial(toId, fromId);
        AdoptBag(SpellbookKnobs.Exclusions, toId, fromId);
        AdoptBag(SpellbookKnobs.BuffSeqs, toId, fromId);
        AdoptBag(SpellbookKnobs.BuffActive, toId, fromId);
    }

    /// <summary>Radial slots and page names are one record in two bags, so they are copied together or not at all.</summary>
    private static void AdoptRadial(string toId, string fromId)
    {
        if (BagHasIdentity(SpellbookKnobs.RadialProfiles, toId) || BagHasIdentity(SpellbookKnobs.RadialPages, toId)) return;
        AdoptBag(SpellbookKnobs.RadialProfiles, toId, fromId);
        AdoptBag(SpellbookKnobs.RadialPages, toId, fromId);
    }

    private static bool OwnedBy(string key, string full)
        => key.Length == full.Length
            ? string.Equals(key, full, StringComparison.OrdinalIgnoreCase)
            : key.Length > full.Length && key[full.Length] == '.' && key.StartsWith(full, StringComparison.OrdinalIgnoreCase);

    private static bool BagHasIdentity(KnobBag bag, string id)
    {
        string full = bag.Prefix + "." + id;
        foreach (var kv in bag.Pairs)
            if (OwnedBy(kv.Key, full)) return true;
        return false;
    }

    private static void AdoptBag(KnobBag bag, string toId, string fromId)
    {
        if (BagHasIdentity(bag, toId)) return;
        string from = bag.Prefix + "." + fromId;
        string to = bag.Prefix + "." + toId;
        List<KeyValuePair<string, string>>? list = null;
        foreach (var kv in bag.Pairs)
        {
            if (!OwnedBy(kv.Key, from)) continue;
            list ??= new List<KeyValuePair<string, string>>(bag.Pairs);
            list.Add(new KeyValuePair<string, string>(to + kv.Key[from.Length..], kv.Value));
        }
        if (list != null) bag.Replace(list);
    }

    /// <summary>The per-server key: both server and character of <paramref name="charKey"/>.</summary>
    internal static string ServerIdentityKey(string charKey)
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
        => RustHost.SpellFnv1aUtf16(s).ToString("x8", System.Globalization.CultureInfo.InvariantCulture);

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
        => BagSubKeysWithPrefix(SpellbookKnobs.MemLoadouts, $"{IdentityKey(charKey)}.c{classId}.");

    internal static void SaveMemLoadout(string charKey, byte classId, string name, ReadOnlySpan<CxLoadoutEntry> entries)
    {
        string key = $"{IdentityKey(charKey)}.c{classId}.{SafeKey(name)}";
        int cap = Math.Max(CodecBufSize, entries.Length * 20);
        byte[] buf = new byte[cap];
        int n = RustHost.SpellEncodeLoadout(entries, buf);
        BagSet(SpellbookKnobs.MemLoadouts, key, Encoding.ASCII.GetString(buf, 0, n));
    }

    internal static int LoadMemLoadout(string charKey, byte classId, string name, Span<CxLoadoutEntry> dst)
    {
        string key = $"{IdentityKey(charKey)}.c{classId}.{SafeKey(name)}";
        string? raw = BagGet(SpellbookKnobs.MemLoadouts, key);
        if (string.IsNullOrEmpty(raw)) return 0;
        byte[] bytes = Encoding.ASCII.GetBytes(raw);
        return RustHost.SpellDecodeLoadout(bytes, dst);
    }

    internal static void DeleteMemLoadout(string charKey, byte classId, string name)
    {
        string key = $"{IdentityKey(charKey)}.c{classId}.{SafeKey(name)}";
        BagRemove(SpellbookKnobs.MemLoadouts, key);
    }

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

    private static bool IsHex8(ReadOnlySpan<char> span) => RustHost.SpellIsHex8(span);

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

    // ---- Auto-buff Sequences ----

    internal static List<string> ListBuffSeqs(string charKey)
        => BagSubKeysWithPrefix(SpellbookKnobs.BuffSeqs, Prefix(charKey));

    internal static void SaveBuffSeq(string charKey, string name, ReadOnlySpan<CxBuffStep> steps)
    {
        Span<byte> buf = stackalloc byte[CodecBufSize];
        int n = RustHost.SpellEncodeBuffSeq(steps, buf);
        BagSet(SpellbookKnobs.BuffSeqs, Prefix(charKey) + SafeKey(name), n == 0 ? EmptySeq : Encoding.ASCII.GetString(buf[..n]));
    }

    internal static int LoadBuffSeq(string charKey, string name, Span<CxBuffStep> dst)
    {
        string? raw = BagGet(SpellbookKnobs.BuffSeqs, Prefix(charKey) + SafeKey(name));
        if (string.IsNullOrEmpty(raw)) return 0;
        return RustHost.SpellDecodeBuffSeq(Encoding.ASCII.GetBytes(raw), dst);
    }

    internal static void DeleteBuffSeq(string charKey, string name)
        => BagRemove(SpellbookKnobs.BuffSeqs, Prefix(charKey) + SafeKey(name));

    /// <summary>The sequence the Buffs tab last had selected, or "" when none was saved.</summary>
    internal static string LoadActiveBuffSeq(string charKey)
        => BagGet(SpellbookKnobs.BuffActive, IdentityKey(charKey)) ?? "";

    internal static void SaveActiveBuffSeq(string charKey, string name)
    {
        if (name.Length == 0) BagRemove(SpellbookKnobs.BuffActive, IdentityKey(charKey));
        else BagSet(SpellbookKnobs.BuffActive, IdentityKey(charKey), SafeKey(name));
    }

    // ---- Quickcast Exclusions (for Sorcerers/casters hiding adventure-irrelevant spells) ----

    internal static void LoadExclusions(string charKey, HashSet<uint> dst)
    {
        dst.Clear();
        string? raw = BagGet(SpellbookKnobs.Exclusions, IdentityKey(charKey));
        if (string.IsNullOrEmpty(raw)) return;
        int cap = Math.Max(64, raw.Length / 2 + 1);
        Span<uint> buf = cap <= 256 ? stackalloc uint[cap] : new uint[cap];
        int n = RustHost.SpellDecodeExclusions(raw, buf);
        for (int i = 0; i < n; i++) dst.Add(buf[i]);
    }

    internal static void SaveExclusions(string charKey, HashSet<uint> set)
    {
        string key = IdentityKey(charKey);
        if (set.Count == 0) { BagRemove(SpellbookKnobs.Exclusions, key); return; }
        uint[] arr = new uint[set.Count];
        set.CopyTo(arr);
        BagSet(SpellbookKnobs.Exclusions, key, RustHost.SpellEncodeExclusions(arr));
    }
}
