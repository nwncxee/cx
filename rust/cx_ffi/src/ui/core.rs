//! Phase 12 Slice 2 FFI exports: UI arbiter, `EngineModifiers`, Nuklear/SDL probes, and `UiInputRustService`.

use cx_core::ui::arbiter::{
    band_order, covered_by_nui, cursor_for, gui_pointer, over_gui_window, resolve_key_layer,
    stock_first,
};
use cx_core::ui::modifiers::{KeyModsState, current_mods, settle};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::platform::sdl;
use cx_host::services::ui::ui_input::{self, UiInputRustService, UiManagedCallbacks};

use crate::host::services::init_rust_service;

// ---- EngineModifiers ----

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_mod_settle(
    shift: *mut i32,
    ctrl: *mut i32,
    sdl_mods: i32,
) -> u8 {
    if shift.is_null() || ctrl.is_null() {
        return 0;
    }
    let res = settle(unsafe { *shift }, unsafe { *ctrl }, sdl_mods);
    unsafe {
        *shift = res.shift;
        *ctrl = res.ctrl;
    }
    u8::from(res.changed)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_mod_current(last_key_mods: i32, sdl_mods_now: i32) -> i32 {
    current_mods(last_key_mods, sdl_mods_now)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_mod_state_key(
    mods_io: *mut i32,
    bar_stale_io: *mut u8,
    shift_io: *mut i32,
    ctrl_io: *mut i32,
    mods: i32,
    dropped: u8,
) -> u8 {
    if mods_io.is_null() || bar_stale_io.is_null() || shift_io.is_null() || ctrl_io.is_null() {
        return 0;
    }
    let mut state = KeyModsState {
        mods: unsafe { *mods_io },
        bar_stale: unsafe { *bar_stale_io != 0 },
    };
    let res = state.on_key(
        unsafe { *shift_io },
        unsafe { *ctrl_io },
        mods,
        dropped != 0,
    );
    unsafe {
        *mods_io = state.mods;
        *bar_stale_io = u8::from(state.bar_stale);
        *shift_io = res.shift;
        *ctrl_io = res.ctrl;
    }
    u8::from(res.changed)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_mod_state_button(
    mods_in: i32,
    bar_stale_io: *mut u8,
    shift_io: *mut i32,
    ctrl_io: *mut i32,
    sdl_mods_now: i32,
    keyboard_mode: u8,
) -> u8 {
    if bar_stale_io.is_null() || shift_io.is_null() || ctrl_io.is_null() {
        return 0;
    }
    let mut state = KeyModsState {
        mods: mods_in,
        bar_stale: unsafe { *bar_stale_io != 0 },
    };
    let res = state.on_button(
        unsafe { *shift_io },
        unsafe { *ctrl_io },
        sdl_mods_now,
        keyboard_mode != 0,
    );
    unsafe {
        *bar_stale_io = u8::from(state.bar_stale);
        *shift_io = res.shift;
        *ctrl_io = res.ctrl;
    }
    u8::from(res.changed)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_mod_state_owe(
    bar_stale_io: *mut u8,
    changed: u8,
    keyboard_mode: u8,
) -> u8 {
    if bar_stale_io.is_null() {
        return 0;
    }
    let mut state = KeyModsState {
        mods: -1,
        bar_stale: unsafe { *bar_stale_io != 0 },
    };
    let draw = state.owe(changed != 0, keyboard_mode != 0);
    unsafe { *bar_stale_io = u8::from(state.bar_stale) };
    u8::from(draw)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_mod_on_key(mods: u16, dropped: u8) {
    ui_input::mod_on_key(mods, dropped != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_mod_on_button(sdl_mods_now: i32, keyboard_mode: u8) {
    ui_input::mod_on_button(sdl_mods_now, keyboard_mode != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_mod_on_idle(keyboard_mode: u8) {
    ui_input::mod_on_idle(keyboard_mode != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_mod_on_focus_lost() {
    ui_input::mod_on_focus_lost();
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_mod_bar_stale() -> u8 {
    u8::from(ui_input::mod_bar_stale())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_mod_describe(out_shift: *mut i32, out_ctrl: *mut i32) -> u8 {
    if out_shift.is_null() || out_ctrl.is_null() {
        return 0;
    }
    let (mut s, mut c) = (0i32, 0i32);
    let ok = ui_input::mod_describe_held(&mut s, &mut c);
    unsafe {
        *out_shift = s;
        *out_ctrl = c;
    }
    u8::from(ok)
}

// ---- UiHost Arbiter & SDL/Nuklear Probes ----

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_band_order(band: u8, z: i32) -> i64 {
    band_order(band, z)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_covered_by_nui(band: u8, nui_covers: u8) -> u8 {
    u8::from(covered_by_nui(band, nui_covers != 0))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_over_gui_window(layer: u8, captures_pointer: u8) -> u8 {
    u8::from(over_gui_window(layer, captures_pointer != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_gui_pointer(
    mx: i32,
    my: i32,
    vp_w: i32,
    vp_h: i32,
    out_x: *mut i32,
    out_y: *mut i32,
) -> u8 {
    if out_x.is_null() || out_y.is_null() || vp_w <= 0 || vp_h <= 0 {
        return 0;
    }
    let (gx, gy) = gui_pointer(mx, my, vp_w, vp_h);
    unsafe {
        *out_x = gx;
        *out_y = gy;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cursor_for(id: i32, over_ui: u8, target_mode: u8, held: i32) -> i32 {
    cursor_for(id, over_ui != 0, target_mode != 0, held)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_stock_first(
    stock_modal: u8,
    cutscene: u8,
    any_owner: u8,
    engine_keyboard: u8,
    targeting: u8,
) -> u8 {
    u8::from(stock_first(
        stock_modal != 0,
        cutscene != 0,
        any_owner != 0,
        engine_keyboard != 0,
        targeting != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_chord_gate_clear(any_owner: u8, any_suppress: u8) -> u8 {
    u8::from(ui_input::chord_gate_clear(
        any_owner != 0,
        any_suppress != 0,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_resolve_key_layer(any_owner: u8, has_chord: u8) -> u8 {
    resolve_key_layer(any_owner != 0, has_chord != 0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_esc_nui_close_over(ctx: isize, x: f32, y: f32, w: f32, h: f32) -> u8 {
    u8::from(sdl::esc_nui_close_over(ctx, x, y, w, h))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_nui_covers(x: f32, y: f32) -> u8 {
    u8::from(sdl::nui_covers_in(sdl::nuklear_ctx(), x, y))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_nuklear_ctx() -> isize {
    sdl::nuklear_ctx()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_nui_covers_in(ctx: isize, x: f32, y: f32) -> u8 {
    u8::from(sdl::nui_covers_in(ctx, x, y))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_nui_over(ctx: isize, hovered_fn: usize, mx: i32, my: i32) -> u8 {
    u8::from(sdl::nui_over(ctx, hovered_fn, mx, my))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_nui_hovered() -> u8 {
    u8::from(sdl::nui_hovered())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_engine_gui_wants_press() -> u8 {
    u8::from(sdl::engine_gui_wants_press())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_vanilla_radial_open() -> u8 {
    u8::from(sdl::vanilla_radial_open())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_exo_input() -> isize {
    sdl::exo_input()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_nui_edit_focused() -> u8 {
    u8::from(sdl::nui_edit_focused())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_keyboard_mode_active() -> u8 {
    u8::from(sdl::keyboard_mode_active())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_kb_gate(on: u8) {
    ui_input::kb_gate(on != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_app_focused() -> u8 {
    u8::from(ui_input::app_focused())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_set_app_focused(focused: u8) -> u8 {
    let prev = ui_input::app_focused();
    ui_input::set_app_focused(focused != 0);
    u8::from(prev)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_key_diag() -> u8 {
    u8::from(ui_input::key_diag())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_set_key_diag(on: u8) {
    ui_input::set_key_diag(on != 0);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_win_msg_hooked() -> u8 {
    u8::from(ui_input::win_msg_hooked())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_snap_suppressed() -> u8 {
    u8::from(ui_input::snap_suppressed())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_set_snap_suppressed_override(mode: i8) -> i8 {
    ui_input::set_snap_suppressed_override(mode)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_gui_tag_u32(gui: isize) -> u32 {
    sdl::gui_tag_u32(gui)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_vanilla_gui_at(mask: i32) -> isize {
    sdl::vanilla_gui_at(mask)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_mouse_state(out_x: *mut i32, out_y: *mut i32) -> u8 {
    if out_x.is_null() || out_y.is_null() {
        return 0;
    }
    let Some((mx, my)) = sdl::mouse_state() else {
        unsafe {
            *out_x = 0;
            *out_y = 0;
        }
        return 0;
    };
    unsafe {
        *out_x = mx;
        *out_y = my;
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_native_dialog_open() -> u8 {
    u8::from(sdl::native_dialog_open())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_ui_cutscene_mode() -> u8 {
    u8::from(sdl::cutscene_mode())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_ui_input_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cbs: *const UiManagedCallbacks,
) -> u8 {
    if !cbs.is_null() {
        unsafe { ui_input::set_callbacks(&*cbs) };
    }
    let mut svc = UiInputRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::ptr;

    #[test]
    fn ui_p12_ffi_null_safe_and_miri_clean() {
        unsafe {
            assert_eq!(cxrs_ui_mod_settle(ptr::null_mut(), ptr::null_mut(), 0), 0);
            assert_eq!(cxrs_ui_mod_describe(ptr::null_mut(), ptr::null_mut()), 0);
            assert_eq!(cxrs_ui_gui_pointer(10, 20, 0, 100, ptr::null_mut(), ptr::null_mut()), 0);
            assert_eq!(cxrs_ui_input_init(ptr::null_mut(), ptr::null_mut(), ptr::null()), 0);
        }

        let (mut s, mut c) = (1, 0);
        assert_eq!(unsafe { cxrs_ui_mod_settle(&mut s, &mut c, 0x0080) }, 1);
        assert_eq!((s, c), (0, 1));
        assert_eq!(cxrs_ui_mod_current(-1, 5), 5);
        assert_eq!(cxrs_ui_mod_current(2, 5), 2);

        let (mut mods, mut stale) = (-1, 0u8);
        assert_eq!(unsafe { cxrs_ui_mod_state_key(&mut mods, &mut stale, &mut s, &mut c, 0x0001, 1) }, 0);
        assert_eq!((mods, stale, s, c), (0x0001, 1, 1, 0));
        assert_eq!(unsafe { cxrs_ui_mod_state_button(mods, &mut stale, &mut s, &mut c, 0, 0) }, 1);
        assert_eq!(stale, 0);

        assert!(cxrs_ui_band_order(1, 50) < cxrs_ui_band_order(2, -50));
        assert_eq!(cxrs_ui_covered_by_nui(1, 1), 1);
        assert_eq!(cxrs_ui_covered_by_nui(2, 1), 0);
        assert_eq!(cxrs_ui_over_gui_window(1, 1), 1);
        assert_eq!(cxrs_ui_over_gui_window(0, 1), 0);
        assert_eq!(cxrs_ui_cursor_for(7, 1, 0, -1), 3);
        assert_eq!(cxrs_ui_resolve_key_layer(1, 1), 0);
        assert_eq!(cxrs_ui_resolve_key_layer(0, 1), 1);
        assert_eq!(cxrs_ui_resolve_key_layer(0, 0), 2);
        assert_eq!(cxrs_ui_stock_first(0, 0, 0, 0, 1), 1);
        assert_eq!(cxrs_ui_stock_first(0, 0, 1, 0, 1), 0);

        let (mut gx, mut gy) = (0, 0);
        assert_eq!(unsafe { cxrs_ui_gui_pointer(-5, 999, 800, 600, &mut gx, &mut gy) }, 1);
        assert_eq!((gx, gy), (0, 0));

        assert_eq!(cxrs_ui_esc_nui_close_over(0, 0.0, 0.0, 10.0, 10.0), 0);
        assert_eq!(cxrs_ui_nui_covers_in(0, 5.0, 5.0), 0);
        assert_eq!(cxrs_ui_nui_over(0, 0, 5, 5), 0);
        assert_eq!(cxrs_ui_chord_gate_clear(0, 0), u8::from(cxrs_ui_app_focused() != 0));

        let prev_snap = cxrs_ui_set_snap_suppressed_override(-1);
        assert_eq!(cxrs_ui_snap_suppressed(), 0);
        assert_eq!(cxrs_ui_set_snap_suppressed_override(1), -1);
        assert_eq!(cxrs_ui_snap_suppressed(), 1);
        assert_eq!(cxrs_ui_set_snap_suppressed_override(0), 1);
        assert_eq!(cxrs_ui_snap_suppressed(), 0);
        cxrs_ui_set_snap_suppressed_override(prev_snap);
    }
}
