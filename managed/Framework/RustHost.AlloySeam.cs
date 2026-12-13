using System;
using System.Numerics;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>Matches <c>cx_core::alloy_seam_core::RingReuseResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmRingReuseResult
{
    public nuint Shell;
    public uint RetiredAt;
    public byte Reused;
    private byte _p0, _p1, _p2;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::RingRetireResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmRingRetireResult
{
    public nuint EvictedShell;
    public uint EvictedRetiredAt;
    public byte Action;
    public byte WarnOverflow;
    public byte WarnHeld;
    public byte Unmarked;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::FactoryReadinessVerdict</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmFactoryReadiness
{
    public uint MissingCount;
    public byte Ready;
    public byte MissingMask;
    private byte _p0, _p1;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::VtableValidationResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmVtableValidation
{
    public uint TotalSlots;
    public int BadTable;
    public int BadIndex;
    public byte Ok;
    private byte _p0, _p1, _p2;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::PointBitCheck</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmPointBitCheck
{
    public ulong BitMask;
    public uint WordIndex;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::FirstReportOutcome</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmFirstReportOutcome
{
    public uint NewMask;
    public byte IsFirst;
    private byte _p0, _p1, _p2;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::Pow2CountOutcome</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmPow2Count
{
    public long Count;
    public byte ShouldLog;
    private byte _p0, _p1, _p2;
    private uint _p3;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::HitIgnoreBitCoords</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmHitIgnoreBitCoords
{
    public ulong Mask;
    public uint Word;
    public byte Valid;
    private byte _p0, _p1, _p2;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::VisualAnglesResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmVisualAngles
{
    public float X, Y, Z;
    public byte NonZero;
    private byte _p0, _p1, _p2;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::VisualXformAdjustResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmVisualAdjust
{
    public float PosX, PosY, PosZ, Scale;
    public float RotX, RotY, RotZ;
    public byte HasRot, Lerping;
    private byte _p0, _p1;
}

/// <summary>Matches <c>cx_core::alloy_seam_core::SeamCensusSnapshot</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSmCensusSnapshot
{
    public long Live;
    public long Quarantined;
    public long Held;
    public long Unmarked;
    public long Allocated;
    public long Reused;
    public long Overflowed;
    public long ForeignArraysLeaked;
    public long PartAlive;
    public long PartQuarantined;
    public long PartSpares;
    public long PartHeld;
    public long PartAfterDeath;
    public long UnimplementedCalls;
    public long PoisonCalls;
    public long StaleCalls;
    public long AlienCalls;
    public long RedundantRetires;
    public long BaseDestructors;
    public long DegenerateBounds;
    public long UnresolvedAttaches;
    public long HitTooDeep;
    public uint FrameNo;
    public byte StoodDown;
    private byte _p0, _p1, _p2;
}

public static unsafe partial class RustHost
{
    internal const byte SmRetireIgnored = 0;
    internal const byte SmRetireHeld = 1;
    internal const byte SmRetireRing = 2;
    internal const byte SmRetireEvictedAndRing = 3;
    internal const byte SmRetireOverflow = 4;

    internal const byte SmPartRetireHold = 0;
    internal const byte SmPartRetireQuarantine = 1;

    internal const byte SmRegOk = 0;
    internal const byte SmRegErrBadSlot = 1;
    internal const byte SmRegErrNullImpl = 2;
    internal const byte SmRegErrConflict = 3;
    internal const byte SmRegErrBadSymbol = 4;

    // ---- 1. SeamRustService & Boot Verdict (`cxrs_p17_sm_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_init(nint hooks, nint frames, nuint quarantineCb, nuint periodCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_stood_down();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_sm_set_stood_down(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_sm_frame_no();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_p17_sm_frame_advance();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_period_step();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_factory_readiness(
        byte selfcheckOk, byte hasNewObj, byte hasNewStr, byte hasSceneHooks, byte vtablesBuilt,
        RustSmFactoryReadiness* outVerdict);

    internal static bool P17SmInit(HookService hooks, nint quarantineCb, nint periodCb)
        => cxrs_p17_sm_init(
            hooks.RustHandle,
            FrameRegistry.Global.RustHandle,
            unchecked((nuint)quarantineCb),
            unchecked((nuint)periodCb)) != 0;

    internal static bool P17SmStoodDown() => cxrs_p17_sm_stood_down() != 0;

    internal static void P17SmSetStoodDown(bool v) => cxrs_p17_sm_set_stood_down(v ? (byte)1 : (byte)0);

    internal static uint P17SmFrameNo() => cxrs_p17_sm_frame_no();

    internal static uint P17SmFrameAdvance() => cxrs_p17_sm_frame_advance();

    internal static bool P17SmPeriodStep() => cxrs_p17_sm_period_step() != 0;

    internal static bool P17SmFactoryReadiness(
        bool selfcheckOk, bool hasNewObj, bool hasNewStr, bool hasSceneHooks, bool vtablesBuilt,
        out RustSmFactoryReadiness verdict)
    {
        RustSmFactoryReadiness local = default;
        bool ok = cxrs_p17_sm_factory_readiness(
            selfcheckOk ? (byte)1 : (byte)0,
            hasNewObj ? (byte)1 : (byte)0,
            hasNewStr ? (byte)1 : (byte)0,
            hasSceneHooks ? (byte)1 : (byte)0,
            vtablesBuilt ? (byte)1 : (byte)0,
            &local) != 0;
        verdict = local;
        return ok;
    }

    // ---- 2. SeamShell Quarantine Ring, Overflow & Held Pool ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_quarantine_elapsed(uint currentFrame, uint retiredFrame);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_held_runaway(ulong count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_shell_try_reuse(byte kind, RustSmRingReuseResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_sm_shell_note_alloc();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_shell_retire(
        nuint shell, byte kind, byte state, byte scenes, RustSmRingRetireResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_sm_shell_pop_expired_overflow();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_sm_shell_drop_all_pop();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p17_sm_note_foreign_array();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_first_report_bit(
        uint reportedMask, int logical, RustSmFirstReportOutcome* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p17_sm_dangler_key(int retiredBy, int caller, int logical);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_crosses_boundary(byte sceneHistory, byte targetIsWorld);

    internal static bool P17SmQuarantineElapsed(uint currentFrame, uint retiredFrame)
        => cxrs_p17_sm_quarantine_elapsed(currentFrame, retiredFrame) != 0;

    internal static bool P17SmHeldRunaway(long count)
        => count > 0 && cxrs_p17_sm_held_runaway((ulong)count) != 0;

    internal static bool P17SmShellTryReuse(byte kind, out RustSmRingReuseResult res)
    {
        RustSmRingReuseResult local = default;
        bool ok = cxrs_p17_sm_shell_try_reuse(kind, &local) != 0;
        res = local;
        return ok && local.Reused != 0;
    }

    internal static void P17SmShellNoteAlloc() => cxrs_p17_sm_shell_note_alloc();

    internal static bool P17SmShellRetire(
        nint shell, byte kind, byte state, byte scenes, out RustSmRingRetireResult res)
    {
        RustSmRingRetireResult local = default;
        bool ok = cxrs_p17_sm_shell_retire(unchecked((nuint)shell), kind, state, scenes, &local) != 0;
        res = local;
        return ok;
    }

    internal static nint P17SmShellPopExpiredOverflow()
        => unchecked((nint)cxrs_p17_sm_shell_pop_expired_overflow());

    internal static nint P17SmShellDropAllPop()
        => unchecked((nint)cxrs_p17_sm_shell_drop_all_pop());

    internal static long P17SmNoteForeignArray() => cxrs_p17_sm_note_foreign_array();

    internal static bool P17SmFirstReportBit(uint reportedMask, int logical, out uint newMask)
    {
        RustSmFirstReportOutcome local = default;
        bool ok = cxrs_p17_sm_first_report_bit(reportedMask, logical, &local) != 0;
        newMask = ok ? local.NewMask : reportedMask;
        return ok && local.IsFirst != 0;
    }

    internal static long P17SmDanglerKey(int retiredBy, int caller, int logical)
        => unchecked((long)cxrs_p17_sm_dangler_key(retiredBy, caller, logical));

    internal static bool P17SmCrossesBoundary(byte sceneHistory, bool targetIsWorld)
        => cxrs_p17_sm_crosses_boundary(sceneHistory, targetIsWorld ? (byte)1 : (byte)0) != 0;

    // ---- 3. PartShell Slot Validation, Range & Pool Accounting ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_sm_part_get_world_slot(int byteOffset);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_part_in_range(int part, int first, int count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_part_retire_policy(byte sceneKinds);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_sm_part_note_alloc(byte fromSpare);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_part_note_retire(byte held, RustSmPow2Count* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p17_sm_part_note_drain_to_spare();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_part_note_after_death(RustSmPow2Count* outRes);

    internal static int P17SmPartGetWorldSlot(int byteOffset)
        => cxrs_p17_sm_part_get_world_slot(byteOffset);

    internal static bool P17SmPartInRange(int part, int first, int count)
        => cxrs_p17_sm_part_in_range(part, first, count) != 0;

    internal static byte P17SmPartRetirePolicy(byte sceneKinds)
        => cxrs_p17_sm_part_retire_policy(sceneKinds);

    internal static void P17SmPartNoteAlloc(bool fromSpare)
        => cxrs_p17_sm_part_note_alloc(fromSpare ? (byte)1 : (byte)0);

    internal static RustSmPow2Count P17SmPartNoteRetire(bool held)
    {
        RustSmPow2Count local = default;
        cxrs_p17_sm_part_note_retire(held ? (byte)1 : (byte)0, &local);
        return local;
    }

    internal static void P17SmPartNoteDrainToSpare() => cxrs_p17_sm_part_note_drain_to_spare();

    internal static RustSmPow2Count P17SmPartNoteAfterDeath()
    {
        RustSmPow2Count local = default;
        cxrs_p17_sm_part_note_after_death(&local);
        return local;
    }

    // ---- 4. Vtables, Registry, PointBit & Refusal/Census Counters ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_vtable_selfcheck(RustSmVtableValidation* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_sm_vtable_logical(byte table, int linuxSlot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_vtable_by_value(int logical);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p17_sm_vtable_offset_to_top(byte table);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_sm_vtable_order_len(byte table, byte isWindows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_sm_vtable_layout_words(byte isWindows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_sm_vtable_live_slots(byte isWindows);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p17_sm_vtable_digest();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_point_bit_check(
        nuint vptr, nuint tableBase, nuint tableBytes, nuint pointBitsLen, RustSmPointBitCheck* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_registry_check_slot(int logicalId, nuint existingImpl, nuint newImpl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_registry_check_replace(nuint symbolLen, nuint handler, byte alreadyReplaced);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_note_unimplemented(RustSmPow2Count* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p17_sm_note_poison_call();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_note_stale_call(RustSmPow2Count* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_note_alien_call(RustSmPow2Count* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p17_sm_note_redundant_retire();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p17_sm_note_base_destructor();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_p17_sm_note_hit_too_deep();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_census_snapshot(RustSmCensusSnapshot* outRes);

    internal static bool P17SmVtableSelfCheck(out RustSmVtableValidation res)
    {
        RustSmVtableValidation local = default;
        bool ok = cxrs_p17_sm_vtable_selfcheck(&local) != 0;
        res = local;
        return ok && local.Ok != 0;
    }

    internal static int P17SmVtableLogical(byte table, int linuxSlot)
        => cxrs_p17_sm_vtable_logical(table, linuxSlot);

    internal static bool P17SmVtableByValue(int logical)
        => cxrs_p17_sm_vtable_by_value(logical) != 0;

    internal static int P17SmVtableOffsetToTop(byte table)
        => cxrs_p17_sm_vtable_offset_to_top(table);

    internal static int P17SmVtableOrderLen(byte table, bool isWindows)
        => (int)cxrs_p17_sm_vtable_order_len(table, isWindows ? (byte)1 : (byte)0);

    internal static int P17SmVtableLayoutWords(bool isWindows)
        => (int)cxrs_p17_sm_vtable_layout_words(isWindows ? (byte)1 : (byte)0);

    internal static int P17SmVtableLiveSlots(bool isWindows)
        => (int)cxrs_p17_sm_vtable_live_slots(isWindows ? (byte)1 : (byte)0);

    internal static ulong P17SmVtableDigest() => cxrs_p17_sm_vtable_digest();

    internal static bool P17SmPointBitCheck(
        nint vptr, nint tableBase, nint tableBytes, int pointBitsLen, out RustSmPointBitCheck res)
    {
        RustSmPointBitCheck local = default;
        if (tableBytes <= 0 || pointBitsLen <= 0) { res = local; return false; }
        bool ok = cxrs_p17_sm_point_bit_check(
            unchecked((nuint)vptr),
            unchecked((nuint)tableBase),
            (nuint)tableBytes,
            (nuint)pointBitsLen,
            &local) != 0;
        res = local;
        return ok && local.Valid != 0;
    }

    internal static byte P17SmRegistryCheckSlot(int logicalId, IntPtr existingImpl, IntPtr newImpl)
        => cxrs_p17_sm_registry_check_slot(
            logicalId,
            unchecked((nuint)(nint)existingImpl),
            unchecked((nuint)(nint)newImpl));

    internal static byte P17SmRegistryCheckReplace(int symbolLen, nint handler, bool alreadyReplaced)
        => cxrs_p17_sm_registry_check_replace(
            symbolLen > 0 ? (nuint)symbolLen : 0,
            unchecked((nuint)handler),
            alreadyReplaced ? (byte)1 : (byte)0);

    internal static RustSmPow2Count P17SmNoteUnimplemented()
    {
        RustSmPow2Count local = default;
        cxrs_p17_sm_note_unimplemented(&local);
        return local;
    }

    internal static long P17SmNotePoisonCall() => cxrs_p17_sm_note_poison_call();

    internal static RustSmPow2Count P17SmNoteStaleCall()
    {
        RustSmPow2Count local = default;
        cxrs_p17_sm_note_stale_call(&local);
        return local;
    }

    internal static RustSmPow2Count P17SmNoteAlienCall()
    {
        RustSmPow2Count local = default;
        cxrs_p17_sm_note_alien_call(&local);
        return local;
    }

    internal static long P17SmNoteRedundantRetire() => cxrs_p17_sm_note_redundant_retire();

    internal static long P17SmNoteBaseDestructor() => cxrs_p17_sm_note_base_destructor();

    internal static long P17SmNoteHitTooDeep() => cxrs_p17_sm_note_hit_too_deep();

    internal static RustSmCensusSnapshot P17SmCensusSnapshot()
    {
        RustSmCensusSnapshot local = default;
        cxrs_p17_sm_census_snapshot(&local);
        return local;
    }

    // ---- 5. SeamHit, AABB & VisualXform Helpers ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_hit_ray_valid(
        float fx, float fy, float fz, float tx, float ty, float tz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_sm_hit_next_ignore_cap(nuint currentCap, nuint need);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_hit_ignore_bit_coords(
        int objIndex, nuint bitsetWords, RustSmHitIgnoreBitCoords* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p17_sm_hit_ignore_hash(ulong* ptrs, nuint count);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_hit_memo_can_use(nuint depth, nuint effIgnore);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_sm_hit_memo_next_slot(nuint cur);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p17_sm_hit_memo_buf_cap(nuint curLen, nuint effIgnore);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_aabb_is_degenerate(
        float minX, float minY, float minZ, float maxX, float maxY, float maxZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_sm_aabb_surface_area(
        float minX, float minY, float minZ, float maxX, float maxY, float maxZ);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_p17_sm_visual_sanitize_scale(float raw);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_visual_angles(
        float x, float y, float z, RustSmVisualAngles* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p17_sm_visual_adjust(
        float posX, float posY, float posZ,
        float qx, float qy, float qz, float qw,
        float scale,
        float* lerped9, float* target9,
        RustSmVisualAdjust* outRes);

    internal static bool P17SmHitRayValid(Vector3 from, Vector3 to)
        => cxrs_p17_sm_hit_ray_valid(from.X, from.Y, from.Z, to.X, to.Y, to.Z) != 0;

    internal static int P17SmHitNextIgnoreCap(int currentCap, int need)
    {
        if (need <= 0) return currentCap;
        return (int)cxrs_p17_sm_hit_next_ignore_cap(
            currentCap > 0 ? (nuint)currentCap : 0,
            (nuint)need);
    }

    internal static bool P17SmHitIgnoreBitCoords(int objIndex, int bitsetWords, out RustSmHitIgnoreBitCoords res)
    {
        RustSmHitIgnoreBitCoords local = default;
        if (bitsetWords <= 0) { res = local; return false; }
        bool ok = cxrs_p17_sm_hit_ignore_bit_coords(objIndex, (nuint)bitsetWords, &local) != 0;
        res = local;
        return ok && local.Valid != 0;
    }

    internal static ulong P17SmHitIgnoreHash(nint* list, int count)
    {
        if (list == null || count <= 0) return 0;
        return cxrs_p17_sm_hit_ignore_hash((ulong*)list, (nuint)count);
    }

    internal static bool P17SmHitMemoCanUse(int depth, int effIgnore)
        => depth >= 0 && effIgnore >= 0
           && cxrs_p17_sm_hit_memo_can_use((nuint)depth, (nuint)effIgnore) != 0;

    internal static int P17SmHitMemoNextSlot(int cur)
        => (int)cxrs_p17_sm_hit_memo_next_slot(cur > 0 ? (nuint)cur : 0);

    internal static int P17SmHitMemoBufCap(int curLen, int effIgnore)
        => (int)cxrs_p17_sm_hit_memo_buf_cap(
            curLen > 0 ? (nuint)curLen : 0,
            effIgnore > 0 ? (nuint)effIgnore : 0);

    internal static bool P17SmAabbIsDegenerate(Vector3 bmin, Vector3 bmax)
        => cxrs_p17_sm_aabb_is_degenerate(bmin.X, bmin.Y, bmin.Z, bmax.X, bmax.Y, bmax.Z) != 0;

    internal static float P17SmAabbSurfaceArea(Vector3 bmin, Vector3 bmax)
        => cxrs_p17_sm_aabb_surface_area(bmin.X, bmin.Y, bmin.Z, bmax.X, bmax.Y, bmax.Z);

    internal static float P17SmVisualSanitizeScale(float raw)
        => cxrs_p17_sm_visual_sanitize_scale(raw);

    internal static bool P17SmVisualAngles(float rawX, float rawY, float rawZ, out float x, out float y, out float z)
    {
        RustSmVisualAngles local = default;
        bool ok = cxrs_p17_sm_visual_angles(rawX, rawY, rawZ, &local) != 0;
        x = local.X;
        y = local.Y;
        z = local.Z;
        return ok && local.NonZero != 0;
    }

    internal static bool P17SmVisualAdjust(
        Vector3 pos, Quaternion rot, float scale,
        ReadOnlySpan<float> lerped9, ReadOnlySpan<float> target9,
        out RustSmVisualAdjust res)
    {
        RustSmVisualAdjust local = default;
        if (lerped9.Length < 9 || target9.Length < 9) { res = local; return false; }
        fixed (float* lp = lerped9)
        fixed (float* tp = target9)
        {
            bool ok = cxrs_p17_sm_visual_adjust(
                pos.X, pos.Y, pos.Z,
                rot.X, rot.Y, rot.Z, rot.W,
                scale,
                lp, tp,
                &local) != 0;
            res = local;
            return ok;
        }
    }
}
