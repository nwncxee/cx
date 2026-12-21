using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

[InlineArray(152)]
internal struct FzZoneArray
{
    private long _e0;
}

[InlineArray(25)]
internal struct FzEvArray
{
    private long _e0;
}

[InlineArray(13)]
internal struct FzBlameArray
{
    private int _e0;
}

[StructLayout(LayoutKind.Sequential)]
internal struct FzSnapshotData
{
    public FzZoneArray Sum;
    public FzZoneArray Worst;
    public FzZoneArray WorstDrew;
    public FzZoneArray Hitch;
    public FzEvArray EvSum;
    public FzEvArray EvHitch;
    public long DtSum;
    public long DtWorst;
    public long DtWorstDrew;
    public long DtHitch;
    public long EnrollP99Ticks;
    public long EnrollP50Ticks;
    public FzBlameArray Blame;
    public int Frames;
    public int HitchN;
    public int EnrollN;
    public float HitchMs;
}

public static unsafe partial class RustHost
{
    private const int KnobKeyStackCap = 128;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_knob_store_bind(byte* key, nuint keyLen, byte kind, ulong live, ulong boot);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_knob_store_set_live(int slot, ulong bits);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_knob_store_set_boot(int slot, ulong bits);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_knob_store_get_live(int slot, ulong* outBits);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_knob_store_get_boot(int slot, ulong* outBits);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_knob_store_lookup(byte* key, nuint keyLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_knob_store_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_knob_store_capacity();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_fz_now();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_fz_freq();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_use_row(int row);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_fz_current_row();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_fz_ticks(int zone);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_fz_top_level_ticks();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_add(int zone, long t0, long minus);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_add_sampled(int zone, long t0, int every);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_count(int ev, int n);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_mark_enroll_frame();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_discard();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fz_end_frame(long dt, long freqHz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_reset_period(long freqHz);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_reset_all();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_set_frame(int row, int zone, long val);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_fz_get_frame(int row, int zone);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_fz_set_hitch_ms(float ms);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_fz_get_hitch_ms();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_fz_snapshot(FzSnapshotData* @out);

    internal static int KnobStoreBind(string key, byte kind, ulong live, ulong boot)
    {
        if (string.IsNullOrEmpty(key) || Encoding.UTF8.GetByteCount(key) > KnobKeyStackCap) return -1;
        Span<byte> buf = stackalloc byte[KnobKeyStackCap];
        int len = Encoding.UTF8.GetBytes(key.AsSpan(), buf);
        fixed (byte* p = buf)
            return cxrs_knob_store_bind(p, (nuint)len, kind, live, boot);
    }

    internal static void KnobStoreSetLive(int slot, ulong bits) => cxrs_knob_store_set_live(slot, bits);
    internal static void KnobStoreSetBoot(int slot, ulong bits) => cxrs_knob_store_set_boot(slot, bits);

    internal static bool KnobStoreGetLive(int slot, out ulong bits)
    {
        ulong v = 0;
        bool ok = cxrs_knob_store_get_live(slot, &v) != 0;
        bits = v;
        return ok;
    }

    internal static bool KnobStoreGetBoot(int slot, out ulong bits)
    {
        ulong v = 0;
        bool ok = cxrs_knob_store_get_boot(slot, &v) != 0;
        bits = v;
        return ok;
    }

    internal static int KnobStoreLookup(string key)
    {
        if (string.IsNullOrEmpty(key) || Encoding.UTF8.GetByteCount(key) > KnobKeyStackCap) return -1;
        Span<byte> buf = stackalloc byte[KnobKeyStackCap];
        int len = Encoding.UTF8.GetBytes(key.AsSpan(), buf);
        fixed (byte* p = buf)
            return cxrs_knob_store_lookup(p, (nuint)len);
    }

    internal static int KnobStoreCount() => (int)cxrs_knob_store_count();
    internal static int KnobStoreCapacity() => (int)cxrs_knob_store_capacity();

    internal static long FzNow() => cxrs_fz_now();
    internal static long FzFreq() => cxrs_fz_freq();
    internal static void FzUseRow(int row) => cxrs_fz_use_row(row);
    internal static int FzCurrentRow() => cxrs_fz_current_row();
    internal static long FzTicks(int zone) => cxrs_fz_ticks(zone);
    internal static long FzTopLevelTicks() => cxrs_fz_top_level_ticks();
    internal static void FzAdd(int zone, long t0, long minus = 0) => cxrs_fz_add(zone, t0, minus);
    internal static void FzAddSampled(int zone, long t0, int every) => cxrs_fz_add_sampled(zone, t0, every);
    internal static void FzCount(int ev, int n) => cxrs_fz_count(ev, n);
    internal static void FzMarkEnrollFrame() => cxrs_fz_mark_enroll_frame();
    internal static void FzDiscard() => cxrs_fz_discard();
    internal static bool FzEndFrame(long dt, long freqHz) => cxrs_fz_end_frame(dt, freqHz) != 0;
    internal static void FzResetPeriod(long freqHz) => cxrs_fz_reset_period(freqHz);
    internal static void FzResetAll() => cxrs_fz_reset_all();
    internal static void FzSetFrame(int row, int zone, long val) => cxrs_fz_set_frame(row, zone, val);
    internal static long FzGetFrame(int row, int zone) => cxrs_fz_get_frame(row, zone);
    internal static void FzSetHitchMs(float ms) => cxrs_fz_set_hitch_ms(ms);
    internal static float FzGetHitchMs() => cxrs_fz_get_hitch_ms();

    internal static bool FzSnapshot(out FzSnapshotData snap)
    {
        Unsafe.SkipInit(out snap);
        fixed (FzSnapshotData* p = &snap)
            return cxrs_fz_snapshot(p) != 0;
    }
}
