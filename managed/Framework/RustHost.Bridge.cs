using System;
using System.Runtime.InteropServices;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    [StructLayout(LayoutKind.Sequential)]
    internal struct StdStringParts
    {
        public nint Buf;
        public uint Len;
        public uint Pad;
        public nint Heap;
    }

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_native_std_string(byte* s, byte isWindows, StdStringParts* outParts);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_client_api_get_live_message();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_client_api_set_live_message(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_client_api_get_live_exo_app();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_client_api_set_live_exo_app(nint ptr);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_game_gate_get_flags();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_game_gate_set_flag(byte which, byte val);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_game_gate_get_in_game_gui();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_game_gate_set_in_game_gui(nint ptr);

    internal static (IntPtr Buf, uint Len, IntPtr Heap) NativeStdString(byte* s)
    {
        StdStringParts parts = default;
        if (cxrs_native_std_string(s, OperatingSystem.IsWindows() ? (byte)1 : (byte)0, &parts) == 0)
            return default;
        return (parts.Buf, parts.Len, parts.Heap);
    }

    internal static IntPtr ClientApiLiveMessage
    {
        get => cxrs_client_api_get_live_message();
        set => cxrs_client_api_set_live_message(value);
    }

    internal static IntPtr ClientApiLiveExoApp
    {
        get => cxrs_client_api_get_live_exo_app();
        set => cxrs_client_api_set_live_exo_app(value);
    }

    internal static bool GameGateFlag(byte which) => (cxrs_game_gate_get_flags() & (1 << which)) != 0;
    internal static void SetGameGateFlag(byte which, bool value) => cxrs_game_gate_set_flag(which, value ? (byte)1 : (byte)0);

    internal static IntPtr GameGateInGameGui
    {
        get => cxrs_game_gate_get_in_game_gui();
        set => cxrs_game_gate_set_in_game_gui(value);
    }
}
