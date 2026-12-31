//! Native SDL2 event decoders and engine UI/Nuklear/input probe helpers (`UiInputService`, `EscNui`, `EngineModifiers`).
//!
//! All helpers here are zero-allocation and null-safe off-device.

use cx_core::camera::solve::{DRIVE_ACTION_COUNT, DRIVE_ACTION_FIRST, DRIVE_ACTION_LAST};
use cx_core::ui::arbiter::{
    NK_WIN_CLOSED, NK_WIN_HIDDEN, gui_pointer, nuklear_win_closable, nuklear_win_visible,
    point_in_rect, rects_overlap,
};

use crate::engine::engine_gen::views::{
    CClientExoAppInternal, CExoInput, CExoInputEventDesc, CExoInputInternal, CExoLinkedListNode,
    CGuiMan, CGuiObject, NkContext, NkWindow,
};
use crate::engine::engine_gen::{SymId, fns};
use crate::engine::symbols::resolve_sym;

pub const SDL_WINDOWEVENT: u32 = 0x200;
pub const SDL_KEYDOWN: u32 = 0x300;
pub const SDL_KEYUP: u32 = 0x301;
pub const SDL_TEXTINPUT: u32 = 0x303;
pub const SDL_MOUSEMOTION: u32 = 0x400;
pub const SDL_MOUSEBUTTONDOWN: u32 = 0x401;
pub const SDL_MOUSEBUTTONUP: u32 = 0x402;
pub const SDL_MOUSEWHEEL: u32 = 0x403;

pub const SDL_BUTTON_LEFT: u8 = 1;
pub const SDL_BUTTON_MIDDLE: u8 = 2;
pub const SDL_BUTTON_RIGHT: u8 = 3;
pub const SDL_WINDOW_FOCUS_LOST: u8 = 0x0d;
pub const SDL_TAB: i32 = 0x09;
pub const SDL_ESCAPE: u32 = 0x1B;
pub const SDL_EVENT_SIZE: usize = 56;
pub const GUI_PRESS_MASK: i32 = 1;
pub const GUI_WHEEL_MASK: i32 = 8;

pub const SC_ESCAPE: i32 = 41;
pub const SC_SPACE: i32 = 44;
pub const SC_C: i32 = 6;
pub const SC_Z: i32 = 29;
pub const SC_X: i32 = 27;
pub const SC_LSHIFT: i32 = 225;
pub const SC_RSHIFT: i32 = 229;
pub const SC_LCTRL: i32 = 0xE0;
pub const SC_RGUI: i32 = 0xE7;

pub const FALLBACK_VIEWPORT_W: i32 = 1920;
pub const FALLBACK_VIEWPORT_H: i32 = 1080;

/// Unaligned word/field readers for `SDL_Event` matching `managed/Framework/Engine/SdlEvent.cs`.
#[derive(Copy, Clone)]
pub struct SdlRawEvent {
    pub ptr: isize,
}

impl SdlRawEvent {
    #[inline]
    pub const fn new(ptr: isize) -> Self {
        Self { ptr }
    }

    #[inline]
    pub const fn is_null(self) -> bool {
        self.ptr == 0
    }

    #[inline]
    unsafe fn read<T: Copy>(self, off: usize) -> T {
        unsafe { core::ptr::read_unaligned((self.ptr as usize + off) as *const T) }
    }

    #[inline]
    pub unsafe fn ev_type(self) -> u32 {
        unsafe { self.read::<u32>(0x00) }
    }

    /// `SDL_GetTicks` when SDL queued the event; 0 in one that never went through the queue.
    #[inline]
    pub unsafe fn timestamp(self) -> u32 {
        unsafe { self.read::<u32>(0x04) }
    }

    #[inline]
    pub unsafe fn window_kind(self) -> u8 {
        unsafe { self.read::<u8>(0x0C) }
    }

    #[inline]
    pub unsafe fn repeat(self) -> u8 {
        unsafe { self.read::<u8>(0x0D) }
    }

