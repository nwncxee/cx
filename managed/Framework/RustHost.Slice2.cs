using System;
using System.Runtime.InteropServices;
using System.Text;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_hotkey_server_link_init(
        nint hooks, nint frames, nint presentTokenCb, nint armSetCb, nint policyApplyCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_prompt_command_init(
        nint hooks, nint frames, nint knowsCb, nint dispatchCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_prompt_echo(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_client_exit_init(
        nint hooks, nint frames, nint onQuitCb, nint crashThunkAddr, nint crashSetOrigCb, nint crashQuittingCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_load_bar_init(
        nint hooks, nint frames, byte rendererOn, nint holdHookedCb);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_load_bar_combine(float engine01, float bake01, byte engineRan, byte bakePhase);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_load_bar_advance(float shown, float target);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_load_bar_hit_skip(
        float x, float y, byte skipOpen, float x0, float x1, float y0, float y1);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_load_bar_live_bar();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_load_bar_engine_status(nint bar, float percent, byte holdCanFollow);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern float cxrs_load_bar_bake_step(float fraction, byte skipOpen);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_load_bar_end();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_load_bar_state(byte* outBake, byte* outSkipOpen, float* outShown);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern ulong cxrs_server_ping_parse_endpoint(byte* ptr, nuint len);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nuint cxrs_server_ping_build_probe(uint tag, byte* outBuf, nuint cap);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_server_ping_match_reply(byte* ptr, nuint len, uint tag);

    internal static bool HotkeyServerLinkInit(
        HookService hooks, nint presentTokenCb, nint armSetCb, nint policyApplyCb)
        => cxrs_hotkey_server_link_init(
               hooks.RustHandle, FrameRegistry.Global.RustHandle,
               presentTokenCb, armSetCb, policyApplyCb) != 0;

    internal static bool PromptCommandInit(HookService hooks, nint knowsCb, nint dispatchCb)
        => cxrs_prompt_command_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, knowsCb, dispatchCb) != 0;

    internal static void PromptEcho(string reply)
    {
        byte[] b = reply.Length == 0 ? Array.Empty<byte>() : Encoding.UTF8.GetBytes(reply);
        fixed (byte* p = b) cxrs_prompt_echo(p, (nuint)b.Length);
    }

    internal static bool ClientExitInit(
        HookService hooks, nint onQuitCb, nint crashThunkAddr, nint crashSetOrigCb, nint crashQuittingCb)
        => cxrs_client_exit_init(
               hooks.RustHandle, FrameRegistry.Global.RustHandle,
               onQuitCb, crashThunkAddr, crashSetOrigCb, crashQuittingCb) != 0;

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_client_quit();

    /// <summary>Quit the client after this frame, as the main menu's Exit button does. False where it cannot.</summary>
    internal static bool ClientQuit() => cxrs_client_quit() != 0;

    internal static bool LoadBarInit(HookService hooks, bool rendererOn, nint holdHookedCb)
        => cxrs_load_bar_init(
               hooks.RustHandle, FrameRegistry.Global.RustHandle,
               rendererOn ? (byte)1 : (byte)0, holdHookedCb) != 0;

    internal static float LoadBarCombine(float engine01, float bake01, bool engineRan, bool bakePhase)
        => cxrs_load_bar_combine(engine01, bake01, engineRan ? (byte)1 : (byte)0, bakePhase ? (byte)1 : (byte)0);

    internal static float LoadBarAdvance(float shown, float target) => cxrs_load_bar_advance(shown, target);

    internal static bool LoadBarHitSkip(float x, float y, bool skipOpen, float x0, float x1, float y0, float y1)
        => cxrs_load_bar_hit_skip(x, y, skipOpen ? (byte)1 : (byte)0, x0, x1, y0, y1) != 0;

    internal static nint LoadBarLiveBar() => cxrs_load_bar_live_bar();

    internal static float LoadBarEngineStatus(nint bar, float percent, bool holdCanFollow)
        => cxrs_load_bar_engine_status(bar, percent, holdCanFollow ? (byte)1 : (byte)0);

    internal static float LoadBarBakeStep(float fraction, bool skipOpen)
        => cxrs_load_bar_bake_step(fraction, skipOpen ? (byte)1 : (byte)0);

    internal static void LoadBarEnd() => cxrs_load_bar_end();

    internal static void LoadBarState(out bool bake, out bool skipOpen, out float shown)
    {
        byte b = 0, sk = 0;
        float sh = 0f;
        cxrs_load_bar_state(&b, &sk, &sh);
        bake = b != 0;
        skipOpen = sk != 0;
        shown = sh;
    }

    internal static ulong ServerPingParseEndpoint(string s)
    {
        if (s.Length == 0) return 0;
        byte[] b = Encoding.ASCII.GetBytes(s);
        fixed (byte* p = b) return cxrs_server_ping_parse_endpoint(p, (nuint)b.Length);
    }

    internal static void ServerPingBuildProbe(uint tag, byte[] tx)
    {
        fixed (byte* p = tx) _ = cxrs_server_ping_build_probe(tag, p, (nuint)tx.Length);
    }

    internal static bool ServerPingMatchReply(byte[] rx, int len, uint tag)
    {
        if (len <= 0) return false;
        fixed (byte* p = rx) return cxrs_server_ping_match_reply(p, (nuint)len, tag) != 0;
    }
}
