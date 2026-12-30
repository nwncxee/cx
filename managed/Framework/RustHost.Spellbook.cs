using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Memorized spell slot input to the Verus-verified loadout diff planner.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMemSlot
{
    public uint SpellId;
    public byte Meta;
    public byte IsDomain;
    public byte Readied;
    public byte Pad;
}

/// <summary>Desired spell entry in a saved memorization loadout.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxDesiredSpell
{
    public uint SpellId;
    public byte Meta;
    public byte IsDomain;
    public byte Pad0;
    public byte Pad1;
}

/// <summary>Single memorization or unmemorization operation emitted by <see cref="RustHost.SpellPlanLevelDiff"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxMemOp
{
    /// <summary>0 = Unmemorize, 1 = Memorize.</summary>
    public byte Kind;
    public byte SlotIdx;
    public byte Meta;
    public byte IsDomain;
    public uint SpellId;
}

/// <summary>One spellbook loadout entry serialized by <see cref="RustHost.SpellEncodeLoadout"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxLoadoutEntry
{
    public byte Level;
    public byte Meta;
    public byte IsDomain;
    public byte Pad;
    public uint SpellId;
}

/// <summary>One quickbar slot of a spellbook loadout.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxQbSlotEntry
{
    public byte Slot;
    public byte Type;
    public byte Pad0;
    public byte Pad1;
    public uint Item;
    public uint Item2;
    public int Param;
    public uint Target;
    public long Spell;
}

/// <summary>One configured spell radial wedge serialized by <see cref="RustHost.SpellEncodeRadial"/>.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxRadialSlotEntry
{
    public byte Page;
    public byte Wedge;
    public byte ClassIdx;
    public byte DomainLevel;
    public byte Meta;
    public byte IsSla;
    public byte Pad0;
    public byte Pad1;
    public uint SpellId;
}

/// <summary>One auto-buff sequence step, used on the caster: a spell, a feat or a spell-like ability
/// (<c>cx_core::services::autobuff::BuffStep</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxBuffStep
{
    /// <summary><see cref="Kind"/> values (<c>BUFF_KIND_*</c> in <c>cx_core</c>).</summary>
    public const byte KindSpell = 0, KindFeat = 1, KindAbility = 2;

    /// <summary>The spell, or the feat for a <see cref="KindFeat"/> step.</summary>
    public uint SpellId;
    public byte ClassIdx;
    public byte DomainLevel;
    public byte Meta;
    /// <summary>Bit 0: a Cleric/Druid spontaneous conversion.</summary>
    public byte Flags;
    public byte Kind;
    /// <summary>The level a <see cref="KindAbility"/> step's creature holds the ability at.</summary>
    public byte CasterLevel;
    /// <summary>The sub-feat a <see cref="KindFeat"/> step picks, for a feat that offers a choice; 0 for none.</summary>
    public ushort Sub;
}

/// <summary>A paced run over an auto-buff sequence (<c>cx_core::services::autobuff::BuffRun</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxBuffRun
{
    /// <summary>0 idle, 1 about to send <see cref="Step"/>, 2 waiting for it to be spent.</summary>
    public byte Phase;
    public byte UsesBefore;
    public ushort Step;
    public ushort Count;
    public ushort Cast;
    public ushort Skipped;
    public ushort Pad0;
    public uint Pad1;
    public long SentAtMs;
}

/// <summary>Vertical band coordinates for Quickcast's metamagic bar and scrollable spell body.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxQuickcastChromeBands
{
    public float MetaY0;
    public float MetaY1;
    public float BodyY0;
    public float BodyY1;
}

/// <summary>What Quickcast's island is measured from, in scaled pixels (Rust <c>quickcast_island::IslandIn</c>).</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxIslandIn
{
    public float MaxW, MaxH, Scale, RowW, HeadH, MetaH, MinW, BarW;
    public uint PerLine, Compact;
}

