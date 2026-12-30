using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    private const int MaxVaultFile = 16;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_login_identity_init(nint hooks, nint frames);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_login_vault_file(byte* server, nuint serverLen, byte* outBuf, nuint cap);

    internal static bool LoginIdentityInit(HookService hooks)
        => cxrs_login_identity_init(hooks.RustHandle, FrameRegistry.Global.RustHandle) != 0;

    /// <summary>The server-vault file of the character playing on <paramref name="server"/> (<c>ip:port</c>), "" when
    /// the player came in with a character that has none.</summary>
    internal static string LoginVaultFile(string server)
    {
        if (server.Length == 0) return "";
        byte[] address = Encoding.Latin1.GetBytes(server);
        byte* file = stackalloc byte[MaxVaultFile];
        fixed (byte* p = address)
            return Encoding.Latin1.GetString(file, (int)cxrs_login_vault_file(p, (nuint)address.Length, file, MaxVaultFile));
    }
}
