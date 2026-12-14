//! Atomic game-session predicates shared across engine hooks and render frames (mirrors `managed/Framework/GameGate.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

static IN_GAME: AtomicBool = AtomicBool::new(false);
static IN_MODULE: AtomicBool = AtomicBool::new(false);
static AT_MAIN_MENU: AtomicBool = AtomicBool::new(false);
static OPTIONS_OPEN: AtomicBool = AtomicBool::new(false);
static IN_WORLD: AtomicBool = AtomicBool::new(false);
static SCREEN_FADE: AtomicBool = AtomicBool::new(false);
static IN_GAME_GUI: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
pub fn in_game() -> bool {
    IN_GAME.load(Ordering::Acquire)
}

#[inline]
pub fn set_in_game(v: bool) {
    IN_GAME.store(v, Ordering::Release);
}

#[inline]
pub fn in_module() -> bool {
    IN_MODULE.load(Ordering::Acquire)
}

#[inline]
pub fn set_in_module(v: bool) {
    IN_MODULE.store(v, Ordering::Release);
}

#[inline]
pub fn at_main_menu() -> bool {
    AT_MAIN_MENU.load(Ordering::Acquire)
}

#[inline]
pub fn set_at_main_menu(v: bool) {
    AT_MAIN_MENU.store(v, Ordering::Release);
}

#[inline]
pub fn options_open() -> bool {
    OPTIONS_OPEN.load(Ordering::Acquire)
}

#[inline]
pub fn set_options_open(v: bool) {
    OPTIONS_OPEN.store(v, Ordering::Release);
}

#[inline]
pub fn in_world() -> bool {
    IN_WORLD.load(Ordering::Acquire)
}

#[inline]
pub fn set_in_world(v: bool) {
    IN_WORLD.store(v, Ordering::Release);
}

#[inline]
pub fn screen_fade() -> bool {
    SCREEN_FADE.load(Ordering::Acquire)
}

#[inline]
pub fn set_screen_fade(v: bool) {
    SCREEN_FADE.store(v, Ordering::Release);
}

#[inline]
pub fn in_game_gui() -> *mut c_void {
    IN_GAME_GUI.load(Ordering::Acquire)
}

#[inline]
pub fn set_in_game_gui(ptr: *mut c_void) {
    IN_GAME_GUI.store(ptr, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn game_gate_atomics_roundtrip() {
        let mut gui = 9u8;
        let gui_ptr = (&raw mut gui).cast::<c_void>();
        set_in_game(true);
        set_in_module(true);
        set_at_main_menu(false);
        set_options_open(true);
        set_in_world(true);
        set_screen_fade(true);
        set_in_game_gui(gui_ptr);
        assert!(in_game());
        assert!(in_module());
        assert!(!at_main_menu());
        assert!(options_open());
        assert!(in_world());
        assert!(screen_fade());
        assert_eq!(in_game_gui(), gui_ptr);
        set_in_game(false);
        set_in_module(false);
        set_options_open(false);
        set_in_world(false);
        set_screen_fade(false);
        set_in_game_gui(core::ptr::null_mut());
    }
}