/// <summary>Quickcast's island: its size and the width its spells take of it.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxIslandSize
{
    public float W, H, SpellW;
}

/// <summary>Where Quickcast's island is, and whether it grows left and up from its corner.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct CxIslandPlace
{
    public float X, Y;
    public uint Left, Up;
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spell_quickcast_island_size(uint* levelCounts, uint levelLen, CxIslandIn* input, CxIslandSize* outSize);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spell_quickcast_island_place(
        uint grow, float cornerX, float cornerY, float w, float h, float* bounds, float screenW, float screenH, CxIslandPlace* outPlace);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spell_quickcast_island_corner(
        uint grow, float x, float y, float w, float h, float screenW, float screenH, float* outX, float* outY);

    /// <summary>Which way Quickcast's island grows from its corner (Rust <c>quickcast_island::GROW_*</c>).</summary>
    internal const int IslandGrowAuto = 0, IslandGrowDownRight = 1, IslandGrowDownLeft = 2, IslandGrowUpRight = 3, IslandGrowUpLeft = 4;

    /// <summary>The island's size for the spells of each level.</summary>
    internal static CxIslandSize SpellQuickcastIslandSize(ReadOnlySpan<uint> levelCounts, in CxIslandIn input)
    {
        CxIslandSize size = default;
        fixed (uint* pc = levelCounts)
        fixed (CxIslandIn* pi = &input)
            cxrs_spell_quickcast_island_size(pc, (uint)levelCounts.Length, pi, &size);
        return size;
    }

    /// <summary>The island at its corner, pushed back inside <paramref name="bounds"/> (min x, min y, max x, max y).</summary>
    internal static CxIslandPlace SpellQuickcastIslandPlace(
        int grow, float cornerX, float cornerY, float w, float h, ReadOnlySpan<float> bounds, float screenW, float screenH)
    {
        CxIslandPlace place = default;
        if (bounds.Length < 4) return place;
        fixed (float* pb = bounds)
            cxrs_spell_quickcast_island_place((uint)grow, cornerX, cornerY, w, h, pb, screenW, screenH, &place);
        return place;
    }

    /// <summary>The corner an island drawn at this rect grows from.</summary>
    internal static void SpellQuickcastIslandCorner(
        int grow, float x, float y, float w, float h, float screenW, float screenH, out float cornerX, out float cornerY)
    {
        float cx, cy;
        cxrs_spell_quickcast_island_corner((uint)grow, x, y, w, h, screenW, screenH, &cx, &cy);
        cornerX = cx;
        cornerY = cy;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_quickcast_right_click_self(byte enabled, byte shift, byte usesLeft, ushort targetType, byte hostile);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_spell_encode_buff_seq(CxBuffStep* steps, uint count, byte* outBuf, uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_spell_decode_buff_seq(byte* data, uint len, CxBuffStep* outSteps, uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spell_buff_run_start(ushort count, CxBuffRun* outRun);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_buff_run_tick(CxBuffRun* run, long nowMs, byte usesLeft, long stallMs);

    /// <summary>Whether a right-click on a Quickcast spell casts it on the caster at once instead of opening its menu.</summary>
    internal static bool SpellQuickcastRightClickSelf(bool enabled, bool shift, byte usesLeft, ushort targetType, bool hostile)
        => cxrs_spell_quickcast_right_click_self(
            enabled ? (byte)1 : (byte)0, shift ? (byte)1 : (byte)0, usesLeft, targetType, hostile ? (byte)1 : (byte)0) != 0;

    /// <summary>Encode an auto-buff sequence to compact ASCII; a step that does not fit whole is left out.</summary>
    internal static int SpellEncodeBuffSeq(ReadOnlySpan<CxBuffStep> steps, Span<byte> outBuf)
    {
        fixed (CxBuffStep* ps = steps)
        fixed (byte* po = outBuf)
            return (int)cxrs_spell_encode_buff_seq(ps, (uint)steps.Length, po, (uint)outBuf.Length);
    }

    /// <summary>Decode an auto-buff sequence, passing over records no cast can carry.</summary>
    internal static int SpellDecodeBuffSeq(ReadOnlySpan<byte> data, Span<CxBuffStep> outSteps)
    {
        fixed (byte* pd = data)
        fixed (CxBuffStep* po = outSteps)
            return (int)cxrs_spell_decode_buff_seq(pd, (uint)data.Length, po, (uint)outSteps.Length);
    }

    /// <summary>A run about to send step 0 of <paramref name="count"/>.</summary>
    internal static CxBuffRun SpellBuffRunStart(int count)
    {
        CxBuffRun run;
        cxrs_spell_buff_run_start((ushort)Math.Clamp(count, 0, ushort.MaxValue), &run);
        return run;
    }

    /// <summary>Advance a run given the live uses of its current step; returns a <see cref="BuffAct"/> value.</summary>
    internal static byte SpellBuffRunTick(ref CxBuffRun run, long nowMs, byte usesLeft, long stallMs)
    {
        fixed (CxBuffRun* p = &run)
            return cxrs_spell_buff_run_tick(p, nowMs, usesLeft, stallMs);
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_buff_key_action(byte running, byte sameSequence);

    /// <summary>What a sequence's hotkey does given the run in progress; returns a <see cref="BuffKeyAct"/> value.</summary>
    internal static byte SpellBuffKeyAction(bool running, bool sameSequence)
        => cxrs_spell_buff_key_action(running ? (byte)1 : (byte)0, sameSequence ? (byte)1 : (byte)0);

    /// <summary>What <see cref="SpellBuffKeyAction"/> answers (<c>BUFF_KEY_*</c> in <c>cx_core</c>).</summary>
    internal static class BuffKeyAct
    {
        internal const byte Start = 0, Stop = 1, Busy = 2;
    }

    /// <summary>What <see cref="SpellBuffRunTick"/> asks for (<c>BUFF_ACT_*</c> in <c>cx_core</c>).</summary>
    internal static class BuffAct
    {
        internal const byte None = 0, Cast = 1, Skip = 2, Done = 3, Stalled = 4;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_spell_pack_id(ushort spellId, byte classIdx, byte domainLevel, byte meta, byte spontaneous);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spell_unpack_id(
        ulong packed, ushort* outSpellId, byte* outClassIdx, byte* outDomainLevel, byte* outMeta, byte* outSpontaneous);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern sbyte cxrs_spell_meta_cost(
        byte meta, sbyte cEmp, sbyte cExt, sbyte cMax, sbyte cQck, sbyte cSil, sbyte cStl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_meta_valid_single(byte meta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_effective_level(
        byte baseLevel, byte meta, byte ownedMask, byte allowedMask,
        sbyte cEmp, sbyte cExt, sbyte cMax, sbyte cQck, sbyte cSil, sbyte cStl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spell_classify_target(
        byte targetKind, ushort spellTargetType, byte hostileSetting, byte* outRelevance, byte* outDispatch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_spell_plan_level_diff(
        CxMemSlot* current, uint currentLen, CxDesiredSpell* desired, uint desiredLen, CxMemOp* outOps, uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_spell_radial_hit(float dx, float dy, float innerR, float outerR, byte wedgeCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_radial_cycle_page(byte currentPage, byte pageCount, int delta);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_spell_radial_key_to_wedge(int sdlKey, byte wedgeCount);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spell_radial_wedge_center(
        byte wedgeIdx, byte wedgeCount, float radius, float* outX, float* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_ascii_contains_ci(byte* haystack, uint hayLen, byte* needle, uint needleLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_quickcast_visible(
        byte usesLeft, byte readyOnly, byte excluded, byte showExcluded, byte relevance, byte contextMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_quickcast_hit_takes_pointer(
        byte inWindow, byte clickThrough, byte locked, byte onSpell, byte onMetaPill, byte onVisibleScrollbar, byte onUnlockedChrome);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_spell_quickcast_wheel_consumes(byte pointerHits, byte clickThrough, byte overflows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_spell_quickcast_chrome_bands(
        float contentTop, float contentBottom, float metaH, float gap, byte growFromBottom, CxQuickcastChromeBands* outBands);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_spell_quickcast_measure_content_height(
        uint* levelCounts, uint levelLen, byte compact, float availW, float scale);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_spell_quickcast_content_start_y(
        float bodyY0, float bodyH, float innerPad, float contentH, float displayOffset, byte growFromBottom);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_spell_quickcast_adjust_scroll_offset(
        float curOffset, float prevMaxOffset, float newMaxOffset, byte growFromBottom, byte resetAnchor);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_spell_encode_loadout(CxLoadoutEntry* entries, uint count, byte* outBuf, uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_spell_decode_loadout(byte* data, uint len, CxLoadoutEntry* outEntries, uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_spell_encode_radial(CxRadialSlotEntry* slots, uint count, byte* outBuf, uint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_spell_decode_radial(byte* data, uint len, CxRadialSlotEntry* outSlots, uint outCap);

    /// <summary>Pack a 64-bit NWN spell menu ID (bit 38 carries bit 2 of <paramref name="classIdx"/>).</summary>
    internal static long SpellPackId(ushort spellId, byte classIdx, byte domainLevel, byte meta, bool spontaneous)
        => unchecked((long)cxrs_spell_pack_id(spellId, classIdx, domainLevel, meta, spontaneous ? (byte)1 : (byte)0));

    /// <summary>Unpack a 64-bit NWN spell menu ID into its fields.</summary>
    internal static void SpellUnpackId(
        long packed, out ushort spellId, out byte classIdx, out byte domainLevel, out byte meta, out bool spontaneous)
    {
        ushort sid = 0; byte ci = 0, dl = 0, m = 0, sp = 0;
        cxrs_spell_unpack_id(unchecked((ulong)packed), &sid, &ci, &dl, &m, &sp);
        spellId = sid; classIdx = ci; domainLevel = dl; meta = m; spontaneous = sp != 0;
    }

    /// <summary>Return the signed metamagic level adjustment for a single NWN metamagic bit from live ruleset costs
    /// (returns 0 for unmodified or invalid multi-bit masks).</summary>
    internal static sbyte SpellMetaCost(byte meta, sbyte cEmp, sbyte cExt, sbyte cMax, sbyte cQck, sbyte cSil, sbyte cStl)
        => cxrs_spell_meta_cost(meta, cEmp, cExt, cMax, cQck, cSil, cStl);

    /// <summary>True iff <paramref name="meta"/> is 0 or one of NWN's six single metamagic bits.</summary>
    internal static bool SpellMetaValidSingle(byte meta) => cxrs_spell_meta_valid_single(meta) != 0;

    /// <summary>Compute the effective slot level (<c>0..9</c>) for casting a spell with <paramref name="meta"/>,
    /// or <see cref="byte.MaxValue"/> when invalid, unowned, disallowed by <c>spells.2da</c>, or outside <c>0..9</c>.</summary>
    internal static byte SpellEffectiveLevel(
        byte baseLevel, byte meta, byte ownedMask, byte allowedMask,
        sbyte cEmp, sbyte cExt, sbyte cMax, sbyte cQck, sbyte cSil, sbyte cStl)
        => cxrs_spell_effective_level(baseLevel, meta, ownedMask, allowedMask, cEmp, cExt, cMax, cQck, cSil, cStl);

    /// <summary>Classify a spell's relevance and dispatch mode for the current target.</summary>
    internal static void SpellClassifyTarget(
        byte targetKind, ushort spellTargetType, bool hostileSetting, out byte relevance, out byte dispatch)
    {
        byte rel = 1, disp = 2;
        cxrs_spell_classify_target(targetKind, spellTargetType, hostileSetting ? (byte)1 : (byte)0, &rel, &disp);
        relevance = rel; dispatch = disp;
    }

    /// <summary>Compute the minimal unmemorize/memorize diff for one spell level, preserving readied matches.</summary>
    internal static int SpellPlanLevelDiff(
        ReadOnlySpan<CxMemSlot> current, ReadOnlySpan<CxDesiredSpell> desired, Span<CxMemOp> outOps)
    {
        fixed (CxMemSlot* pc = current)
        fixed (CxDesiredSpell* pd = desired)
        fixed (CxMemOp* po = outOps)
            return (int)cxrs_spell_plan_level_diff(pc, (uint)current.Length, pd, (uint)desired.Length, po, (uint)outOps.Length);
    }

    /// <summary>Hit-test a radial ring: -2 outside, -1 center hub, 0..wedgeCount-1 clockwise from North.</summary>
    internal static int SpellRadialHit(float dx, float dy, float innerR, float outerR, byte wedgeCount = 8)
        => cxrs_spell_radial_hit(dx, dy, innerR, outerR, wedgeCount);

    /// <summary>Cycle radial page index with wrap-around.</summary>
    internal static byte SpellRadialCyclePage(byte currentPage, byte pageCount, int delta)
        => cxrs_spell_radial_cycle_page(currentPage, pageCount, delta);

    /// <summary>Map an SDL keycode (1-8 or KP_1-KP_8) to radial wedge index, or -1.</summary>
    internal static int SpellRadialKeyToWedge(int sdlKey, byte wedgeCount = 8)
        => cxrs_spell_radial_key_to_wedge(sdlKey, wedgeCount);

    /// <summary>Return the center offset (x, y) for radial wedge <paramref name="wedgeIdx"/> at <paramref name="radius"/>.</summary>
    internal static (float X, float Y) SpellRadialWedgeCenter(byte wedgeIdx, byte wedgeCount, float radius)
    {
        float x = 0, y = 0;
        cxrs_spell_radial_wedge_center(wedgeIdx, wedgeCount, radius, &x, &y);
        return (x, y);
    }

    /// <summary>Case-insensitive ASCII substring search.</summary>
    internal static bool SpellAsciiContainsCi(ReadOnlySpan<byte> haystack, ReadOnlySpan<byte> needle)
    {
        fixed (byte* ph = haystack)
        fixed (byte* pn = needle)
            return cxrs_spell_ascii_contains_ci(ph, (uint)haystack.Length, pn, (uint)needle.Length) != 0;
    }

    /// <summary>Compute quickcast visibility (0=Hidden, 1=Dimmed, 2=Normal, 3=Highlighted).</summary>
    internal static byte SpellQuickcastVisible(
        byte usesLeft, bool readyOnly, bool excluded, bool showExcluded, byte relevance, byte contextMode)
        => cxrs_spell_quickcast_visible(
            usesLeft, readyOnly ? (byte)1 : (byte)0, excluded ? (byte)1 : (byte)0,
            showExcluded ? (byte)1 : (byte)0, relevance, contextMode);

    /// <summary>Decide whether Quickcast captures the pointer at a point under click-through settings.</summary>
    internal static bool SpellQuickcastHitTakesPointer(
        bool inWindow, bool clickThrough, bool locked, bool onSpell, bool onMetaPill, bool onVisibleScrollbar, bool onUnlockedChrome)
        => cxrs_spell_quickcast_hit_takes_pointer(
            inWindow ? (byte)1 : (byte)0, clickThrough ? (byte)1 : (byte)0, locked ? (byte)1 : (byte)0,
            onSpell ? (byte)1 : (byte)0, onMetaPill ? (byte)1 : (byte)0,
            onVisibleScrollbar ? (byte)1 : (byte)0, onUnlockedChrome ? (byte)1 : (byte)0) != 0;

    /// <summary>Decide whether Quickcast consumes a mouse wheel notch.</summary>
    internal static bool SpellQuickcastWheelConsumes(bool pointerHits, bool clickThrough, bool overflows)
        => cxrs_spell_quickcast_wheel_consumes(
            pointerHits ? (byte)1 : (byte)0, clickThrough ? (byte)1 : (byte)0, overflows ? (byte)1 : (byte)0) != 0;

    /// <summary>Partition Quickcast's interior vertically into metamagic bar and spell body bands.</summary>
    internal static CxQuickcastChromeBands SpellQuickcastChromeBands(
        float contentTop, float contentBottom, float metaH, float gap, bool growFromBottom)
    {
        CxQuickcastChromeBands bands = default;
        cxrs_spell_quickcast_chrome_bands(contentTop, contentBottom, metaH, gap, growFromBottom ? (byte)1 : (byte)0, &bands);
        return bands;
    }

    /// <summary>Measure Quickcast scrollable content height (including top/bottom inner padding) across levels.</summary>
    internal static float SpellQuickcastMeasureContentHeight(
        ReadOnlySpan<uint> levelCounts, bool compact, float availW, float scale)
    {
        fixed (uint* pc = levelCounts)
            return cxrs_spell_quickcast_measure_content_height(pc, (uint)levelCounts.Length, compact ? (byte)1 : (byte)0, availW, scale);
    }

    /// <summary>Compute the Y start coordinate for Quickcast's first spell level block.</summary>
    internal static float SpellQuickcastContentStartY(
        float bodyY0, float bodyH, float innerPad, float contentH, float displayOffset, bool growFromBottom)
        => cxrs_spell_quickcast_content_start_y(bodyY0, bodyH, innerPad, contentH, displayOffset, growFromBottom ? (byte)1 : (byte)0);

    /// <summary>Adjust Quickcast scroll offset when content height changes or bottom-growth mode toggles.</summary>
    internal static float SpellQuickcastAdjustScrollOffset(
        float curOffset, float prevMaxOffset, float newMaxOffset, bool growFromBottom, bool resetAnchor)
        => cxrs_spell_quickcast_adjust_scroll_offset(
            curOffset, prevMaxOffset, newMaxOffset, growFromBottom ? (byte)1 : (byte)0, resetAnchor ? (byte)1 : (byte)0);

    /// <summary>Encode spellbook loadout entries to compact ASCII.</summary>
    internal static int SpellEncodeLoadout(ReadOnlySpan<CxLoadoutEntry> entries, Span<byte> outBuf)
    {
        fixed (CxLoadoutEntry* pe = entries)
        fixed (byte* po = outBuf)
            return (int)cxrs_spell_encode_loadout(pe, (uint)entries.Length, po, (uint)outBuf.Length);
    }

    /// <summary>Decode spellbook loadout entries from compact ASCII.</summary>
    internal static int SpellDecodeLoadout(ReadOnlySpan<byte> data, Span<CxLoadoutEntry> outEntries)
    {
        fixed (byte* pd = data)
        fixed (CxLoadoutEntry* po = outEntries)
            return (int)cxrs_spell_decode_loadout(pd, (uint)data.Length, po, (uint)outEntries.Length);
    }

    /// <summary>Encode spell radial slots to compact ASCII.</summary>
    internal static int SpellEncodeRadial(ReadOnlySpan<CxRadialSlotEntry> slots, Span<byte> outBuf)
    {
        fixed (CxRadialSlotEntry* ps = slots)
        fixed (byte* po = outBuf)
            return (int)cxrs_spell_encode_radial(ps, (uint)slots.Length, po, (uint)outBuf.Length);
    }

    /// <summary>Decode spell radial slots from compact ASCII.</summary>
    internal static int SpellDecodeRadial(ReadOnlySpan<byte> data, Span<CxRadialSlotEntry> outSlots)
    {
        fixed (byte* pd = data)
        fixed (CxRadialSlotEntry* po = outSlots)
            return (int)cxrs_spell_decode_radial(pd, (uint)data.Length, po, (uint)outSlots.Length);
    }
}
