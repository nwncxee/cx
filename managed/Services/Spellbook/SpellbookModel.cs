using System;
using System.Collections.Generic;
using System.Numerics;

namespace CX.Services.Spellbook;

/// <summary>Target kind constants matching <c>rust/cx_core/src/spellbook.rs</c>.</summary>
internal static class SpellTargetKind
{
    public const byte None = 0;
    public const byte Self = 1;
    public const byte Friend = 2;
    public const byte Neutral = 3;
    public const byte Hostile = 4;
    public const byte Ground = 5;
    public const byte Item = 6;
    public const byte Door = 7;
    public const byte Placeable = 8;
}

/// <summary>Contextual relevance constants matching <c>rust/cx_core/src/spellbook.rs</c>.</summary>
internal static class SpellRelevance
{
    public const byte Incompatible = 0;
    public const byte Allowed = 1;
    public const byte Recommended = 2;
}

/// <summary>Cast dispatch constants matching <c>rust/cx_core/src/spellbook.rs</c>.</summary>
internal static class SpellDispatch
{
    public const byte OnTarget = 0;
    public const byte OnSelf = 1;
    public const byte Cursor = 2;
}

/// <summary>Quickcast visibility constants matching <c>rust/cx_core/src/spellbook.rs</c>.</summary>
internal static class QcVis
{
    public const byte Hidden = 0;
    public const byte Dimmed = 1;
    public const byte Normal = 2;
    public const byte Highlighted = 3;
}

/// <summary>Hak-overridable GUI sound resrefs matching stock NWN client spellbook &amp; radial cues.</summary>
internal static class SpellSounds
{
    public const string Button = "gui_button";
    public const string Empty = "gui_empty";
    public const string Cast = "gui_radial_slect";
    public const string QuickAdd = "gui_quick_add";
    public const string QuickErase = "gui_quick_erase";
    public const string SpellMem = "gui_spell_mem";
    public const string SpellErase = "gui_spell_erase";
    public const string LearnSpell = "gui_learnspell";
    public const string Scroll = "gui_scroll";
    public const string Hilite = "gui_inv_hilite";
}

/// <summary>Metamagic bit flags, engine-fixed feat IDs, and data-driven TLK / 2DA label tables.</summary>
internal static class MetaMagicDef
{
    public const byte None = 0;
    public const byte Empower = 1;
    public const byte Extend = 2;
    public const byte Maximize = 4;
    public const byte Quicken = 8;
    public const byte Silent = 16;
    public const byte Still = 32;

    /// <summary>Engine-fixed metamagic bit flags (<c>CNWRules::GetMetaMagicLevelCost</c>).</summary>
    public static readonly byte[] Bits = { None, Empower, Extend, Maximize, Quicken, Silent, Still };
    /// <summary>Engine-fixed metamagic feat IDs (<c>CPanelSpellbook</c>, <c>CClientSpellMenu</c>).</summary>
    public static readonly ushort[] FeatIds = { 0, 11, 12, 25, 29, 33, 37 };
    /// <summary>Stock <c>CPanelSpellbook</c> TLK strrefs (0x104b2..0x104b7) for concise localized metamagic labels.</summary>
    public static readonly uint[] MetaTlkStrRefs = { 66744u, 66738u, 66739u, 66740u, 66741u, 66742u, 66743u };
    /// <summary>Stock <c>feat.2da</c> Name strrefs for the six metamagic feats; divergence signals a module <c>feat.2da</c> override.</summary>
    public static readonly uint[] StockFeatStrRefs = { 0u, 209u, 293u, 413u, 216u, 218u, 220u };

    private static readonly string[] FallbackNames = { "Normal", "Empower", "Extend", "Maximize", "Quicken", "Silent", "Still" };
    private static readonly string[] FallbackSchools =
    {
        "Universal", "Abjuration", "Conjuration", "Divination", "Enchantment",
        "Evocation", "Illusion", "Necromancy", "Transmutation",
    };

