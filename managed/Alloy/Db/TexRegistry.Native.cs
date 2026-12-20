using System;
using System.Runtime.InteropServices;

namespace CX.Alloy.Db;

internal static unsafe partial class TexRegistry
{
    [StructLayout(LayoutKind.Sequential)]
    private struct NativeAcquireHit
    {
        public uint TexId;
        public byte Offer, NeedRemint, SerialBumped, Resurrected;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeAcquireNew
    {
        public uint TexId;
        public int Slot, EvictedSlot;
        public byte EvictedHadName, EvictedHadHandle, Ok;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeRelease
    {
        public byte Valid, Retired, BecameIdle, DropHandle, DropName;
        public int Slot;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeLand
    {
        public byte Accepted, RejectDup, ReplacedPreview, DropOldHandle, BecameResident;
        public int Slot;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativePreview
    {
        public byte Accepted, DropNewHandle, DropNewName, KeptHandle;
        public int Slot;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeFail
    {
        public byte Valid, Retired, DropHandle, DropName;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeRetire
    {
        public byte Retired, DropHandle, DropName;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeReset
    {
        public byte Retired, Reloaded, DropHandle, DropName, EnqueueWaiting;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeContextLost
    {
        public byte Touched, Retired, Reloaded;
    }

    [DllImport("cxrs")] private static extern ulong cxrs_tex_key_of(char* chars, int len, int cell);
    [DllImport("cxrs")] private static extern void cxrs_tex_resref_fold(char* chars, int charLen, byte* dst, int dstLen, int maxBytes);
    [DllImport("cxrs")] private static extern IntPtr cxrs_tex_table_new();
    [DllImport("cxrs")] private static extern void cxrs_tex_table_free(IntPtr table);
    [DllImport("cxrs")] private static extern IntPtr cxrs_tex_table_clone(IntPtr table);
    [DllImport("cxrs")] private static extern void cxrs_tex_table_restore(IntPtr dst, IntPtr src);
    [DllImport("cxrs")] private static extern int cxrs_tex_current_image(IntPtr table, uint id, uint revision);
    [DllImport("cxrs")] private static extern int cxrs_tex_check_arrival(IntPtr table, uint id, uint revision);
    [DllImport("cxrs")] private static extern int cxrs_tex_probe_step(IntPtr table, ulong key, int cell, int stepIn, int firstFreeIn, int* firstFreeOut, int* nextStepOut);
    [DllImport("cxrs")] private static extern void cxrs_tex_acquire_hit(IntPtr table, int slot, long nowMs, NativeAcquireHit* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_acquire_new(IntPtr table, ulong key, int cell, int bucket, NativeAcquireNew* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_release(IntPtr table, uint id, NativeRelease* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_land(IntPtr table, uint id, long bytes, int hasHandle, NativeLand* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_land_preview(IntPtr table, uint id, int hasHandle, NativePreview* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_fail(IntPtr table, int slot, long retryAt, NativeFail* o);
    [DllImport("cxrs")] private static extern byte cxrs_tex_retry_failed(IntPtr table, uint id, long nowMs);
    [DllImport("cxrs")] private static extern void cxrs_tex_retire(IntPtr table, int slot, NativeRetire* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_detach(IntPtr table, int slot);
    [DllImport("cxrs")] private static extern int cxrs_tex_drop_handle(IntPtr table, int slot);
    [DllImport("cxrs")] private static extern void cxrs_tex_reset_slot(IntPtr table, int slot, NativeReset* o);
    [DllImport("cxrs")] private static extern void cxrs_tex_context_lost_slot(IntPtr table, int slot, NativeContextLost* o);
    [DllImport("cxrs")] private static extern int cxrs_tex_publish_clone(IntPtr table, int slot, int sameName, int hasFreshHandle);
    [DllImport("cxrs")] private static extern int cxrs_tex_rewind_to(IntPtr table, int mark);
    [DllImport("cxrs")] private static extern int cxrs_tex_slots_short(IntPtr table, int want);
    [DllImport("cxrs")] private static extern void cxrs_tex_set_pend(IntPtr table, int slot, byte pend);
    [DllImport("cxrs")] private static extern byte cxrs_tex_get_pend(IntPtr table, int slot);
    [DllImport("cxrs")] private static extern void cxrs_tex_set_handle_flag_for_check(IntPtr table, int slot, int hasHandle);
    [DllImport("cxrs")] private static extern int cxrs_tex_bump_serial(IntPtr table);
    [DllImport("cxrs")] private static extern int cxrs_tex_high(IntPtr table);
    [DllImport("cxrs")] private static extern int cxrs_tex_live(IntPtr table);
    [DllImport("cxrs")] private static extern int cxrs_tex_has_free(IntPtr table);
    [DllImport("cxrs")] private static extern int cxrs_tex_idle_head(IntPtr table);
    [DllImport("cxrs")] private static extern int cxrs_tex_idle_tail(IntPtr table);
    [DllImport("cxrs")] private static extern long cxrs_tex_resident_bytes(IntPtr table);
    [DllImport("cxrs")] private static extern long cxrs_tex_idle_bytes(IntPtr table);
    [DllImport("cxrs")] private static extern long cxrs_tex_peak_bytes(IntPtr table);
    [DllImport("cxrs")] private static extern int cxrs_tex_table_serial(IntPtr table);
    [DllImport("cxrs")] private static extern uint cxrs_tex_slot_gen(IntPtr table, int slot);
    [DllImport("cxrs")] private static extern byte cxrs_tex_slot_state(IntPtr table, int slot);
    [DllImport("cxrs")] private static extern int cxrs_tex_slot_refs(IntPtr table, int slot);
    [DllImport("cxrs")] private static extern long cxrs_tex_slot_bytes(IntPtr table, int slot);
    [DllImport("cxrs")] private static extern uint cxrs_tex_slot_revision(IntPtr table, int slot);
    [DllImport("cxrs")] private static extern int cxrs_tex_slot_detached(IntPtr table, int slot);

    /// <summary>Verus-verified slot table and lifecycle state machine in <c>cxrs</c>; accessed only under <see cref="_lock"/>.</summary>
    private static readonly IntPtr _tbl = cxrs_tex_table_new();

    private static void SyncTableLocked()
    {
        _highCache = cxrs_tex_high(_tbl);
        System.Threading.Volatile.Write(ref _tableSerial, cxrs_tex_table_serial(_tbl));
    }

    /// <summary>A slot's answer changed where the table cannot see it (a `.txi` word): the table moves its serial
    /// and <see cref="TableSerial"/> copies it. Caller holds <see cref="_lock"/>.</summary>
    private static void BumpSerialLocked()
    {
        cxrs_tex_bump_serial(_tbl);
        SyncTableLocked();
    }

    /// <summary>Self-check only: move <see cref="TableSerial"/> as a `.txi` change would, through the table.</summary>
    internal static void BumpTableSerialForCheck()
    {
        lock (_lock) BumpSerialLocked();
    }

    private static void SyncSlotLocked(int i)
    {
        _gen[i] = cxrs_tex_slot_gen(_tbl, i);
        _state[i] = (TexState)cxrs_tex_slot_state(_tbl, i);
    }

    private static void CleanupRetiredSlotLocked(int i, bool queueResources)
    {
        MaskSettled(i);
        _streamMask.Watch[i] = 0;
        _resetSource[i] = false;
        if (queueResources)
        {
            if (_handle[i] != 0) _dyingHandles.Enqueue(_handle[i]);
            if (_name[i] != 0) _graveyard.Enqueue(_name[i]);
        }
        _handle[i] = 0;
        _name[i] = 0;
        _preview[i] = false;
        _urg.Queued[i] = false;
        _busyRetry.Scheduled[i] = false;
        _busyRetry.Urgent[i] = false;
        _busyRetry.Attempts[i] = 0;
        FreeDeps(i);
        _resref[i] = null;
        _cov[i] = TexCoverage.Unknown;
        _holes[i] = 0;
        _graded[i] = 0;
        _bumpyShiny[i] = false;
        _envMap[i] = false;
        _txiBlend[i] = 0;
        _txiDecal[i] = false;
        _cycle[i] = null;
        _artState.Slots[i] = null;
        SyncSlotLocked(i);
        NoteCovChangedLocked(i);
        SyncTableLocked();
        BumpInvalidateLocked();
        _evicted++;
    }
}
