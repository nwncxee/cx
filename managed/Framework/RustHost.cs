using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

/// <summary>
/// Managed-to-Rust host foundation bridge (`rust/cx_ffi/src/host.rs`), exposing build identity,
/// TSV parsing, symbol resolution, hook planning/chains, and the 3-phase mixed frame scheduler.
/// </summary>
public static unsafe partial class RustHost
{
    private const string Lib = "cxrs";

    private static ExtenderLog? _log;
    /// <summary>Where the bridge sends what Rust logs from this thread, ahead of <see cref="_log"/>; null: nowhere else.</summary>
    [ThreadStatic] private static ExtenderLog? _threadLog;
    private static bool _attached;

    /// <summary>Last PE TimeDateStamp observed during image identity detection.</summary>
    internal static uint PeStamp { get; private set; }

    [StructLayout(LayoutKind.Sequential)]
    internal struct FunchookApi
    {
        public nint Create;
        public nint Prepare;
        public nint Install;
        public nint Uninstall;
        public nint Destroy;
    }

    [StructLayout(LayoutKind.Sequential)]
    internal struct ChainLink
    {
        public int Priority;
        public int Pad;
        public ulong Seq;
        public ulong Handler;
        public ulong SlotAddr;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_host_init(nint logCb, nuint logCtx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_host_selfcheck();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_image_detect(byte* outKey, nuint keyCap, ulong* outLo, ulong* outHi, uint* outStamp, nuint* outBase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_image_is_anon_maps(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_builds_parse_tsv(byte* textPtr, nuint textLen, byte* resPtr, nuint resLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_builds_free(nint handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_builds_meta(nint handle, uint* outStamp, nuint* outOff, nuint* outRva, nuint* outLva, nuint* outErr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_builds_name(nint handle, byte* buf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_builds_linux_key(nint handle, byte* buf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_builds_windows_key(nint handle, byte* buf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_builds_offset_at(
        nint handle, nuint idx,
        byte* clsBuf, nuint clsCap, nuint* clsLen,
        byte* fldBuf, nuint fldCap, nuint* fldLen,
        byte* outHasLin, int* outLin, byte* outHasWin, int* outWin);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_builds_rva_at(nint handle, nuint idx, byte* buf, nuint cap, nuint* nameLen, int* outVal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_builds_lva_at(nint handle, nuint idx, byte* buf, nuint cap, nuint* nameLen, int* outVal);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_builds_error_at(nint handle, nuint idx, byte* buf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_builds_embedded_count();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_builds_current_meta(byte* outOk, uint* outStamp, nuint* outUnresWin, nuint* outMissingOs, byte* nameBuf, nuint nameCap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_builds_offset_by_name(
        byte* clsPtr, nuint clsLen, byte* fldPtr, nuint fldLen,
        byte* outHasLin, int* outLin, byte* outHasWin, int* outWin);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_builds_rva_by_name(byte* symPtr, nuint symLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_builds_lva_by_name(byte* symPtr, nuint symLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_host_resolve_symbol(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_hooks_create(FunchookApi* api);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hooks_destroy(nint handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_hooks_install_at(nint handle, nint target, nint handler, int* outRc);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint* cxrs_hooks_chain_at(nint handle, nint target, nint handler, int priority, int* outLayer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_hooks_commit(nint handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_hooks_order_and_wire(ChainLink* links, nuint count, ulong tramp);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_frame_create();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_frame_destroy(nint handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_frame_is_sealed(nint handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_frame_register_native(nint handle, nuint phase, int priority, nint fnPtr, nuint ctx, byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_frame_register_managed(nint handle, nuint phase, int priority, nuint slot, byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_frame_seal(nint handle);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_frame_run(nint handle, nuint phase, nint managedDispatch);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_frame_ordered_count(nint handle, nuint phase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_frame_ordered_name_at(nint handle, nuint phase, nuint idx, byte* buf, nuint cap);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void LogBridge(nuint ctx, byte always, byte* msg, nuint len)
    {
        ExtenderLog? log = BridgeLog;
        if (log == null || msg == null || len == 0) return;
        string text = Encoding.UTF8.GetString(msg, checked((int)len));
        if (always != 0) log.Always(text);
        else log.Info(text);
    }

    /// <summary>The log the Rust log bridge writes to, for every thread that has no log of its own.</summary>
    internal static ExtenderLog? ProcessLog => _log;

    /// <summary>Where a line Rust logs on the calling thread goes: the thread's own log when it has one
    /// (<see cref="RedirectThread"/>), else the process log.</summary>
    internal static ExtenderLog? BridgeLog => _threadLog ?? _log;

    /// <summary>Points the Rust log bridge at <paramref name="log"/> for EVERY thread and returns the log it wrote
    /// to before: for a self-check that hears, on a tapped log, what Rust writes to the process log (pass the
    /// returned log back to restore it). A line another thread logs meanwhile lands there too, so shipped code
    /// takes <see cref="RedirectThread"/>.</summary>
    internal static ExtenderLog? Redirect(ExtenderLog? log)
    {
        ExtenderLog? was = _log;
        _log = log;
        return was;
    }

    /// <summary>Sends what Rust logs from the calling thread, and no other, to <paramref name="log"/> (null: the
    /// process log again) and returns what the thread had before, to pass back. Rust logs on the thread that
    /// called it, so this covers one call's lines and leaves a worker's where they were.</summary>
    internal static ExtenderLog? RedirectThread(ExtenderLog? log)
    {
        ExtenderLog? was = _threadLog;
        _threadLog = log;
        return was;
    }

    /// <summary>Wire the managed log callback into the Rust host and ensure image identity is cached.</summary>
    public static void Attach(ExtenderLog log)
    {
        _log = log;
        if (_attached) return;
        _attached = true;
        _ = cxrs_host_init((nint)(delegate* unmanaged[Cdecl]<nuint, byte, byte*, nuint, void>)&LogBridge, 0);
    }

    internal static string DetectImageIdentity(out ulong lo, out ulong hi, out uint stamp)
    {
        const int StackCap = 256; // not-an-offset: stack buffer for build key
        byte* buf = stackalloc byte[StackCap];
        ulong vlo = 0, vhi = 0;
        uint vstamp = 0;
        nuint vbase = 0;
        int need = checked((int)cxrs_image_detect(buf, (nuint)StackCap, &vlo, &vhi, &vstamp, &vbase));
        lo = vlo;
        hi = vhi;
        stamp = vstamp;
        PeStamp = vstamp;
        if (need <= StackCap) return need == 0 ? "" : Encoding.UTF8.GetString(buf, need);
        byte[] heap = new byte[need];
        fixed (byte* hp = heap)
        {
            _ = cxrs_image_detect(hp, (nuint)need, &vlo, &vhi, &vstamp, &vbase);
            return Encoding.UTF8.GetString(hp, need);
        }
    }

    internal static bool IsAnonymousMapsLine(string line)
    {
        if (string.IsNullOrEmpty(line)) return false;
        byte[] utf8 = Encoding.UTF8.GetBytes(line);
        fixed (byte* p = utf8)
            return cxrs_image_is_anon_maps(p, (nuint)utf8.Length) != 0;
    }

    internal static ClientBuilds.Build ParseBuildTsv(string text, string resource)
    {
        byte[] tBytes = text.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(text);
        byte[] rBytes = resource.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(resource);
        var b = new ClientBuilds.Build();

        fixed (byte* tp = tBytes, rp = rBytes)
        {
            nint h = cxrs_builds_parse_tsv(tp, (nuint)tBytes.Length, rp, (nuint)rBytes.Length);
            if (h == 0) return b;
            try
            {
                uint stamp = 0;
                nuint offCount = 0, rvaCount = 0, lvaCount = 0, errCount = 0;
                if (cxrs_builds_meta(h, &stamp, &offCount, &rvaCount, &lvaCount, &errCount) == 0)
                    return b;
                b.Stamp = stamp;
                byte[] scratch = new byte[512];
                b.Name = ReadBuildText(h, 0, ref scratch);
                b.LinuxKey = ReadBuildText(h, 1, ref scratch);
                b.WindowsKey = ReadBuildText(h, 2, ref scratch);

                byte[] clsBuf = new byte[256];
                byte[] fldBuf = new byte[256];
                for (nuint i = 0; i < offCount; i++)
                {
                    ReadOffset(h, i, ref clsBuf, ref fldBuf, b.Offsets);
                }

                for (nuint i = 0; i < rvaCount; i++)
                {
                    ReadAddr(h, i, isLva: false, ref scratch, b.Rvas);
                }

                for (nuint i = 0; i < lvaCount; i++)
                {
                    ReadAddr(h, i, isLva: true, ref scratch, b.Lvas);
                }

                for (nuint i = 0; i < errCount; i++)
                {
                    b.Errors.Add(ReadErrorText(h, i, ref scratch));
                }
            }
            finally
            {
                cxrs_builds_free(h);
            }
        }
        return b;
    }

    private static string ReadBuildText(nint h, int kind, ref byte[] scratch)
    {
        int need;
        fixed (byte* p = scratch)
            need = checked((int)(kind switch
            {
                0 => cxrs_builds_name(h, p, (nuint)scratch.Length),
                1 => cxrs_builds_linux_key(h, p, (nuint)scratch.Length),
                _ => cxrs_builds_windows_key(h, p, (nuint)scratch.Length),
            }));
        if (need == 0) return "";
        if (need > scratch.Length)
        {
            scratch = new byte[need];
            fixed (byte* p = scratch)
                _ = kind switch
                {
                    0 => cxrs_builds_name(h, p, (nuint)scratch.Length),
                    1 => cxrs_builds_linux_key(h, p, (nuint)scratch.Length),
                    _ => cxrs_builds_windows_key(h, p, (nuint)scratch.Length),
                };
        }
        return Encoding.UTF8.GetString(scratch, 0, need);
    }

    private static string ReadErrorText(nint h, nuint idx, ref byte[] scratch)
    {
        int need;
        fixed (byte* p = scratch)
            need = checked((int)cxrs_builds_error_at(h, idx, p, (nuint)scratch.Length));
        if (need == 0) return "";
        if (need > scratch.Length)
        {
            scratch = new byte[need];
            fixed (byte* p = scratch)
                _ = cxrs_builds_error_at(h, idx, p, (nuint)scratch.Length);
        }
        return Encoding.UTF8.GetString(scratch, 0, need);
    }

    private static void ReadOffset(nint h, nuint idx, ref byte[] clsBuf, ref byte[] fldBuf,
        Dictionary<string, (int? Linux, int? Windows)> dst)
    {
        nuint clsNeed = 0, fldNeed = 0;
        byte hasLin = 0, hasWin = 0;
        int lin = 0, win = 0;
        fixed (byte* cp = clsBuf, fp = fldBuf)
        {
            if (cxrs_builds_offset_at(h, idx, cp, (nuint)clsBuf.Length, &clsNeed, fp, (nuint)fldBuf.Length, &fldNeed,
                    &hasLin, &lin, &hasWin, &win) == 0) return;
        }
        if ((int)clsNeed > clsBuf.Length || (int)fldNeed > fldBuf.Length)
        {
            if ((int)clsNeed > clsBuf.Length) clsBuf = new byte[(int)clsNeed];
            if ((int)fldNeed > fldBuf.Length) fldBuf = new byte[(int)fldNeed];
            fixed (byte* cp = clsBuf, fp = fldBuf)
                _ = cxrs_builds_offset_at(h, idx, cp, (nuint)clsBuf.Length, &clsNeed, fp, (nuint)fldBuf.Length, &fldNeed,
                    &hasLin, &lin, &hasWin, &win);
        }
        string cls = Encoding.UTF8.GetString(clsBuf, 0, (int)clsNeed);
        string fld = Encoding.UTF8.GetString(fldBuf, 0, (int)fldNeed);
        dst.TryAdd(cls + "." + fld, (hasLin != 0 ? lin : null, hasWin != 0 ? win : null));
    }

    private static void ReadAddr(nint h, nuint idx, bool isLva,
        ref byte[] buf, Dictionary<string, int> dst)
    {
        nuint need = 0;
        int val = 0;
        fixed (byte* p = buf)
        {
            int ok = isLva
                ? cxrs_builds_lva_at(h, idx, p, (nuint)buf.Length, &need, &val)
                : cxrs_builds_rva_at(h, idx, p, (nuint)buf.Length, &need, &val);
            if (ok == 0) return;
        }
        if ((int)need > buf.Length)
        {
            buf = new byte[(int)need];
            fixed (byte* p = buf)
                _ = isLva
                    ? cxrs_builds_lva_at(h, idx, p, (nuint)buf.Length, &need, &val)
                    : cxrs_builds_rva_at(h, idx, p, (nuint)buf.Length, &need, &val);
        }
        string name = Encoding.UTF8.GetString(buf, 0, (int)need);
        dst.TryAdd(name, val);
    }

    internal static IntPtr ResolveSymbol(string linux)
    {
        if (string.IsNullOrEmpty(linux)) return IntPtr.Zero;
        byte[] utf8 = Encoding.UTF8.GetBytes(linux);
        fixed (byte* p = utf8)
            return cxrs_host_resolve_symbol(p, (nuint)utf8.Length);
    }

    internal static nint HooksCreate(in FunchookApi api)
    {
        fixed (FunchookApi* p = &api)
            return cxrs_hooks_create(p);
    }

    internal static void HooksDestroy(nint handle) => cxrs_hooks_destroy(handle);

    internal static nint HooksInstallAt(nint handle, nint target, nint handler, out int rc)
    {
        int r = 0;
        nint tramp = cxrs_hooks_install_at(handle, target, handler, &r);
        rc = r;
        return tramp;
    }

    internal static IntPtr* HooksChainAt(nint handle, nint target, nint handler, int priority, out int layer)
    {
        int l = 0;
        nint* slot = cxrs_hooks_chain_at(handle, target, handler, priority, &l);
        layer = l;
        return (IntPtr*)slot;
    }

    internal static int HooksCommit(nint handle) => cxrs_hooks_commit(handle);

    internal static int HooksOrderAndWire(ChainLink* links, int count, ulong tramp)
        => checked((int)cxrs_hooks_order_and_wire(links, (nuint)count, tramp));

    internal static nint FrameCreate() => cxrs_frame_create();
    internal static void FrameDestroy(nint handle) => cxrs_frame_destroy(handle);
    internal static bool FrameIsSealed(nint handle) => cxrs_frame_is_sealed(handle) != 0;

    internal static bool FrameRegisterNative(nint handle, nuint phase, int priority, nint fnPtr, nuint ctx, string name)
    {
        byte[] utf8 = name.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(name);
        fixed (byte* p = utf8)
            return cxrs_frame_register_native(handle, phase, priority, fnPtr, ctx, p, (nuint)utf8.Length) != 0;
    }

    internal static bool FrameRegisterManaged(nint handle, nuint phase, int priority, nuint slot, string name)
    {
        byte[] utf8 = name.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(name);
        fixed (byte* p = utf8)
            return cxrs_frame_register_managed(handle, phase, priority, slot, p, (nuint)utf8.Length) != 0;
    }

    internal static void FrameSeal(nint handle) => cxrs_frame_seal(handle);
    internal static void FrameRun(nint handle, nuint phase, nint managedDispatch) => cxrs_frame_run(handle, phase, managedDispatch);

    internal static IReadOnlyList<string> FrameOrderedNames(nint handle, nuint phase)
    {
        int count = checked((int)cxrs_frame_ordered_count(handle, phase));
        var list = new List<string>(count);
        byte[] buf = new byte[256];
        for (nuint i = 0; i < (nuint)count; i++)
        {
            int need;
            fixed (byte* p = buf)
                need = checked((int)cxrs_frame_ordered_name_at(handle, phase, i, p, (nuint)buf.Length));
            if (need > buf.Length)
            {
                buf = new byte[need];
                fixed (byte* p = buf)
                    _ = cxrs_frame_ordered_name_at(handle, phase, i, p, (nuint)buf.Length);
            }
            list.Add(need == 0 ? "" : Encoding.UTF8.GetString(buf, 0, need));
        }
        return list;
    }

    private static string CurrentBuildMeta(out bool ok, out uint stamp, out nuint unresWin, out nuint missingOs)
    {
        byte okByte = 0;
        uint st = 0;
        nuint uw = 0, mo = 0;
        byte[] buf = new byte[128];
        int need;
        fixed (byte* p = buf)
            need = checked((int)cxrs_builds_current_meta(&okByte, &st, &uw, &mo, p, (nuint)buf.Length));
        ok = okByte != 0;
        stamp = st;
        unresWin = uw;
        missingOs = mo;
        if (need == 0) return "";
        if (need > buf.Length)
        {
            buf = new byte[need];
            fixed (byte* p = buf)
                _ = cxrs_builds_current_meta(&okByte, &st, &uw, &mo, p, (nuint)buf.Length);
        }
        return Encoding.UTF8.GetString(buf, 0, need);
    }

    private static (int? Linux, int? Windows) OffsetByName(string cls, string fld)
    {
        byte[] c = Encoding.UTF8.GetBytes(cls);
        byte[] f = Encoding.UTF8.GetBytes(fld);
        byte hl = 0, hw = 0;
        int lin = 0, win = 0;
        fixed (byte* cp = c, fp = f)
        {
            if (cxrs_builds_offset_by_name(cp, (nuint)c.Length, fp, (nuint)f.Length, &hl, &lin, &hw, &win) == 0)
                return (null, null);
        }
        return (hl != 0 ? lin : null, hw != 0 ? win : null);
    }

    private static int RvaByName(string sym)
    {
        byte[] s = Encoding.UTF8.GetBytes(sym);
        fixed (byte* sp = s) return cxrs_builds_rva_by_name(sp, (nuint)s.Length);
    }

    private static int LvaByName(string sym)
    {
        byte[] s = Encoding.UTF8.GetBytes(sym);
        fixed (byte* sp = s) return cxrs_builds_lva_by_name(sp, (nuint)s.Length);
    }

    private static int _nativeTrace;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void MixedNativeTick(nuint ctx) => _nativeTrace = _nativeTrace * 10 + (int)ctx;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void QuietNativeTick(nuint ctx) { }

    private static void QuietManagedTick() { }

    /// <summary>Verifies Rust host foundation parity, build tables, and mixed native+managed zero-alloc frame walks.</summary>
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    public static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        check.Expect(cxrs_host_selfcheck() != 0, "cx_host internal selfcheck passes");
        check.Expect((int)cxrs_builds_embedded_count() == ClientBuilds.All.Count, "embedded build count matches ClientBuilds.All");

        string rustKey = DetectImageIdentity(out ulong rLo, out _, out _);
        check.Expect(rustKey == EngineLayout.BuildKey, $"Rust build key '{rustKey}' matches EngineLayout '{EngineLayout.BuildKey}'");
        check.Expect(rLo == (ulong)EngineLayout.ImageBase, "Rust image base matches EngineLayout.ImageBase");

        string rustCur = CurrentBuildMeta(out bool rustOk, out uint rustStamp, out nuint rustUnres, out nuint rustMissing);
        check.Expect(rustOk == EngineLayout.KeyOk, "Rust KeyOk matches EngineLayout.KeyOk");
        if (rustOk && ClientBuilds.Current != null)
        {
            check.Expect(rustCur == ClientBuilds.Current.Name, $"Rust build name '{rustCur}' matches '{ClientBuilds.Current.Name}'");
            check.Expect(rustStamp == ClientBuilds.Current.Stamp, "Rust build stamp matches ClientBuilds.Current");
            check.Expect((int)rustUnres == EngineLayout.UnresolvedCount, "Rust UnresolvedCount matches EngineLayout");
            check.Expect((int)rustMissing == EngineLayout.MissingCount, "Rust MissingCount matches EngineLayout");
            check.Expect(OffsetByName("CClientExoApp", "internal") == ClientBuilds.Offset("CClientExoApp", "internal"), "Rust offset parity on CClientExoApp.internal");
            check.Expect(RvaByName(SymbolMap.HandleServerToPlayerMessage) == ClientBuilds.Rva(SymbolMap.HandleServerToPlayerMessage), "Rust RVA parity");
            check.Expect(LvaByName(SymbolMap.NkCmds) == ClientBuilds.Lva(SymbolMap.NkCmds), "Rust LVA parity");
        }

        _nativeTrace = 0;
        var mix = new FrameRegistry();
        nint natFn = (nint)(delegate* unmanaged[Cdecl]<nuint, void>)&MixedNativeTick;
        check.Expect(mix.RegisterNative(FramePhase.PrePresent, 10, natFn, 2, "nat2"), "native participant 1 registered");
        check.Expect(mix.Register(FramePhase.PrePresent, 5, () => _nativeTrace = _nativeTrace * 10 + 1, "mgr1"), "managed participant registered");
        check.Expect(mix.RegisterNative(FramePhase.PrePresent, 10, natFn, 3, "nat3"), "native participant 2 registered");
        check.Expect(string.Join(",", mix.Names(FramePhase.PrePresent)) == "mgr1,nat2,nat3", "mixed native+managed phase preserves priority+seq order");

        mix.Seal();
        check.Expect(!mix.RegisterNative(FramePhase.PrePresent, 0, natFn, 9, "late"), "post-seal native registration refused");
        mix.Run(FramePhase.PrePresent);
        check.Expect(_nativeTrace == 123, $"mixed native+managed walk order trace = {_nativeTrace}");

        var quiet = new FrameRegistry();
        quiet.RegisterNative(FramePhase.PrePresent, 0, (nint)(delegate* unmanaged[Cdecl]<nuint, void>)&QuietNativeTick, 0, "qnat");
        quiet.Register(FramePhase.PrePresent, 1, QuietManagedTick, "qmgr");
        quiet.Seal();
        quiet.Run(FramePhase.PrePresent);
        AllocMark before = AllocMark.Start();
        for (int i = 0; i < 100; i++) quiet.Run(FramePhase.PrePresent);
        long delta = before.Delta();
        check.Expect(delta == 0, $"mixed native+managed sealed walk allocates nothing (got {delta} bytes)");

        check.Expect(FzFreq() == System.Diagnostics.Stopwatch.Frequency, "FzFreq matches Stopwatch.Frequency");
        check.Expect(Math.Abs(FzNow() - System.Diagnostics.Stopwatch.GetTimestamp()) < System.Diagnostics.Stopwatch.Frequency, "FzNow tracks monotonic ticks");

        bool prevStepLog = General.StepLog.V;
        int stepSlot = KnobStoreLookup(General.StepLog.Key);
        check.Expect(stepSlot >= 0, "general.steplog bound in Rust live knob store");
        if (stepSlot >= 0)
        {
            General.StepLog.V = !prevStepLog;
            bool okRead = KnobStoreGetLive(stepSlot, out ulong bits1);
            check.Expect(okRead && bits1 == (!prevStepLog ? 1UL : 0UL), "Knob<bool>.V set mirrors to Rust atomics");
            General.StepLog.V = prevStepLog;
            bool okRest = KnobStoreGetLive(stepSlot, out ulong bits0);
            check.Expect(okRest && bits0 == (prevStepLog ? 1UL : 0UL), "Knob<bool>.V restore syncs back to Rust");
        }

        log.Info(check.Ok ? "RustHost.SelfCheck: passed" : "RustHost.SelfCheck: FAILED");
    }
}
