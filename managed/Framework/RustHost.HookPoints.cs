using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_hp_find(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_hp_declare(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_hp_declare_host(byte* namePtr, nuint nameLen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hp_extension_fires(int point);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_hp_on(int point, int phase, nuint fnAddr, nuint user, int owner);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_hp_revoke(int owner);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hp_close(nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hp_closed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hp_hooked(int point);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hp_before(int point, void* ctx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_hp_after(int point, void* ctx);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hp_reset_for_selfcheck();

    internal static int HpFind(string name)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = utf8)
            return cxrs_hp_find(p, (nuint)utf8.Length);
    }

    internal static int HpDeclare(string name)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = utf8)
            return cxrs_hp_declare(p, (nuint)utf8.Length);
    }

    internal static int HpDeclareHost(string name)
    {
        byte[] utf8 = Encoding.UTF8.GetBytes(name);
        fixed (byte* p = utf8)
            return cxrs_hp_declare_host(p, (nuint)utf8.Length);
    }

    internal static bool HpExtensionFires(int point) => cxrs_hp_extension_fires(point) != 0;

    internal static int HpOn(int point, int phase, nuint fnAddr, nuint user, int owner)
        => cxrs_hp_on(point, phase, fnAddr, user, owner);

    internal static int HpRevoke(int owner) => cxrs_hp_revoke(owner);

    internal static bool HpClose(FrameRegistry frames) => cxrs_hp_close(frames.RustHandle) != 0;

    internal static bool HpClosed => cxrs_hp_closed() != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool HpHooked(int point) => cxrs_hp_hooked(point) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static bool HpBefore(int point, void* ctx) => cxrs_hp_before(point, ctx) != 0;

    [MethodImpl(MethodImplOptions.AggressiveInlining)]
    internal static void HpAfter(int point, void* ctx) => cxrs_hp_after(point, ctx);

    internal static bool HpResetForSelfCheck() => cxrs_hp_reset_for_selfcheck() != 0;
}
