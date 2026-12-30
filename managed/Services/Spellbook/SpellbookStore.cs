using System;
using System.Collections.Generic;
using System.Text;
using CX.Framework;

namespace CX.Services.Spellbook;

/// <summary>Per-character persistence for Spellbook Memorization Loadouts, Multi-Page Spell Radial Profiles,
/// Quickcast Exclusions, and Auto-buff Sequences, backed by Rust codecs and <see cref="KnobBag"/>. Entries
/// are keyed by <see cref="IdentityKey"/>: the server's host, without its port, and the character.</summary>
internal static class SpellbookStore
{
    internal const int MaxRadialPages = 8;
    internal const int RadialWedges = 8;
    internal const int MaxLoadoutEntries = SpellbookSnapshot.MaxLevels * SpellbookSnapshot.MaxLevelSlots;
    internal const int MaxRadialSlots = MaxRadialPages * RadialWedges;
    internal const int CodecBufSize = 4096;
    internal const int MaxBuffSteps = 64;
    /// <summary>What an empty sequence is stored as, so a bag entry never holds an empty value; it decodes to no steps.</summary>
    private const string EmptySeq = "-";

    private const int MaxPortDigits = 5;
    /// <summary>Marks a vault file in a stored key. <see cref="SafeKey"/> never writes it, so no name can hold it.</summary>
    private const string VaultMark = "~";

    private sealed class StoreState
    {
        /// <summary>The key whose per-port entries this session has already looked for.</summary>
        public string MigratedId = "";
        /// <summary>The character and shown name <see cref="AdoptName"/> last looked at.</summary>
        public string AdoptedKey = "", AdoptedName = "";
        public int Adoptions;
    }

    private static readonly StoreState _st = new();

    /// <summary>Sanitize a profile or loadout name into a safe <c>cx.cfg</c> bag key segment.</summary>
    internal static string SafeKey(string raw, int maxLen = 48) => RustHost.SpellSafeKey(raw, maxLen);

    /// <summary>The <c>cx.cfg</c> key segment a character's data is filed under: the server's host and the
    /// character of <see cref="PlayerIdentity.Key()"/> (<c>host:port|character</c>). The port is left out, so the
    /// servers one world runs on one address share a character's data. The first use in a session brings over what
    /// older builds filed per port.</summary>
    internal static string IdentityKey(string charKey)
    {
        string id = HostIdentityKey(charKey);
        if (!string.Equals(_st.MigratedId, id, StringComparison.Ordinal))
        {
            _st.MigratedId = id;
            MigrateLegacy(charKey, id);
        }
        return id;
    }

    /// <summary><see cref="IdentityKey"/> without the migration: the key alone, touching no bag. An FNV-1a hash is
    /// appended whenever either half is truncated, or a vault file holds what <see cref="SafeKey"/> does not write.</summary>
    internal static string HostIdentityKey(string charKey)
    {
        if (string.IsNullOrWhiteSpace(charKey)) return "default";
        int sep = charKey.IndexOf(PlayerIdentity.Sep, StringComparison.Ordinal);
        if (sep < 0)
            return SafeKey(charKey);
        string host = StripPort(charKey[..sep]);
        string chr = charKey[(sep + PlayerIdentity.Sep.Length)..];
        bool vault = PlayerIdentity.IsVaultKey(charKey);
        string named = vault ? chr[PlayerIdentity.VaultMark.Length..] : chr;
        string safe = SafeKey(named, 24);
        string combined = SafeKey(host, 24) + "__" + (vault ? VaultMark : "") + safe;
        if (host.Length > 24 || named.Length > 24 || (vault && safe != named))
            combined += "_" + Fnv1aHex(host + PlayerIdentity.Sep + chr);
        return combined;
    }

    /// <summary>The key builds before the port was dropped filed the same character under: server address with
    /// its port, and character.</summary>
    internal static string LegacyIdentityKey(string charKey)
    {
        if (string.IsNullOrWhiteSpace(charKey)) return "default";
        int sep = charKey.IndexOf(PlayerIdentity.Sep, StringComparison.Ordinal);
        if (sep < 0)
            return SafeKey(charKey);
        string srv = charKey[..sep];
        string chr = charKey[(sep + PlayerIdentity.Sep.Length)..];
        string combined = SafeKey(srv, 24) + "__" + SafeKey(chr, 24);
        if (srv.Length > 24 || chr.Length > 24)
            combined += "_" + Fnv1aHex(charKey);
        return combined;
    }

