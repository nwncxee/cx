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

/// <summary>Metamagic bit flags and NWN feat IDs.</summary>
internal static class MetaMagicDef
{
    public const byte None = 0;
    public const byte Empower = 1;
    public const byte Extend = 2;
    public const byte Maximize = 4;
    public const byte Quicken = 8;
    public const byte Silent = 16;
    public const byte Still = 32;

    public static readonly byte[] Bits = { None, Empower, Extend, Maximize, Quicken, Silent, Still };
    public static readonly ushort[] FeatIds = { 0, 11, 12, 25, 29, 33, 37 };
    public static readonly string[] Names = { "Normal", "Empower", "Extend", "Maximize", "Quicken", "Silent", "Still" };
    public static readonly string[] ShortTags = { "", "Emp", "Ext", "Max", "Qck", "Sil", "Stl" };
    public static readonly string[] ShortLetters = { "", "E", "X", "M", "Q", "S", "T" };

    /// <summary>True when <paramref name="meta"/> is 0 (normal) or a single NWN metamagic bit.</summary>
    public static bool IsValidSingle(byte meta) => CX.Framework.RustHost.SpellMetaValidSingle(meta);

    public static string ShortTag(byte meta)
    {
        if (meta == 0) return "";
        for (int i = 1; i < Bits.Length; i++)
            if (Bits[i] == meta) return ShortTags[i];
        return "Meta";
    }

    /// <summary>Single-character metamagic badge matching stock NWN spell icons (E/X/M/Q/S/T).</summary>
    public static string ShortLetter(byte meta)
    {
        if (meta == 0) return "";
        for (int i = 1; i < Bits.Length; i++)
            if (Bits[i] == meta) return ShortLetters[i];
        return "";
    }

    /// <summary>Full metamagic name ("Empower", "Extend", ...), or empty for normal/invalid masks.</summary>
    public static string FullName(byte meta)
    {
        if (meta == 0) return "";
        for (int i = 1; i < Bits.Length; i++)
            if (Bits[i] == meta) return Names[i];
        return "";
    }

    /// <summary>Append a short metamagic tag such as <c>" (Ext)"</c> when <paramref name="meta"/> is a valid metamagic bit.</summary>
    public static string FormatSpellName(string name, byte meta)
    {
        if (meta == 0 || !IsValidSingle(meta)) return name;
        string tag = ShortTag(meta);
        return tag.Length > 0 ? $"{name} ({tag})" : name;
    }

    public static string SchoolName(byte school) => school switch
    {
        1 => "Abjuration",
        2 => "Conjuration",
        3 => "Divination",
        4 => "Enchantment",
        5 => "Evocation",
        6 => "Illusion",
        7 => "Necromancy",
        8 => "Transmutation",
        _ => "Universal",
    };

    public static string SchoolShort(byte school) => school switch
    {
        1 => "Abj",
        2 => "Con",
        3 => "Div",
        4 => "Enc",
        5 => "Evo",
        6 => "Ill",
        7 => "Nec",
        8 => "Trs",
        _ => "Uni",
    };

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
    public readonly List<CasterClassView> Classes = new(8);
    public readonly List<ReadySpellEntry> ReadySpells = new(128);
    public byte OwnedMetaMask;
    public readonly byte[] MetaCosts = { 0, 2, 1, 3, 4, 1, 1 };
    public TargetSnapshot Target = new(TargetSnapshot.Invalid, SpellTargetKind.None, "", Vector3.Zero);
    public uint PlayerOid = TargetSnapshot.Invalid;
    public Vector3 PlayerPos;
    public string CharacterKey = "";

    public byte MetaCost(byte meta) => CX.Framework.RustHost.SpellMetaCost(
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
        uint masterSpellId = uint.MaxValue, byte allowedMeta = 0xff)
    {
        if (!MetaMagicDef.IsValidSingle(meta)) return 0;
        byte direct = UsesLeftDirect(spellId, multiClassIdx, domainLevel, meta, allowedMeta);
        if (direct > 0 || masterSpellId == uint.MaxValue || masterSpellId == spellId)
            return direct;
        return UsesLeftDirect(masterSpellId, multiClassIdx, domainLevel, meta, allowedMeta);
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
                    byte eff = EffectiveSpellLevel(lv, meta, allowedMeta);
                    if (eff < MaxLevels && cv.MinAbilityMet[eff])
                        return cv.SpellsPerDayLeft[eff];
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
            byte best = SpellRelevance.Incompatible;
            bool anySub = false;
            for (int i = 0; i < info.SubSpells.Length; i++)
            {
                SpellInfo? sub = lookup(info.SubSpells[i]);
                if (sub == null) continue;
                anySub = true;
                CX.Framework.RustHost.SpellClassifyTarget(targetKind, sub.TargetType, sub.Hostile, out byte subRel, out _);
                if (subRel > best) best = subRel;
                if (best == SpellRelevance.Recommended) return best;
            }
            if (anySub) return best;
        }
        CX.Framework.RustHost.SpellClassifyTarget(targetKind, info.TargetType, info.Hostile, out byte rel, out _);
        return rel;
    }
}