    private static readonly string[] CachedSignedCosts = BuildSignedCostCache();

    /// <summary>Lifetime owner for live TLK / <c>feat.2da</c> / <c>SpellSchools.2DA</c> label caches.</summary>
    private sealed class LabelState
    {
        public string[] Names = new string[7];
        public string[] ShortTags = new string[7];
        public string[] ShortLetters = new string[7];
        public string[] PillLong = new string[7];
        public string[] PillShort = new string[7];
        public string[] SchoolNames = Array.Empty<string>();
        public string[] SchoolShorts = Array.Empty<string>();
        public int Version;

        public LabelState()
        {
            ApplyMeta(FallbackNames);
            ApplySchools(FallbackSchools, null);
        }

        public void ApplyMeta(string[] names)
        {
            var resolved = new string[7];
            for (int i = 0; i < 7; i++)
                resolved[i] = i < names.Length && !string.IsNullOrWhiteSpace(names[i]) ? names[i].Trim() : FallbackNames[i];

            var shortTags = new string[7];
            var shortLetters = new string[7];
            var pillLong = new string[7];
            var pillShort = new string[7];
            shortTags[0] = "";
            shortLetters[0] = "";
            pillLong[0] = MakePrefixTag(resolved[0], 4);
            pillShort[0] = FirstUpperLetter(resolved[0]);

            var usedTags = new HashSet<string>(StringComparer.OrdinalIgnoreCase);
            var usedLetters = new HashSet<char>();
            for (int i = 1; i < 7; i++)
            {
                string tag = DeriveUniqueTag(resolved[i], 3, usedTags);
                char letter = DeriveUniqueLetter(resolved[i], usedLetters);
                string letterStr = letter.ToString();
                shortTags[i] = tag;
                shortLetters[i] = letterStr;
                pillLong[i] = tag;
                pillShort[i] = letterStr;
            }

            Names = resolved;
            ShortTags = shortTags;
            ShortLetters = shortLetters;
            PillLong = pillLong;
            PillShort = pillShort;
            Version++;
        }

        public void ApplySchools(string[] names, string[]? letters)
        {
            int count = Math.Max(names.Length, FallbackSchools.Length);
            var resolved = new string[count];
            var shorts = new string[count];
            for (int i = 0; i < count; i++)
            {
                string n = i < names.Length && !string.IsNullOrWhiteSpace(names[i])
                    ? names[i].Trim()
                    : (i < FallbackSchools.Length ? FallbackSchools[i] : $"School {i}");
                resolved[i] = n;
                string ltr = letters != null && i < letters.Length && !string.IsNullOrWhiteSpace(letters[i])
                    ? letters[i].Trim()
                    : "";
                shorts[i] = n.Length >= 3 ? MakePrefixTag(n, 3) : (ltr.Length > 0 ? ltr : n);
            }
            SchoolNames = resolved;
            SchoolShorts = shorts;
            Version++;
        }
    }

    private static readonly LabelState _labels = new();

    /// <summary>Monotonic revision bumped whenever live TLK / 2DA labels are reloaded.</summary>
    public static int LabelVersion => _labels.Version;

    /// <summary>Live metamagic display names indexed by <see cref="Bits"/> (0 = Normal, 1..6 = metamagic feats).</summary>
    public static string[] Names => _labels.Names;
    /// <summary>Derived short metamagic tags (empty for index 0).</summary>
    public static string[] ShortTags => _labels.ShortTags;
    /// <summary>Derived unique single-letter metamagic badges (empty for index 0).</summary>
    public static string[] ShortLetters => _labels.ShortLetters;

    /// <summary>Update metamagic names from live TLK / <c>feat.2da</c> entries and regenerate short tags/letters.</summary>
    public static void SetMetaLabels(string[] names) => _labels.ApplyMeta(names);

