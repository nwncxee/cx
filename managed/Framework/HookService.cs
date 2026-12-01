using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace CX.Framework;

/// <summary>
/// Wraps funchook. A service calls <see cref="Install"/> in its Initialize; the host
/// calls <see cref="Commit"/> once, after all services are up. Pass the LINUX (Itanium)
/// mangled name (<c>./sym.sh -m &lt;name&gt;</c>); SymbolMap maps it to the running client.
/// </summary>
public sealed unsafe class HookService : IDisposable
{
    private const string Lib = "funchook";

    [DllImport(Lib)] private static extern IntPtr funchook_create();
    [DllImport(Lib)] private static extern int funchook_prepare(IntPtr fh, ref IntPtr target, IntPtr hook);
    [DllImport(Lib)] private static extern int funchook_install(IntPtr fh, int flags);
    [DllImport(Lib)] private static extern int funchook_uninstall(IntPtr fh, int flags);
    [DllImport(Lib)] private static extern int funchook_destroy(IntPtr fh);
    [DllImport(Lib)] private static extern int funchook_set_debug_file([MarshalAs(UnmanagedType.LPStr)] string name);

    private const int ErrDuplicateTarget = -3; // not-an-offset: HookPlanErr::DuplicateTarget
    private const int ErrSingleOwnerConflict = -4; // not-an-offset: HookPlanErr::SingleOwnerConflict

