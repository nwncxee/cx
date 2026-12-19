//! C ABI over `cx_host::services::ui::gui_panels`: the server's disabled GUI panels (`SetGuiPanelDisabled`), as
//! `CX.Ui.GuiPanels` and `CX.Ui.UiHost` ask for them.

use cx_core::ui::gui_panels::window_blocked;
use cx_host::services::ui::gui_panels;

/// 1 when the server has `panel` disabled for `target`, else 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_gui_panel_disabled(panel: i32, target: u32) -> u8 {
    u8::from(gui_panels::disabled(panel, target))
}

/// 1 while the server is opening a panel itself (`PopUpGUIPanel`), else 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_gui_panel_server_popup() -> u8 {
    u8::from(gui_panels::server_popup())
}

/// 1 when an open of `panel` for `target` is refused, having told the server so (naming `reported`); else 0.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_gui_panel_refuse_open(panel: i32, target: u32, reported: u32) -> u8 {
    u8::from(gui_panels::refuse_open(panel, target, reported))
}

/// 1 when a window standing in for `panel` is blocked this frame: the panel is disabled for `target` and the
/// server did not open the window itself (`server_opened` non-zero).
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_gui_panel_window_blocked(panel: i32, target: u32, server_opened: u8) -> u8 {
    u8::from(window_blocked(gui_panels::disabled(panel, target), server_opened != 0))
}