    /// <summary>Update spell school names from live <c>SpellSchools.2DA</c> + TLK entries.</summary>
    public static void SetSchoolLabels(string[] names, string[]? letters = null) => _labels.ApplySchools(names, letters);

    /// <summary>Reset cached metamagic and spell school labels to fallback defaults (e.g. on ruleset reload).</summary>
    public static void ResetLabels()
    {
        _labels.ApplyMeta(FallbackNames);
        _labels.ApplySchools(FallbackSchools, null);
    }

    /// <summary>True when <paramref name="meta"/> is 0 (normal) or a single NWN metamagic bit.</summary>
    public static bool IsValidSingle(byte meta) => CX.Framework.RustHost.SpellMetaValidSingle(meta);

    /// <summary>Compact pill label for index <paramref name="index"/> in <see cref="Bits"/> (including index 0 = Normal).</summary>
    public static string PillLong(int index)
        => (uint)index < (uint)_labels.PillLong.Length ? _labels.PillLong[index] : "";

    /// <summary>Single-letter pill label for index <paramref name="index"/> in <see cref="Bits"/> (including index 0 = Normal).</summary>
    public static string PillShort(int index)
        => (uint)index < (uint)_labels.PillShort.Length ? _labels.PillShort[index] : "";

    /// <summary>Format a signed metamagic slot cost (e.g. <c>"+2"</c>, <c>"+0"</c>, <c>"-1"</c>), zero-alloc for <c>-9..+9</c>.</summary>
    public static string FormatCost(sbyte cost)
    {
        int idx = cost + 9;
        if ((uint)idx < (uint)CachedSignedCosts.Length) return CachedSignedCosts[idx];
        return cost >= 0 ? $"+{cost}" : cost.ToString(System.Globalization.CultureInfo.InvariantCulture);
    }

    public static string ShortTag(byte meta)
    {
        if (meta == 0) return "";
        string[] tags = _labels.ShortTags;
        for (int i = 1; i < Bits.Length; i++)
            if (Bits[i] == meta) return tags[i];
        return "";
    }

    /// <summary>Single-character metamagic badge derived from live metamagic names (stock: E/X/M/Q/S/T).</summary>
    public static string ShortLetter(byte meta)
    {
        if (meta == 0) return "";
        string[] letters = _labels.ShortLetters;
        for (int i = 1; i < Bits.Length; i++)
            if (Bits[i] == meta) return letters[i];
        return "";
    }

    /// <summary>Full metamagic name from TLK / <c>feat.2da</c>, or empty for normal/invalid masks.</summary>
    public static string FullName(byte meta)
    {
        if (meta == 0) return "";
        string[] names = _labels.Names;
        for (int i = 1; i < Bits.Length; i++)
            if (Bits[i] == meta) return names[i];
        return "";
    }

    /// <summary>Append a short metamagic tag such as <c>" (Ext)"</c> when <paramref name="meta"/> is a valid metamagic bit.</summary>
    public static string FormatSpellName(string name, byte meta)
    {
        if (meta == 0 || !IsValidSingle(meta)) return name;
        string tag = ShortTag(meta);
        return tag.Length > 0 ? $"{name} ({tag})" : name;
    }

    public static string SchoolName(byte school)
    {
        string[] schools = _labels.SchoolNames;
        if (school < schools.Length) return schools[school];
        return schools.Length > 0 ? schools[0] : "";
    }

    public static string SchoolShort(byte school)
    {
        string[] shorts = _labels.SchoolShorts;
        if (school < shorts.Length) return shorts[school];
        return shorts.Length > 0 ? shorts[0] : "";
    }

    private static string[] BuildSignedCostCache()
    {
        var arr = new string[19]; // -9..+9
        for (int c = -9; c <= 9; c++)
            arr[c + 9] = c >= 0 ? $"+{c}" : c.ToString(System.Globalization.CultureInfo.InvariantCulture);
        return arr;
    }

