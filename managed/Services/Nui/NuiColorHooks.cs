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
    private sealed class NoticeState
    {
        public ExtenderLog? Log;
        /// <summary>Every text hook is in: NUI text shows a colour token as its colour.</summary>
        public bool Armed;
    }
    private static readonly NoticeState S = new();

    /// <summary>Every text hook is in, the text fields' among them.</summary>
    internal static bool Armed => S.Armed;

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        S.Log = log;
        _ = (NuiKnobs.Enabled, NuiKnobs.ColorTokens);
        S.Armed = RustHost.NuiColorInit(hooks, (nuint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnFailNotice);
        Capabilities.Register("colortext", 1, static () => Live(S.Armed));
        NuiKnobs.Enabled.Changed += Capabilities.Refresh;
        NuiKnobs.ColorTokens.Changed += Capabilities.Refresh;
    }

    /// <summary>Would a client whose text hooks are <paramref name="armed"/> tell the server it draws colour tokens in NUI text?</summary>
    internal static bool Live(bool armed) => armed && NuiKnobs.Enabled.V && NuiKnobs.ColorTokens.V;

    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnFailNotice(byte* msgPtr, nuint len)
    {
        string msg = msgPtr == null || len == 0 ? "" : Encoding.UTF8.GetString(msgPtr, (int)len);
        Notice.Show(S.Log, msg);
    }
}
