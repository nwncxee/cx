using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Sound;

/// <summary>
/// Data-driven barefoot footstep resolution via optional <c>Barefoot</c> columns in <c>footstepsounds.2da</c> and
/// <c>parts_*.2da</c>. When a creature is barefoot and its resolved <c>footstepsounds.2da</c> row names a replacement
/// row in its <c>Barefoot</c> column, both engine footsteps and weather wet/snow footsteps redirect to that row,
/// preserving per-surface-material sound variation.
/// </summary>
public sealed unsafe class BarefootFootstepService : IExtenderService
{
    /// <summary>Total body/armor part slots in <c>CAPart.2da</c> and <c>CCAppearanceInfo</c>.</summary>
    internal const int PartCount = 19;
    /// <summary>Foot and robe part indices matching <c>ITEM_APPR_ARMOR_MODEL_*</c> and <c>capart.2da</c>.</summary>
    internal const int PartRFoot = 0, PartLFoot = 1, PartRobe = 18;
    /// <summary>Number of <c>parts_*.2da</c> tables held on <c>CTwoDimArrays</c>.</summary>
    internal const int PartTableCount = 12;
    /// <summary>First <c>parts_robe.2da</c> positional hide-flag column (<c>HIDEFOOTR</c> at col 2).</summary>
    private const int RobeHideColBase = 2;
    /// <summary>Minimum armor/robe part index that overrides the creature's base body part (matches <c>CreateBodyParts</c>).</summary>
    private const ushort MinArmorPart = 3;
    /// <summary>Armor part sentinel (<c>255</c>) that falls back to the creature's base body part.</summary>
    private const ushort InheritBodyPart = 255;
    /// <summary>Stock NWN bare-foot model row in <c>parts_foot.2da</c> used when no <c>parts_*.2da</c> declares <c>Barefoot</c>.</summary>
    internal const ushort StockBareFootPart = 1;
    /// <summary>Row <c>PlayFootstep</c> forces when stealth/soft-step is active.</summary>
    private const int SoftStepRow = 3;
    /// <summary>Hook chain priority: innermost (runs after <c>Footfall</c> at 50, immediately before the engine).</summary>
    private const int HookPriority = 10;
    /// <summary>A caller-owned <c>CExoString</c> value size (<c>{char* buf; uint len; uint cap}</c>). not-an-offset: value size.</summary>
    private const int ExoSize = 16;

    /// <summary>Table indices matching the 12 <c>CTwoDimArrays.Parts*</c> fields.</summary>
    internal const int TableBelt = 0, TableBicep = 1, TableChest = 2, TableFoot = 3,
                       TableForearm = 4, TableHand = 5, TableLegs = 6, TableNeck = 7,
                       TablePelvis = 8, TableShin = 9, TableShoulder = 10, TableRobe = 11;

    /// <summary>Maps each of the 19 <c>capart.2da</c> / <c>CCAppearanceInfo</c> part slots to its <c>parts_*.2da</c> table.</summary>
    internal static readonly int[] PartToTable =
    [
        TableFoot,     // 0: RFOOT
        TableFoot,     // 1: LFOOT
        TableShin,     // 2: RSHIN
        TableShin,     // 3: LSHIN
        TableLegs,     // 4: LEGL
        TableLegs,     // 5: LEGR
        TablePelvis,   // 6: PELVIS
        TableChest,    // 7: CHEST
        TableBelt,     // 8: BELT
        TableNeck,     // 9: NECK
        TableForearm,  // 10: FORER
        TableForearm,  // 11: FOREL
        TableBicep,    // 12: BICEPR
        TableBicep,    // 13: BICEPL
        TableShoulder, // 14: SHOR
        TableShoulder, // 15: SHOL
        TableHand,     // 16: HANDR
        TableHand,     // 17: HANDL
        TableRobe,     // 18: ROBE
    ];

    /// <summary>Tri-state vote from an active <c>parts_*.2da</c> row's <c>Barefoot</c> column.</summary>
    internal enum PartVote : sbyte
    {
        Neutral = -1,
        Shod = 0,
        Barefoot = 1,
    }