    private readonly ExtenderLog _log;
    private nint _rust;
    internal nint RustHandle => _rust;
    private bool _committed;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static nint FhCreate() => funchook_create();

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static int FhPrepare(nint fh, nuint* target, nuint hook)
    {
        IntPtr t = (IntPtr)(long)*target;
        int rc = funchook_prepare(fh, ref t, (IntPtr)(long)hook);
        *target = (nuint)(long)t;
        return rc;
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static int FhInstall(nint fh, int flags) => funchook_install(fh, flags);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static int FhUninstall(nint fh, int flags) => funchook_uninstall(fh, flags);

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static int FhDestroy(nint fh) => funchook_destroy(fh);

    public HookService(ExtenderLog log)
    {
        _log = log;
        FollowLogs();
        var api = new RustHost.FunchookApi
        {
            Create = (nint)(delegate* unmanaged[Cdecl]<nint>)&FhCreate,
            Prepare = (nint)(delegate* unmanaged[Cdecl]<nint, nuint*, nuint, int>)&FhPrepare,
            Install = (nint)(delegate* unmanaged[Cdecl]<nint, int, int>)&FhInstall,
            Uninstall = (nint)(delegate* unmanaged[Cdecl]<nint, int, int>)&FhUninstall,
            Destroy = (nint)(delegate* unmanaged[Cdecl]<nint, int>)&FhDestroy,
        };
        _rust = RustHost.HooksCreate(in api);
        SelfCheckGuard.Run("HookService.SelfCheck", log, () => SelfCheck(log));
    }

    /// <summary>Point funchook's trace (a hook that faults at first call) at funchook.log in the pre-main logs folder, when
    /// <c>general.hookdebug</c> asked for it; this first touch of General declares the group. Funchook holds the file
    /// open all session, so a moved LOGS gets a copy when the folders settle.</summary>
    private static void FollowLogs()
    {
        string logs = UserFolders.Logs;
        if (!General.HookDebug.Boot) return;
        try { Directory.CreateDirectory(logs); } catch (Exception e) when (e is IOException or UnauthorizedAccessException) { return; }
        funchook_set_debug_file(Path.Combine(logs, "funchook.log"));
    }

    /// <summary>
    /// Hooks <paramref name="linux"/> with <paramref name="handler"/> (a pointer to an
    /// [UnmanagedCallersOnly] static matching the target ABI) as its ONLY owner. Returns the trampoline
    /// </summary>
    public IntPtr Install(string linux, IntPtr handler)
    {
        IntPtr target = SymbolMap.Resolve(linux, _log);
        if (target == IntPtr.Zero) return IntPtr.Zero;

        nint res = RustHost.HooksInstallAt(_rust, target, handler, out int rc);
        if ((long)res < 0)
        {
            if ((long)res == ErrDuplicateTarget)
                _log.Info($"hook: DUPLICATE target refused for {linux} -- already prepared; use Chain instead");
            return IntPtr.Zero;
        }
        if (rc != 0)
        {
            _log.Info($"hook: prepare failed (rc={rc}): {linux}");
            return IntPtr.Zero;
        }

        _log.Info($"hook: prepared {linux}");
        return res;
    }

    /// <summary>
    /// <see cref="Install"/> by ADDRESS, for a function that is not the engine's -- an export of a library CX
    /// ships beside itself, such as the pinned OpenAL. <paramref name="label"/> names it in the log.
    /// </summary>
    public IntPtr InstallAt(IntPtr target, IntPtr handler, string label)
    {
        if (target == IntPtr.Zero) return IntPtr.Zero;
        nint res = RustHost.HooksInstallAt(_rust, target, handler, out int rc);
        if ((long)res < 0)
        {
            if ((long)res == ErrDuplicateTarget)
                _log.Info($"hook: DUPLICATE target refused for {label} -- already prepared");
            return IntPtr.Zero;
        }
        if (rc != 0)
        {
            _log.Info($"hook: prepare failed (rc={rc}): {label}");
            return IntPtr.Zero;
        }
        _log.Info($"hook: prepared {label}");
        return res;
    }

    /// <summary>
    /// Subscribes <paramref name="handler"/> to <paramref name="linux"/> alongside other subscribers, highest
    /// <paramref name="priority"/> outermost. Returns a slot the caller calls through at runtime.
    /// </summary>
    public IntPtr* Chain(string linux, IntPtr handler, int priority)
    {
        IntPtr target = SymbolMap.Resolve(linux, _log);
        if (target == IntPtr.Zero) return null;

        IntPtr* slot = RustHost.HooksChainAt(_rust, target, handler, priority, out int layer);
        if (slot == null)
        {
            if (layer == ErrSingleOwnerConflict)
                _log.Info($"hook: chain refused for {linux} -- target already has a single Install() owner");
            return null;
        }
        _log.Info($"hook: chained {linux} at priority {priority} (layer {layer})");
        return slot;
    }

    /// <summary>Order + slot wiring check (the part that has no runtime symbol to lean on).</summary>
    public static void SelfCheck(ExtenderLog log)
    {
        IntPtr* slots = stackalloc IntPtr[3];
        RustHost.ChainLink* links = stackalloc RustHost.ChainLink[3];
        links[0] = new RustHost.ChainLink { Priority = 10, Seq = 0, Handler = 0xA0, SlotAddr = (ulong)(slots + 0) };
        links[1] = new RustHost.ChainLink { Priority = 90, Seq = 1, Handler = 0xB0, SlotAddr = (ulong)(slots + 1) };
        links[2] = new RustHost.ChainLink { Priority = 90, Seq = 2, Handler = 0xC0, SlotAddr = (ulong)(slots + 2) };
        _ = RustHost.HooksOrderAndWire(links, 3, 0xEE);
        bool ok = links[0].Handler == 0xB0 && links[1].Handler == 0xC0 && links[2].Handler == 0xA0
                  && slots[1] == 0xC0
                  && slots[2] == 0xA0
                  && slots[0] == 0xEE;
        log.Info(ok ? "HookService.SelfCheck: passed" : "HookService.SelfCheck: FAILED -- chain order/wiring wrong");
    }

    /// <summary>Installs every prepared hook at once. Idempotent.</summary>
    public void Commit()
    {
        if (_committed) return;
        _committed = true;
        int rc = RustHost.HooksCommit(_rust);
        _log.Info($"hook: install rc={rc}");
    }

    public void Dispose()
    {
        if (_rust != 0)
        {
            RustHost.HooksDestroy(_rust);
            _rust = 0;
        }
    }
}
