//! Pure-Rust mouse-look, action camera, aim assist, target fire, and action feedback service
//! (`MouseLookService.cs`, `AimAssist.cs`, `TargetFire.cs`, `ActionFeedback.cs`).

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicI64, AtomicIsize, AtomicPtr, AtomicU32, Ordering};

use cx_core::camera::solve::{
    ACTION_TARGET_FIRE_HOVERED, ACTION_TARGET_FIRE_SELF, AI_STATE_ATTACKING,
    ASSIST_DEPTH_PX_PER_M, CREATURE_LIFT, CURSOR_HEAL, CURSOR_MAGIC, DOOR_LIFT,
    GROUND_TARGET_TYPE, HEADER_BYTES, MINOR_CANCEL_ACTION, NO_POINT, OBJECT_INVALID,
    PLACEABLE_LIFT, TARGET_BIT_CREATURE, TYPE_CREATURE, TYPE_DOOR, TYPE_PLACEABLE,
    decide_action_target_activate, feedback_pending_count, feedback_target_offset,
    is_feedback_major, sqrt_f32,
};
use cx_core::camera::auto_free::{AutoFree, FREE_PAUSE, FREE_TARGET, FREE_WINDOW, button_bit, is_paused};
use cx_core::camera::cursor_key::{
    CursorKeyMachine, EV_KEY_DOWN, EV_KEY_UP, EV_MOUSE_DOWN, EV_MOUSE_UP,
};

use crate::platform::clock;
use crate::engine::engine_gen::views::{
    CActionTarget, CClientExoApp, CGuiInGame, CNWCArea, CNWCCreature, CNWCModule, CNWCObject,
    CNWRules,
};
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::game_gate;
use crate::runtime::knobs::KnobRef;
use crate::platform::sdl::{
    SDL_BUTTON_MIDDLE, SDL_BUTTON_RIGHT, SDL_EVENT_SIZE, SDL_KEYDOWN, SDL_KEYUP,
    SDL_MOUSEBUTTONDOWN, SDL_MOUSEBUTTONUP, SDL_MOUSEMOTION, SDL_WINDOW_FOCUS_LOST,
    SDL_WINDOWEVENT, SdlRawEvent, app_internal, engine_gui_wants_press, viewport_size,
};
use crate::runtime::service::HostContext;
use crate::services::camera::service::{
    app, gate_up, mode, mode_action, mode_action_allowed, mode_alt_toggle, mode_assist,
    mode_assist_px, mode_auto_target, mode_enabled, mode_feedback, mode_invert, mode_mouse_look,
    mode_right_drag, mode_sens, mode_threshold, module, player_creature, read_camera_projector,
};
use crate::services::camera::bridge::{
    action_camera_keyboard_free, keyboard_free, ui_any_frees_cursor, ui_hit_test,
};
use crate::services::{read_slot, read_trampoline, store_opt_fn};
use crate::services::camera::free_cam;
use crate::services::ui::{native_panels, pointer_capture};
use crate::services::camera::tab_target;
use crate::platform::sync::SpinMutex;

const CHAIN_PRIORITY_WIN: i32 = 100;
const CHAIN_PRIORITY_MID: i32 = 50;
const PHASE_POST_PRESENT: usize = 2;
const PICK_OBJECT: i32 = 2;

const TURN_PER_PX: f32 = -288.0;
const TILT_PER_PX: f32 = -121.5;

const FIRST_MODIFIER: i32 = 0x4000_00E0;
const MODIFIER_COUNT: i32 = 8;

pub type CoverPickCb = unsafe extern "C" fn(out_obj: *mut isize) -> u8;

#[repr(u8)]
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DragState {
    Idle = 0,
    Pending = 1,
    Looking = 2,
}

#[derive(Copy, Clone, Default)]
pub struct CursorCodes {
    pub a: i32,
    pub b: i32,
}

struct MouseLookState {
    state: DragState,
    button: u8,
    origin_x: i32,
    origin_y: i32,
    held_ev: [u8; SDL_EVENT_SIZE],

    looks: i32,
    clicks: i32,
    actions: i32,
    walks_refused: i32,
    self_hidden: i32,

    cx: i32,
    cy: i32,
    toggle_code: i32,
    cursor_codes: [CursorCodes; 3],
    cursor_machine: CursorKeyMachine,
    auto_free: AutoFree,

    // AimAssist / ActionFeedback stats
    hits: i32,
    fires: i32,
    scanned: i32,
    fb_sent: i32,
    fb_at_ms: i64,
    fb_kind: u8,
    fb_target: u32,
    fb_queued: i32,
    fb_attacking: bool,
    fb_ai_target: u32,
}

impl MouseLookState {
    const fn new() -> Self {
        Self {
            state: DragState::Idle,
            button: 0,
            origin_x: 0,
            origin_y: 0,
            held_ev: [0; SDL_EVENT_SIZE],
            looks: 0,
            clicks: 0,
            actions: 0,
            walks_refused: 0,
            self_hidden: 0,
            cx: 0,
            cy: 0,
            toggle_code: 0,
            cursor_codes: [CursorCodes { a: 0, b: 0 }; 3],
            cursor_machine: CursorKeyMachine {
                down_a: 0,
                down_b: 0,
                free: 0,
            },
            auto_free: AutoFree::new(),
            hits: 0,
            fires: 0,
            scanned: 0,
            fb_sent: 0,
            fb_at_ms: 0,
            fb_kind: 0,
            fb_target: 0,
            fb_queued: 0,
            fb_attacking: false,
            fb_ai_target: 0,
        }
    }
}

static STATE: SpinMutex<MouseLookState> = SpinMutex::new(MouseLookState::new());
static HIDE_HUD_CURSOR: KnobRef = KnobRef::new(b"actioncam.hidehudcursor");
static UI_HIDE_HUD_CURSOR: KnobRef = KnobRef::new(b"ui.hidehudcursor");
static SHOW_CROSSHAIR: KnobRef = KnobRef::new(b"actioncam.crosshair");
static FREE_ON_WINDOW: KnobRef = KnobRef::new(b"actioncam.freeonwindow");
static FREE_ON_TARGET: KnobRef = KnobRef::new(b"actioncam.freeontarget");
static FREE_ON_PAUSE: KnobRef = KnobRef::new(b"actioncam.freeonpause");

static ACTION_HELD: AtomicBool = AtomicBool::new(false);
static CROSSHAIR_VISIBLE: AtomicBool = AtomicBool::new(false);
static ASSIST_READY: AtomicBool = AtomicBool::new(false);
static SPELL_META_READY: AtomicBool = AtomicBool::new(false);
static CURSOR_READY: AtomicBool = AtomicBool::new(false);
static TARGET_FIRE_READY: AtomicBool = AtomicBool::new(false);
static FEEDBACK_READY: AtomicBool = AtomicBool::new(false);
static GRADING: AtomicBool = AtomicBool::new(false);
static TARGET_FIRE_AT: AtomicIsize = AtomicIsize::new(0);
static PENDING_SPELL_ID: AtomicI32 = AtomicI32::new(-1);
static ACTIVE_SELF_CAST_MODE: AtomicIsize = AtomicIsize::new(0);

static ASSIST_TARGET: AtomicU32 = AtomicU32::new(0);
static ASSIST_POINT: AtomicI64 = AtomicI64::new(NO_POINT);