    private sealed class BarefootState
    {
        public PlayFootstepFn* Next;
        public IntPtr ColBarefoot;
        public IntPtr ColFootstepType;
        public IntPtr ColModelType;
        public bool Armed;
        public IntPtr CachedFootstepsTable;
        public int FootstepsBarefootCol = -1;
        public readonly IntPtr[] CachedPartTables = new IntPtr[PartTableCount];
        public readonly int[] PartBarefootCols = new int[PartTableCount];
        public bool AnyPartTableHasBarefoot;
    }

    private static readonly IntPtr _rulesSym = Native.Sym(SymbolMap.Rules);
    private static readonly BarefootState _s = new();

    public void Initialize(ExtenderLog log, HookService hooks)
    {
        SelfCheckGuard.Run("BarefootFootstepService.SelfCheck", log, () => SelfCheck(log));

        if (!SymbolMap.Require(log, "BarefootFootsteps",
                SymbolMap.PlayFootstep, SymbolMap.C2DAGetINTEntry, SymbolMap.C2DAGetINTEntryByCol,
                SymbolMap.C2DAGetColumnIndex, SymbolMap.C2DAGetCExoStringEntry,
                SymbolMap.ExoStringInit, SymbolMap.ExoStringDtor, SymbolMap.Rules)
            || !EngineLayout.Require(log, "BarefootFootsteps",
                "CNWRules", "CTwoDimArrays", "CNWCCreature", "CNWCObject", "CPathfindInformation", "CCAppearanceInfo")
            || EngineFn.ExoStringInit == null)
            return;

        _s.ColBarefoot = AllocExoString("Barefoot"u8);
        _s.ColFootstepType = AllocExoString("FootstepType"u8);
        _s.ColModelType = AllocExoString("MODELTYPE"u8);
        Array.Fill(_s.PartBarefootCols, -1);

        _s.Next = hooks.ChainPlayFootstep(&OnPlayFootstep, HookPriority);
        if (_s.Next == null)
        {
            log.Info("BarefootFootsteps: CNWCCreature::PlayFootstep chain refused -- barefoot redirection disabled");
            return;
        }
        _s.Armed = true;
        log.Info("BarefootFootsteps: armed -- footstepsounds.2da Barefoot column active");
    }

    private static IntPtr AllocExoString(ReadOnlySpan<byte> utf8)
    {
        IntPtr mem = (IntPtr)NativeMemory.AllocZeroed(ExoSize);
        fixed (byte* p = utf8) EngineFn.ExoStringInit(mem, p, uint.MaxValue);
        return mem;
    }

    /// <summary>
    /// Resolve the effective <c>footstepsounds.2da</c> row for <paramref name="creature"/> given its already-resolved
    /// base row <paramref name="baseRow"/> (including stealth/soft-step). Shared by <see cref="Alloy.Weather"/>
    /// wet/snow footsteps and the <c>PlayFootstep</c> hook. Hot path: zero allocations.
    /// </summary>
    internal static int ResolveRow(IntPtr creature, int baseRow)
    {
        if (!_s.Armed || creature == IntPtr.Zero || baseRow < 0) return baseRow;
        IntPtr tables = StepTables();
        if (tables == IntPtr.Zero) return baseRow;
        var t = new CTwoDimArrays(tables);
        int bareCol = FootstepsBarefootColumn(t.FootstepSounds);
        if (bareCol < 0) return baseRow;

        int altRow = -1;
        if (EngineFn.C2DAGetINTEntryByCol(t.FootstepSounds, baseRow, bareCol, &altRow) == 0 || altRow < 0)
            return baseRow;

        var c = new CNWCCreature(creature);
        CPathfindInformation pf = c.Pathfind;
        if (pf.IsNull) return baseRow;
        if (!IsPartBasedModel(t.Appearance, pf.Appearance)) return baseRow;

        return IsCreatureBarefoot(t, new CCAppearanceInfo(pf.Ptr)) ? altRow : baseRow;
    }