    #[inline]
    pub unsafe fn scancode(self) -> i32 {
        unsafe { self.read::<i32>(0x10) }
    }

    #[inline]
    pub unsafe fn sym_u(self) -> u32 {
        unsafe { self.read::<u32>(0x14) }
    }

    #[inline]
    pub unsafe fn key_mod(self) -> u16 {
        unsafe { self.read::<u16>(0x18) }
    }

    #[inline]
    unsafe fn write<T: Copy>(self, off: usize, val: T) {
        unsafe { core::ptr::write_unaligned((self.ptr as usize + off) as *mut T, val) }
    }

    #[inline]
    pub unsafe fn sym(self) -> i32 {
        unsafe { self.read::<i32>(0x14) }
    }

    #[inline]
    pub unsafe fn button(self) -> u8 {
        unsafe { self.read::<u8>(0x10) }
    }

    #[inline]
    pub unsafe fn clicks(self) -> u8 {
        unsafe { self.read::<u8>(0x12) }
    }

    #[inline]
    pub unsafe fn mouse_x(self) -> i32 {
        unsafe { self.read::<i32>(0x14) }
    }

    #[inline]
    pub unsafe fn mouse_y(self) -> i32 {
        unsafe { self.read::<i32>(0x18) }
    }

    #[inline]
    pub unsafe fn xrel(self) -> i32 {
        unsafe { self.read::<i32>(0x1C) }
    }

    #[inline]
    pub unsafe fn yrel(self) -> i32 {
        unsafe { self.read::<i32>(0x20) }
    }

    #[inline]
    pub unsafe fn set_x(self, val: i32) {
        unsafe { self.write::<i32>(0x14, val) }
    }

    #[inline]
    pub unsafe fn set_y(self, val: i32) {
        unsafe { self.write::<i32>(0x18, val) }
    }

    #[inline]
    pub unsafe fn set_xrel(self, val: i32) {
        unsafe { self.write::<i32>(0x1C, val) }
    }

    #[inline]
    pub unsafe fn set_yrel(self, val: i32) {
        unsafe { self.write::<i32>(0x20, val) }
    }

    #[inline]
    pub unsafe fn wheel_y(self) -> i32 {
        unsafe { self.read::<i32>(0x14) }
    }

    #[inline]
    pub const fn text_ptr(self) -> isize {
        self.ptr + 0x0C
    }
}

#[inline]
fn deref_sym_global(id: SymId) -> isize {
    let slot = resolve_sym(id);
    if slot == 0 {
        return 0;
    }
    unsafe { *(core::ptr::with_exposed_provenance::<isize>(slot as usize)) }
}

/// Live `CExoInput*` (0 before engine initialization or off-device).
#[inline]
pub fn exo_input() -> isize {
    deref_sym_global(SymId::ExoInput)
}

/// Live `CExoInputInternal` view (null before engine initialization or off-device).
#[inline]
pub fn exo_input_internal() -> CExoInputInternal {
    let inst = exo_input();
    if inst == 0 {
        CExoInputInternal::new(0)
    } else {
        unsafe { CExoInput::new(inst).internal() }
    }
}