static NEXT_WIN_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static WALK_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PICK_HOSTILE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PICK_NON_HOSTILE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ACTIVATE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SPELL_TARGET_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GUI_HIT_NEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ACTION_UPDATE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SEND_MSG_NEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static SET_DIALOG_CAM_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static COVER_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct MouseLookReportStats {
    pub drag_state: u8,
    pub action: u8,
    pub crosshair_visible: u8,
    pub action_allowed: u8,
    pub mouselook_on: u8,
    pub right_drag: u8,
    pub invert: u8,
    pub assist_ready: u8,
    pub assist_on: u8,
    pub auto_target: u8,
    pub feedback_ready: u8,
    pub feedback_on: u8,
    pub fb_attacking: u8,
    /// Why the pointer is free by itself (`auto_free` bits); 0 when it is not.
    pub free_why: u8,
    pub sens: f32,
    pub threshold: i32,
    pub assist_px: i32,
    pub looks: i32,
    pub clicks: i32,
    pub actions: i32,
    pub walks_refused: i32,
    pub self_hidden: i32,
    pub hits: i32,
    pub scanned: i32,
    pub fires: i32,
    pub fb_sent: i32,
    pub fb_kind: u8,
    pub fb_target: u32,
    pub fb_age_ms: i64,
    pub fb_queued: i32,
    pub fb_ai_target: u32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct ActionFeedbackSample {
    pub ready: u8,
    pub enabled: u8,
    pub attacking: u8,
    pub queued: i32,
    pub ai_target: u32,
    pub at_ms: i64,
    pub now_ms: i64,
}

#[inline]
const fn is_modifier(code: i32) -> bool {
    code >= FIRST_MODIFIER && code < FIRST_MODIFIER + MODIFIER_COUNT
}

#[inline]
pub fn action_held() -> bool {
    ACTION_HELD.load(Ordering::Acquire)
}

#[inline]
pub fn crosshair_visible() -> bool {
    CROSSHAIR_VISIBLE.load(Ordering::Acquire) && SHOW_CROSSHAIR.bool_or(true) && !hud_crosshair_hidden()
}

#[inline]
pub fn picks_hooked() -> bool {
    !PICK_HOSTILE_ORIG.load(Ordering::Acquire).is_null()
        && !PICK_NON_HOSTILE_ORIG.load(Ordering::Acquire).is_null()
}

#[inline]
pub fn target_fire_ready() -> bool {
    TARGET_FIRE_READY.load(Ordering::Acquire)
}

#[inline]
pub fn target_fire_in_flight() -> bool {
    TARGET_FIRE_AT.load(Ordering::Acquire) != 0
}

#[inline]
pub fn aim_assist_ready() -> bool {
    ASSIST_READY.load(Ordering::Acquire)
}

#[inline]
pub fn aim_assist_target() -> u32 {
    ASSIST_TARGET.load(Ordering::Acquire)
}

#[inline]
pub fn toggle_code_in(m: i32) -> i32 {
    if (0..3).contains(&m) && mode_enabled(m) {
        STATE.lock().toggle_code
    } else {
        0
    }
}

#[inline]
pub fn action_toggle_wants(toggle: i32, key: i32) -> bool {
    toggle != 0 && key == toggle
}

#[inline]
pub fn set_toggle_code(code: i32) {
    STATE.lock().toggle_code = code;
}

#[inline]
pub fn set_cursor_keys(mode_idx: usize, a: i32, b: i32) {
    if mode_idx < 3 {
        STATE.lock().cursor_codes[mode_idx] = CursorCodes { a, b };
    }
}

#[inline]
pub fn reset_cursor_keys() {
    STATE.lock().cursor_machine.reset();
}

#[inline]
pub fn set_cover_cb(cb: Option<CoverPickCb>) {
    store_opt_fn(&COVER_CB, cb);
}

#[inline]
pub fn centre() -> (i32, i32) {
    let s = STATE.lock();
    (s.cx, s.cy)
}

#[inline]
const fn action_gate_open_for(
    action_allowed: bool,
    in_game: bool,
    in_world: bool,
    options_open: bool,
    gate_up: bool,
    free_cam_active: bool,
    cutscene: bool,
    keyboard_free: bool,
) -> bool {
    action_allowed
        && (in_game || in_world)
        && !options_open
        && !gate_up
        && !free_cam_active
        && !cutscene
        && keyboard_free
}

#[inline]
fn action_gate_open() -> bool {
    action_gate_open_for(
        mode_action_allowed(mode()),
        game_gate::in_game(),
        game_gate::in_world(),
        game_gate::options_open(),
        gate_up(),
        free_cam::active(),
        crate::platform::sdl::cutscene_mode(),
        action_camera_keyboard_free(),
    )
}

#[inline]
pub(crate) const fn should_suppress_dialog_camera(state: u8, action_allowed: bool) -> bool {
    state == 1 && action_allowed
}

unsafe extern "C" fn on_set_dialog_camera(this_ptr: isize, state: u8, speaker: u32) {
    if should_suppress_dialog_camera(state, mode_action_allowed(mode())) {
        return;
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::SetDialogCameraFn>(&SET_DIALOG_CAM_ORIG) } {
        unsafe { orig(this_ptr, state, speaker) };
    }
}

#[inline]
pub(crate) const fn hud_crosshair_hidden_for(
    enabled: bool,
    in_game: bool,
    in_world: bool,
    options_open: bool,
    cutscene: bool,
    focused: bool,
) -> bool {
    enabled && in_world && !in_game && !options_open && !cutscene && focused
}

#[inline]
pub fn hud_crosshair_hidden() -> bool {
    hud_crosshair_hidden_for(
        HIDE_HUD_CURSOR.bool_or(true) || UI_HIDE_HUD_CURSOR.bool_or(false),
        game_gate::in_game(),
        game_gate::in_world(),
        game_gate::options_open(),
        crate::platform::sdl::cutscene_mode(),
        crate::services::ui::ui_input::focused(),
    )
}

#[inline]
pub(crate) const fn hud_cursor_hidden_for(
    hide_in_action_cam: bool,
    hide_always: bool,
    action_allowed: bool,
    in_game: bool,
    in_world: bool,
    options_open: bool,
    cutscene: bool,
    native_dialog: bool,
    keyboard_free: bool,
    focused: bool,
) -> bool {
    (hide_always || (hide_in_action_cam && action_allowed))
        && in_world
        && !in_game
        && !options_open
        && !cutscene
        && !native_dialog
        && keyboard_free
        && focused
}

#[inline]
pub fn hud_cursor_hidden() -> bool {
    // the photo mode toolset needs its pointer, whatever hid the HUD
    !crate::services::camera::free_cam::panel_shown()
        && hud_cursor_hidden_for(
            HIDE_HUD_CURSOR.bool_or(true),
            UI_HIDE_HUD_CURSOR.bool_or(false) || crate::services::camera::free_cam::pointer_off(),
            mode_action_allowed(mode()),
            game_gate::in_game(),
            game_gate::in_world(),
            game_gate::options_open(),
            crate::platform::sdl::cutscene_mode(),
            crate::platform::sdl::native_dialog_open(),
            keyboard_free(),
            crate::services::ui::ui_input::focused(),
        )
}

#[inline]
pub fn sync_hud_cursor() {
    pointer_capture::set_hud_hidden(hud_cursor_hidden());
}

unsafe extern "C" fn on_hud_cursor_tick(_ctx: usize) {
    refresh_auto_free();
    sync_hud_cursor();
}

/// Why the action camera should let the pointer go now, as `auto_free` bits.
fn free_reasons() -> u8 {
    let mut why = 0;
    if FREE_ON_WINDOW.bool_or(true) && (ui_any_frees_cursor() || (game_gate::in_game() && native_panels::stock_window_open())) {
        why |= FREE_WINDOW;
    }
    let intern = app_internal();
    if intern.is_null() {
        return why;
    }
    if FREE_ON_TARGET.bool_or(true) && unsafe { intern.action_target().ptr } != 0 && !tab_target::preview_pending() {
        why |= FREE_TARGET;
    }
    if FREE_ON_PAUSE.bool_or(true) && is_paused(unsafe { intern.pause_state() }) {
        why |= FREE_PAUSE;
    }
    why
}

/// Once a frame, whether or not the action camera has the pointer now: a reason that began under the options menu must
/// already hold when the menu closes.
fn refresh_auto_free() {
    let why = if mode_action_allowed(mode()) { free_reasons() } else { 0 };
    STATE.lock().auto_free.hold(why);
}

fn auto_freed() -> bool {
    STATE.lock().auto_free.free
}

/// Counts a press as the event comes in and answers the button a release lifts, which counts only once the event is
/// handled: that release still belongs to the free pointer.
fn note_buttons(ev: isize) -> u8 {
    if ev == 0 {
        return 0;
    }
    let raw = SdlRawEvent::new(ev);
    match unsafe { raw.ev_type() } {
        SDL_MOUSEBUTTONDOWN => {
            let bit = button_bit(unsafe { raw.button() });
            let mut s = STATE.lock();
            let down = s.auto_free.buttons | bit;
            s.auto_free.press(down);
            0
        }
        SDL_MOUSEBUTTONUP => button_bit(unsafe { raw.button() }),
        SDL_WINDOWEVENT => {
            if unsafe { raw.window_kind() } == SDL_WINDOW_FOCUS_LOST {
                STATE.lock().auto_free.press(0);
            }
            0
        }
        _ => 0,
    }
}

pub fn cursor_freed(m: i32) -> bool {
    let s = STATE.lock();
    let valid = (0..3).contains(&m);
    let alt_toggle = valid && mode_alt_toggle(m);
    s.cursor_machine.freed(valid, alt_toggle)
}

#[inline]
fn action_wanted() -> bool {
    action_gate_open() && !cursor_freed(mode()) && !auto_freed()
}

/// Whether the cursor key answers. One that toggles does not while the pointer is already free by itself: Alt+click in
/// the inventory would otherwise leave it free after the inventory closes.
#[inline]
fn cursor_key_answers(m: i32) -> bool {
    action_gate_open() && !(mode_alt_toggle(m) && auto_freed())
}

pub fn feed_cursor_event(ev: isize, gate_open: bool, m: i32) -> bool {
    let raw = SdlRawEvent::new(ev);
    let ty = unsafe { raw.ev_type() };
    let (ev_kind, code, repeat) = match ty {
        SDL_KEYDOWN => (EV_KEY_DOWN, unsafe { raw.sym() }, unsafe { raw.repeat() }),
        SDL_KEYUP => (EV_KEY_UP, unsafe { raw.sym() }, 0),
        SDL_MOUSEBUTTONDOWN => {
            let btn = unsafe { raw.button() };
            if btn != 4 && btn != 5 {
                return false;
            }
            (EV_MOUSE_DOWN, -(btn as i32), 0)
        }
        SDL_MOUSEBUTTONUP => {
            let btn = unsafe { raw.button() };
            if btn != 4 && btn != 5 {
                return false;
            }
            (EV_MOUSE_UP, -(btn as i32), 0)
        }
        _ => return false,
    };
    let valid = (0..3).contains(&m);
    let alt_toggle = valid && mode_alt_toggle(m);
    let mut s = STATE.lock();
    let codes = if valid {
        s.cursor_codes[m as usize]
    } else {
        CursorCodes::default()
    };
    s.cursor_machine.feed(
        ev_kind,
        code,
        repeat,
        gate_open,
        valid,
        codes.a,
        codes.b,
        alt_toggle,
        is_modifier(code),
    )
}

fn release_drag() {
    let (was_looking, ox, oy) = {
        let mut s = STATE.lock();
        let wl = s.state == DragState::Looking;
        let x = s.origin_x;
        let y = s.origin_y;
        s.state = DragState::Idle;
        (wl, x, y)
    };
    if was_looking {
        if let Some((dx, dy)) = pointer_capture::drain_raw() {
            apply_delta(dx, dy);
        }
        pointer_capture::end_at(ox, oy);
    }
}

fn set_action(on: bool) {
    if on {
        let drag_idle = STATE.lock().state == DragState::Idle;
        if !drag_idle {
            release_drag();
        }
        let (vw, vh) = viewport_size();
        let cx = vw / 2;
        let cy = vh / 2;
        {
            let mut s = STATE.lock();
            s.cx = cx;
            s.cy = cy;
            s.actions += 1;
        }
        pointer_capture::begin(cx, cy, true);
    } else {
        if let Some((dx, dy)) = pointer_capture::drain_raw() {
            apply_delta(dx, dy);
        }
        let (cx, cy) = centre();
        pointer_capture::end_at(cx, cy);
    }
    ACTION_HELD.store(on, Ordering::Release);
    CROSSHAIR_VISIBLE.store(on, Ordering::Release);
}

pub fn sync_action() {
    let m = mode();
    if action_held() && (!mode_mouse_look(m) || !action_wanted()) {
        reset_cursor_keys();
        set_action(false);
    }
    sync_hud_cursor();
}

pub fn action_changed() {
    reset_cursor_keys();
    let m = mode();
    if !mode_action(m) && action_held() {
        set_action(false);
    }
    sync_hud_cursor();
}

pub fn master_changed() {
    let m = mode();
    if !mode_mouse_look(m) {
        release_drag();
        if action_held() {
            reset_cursor_keys();
            set_action(false);
        }
    }
    sync_hud_cursor();
}

fn apply_delta(dx: i32, dy: i32) {
    let mod_ptr = module();
    if mod_ptr == 0 {
        return;
    }
    let m = mode();
    let (vw, _) = viewport_size();
    let k = mode_sens(m) / (vw.max(1) as f32);
    let inv = if mode_invert(m) { -1.0 } else { 1.0 };
    let mv = CNWCModule::new(mod_ptr);
    unsafe {
        mv.turn_camera((dx as f32) * TURN_PER_PX * k, 1);
        mv.tilt_camera((dy as f32) * TILT_PER_PX * k * inv, 1);
    }
}

fn turn(ev: isize) {
    let Some((dx, dy)) = pointer_capture::delta(ev) else {
        return;
    };
    apply_delta(dx, dy);
}

/// Drain any queued Linux XInput2 `XI_RawMotion` deltas before the camera solves the frame, so
/// turning continues smoothly even when the confined X11 cursor is clamped against a window edge.
pub fn pump_raw() {
    if !action_held() && STATE.lock().state != DragState::Looking {
        return;
    }
    if let Some((dx, dy)) = pointer_capture::drain_raw() {
        apply_delta(dx, dy);
    }
}

#[inline]
unsafe fn forward_win(ev: isize) -> i32 {
    if let Some(next) = unsafe { read_slot::<fns::WinMessageHandlerFn>(&NEXT_WIN_MSG) } {
        unsafe { next(ev) }
    } else {
        0
    }
}

#[inline]
fn aim_assist_point_internal() -> Option<(i32, i32)> {
    let p = ASSIST_POINT.load(Ordering::Acquire);
    if p == NO_POINT {
        None
    } else {
        Some(((p >> 32) as i32, p as i32))
    }
}

pub fn aim_assist_point() -> Option<(i32, i32)> {
    aim_assist_point_internal()
}

fn on_action_event(ev: isize) -> i32 {
    let (cx, cy) = centre();
    let (ax, ay) = aim_assist_point_internal().unwrap_or((cx, cy));
    let raw = SdlRawEvent::new(ev);
    match unsafe { raw.ev_type() } {
        SDL_MOUSEMOTION => {
            turn(ev);
            unsafe {
                raw.set_x(ax);
                raw.set_y(ay);
                raw.set_xrel(0);
                raw.set_yrel(0);
            }
        }
        SDL_MOUSEBUTTONDOWN | SDL_MOUSEBUTTONUP => unsafe {
            raw.set_x(ax);
            raw.set_y(ay);
        },
        SDL_WINDOWEVENT => {
            if unsafe { raw.window_kind() } == SDL_WINDOW_FOCUS_LOST {
                reset_cursor_keys();
                set_action(false);
            }
        }
        _ => {}
    }
    unsafe { forward_win(ev) }
}

pub unsafe extern "C" fn on_win_message(ev: isize) -> i32 {
    let lifted = note_buttons(ev);
    let r = unsafe { handle_win_message(ev) };
    if lifted != 0 {
        let mut s = STATE.lock();
        let down = s.auto_free.buttons & !lifted;
        s.auto_free.press(down);
    }
    r
}

unsafe fn handle_win_message(ev: isize) -> i32 {
    if ev == 0 {
        return unsafe { forward_win(ev) };
    }
    let raw_pre = SdlRawEvent::new(ev);
    let lost_focus = unsafe { raw_pre.ev_type() } == SDL_WINDOWEVENT
        && unsafe { raw_pre.window_kind() } == SDL_WINDOW_FOCUS_LOST;
    if lost_focus {
        pointer_capture::set_hud_hidden(false);
    } else {
        sync_hud_cursor();
    }
    if crate::services::nui::window_keys::claims(raw_pre) {
        return unsafe { forward_win(ev) };
    }
    let m = mode();
    if !mode_mouse_look(m) {
        if STATE.lock().state != DragState::Idle {
            release_drag();
        }
        if action_held() {
            reset_cursor_keys();
            set_action(false);
        }
        return unsafe { forward_win(ev) };
    }
    let took = !crate::services::hotkeys::input::claims(raw_pre) && feed_cursor_event(ev, cursor_key_answers(m), m);
    let want = action_wanted();
    if want != action_held() {
        set_action(want);
    }
    if took {
        return 0;
    }
    if action_held() {
        return on_action_event(ev);
    }
    let raw = SdlRawEvent::new(ev);
    let ty = unsafe { raw.ev_type() };
    let (cur_state, cur_btn, ox, oy) = {
        let s = STATE.lock();
        (s.state, s.button, s.origin_x, s.origin_y)
    };
    if cur_state == DragState::Looking
        && (ty == SDL_MOUSEBUTTONDOWN || ty == SDL_MOUSEBUTTONUP)
        && unsafe { raw.button() } != cur_btn
    {
        unsafe {
            raw.set_x(ox);
            raw.set_y(oy);
        }
        return unsafe { forward_win(ev) };
    }

    match ty {
        SDL_MOUSEBUTTONDOWN => {
            let b = unsafe { raw.button() };
            let right_on = mode_right_drag(m);
            if cur_state == DragState::Idle
                && (b == SDL_BUTTON_MIDDLE || (b == SDL_BUTTON_RIGHT && right_on))
            {
                pointer_capture::correct_press(raw);
                let mx = unsafe { raw.mouse_x() };
                let my = unsafe { raw.mouse_y() };
                if !engine_gui_wants_press() && !ui_hit_test(mx, my) {
                    {
                        let mut s = STATE.lock();
                        s.origin_x = mx;
                        s.origin_y = my;
                        s.button = b;
                        if b == SDL_BUTTON_MIDDLE {
                            s.state = DragState::Looking;
                            s.looks += 1;
                        } else {
                            let src = core::ptr::with_exposed_provenance::<u8>(ev as usize);
                            unsafe {
                                core::ptr::copy_nonoverlapping(src, s.held_ev.as_mut_ptr(), SDL_EVENT_SIZE);
                            }
                            s.state = DragState::Pending;
                            return 0;
                        }
                    }
                    pointer_capture::begin(mx, my, false);
                    return unsafe { forward_win(ev) };
                }
            }
        }
        SDL_MOUSEMOTION => {
            if cur_state == DragState::Pending {
                let mx = unsafe { raw.mouse_x() };
                let my = unsafe { raw.mouse_y() };
                let dx = mx - ox;
                let dy = my - oy;
                let thr = mode_threshold(m);
                if dx * dx + dy * dy > thr * thr {
                    {
                        let mut s = STATE.lock();
                        s.state = DragState::Looking;
                        s.looks += 1;
                    }
                    pointer_capture::begin(mx, my, false);
                    return 0;
                }
            } else if cur_state == DragState::Looking {
                if gate_up() || free_cam::active() {
                    release_drag();
                    return 0;
                }
                turn(ev);
                return 0;
            } else {
                pointer_capture::watch_motion(unsafe { raw.mouse_x() }, unsafe { raw.mouse_y() });
            }
        }
        SDL_MOUSEBUTTONUP => {
            if cur_state != DragState::Idle && unsafe { raw.button() } == cur_btn {
                if cur_btn == SDL_BUTTON_MIDDLE {
                    release_drag();
                    pointer_capture::released_by(raw);
                    unsafe {
                        raw.set_x(ox);
                        raw.set_y(oy);
                    }
                    return unsafe { forward_win(ev) };
                }
                if cur_state == DragState::Pending {
                    let mut held_copy = [0u8; SDL_EVENT_SIZE];
                    {
                        let mut s = STATE.lock();
                        s.state = DragState::Idle;
                        s.clicks += 1;
                        held_copy.copy_from_slice(&s.held_ev);
                    }
                    let _ = unsafe { forward_win(held_copy.as_mut_ptr() as isize) };
                    return unsafe { forward_win(ev) };
                }
                release_drag();
                pointer_capture::released_by(raw);
                return 0;
            }
        }
        SDL_WINDOWEVENT => {
            if unsafe { raw.window_kind() } == SDL_WINDOW_FOCUS_LOST && cur_state != DragState::Idle {
                release_drag();
            }
        }
        _ => {}
    }
    unsafe { forward_win(ev) }
}

pub unsafe extern "C" fn on_walk_player_to_point(
    app_internal: isize,
    x: f32,
    y: f32,
    z: f32,
    flags: i32,
    obj: u32,
    extra: i32,
) -> i32 {
    if action_held() {
        STATE.lock().walks_refused += 1;
        return 0;
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::WalkPlayerToPointFn>(&WALK_ORIG) } {
        unsafe { orig(app_internal, x, y, z, flags, obj, extra) }
    } else {
        0
    }
}

pub fn walk_past_action_camera(
    app_ptr: isize,
    x: f32,
    y: f32,
    z: f32,
    flags: i32,
    obj: u32,
    extra: i32,
) -> i32 {
    if app_ptr == 0 {
        return 0;
    }
    let intern = unsafe { CClientExoApp::new(app_ptr).internal() };
    if intern.is_null() {
        return 0;
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::WalkPlayerToPointFn>(&WALK_ORIG) } {
        unsafe { orig(intern.ptr, x, y, z, flags, obj, extra) }
    } else {
        unsafe { intern.walk_player_to_point(x, y, z, flags, obj, extra) }.unwrap_or(0)
    }
}

fn hide_player(verdict: i32, obj: *mut isize) -> i32 {
    if !action_held() || verdict == 0 || obj.is_null() {
        return verdict;
    }
    let hit = unsafe { *obj };
    if hit == 0 || hit != player_creature() {
        return verdict;
    }
    unsafe { *obj = 0 };
    STATE.lock().self_hidden += 1;
    0
}

unsafe extern "C" fn on_pick_hostile(
    app_ptr: isize,
    obj: *mut isize,
    point: isize,
    p3: *mut i32,
    p4: i32,
) -> i32 {
    let mut v = 0i32;
    if unsafe { override_pick(obj, point, &mut v) } {
        return v;
    }
    let r = if let Some(orig) =
        unsafe { read_slot::<fns::FeedbackHitCheckHostileFn>(&PICK_HOSTILE_ORIG) }
    {
        unsafe { orig(app_ptr, obj, point, p3, p4) }
    } else {
        0
    };
    hide_player(r, obj)
}

unsafe extern "C" fn on_pick_non_hostile(
    app_ptr: isize,
    obj: *mut isize,
    point: isize,
    p3: *mut i32,
    p4: i32,
) -> i32 {
    let mut v = 0i32;
    if unsafe { override_pick(obj, point, &mut v) } {
        return v;
    }
    let r = if let Some(orig) =
        unsafe { read_slot::<fns::FeedbackHitCheckNonHostileFn>(&PICK_NON_HOSTILE_ORIG) }
    {
        unsafe { orig(app_ptr, obj, point, p3, p4) }
    } else {
        0
    };
    hide_player(r, obj)
}

// ---- AimAssist + TargetFire + ActionFeedback ------------------------------------------------

#[inline]
pub fn cursor_id() -> i32 {
    if !CURSOR_READY.load(Ordering::Acquire) {
        return 0;
    }
    let a = app();
    if a == 0 {
        return 0;
    }
    let intern = unsafe { CClientExoApp::new(a).internal() };
    if intern.is_null() {
        return 0;
    }
    let mgr = unsafe { intern.cursor_manager() };
    if mgr.is_null() {
        0
    } else {
        unsafe { mgr.current_cursor() }
    }
}

#[inline]
unsafe fn allowed_pairs<'a>(self_ptr: isize) -> &'a [i32] {
    if self_ptr == 0 {
        return &[];
    }
    let at = CActionTarget::new(self_ptr);
    let n = unsafe { at.allowed_count() };
    let a = unsafe { at.allowed() as *const i32 };
    if a.is_null() || n <= 0 {
        return &[];
    }
    unsafe { core::slice::from_raw_parts(a, (n as usize) * 2) }
}

#[inline]
fn pairs_take_object(pairs: &[i32]) -> bool {
    pairs.chunks_exact(2).any(|p| p[0] != GROUND_TARGET_TYPE)
}

#[inline]
fn pairs_allow_ground(pairs: &[i32]) -> bool {
    pairs.chunks_exact(2).any(|p| p[0] == GROUND_TARGET_TYPE)
}

#[inline]
fn pairs_accept_type(pairs: &[i32], obj_type: i32) -> bool {
    pairs.chunks_exact(2).any(|p| p[0] == obj_type)
}

#[inline]
fn pairs_have_magic_cursor(pairs: &[i32]) -> bool {
    pairs.chunks_exact(2).any(|p| p[1] == CURSOR_MAGIC)
}

/// Identifies `CGuiItemActionTarget::InitializeActionTargetHealersKit` by its unique allowed-pair
/// signature: both `(GROUND_TARGET_TYPE, CURSOR_HEAL)` and `(TYPE_CREATURE, CURSOR_HEAL)`.
/// DM Heal only registers `(TYPE_CREATURE, CURSOR_HEAL)` and is excluded.
#[inline]
fn pairs_are_healers_kit(pairs: &[i32]) -> bool {
    let mut has_ground_heal = false;
    let mut has_creature_heal = false;
    for p in pairs.chunks_exact(2) {
        if p[1] == CURSOR_HEAL {
            if p[0] == GROUND_TARGET_TYPE {
                has_ground_heal = true;
            } else if p[0] == TYPE_CREATURE as i32 {
                has_creature_heal = true;
            }
        }
    }
    has_ground_heal && has_creature_heal
}

#[inline]
pub fn takes_an_object(self_ptr: isize) -> bool {
    pairs_take_object(unsafe { allowed_pairs(self_ptr) })
}

#[inline]
pub fn allows_ground(self_ptr: isize) -> bool {
    pairs_allow_ground(unsafe { allowed_pairs(self_ptr) })
}

#[inline]
fn accepts_target_type(self_ptr: isize, obj_type: i32) -> bool {
    pairs_accept_type(unsafe { allowed_pairs(self_ptr) }, obj_type)
}

#[inline]
fn has_magic_cursor(self_ptr: isize) -> bool {
    pairs_have_magic_cursor(unsafe { allowed_pairs(self_ptr) })
}

#[inline]
fn is_healers_kit(self_ptr: isize) -> bool {
    pairs_are_healers_kit(unsafe { allowed_pairs(self_ptr) })
}

fn lookup_spell_meta(spell_id: i32) -> Option<(u16, bool)> {
    if !SPELL_META_READY.load(Ordering::Acquire) || spell_id < 0 {
        return None;
    }
    let rules_sym = crate::engine::symbols::resolve_sym(SymId::Rules);
    if rules_sym <= 0 {
        return None;
    }
    let rules = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(rules_sym as usize))
    };
    if rules == 0 {
        return None;
    }
    let array = unsafe { CNWRules::new(rules).spell_array() };
    if array.is_null() {
        return None;
    }
    let count = unsafe { array.count() };
    if spell_id >= count {
        return None;
    }
    let spells = unsafe { array.spells() };
    if spells.is_null() {
        return None;
    }
    let spell = spells.at(spell_id as isize);
    let target_type = unsafe { spell.target_type() };
    let hostile = unsafe { spell.hostile_setting() != 0 };
    Some((target_type, hostile))
}