    private static string MakePrefixTag(string name, int maxLen)
    {
        Span<char> buf = stackalloc char[maxLen];
        int w = 0;
        for (int i = 0; i < name.Length && w < maxLen; i++)
        {
            char c = name[i];
            if (char.IsLetterOrDigit(c)) buf[w++] = c;
        }
        return w > 0 ? new string(buf[..w]) : name;
    }

    private static string FirstUpperLetter(string name)
    {
        for (int i = 0; i < name.Length; i++)
            if (char.IsLetterOrDigit(name[i])) return char.ToUpperInvariant(name[i]).ToString();
        return "N";
    }

    private static string DeriveUniqueTag(string name, int maxLen, HashSet<string> used)
    {
        string baseTag = MakePrefixTag(name, maxLen);
        if (used.Add(baseTag)) return baseTag;
        if (baseTag.Length >= 2)
        {
            for (int i = maxLen; i < name.Length; i++)
            {
                char c = name[i];
                if (!char.IsLetterOrDigit(c)) continue;
                string alt = string.Concat(baseTag.AsSpan(0, baseTag.Length - 1), c.ToString());
                if (used.Add(alt)) return alt;
            }
        }
        used.Add(baseTag);
        return baseTag;
    }

    private static char DeriveUniqueLetter(string name, HashSet<char> used)
    {
        char fallback = '?';
        for (int i = 0; i < name.Length; i++)
        {
            char c = name[i];
            if (!char.IsLetterOrDigit(c)) continue;
            char up = char.ToUpperInvariant(c);
            if (fallback == '?') fallback = up;
            if (used.Add(up)) return up;
        }
        return fallback;
    }

    public static (float R, float G, float B) SchoolColor(byte school) => school switch
    {
        1 => (0.45f, 0.72f, 0.96f), // Abjuration - sky blue
        2 => (0.94f, 0.74f, 0.32f), // Conjuration - amber
        3 => (0.82f, 0.88f, 0.96f), // Divination - silver
        4 => (0.88f, 0.52f, 0.88f), // Enchantment - orchid
        5 => (0.96f, 0.44f, 0.36f), // Evocation - crimson
        6 => (0.64f, 0.56f, 0.96f), // Illusion - violet
        7 => (0.50f, 0.84f, 0.54f), // Necromancy - sickly green
        8 => (0.92f, 0.62f, 0.38f), // Transmutation - copper
        _ => (0.72f, 0.72f, 0.72f),
    };
}

/// <summary>Cached static metadata for one spell from <c>CNWSpell</c> + TLK.</summary>
internal sealed class SpellInfo
{
    public uint SpellId;
    public string Name = "";
    public string Desc = "";
    public string Icon = "";
    public byte School;
    public string Range = "";
    public string Vs = "";
    public ushort TargetType;
    public byte InnateLevel;
    public byte AllowedMeta;
    public bool Hostile;
    public bool Spontaneous;
    public bool Defined;
    /// <summary>Master spell ID from <c>CNWSpell::m_nMasterSpell</c> (<c>uint.MaxValue</c> when unset in tests, meaning self).</summary>
    public uint MasterSpellId = uint.MaxValue;
    /// <summary>Data-driven sub-radial spell IDs from <c>CNWSpell::m_pSubRadialSpell</c> (<c>SubRadSpell1..8</c>).</summary>
    public uint[] SubSpells = Array.Empty<uint>();
    /// <summary>The spell's <c>FeatID</c> cell. On a sub-radial spell of a feat's spell, its high word is the
    /// sub-feat the engine sends with the feat.</summary>
    public uint FeatId;
    public byte[] NameUtf8 = Array.Empty<byte>();

    /// <summary>Effective master spell ID (equals <see cref="SpellId"/> for non-sub-radial spells).</summary>
    public uint EffectiveMasterId => MasterSpellId == uint.MaxValue ? SpellId : MasterSpellId;
    /// <summary>True when <c>spells.2da</c> defines one or more sub-radial spell selections for this spell.</summary>
    public bool HasSubSpells => SubSpells.Length > 0;
}