/// Reads the engine's current keyboard scancodes for drive actions `0x57..=0x5d`
/// (`[strafe_l, strafe_r, fwd_walk, fwd_run, back, turn_l, turn_r]`), `0` when unbound or unavailable.
pub fn engine_drive_scancodes() -> [i32; DRIVE_ACTION_COUNT] {
    const FIRST_KB_KEY: usize = 10;
    const MAX_WALK: usize = 512;
    let mut out = [0i32; DRIVE_ACTION_COUNT];
    let internal = exo_input_internal();
    if internal.is_null() {
        return out;
    }
    let lists = unsafe { internal.desc_lists() };
    if lists.is_null() {
        return out;
    }
    let kb = unsafe { lists.keyboard() };
    if kb.is_null() {
        return out;
    }
    let table = unsafe {
        core::slice::from_raw_parts(internal.key_scancodes_ptr(), CExoInputInternal::KEY_SCANCODES_COUNT)
    };
    let mut node_ptr = unsafe { kb.head().ptr };
    let mut slow_ptr = node_ptr;
    let mut walked = 0usize;
    while node_ptr != 0 && walked < MAX_WALK {
        let node = CExoLinkedListNode::new(node_ptr);
        let desc = CExoInputEventDesc::new(unsafe { node.data().ptr });
        if !desc.is_null() {
            let action = unsafe { desc.action() };
            if (DRIVE_ACTION_FIRST..=DRIVE_ACTION_LAST).contains(&action) {
                let raw_key = unsafe { desc.key() };
                let modifier = raw_key >> 8;
                let key_idx = (raw_key & 0xff) as usize;
                if modifier <= 1 && (FIRST_KB_KEY..table.len()).contains(&key_idx) {
                    let sc = table[key_idx];
                    if sc > 0 {
                        out[(action - DRIVE_ACTION_FIRST) as usize] = sc;
                    }
                }
            }
        }
        let next_ptr = unsafe { node.next().ptr };
        walked += 1;
        if (walked & 1) == 0 && slow_ptr != 0 {
            slow_ptr = unsafe { CExoLinkedListNode::new(slow_ptr).next().ptr };
        }
        if next_ptr != 0 && next_ptr == slow_ptr {
            break;
        }
        node_ptr = next_ptr;
    }
    out
}

/// Live `nk_context*` (0 before Nuklear init or off-device).
#[inline]
pub fn nuklear_ctx() -> isize {
    deref_sym_global(SymId::Nuklear)
}

/// Live `CGuiMan*` (0 before GUI init or off-device).
#[inline]
pub fn gui_man() -> isize {
    deref_sym_global(SymId::GuiMan)
}

/// Live `CClientExoAppInternal` resolved through `g_pAppManager`.
#[inline]
pub fn app_internal() -> CClientExoAppInternal {
    let exo = unsafe {
        let slot = resolve_sym(SymId::AppManager);
        if slot == 0 {
            0
        } else {
            let mgr = *(core::ptr::with_exposed_provenance::<isize>(slot as usize));
            if mgr == 0 {
                0
            } else {
                *(core::ptr::with_exposed_provenance::<isize>(mgr as usize))
            }
        }
    };
    if exo == 0 {
        CClientExoAppInternal::new(0)
    } else {
        unsafe { crate::engine::engine_gen::views::CClientExoApp::new(exo).internal() }
    }
}

/// Live SDL modifier bitmask (`SDL_GetModState`).
#[inline]
pub fn raw_mods() -> i32 {
    fns::sdl_get_mod_state().map_or(0, |f| unsafe { f() })
}

/// Live SDL pointer coordinates (`SDL_GetMouseState`); returns `None` when SDL is unavailable.
#[inline]
pub fn mouse_state() -> Option<(i32, i32)> {
    let f = fns::sdl_get_mouse_state()?;
    let (mut mx, mut my) = (0i32, 0i32);
    unsafe { f(&mut mx, &mut my) };
    Some((mx, my))
}

#[inline]
pub fn keyboard_mode_active() -> bool {
    let inst = exo_input();
    inst != 0 && fns::get_keyboard_mode().is_some_and(|f| unsafe { f(inst) != 0 })
}

/// True when the engine's software cursor (`gui_mouse`, `CExoInput::GetMouseMode() == 1`) is active.
#[inline]
pub fn software_cursor_active() -> bool {
    let inst = exo_input();
    inst != 0 && fns::get_mouse_mode().is_some_and(|f| unsafe { f(inst) == 1 })
}

#[inline]
pub fn nui_edit_focused() -> bool {
    let ctx = nuklear_ctx();
    if ctx == 0 {
        return false;
    }
    let active = unsafe { NkContext::new(ctx).active() };
    if active == 0 {
        return false;
    }
    unsafe { NkWindow::new(active).edit_active() != 0 }
}

