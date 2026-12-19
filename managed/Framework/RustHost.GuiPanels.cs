using System.Runtime.InteropServices;

namespace CX.Framework;

public static unsafe partial class RustHost
{
    // ---- The server's disabled GUI panels (cx_host::services::ui::gui_panels) ----

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_gui_panel_disabled(int panel, uint target);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_gui_panel_server_popup();

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_gui_panel_refuse_open(int panel, uint target, uint reported);

    [DllImport(Lib, CallingConvention = CallingConvention.Cdecl)]
    private static extern byte cxrs_gui_panel_window_blocked(int panel, uint target, byte serverOpened);

    /// <summary>Whether the server has the panel disabled for <paramref name="target"/>, read from the engine.</summary>
    internal static bool GuiPanelDisabled(int panel, uint target) => cxrs_gui_panel_disabled(panel, target) != 0;

    /// <summary>Whether the server is opening a panel itself right now (<c>PopUpGUIPanel</c>).</summary>
    internal static bool GuiPanelServerPopup() => cxrs_gui_panel_server_popup() != 0;

    /// <summary>Whether an open of the panel for <paramref name="target"/> is refused; a refusal has told the server,
    /// naming <paramref name="reported"/>.</summary>
    internal static bool GuiPanelRefuseOpen(int panel, uint target, uint reported)
        => cxrs_gui_panel_refuse_open(panel, target, reported) != 0;

    /// <summary>Whether a window standing in for the panel is blocked this frame.</summary>
    internal static bool GuiPanelWindowBlocked(int panel, uint target, bool serverOpened)
        => cxrs_gui_panel_window_blocked(panel, target, serverOpened ? (byte)1 : (byte)0) != 0;
}