    [UnmanagedCallersOnly]
    private static void OnPlayFootstep(IntPtr creature)
    {
        PlayFootstepFn* next = _s.Next;
        if (next == null) return;
        PlayFootstepFn orig = *next;
        if (orig == null) return;
        if (!_s.Armed || creature == IntPtr.Zero)
        {
            orig(creature);
            return;
        }

        var o = new CNWCObject(creature);
        if (o.AreaPtr == IntPtr.Zero || o.FootstepSkip != 0)
        {
            orig(creature);
            return;
        }

        int targetRow = ResolveForHook(creature, out int baseRow);
        if (targetRow < 0 || targetRow == baseRow)
        {
            orig(creature);
            return;
        }

        var c = new CNWCCreature(creature);
        int savedType = c.FootstepType;
        int savedSoft = c.SoftStep;
        c.FootstepType = targetRow;
        c.SoftStep = 0;
        try
        {
            orig(creature);
        }
        finally
        {
            c.FootstepType = savedType;
            c.SoftStep = savedSoft;
        }
    }

    private static int ResolveForHook(IntPtr creature, out int baseRow)
    {
        baseRow = -1;
        IntPtr tables = StepTables();
        if (tables == IntPtr.Zero) return -1;
        var t = new CTwoDimArrays(tables);
        if (FootstepsBarefootColumn(t.FootstepSounds) < 0) return -1;

        var c = new CNWCCreature(creature);
        CPathfindInformation pf = c.Pathfind;
        if (pf.IsNull) return -1;

        int row = c.FootstepType;
        if (row == -1)
        {
            if (EngineFn.C2DAGetINTEntry(t.Appearance, pf.Appearance, _s.ColFootstepType, &row) == 0)
                row = -1;
        }
        if (row < 0) return -1;
        if (c.SoftStep == 1) row = SoftStepRow;

        baseRow = row;
        return ResolveRow(creature, row);
    }

    private static IntPtr StepTables()
    {
        IntPtr rules = _rulesSym == IntPtr.Zero ? IntPtr.Zero : *(IntPtr*)_rulesSym;
        return rules == IntPtr.Zero ? IntPtr.Zero : new CNWRules(rules).TwoDimArrays;
    }

    private static int FootstepsBarefootColumn(IntPtr footstepsTable)
    {
        if (footstepsTable == IntPtr.Zero) return -1;
        if (_s.CachedFootstepsTable != footstepsTable)
        {
            _s.CachedFootstepsTable = footstepsTable;
            _s.FootstepsBarefootCol = EngineFn.C2DAGetColumnIndex(footstepsTable, _s.ColBarefoot);
        }
        return _s.FootstepsBarefootCol;
    }

    private static bool IsPartBasedModel(IntPtr appearanceTable, int appearanceRow)
    {
        if (appearanceTable == IntPtr.Zero || appearanceRow < 0) return false;
        byte* exo = stackalloc byte[ExoSize];
        NativeMemory.Clear(exo, (nuint)ExoSize);
        bool isPart = false;
        if (EngineFn.C2DAGetCExoStringEntry(appearanceTable, appearanceRow, _s.ColModelType, (IntPtr)exo) != 0)
        {
            byte* s = *(byte**)exo;
            if (s != null)
                isPart = s[0] == (byte)'P' || s[0] == (byte)'p';
        }
        EngineFn.ExoStringDtor((IntPtr)exo);
        return isPart;
    }

    private static bool IsCreatureBarefoot(CTwoDimArrays t, CCAppearanceInfo info)
    {
        Span<IntPtr> tables = stackalloc IntPtr[PartTableCount];
        FillPartTables(t, tables);
        RefreshPartBarefootColumns(tables);

        Span<ushort> effective = stackalloc ushort[PartCount];
        ResolveEffectiveParts(info.ArmorWorn != 0, info.ArmorParts, info.BodyParts, effective,
            t.PartsRobe != IntPtr.Zero ? &IsHiddenByRobe : null, t.PartsRobe);

        if (!_s.AnyPartTableHasBarefoot)
            return EvaluateStockFallback(effective);

        Span<PartVote> votes = stackalloc PartVote[PartCount];
        for (int i = 0; i < PartCount; i++)
        {
            ushort part = effective[i];
            if (part == 0)
            {
                votes[i] = PartVote.Neutral;
                continue;
            }
            int ti = PartToTable[i];
            int col = _s.PartBarefootCols[ti];
            IntPtr tbl = tables[ti];
            if (col < 0 || tbl == IntPtr.Zero)
            {
                votes[i] = PartVote.Neutral;
                continue;
            }
            int v = 0;
            votes[i] = EngineFn.C2DAGetINTEntryByCol(tbl, part, col, &v) == 0
                ? PartVote.Neutral
                : v == 0 ? PartVote.Shod : PartVote.Barefoot;
        }
        return EvaluatePartVotes(votes);
    }

