//! The server's disabled GUI panels, read live from `CGuiInGame` (`SetGuiPanelDisabled` in NWScript).
//!
//! The engine keeps the record; `cx_core::ui::gui_panels` walks it. Nothing is hooked and nothing is copied, so a
//! disable sent before a CX window existed, during a load screen or across an area change reads the same as one
//! sent a frame ago. `CX.Ui.UiHost` asks once a frame for each window that stands in for a stock panel, and a
//! service asks again as it opens one.
//!
//! The engine changes these sets on its main thread, inside the message handler. Every caller here is on that
//! thread too: the frame's draw, an engine hook, or the event pump.

use cx_core::ui::gui_panels::{
    GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN, PanelMem, SetAbi, open_refused, panel_disabled, valid_panel,
};

use crate::engine::builds;
use crate::engine::engine_gen::LayoutId;
use crate::engine::engine_gen::views::CGuiInGame;
use crate::runtime::game_gate;

/// The set layout of the running client: GCC's on Linux, MSVC's on Windows.
const ABI: SetAbi = if cfg!(target_os = "windows") { SetAbi::Msvc } else { SetAbi::Libstdcxx };

/// Addresses below this are never engine heap or image memory; a link that lands here ends the walk.
const MIN_ADDR: usize = 0x1_0000;

/// Engine memory as the walk reads it.
struct LiveMem;

impl LiveMem {
    #[inline]
    fn read<T: Copy>(addr: usize) -> Option<T> {
        if addr < MIN_ADDR {
            return None;
        }
        Some(unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<T>(addr)) })
    }
}

impl PanelMem for LiveMem {
    #[inline]
    fn ptr(&self, addr: usize) -> Option<usize> {
        Self::read::<usize>(addr)
    }
    #[inline]
    fn u32(&self, addr: usize) -> Option<u32> {
        Self::read::<u32>(addr)
    }
    #[inline]
    fn u8(&self, addr: usize) -> Option<u8> {
        Self::read::<u8>(addr)
    }
}

/// The live `CGuiInGame`, or a null view outside a module. Null too when the running build's file lacks either
/// row, which `ClientBuilds.SelfCheck` reports by name at start-up: without them there is nothing to read.
fn live_gui() -> CGuiInGame {
    let gui = CGuiInGame::new(game_gate::in_game_gui() as usize as isize);
    if gui.is_null() {
        return gui;
    }
    if !builds::has_offset(LayoutId::GuiInGameDisabledPanels) || !builds::has_offset(LayoutId::GuiInGameServerPopup) {
        return CGuiInGame::new(0);
    }
    gui
}

/// Whether the server has `panel` (a `GUI_PANEL_*` number) disabled for `target` (`OBJECT_INVALID` asks about
/// a disable that names no object). False outside a module.
pub fn disabled(panel: i32, target: u32) -> bool {
    if !valid_panel(panel) {
        return false;
    }
    let gui = live_gui();
    if gui.is_null() {
        return false;
    }
    panel_disabled(&LiveMem, ABI, gui.disabled_panels_ptr() as usize, panel, target)
}

/// Whether the server is opening a panel itself right now (inside `PopUpGUIPanel`), which it may do to a panel
/// it has disabled.
pub fn server_popup() -> bool {
    let gui = live_gui();
    !gui.is_null() && unsafe { gui.server_popup() } != 0
}

/// Ask to open `panel` for `target`, as the engine's own open handlers ask `GetGuiPanelIsDisabled`: true
/// when the open is refused. A refusal tells the server, with the event the engine sends
/// (`GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN`, the panel and `reported`). `reported` is the object the stock
/// handler names, which for most panels is `OBJECT_INVALID` whatever target the disable named.
pub fn refuse_open(panel: i32, target: u32, reported: u32) -> bool {
    if !open_refused(disabled(panel, target), server_popup()) {
        return false;
    }
    let gui = live_gui();
    crate::services::world::map::notify_gui_event(gui.ptr, GUIEVENT_DISABLED_PANEL_ATTEMPT_OPEN, panel, reported);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    // The live read is exercised end to end by the managed `GuiPanels.SelfCheck`, over a stand-in `CGuiInGame`.
    // Here: a panel number the engine keeps no set for is answered before any engine memory is looked at.
    #[test]
    fn a_panel_the_engine_has_no_set_for_is_never_disabled() {
        for panel in [-1, 23, 99, i32::MAX, i32::MIN] {
            assert!(!disabled(panel, 0x7F00_0000), "panel {panel}");
            assert!(!refuse_open(panel, 0x7F00_0000, 0x7F00_0000), "panel {panel}");
        }
    }
}
