using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Camera;
using CX.Services.Quickbar;
using CX.Ui;

namespace CX.Services.Spellbook;

/// <summary>
/// Engine bridge for the CX Spellbook, Quickcast widget, and Spell Radial: hooks
/// <c>CGuiInGame::ToggleSpellBook</c>, reads live creature spell lists and <c>CNWSpell</c> metadata
/// through generated <see cref="CX.Engine"/> views, sends memorize/unmemorize packets, and dispatches
/// direct casts or native AoE/target cursor casts.
/// </summary>
internal static unsafe class SpellbookNative
{
    private sealed class NativeState
    {
        public IntPtr RulesSym;
        public IntPtr OpNewSym;
        public IntPtr ActionTargetActivateSym;
        public bool CastReady;
        public bool TargetCursorReady;
        public bool ExamineReady;
        public bool MemReady;
        public IntPtr LastRulesPtr;
        public IntPtr LastSpellArrayPtr;
        public int LastSpellCount;
        public string LastServer = "";
        public bool LabelsLoaded;
        public uint CachedTargetOid = TargetSnapshot.Invalid;
        public string CachedTargetName = "";
        public readonly Dictionary<uint, SpellInfo> SpellCache = new(512);
        public readonly Dictionary<uint, SpellInfo> FeatCache = new(32);
        public bool AbilitiesReady;
        public readonly Dictionary<byte, string> ClassNameCache = new(32);
        public readonly Dictionary<byte, uint[][]> ClassSpellListCache = new(16);
        public readonly Dictionary<(uint SpellId, byte Level, byte Meta, byte Dom), (byte Ready, byte Total)> ReadyCountScratch = new(64);
        public readonly CxMemSlot[] MemSlotBuf = new CxMemSlot[SpellbookSnapshot.MaxLevelSlots];
        public readonly CxDesiredSpell[] DesSpellBuf = new CxDesiredSpell[SpellbookSnapshot.MaxLevelSlots];
        public readonly CxMemOp[] MemOpBuf = new CxMemOp[SpellbookSnapshot.MaxLevelSlots * 2];
    }

    private static readonly NativeState _s = new();

    [StructLayout(LayoutKind.Sequential, Size = 17)]
    private struct CResRefVal
    {
        public byte B0;
    }

    public static bool Attach(ExtenderLog log, HookService hooks)
    {
        if (!SymbolMap.Require(log, "CX spellbook",
                SymbolMap.ToggleSpellBook, SymbolMap.Rules, SymbolMap.GetGameObject,
                SymbolMap.TlkTable, SymbolMap.TlkGetSimpleString, SymbolMap.ExoStringDtor,
                SymbolMap.RulesMetaMagicCost, SymbolMap.RulesGetFeat, SymbolMap.SpellGetLevel,
                SymbolMap.StatsSpellMinAbilityMet, SymbolMap.StatsSpellGainWithBonus))
            return false;

        if (!EngineLayout.Require(log, "CX spellbook",
                "CGuiInGame", "CNWRules", "CNWClass", "CNWDomain", "CNWFeat", "CNWSpellArray", "CNWSpell",
                "CNWCCreature", "CNWCCreatureStats", "CNWCCreatureStats_ClassInfo",
                "CExoArrayListUInt", "CExoArrayListPtr", "CNWCStats_Spell", "CNWCObject"))
            return false;

        _s.RulesSym = Native.Sym(SymbolMap.Rules);
        _s.MemReady = SymbolMap.Require(log, "CX spellbook memorize",
            SymbolMap.GetNWCMessage, SymbolMap.SendSpellMemorize, SymbolMap.SendSpellUnmemorize);
        _s.CastReady = SymbolMap.Require(log, "CX spellbook direct cast",
            SymbolMap.PerformCastSpell, SymbolMap.PerformCastSla);
        _s.AbilitiesReady = _s.CastReady
            && SymbolMap.Require(log, "CX spellbook feats and abilities", SymbolMap.PerformFeat)
            && EngineLayout.Require(log, "CX spellbook feats and abilities", "CNWCStats_FeatUses", "CNWCStats_SpellLikeAbility");
        _s.TargetCursorReady = SymbolMap.Require(log, "CX spellbook target cursor",
            SymbolMap.OperatorNew, SymbolMap.SpellActionTargetCtor, SymbolMap.SpellActionTargetActivate)
            && EngineLayout.Require(log, "CX spellbook target cursor", "CGuiSpellActionTarget");
        if (_s.TargetCursorReady)
        {
            _s.OpNewSym = Native.Sym(SymbolMap.OperatorNew);
            _s.ActionTargetActivateSym = Native.Sym(SymbolMap.SpellActionTargetActivate);
        }
        _s.ExamineReady = SymbolMap.Require(log, "CX spellbook examine",
            SymbolMap.OperatorNew, SymbolMap.SpellInfoPanelCtor, SymbolMap.ModalPanelActivate)
            && EngineLayout.Require(log, "CX spellbook examine", "CSpellInfoPanel");
        if (_s.ExamineReady && _s.OpNewSym == IntPtr.Zero)
            _s.OpNewSym = Native.Sym(SymbolMap.OperatorNew);

        return RustHost.SpellbookHooksAttach(
            hooks,
            (nuint)(delegate* unmanaged[Cdecl]<void>)&OnToggleFromRust,
            (nuint)(delegate* unmanaged[Cdecl]<void>)&OnCloseModalsFromRust,
            (nuint)(delegate* unmanaged[Cdecl]<void>)&OnAreaTransitionFromRust);
    }

    internal static bool MemReady => _s.MemReady;
    internal static bool CastReady => _s.CastReady;

    internal static void ClearCaches()
    {
        _s.SpellCache.Clear();
        _s.FeatCache.Clear();
        _s.ClassNameCache.Clear();
        _s.ClassSpellListCache.Clear();
        _s.LabelsLoaded = false;
        _s.CachedTargetOid = TargetSnapshot.Invalid;
        _s.CachedTargetName = "";
        MetaMagicDef.ResetLabels();
    }

    // ---- Rust hook callbacks ----

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnToggleFromRust() => SpellbookService.ToggleSpellbook();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnCloseModalsFromRust() => SpellbookService.CloseAllModals();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void OnAreaTransitionFromRust() => SpellbookService.OnAreaTransition();