    private static void FillPartTables(CTwoDimArrays t, Span<IntPtr> dst)
    {
        dst[TableBelt] = t.PartsBelt;
        dst[TableBicep] = t.PartsBicep;
        dst[TableChest] = t.PartsChest;
        dst[TableFoot] = t.PartsFoot;
        dst[TableForearm] = t.PartsForearm;
        dst[TableHand] = t.PartsHand;
        dst[TableLegs] = t.PartsLegs;
        dst[TableNeck] = t.PartsNeck;
        dst[TablePelvis] = t.PartsPelvis;
        dst[TableShin] = t.PartsShin;
        dst[TableShoulder] = t.PartsShoulder;
        dst[TableRobe] = t.PartsRobe;
    }

    private static void RefreshPartBarefootColumns(ReadOnlySpan<IntPtr> tables)
    {
        bool changed = false;
        for (int i = 0; i < PartTableCount; i++)
        {
            if (_s.CachedPartTables[i] == tables[i]) continue;
            _s.CachedPartTables[i] = tables[i];
            _s.PartBarefootCols[i] = tables[i] != IntPtr.Zero
                ? EngineFn.C2DAGetColumnIndex(tables[i], _s.ColBarefoot)
                : -1;
            changed = true;
        }
        if (!changed) return;
        bool any = false;
        for (int i = 0; i < PartTableCount; i++)
        {
            if (_s.PartBarefootCols[i] >= 0) { any = true; break; }
        }
        _s.AnyPartTableHasBarefoot = any;
    }

    private static bool IsHiddenByRobe(IntPtr partsRobe, ushort robePart, int partIndex)
    {
        int hide = 0;
        // Mirrors CNWCCreatureAppearance::CreateBodyParts: empty/invalid HIDE cell or 1 hides the part.
        return EngineFn.C2DAGetINTEntryByCol(partsRobe, robePart, partIndex + RobeHideColBase, &hide) == 0 || hide == 1;
    }

    /// <summary>Resolve a single part index from armor and body arrays the way <c>CreateBodyParts</c> does.</summary>
    internal static ushort ResolveRawPart(bool armorWorn, ushort armorPart, ushort bodyPart)
        => !armorWorn ? bodyPart : (armorPart < MinArmorPart || armorPart == InheritBodyPart) ? bodyPart : armorPart;

    /// <summary>Compute the 19 effective visible part indices, applying armor fallback and <c>parts_robe.2da</c> hide flags.</summary>
    internal static void ResolveEffectiveParts(
        bool armorWorn,
        ReadOnlySpan<ushort> armorParts,
        ReadOnlySpan<ushort> bodyParts,
        Span<ushort> effective,
        delegate*<IntPtr, ushort, int, bool> isHiddenByRobe,
        IntPtr robeContext)
    {
        ushort rawRobe = ResolveRawPart(armorWorn, armorParts[PartRobe], bodyParts[PartRobe]);
        ushort activeRobe = rawRobe >= MinArmorPart ? rawRobe : (ushort)0;
        effective[PartRobe] = activeRobe;
        bool checkRobe = activeRobe >= MinArmorPart && isHiddenByRobe != null;

        for (int i = 0; i < PartRobe; i++)
        {
            ushort p = ResolveRawPart(armorWorn, armorParts[i], bodyParts[i]);
            if (checkRobe && isHiddenByRobe(robeContext, activeRobe, i))
                p = 0;
            effective[i] = p;
        }
    }

    /// <summary>
    /// Combine tri-state votes from active <c>parts_*.2da</c> rows: any explicit <see cref="PartVote.Shod"/> (<c>0</c>)
    /// overrides <see cref="PartVote.Barefoot"/> (<c>1</c>); <see cref="PartVote.Neutral"/> (<c>****</c>) is ignored.
    /// </summary>
    internal static bool EvaluatePartVotes(ReadOnlySpan<PartVote> votes)
    {
        bool sawBarefoot = false;
        for (int i = 0; i < votes.Length; i++)
        {
            if (votes[i] == PartVote.Shod) return false;
            if (votes[i] == PartVote.Barefoot) sawBarefoot = true;
        }
        return sawBarefoot;
    }