/// <summary>One known spell entry for a class &amp; level (may be a domain spell).</summary>
internal readonly record struct KnownSpellItem(uint SpellId, bool IsDomain, byte BaseLevel);

/// <summary>One memorized spell slot for a prepared caster.</summary>
internal readonly record struct MemSlotItem(byte SlotIdx, uint SpellId, byte Meta, bool IsDomain, bool Readied)
{
    public bool IsEmpty => SpellId == uint.MaxValue;
}

/// <summary>Snapshot of one spellcasting class on the player creature.</summary>
internal sealed class CasterClassView
{
    public byte MultiClassIdx;
    public byte ClassId;
    public string ClassName = "";
    public byte ClassLevel;
    public bool MemorizesSpells;
    public bool SpellbookRestricted;
    public bool PickDomains;
    public byte School;
    public byte Domain1;
    public byte Domain2;
    public int MaxDisplayLevel;
    public readonly byte[] SpellsPerDayLeft = new byte[10];
    public readonly bool[] MinAbilityMet = new bool[10];
    public readonly List<KnownSpellItem>[] Known = CreateLists<KnownSpellItem>(10);
    public readonly List<MemSlotItem>[] Memorized = CreateLists<MemSlotItem>(10);

    private static List<T>[] CreateLists<T>(int n)
    {
        var arr = new List<T>[n];
        for (int i = 0; i < n; i++) arr[i] = new List<T>();
        return arr;
    }

    public void ClearLevels()
    {
        MaxDisplayLevel = -1;
        for (int lv = 0; lv < 10; lv++)
        {
            SpellsPerDayLeft[lv] = 0;
            MinAbilityMet[lv] = false;
            Known[lv].Clear();
            Memorized[lv].Clear();
        }
    }
}

/// <summary>Aggregated castable spell entry for Quickcast &amp; Radial uses lookup.</summary>
internal readonly record struct ReadySpellEntry(
    uint SpellId,
    byte MultiClassIdx,
    byte ClassId,
    byte SpellLevel,
    byte DomainLevel,
    byte Meta,
    bool Spontaneous,
    byte UsesLeft,
    SpellInfo Info);

/// <summary>Current hovered or locked target snapshot for contextual casting.</summary>
internal readonly record struct TargetSnapshot(uint Oid, byte Kind, string Name, Vector3 Pos)
{
    public const uint Invalid = 0x7f000000; // not-an-offset: OBJECT_INVALID sentinel
    public bool Valid => Oid != 0 && Oid != Invalid;

    public string KindLabel => Kind switch
    {
        SpellTargetKind.Self => "Self",
        SpellTargetKind.Friend => "Friendly",
        SpellTargetKind.Neutral => "Neutral",
        SpellTargetKind.Hostile => "Hostile",
        SpellTargetKind.Ground => "Ground",
        SpellTargetKind.Item => "Item",
        SpellTargetKind.Door => "Door",
        SpellTargetKind.Placeable => "Placeable",
        _ => "No Target",
    };
}

/// <summary>Context menu request emitted by <see cref="SpellbookWindow"/> for <see cref="SpellbookService"/>
/// to open in the shared <c>CX.Ui.CascadeMenu</c>.</summary>
internal readonly record struct SpellContextRequest(
    uint SpellId,
    byte MultiClassIdx,
    byte DomainLevel,
    byte Meta,
    bool Spontaneous,
    bool IsMemSlot,
    byte MemSlotIdx,
    bool IsReadied);

/// <summary>One spell icon quad emitted by a pure window layout pass for <see cref="SpellbookService"/> to draw via <c>TextRig.DrawIcon</c>.</summary>
internal readonly record struct SpellIconQuad(
    string ResRef, float X, float Y, float W, float H, float Alpha,
    bool Clipped = false, float ClipX0 = 0f, float ClipY0 = 0f, float ClipX1 = 0f, float ClipY1 = 0f,
    byte Meta = 0);

