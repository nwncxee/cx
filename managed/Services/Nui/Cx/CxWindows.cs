using System;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// Thin facade for <c>cx_host::services::nui_cx_windows</c>.
/// Preserves C# <see cref="ServerPolicy.Set"/> dispatch so handler registrations (<c>held.pick.*</c>, <c>card.*</c>)
/// and <see cref="KnobGroup"/> enforcement stay active.
/// </summary>
internal static unsafe class CxWindows
{
    internal const long StaleMs = 3000;

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        _ = (log, NuiKnobs.Enabled, NuiKnobs.CxJson);
        RustHost.NuiCxInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, byte*, nuint, byte>)&OnPolicySet);
        Capabilities.Register("policy", 1, static () => RustHost.NuiCxArmed);
    }

    /// <summary>One line of a server's NUI policy window. A throw must not leave this [UnmanagedCallersOnly] frame (it
    /// would end the process): it refuses the line.</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static byte OnPolicySet(byte* keyPtr, nuint keyLen, byte* valPtr, nuint valLen)
    {
        try
        {
            string key = keyPtr == null || keyLen == 0 ? "" : Encoding.UTF8.GetString(keyPtr, (int)keyLen);
            string val = valPtr == null || valLen == 0 ? "" : Encoding.UTF8.GetString(valPtr, (int)valLen);
            return ServerPolicy.Set(key, val) ? (byte)1 : (byte)0;
        }
        catch (Exception e)
        {
            ServerPolicy.Contain("CxWindows.OnPolicySet", e);
            return 0;
        }
    }
}