/// Walk `ctx->begin` with Floyd's cycle guard to test if `(x, y)` lies inside a shown, non-minimized Nuklear window.
pub fn nui_covers_in(ctx: isize, x: f32, y: f32) -> bool {
    if ctx == 0 {
        return false;
    }
    let begin = unsafe { NkContext::new(ctx).window_begin() };
    let mut slow = begin;
    let mut step = 0usize;
    let mut cur = begin;
    while cur != 0 {
        let win = NkWindow::new(cur);
        if nuklear_win_visible(unsafe { win.flags() }) {
            let b = unsafe { core::slice::from_raw_parts(win.bounds_ptr(), NkWindow::BOUNDS_COUNT) };
            if point_in_rect(x, y, b[0], b[1], b[2], b[3]) {
                return true;
            }
        }
        let next = unsafe { win.next() };
        step += 1;
        if (step & 1) == 0 && slow != 0 {
            slow = unsafe { NkWindow::new(slow).next() };
        }
        if next != 0 && next == slow {
            return false;
        }
        cur = next;
    }
    false
}

/// Equivalent of `UiInputService.NuiOver`: calls `hovered_fn(ctx)` when non-null, else falls back to `nui_covers_in`.
#[inline]
pub fn nui_over(ctx: isize, hovered_fn: usize, mx: i32, my: i32) -> bool {
    if hovered_fn == 0 {
        return nui_covers_in(ctx, mx as f32, my as f32);
    }
    if ctx == 0 {
        return false;
    }
    let f: fns::NkWindowIsAnyHoveredFn =
        unsafe { core::mem::transmute(core::ptr::with_exposed_provenance::<()>(hovered_fn)) };
    unsafe { f(ctx) != 0 }
}

/// True while the pointer hovers any live Nuklear window.
#[inline]
pub fn nui_hovered() -> bool {
    let ctx = nuklear_ctx();
    if ctx == 0 {
        return false;
    }
    if let Some(hovered) = fns::nk_window_is_any_hovered() {
        return unsafe { hovered(ctx) != 0 };
    }
    let Some((mx, my)) = mouse_state() else {
        return false;
    };
    nui_covers_in(ctx, mx as f32, my as f32)
}

/// Closes the topmost shown, closable server NUI window (`JsonWindow::*`) overlapping `(x, y, w, h)` in `ctx`.
pub fn esc_nui_close_over(ctx: isize, x: f32, y: f32, w: f32, h: f32) -> bool {
    if ctx == 0 {
        return false;
    }
    let c = NkContext::new(ctx);
    let current = unsafe { c.current() };
    let begin = unsafe { c.window_begin() };
    let mut slow = begin;
    let mut step = 0usize;
    let mut top = 0isize;
    let mut cur = begin;
    while cur != 0 {
        let win = NkWindow::new(cur);
        if win.ptr != current {
            let flags = unsafe { win.flags() };
            let name = unsafe { core::slice::from_raw_parts(win.name_ptr(), NkWindow::NAME_COUNT) };
            let b = unsafe { core::slice::from_raw_parts(win.bounds_ptr(), NkWindow::BOUNDS_COUNT) };
            if nuklear_win_closable(flags, name) && rects_overlap(b[0], b[1], b[2], b[3], x, y, w, h) {
                top = win.ptr;
            }
        }
        let next = unsafe { win.next() };
        step += 1;
        if (step & 1) == 0 && slow != 0 {
            slow = unsafe { NkWindow::new(slow).next() };
        }
        if next != 0 && next == slow {
            break;
        }
        cur = next;
    }
    if top != 0 {
        let top_win = NkWindow::new(top);
        unsafe { top_win.set_flags(top_win.flags() | NK_WIN_HIDDEN | NK_WIN_CLOSED) };
        true
    } else {
        false
    }
}

#[inline]
pub fn vanilla_gui_at(mask: i32) -> isize {
    let man_ptr = gui_man();
    if man_ptr == 0 {
        return 0;
    }
    let man = CGuiMan::new(man_ptr);
    unsafe { man.gui_object_hit_check(man.mouse_x(), man.mouse_y(), 0, mask) }.unwrap_or(0)
}