/// <summary>Complete live snapshot of the player's spellbook, ready casts, metamagic feats, and target.</summary>
internal sealed class SpellbookSnapshot
{
    public const int MaxLevels = 10;
    /// <summary>Engine <c>uint8</c> limit for memorized slots per spell level (<c>GetNumberMemorizedSpellSlots</c>).</summary>
    public const int MaxLevelSlots = 255;

    private readonly List<CasterClassView> _classPool = new(8);

    public readonly List<CasterClassView> Classes = new(8);
    public readonly List<ReadySpellEntry> ReadySpells = new(128);
    public byte OwnedMetaMask;
    /// <summary>Signed live <c>ruleset.2da</c> metamagic level adjustments populated from <c>CNWRules::GetMetaMagicLevelCost</c>.</summary>
    public readonly sbyte[] MetaCosts = new sbyte[7];
    public TargetSnapshot Target = new(TargetSnapshot.Invalid, SpellTargetKind.None, "", Vector3.Zero);
    public uint PlayerOid = TargetSnapshot.Invalid;
    public Vector3 PlayerPos;
    public string CharacterKey = "";

    /// <summary>Acquire a pooled <see cref="CasterClassView"/> for the current frame without heap churn.</summary>
    public CasterClassView AcquireClassView()
    {
        int idx = Classes.Count;
        CasterClassView cv;
        if (idx < _classPool.Count)
        {
            cv = _classPool[idx];
        }
        else
        {
            cv = new CasterClassView();
            _classPool.Add(cv);
        }
        cv.ClearLevels();
        Classes.Add(cv);
        return cv;
    }

    public sbyte MetaCost(byte meta) => CX.Framework.RustHost.SpellMetaCost(
        meta, MetaCosts[1], MetaCosts[2], MetaCosts[3], MetaCosts[4], MetaCosts[5], MetaCosts[6]);

    public bool HasSpontaneousCaster
    {
        get
        {
            for (int i = 0; i < Classes.Count; i++)
                if (!Classes[i].MemorizesSpells) return true;
            return false;
        }
    }

    public CasterClassView? FindClass(byte multiClassIdx)
    {
        for (int i = 0; i < Classes.Count; i++)
            if (Classes[i].MultiClassIdx == multiClassIdx) return Classes[i];
        return null;
    }

    /// <summary>Effective spell slot level (0..9) for a spell at <paramref name="baseLevel"/> cast with
    /// <paramref name="meta"/>, or <c>byte.MaxValue</c> if invalid, unowned, disallowed by
    /// <paramref name="allowedMeta"/>, or above level 9.</summary>
    public byte EffectiveSpellLevel(byte baseLevel, byte meta, byte allowedMeta)
        => CX.Framework.RustHost.SpellEffectiveLevel(
            baseLevel, meta, OwnedMetaMask, allowedMeta,
            MetaCosts[1], MetaCosts[2], MetaCosts[3], MetaCosts[4], MetaCosts[5], MetaCosts[6]);

    /// <summary>Find the base spell level at which class <paramref name="multiClassIdx"/> knows
    /// <paramref name="spellId"/> matching <paramref name="domainLevel"/>.</summary>
    public bool TryFindKnownLevel(byte multiClassIdx, uint spellId, byte domainLevel, out byte baseLevel)
    {
        CasterClassView? cv = FindClass(multiClassIdx);
        if (cv != null)
        {
            for (byte lv = 0; lv < MaxLevels; lv++)
            {
                var known = cv.Known[lv];
                for (int k = 0; k < known.Count; k++)
                {
                    if (known[k].SpellId != spellId) continue;
                    byte dom = known[k].IsDomain ? lv : (byte)0;
                    if (dom != domainLevel) continue;
                    baseLevel = lv;
                    return true;
                }
            }
        }
        baseLevel = byte.MaxValue;
        return false;
    }