    /// <summary>
    /// Stock fallback when no <c>parts_*.2da</c> declares a <c>Barefoot</c> column: barefoot iff at least one foot part
    /// is visible and every visible foot part is stock row <c>1</c>.
    /// </summary>
    internal static bool EvaluateStockFallback(ReadOnlySpan<ushort> effectiveParts)
    {
        ushort r = effectiveParts[PartRFoot];
        ushort l = effectiveParts[PartLFoot];
        if (r == 0 && l == 0) return false;
        return (r == 0 || r == StockBareFootPart) && (l == 0 || l == StockBareFootPart);
    }

    /// <summary>Pure row redirection helper shared by self-checks: applies <paramref name="barefootTarget"/> only when
    /// the creature is barefoot, part-based, and the row declares a valid replacement.</summary>
    internal static int RedirectRow(int baseRow, int barefootTarget, bool partBased, bool barefoot)
        => baseRow >= 0 && barefootTarget >= 0 && partBased && barefoot ? barefootTarget : baseRow;

    /// <summary>Self-check covering part resolution, robe hiding, stock fallback, tri-state skinmesh votes, and row redirection.
    /// Oracle: hand-written expected outcomes per scenario (stock parts, TDN single-slot skinmesh, layered skinmesh, polymorph).</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);

        // 1. Armor fallback rules (matches CreateBodyParts: < 3 or 255 inherits bodyPart).
        check.Expect(
            ResolveRawPart(false, 9, 1) == 1
            && ResolveRawPart(true, 0, 1) == 1
            && ResolveRawPart(true, 1, 1) == 1
            && ResolveRawPart(true, 2, 1) == 1
            && ResolveRawPart(true, 255, 1) == 1
            && ResolveRawPart(true, 3, 1) == 3
            && ResolveRawPart(true, 29, 1) == 29,
            "armor parts < 3 or 255 inherit the creature's body part; >= 3 override it");

        // 2. Stock fallback (footstepsounds.2da has Barefoot column, no parts_*.2da has Barefoot).
        Span<ushort> armor = stackalloc ushort[PartCount];
        Span<ushort> body = stackalloc ushort[PartCount];
        Span<ushort> eff = stackalloc ushort[PartCount];
        body[PartRFoot] = 1;
        body[PartLFoot] = 1;

        ResolveEffectiveParts(false, armor, body, eff, null, IntPtr.Zero);
        check.Expect(EvaluateStockFallback(eff) && RedirectRow(0, 18, true, true) == 18,
            "stock unarmored bare feet (1, 1) redirect row 0 to barefoot row 18");

        armor[PartRFoot] = 5;
        armor[PartLFoot] = 5;
        ResolveEffectiveParts(true, armor, body, eff, null, IntPtr.Zero);
        check.Expect(!EvaluateStockFallback(eff) && RedirectRow(0, 18, true, false) == 0,
            "stock armored boots (5, 5) keep row 0");

        armor[PartRFoot] = 5;
        armor[PartLFoot] = 1;
        ResolveEffectiveParts(true, armor, body, eff, null, IntPtr.Zero);
        check.Expect(!EvaluateStockFallback(eff),
            "mixed one boot + one bare foot stays shod under stock fallback");

        // Non-part-based appearance (e.g. polymorphed werewolf with stale bodyParts) never redirects.
        check.Expect(RedirectRow(0, 18, partBased: false, barefoot: true) == 0,
            "non-part-based appearance ignores stale body parts and keeps base row");

        // Rows without a Barefoot target (**** -> -1, e.g. dragon, horse, stealth soft without override) stay unchanged.
        check.Expect(RedirectRow(2, -1, partBased: true, barefoot: true) == 2
            && RedirectRow(SoftStepRow, -1, partBased: true, barefoot: true) == SoftStepRow
            && RedirectRow(SoftStepRow, 20, partBased: true, barefoot: true) == 20,
            "rows without a Barefoot target stay unchanged; stealth row redirects only if it declares one");