fn has_valid_hovered_target(
    self_ptr: isize,
    spell_meta: Option<(u16, bool)>,
    healers_kit: bool,
) -> bool {
    let hovered = hovered_oid();
    if hovered == 0 || hovered == OBJECT_INVALID {
        return false;
    }
    let a = app();
    if a == 0 {
        return false;
    }
    let Some(go) = (unsafe { CClientExoApp::new(a).get_game_object(hovered) }) else {
        return false;
    };
    if go.is_null() {
        return false;
    }
    let obj = unsafe { go.as_nwc_object() };
    if obj.is_null() {
        return false;
    }
    let obj_type = unsafe { obj.r#type() };
    if healers_kit {
        return obj_type == TYPE_CREATURE;
    }
    if !accepts_target_type(self_ptr, obj_type as i32) {
        return false;
    }
    if obj_type == TYPE_CREATURE {
        if let Some((target_type, _)) = spell_meta {
            if (target_type & TARGET_BIT_CREATURE) == 0 {
                return false;
            }
        }
    }
    true
}

#[inline]
fn hovered_oid() -> u32 {
    let cre = player_creature();
    if cre == 0 {
        OBJECT_INVALID
    } else {
        unsafe { CNWCCreature::new(cre).hovered_oid() }
    }
}

#[inline]
pub fn aim_assist_resolve(self_ptr: isize) {
    STATE.lock().fires += 1;
    if let Some(lmouse) = fns::action_target_l_mouse_down() {
        unsafe { lmouse(self_ptr) };
    }
}

/// Resolves a cursor-targeted mode (e.g. TabTarget preview release): fires at the cursor, or
/// falls back to self in Action Camera when no valid target is hovered on a self-castable heal/buff.
pub fn resolve_cursor_or_self(self_ptr: isize) {
    if action_held()
        && self_ptr != 0
        && ACTIVE_SELF_CAST_MODE.load(Ordering::Acquire) == self_ptr
    {
        let healers_kit = is_healers_kit(self_ptr);
        if !has_valid_hovered_target(self_ptr, None, healers_kit) {
            let player = player_creature();
            if player != 0 && target_fire_ready() {
                ACTIVE_SELF_CAST_MODE.store(0, Ordering::Release);
                let _ = target_fire(self_ptr, player);
                return;
            }
        }
    }
    aim_assist_resolve(self_ptr);
}

#[inline]
fn clear_assist() {
    ASSIST_TARGET.store(0, Ordering::Release);
    ASSIST_POINT.store(NO_POINT, Ordering::Release);
}

unsafe extern "C" fn on_aim_assist_tick(_ctx: usize) {
    let m = mode();
    let px = mode_assist_px(m);
    if !ASSIST_READY.load(Ordering::Acquire) || !action_held() || !mode_assist(m) || px <= 0 {
        clear_assist();
        return;
    }
    let mod_ptr = module();
    let app_ptr = app();
    if mod_ptr == 0 || app_ptr == 0 {
        clear_assist();
        return;
    }
    let mv = CNWCModule::new(mod_ptr);
    let cam_ptr = unsafe { mv.camera().ptr };
    let area = unsafe { mv.current_area() };
    let intern = unsafe { CClientExoApp::new(app_ptr).internal() };
    if cam_ptr == 0 || area.is_null() || intern.is_null() {
        clear_assist();
        return;
    }
    let (cx, cy) = centre();
    let Some((proj, _, _)) = read_camera_projector(cam_ptr) else {
        clear_assist();
        return;
    };
    let n = unsafe { CNWCArea::new(area.ptr).object_count() };
    let ids = unsafe { CNWCArea::new(area.ptr).object_ids() as *const u32 };
    if n <= 0 || ids.is_null() {
        clear_assist();
        return;
    }
    let player_id = unsafe { intern.player_creature_id() };
    let radius2 = (px as f32) * (px as f32);
    let mut best = f32::MAX;
    let mut best_point = NO_POINT;
    let mut best_id = 0u32;
    let app_view = CClientExoApp::new(app_ptr);

    for i in 0..(n as usize) {
        let id = unsafe { *ids.add(i) };
        if id == player_id || id == OBJECT_INVALID {
            continue;
        }
        let Some(go) = (unsafe { app_view.get_game_object(id) }) else {
            continue;
        };
        if go.is_null() {
            continue;
        }
        let obj = unsafe { go.as_nwc_object() };
        if obj.is_null() || unsafe { obj.visible() == 0 } {
            continue;
        }
        let ty = unsafe { obj.r#type() };
        let lift = match ty {
            TYPE_CREATURE => CREATURE_LIFT,
            TYPE_PLACEABLE => PLACEABLE_LIFT,
            TYPE_DOOR => DOOR_LIFT,
            _ => continue,
        };
        let hil = if ty != TYPE_PLACEABLE {
            obj
        } else {
            unsafe { CGameObject_placeable(obj.ptr) }
        };
        if hil.is_null() || unsafe { hil.highlightable() == 0 } {
            continue;
        }
        let w = unsafe { obj.position() };
        let Some(([sx, sy], ez)) = proj.screen([w.x, w.y, w.z + lift]) else {
            continue;
        };
        let dx = sx - cx as f32;
        let dy = sy - cy as f32;
        let d2 = dx * dx + dy * dy;
        if d2 >= radius2 {
            continue;
        }
        let score = sqrt_f32(d2) + ez * ASSIST_DEPTH_PX_PER_M;
        if score >= best {
            continue;
        }
        best = score;
        best_id = id;
        best_point = (((sx as i32) as i64) << 32) | ((sy as i32 as u32) as i64);
    }

    ASSIST_TARGET.store(best_id, Ordering::Release);
    ASSIST_POINT.store(best_point, Ordering::Release);
    let mut s = STATE.lock();
    s.scanned = n;
    if best_id != 0 {
        s.hits += 1;
    }
}

#[allow(non_snake_case)]
#[inline]
unsafe fn CGameObject_placeable(obj_ptr: isize) -> CNWCObject {
    unsafe { crate::engine::engine_gen::views::CGameObject::new(obj_ptr).as_nwc_placeable() }
}

unsafe extern "C" fn on_update_spell_targeting_static_data(
    width: f32,
    height: f32,
    flags: i32,
    spell_id: i32,
    feat_id: i32,
) {
    PENDING_SPELL_ID.store(spell_id, Ordering::Release);
    if let Some(orig) =
        unsafe { read_trampoline::<fns::UpdateSpellTargetingStaticDataFn>(&SPELL_TARGET_ORIG) }
    {
        unsafe { orig(width, height, flags, spell_id, feat_id) };
    }
}

unsafe extern "C" fn on_activate_target_mode(self_ptr: isize) {
    if let Some(orig) = unsafe { read_trampoline::<fns::ActivateTargetModeFn>(&ACTIVATE_ORIG) } {
        unsafe { orig(self_ptr) };
    }
    let pending_spell = PENDING_SPELL_ID.swap(-1, Ordering::AcqRel);
    if !ASSIST_READY.load(Ordering::Acquire) || self_ptr == 0 {
        ACTIVE_SELF_CAST_MODE.store(0, Ordering::Release);
        return;
    }
    let spell_meta = if pending_spell >= 0 && has_magic_cursor(self_ptr) {
        lookup_spell_meta(pending_spell)
    } else {
        None
    };
    let healers_kit = is_healers_kit(self_ptr);
    let takes_obj = takes_an_object(self_ptr);
    let allows_gnd = allows_ground(self_ptr);
    let (has_spell, spell_tt, spell_hostile) = match spell_meta {
        Some((tt, h)) => (true, tt, h),
        None => (false, 0, false),
    };
    let self_eligible = decide_action_target_activate(
        takes_obj,
        allows_gnd,
        false,
        has_spell,
        spell_tt,
        spell_hostile,
        healers_kit,
        true,
    ) == ACTION_TARGET_FIRE_SELF;
    ACTIVE_SELF_CAST_MODE.store(if self_eligible { self_ptr } else { 0 }, Ordering::Release);
    if tab_target::on_activate(self_ptr) {
        return;
    }
    let m = mode();
    if !mode_auto_target(m) || !action_held() {
        return;
    }
    let valid_hover = has_valid_hovered_target(self_ptr, spell_meta, healers_kit);
    let player = player_creature();
    match decide_action_target_activate(
        takes_obj,
        allows_gnd,
        valid_hover,
        has_spell,
        spell_tt,
        spell_hostile,
        healers_kit,
        player != 0 && target_fire_ready(),
    ) {
        ACTION_TARGET_FIRE_HOVERED => aim_assist_resolve(self_ptr),
        ACTION_TARGET_FIRE_SELF => {
            ACTIVE_SELF_CAST_MODE.store(0, Ordering::Release);
            let _ = target_fire(self_ptr, player);
        }
        _ => {}
    }
}

#[inline]
fn covered_pick(out_obj: &mut isize) -> bool {
    *out_obj = 0;
    if !GRADING.load(Ordering::Acquire) {
        return false;
    }
    let Some(cb) = (unsafe { read_trampoline::<CoverPickCb>(&COVER_CB) }) else {
        return false;
    };
    unsafe { cb(out_obj as *mut isize) != 0 }
}

pub unsafe fn override_pick(obj: *mut isize, point: isize, out_verdict: &mut i32) -> bool {
    *out_verdict = 0;
    let at = TARGET_FIRE_AT.load(Ordering::Acquire);
    let mut covered_obj = 0isize;
    if at == 0 && covered_pick(&mut covered_obj) {
        if !obj.is_null() {
            unsafe { *obj = covered_obj };
        }
        *out_verdict = if covered_obj != 0 { PICK_OBJECT } else { 0 };
        return true;
    }
    if at == 0 {
        return false;
    }
    if !obj.is_null() {
        unsafe { *obj = at };
    }
    if point != 0 {
        let w = unsafe { CNWCObject::new(at).position() };
        let p = point as *mut f32;
        unsafe {
            *p = w.x;
            *p.add(1) = w.y;
            *p.add(2) = w.z;
        }
    }
    *out_verdict = PICK_OBJECT;
    true
}

pub fn target_fire(mode_ptr: isize, obj_ptr: isize) -> bool {
    if !target_fire_ready() || mode_ptr == 0 || obj_ptr == 0 {
        return false;
    }
    TARGET_FIRE_AT.store(obj_ptr, Ordering::Release);
    aim_assist_resolve(mode_ptr);
    TARGET_FIRE_AT.store(0, Ordering::Release);
    true
}

unsafe extern "C" fn on_gui_hit_check(
    self_ptr: isize,
    x: i32,
    y: i32,
    fresh: i32,
    mask: i32,
) -> isize {
    let mut dummy = 0isize;
    if TARGET_FIRE_AT.load(Ordering::Acquire) != 0 || covered_pick(&mut dummy) {
        return 0;
    }
    if let Some(next) = unsafe { read_slot::<fns::GuiObjectHitCheckFn>(&GUI_HIT_NEXT) } {
        unsafe { next(self_ptr, x, y, fresh, mask) }
    } else {
        0
    }
}

unsafe extern "C" fn on_action_target_update(self_ptr: isize, dt: f32) -> i32 {
    GRADING.store(true, Ordering::Release);
    let r = if let Some(orig) =
        unsafe { read_trampoline::<fns::ActionTargetUpdateFn>(&ACTION_UPDATE_ORIG) }
    {
        unsafe { orig(self_ptr, dt) }
    } else {
        0
    };
    GRADING.store(false, Ordering::Release);
    r
}

fn latch_feedback(minor: u8, buf: *const u8, len: u32) {
    if minor == MINOR_CANCEL_ACTION {
        let mut s = STATE.lock();
        s.fb_at_ms = 0;
        s.fb_kind = 0;
        s.fb_target = 0;
        return;
    }
    if len < HEADER_BYTES {
        return;
    }
    let bytes = u32::from_le_bytes(unsafe {
        [*buf.add(3), *buf.add(4), *buf.add(5), *buf.add(6)]
    });
    if bytes < HEADER_BYTES || bytes > len {
        return;
    }
    let cast_flags = if (bytes as usize) > cx_core::camera::solve::CAST_SPELL_FLAGS_OFF {
        unsafe { *buf.add(cx_core::camera::solve::CAST_SPELL_FLAGS_OFF) }
    } else {
        0
    };
    let off = feedback_target_offset(minor, bytes, cast_flags);
    if off < 0 {
        return;
    }
    let oid = if off > 0 && (off as u32) + 4 <= bytes {
        let o = off as usize;
        u32::from_le_bytes(unsafe {
            [*buf.add(o), *buf.add(o + 1), *buf.add(o + 2), *buf.add(o + 3)]
        })
    } else {
        OBJECT_INVALID
    };
    let now = clock::monotonic_ms() as i64;
    let mut s = STATE.lock();
    s.fb_target = if oid == OBJECT_INVALID { 0 } else { oid };
    s.fb_kind = minor;
    s.fb_at_ms = now;
    s.fb_sent += 1;
}

unsafe extern "C" fn on_send_player_msg(
    self_ptr: isize,
    major: u8,
    minor: u8,
    buf: *mut u8,
    len: u32,
) -> i32 {
    if !buf.is_null() && is_feedback_major(major) {
        latch_feedback(minor, buf, len);
    }
    if let Some(next) = unsafe { read_slot::<fns::SendPlayerToServerMessageFn>(&SEND_MSG_NEXT) } {
        unsafe { next(self_ptr, major, minor, buf, len) }
    } else {
        0
    }
}

pub fn sample_feedback() -> ActionFeedbackSample {
    let ready = FEEDBACK_READY.load(Ordering::Acquire);
    let enabled = mode_feedback(mode());
    if !ready || !enabled {
        return ActionFeedbackSample {
            ready: u8::from(ready),
            enabled: u8::from(enabled),
            ..Default::default()
        };
    }
    let gui = game_gate::in_game_gui() as isize;
    let queued = if gui == 0 {
        0
    } else {
        let panel = unsafe { CGuiInGame::new(gui).action_queue_panel() };
        if panel.is_null() {
            0
        } else {
            let has_cur = unsafe { panel.current() != 0 };
            let n = unsafe { panel.queued_count() };
            feedback_pending_count(true, has_cur, n)
        }
    };
    let cre = player_creature();
    let attacking = cre != 0 && unsafe { CNWCCreature::new(cre).ai_state() == AI_STATE_ATTACKING };
    let ai_target = if attacking {
        unsafe { CNWCCreature::new(cre).ai_target() }
    } else {
        0
    };
    let now = clock::monotonic_ms() as i64;
    let at_ms = {
        let mut s = STATE.lock();
        s.fb_queued = queued;
        s.fb_attacking = attacking;
        s.fb_ai_target = ai_target;
        s.fb_at_ms
    };
    ActionFeedbackSample {
        ready: 1,
        enabled: 1,
        attacking: u8::from(attacking),
        queued,
        ai_target,
        at_ms,
        now_ms: now,
    }
}

pub fn report_stats() -> MouseLookReportStats {
    let m = mode();
    let now = clock::monotonic_ms() as i64;
    let s = STATE.lock();
    MouseLookReportStats {
        drag_state: s.state as u8,
        action: u8::from(action_held()),
        crosshair_visible: u8::from(crosshair_visible()),
        action_allowed: u8::from(mode_action_allowed(m)),
        mouselook_on: u8::from(mode_mouse_look(m)),
        right_drag: u8::from(mode_right_drag(m)),
        invert: u8::from(mode_invert(m)),
        assist_ready: u8::from(aim_assist_ready()),
        assist_on: u8::from(mode_assist(m)),
        auto_target: u8::from(mode_auto_target(m)),
        feedback_ready: u8::from(FEEDBACK_READY.load(Ordering::Acquire)),
        feedback_on: u8::from(mode_feedback(m)),
        fb_attacking: u8::from(s.fb_attacking),
        free_why: s.auto_free.reasons,
        sens: mode_sens(m),
        threshold: mode_threshold(m),
        assist_px: mode_assist_px(m),
        looks: s.looks,
        clicks: s.clicks,
        actions: s.actions,
        walks_refused: s.walks_refused,
        self_hidden: s.self_hidden,
        hits: s.hits,
        scanned: s.scanned,
        fires: s.fires,
        fb_sent: s.fb_sent,
        fb_kind: s.fb_kind,
        fb_target: s.fb_target,
        fb_age_ms: if s.fb_at_ms == 0 { -1 } else { now.saturating_sub(s.fb_at_ms) },
        fb_queued: s.fb_queued,
        fb_ai_target: s.fb_ai_target,
    }
}

pub fn init(ctx: &mut HostContext<'_>) -> bool {
    // Chain SDL_ShowCursor and CGuiMan::RefreshMouseModel even if camera hooks stand down.
    pointer_capture::init(ctx);
    if !ctx.builds.require_classes(&["CGuiMan"]) {
        return false;
    }
    if !crate::services::require_syms(
        ctx,
        &[
            SymId::WinMessageHandler,
            SymId::TurnCamera,
            SymId::TiltCamera,
            SymId::SdlSetRelativeMouseMode,
            SymId::SdlWarpMouseInWindow,
            SymId::SdlShowCursor,
            SymId::SdlGetKeyboardFocus,
            SymId::SdlSetWindowGrab,
            SymId::SdlGetWindowGrab,
            SymId::SdlGetWindowSize,
            SymId::GuiMan,
            SymId::GuiObjectHitCheck,
            SymId::GetModule,
            SymId::AppManager,
        ],
        "MouseLook",
    ) {
        return false;
    }

    // Walk / pick hooks
    if crate::services::require_syms(
        ctx,
        &[
            SymId::WalkPlayerToPoint,
            SymId::FeedbackHitCheckHostile,
            SymId::FeedbackHitCheckNonHostile,
        ],
        "MouseLook.action",
    ) {
        let w = ctx.hooks.install_sym(
            SymId::WalkPlayerToPoint,
            on_walk_player_to_point as *const () as usize as isize,
        );
        let ph = ctx.hooks.chain_sym(
            SymId::FeedbackHitCheckHostile,
            on_pick_hostile as *const () as usize as isize,
            CHAIN_PRIORITY_MID,
        );
        let pnh = ctx.hooks.chain_sym(
            SymId::FeedbackHitCheckNonHostile,
            on_pick_non_hostile as *const () as usize as isize,
            CHAIN_PRIORITY_MID,
        );
        WALK_ORIG.store(core::ptr::with_exposed_provenance_mut(w as usize), Ordering::Release);
        PICK_HOSTILE_ORIG.store(ph.cast::<c_void>(), Ordering::Release);
        PICK_NON_HOSTILE_ORIG.store(pnh.cast::<c_void>(), Ordering::Release);
        ctx.log.info(if w == 0 || ph.is_null() || pnh.is_null() {
            "MouseLook: action camera refusals partly unhooked (walk/pick install refused) -- click-to-move or self-pick may survive it"
        } else {
            "MouseLook: action camera hooks WalkPlayerToPoint + FeedbackHitCheck{Hostile,NonHostile}"
        });
    }

    if ctx.symbols.resolve(ctx.builds, SymId::SetDialogCamera) > 0 {
        let sdc = ctx.hooks.install_sym(
            SymId::SetDialogCamera,
            on_set_dialog_camera as *const () as usize as isize,
        );
        SET_DIALOG_CAM_ORIG.store(core::ptr::with_exposed_provenance_mut(sdc as usize), Ordering::Release);
        ctx.log.info(if sdc != 0 {
            "MouseLook: hooked CNWCModule::SetDialogCamera -- action camera stays in player control during dialogue"
        } else {
            "MouseLook: CNWCModule::SetDialogCamera install refused -- dialogue will still switch camera mode"
        });
    }

    // AimAssist + cursor read
    let cursor_ok = ctx.builds.require_classes(&[
        "CClientExoApp",
        "CClientExoAppInternal",
        "CCachedMouseCursorManager",
    ]) && ctx.symbols.resolve(ctx.builds, SymId::AppManager) > 0;
    CURSOR_READY.store(cursor_ok, Ordering::Release);

    if fns::get_game_object().is_some()
        && ctx.builds.require_classes(&[
            "CNWCObject",
            "CNWCArea",
            "CNWCCreature",
            "CGameObject",
            "CClientExoAppInternal",
            "CCachedMouseCursorManager",
            "CActionTarget",
            "Camera",
            "CNWCModule",
            "CClientExoApp",
        ])
        && crate::services::require_syms(
            ctx,
            &[
                SymId::ActivateTargetMode,
                SymId::ActionTargetLMouseDown,
                SymId::GetGameObject,
                SymId::GetModule,
                SymId::AppManager,
            ],
            "MouseLook.assist",
        )
    {
        let act = ctx.hooks.install_sym(
            SymId::ActivateTargetMode,
            on_activate_target_mode as *const () as usize as isize,
        );
        ACTIVATE_ORIG.store(core::ptr::with_exposed_provenance_mut(act as usize), Ordering::Release);
        let ok = act != 0 && fns::action_target_l_mouse_down().is_some();
        ASSIST_READY.store(ok, Ordering::Release);
        if ok {
            let _ = ctx.frames.register_native(
                PHASE_POST_PRESENT,
                60,
                on_aim_assist_tick,
                0,
                "AimAssist",
            );
            ctx.log.info("MouseLook.assist: aim assist ticking per frame; auto-target hooks CActionTarget::ActivateTargetMode");
            let spell_meta_ok = ctx
                .builds
                .require_classes(&["CNWRules", "CNWSpellArray", "CNWSpell"])
                && ctx.symbols.resolve(ctx.builds, SymId::Rules) > 0
                && ctx
                    .symbols
                    .resolve(ctx.builds, SymId::UpdateSpellTargetingStaticData)
                    > 0;
            if spell_meta_ok {
                let st = ctx.hooks.install_sym(
                    SymId::UpdateSpellTargetingStaticData,
                    on_update_spell_targeting_static_data as *const () as usize as isize,
                );
                SPELL_TARGET_ORIG.store(
                    core::ptr::with_exposed_provenance_mut(st as usize),
                    Ordering::Release,
                );
                SPELL_META_READY.store(st != 0, Ordering::Release);
                ctx.log.info(if st != 0 {
                    "MouseLook.assist: hooked SpellTargeting::UpdateSpellTargetingStaticData -- friendly heals/buffs self-cast with no target"
                } else {
                    "MouseLook.assist: UpdateSpellTargetingStaticData install refused -- spell self-cast fallback inactive"
                });
            } else {
                SPELL_META_READY.store(false, Ordering::Release);
            }
        } else {
            ctx.log.info("MouseLook.assist: standing down (ActivateTargetMode install refused)");
        }
    }

    // TargetFire
    if aim_assist_ready() && picks_hooked() {
        let gui_hit = ctx.hooks.chain_sym(
            SymId::GuiObjectHitCheck,
            on_gui_hit_check as *const () as usize as isize,
            CHAIN_PRIORITY_MID,
        );
        GUI_HIT_NEXT.store(gui_hit.cast::<c_void>(), Ordering::Release);
        TARGET_FIRE_READY.store(!gui_hit.is_null(), Ordering::Release);
        if !gui_hit.is_null() && ctx.symbols.resolve(ctx.builds, SymId::ActionTargetUpdate) > 0 {
            let upd = ctx.hooks.install_sym(
                SymId::ActionTargetUpdate,
                on_action_target_update as *const () as usize as isize,
            );
            ACTION_UPDATE_ORIG.store(core::ptr::with_exposed_provenance_mut(upd as usize), Ordering::Release);
        } else if gui_hit.is_null() {
            ctx.log.info("TargetFire: standing down (GuiObjectHitCheck chain refused)");
        }
    } else {
        ctx.log.info("TargetFire: standing down (target-mode or pick hooks are not up)");
    }

    // ActionFeedback
    if ctx
        .builds
        .require_classes(&["CGuiInGame", "CPanelActionQueue", "CNWCCreature"])
        && crate::services::require_syms(ctx, &[SymId::SendPlayerToServerMessage], "MouseLook.feedback")
    {
        let sm = ctx.hooks.chain_sym(
            SymId::SendPlayerToServerMessage,
            on_send_player_msg as *const () as usize as isize,
            CHAIN_PRIORITY_MID,
        );
        SEND_MSG_NEXT.store(sm.cast::<c_void>(), Ordering::Release);
        FEEDBACK_READY.store(!sm.is_null(), Ordering::Release);
        ctx.log.info(if !sm.is_null() {
            "MouseLook.feedback: chained CNWCMessage::SendPlayerToServerMessage; crosshair answers the action queue"
        } else {
            "MouseLook.feedback: standing down (SendPlayerToServerMessage chain refused)"
        });
    }

    let next = ctx.hooks.chain_sym(
        SymId::WinMessageHandler,
        on_win_message as *const () as usize as isize,
        CHAIN_PRIORITY_WIN,
    );
    NEXT_WIN_MSG.store(next.cast::<c_void>(), Ordering::Release);
    if next.is_null() {
        ctx.log.info("MouseLook: standing down (WinMessageHandler chain refused)");
        return false;
    }
    let _ = ctx.frames.register_native(
        PHASE_POST_PRESENT,
        61,
        on_hud_cursor_tick,
        0,
        "MouseLook.hudCursor",
    );
    true
}

// ---- Test helpers for SelfChecks ------------------------------------------------------------

pub fn test_swap_next_win(new_slot: *mut isize) -> *mut isize {
    NEXT_WIN_MSG.swap(new_slot.cast::<c_void>(), Ordering::AcqRel).cast::<isize>()
}

pub fn test_swap_walk_orig(new_fn: usize) -> usize {
    let p = core::ptr::with_exposed_provenance_mut(new_fn);
    WALK_ORIG.swap(p, Ordering::AcqRel) as usize
}

pub fn test_set_action_state(action: bool, crosshair: bool, drag_state: u8, walks_refused: i32) {
    ACTION_HELD.store(action, Ordering::Release);
    CROSSHAIR_VISIBLE.store(crosshair, Ordering::Release);
    let mut s = STATE.lock();
    s.state = match drag_state {
        1 => DragState::Pending,
        2 => DragState::Looking,
        _ => DragState::Idle,
    };
    s.walks_refused = walks_refused;
}

pub fn test_get_action_state() -> (bool, bool, u8, i32) {
    let s = STATE.lock();
    (
        action_held(),
        crosshair_visible(),
        s.state as u8,
        s.walks_refused,
    )
}

pub fn test_set_target_fire_state(grading: bool, at: isize) {
    GRADING.store(grading, Ordering::Release);
    TARGET_FIRE_AT.store(at, Ordering::Release);
}

pub fn test_get_target_fire_state() -> (bool, isize, usize) {
    (
        GRADING.load(Ordering::Acquire),
        TARGET_FIRE_AT.load(Ordering::Acquire),
        COVER_CB.load(Ordering::Acquire) as usize,
    )
}

pub fn reset_for_test() {
    *STATE.lock() = MouseLookState::new();
    ACTION_HELD.store(false, Ordering::Release);
    CROSSHAIR_VISIBLE.store(false, Ordering::Release);
    ASSIST_READY.store(false, Ordering::Release);
    SPELL_META_READY.store(false, Ordering::Release);
    CURSOR_READY.store(false, Ordering::Release);
    TARGET_FIRE_READY.store(false, Ordering::Release);
    FEEDBACK_READY.store(false, Ordering::Release);
    GRADING.store(false, Ordering::Release);
    TARGET_FIRE_AT.store(0, Ordering::Release);
    PENDING_SPELL_ID.store(-1, Ordering::Release);
    ACTIVE_SELF_CAST_MODE.store(0, Ordering::Release);
    ASSIST_TARGET.store(0, Ordering::Release);
    ASSIST_POINT.store(NO_POINT, Ordering::Release);
    NEXT_WIN_MSG.store(core::ptr::null_mut(), Ordering::Release);
    WALK_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    PICK_HOSTILE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    PICK_NON_HOSTILE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    ACTIVATE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    SPELL_TARGET_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    GUI_HIT_NEXT.store(core::ptr::null_mut(), Ordering::Release);
    ACTION_UPDATE_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    SEND_MSG_NEXT.store(core::ptr::null_mut(), Ordering::Release);
    SET_DIALOG_CAM_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    COVER_CB.store(core::ptr::null_mut(), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    static SEEN: SpinMutex<Vec<(u32, i32, i32)>> = SpinMutex::new(Vec::new());

    unsafe extern "C" fn record_win_message(ev: isize) -> i32 {
        let raw = SdlRawEvent::new(ev);
        SEEN.lock().push(unsafe { (raw.ev_type(), raw.mouse_x(), raw.mouse_y()) });
        1
    }

    fn send_middle(ty: u32, stamp: u32, x: i32, y: i32) {
        let mut buf = [0u8; SDL_EVENT_SIZE];
        buf[0x00..0x04].copy_from_slice(&ty.to_ne_bytes());
        buf[0x04..0x08].copy_from_slice(&stamp.to_ne_bytes());
        if ty != SDL_MOUSEMOTION {
            buf[0x10] = SDL_BUTTON_MIDDLE;
        }
        let raw = SdlRawEvent::new(buf.as_mut_ptr() as isize);
        unsafe {
            raw.set_x(x);
            raw.set_y(y);
            on_win_message(raw.ptr);
        }
    }

    #[test]
    fn a_press_in_the_same_pump_as_a_release_drags_from_where_the_pointer_was_put_back() {
        let _guard = pointer_capture::tests::TEST_LOCK.lock();
        reset_for_test();
        pointer_capture::reset_for_test();
        crate::services::camera::service::set_mode_for_test(0);
        let mut slot = record_win_message as *const () as usize as isize;
        NEXT_WIN_MSG.store((&raw mut slot).cast::<c_void>(), Ordering::Release);
        SEEN.lock().clear();

        send_middle(SDL_MOUSEBUTTONDOWN, 1000, 600, 500);
        send_middle(SDL_MOUSEMOTION, 1100, 1200, 505);
        // One pump: SDL's own position is still where the hidden pointer went.
        send_middle(SDL_MOUSEBUTTONUP, 2000, 1200, 505);
        send_middle(SDL_MOUSEBUTTONDOWN, 2001, 1200, 505);
        let origin = {
            let s = STATE.lock();
            (s.state == DragState::Looking, s.origin_x, s.origin_y)
        };
        send_middle(SDL_MOUSEBUTTONUP, 2500, 650, 500);
        // A hand's re-press, later and elsewhere, is left alone.
        send_middle(SDL_MOUSEBUTTONDOWN, 2600, 700, 520);
        send_middle(SDL_MOUSEBUTTONUP, 2700, 700, 520);
        let seen = core::mem::take(&mut *SEEN.lock());

        crate::services::camera::service::set_mode_for_test(-1);
        reset_for_test();
        pointer_capture::reset_for_test();

        assert_eq!(origin, (true, 600, 500));
        let (down, up) = (SDL_MOUSEBUTTONDOWN, SDL_MOUSEBUTTONUP);
        assert_eq!(
            seen,
            [
                (down, 600, 500), (up, 600, 500), // the drag's motion is swallowed
                (down, 600, 500), (up, 600, 500),
                (down, 700, 520), (up, 700, 520),
            ]
        );
    }

    #[test]
    fn action_gate_stays_open_with_hud_hidden_and_yields_to_menus_or_cutscenes() {
        // Normal gameplay (HUD visible).
        assert!(action_gate_open_for(true, true, true, false, false, false, false, true));
        // HUD toggled off via H: in_game is false, in_world stays true -> action camera stays active.
        assert!(action_gate_open_for(true, false, true, false, false, false, false, true));
        // Off-device tests setting only in_game=true continue to pass.
        assert!(action_gate_open_for(true, true, false, false, false, false, false, true));

        // Main menu / loading screen (neither in_game nor in_world).
        assert!(!action_gate_open_for(true, false, false, false, false, false, false, true));
        // ESC / Options menu (top-level or sub-panel): in_world=false.
        assert!(!action_gate_open_for(true, false, false, true, false, false, false, true));
        assert!(!action_gate_open_for(true, false, true, true, false, false, false, true));
        // Free camera active.
        assert!(!action_gate_open_for(true, false, true, false, false, true, false, true));
        // Cutscene active.
        assert!(!action_gate_open_for(true, false, true, false, false, false, true, true));
        // Camera gate up (dialog / cutscene / server lock / etc.).
        assert!(!action_gate_open_for(true, false, true, false, true, false, false, true));
        // Chat typing or CX modal UI owns keyboard / suppresses chords.
        assert!(!action_gate_open_for(true, false, true, false, false, false, false, false));
        // Action camera disabled for the current mode.
        assert!(!action_gate_open_for(false, false, true, false, false, false, false, true));
    }

    #[test]
    fn hud_cursor_hidden_requires_knob_hidden_hud_and_clear_gates() {
        // Both toggles off: never hides cursor.
        assert!(!hud_cursor_hidden_for(false, false, true, false, true, false, false, false, true, true));

        // Default (actioncam=on, ui=off): hides in Action Camera, stays visible outside Action Camera.
        assert!(hud_cursor_hidden_for(true, false, true, false, true, false, false, false, true, true));
        assert!(!hud_cursor_hidden_for(true, false, false, false, true, false, false, false, true, true));

        // Global toggle on (ui.hidehudcursor=on): hides even outside Action Camera.
        assert!(hud_cursor_hidden_for(false, true, false, false, true, false, false, false, true, true));
        assert!(hud_cursor_hidden_for(true, true, false, false, true, false, false, false, true, true));

        // HUD visible: does not hide.
        assert!(!hud_cursor_hidden_for(true, true, true, true, true, false, false, false, true, true));
        // Main menu / loading screen: does not hide.
        assert!(!hud_cursor_hidden_for(true, true, true, false, false, false, false, false, true, true));
        // Off-device tests with only in_game=true: does not hide.
        assert!(!hud_cursor_hidden_for(true, true, true, true, false, false, false, false, true, true));
        // ESC / Options menu open: cursor must be visible.
        assert!(!hud_cursor_hidden_for(true, true, true, false, true, true, false, false, true, true));
        // Cutscene active: leave cutscene cursor alone.
        assert!(!hud_cursor_hidden_for(true, true, true, false, true, false, true, false, true, true));
        // Native dialog open: cursor must be visible.
        assert!(!hud_cursor_hidden_for(true, true, true, false, true, false, false, true, true, true));
        // CX modal / chat typing owns keyboard: cursor must be visible.
        assert!(!hud_cursor_hidden_for(true, true, true, false, true, false, false, false, false, true));
        // Window unfocused: cursor must not be held hidden.
        assert!(!hud_cursor_hidden_for(true, true, true, false, true, false, false, false, true, false));
    }

    #[test]
    fn dialog_camera_suppressed_only_when_entering_with_action_camera_allowed() {
        // Entering dialog camera (state=1) while action camera is allowed is suppressed.
        assert!(should_suppress_dialog_camera(1, true));
        // Leaving/clearing dialog camera (state=2, state=0) always passes through so active dialog cameras still clean up.
        assert!(!should_suppress_dialog_camera(2, true));
        assert!(!should_suppress_dialog_camera(0, true));
        // With action camera disabled, vanilla dialog camera runs untouched.
        assert!(!should_suppress_dialog_camera(1, false));
        assert!(!should_suppress_dialog_camera(2, false));
    }

    #[test]
    fn hud_crosshair_stays_hidden_in_dialog_while_os_cursor_releases_for_alt_clicks() {
        // HUD hidden during CX dialog (keyboard_free=false): crosshair stays hidden, OS cursor is NOT held hidden
        // so unlocking with Alt shows the cursor to click dialogue options.
        assert!(hud_crosshair_hidden_for(true, false, true, false, false, true));
        assert!(!hud_cursor_hidden_for(true, true, true, false, true, false, false, false, false, true));
        // HUD visible or knob off: crosshair is not hidden.
        assert!(!hud_crosshair_hidden_for(false, false, true, false, false, true));
        assert!(!hud_crosshair_hidden_for(true, true, true, false, false, true));
    }

    #[test]
    fn action_target_allowed_table_helpers_classify_magic_healers_kit_and_types() {
        // Healer's Kit: (2, 0x37), (5, 0x37), (10, 0x37), (9, 0x37)
        let kit_pairs: [i32; 8] = [2, CURSOR_HEAL, 5, CURSOR_HEAL, 10, CURSOR_HEAL, 9, CURSOR_HEAL];
        assert!(pairs_are_healers_kit(&kit_pairs));
        assert!(!pairs_have_magic_cursor(&kit_pairs));
        assert!(pairs_take_object(&kit_pairs));
        assert!(pairs_allow_ground(&kit_pairs));
        assert!(pairs_accept_type(&kit_pairs, TYPE_CREATURE as i32));

        // DM Heal: (5, 0x37) only -- must NOT be treated as a player healer's kit.
        let dm_heal_pairs: [i32; 2] = [5, CURSOR_HEAL];
        assert!(!pairs_are_healers_kit(&dm_heal_pairs));

        // Cure Light Wounds (0x2B): (5, 0x1d), (5, 0x1d), (6, 0x1d), (9, 0x1d) -- no Door (10), no Ground (2).
        let cure_pairs: [i32; 8] = [5, CURSOR_MAGIC, 5, CURSOR_MAGIC, 6, CURSOR_MAGIC, 9, CURSOR_MAGIC];
        assert!(pairs_have_magic_cursor(&cure_pairs));
        assert!(!pairs_are_healers_kit(&cure_pairs));
        assert!(pairs_take_object(&cure_pairs));
        assert!(!pairs_allow_ground(&cure_pairs));
        assert!(pairs_accept_type(&cure_pairs, TYPE_CREATURE as i32));
        assert!(!pairs_accept_type(&cure_pairs, TYPE_DOOR as i32));

        // Ground-only spell: (2, 0x1d)
        let ground_only: [i32; 2] = [2, CURSOR_MAGIC];
        assert!(!pairs_take_object(&ground_only));
        assert!(pairs_allow_ground(&ground_only));
        assert!(pairs_have_magic_cursor(&ground_only));

        // Pending spell id is consumed even when ActivateTargetMode exits early.
        PENDING_SPELL_ID.store(32, Ordering::Release);
        ASSIST_READY.store(false, Ordering::Release);
        unsafe { on_activate_target_mode(0) };
        assert_eq!(PENDING_SPELL_ID.load(Ordering::Acquire), -1);
        assert_eq!(ACTIVE_SELF_CAST_MODE.load(Ordering::Acquire), 0);
    }
}