    /// <summary>Look up live remaining casts for a configured radial wedge or spell entry, including
    /// metamagic-adjusted casts for spontaneous casters using live ruleset costs and master-spell fallback
    /// for directly assigned sub-radial spells.</summary>
    public byte UsesLeftFor(
        uint spellId, byte multiClassIdx, byte domainLevel, byte meta,
        uint masterSpellId = uint.MaxValue, byte allowedMeta = 0)
    {
        if (!MetaMagicDef.IsValidSingle(meta)) return 0;
        byte direct = UsesLeftDirect(spellId, multiClassIdx, domainLevel, meta, allowedMeta);
        byte master = (direct == 0 && masterSpellId != uint.MaxValue && masterSpellId != spellId)
            ? UsesLeftDirect(masterSpellId, multiClassIdx, domainLevel, meta, allowedMeta)
            : (byte)0;
        return CX.Framework.RustHost.SpellUsesWithMasterFallback(meta, direct, spellId, masterSpellId, master);
    }

    private byte UsesLeftDirect(uint spellId, byte multiClassIdx, byte domainLevel, byte meta, byte allowedMeta)
    {
        if (!MetaMagicDef.IsValidSingle(meta)) return 0;
        for (int i = 0; i < ReadySpells.Count; i++)
        {
            ReadySpellEntry e = ReadySpells[i];
            if (e.SpellId == spellId && e.MultiClassIdx == multiClassIdx
                && e.DomainLevel == domainLevel && e.Meta == meta)
                return e.UsesLeft;
        }
        for (int c = 0; c < Classes.Count; c++)
        {
            CasterClassView cv = Classes[c];
            if (cv.MultiClassIdx != multiClassIdx || cv.MemorizesSpells) continue;
            for (byte lv = 0; lv < MaxLevels; lv++)
            {
                var known = cv.Known[lv];
                for (int k = 0; k < known.Count; k++)
                {
                    if (known[k].SpellId != spellId) continue;
                    byte dom = known[k].IsDomain ? lv : (byte)0;
                    if (dom != domainLevel) continue;
                    return CX.Framework.RustHost.SpellSpontaneousUses(
                        lv, meta, OwnedMetaMask, allowedMeta, MetaCosts, cv.MinAbilityMet, cv.SpellsPerDayLeft);
                }
            }
        }
        return 0;
    }

    /// <summary>Compute contextual target relevance for <paramref name="info"/>, evaluating its data-driven
    /// sub-spells when present so multi-purpose parent spells inherit the highest relevance of their sub-selections.</summary>
    internal static byte ClassifyRelevance(byte targetKind, SpellInfo info, Func<uint, SpellInfo?>? lookup)
    {
        if (info.HasSubSpells && lookup != null)
        {
            int maxSubs = info.SubSpells.Length;
            Span<ushort> subTypes = maxSubs <= 16 ? stackalloc ushort[maxSubs] : new ushort[maxSubs];
            Span<byte> subHostile = maxSubs <= 16 ? stackalloc byte[maxSubs] : new byte[maxSubs];
            int count = 0;
            for (int i = 0; i < maxSubs; i++)
            {
                SpellInfo? sub = lookup(info.SubSpells[i]);
                if (sub == null) continue;
                subTypes[count] = sub.TargetType;
                subHostile[count] = sub.Hostile ? (byte)1 : (byte)0;
                count++;
            }
            if (count > 0)
            {
                return CX.Framework.RustHost.SpellBestSubspellRelevance(
                    targetKind, info.TargetType, info.Hostile, subTypes[..count], subHostile[..count]);
            }
        }
        return CX.Framework.RustHost.SpellBestSubspellRelevance(
            targetKind, info.TargetType, info.Hostile, ReadOnlySpan<ushort>.Empty, ReadOnlySpan<byte>.Empty);
    }
}
