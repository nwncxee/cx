using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// NUI colour-token hooks wrapper backed by <c>cx_host::services::nui_color</c>.
/// </summary>
internal static unsafe class NuiColorHooks
{
    private sealed class NoticeState { public ExtenderLog? Log; }
    private static readonly NoticeState S = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        _ = (NuiKnobs.Enabled, NuiKnobs.ColorTokens);
        RustHost.NuiColorInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnFailNotice);
    }

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnFailNotice(byte* msgPtr, nuint len)
    {
        string msg = msgPtr == null || len == 0 ? "" : Encoding.UTF8.GetString(msgPtr, (int)len);
        Notice.Show(S.Log, msg);
    }
}