    /// <summary><paramref name="server"/> without a trailing <c>:port</c> (one to five digits), else unchanged.</summary>
    internal static string StripPort(string server)
    {
        int colon = server.LastIndexOf(':');
        int digits = server.Length - colon - 1;
        if (colon <= 0 || digits < 1 || digits > MaxPortDigits) return server;
        for (int i = colon + 1; i < server.Length; i++)
            if (!char.IsAsciiDigit(server[i])) return server;
        return server[..colon];
    }

    /// <summary>Make the next <see cref="IdentityKey"/> and <see cref="AdoptName"/> look again, as a new session does.</summary>
    internal static void ForgetMigrationCache() => _st.MigratedId = _st.AdoptedKey = _st.AdoptedName = "";

    /// <summary>Counts the times <see cref="AdoptName"/> added entries: what was loaded for the key before is stale.</summary>
    internal static int Adoptions => _st.Adoptions;

    /// <summary>Copy what is filed under the name a vault character shows now to its own key, once per name. Older
    /// builds filed everything by name, so each disguise had a set of its own; an entry the character already holds
    /// is never replaced, and the name's entries stay where they were.</summary>
    internal static void AdoptName(string charKey, string nameKey)
    {
        if (string.Equals(_st.AdoptedKey, charKey, StringComparison.Ordinal)
            && string.Equals(_st.AdoptedName, nameKey, StringComparison.Ordinal)) return;
        _st.AdoptedKey = charKey;
        _st.AdoptedName = nameKey;
        if (!PlayerIdentity.IsVaultKey(charKey) || !PlayerIdentity.HasCharacter(nameKey)) return;
        string from = IdentityKey(nameKey), to = IdentityKey(charKey);
        string mark = to + "." + from;
        if (BagGet(SpellbookKnobs.Migrated, mark) != null) return;
        KnobBag[] bags = MigratedBags();
        if (!Array.Exists(bags, bag => Array.Exists(bag.Pairs, kv => OwnedBy(kv.Key, bag.Prefix + "." + from)))) return;
        foreach (KnobBag bag in bags) CopyMissing(bag, to, from);
        BagSet(SpellbookKnobs.Migrated, mark, "1");
        _st.Adoptions++;
    }

    /// <summary>Copy what older builds filed under this host's per-port keys for the same character to
    /// <paramref name="id"/>, once per character: the <c>mg</c> bag records that it ran, so an entry the player
    /// deletes later is not copied back. The current server's entries are copied first and an entry already under
    /// <paramref name="id"/> is never replaced, so on a name both servers used the current server's wins. The
    /// per-port entries stay where they were.</summary>
    private static void MigrateLegacy(string charKey, string id)
    {
        int sep = charKey.IndexOf(PlayerIdentity.Sep, StringComparison.Ordinal);
        if (sep < 0 || PlayerIdentity.IsVaultKey(charKey)) return;   // those builds knew no vault files
        string srv = charKey[..sep];
        string host = StripPort(srv);
        string chr = charKey[(sep + PlayerIdentity.Sep.Length)..];
        if (host.Length == srv.Length || string.IsNullOrWhiteSpace(chr)) return;
        if (BagGet(SpellbookKnobs.Migrated, id) != null) return;

        var legacy = new List<string>();
        string own = LegacyIdentityKey(charKey);
        string hostSeg = SafeKey(host, 24), chrSeg = SafeKey(chr, 24);
        foreach (KnobBag bag in MigratedBags())
        {
            string prefix = bag.Prefix + ".";
            foreach (var kv in bag.Pairs)
            {
                if (!kv.Key.StartsWith(prefix, StringComparison.OrdinalIgnoreCase)) continue;
                int end = kv.Key.IndexOf('.', prefix.Length);
                string cand = end < 0 ? kv.Key[prefix.Length..] : kv.Key[prefix.Length..end];
                if (!IsPerPortKeyOf(cand, hostSeg, chrSeg) && !string.Equals(cand, own, StringComparison.OrdinalIgnoreCase)) continue;
                if (string.Equals(cand, id, StringComparison.OrdinalIgnoreCase)) continue;
                if (!legacy.Exists(l => string.Equals(l, cand, StringComparison.OrdinalIgnoreCase))) legacy.Add(cand);
            }
        }
        if (legacy.Count == 0) return;
        legacy.Sort((a, b) =>
        {
            bool aOwn = string.Equals(a, own, StringComparison.OrdinalIgnoreCase), bOwn = string.Equals(b, own, StringComparison.OrdinalIgnoreCase);
            return aOwn != bOwn ? (aOwn ? -1 : 1) : string.Compare(a, b, StringComparison.OrdinalIgnoreCase);
        });
        foreach (KnobBag bag in MigratedBags())
            foreach (string from in legacy)
                CopyMissing(bag, id, from);
        BagSet(SpellbookKnobs.Migrated, id, "1");
    }