    /// <summary>Close the stock spellbook if it is open when the user switches CX Spellbook on.</summary>
    internal static void CloseStockIfOpen()
    {
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero) return;
        CGuiInGame gui = new CClientExoApp(app).Internal.InGameGui;
        if (!gui.IsNull && gui.Spellbook != IntPtr.Zero)
            RustHost.SpellbookCallOrigToggle(gui.Ptr);
    }

    // ---- spell & creature reading ----

    private static CNWRules Rules()
    {
        IntPtr p = _s.RulesSym == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)_s.RulesSym;
        var rules = new CNWRules(p);
        IntPtr spPtr = IntPtr.Zero;
        int spCount = 0;
        if (!rules.IsNull)
        {
            CNWSpellArray arr = rules.SpellArray;
            if (!arr.IsNull) { spPtr = arr.Spells.Ptr; spCount = arr.Count; }
        }
        string srv = PlayerIdentity.ServerAddress();
        if (p != _s.LastRulesPtr || spPtr != _s.LastSpellArrayPtr || spCount != _s.LastSpellCount
            || !string.Equals(srv, _s.LastServer, StringComparison.Ordinal))
        {
            ClearCaches();
            _s.LastRulesPtr = p;
            _s.LastSpellArrayPtr = spPtr;
            _s.LastSpellCount = spCount;
            _s.LastServer = srv;
        }
        if (!_s.LabelsLoaded && !rules.IsNull)
        {
            LoadDynamicLabels(rules);
            _s.LabelsLoaded = true;
        }
        return rules;
    }

    private static void LoadDynamicLabels(CNWRules rules)
    {
        // 1. Metamagic names from feat.2da (CNWFeat::Name) & dialog.tlk / custom TLK (CPanelSpellbook strrefs 66738..66743)
        var metaNames = new string[MetaMagicDef.Bits.Length];
        metaNames[0] = "Normal";
        for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
        {
            uint featStrRef = uint.MaxValue;
            IntPtr featPtr = rules.RulesGetFeat(MetaMagicDef.FeatIds[i]);
            if (featPtr != IntPtr.Zero)
                featStrRef = new CNWFeat(featPtr).Name;

            string resolved = "";
            if (featStrRef != uint.MaxValue && featStrRef != MetaMagicDef.StockFeatStrRefs[i])
                resolved = TryTlkText(featStrRef);
            if (resolved.Length == 0)
                resolved = TryTlkText(MetaMagicDef.MetaTlkStrRefs[i]);
            if (resolved.Length == 0 && featStrRef != uint.MaxValue)
                resolved = TryTlkText(featStrRef);
            metaNames[i] = resolved;
        }
        MetaMagicDef.SetMetaLabels(metaNames);

        // 2. Spell school names from SpellSchools.2DA (StringRef -> TLK, fallback Label) + Letter column
        if (EngineLayout.RulesTwoDimArrays == 0 || EngineLayout.TwoDimSpellSchools == 0 || EngineLayout.TwoDaRows == 0
            || EngineFn.ExoStringInit == null || EngineFn.ExoStringDtor == null)
            return;

        IntPtr twoDim = rules.TwoDimArrays;
        IntPtr schools2da = twoDim != IntPtr.Zero ? new CTwoDimArrays(twoDim).SpellSchools : IntPtr.Zero;
        if (schools2da == IntPtr.Zero) return;

        int rows = Math.Clamp(new C2DA(schools2da).Rows, 0, 256);
        if (rows == 0) return;

        var schoolNames = new string[rows];
        var schoolLetters = new string[rows];
        for (int row = 0; row < rows; row++)
        {
            string name = "";
            if (TryRead2daInt(schools2da, row, "StringRef\0"u8, out int strRef) && strRef >= 0)
                name = TryTlkText((uint)strRef);
            if (name.Length == 0)
                name = Read2daString(schools2da, row, "Label\0"u8);
            schoolNames[row] = name;
            schoolLetters[row] = Read2daString(schools2da, row, "Letter\0"u8);
        }
        MetaMagicDef.SetSchoolLabels(schoolNames, schoolLetters);
    }

    private static string TryTlkText(uint strRef)
    {
        if (strRef == uint.MaxValue) return "";
        string s = Native.TlkText(strRef).Trim();
        if (s.Length == 0) return "";
        // Native.TlkText returns the decimal strref when no TLK table is loaded
        if (uint.TryParse(s, out uint parsed) && parsed == strRef) return "";
        return s;
    }

    private static bool TryRead2daInt(IntPtr table, int row, ReadOnlySpan<byte> colNameNul, out int value)
    {
        value = -1;
        if (table == IntPtr.Zero || EngineFn.C2DAGetINTEntry == null || EngineFn.ExoStringInit == null || EngineFn.ExoStringDtor == null)
            return false;
        ExoStringRec col = default;
        fixed (byte* p = colNameNul) EngineFn.ExoStringInit((IntPtr)(&col), p, uint.MaxValue);
        int tmp = -1;
        int found = EngineFn.C2DAGetINTEntry(table, row, (IntPtr)(&col), &tmp);
        EngineFn.ExoStringDtor((IntPtr)(&col));
        if (found == 0) return false;
        value = tmp;
        return true;
    }

    private static string Read2daString(IntPtr table, int row, ReadOnlySpan<byte> colNameNul)
    {
        if (table == IntPtr.Zero || EngineFn.C2DAGetCExoStringEntry == null || EngineFn.ExoStringInit == null || EngineFn.ExoStringDtor == null)
            return "";
        ExoStringRec col = default;
        fixed (byte* p = colNameNul) EngineFn.ExoStringInit((IntPtr)(&col), p, uint.MaxValue);
        byte* outExo = stackalloc byte[Native.ExoScratch];
        NativeMemory.Clear(outExo, Native.ExoScratch);
        int found = EngineFn.C2DAGetCExoStringEntry(table, row, (IntPtr)(&col), (IntPtr)outExo);
        EngineFn.ExoStringDtor((IntPtr)(&col));
        string raw = found != 0 ? Native.ReadExo((IntPtr)outExo) : "";
        EngineFn.ExoStringDtor((IntPtr)outExo);
        return raw.Length > 0 ? Native.EngineText(raw).Trim() : "";
    }

    internal static SpellInfo? GetSpellInfo(uint spellId)
    {
        if (_s.SpellCache.TryGetValue(spellId, out SpellInfo? cached)) return cached;
        CNWRules rules = Rules();
        if (rules.IsNull) return null;
        CNWSpellArray arr = rules.SpellArray;
        if (arr.IsNull || spellId >= (uint)arr.Count) return null;
        CNWSpell sp = arr.SpellAt((int)spellId);
        if (sp.IsNull) return null;

        string rawName = sp.Name != uint.MaxValue ? Native.TlkText(sp.Name) : "";
        bool defined = !string.IsNullOrWhiteSpace(rawName);
        string name = defined ? rawName : $"Spell #{spellId}";
        string desc = sp.Desc != uint.MaxValue ? Native.TlkText(sp.Desc) : "";
        string icon = DecodeResRef(sp.IconResRef);
        string range = ReadCString(sp.RangePtr);
        string vs = ReadCString(sp.VsPtr);
        uint spellCount = (uint)arr.Count;
        uint master = sp.MasterSpell;
        if (master >= spellCount) master = spellId;
        uint[] subSpells = ReadValidSubSpells(sp, spellId, spellCount);

        var info = new SpellInfo
        {
            SpellId = spellId,
            Name = name,
            Desc = desc,
            Icon = icon,
            School = sp.School,
            Range = range,
            Vs = vs,
            TargetType = sp.TargetType,
            InnateLevel = sp.InnateLevel,
            AllowedMeta = sp.MetaMagic,
            Hostile = sp.HostileSetting != 0,
            Spontaneous = sp.SpontaneouslyCast != 0,
            Defined = defined,
            MasterSpellId = master,
            SubSpells = subSpells,
            FeatId = sp.FeatId,
            NameUtf8 = Encoding.UTF8.GetBytes(name),
        };
        _s.SpellCache[spellId] = info;
        return info;
    }

    private static string GetClassName(CNWRules rules, byte classId)
    {
        if (_s.ClassNameCache.TryGetValue(classId, out string? name)) return name;
        if (classId >= rules.NumClasses) return $"Class {classId}";
        CNWClass cls = rules.Classes[classId];
        string resolved = Native.TlkText(cls.Name);
        if (string.IsNullOrWhiteSpace(resolved)) resolved = $"Class {classId}";
        _s.ClassNameCache[classId] = resolved;
        return resolved;
    }

    /// <summary>Populate <paramref name="snap"/> from the live player creature, stats, rules, and current target.
    /// When <paramref name="latchedTargetOid"/> is valid (e.g. captured when opening the Spell Radial before the
    /// pointer moves onto wedges), it takes precedence over live hover so target awareness never drops.</summary>
    internal static bool FillSnapshot(SpellbookSnapshot snap, uint latchedTargetOid = TargetSnapshot.Invalid)
    {
        snap.Classes.Clear();
        snap.ReadySpells.Clear();
        snap.OwnedMetaMask = 0;

        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero) return false;
        CClientExoAppInternal intern = new CClientExoApp(app).Internal;
        if (intern.IsNull) return false;

        uint playerOid = intern.PlayerCreatureId;
        snap.PlayerOid = playerOid;
        snap.CharacterKey = PlayerIdentity.Key(out string nameKey);
        SpellbookStore.AdoptName(snap.CharacterKey, nameKey);
        if (playerOid == 0 || playerOid == TargetSnapshot.Invalid) return false;

        IntPtr crePtr = EngineFn.GetGameObject(app, playerOid);
        if (crePtr == IntPtr.Zero) return false;
        var cre = new CNWCCreature(crePtr);
        snap.PlayerPos = new CNWCObject(crePtr).Position;

        CNWCCreatureStats stats = cre.Stats;
        CNWRules rules = Rules();
        if (stats.IsNull || rules.IsNull) return false;

        // Metamagic feats & live signed ruleset costs
        snap.MetaCosts[0] = 0;
        for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
        {
            byte bit = MetaMagicDef.Bits[i];
            snap.MetaCosts[i] = unchecked((sbyte)rules.RulesMetaMagicCost(bit));
            if (HasFeat(stats, MetaMagicDef.FeatIds[i]))
                snap.OwnedMetaMask |= bit;
        }

        // Target snapshot (prefer latched target, then TabTargetService.Lock, then HoveredOid)
        snap.Target = ReadCurrentTarget(app, cre, playerOid, latchedTargetOid);

        // Caster classes
        CNWSpellArray spellArr = rules.SpellArray;
        int spellCount = spellArr.IsNull ? 0 : spellArr.Count;
        int numMc = Math.Min((int)stats.NumMultiClasses, 8);
        for (byte mc = 0; mc < numMc; mc++)
        {
            CNWCCreatureStats_ClassInfo ci = stats.ClassInfo[mc];
            byte cid = ci.ClassId;
            if (cid == byte.MaxValue || cid >= rules.NumClasses) continue;
            CNWClass cls = rules.Classes[cid];
            if (cls.IsSpellCaster == 0) continue;

            CasterClassView cv = snap.AcquireClassView();
            cv.MultiClassIdx = mc;
            cv.ClassId = cid;
            cv.ClassName = GetClassName(rules, cid);
            cv.ClassLevel = ci.Level;
            cv.MemorizesSpells = cls.MemorizesSpells != 0;
            cv.SpellbookRestricted = cls.SpellbookRestricted != 0;
            cv.PickDomains = cls.PickDomains != 0;
            cv.School = ci.School;
            cv.Domain1 = ci.Domain1;
            cv.Domain2 = ci.Domain2;

            uint[][]? classSpells = !cv.SpellbookRestricted ? GetClassSpellLists(spellArr, spellCount, cid) : null;
            Span<byte> spdLeft = ci.SpellsPerDayLeft;
            for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
            {
                cv.SpellsPerDayLeft[lv] = spdLeft[lv];
                cv.MinAbilityMet[lv] = stats.StatsSpellMinAbilityMet(mc, lv) != 0;

                // Memorized slots (prepared casters)
                if (cv.MemorizesSpells)
                {
                    CExoArrayListPtr memList = ci.MemorizedLists[lv];
                    int memCount = Math.Clamp(memList.Count, 0, SpellbookSnapshot.MaxLevelSlots);
                    IntPtr* ptrs = (IntPtr*)memList.Data;
                    for (int s = 0; s < memCount; s++)
                    {
                        IntPtr spPtr = ptrs != null ? ptrs[s] : IntPtr.Zero;
                        if (spPtr == IntPtr.Zero)
                        {
                            cv.Memorized[lv].Add(new MemSlotItem((byte)s, uint.MaxValue, 0, false, false));
                        }
                        else
                        {
                            var ms = new CNWCStats_Spell(spPtr);
                            cv.Memorized[lv].Add(new MemSlotItem((byte)s, ms.SpellId, ms.MetaType, ms.IsDomain != 0, ms.Readied != 0));
                        }
                    }
                    if (memCount > 0 && cv.MinAbilityMet[lv]) cv.MaxDisplayLevel = lv;
                }

                // Known spells (supports all 4 custom-hak combinations of MemorizesSpells x SpellbookRestricted,
                // using CNWCCreatureStats::GetSpellGainWithBonus for unrestricted classes so custom spontaneous
                // classes and prestige caster progression match the engine exactly)
                if (cv.SpellbookRestricted)
                {
                    CExoArrayListUInt knownList = ci.KnownLists[lv];
                    int kCount = Math.Clamp(knownList.Count, 0, ushort.MaxValue);
                    uint* ids = (uint*)knownList.Data;
                    for (int k = 0; k < kCount && ids != null; k++)
                    {
                        uint sid = ids[k];
                        if (sid < (uint)spellCount)
                            cv.Known[lv].Add(new KnownSpellItem(sid, false, lv));
                    }
                }
                else
                {
                    bool hasUnrestrictedLevel = (cv.MemorizesSpells && cv.Memorized[lv].Count > 0)
                        || stats.StatsSpellGainWithBonus(mc, lv) != 0;
                    if (hasUnrestrictedLevel && classSpells != null)
                    {
                        uint[] lvSpells = classSpells[lv];
                        var knownDst = cv.Known[lv];
                        for (int k = 0; k < lvSpells.Length; k++)
                            knownDst.Add(new KnownSpellItem(lvSpells[k], false, lv));
                        if (cv.PickDomains)
                        {
                            uint dom1Sid = AddDomainSpell(rules, cv.Domain1, lv, spellCount, knownDst, uint.MaxValue);
                            AddDomainSpell(rules, cv.Domain2, lv, spellCount, knownDst, dom1Sid);
                        }
                    }
                }

                if (!cv.MemorizesSpells && (cv.Known[lv].Count > 0 || spdLeft[lv] > 0) && cv.MinAbilityMet[lv])
                    cv.MaxDisplayLevel = lv;
            }

            AggregateReadySpells(cv, snap);
        }

        return true;
    }

    private static uint[][] GetClassSpellLists(CNWSpellArray spellArr, int spellCount, byte classId)
    {
        if (_s.ClassSpellListCache.TryGetValue(classId, out uint[][]? cached))
            return cached;

        var buckets = new List<uint>[SpellbookSnapshot.MaxLevels];
        for (int lv = 0; lv < buckets.Length; lv++) buckets[lv] = new List<uint>();
        for (int sid = 0; sid < spellCount; sid++)
        {
            CNWSpell sp = spellArr.SpellAt(sid);
            byte lv = sp.SpellGetLevel(classId);
            if (lv < SpellbookSnapshot.MaxLevels)
                buckets[lv].Add((uint)sid);
        }
        var result = new uint[SpellbookSnapshot.MaxLevels][];
        for (int lv = 0; lv < buckets.Length; lv++)
            result[lv] = buckets[lv].ToArray();
        _s.ClassSpellListCache[classId] = result;
        return result;
    }

    private static uint AddDomainSpell(
        CNWRules rules, byte domainId, byte lv, int spellCount, List<KnownSpellItem> dst, uint skipSpellId)
    {
        if (domainId == byte.MaxValue || domainId >= rules.NumDomains) return uint.MaxValue;
        uint sid = rules.Domains[domainId].Spells[lv];
        if (sid == uint.MaxValue || sid >= (uint)spellCount || sid == skipSpellId) return uint.MaxValue;
        dst.Add(new KnownSpellItem(sid, true, lv));
        return sid;
    }

    private static void AggregateReadySpells(CasterClassView cv, SpellbookSnapshot snap)
    {
        if (cv.MemorizesSpells)
        {
            // Group memorized slots by (spellId, level, meta, domainLevel) counting ready & total (reusing scratch map)
            var counts = _s.ReadyCountScratch;
            counts.Clear();
            for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
            {
                bool canCastLv = cv.MinAbilityMet[lv];
                var slots = cv.Memorized[lv];
                for (int i = 0; i < slots.Count; i++)
                {
                    MemSlotItem m = slots[i];
                    if (m.IsEmpty) continue;
                    int domBase = lv - snap.MetaCost(m.Meta);
                    byte dom = m.IsDomain && domBase is >= 0 and < SpellbookSnapshot.MaxLevels ? (byte)domBase : (byte)0;
                    var key = (m.SpellId, lv, m.Meta, dom);
                    counts.TryGetValue(key, out var c);
                    byte r = canCastLv && m.Readied && c.Ready < 255 ? (byte)(c.Ready + 1) : c.Ready;
                    byte t = c.Total < 255 ? (byte)(c.Total + 1) : c.Total;
                    counts[key] = (r, t);
                }
            }
            foreach (var kv in counts)
            {
                SpellInfo? info = GetSpellInfo(kv.Key.SpellId);
                if (info == null) continue;
                snap.ReadySpells.Add(new ReadySpellEntry(
                    kv.Key.SpellId, cv.MultiClassIdx, cv.ClassId, kv.Key.Level,
                    kv.Key.Dom, kv.Key.Meta, false, kv.Value.Ready, info));
            }
        }
        else
        {
            // Spontaneous caster (Sorcerer / Bard / custom hak): each known spell has SpellsPerDayLeft[lv] uses when MinAbilityMet[lv].
            // Keep base entries even at 0 uses so Quickcast can project metamagic variants into higher levels that still have slots.
            for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
            {
                byte left = cv.MinAbilityMet[lv] ? cv.SpellsPerDayLeft[lv] : (byte)0;
                var known = cv.Known[lv];
                for (int i = 0; i < known.Count; i++)
                {
                    SpellInfo? info = GetSpellInfo(known[i].SpellId);
                    if (info == null) continue;
                    byte dom = known[i].IsDomain ? lv : (byte)0;
                    snap.ReadySpells.Add(new ReadySpellEntry(
                        known[i].SpellId, cv.MultiClassIdx, cv.ClassId, lv,
                        dom, 0, false, left, info));
                }
            }
        }
    }

    private static TargetSnapshot ReadCurrentTarget(IntPtr app, CNWCCreature player, uint playerOid, uint latchedTargetOid)
    {
        uint oid = latchedTargetOid;
        if (oid == 0 || oid == TargetSnapshot.Invalid)
            oid = TabTargetService.Lock;
        if (oid == 0 || oid == TargetSnapshot.Invalid)
            oid = player.HoveredOid;
        if (oid == 0 || oid == TargetSnapshot.Invalid)
            return new TargetSnapshot(TargetSnapshot.Invalid, SpellTargetKind.None, "", Vector3.Zero);
        if (oid == playerOid)
            return new TargetSnapshot(playerOid, SpellTargetKind.Self, CachedObjectName(playerOid, "Self"), new CNWCObject(player.Ptr).Position);

        IntPtr go = EngineFn.GetGameObject(app, oid);
        if (go == IntPtr.Zero && latchedTargetOid != TargetSnapshot.Invalid)
        {
            oid = TabTargetService.Lock;
            if (oid == 0 || oid == TargetSnapshot.Invalid) oid = player.HoveredOid;
            if (oid == playerOid)
                return new TargetSnapshot(playerOid, SpellTargetKind.Self, CachedObjectName(playerOid, "Self"), new CNWCObject(player.Ptr).Position);
            go = oid == 0 || oid == TargetSnapshot.Invalid ? IntPtr.Zero : EngineFn.GetGameObject(app, oid);
        }
        if (go == IntPtr.Zero)
            return new TargetSnapshot(TargetSnapshot.Invalid, SpellTargetKind.None, "", Vector3.Zero);

        var obj = new CNWCObject(go);
        Vector3 pos = obj.Position;
        byte objType = obj.Type;
        byte kind = objType switch
        {
            5 => ClassifyCreatureAttitude(new CNWCCreature(go)),
            6 => SpellTargetKind.Item,
            9 => SpellTargetKind.Placeable,
            10 => SpellTargetKind.Door,
            _ => SpellTargetKind.None,
        };
        string name = CachedObjectName(oid, "");
        return new TargetSnapshot(oid, kind, name, pos);
    }

    private static string CachedObjectName(uint oid, string fallback)
    {
        if (oid == _s.CachedTargetOid && _s.CachedTargetName.Length > 0)
            return _s.CachedTargetName;
        string raw = Native.ObjectName(oid);
        string resolved = raw.Length > 0 ? Native.EngineText(raw) : fallback;
        _s.CachedTargetOid = oid;
        _s.CachedTargetName = resolved;
        return resolved;
    }

    private static byte ClassifyCreatureAttitude(CNWCCreature c) => c.Attitude switch
    {
        0 => SpellTargetKind.Neutral,
        1 => SpellTargetKind.Friend,
        _ => SpellTargetKind.Hostile,
    };

    private static bool HasFeat(CNWCCreatureStats stats, ushort featId)
    {
        if (ContainsFeat(stats.FeatsPtr, stats.FeatsCount, featId)) return true;
        return ContainsFeat(stats.BonusFeatsPtr, stats.BonusFeatsCount, featId);
    }

    private static bool ContainsFeat(IntPtr ptr, int count, ushort featId)
    {
        if (ptr == IntPtr.Zero || count <= 0) return false;
        int n = Math.Min(count, ushort.MaxValue);
        ushort* arr = (ushort*)ptr;
        for (int i = 0; i < n; i++)
            if (arr[i] == featId) return true;
        return false;
    }

    // ---- feats and spell-like abilities (auto-buff steps) ----

    /// <summary>True when feats and spell-like abilities can be listed and used on this build.</summary>
    internal static bool AbilitiesReady => _s.AbilitiesReady;

    /// <summary>The most use-count records one list is walked for; a longer count is a bad read.</summary>
    private const int MaxUseRecords = 1024;

    private static CNWCCreature PlayerCreature(out uint oid)
    {
        oid = TargetSnapshot.Invalid;
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero) return default;
        uint me = new CClientExoApp(app).Internal.PlayerCreatureId;
        if (me == 0 || me == TargetSnapshot.Invalid) return default;
        oid = me;
        return new CNWCCreature(EngineFn.GetGameObject(app, me));
    }

    /// <summary>The feats a sequence can hold: those the character has a use count for, and that the engine uses
    /// on the caster without asking for a target (<c>CNWFeat</c>'s target-self flag, as
    /// <c>CGuiCreatureMenu::RadialMenuUseFeat</c> reads it).</summary>
    internal static void ListSelfFeats(List<ushort> dst)
    {
        dst.Clear();
        if (!_s.AbilitiesReady) return;
        CNWCCreature cre = PlayerCreature(out _);
        CNWRules rules = Rules();
        if (cre.IsNull || rules.IsNull) return;
        CNWCCreatureStats stats = cre.Stats;
        if (stats.IsNull) return;
        IntPtr* recs = (IntPtr*)stats.FeatUsesPtr;
        int n = recs == null ? 0 : Math.Clamp(stats.FeatUsesCount, 0, MaxUseRecords);
        for (int i = 0; i < n; i++)
        {
            if (recs[i] == IntPtr.Zero) continue;
            ushort feat = new CNWCStats_FeatUses(recs[i]).Feat;
            IntPtr def = rules.RulesGetFeat(feat);
            if (def != IntPtr.Zero && new CNWFeat(def).TargetSelf != 0 && !dst.Contains(feat)) dst.Add(feat);
        }
    }

    /// <summary>Uses left of a feat that has a use count; 0 for one the character has no count for.</summary>
    internal static byte FeatUsesLeft(ushort featId)
    {
        if (!_s.AbilitiesReady) return 0;
        CNWCCreature cre = PlayerCreature(out _);
        if (cre.IsNull) return 0;
        CNWCCreatureStats stats = cre.Stats;
        if (stats.IsNull) return 0;
        IntPtr* recs = (IntPtr*)stats.FeatUsesPtr;
        int n = recs == null ? 0 : Math.Clamp(stats.FeatUsesCount, 0, MaxUseRecords);
        for (int i = 0; i < n; i++)
        {
            if (recs[i] == IntPtr.Zero) continue;
            var rec = new CNWCStats_FeatUses(recs[i]);
            if (rec.Feat == featId) return rec.UsesLeft;
        }
        return 0;
    }

    /// <summary>The choices a feat offers, read as <c>CGuiCreatureMenu::CreateFeatSubSpellMenu</c> reads them: the
    /// sub-radial spells of the feat's spell, each with the sub-feat in the high word of its <c>FeatID</c> cell.
    /// Empty for a feat used as it is.</summary>
    internal static void ListFeatSubs(ushort featId, List<(ushort Sub, SpellInfo Info)> dst)
    {
        dst.Clear();
        CNWRules rules = Rules();
        if (rules.IsNull) return;
        IntPtr def = rules.RulesGetFeat(featId);
        if (def == IntPtr.Zero) return;
        SpellInfo? spell = GetSpellInfo(new CNWFeat(def).SpellId);
        if (spell == null) return;
        foreach (uint id in spell.SubSpells)
        {
            SpellInfo? sub = GetSpellInfo(id);
            ushort pick = sub == null ? (ushort)0 : (ushort)(sub.FeatId >> 16);
            if (pick != 0) dst.Add((pick, sub!));
        }
    }

    /// <summary>A feat's name and icon in a spell's clothes, so a sequence row draws it; with a sub-feat, the
    /// choice's own name and icon. Null for no such feat.</summary>
    internal static SpellInfo? GetFeatInfo(ushort featId, ushort sub = 0)
    {
        uint key = (uint)sub << 16 | featId;
        if (_s.FeatCache.TryGetValue(key, out SpellInfo? cached)) return cached;
        if (sub != 0)
        {
            SpellInfo? whole = GetFeatInfo(featId);
            if (whole == null) return null;
            var subs = new List<(ushort Sub, SpellInfo Info)>();
            ListFeatSubs(featId, subs);
            SpellInfo? choice = null;
            foreach ((ushort s, SpellInfo i) in subs)
                if (s == sub) { choice = i; break; }
            // A choice that already carries the feat's name ("Wild Shape, Panther") stands alone.
            string label = choice == null ? $"{whole.Name} #{sub}"
                : choice.Name.StartsWith(whole.Name, StringComparison.OrdinalIgnoreCase) ? choice.Name
                : $"{whole.Name}: {choice.Name}";
            var picked = new SpellInfo
            {
                SpellId = featId,
                Name = label,
                Icon = choice is { Icon.Length: > 0 } ? choice.Icon : whole.Icon,
                TargetType = TargetBitSelf,
                Hostile = choice is { Hostile: true },
                Defined = choice != null,
                NameUtf8 = Encoding.UTF8.GetBytes(label),
            };
            _s.FeatCache[key] = picked;
            return picked;
        }
        CNWRules rules = Rules();
        if (rules.IsNull) return null;
        IntPtr def = rules.RulesGetFeat(featId);
        if (def == IntPtr.Zero) return null;
        var feat = new CNWFeat(def);
        string rawName = feat.Name != uint.MaxValue ? Native.TlkText(feat.Name) : "";
        bool defined = !string.IsNullOrWhiteSpace(rawName);
        string name = defined ? rawName : $"Feat #{featId}";
        var info = new SpellInfo
        {
            SpellId = featId,
            Name = name,
            Icon = DecodeResRef(feat.IconResRef),
            TargetType = TargetBitSelf,
            Defined = defined,
            NameUtf8 = Encoding.UTF8.GetBytes(name),
        };
        _s.FeatCache[key] = info;
        return info;
    }

    /// <summary>Use a feat on the caster, as the self menu does for a feat whose target-self flag is set;
    /// <paramref name="sub"/> rides in the high word, as the feat's own sub-menu sends it.</summary>
    internal static bool UseFeatOnSelf(SpellbookSnapshot snap, ushort featId, ushort sub)
    {
        if (!_s.AbilitiesReady) return false;
        CNWCCreature cre = PlayerCreature(out uint oid);
        if (cre.IsNull) return false;
        var v = new Vec3 { X = snap.PlayerPos.X, Y = snap.PlayerPos.Y, Z = snap.PlayerPos.Z };
        EngineFn.PerformFeat(cre.Ptr, (int)((uint)sub << 16 | featId), oid, (IntPtr)(&v));
        return true;
    }

    /// <summary>The character's spell-like abilities, one entry per spell and caster level however many uses it has.</summary>
    internal static void ListAbilities(List<(uint Spell, byte Level)> dst)
    {
        dst.Clear();
        if (!_s.AbilitiesReady) return;
        CNWCCreature cre = PlayerCreature(out _);
        if (cre.IsNull) return;
        CExoArrayListPtr list = cre.SlaList;
        if (list.IsNull || list.Data == IntPtr.Zero) return;
        var recs = new CNWCStats_SpellLikeAbility(list.Data);
        int n = Math.Clamp(list.Count, 0, MaxUseRecords);
        for (int i = 0; i < n; i++)
        {
            CNWCStats_SpellLikeAbility rec = recs[i];
            var key = (rec.SpellId, rec.CasterLevel);
            if (!dst.Contains(key)) dst.Add(key);
        }
    }

    /// <summary>Uses left of a spell-like ability: its ready records, as
    /// <c>CNWCCreature::GetSpellLikeAbilityUsesLeft</c> counts them.</summary>
    internal static byte AbilityUsesLeft(uint spellId, byte casterLevel)
    {
        if (!_s.AbilitiesReady) return 0;
        CNWCCreature cre = PlayerCreature(out _);
        if (cre.IsNull) return 0;
        CExoArrayListPtr list = cre.SlaList;
        if (list.IsNull || list.Data == IntPtr.Zero) return 0;
        var recs = new CNWCStats_SpellLikeAbility(list.Data);
        int n = Math.Clamp(list.Count, 0, MaxUseRecords), ready = 0;
        for (int i = 0; i < n; i++)
        {
            CNWCStats_SpellLikeAbility rec = recs[i];
            if (rec.SpellId == spellId && rec.CasterLevel == casterLevel && rec.Ready != 0) ready++;
        }
        return (byte)Math.Min(ready, byte.MaxValue);
    }

    /// <summary>Cast a spell-like ability on the caster.</summary>
    internal static bool CastAbilityOnSelf(SpellbookSnapshot snap, uint spellId, byte casterLevel)
    {
        if (!_s.AbilitiesReady) return false;
        CNWCCreature cre = PlayerCreature(out uint oid);
        if (cre.IsNull) return false;
        var v = new Vec3 { X = snap.PlayerPos.X, Y = snap.PlayerPos.Y, Z = snap.PlayerPos.Z };
        EngineFn.PerformCastSla(cre.Ptr, spellId, casterLevel, oid, VectorArg.Of(&v));
        return true;
    }

    // ---- client-to-server actions ----

    /// <summary>Send memorize request (Major 0x06, Minor 0x10).</summary>
    internal static bool SendMemorize(byte multiClass, uint spellId, byte slotIndex, byte domainLevel, byte metaType)
    {
        if (!_s.MemReady || !MetaMagicDef.IsValidSingle(metaType)) return false;
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero) return false;
        IntPtr msg = EngineFn.GetNWCMessage(app);
        if (msg == IntPtr.Zero) return false;
        EngineFn.SendSpellMemorize(msg, multiClass, spellId, slotIndex, domainLevel, metaType);
        return true;
    }

    /// <summary>Send unmemorize request (Major 0x06, Minor 0x11).</summary>
    internal static bool SendUnmemorize(byte multiClass, byte spellLevel, byte slotIndex)
    {
        if (!_s.MemReady) return false;
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero) return false;
        IntPtr msg = EngineFn.GetNWCMessage(app);
        if (msg == IntPtr.Zero) return false;
        EngineFn.SendSpellUnmemorize(msg, multiClass, spellLevel, slotIndex);
        return true;
    }

    private const ushort TargetBitSelf = 1;
    private const ushort TargetBitCreature = 2;
    private const ushort TargetBitGround = 4;
    private const ushort TargetBitItem = 8;
    private const ushort TargetBitDoor = 16;
    private const ushort TargetBitPlaceable = 32;
    private const ushort TargetBitsFallback = TargetBitSelf | TargetBitCreature | TargetBitGround;

    /// <summary>Smart cast: uses Verus-verified contextual dispatch to cast directly on self/target or enter
    /// NWN's native targeting cursor/AoE decal. <paramref name="spontaneous"/> is NWN's Cleric/Druid spontaneous
    /// conversion flag (bit 37 / wire flag 0x04), not spontaneous-caster classes such as Sorcerer or Bard.
    /// When <paramref name="directOnTarget"/> is true (Spell Radial opened while highlighting a world object),
    /// any spell whose <c>TargetType</c> accepts that object casts immediately without prompting for an area click
    /// (while still protecting against buffing hostile foes).</summary>
    internal static void CastSpell(
        SpellbookSnapshot snap, uint spellId, byte classIdx, byte domainLevel, byte meta,
        bool spontaneous, bool forceSelf = false, bool forceCursor = false, bool directOnTarget = false)
    {
        if (!MetaMagicDef.IsValidSingle(meta)) return;
        SpellInfo? info = GetSpellInfo(spellId);
        ushort targetType = info?.TargetType ?? TargetBitsFallback;
        bool hostile = info?.Hostile ?? false;

        byte dispatch;
        if (!forceSelf && !forceCursor && TabTargetService.Active && TabTargetService.Lock != 0
            && TabTarget.Cast.V != (int)TabTargetCore.CastMode.Normal && TabTargetService.ConsumeSelectHold())
            forceCursor = true;
        if (forceSelf) dispatch = SpellDispatch.OnSelf;
        else if (forceCursor) dispatch = SpellDispatch.Cursor;
        else
        {
            RustHost.SpellClassifyTarget(snap.Target.Kind, targetType, hostile, out _, out dispatch);
            if (directOnTarget && dispatch == SpellDispatch.Cursor && snap.Target.Valid)
            {
                bool accepts = snap.Target.Kind switch
                {
                    SpellTargetKind.Neutral => (targetType & (TargetBitCreature | TargetBitGround)) != 0,
                    SpellTargetKind.Friend => (targetType & TargetBitCreature) != 0,
                    SpellTargetKind.Hostile => hostile && (targetType & (TargetBitCreature | TargetBitGround)) != 0,
                    SpellTargetKind.Door => (targetType & (TargetBitDoor | TargetBitGround)) != 0,
                    SpellTargetKind.Placeable => (targetType & (TargetBitPlaceable | TargetBitGround)) != 0,
                    SpellTargetKind.Item => (targetType & TargetBitItem) != 0,
                    _ => false,
                };
                if (accepts) dispatch = SpellDispatch.OnTarget;
            }
        }

        if (dispatch == SpellDispatch.OnSelf && _s.CastReady && snap.PlayerOid != TargetSnapshot.Invalid)
        {
            DirectCast(spellId, snap.PlayerOid, snap.PlayerPos, classIdx, domainLevel, meta, spontaneous);
            return;
        }
        if (dispatch == SpellDispatch.OnTarget && _s.CastReady && snap.Target.Valid)
        {
            DirectCast(spellId, snap.Target.Oid, snap.Target.Pos, classIdx, domainLevel, meta, spontaneous);
            return;
        }

        // Fall back to NWN's native targeting cursor / AoE decal
        long packed = RustHost.SpellPackId((ushort)spellId, classIdx, domainLevel, meta, spontaneous);
        if (_s.TargetCursorReady)
        {
            ActivateNativeTargetCursor(packed, isSla: false);
            return;
        }
        // Last-resort direct cast on target or self if target cursor isn't available
        if (_s.CastReady)
        {
            uint oid = snap.Target.Valid ? snap.Target.Oid : snap.PlayerOid;
            Vector3 pos = snap.Target.Valid ? snap.Target.Pos : snap.PlayerPos;
            DirectCast(spellId, oid, pos, classIdx, domainLevel, meta, spontaneous);
        }
    }

    private static void DirectCast(
        uint spellId, uint targetOid, Vector3 pos, byte classIdx, byte domainLevel, byte meta, bool spontaneous)
    {
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero) return;
        uint me = new CClientExoApp(app).Internal.PlayerCreatureId;
        IntPtr cre = me == TargetSnapshot.Invalid ? IntPtr.Zero : EngineFn.GetGameObject(app, me);
        if (cre == IntPtr.Zero) return;
        var v = new Vec3 { X = pos.X, Y = pos.Y, Z = pos.Z };
        EngineFn.PerformCastSpell(cre, spellId, targetOid, VectorArg.Of(&v), classIdx, domainLevel, meta, spontaneous ? 1 : 0);
    }

    private static void ActivateNativeTargetCursor(long packedSpellMenuId, bool isSla)
    {
        if (_s.OpNewSym == IntPtr.Zero || _s.ActionTargetActivateSym == IntPtr.Zero) return;
        var opNew = (delegate* unmanaged[Cdecl]<nuint, IntPtr>)_s.OpNewSym;
        IntPtr mem = opNew((nuint)EngineLayout.SpellActionTargetSize);
        if (mem == IntPtr.Zero) return;
        EngineFn.SpellActionTargetCtor(mem);
        CResRefVal emptyIcon = default;
        if (OperatingSystem.IsWindows())
        {
            var actWin = (delegate* unmanaged[Cdecl]<IntPtr, long, CResRefVal*, int, void>)_s.ActionTargetActivateSym;
            actWin(mem, packedSpellMenuId, &emptyIcon, isSla ? 1 : 0);
        }
        else
        {
            var actLin = (delegate* unmanaged[Cdecl]<IntPtr, long, CResRefVal, int, void>)_s.ActionTargetActivateSym;
            actLin(mem, packedSpellMenuId, emptyIcon, isSla ? 1 : 0);
        }
    }

    /// <summary>Ensure SDL emits text-input events for inline rename / search boxes.</summary>
    internal static void StartTextInput()
    {
        if (EngineFn.SdlStartTextInput != null) EngineFn.SdlStartTextInput();
    }

    /// <summary>Live SDL modifier state bitmask (0 when off-device).</summary>
    internal static int GetModState()
        => EngineFn.SdlGetModState != null ? EngineFn.SdlGetModState() : 0;

    /// <summary>Play a stock NWN GUI sound effect if <c>ui.sounds</c> and <c>spellbook.sounds</c> are enabled.</summary>
    internal static void PlaySound(string resref)
    {
        if (!UiKnobs.Sounds.V || !SpellbookKnobs.Sounds.V) return;
        UiSound.Play(resref);
    }

    /// <summary>Open NWN's native <c>CSpellInfoPanel</c> modal examine dialog for <paramref name="spellId"/>.</summary>
    internal static void ExamineSpell(uint spellId)
    {
        if (!_s.ExamineReady || _s.OpNewSym == IntPtr.Zero) return;
        var opNew = (delegate* unmanaged[Cdecl]<nuint, IntPtr>)_s.OpNewSym;
        IntPtr mem = opNew((nuint)EngineLayout.SpellInfoPanelSize);
        if (mem == IntPtr.Zero) return;
        EngineFn.SpellInfoPanelCtor(mem, spellId);
        EngineFn.ModalPanelActivate(mem);
    }

    /// <summary>Apply a saved memorization loadout for <paramref name="cv"/> using the Verus-verified Rust diff planner.</summary>
    internal static int ApplyMemLoadout(CasterClassView cv, SpellbookSnapshot snap, ReadOnlySpan<CxLoadoutEntry> entries)
    {
        if (!_s.MemReady || !cv.MemorizesSpells) return 0;
        int totalOps = 0;
        Span<CxMemSlot> curBuf = _s.MemSlotBuf;
        Span<CxDesiredSpell> desBuf = _s.DesSpellBuf;
        Span<CxMemOp> opBuf = _s.MemOpBuf;

        for (byte lv = 0; lv < SpellbookSnapshot.MaxLevels; lv++)
        {
            var slots = cv.Memorized[lv];
            int nCur = Math.Min(slots.Count, SpellbookSnapshot.MaxLevelSlots);
            if (nCur == 0) continue;
            for (int i = 0; i < nCur; i++)
            {
                MemSlotItem m = slots[i];
                curBuf[i] = new CxMemSlot
                {
                    SpellId = m.SpellId,
                    Meta = m.Meta,
                    IsDomain = m.IsDomain ? (byte)1 : (byte)0,
                    Readied = m.Readied ? (byte)1 : (byte)0,
                };
            }
            int nDes = 0;
            for (int i = 0; i < entries.Length && nDes < SpellbookSnapshot.MaxLevelSlots; i++)
            {
                if (entries[i].Level != lv) continue;
                if (GetSpellInfo(entries[i].SpellId) is not { Defined: true }) continue;
                desBuf[nDes++] = new CxDesiredSpell
                {
                    SpellId = entries[i].SpellId,
                    Meta = entries[i].Meta,
                    IsDomain = entries[i].IsDomain,
                };
            }
            int nOps = RustHost.SpellPlanLevelDiff(curBuf[..nCur], desBuf[..nDes], opBuf);
            for (int k = 0; k < nOps; k++)
            {
                CxMemOp op = opBuf[k];
                if (op.Kind == 0)
                {
                    SendUnmemorize(cv.MultiClassIdx, lv, op.SlotIdx);
                }
                else
                {
                    int domBase = lv - snap.MetaCost(op.Meta);
                    byte domLv = op.IsDomain != 0 && domBase is >= 0 and < SpellbookSnapshot.MaxLevels ? (byte)domBase : (byte)0;
                    SendMemorize(cv.MultiClassIdx, op.SpellId, op.SlotIdx, domLv, op.Meta);
                }
                totalOps++;
            }
        }
        return totalOps;
    }

    // ---- helpers ----

    internal static uint[] ReadValidSubSpells(CNWSpell sp, uint spellId, uint spellCount)
    {
        ReadOnlySpan<uint> rawSubs = sp.SubRadialList;
        if (rawSubs.IsEmpty) return Array.Empty<uint>();
        int valid = 0;
        for (int i = 0; i < rawSubs.Length; i++)
        {
            uint sid = rawSubs[i];
            if (sid < spellCount && sid != spellId) valid++;
        }
        if (valid == 0) return Array.Empty<uint>();
        var result = new uint[valid];
        int w = 0;
        for (int i = 0; i < rawSubs.Length; i++)
        {
            uint sid = rawSubs[i];
            if (sid < spellCount && sid != spellId) result[w++] = sid;
        }
        return result;
    }

    private static string DecodeResRef(Span<byte> raw)
    {
        int n = 0;
        while (n < raw.Length && raw[n] != 0) n++;
        return n == 0 ? "" : Encoding.ASCII.GetString(raw[..n]).ToLowerInvariant();
    }

    private static string ReadCString(IntPtr p)
    {
        if (p == IntPtr.Zero) return "";
        byte* b = (byte*)p;
        int n = 0;
        while (n < 64 && b[n] != 0) n++;
        return n == 0 ? "" : Encoding.UTF8.GetString(b, n);
    }
}
