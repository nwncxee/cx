using System.Runtime.InteropServices;

namespace CX.Framework;

[StructLayout(LayoutKind.Sequential)]
internal struct UiManagedCallbacks
{
    public nuint OnKeyDown;
    public nuint OnPumpKeyDown;
    public nuint OnFireChords;
    public nuint OnText;
    public nuint OnMouseMotion;
    public nuint OnMouseDown;
    public nuint OnMouseUp;
    public nuint OnMouseWheel;
    public nuint OnWindowEvent;
    public nuint OnCursorProbe;
    public nuint OnCursorPickInputs;
    public nuint OnFocusChanged;
    public nuint OnKeyDiagProbe;
    public nuint OnSnapModChanged;
}

public static unsafe partial class RustHost
{
    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_mod_settle(int* shift, int* ctrl, int sdlMods);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_mod_current(int lastKeyMods, int sdlModsNow);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_mod_state_key(
        int* modsIo, byte* barStaleIo, int* shiftIo, int* ctrlIo, int mods, byte dropped);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_mod_state_button(
        int modsIn, byte* barStaleIo, int* shiftIo, int* ctrlIo, int sdlModsNow, byte keyboardMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_mod_state_owe(byte* barStaleIo, byte changed, byte keyboardMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_mod_on_key(ushort mods, byte dropped);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_mod_on_button(int sdlModsNow, byte keyboardMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_mod_on_idle(byte keyboardMode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_mod_on_focus_lost();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_mod_bar_stale();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_mod_describe(int* outShift, int* outCtrl);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern long cxrs_ui_band_order(byte band, int z);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_covered_by_nui(byte band, byte nuiCovers);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_over_gui_window(byte layer, byte capturesPointer);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_gui_pointer(int mx, int my, int vpW, int vpH, int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern int cxrs_ui_cursor_for(int id, byte overUi, byte targetMode, int held);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_stock_first(byte stockModal, byte cutscene, byte anyOwner, byte engineKeyboard, byte targeting);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_chord_gate_clear(byte anyOwner, byte anySuppress);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_resolve_key_layer(byte anyOwner, byte hasChord);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_esc_nui_close_over(nint ctx, float x, float y, float w, float h);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_nui_covers(float x, float y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_ui_nuklear_ctx();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_nui_covers_in(nint ctx, float x, float y);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_nui_over(nint ctx, nuint hoveredFn, int mx, int my);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_nui_hovered();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_engine_gui_wants_press();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_vanilla_radial_open();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_ui_exo_input();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_nui_edit_focused();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_keyboard_mode_active();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_kb_gate(byte on);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_app_focused();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_set_app_focused(byte focused);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_key_diag();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern void cxrs_ui_set_key_diag(byte on);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_win_msg_hooked();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_snap_suppressed();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern sbyte cxrs_ui_set_snap_suppressed_override(sbyte mode);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern uint cxrs_ui_gui_tag_u32(nint gui);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern nint cxrs_ui_vanilla_gui_at(int mask);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_mouse_state(int* outX, int* outY);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_native_dialog_open();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_cutscene_mode();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_ui_input_init(nint hooks, nint frames, UiManagedCallbacks* cbs);

    internal static bool UiModSettle(ref int shift, ref int ctrl, int sdlMods)
    {
        fixed (int* sp = &shift)
        fixed (int* cp = &ctrl)
            return cxrs_ui_mod_settle(sp, cp, sdlMods) != 0;
    }

    internal static int UiModCurrent(int lastKeyMods, int sdlModsNow)
        => cxrs_ui_mod_current(lastKeyMods, sdlModsNow);

    internal static bool UiModStateKey(
        ref int mods, ref bool barStale, ref int shift, ref int ctrl, int nextMods, bool dropped)
    {
        byte staleByte = barStale ? (byte)1 : (byte)0;
        fixed (int* mp = &mods)
        fixed (int* sp = &shift)
        fixed (int* cp = &ctrl)
        {
            bool r = cxrs_ui_mod_state_key(mp, &staleByte, sp, cp, nextMods, dropped ? (byte)1 : (byte)0) != 0;
            barStale = staleByte != 0;
            return r;
        }
    }

    internal static bool UiModStateButton(
        int modsIn, ref bool barStale, ref int shift, ref int ctrl, int sdlModsNow, bool keyboardMode)
    {
        byte staleByte = barStale ? (byte)1 : (byte)0;
        fixed (int* sp = &shift)
        fixed (int* cp = &ctrl)
        {
            bool r = cxrs_ui_mod_state_button(modsIn, &staleByte, sp, cp, sdlModsNow, keyboardMode ? (byte)1 : (byte)0) != 0;
            barStale = staleByte != 0;
            return r;
        }
    }

    internal static bool UiModStateOwe(ref bool barStale, bool changed, bool keyboardMode)
    {
        byte staleByte = barStale ? (byte)1 : (byte)0;
        bool r = cxrs_ui_mod_state_owe(&staleByte, changed ? (byte)1 : (byte)0, keyboardMode ? (byte)1 : (byte)0) != 0;
        barStale = staleByte != 0;
        return r;
    }

    internal static void UiModOnKey(ushort mods, bool dropped) => cxrs_ui_mod_on_key(mods, dropped ? (byte)1 : (byte)0);
    internal static void UiModOnButton(int sdlModsNow, bool keyboardMode) => cxrs_ui_mod_on_button(sdlModsNow, keyboardMode ? (byte)1 : (byte)0);
    internal static void UiModOnIdle(bool keyboardMode) => cxrs_ui_mod_on_idle(keyboardMode ? (byte)1 : (byte)0);
    internal static void UiModOnFocusLost() => cxrs_ui_mod_on_focus_lost();
    internal static bool UiModBarStale() => cxrs_ui_mod_bar_stale() != 0;
    internal static bool UiModDescribe(out int shift, out int ctrl)
    {
        int s = 0, c = 0;
        bool ok = cxrs_ui_mod_describe(&s, &c) != 0;
        shift = s; ctrl = c;
        return ok;
    }

    internal static long UiBandOrder(byte band, int z) => cxrs_ui_band_order(band, z);
    internal static bool UiCoveredByNui(byte band, bool nuiCovers) => cxrs_ui_covered_by_nui(band, nuiCovers ? (byte)1 : (byte)0) != 0;
    internal static bool UiOverGuiWindow(byte layer, bool capturesPointer)
        => cxrs_ui_over_gui_window(layer, capturesPointer ? (byte)1 : (byte)0) != 0;

    internal static (int X, int Y) UiGuiPointer(int mx, int my, int vpW, int vpH)
    {
        int gx = 0, gy = 0;
        cxrs_ui_gui_pointer(mx, my, vpW, vpH, &gx, &gy);
        return (gx, gy);
    }

    internal static int UiCursorFor(int id, bool overUi, bool targetMode, int held)
        => cxrs_ui_cursor_for(id, overUi ? (byte)1 : (byte)0, targetMode ? (byte)1 : (byte)0, held);

    internal static bool UiStockFirst(bool stockModal, bool cutscene, bool anyOwner, bool engineKeyboard, bool targeting = false)
        => cxrs_ui_stock_first(
            stockModal ? (byte)1 : (byte)0,
            cutscene ? (byte)1 : (byte)0,
            anyOwner ? (byte)1 : (byte)0,
            engineKeyboard ? (byte)1 : (byte)0,
            targeting ? (byte)1 : (byte)0) != 0;

    internal static bool UiChordGateClear(bool anyOwner, bool anySuppress)
        => cxrs_ui_chord_gate_clear(anyOwner ? (byte)1 : (byte)0, anySuppress ? (byte)1 : (byte)0) != 0;

    internal static byte UiResolveKeyLayer(bool anyOwner, bool hasChord)
        => cxrs_ui_resolve_key_layer(anyOwner ? (byte)1 : (byte)0, hasChord ? (byte)1 : (byte)0);

    internal static bool UiEscNuiCloseOver(nint ctx, float x, float y, float w, float h)
        => cxrs_ui_esc_nui_close_over(ctx, x, y, w, h) != 0;

    internal static bool UiNuiCovers(float x, float y) => cxrs_ui_nui_covers(x, y) != 0;
    internal static nint UiNuklearCtx() => cxrs_ui_nuklear_ctx();
    internal static bool UiNuiCoversIn(nint ctx, float x, float y) => cxrs_ui_nui_covers_in(ctx, x, y) != 0;
    internal static bool UiNuiOver(nint ctx, nuint hoveredFn, int mx, int my) => cxrs_ui_nui_over(ctx, hoveredFn, mx, my) != 0;
    internal static bool UiNuiHovered() => cxrs_ui_nui_hovered() != 0;
    internal static bool UiEngineGuiWantsPress() => cxrs_ui_engine_gui_wants_press() != 0;
    internal static bool UiVanillaRadialOpen() => cxrs_ui_vanilla_radial_open() != 0;
    internal static nint UiExoInput() => cxrs_ui_exo_input();
    internal static bool UiNuiEditFocused() => cxrs_ui_nui_edit_focused() != 0;
    internal static bool UiKeyboardModeActive() => cxrs_ui_keyboard_mode_active() != 0;
    internal static void UiKbGate(bool on) => cxrs_ui_kb_gate(on ? (byte)1 : (byte)0);
    internal static bool UiAppFocused() => cxrs_ui_app_focused() != 0;
    internal static bool UiSetAppFocused(bool focused) => cxrs_ui_set_app_focused(focused ? (byte)1 : (byte)0) != 0;
    internal static bool UiKeyDiag() => cxrs_ui_key_diag() != 0;
    internal static void UiSetKeyDiag(bool on) => cxrs_ui_set_key_diag(on ? (byte)1 : (byte)0);
    internal static bool UiWinMsgHooked() => cxrs_ui_win_msg_hooked() != 0;
    internal static bool UiSnapSuppressed() => cxrs_ui_snap_suppressed() != 0;
    internal static sbyte UiSetSnapSuppressedOverride(sbyte mode) => cxrs_ui_set_snap_suppressed_override(mode);
    internal static uint UiGuiTagU32(nint gui) => cxrs_ui_gui_tag_u32(gui);
    internal static nint UiVanillaGuiAt(int mask) => cxrs_ui_vanilla_gui_at(mask);
    internal static bool UiMouseState(out int mx, out int my)
    {
        int x = 0, y = 0;
        bool ok = cxrs_ui_mouse_state(&x, &y) != 0;
        mx = x; my = y;
        return ok;
    }
    internal static bool UiNativeDialogOpen() => cxrs_ui_native_dialog_open() != 0;
    internal static bool UiCutsceneMode() => cxrs_ui_cutscene_mode() != 0;

    internal static bool UiInputInit(HookService hooks, in UiManagedCallbacks cbs)
    {
        fixed (UiManagedCallbacks* p = &cbs)
            return cxrs_ui_input_init(hooks.RustHandle, FrameRegistry.Global.RustHandle, p) != 0;
    }
}
