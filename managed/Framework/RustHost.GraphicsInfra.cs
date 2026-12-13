using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>Native SDL window handle extraction outcome matching <c>cx_core::graphics_infra_core::SdlWmResult</c>.</summary>
[StructLayout(LayoutKind.Sequential)]
internal struct RustSdlWmResult
{
    public byte Err;
    private byte _p0, _p1, _p2;
    public int Subsystem;
    public nuint Display;
    public nuint Window;
}

public static unsafe partial class RustHost
{
    // ---- 1. FramePump (`cxrs_p16_fp_*`) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_fp_init(nint hooks, nint frames, nuint deferredCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_fp_available();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_fp_set_available(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_p16_fp_presents();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_fp_work_due();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_fp_on_frame();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_fp_run_deferred();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_fp_set_deferred_cb(nuint cb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_fp_set_work_ran(byte ran);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_fp_set_debug(byte v);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_fp_debug();

    internal static bool P16FramePumpInit(HookService hooks, nint deferredCb)
        => cxrs_p16_fp_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, unchecked((nuint)deferredCb)) != 0;

    internal static bool P16FramePumpAvailable() => cxrs_p16_fp_available() != 0;

    internal static void P16FramePumpSetAvailable(bool v) => cxrs_p16_fp_set_available(v ? (byte)1 : (byte)0);

    internal static int P16FramePumpPresents() => cxrs_p16_fp_presents();

    internal static bool P16FramePumpWorkDue() => cxrs_p16_fp_work_due() != 0;

    internal static void P16FramePumpOnFrame() => cxrs_p16_fp_on_frame();

    internal static bool P16FramePumpRunDeferred() => cxrs_p16_fp_run_deferred() != 0;

    internal static void P16FramePumpSetDeferredCb(nint cb) => cxrs_p16_fp_set_deferred_cb(unchecked((nuint)cb));

    internal static void P16FramePumpSetWorkRan(bool ran) => cxrs_p16_fp_set_work_ran(ran ? (byte)1 : (byte)0);

    internal static void P16FramePumpSetDebug(bool v) => cxrs_p16_fp_set_debug(v ? (byte)1 : (byte)0);

    internal static bool P16FramePumpDebug() => cxrs_p16_fp_debug() != 0;

    // ---- 2. CacheFile (`cxrs_p16_cf_*`) ----

    internal const int CacheHeaderBytes = 24;
    internal const byte CacheVerdictWhole = 0;
    internal const byte CacheVerdictOlder = 1;
    internal const byte CacheVerdictDamaged = 2;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_p16_cf_content_hash(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_cf_is_ours(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_cf_check_header(byte* headPtr, nuint headLen, ulong fileLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_cf_check_file(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_cf_encode_header(ulong payloadLen, ulong hash, byte* outHead, nuint outCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_p16_cf_scratch_cap(nuint need);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_cf_should_report_damage(
        nuint damagedCount, long nowTicks, long lastDamageTicks, long quietTicks);

    internal static ulong P16CfContentHash(ReadOnlySpan<byte> src)
    {
        fixed (byte* p = src)
            return cxrs_p16_cf_content_hash(p, (nuint)src.Length);
    }

    internal static bool P16CfIsOurs(ReadOnlySpan<byte> head)
    {
        fixed (byte* p = head)
            return cxrs_p16_cf_is_ours(p, (nuint)head.Length) != 0;
    }

    internal static byte P16CfCheckHeader(ReadOnlySpan<byte> head, long fileLen)
    {
        if (fileLen < 0) return CacheVerdictDamaged;
        fixed (byte* p = head)
            return cxrs_p16_cf_check_header(p, (nuint)head.Length, (ulong)fileLen);
    }

    internal static byte P16CfCheckFile(ReadOnlySpan<byte> bytes)
    {
        fixed (byte* p = bytes)
            return cxrs_p16_cf_check_file(p, (nuint)bytes.Length);
    }

    internal static bool P16CfEncodeHeader(long payloadLen, ulong contentHash, Span<byte> outHead)
    {
        if (payloadLen < 0 || outHead.Length < CacheHeaderBytes) return false;
        fixed (byte* p = outHead)
            return cxrs_p16_cf_encode_header((ulong)payloadLen, contentHash, p, (nuint)outHead.Length) != 0;
    }

    internal static int P16CfScratchCap(int need)
        => need <= 0 ? 0 : (int)cxrs_p16_cf_scratch_cap((nuint)need);

    internal static bool P16CfShouldReportDamage(int damagedCount, long nowTicks, long lastDamageTicks, long quietTicks)
        => damagedCount > 0 && cxrs_p16_cf_should_report_damage(
            (nuint)damagedCount, nowTicks, lastDamageTicks, quietTicks) != 0;

    // ---- 3. ShaderCache (`cxrs_p16_sc_*`) ----

    internal const long ShaderStaleSecs = 30L * 24 * 60 * 60;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_sc_is_superseded(
        byte* leafPtr, nuint leafLen, byte* minePtr, nuint mineLen, long ageSecs);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_sc_is_stale_age(long ageSecs, long limitSecs);

    private static long AgeCeilSecs(TimeSpan age)
    {
        long ticks = age.Ticks;
        if (ticks <= 0) return ticks / TimeSpan.TicksPerSecond;
        long q = ticks / TimeSpan.TicksPerSecond;
        return ticks % TimeSpan.TicksPerSecond != 0 ? q + 1 : q;
    }

    internal static bool P16ScIsSuperseded(string leaf, string mine, TimeSpan age)
    {
        if (string.IsNullOrEmpty(leaf) || string.IsNullOrEmpty(mine)) return false;
        byte[] leafBytes = Encoding.UTF8.GetBytes(leaf);
        byte[] mineBytes = Encoding.UTF8.GetBytes(mine);
        fixed (byte* lp = leafBytes)
        fixed (byte* mp = mineBytes)
            return cxrs_p16_sc_is_superseded(
                lp, (nuint)leafBytes.Length, mp, (nuint)mineBytes.Length, AgeCeilSecs(age)) != 0;
    }

    internal static bool P16ScIsStaleAge(TimeSpan age, long limitSecs)
        => cxrs_p16_sc_is_stale_age(AgeCeilSecs(age), limitSecs) != 0;

    // ---- 4. SdlWindow (`cxrs_p16_sdl_*`) ----

    internal const byte SdlWmOk = 0;
    internal const byte SdlWmErrNoWindow = 1;
    internal const byte SdlWmErrUnresolved = 2;
    internal const byte SdlWmErrRefused = 3;
    internal const byte SdlWmErrWrongSubsystem = 4;
    internal const byte SdlWmErrNullHandle = 5;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_p16_sdl_note_window(nuint window);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_sdl_native_handles(RustSdlWmResult* outRes);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_p16_sdl_extract_wm(
        byte isWindows, int subsystem, nuint h0, nuint h1, RustSdlWmResult* outRes);

    internal static void P16SdlNoteWindow(IntPtr window)
        => cxrs_p16_sdl_note_window(unchecked((nuint)(nint)window));

    internal static byte P16SdlNativeHandles(out RustSdlWmResult res)
    {
        RustSdlWmResult local = default;
        byte err = cxrs_p16_sdl_native_handles(&local);
        res = local;
        return err;
    }

    internal static byte P16SdlExtractWm(
        bool isWindows, int subsystem, IntPtr h0, IntPtr h1, out RustSdlWmResult res)
    {
        RustSdlWmResult local = default;
        byte err = cxrs_p16_sdl_extract_wm(
            isWindows ? (byte)1 : (byte)0,
            subsystem,
            unchecked((nuint)(nint)h0),
            unchecked((nuint)(nint)h1),
            &local);
        res = local;
        return err;
    }
}