    private static KnobBag[] MigratedBags() => new[]
    {
        SpellbookKnobs.MemLoadouts, SpellbookKnobs.RadialProfiles, SpellbookKnobs.RadialPages,
        SpellbookKnobs.Exclusions, SpellbookKnobs.BuffSeqs, SpellbookKnobs.BuffActive, SpellbookKnobs.BuffKeys,
    };

    /// <summary>True when <paramref name="cand"/> is a key older builds made for this character on some port of
    /// this host: <c>host_port__character</c>, with the hash a truncated character name carries.</summary>
    internal static bool IsPerPortKeyOf(string cand, string hostSeg, string chrSeg)
    {
        int split = cand.IndexOf("__", StringComparison.Ordinal);
        if (split < 0) return false;
        ReadOnlySpan<char> srv = cand.AsSpan(0, split), rest = cand.AsSpan(split + 2);
        int digits = srv.Length - hostSeg.Length - 1;
        if (digits < 1 || digits > MaxPortDigits || srv[hostSeg.Length] != '_'
            || !srv.StartsWith(hostSeg, StringComparison.OrdinalIgnoreCase)) return false;
        for (int i = hostSeg.Length + 1; i < srv.Length; i++)
            if (!char.IsAsciiDigit(srv[i])) return false;
        if (rest.Equals(chrSeg, StringComparison.OrdinalIgnoreCase)) return true;
        return rest.Length == chrSeg.Length + 9 && rest[chrSeg.Length] == '_'
            && rest.StartsWith(chrSeg, StringComparison.OrdinalIgnoreCase) && IsHex8(rest[^8..]);
    }

    private static bool OwnedBy(string key, string full)
        => key.Length == full.Length
            ? string.Equals(key, full, StringComparison.OrdinalIgnoreCase)
            : key.Length > full.Length && key[full.Length] == '.' && key.StartsWith(full, StringComparison.OrdinalIgnoreCase);

    /// <summary>Copy each of <paramref name="fromId"/>'s entries whose name <paramref name="toId"/> does not hold yet.</summary>
    private static void CopyMissing(KnobBag bag, string toId, string fromId)
    {
        string from = bag.Prefix + "." + fromId;
        string to = bag.Prefix + "." + toId;
        KeyValuePair<string, string>[] pairs = bag.Pairs;
        List<KeyValuePair<string, string>>? list = null;
        foreach (var kv in pairs)
        {
            if (!OwnedBy(kv.Key, from)) continue;
            string target = to + kv.Key[from.Length..];
            bool held = false;
            foreach (var have in (IEnumerable<KeyValuePair<string, string>>?)list ?? pairs)
                if (string.Equals(have.Key, target, StringComparison.OrdinalIgnoreCase)) { held = true; break; }
            if (held) continue;
            list ??= new List<KeyValuePair<string, string>>(pairs);
            list.Add(new KeyValuePair<string, string>(target, kv.Value));
        }
        if (list != null) bag.Replace(list);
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
            charPart = clean[(sep + 2)..].Replace(VaultMark, "").Replace('_', ' ').Trim();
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
    {
        BagRemove(SpellbookKnobs.BuffSeqs, Prefix(charKey) + SafeKey(name));
        BagRemove(SpellbookKnobs.BuffKeys, Prefix(charKey) + SafeKey(name));
    }

    /// <summary>The key or chord that runs sequence <paramref name="name"/>, as <see cref="KeyNames.ParseChord"/>
    /// reads it, or "" when it has none.</summary>
    internal static string LoadBuffKey(string charKey, string name)
        => BagGet(SpellbookKnobs.BuffKeys, Prefix(charKey) + SafeKey(name)) ?? "";

    internal static void SaveBuffKey(string charKey, string name, string chord)
    {
        if (chord.Length == 0) BagRemove(SpellbookKnobs.BuffKeys, Prefix(charKey) + SafeKey(name));
        else BagSet(SpellbookKnobs.BuffKeys, Prefix(charKey) + SafeKey(name), chord);
    }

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

    /// <summary>Whether the <paramref name="meta"/> form of a spell is hidden from Quickcast.</summary>
    internal static bool IsExcluded(HashSet<uint> set, uint spellId, byte meta)
        => set.Count > 0 && (set.Contains(spellId) || set.Contains(RustHost.SpellExclusionFormKey(spellId, meta)));

    /// <summary>Hide or show one form of a spell, or every form when <paramref name="whole"/>.</summary>
    internal static void ToggleExclusion(HashSet<uint> set, uint spellId, byte meta, bool whole)
    {
        uint[] now = new uint[set.Count];
        set.CopyTo(now);
        set.Clear();
        set.UnionWith(RustHost.SpellExclusionToggle(now, spellId, meta, whole));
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
