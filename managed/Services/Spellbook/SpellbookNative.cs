using System;
using System.Collections.Generic;
using System.Numerics;
using System.Runtime.InteropServices;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Camera;
using CX.Services.Quickbar;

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
        public ToggleSpellBookFn ToggleSpellBook;
        public InvCloseForLevelupFn* CloseForLevelup;
        public StartLoadBarFn* LoadBar;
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
        public readonly Dictionary<uint, SpellInfo> SpellCache = new(512);
        public readonly Dictionary<byte, string> ClassNameCache = new(32);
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
                SymbolMap.RulesMetaMagicCost, SymbolMap.SpellGetLevel, SymbolMap.StatsSpellMinAbilityMet))
            return false;

        if (!EngineLayout.Require(log, "CX spellbook",
                "CGuiInGame", "CNWRules", "CNWClass", "CNWDomain", "CNWSpellArray", "CNWSpell",
                "CNWCCreature", "CNWCCreatureStats", "CNWCCreatureStats_ClassInfo",
                "CExoArrayListUInt", "CExoArrayListPtr", "CNWCStats_Spell", "CNWCObject"))
            return false;

        _s.RulesSym = Native.Sym(SymbolMap.Rules);
        _s.MemReady = SymbolMap.Require(log, "CX spellbook memorize",
            SymbolMap.GetNWCMessage, SymbolMap.SendSpellMemorize, SymbolMap.SendSpellUnmemorize);
        _s.CastReady = SymbolMap.Require(log, "CX spellbook direct cast",
            SymbolMap.PerformCastSpell, SymbolMap.PerformCastSla);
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

        _s.ToggleSpellBook = hooks.InstallToggleSpellBook(&OnToggleSpellBook);
        if (_s.ToggleSpellBook == null)
        {
            log.Always("SpellbookService: ToggleSpellBook hook refused -- stock spellbook runs");
            return false;
        }
        if (SymbolMap.Resolve(SymbolMap.InvCloseForLevelup, null) != IntPtr.Zero)
            _s.CloseForLevelup = hooks.ChainInvCloseForLevelup(&OnCloseForLevelup, 20);
        if (SymbolMap.Resolve(SymbolMap.StartLoadBar, null) != IntPtr.Zero)
            _s.LoadBar = hooks.ChainStartLoadBar(&OnLoadBar, 20);
        return true;
    }

    internal static bool MemReady => _s.MemReady;
    internal static bool CastReady => _s.CastReady;

    internal static void ClearCaches()
    {
        _s.SpellCache.Clear();
        _s.ClassNameCache.Clear();
    }

    // ---- hooks ----

    [UnmanagedCallersOnly]
    private static void OnToggleSpellBook(IntPtr gui)
    {
        if (SpellbookKnobs.Enabled.V)
        {
            SpellbookService.ToggleSpellbook();
            return;
        }
        _s.ToggleSpellBook(gui);
    }

    [UnmanagedCallersOnly]
    private static void OnCloseForLevelup(IntPtr gui)
    {
        SpellbookService.CloseAllModals();
        if (_s.CloseForLevelup != null) (*_s.CloseForLevelup)(gui);
    }

    [UnmanagedCallersOnly]
    private static IntPtr OnLoadBar(IntPtr gui, int a, IntPtr label, int show)
    {
        SpellbookService.OnAreaTransition();
        return _s.LoadBar != null ? (*_s.LoadBar)(gui, a, label, show) : IntPtr.Zero;
    }

    /// <summary>Close the stock spellbook if it is open when the user switches CX Spellbook on.</summary>
    internal static void CloseStockIfOpen()
    {
        IntPtr app = PlayerIdentity.App();
        if (app == IntPtr.Zero || _s.ToggleSpellBook == null) return;
        CGuiInGame gui = new CClientExoApp(app).Internal.InGameGui;
        if (!gui.IsNull && gui.Spellbook != IntPtr.Zero)
            _s.ToggleSpellBook(gui.Ptr);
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
        return rules;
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
        snap.CharacterKey = PlayerIdentity.Key();
        if (playerOid == 0 || playerOid == TargetSnapshot.Invalid) return false;

        IntPtr crePtr = EngineFn.GetGameObject(app, playerOid);
        if (crePtr == IntPtr.Zero) return false;
        var cre = new CNWCCreature(crePtr);
        snap.PlayerPos = new CNWCObject(crePtr).Position;

        CNWCCreatureStats stats = cre.Stats;
        CNWRules rules = Rules();
        if (stats.IsNull || rules.IsNull) return false;

        // Metamagic feats & live ruleset costs
        for (int i = 1; i < MetaMagicDef.Bits.Length; i++)
        {
            byte bit = MetaMagicDef.Bits[i];
            snap.MetaCosts[i] = rules.RulesMetaMagicCost(bit);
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

            var cv = new CasterClassView
            {
                MultiClassIdx = mc,
                ClassId = cid,
                ClassName = GetClassName(rules, cid),
                ClassLevel = ci.Level,
                MemorizesSpells = cls.MemorizesSpells != 0,
                SpellbookRestricted = cls.SpellbookRestricted != 0,
                PickDomains = cls.PickDomains != 0,
                School = ci.School,
                Domain1 = ci.Domain1,
                Domain2 = ci.Domain2,
            };
            cv.ClearLevels();

            Span<byte> spdLeft = ci.SpellsPerDayLeft;
            for (byte lv = 0; lv < 10; lv++)
            {
                cv.SpellsPerDayLeft[lv] = spdLeft[lv];
                cv.MinAbilityMet[lv] = stats.StatsSpellMinAbilityMet(mc, lv) != 0;

                // Memorized slots (prepared casters)
                if (cv.MemorizesSpells)
                {
                    CExoArrayListPtr memList = ci.MemorizedLists[lv];
                    int memCount = Math.Clamp(memList.Count, 0, 32);
                    IntPtr* ptrs = (IntPtr*)memList.Data;
                    for (byte s = 0; s < memCount; s++)
                    {
                        IntPtr spPtr = ptrs != null ? ptrs[s] : IntPtr.Zero;
                        if (spPtr == IntPtr.Zero)
                        {
                            cv.Memorized[lv].Add(new MemSlotItem(s, uint.MaxValue, 0, false, false));
                        }
                        else
                        {
                            var ms = new CNWCStats_Spell(spPtr);
                            cv.Memorized[lv].Add(new MemSlotItem(s, ms.SpellId, ms.MetaType, ms.IsDomain != 0, ms.Readied != 0));
                        }
                    }
                    if (memCount > 0 && cv.MinAbilityMet[lv]) cv.MaxDisplayLevel = lv;
                }

                // Known spells (supports all 4 custom-hak combinations of MemorizesSpells x SpellbookRestricted,
                // plus prestige caster progression where slots exist even below base MinCastingLevel)
                if (cv.SpellbookRestricted)
                {
                    CExoArrayListUInt knownList = ci.KnownLists[lv];
                    int kCount = Math.Clamp(knownList.Count, 0, 2048);
                    uint* ids = (uint*)knownList.Data;
                    for (int k = 0; k < kCount && ids != null; k++)
                    {
                        uint sid = ids[k];
                        if (sid < (uint)spellCount)
                            cv.Known[lv].Add(new KnownSpellItem(sid, false, lv));
                    }
                }
                else if (cv.ClassLevel >= cls.MinCastingLevel
                         || (cv.MemorizesSpells && cv.Memorized[lv].Count > 0)
                         || spdLeft[lv] > 0)
                {
                    // Unrestricted caster (Cleric, Druid, Paladin, Ranger, or custom hak class): scan spell array + domains
                    for (int sid = 0; sid < spellCount; sid++)
                    {
                        CNWSpell sp = spellArr.SpellAt(sid);
                        if (sp.SpellGetLevel(cid) == lv)
                            cv.Known[lv].Add(new KnownSpellItem((uint)sid, false, lv));
                    }
                    if (cv.PickDomains)
                    {
                        AddDomainSpell(rules, cv.Domain1, lv, spellCount, cv.Known[lv]);
                        AddDomainSpell(rules, cv.Domain2, lv, spellCount, cv.Known[lv]);
                    }
                }

                if (!cv.MemorizesSpells && (cv.Known[lv].Count > 0 || spdLeft[lv] > 0) && cv.MinAbilityMet[lv])
                    cv.MaxDisplayLevel = lv;
            }

            snap.Classes.Add(cv);
            AggregateReadySpells(cv, snap);
        }

        return true;
    }

    private static void AddDomainSpell(CNWRules rules, byte domainId, byte lv, int spellCount, List<KnownSpellItem> dst)
    {
        if (domainId == byte.MaxValue || domainId >= rules.NumDomains) return;
        uint sid = rules.Domains[domainId].Spells[lv];
        if (sid != uint.MaxValue && sid < (uint)spellCount)
            dst.Add(new KnownSpellItem(sid, true, lv));
    }

    private static void AggregateReadySpells(CasterClassView cv, SpellbookSnapshot snap)
    {
        if (cv.MemorizesSpells)
        {
            // Group memorized slots by (spellId, level, meta, domainLevel) counting ready & total
            var counts = new Dictionary<(uint SpellId, byte Level, byte Meta, byte Dom), (byte Ready, byte Total)>();
            for (byte lv = 0; lv < 10; lv++)
            {
                var slots = cv.Memorized[lv];
                for (int i = 0; i < slots.Count; i++)
                {
                    MemSlotItem m = slots[i];
                    if (m.IsEmpty) continue;
                    byte dom = m.IsDomain ? (byte)Math.Max(0, lv - snap.MetaCost(m.Meta)) : (byte)0;
                    var key = (m.SpellId, lv, m.Meta, dom);
                    counts.TryGetValue(key, out var c);
                    byte r = m.Readied && c.Ready < 255 ? (byte)(c.Ready + 1) : c.Ready;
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
            // Spontaneous caster (Sorcerer / Bard): each known spell has SpellsPerDayLeft[lv] uses
            for (byte lv = 0; lv < 10; lv++)
            {
                byte left = cv.SpellsPerDayLeft[lv];
                var known = cv.Known[lv];
                for (int i = 0; i < known.Count; i++)
                {
                    SpellInfo? info = GetSpellInfo(known[i].SpellId);
                    if (info == null) continue;
                    snap.ReadySpells.Add(new ReadySpellEntry(
                        known[i].SpellId, cv.MultiClassIdx, cv.ClassId, lv,
                        0, 0, false, left, info));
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
            return new TargetSnapshot(playerOid, SpellTargetKind.Self, "Self", new CNWCObject(player.Ptr).Position);

        IntPtr go = EngineFn.GetGameObject(app, oid);
        if (go == IntPtr.Zero && latchedTargetOid != TargetSnapshot.Invalid)
        {
            oid = TabTargetService.Lock;
            if (oid == 0 || oid == TargetSnapshot.Invalid) oid = player.HoveredOid;
            if (oid == playerOid)
                return new TargetSnapshot(playerOid, SpellTargetKind.Self, "Self", new CNWCObject(player.Ptr).Position);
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
        string name = objType == 5 ? ReadCreatureName(new CNWCCreature(go)) : kind switch
        {
            SpellTargetKind.Door => "Door",
            SpellTargetKind.Placeable => "Placeable",
            SpellTargetKind.Item => "Item",
            _ => "Target",
        };
        return new TargetSnapshot(oid, kind, name, pos);
    }

    private static byte ClassifyCreatureAttitude(CNWCCreature c) => c.Attitude switch
    {
        0 => SpellTargetKind.Neutral,
        1 => SpellTargetKind.Friend,
        _ => SpellTargetKind.Hostile,
    };

    private static string ReadCreatureName(CNWCCreature c)
    {
        CNWCCreatureStats st = c.Stats;
        if (st.IsNull) return "Creature";
        string ov = ReadSizedUtf8(st.OverrideName, st.OverrideNameLen);
        if (ov.Length > 0) return ov;
        string fn = ReadSizedUtf8(st.FirstName, st.FirstNameLen);
        string ln = ReadSizedUtf8(st.LastName, st.LastNameLen);
        if (fn.Length > 0 && ln.Length > 0) return $"{fn} {ln}";
        return fn.Length > 0 ? fn : ln.Length > 0 ? ln : "Creature";
    }

    private static bool HasFeat(CNWCCreatureStats stats, ushort featId)
    {
        if (ContainsFeat(stats.FeatsPtr, stats.FeatsCount, featId)) return true;
        return ContainsFeat(stats.BonusFeatsPtr, stats.BonusFeatsCount, featId);
    }

    private static bool ContainsFeat(IntPtr ptr, int count, ushort featId)
    {
        if (ptr == IntPtr.Zero || count <= 0) return false;
        int n = Math.Min(count, 4096);
        ushort* arr = (ushort*)ptr;
        for (int i = 0; i < n; i++)
            if (arr[i] == featId) return true;
        return false;
    }

    // ---- client-to-server actions ----

    /// <summary>Send memorize request (Major 0x06, Minor 0x10).</summary>
    internal static bool SendMemorize(byte multiClass, uint spellId, byte slotIndex, byte domainLevel, byte metaType)
    {
        if (!_s.MemReady) return false;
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

    /// <summary>Smart cast: uses Verus-verified contextual dispatch to cast directly on self/target or enter
    /// NWN's native targeting cursor/AoE decal. When <paramref name="directOnTarget"/> is true (Spell Radial
    /// opened while highlighting a world object), any spell whose <c>TargetType</c> accepts that object casts
    /// immediately without prompting for an area click (while still protecting against buffing hostile foes).</summary>
    internal static void CastSpell(
        SpellbookSnapshot snap, uint spellId, byte classIdx, byte domainLevel, byte meta,
        bool spontaneous, bool forceSelf = false, bool forceCursor = false, bool directOnTarget = false)
    {
        SpellInfo? info = GetSpellInfo(spellId);
        ushort targetType = info?.TargetType ?? 7;
        bool hostile = info?.Hostile ?? false;

        byte dispatch;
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

    /// <summary>Play a stock NWN GUI sound effect if <c>spellbook.sounds</c> is enabled.</summary>
    internal static void PlaySound(string resref)
    {
        if (!SpellbookKnobs.Sounds.V || string.IsNullOrEmpty(resref) || EngineFn.PlayGuiSound == null) return;
        ResRef r = ResRef.Of(resref, lower: true);
        EngineFn.PlayGuiSound(ResRefArg.Of(&r), 0);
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
        Span<CxMemSlot> curBuf = stackalloc CxMemSlot[32];
        Span<CxDesiredSpell> desBuf = stackalloc CxDesiredSpell[32];
        Span<CxMemOp> opBuf = stackalloc CxMemOp[64];

        for (byte lv = 0; lv < 10; lv++)
        {
            var slots = cv.Memorized[lv];
            int nCur = Math.Min(slots.Count, 32);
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
            for (int i = 0; i < entries.Length && nDes < 32; i++)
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
                    byte domLv = op.IsDomain != 0 ? (byte)Math.Max(0, lv - snap.MetaCost(op.Meta)) : (byte)0;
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

    private static string ReadSizedUtf8(IntPtr p, uint len)
    {
        if (p == IntPtr.Zero || len <= 1) return "";
        int n = (int)Math.Min(len - 1, 128u);
        return Encoding.UTF8.GetString((byte*)p, n).TrimEnd('\0');
    }
}