#[inline]
pub fn gui_tag_u32(gui: isize) -> u32 {
    if gui == 0 {
        return 0;
    }
    unsafe { CGuiObject::new(gui).get_gui_obj_type() as u32 }
}

#[inline]
pub(crate) unsafe fn vanilla_radial_open_ptr(ptr: *const i32) -> bool {
    !ptr.is_null() && unsafe { core::ptr::read_unaligned(ptr) > 0 }
}

/// True while an engine (vanilla) `CRadialMenu` is active (`CRadialMenu::static_nMenuDepth > 0`).
/// Always false under CX's cascade radial (which skips `ActivateInternal`) and off-device.
#[inline]
pub fn vanilla_radial_open() -> bool {
    let slot = resolve_sym(SymId::RadialMenuDepth);
    if slot == 0 {
        return false;
    }
    unsafe { vanilla_radial_open_ptr(core::ptr::with_exposed_provenance::<i32>(slot as usize)) }
}

#[inline]
pub fn engine_gui_wants_press() -> bool {
    vanilla_radial_open() || nui_hovered() || vanilla_gui_at(GUI_PRESS_MASK) != 0
}

#[inline]
pub fn sync_gui_pointer(mx: i32, my: i32) {
    let man_ptr = gui_man();
    let Some(handle_move) = fns::gui_man_handle_mouse_move() else {
        return;
    };
    if man_ptr == 0 {
        return;
    }
    let man = CGuiMan::new(man_ptr);
    let vp_w = unsafe { man.vp_width() };
    let vp_h = unsafe { man.vp_height() };
    if vp_w <= 0 || vp_h <= 0 {
        return;
    }
    let (gx, gy) = gui_pointer(mx, my, vp_w, vp_h);
    unsafe { handle_move(man.ptr, gx, gy) };
}

#[inline]
pub fn nk_sdl_copy_event(ev: isize) {
    if ev != 0
        && let Some(copy_ev) = fns::nk_sdl_copy_event()
    {
        unsafe { copy_ev(ev) };
    }
}

#[inline]
pub fn native_dialog_open() -> bool {
    let intern = app_internal();
    if intern.is_null() {
        return false;
    }
    let gui = unsafe { intern.in_game_gui() };
    !gui.is_null() && unsafe { gui.dialog() != 0 }
}

#[inline]
pub fn cutscene_mode() -> bool {
    let intern = app_internal();
    !intern.is_null() && unsafe { intern.cutscene_mode() != 0 }
}

#[inline]
pub fn viewport_size() -> (i32, i32) {
    let man_ptr = gui_man();
    if man_ptr != 0 {
        let gm = CGuiMan::new(man_ptr);
        let w = unsafe { gm.vp_width() };
        let h = unsafe { gm.vp_height() };
        if w > 0 && h > 0 {
            return (w, h);
        }
    }
    (FALLBACK_VIEWPORT_W, FALLBACK_VIEWPORT_H)
}

#[inline]
pub fn redraw_quickbar() {
    let intern = app_internal();
    if !intern.is_null()
        && let Some(update) = fns::update_quick_bar_appearance()
    {
        unsafe { update(intern.ptr) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_radial_open_reads_positive_depth_and_is_null_safe() {
        assert!(!vanilla_radial_open());
        assert!(!engine_gui_wants_press());
        unsafe {
            assert!(!vanilla_radial_open_ptr(core::ptr::null()));
            let zero = 0i32;
            let neg = -1i32;
            let one = 1i32;
            let sub = 2i32;
            assert!(!vanilla_radial_open_ptr(&raw const zero));
            assert!(!vanilla_radial_open_ptr(&raw const neg));
            assert!(vanilla_radial_open_ptr(&raw const one));
            assert!(vanilla_radial_open_ptr(&raw const sub));
        }
    }

    #[test]
    fn engine_drive_scancodes_is_zeroed_off_device() {
        assert_eq!(engine_drive_scancodes(), [0; DRIVE_ACTION_COUNT]);
    }
}