        // 3. Robe hide flags: robe < 3 hides nothing; robe >= 3 hides parts where callback returns true.
        body[PartRFoot] = 24;
        body[PartLFoot] = 3;
        armor.Clear();
        armor[PartRobe] = 2; // < 3: inactive robe
        ResolveEffectiveParts(true, armor, body, eff, &HideFootLOnly, IntPtr.Zero);
        check.Expect(eff[PartRobe] == 0 && eff[PartLFoot] == 3 && eff[PartRFoot] == 24,
            "robe index < 3 is inactive and hides no parts");

        // TDN-style single-slot skinmesh: robe >= 3 hides FOOTL; FOOTR carries paired skinmesh (24 = bare, 29 = boots).
        armor[PartRobe] = 62;
        armor[PartRFoot] = 24;
        armor[PartLFoot] = 3;
        ResolveEffectiveParts(true, armor, body, eff, &HideFootLOnly, IntPtr.Zero);
        check.Expect(eff[PartRobe] == 62 && eff[PartLFoot] == 0 && eff[PartRFoot] == 24,
            "active robe with HIDEFOOTL=1 zeroes FOOTL while preserving FOOTR");

        // 4. Tri-state part votes (TDN single-slot + layered skinmesh + full-body barefoot robe).
        Span<PartVote> votes = stackalloc PartVote[PartCount];
        votes.Fill(PartVote.Neutral);
        votes[PartRFoot] = PartVote.Barefoot; // TDN footr = bare feet, footl hidden/neutral
        check.Expect(EvaluatePartVotes(votes),
            "single-slot skinmesh: FOOTR=Barefoot with FOOTL hidden/neutral resolves barefoot");

        votes[PartRFoot] = PartVote.Shod;
        check.Expect(!EvaluatePartVotes(votes),
            "single-slot skinmesh: FOOTR=Shod resolves shod");

        // Layered skinmesh: bare body in pelvis (Barefoot) + optional shoes in footr (Shod overrides Barefoot).
        votes.Fill(PartVote.Neutral);
        votes[6] = PartVote.Barefoot; // pelvis base body
        check.Expect(EvaluatePartVotes(votes),
            "layered skinmesh: bare body in pelvis with neutral shoe slot resolves barefoot");

        votes[PartRFoot] = PartVote.Shod; // shoes overlaid in footr
        check.Expect(!EvaluatePartVotes(votes),
            "layered skinmesh: Shod (0) on shoe overlay overrides Barefoot (1) on base body");

        // Full-body barefoot robe hides booted footr, so only robe's Barefoot vote remains.
        armor.Clear();
        armor[PartRobe] = 11;
        armor[PartRFoot] = 29;
        armor[PartLFoot] = 29;
        ResolveEffectiveParts(true, armor, body, eff, &HideBothFeet, IntPtr.Zero);
        votes.Fill(PartVote.Neutral);
        if (eff[PartRFoot] != 0) votes[PartRFoot] = PartVote.Shod;
        if (eff[PartLFoot] != 0) votes[PartLFoot] = PartVote.Shod;
        if (eff[PartRobe] == 11) votes[PartRobe] = PartVote.Barefoot;
        check.Expect(eff[PartRFoot] == 0 && eff[PartLFoot] == 0 && EvaluatePartVotes(votes),
            "full-body barefoot robe hiding booted feet resolves barefoot");

        // All-neutral votes resolve shod (never misfires when a server only tags specific rows).
        votes.Fill(PartVote.Neutral);
        check.Expect(!EvaluatePartVotes(votes),
            "all-neutral votes resolve shod");

        // Stock fallback with both feet hidden resolves shod (conservative).
        check.Expect(!EvaluateStockFallback(eff),
            "stock fallback with both feet hidden stays shod");

        log.Info(check.Ok ? "BarefootFootstepService.SelfCheck: passed" : "BarefootFootstepService.SelfCheck: FAILED");
    }

    private static bool HideFootLOnly(IntPtr _, ushort robePart, int partIndex) => partIndex == PartLFoot;
    private static bool HideBothFeet(IntPtr _, ushort robePart, int partIndex) => partIndex == PartRFoot || partIndex == PartLFoot;
}
