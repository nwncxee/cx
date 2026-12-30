//! Pure-Rust photo mode camera (the free camera, `managed/Services/Camera/PhotoModeService.cs`).
//!
//! Chains `WinMessageHandler` at priority 110, moves/rolls the detached camera with the
//! engine's own drive keys + Space/C/Z/X + right-drag look, enforces server/knob leash,
//! and cleanly welds back on exit or gate/combat interruption.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU8, Ordering};

use cx_core::alloy::sky::photo::animate::{DO_CAM_LENS, DO_REDO, DO_UNDO, DONE};
use cx_core::camera::drive::key_axes;
use cx_core::camera::film::{CamState, Glide};
use cx_core::camera::solve::{
    DRIVE_ACTION_COUNT, FLIGHT_DOWN, FLIGHT_KEY_COUNT, FLIGHT_ROLL_L, FLIGHT_ROLL_R, FLIGHT_UP,
    FREE_FAST_MUL, FREE_PITCH_CEIL, FREE_PITCH_FLOOR, FREE_ROLL_RATE, GATE_ACTIVE, GATE_COUNT,
    GATE_NAMES, GATE_NOT_WORLD_CAMERA, GATE_OFF, WHY_COMBAT, WHY_COUNT, WHY_DISABLED, WHY_GATE,
    WHY_LEASH, WHY_NAMES, WHY_NO_CREATURE, WHY_NONE, WHY_USER, free_cam_flight_key_step,
    free_cam_flight_slot, free_cam_yields_to_drive, leash_clamp, pose_roll_quat, quat_forward,
    quat_right, wrap_deg,
};
use cx_core::ui::modifiers::{KMOD_CTRL, KMOD_SHIFT};

use crate::engine::engine_gen::views::{
    CClientExoApp, CClientExoAppInternal, CGuiInGame, CNWCCreature, CNWCModule, CNWCObject,
};
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::knobs::{self, KnobRef};
use crate::platform::sdl::{
    SC_ESCAPE, SC_LSHIFT, SC_RSHIFT, SDL_BUTTON_LEFT, SDL_BUTTON_MIDDLE, SDL_BUTTON_RIGHT,
    SDL_KEYDOWN, SDL_KEYUP, SDL_MOUSEBUTTONDOWN, SDL_MOUSEBUTTONUP, SDL_MOUSEMOTION,
    SDL_MOUSEWHEEL, SDL_WINDOW_FOCUS_LOST, SDL_WINDOWEVENT, SdlRawEvent, engine_drive_scancodes,
    engine_gui_wants_press,
};
use crate::runtime::service::HostContext;
use crate::services::alloy::sky_engine;
use crate::services::camera::service::module;
use crate::services::camera::service::{CamSink, gate_name, mode_invert, mode_sens};
use crate::services::camera::bridge::{
    chat_wants_key, keyboard_free, notify_camera_cut, sync_free_cam_speed, ui_any_keyboard_owner, ui_hit_test,
};
use crate::services::{read_slot, read_trampoline, store_opt_fn};
use crate::services::ui::{pointer_capture, ui_input};
use crate::platform::sync::SpinMutex;

const REQUIRED_CLASSES: [&str; 6] = [
    "CNWCModule",
    "CNWCCreature",
    "CNWCObject",
    "CGuiInGame",
    "CClientExoApp",
    "CClientExoAppInternal",
];

const KEYMAP_CLASSES: [&str; 6] = [
    "CExoInput",
    "CExoInputInternal",
    "CExoInputDescLists",
    "CExoInputEventDesc",
    "CExoLinkedListInternal",
    "CExoLinkedListNode",
];

const PHASE_POST_PRESENT: usize = 2;
const FWD: usize = 0;
const BACK: usize = 1;
const TURN_L: usize = 2;
const TURN_R: usize = 3;
const STRAFE_L: usize = 4;
const STRAFE_R: usize = 5;

const TURN_PER_PX: f32 = -288.0;
const TILT_PER_PX: f32 = -121.5;

static FREE_ENABLED: KnobRef = KnobRef::new(b"photo.enabled");
static FREE_EXIT_ON_COMBAT: KnobRef = KnobRef::new(b"photo.exitoncombat");
static FREE_SPEED: KnobRef = KnobRef::new(b"photo.speed");
static FREE_LEASH: KnobRef = KnobRef::new(b"photo.leash");
static FREE_FOV: KnobRef = KnobRef::new(b"photo.fov");
static FREE_SENS: KnobRef = KnobRef::new(b"photo.sens");
static FREE_TURN: KnobRef = KnobRef::new(b"photo.turn");
static FREE_ROLL: KnobRef = KnobRef::new(b"photo.roll");
static FREE_SMOOTH: KnobRef = KnobRef::new(b"photo.smooth");
static FREE_HIDE_POINTER: KnobRef = KnobRef::new(b"photo.hidepointer");
static FREE_HIDE_HOVER: KnobRef = KnobRef::new(b"photo.hidehover");
static FREE_HIDE_MARKERS: KnobRef = KnobRef::new(b"photo.hidemarkers");
static FREE_WALK: KnobRef = KnobRef::new(b"photo.walk");
static FREE_POINT_GAP: KnobRef = KnobRef::new(b"photo.pointgap");
/// A path's step in one frame past which it is a cut, not a flight: metres, and degrees of yaw or pitch.
const CUT_METRES: f32 = 3.0;
const CUT_DEGREES: f32 = 30.0;

pub type NoticeCb = unsafe extern "C" fn(why: u8, leash_r: f32, server_max: f32, gate: u8);
/// The host's toggle: it calls [`toggle`] and shows the player the outcome.
pub type ToggleCb = unsafe extern "C" fn();

struct FreeCamState {
    armed: bool,
    keymap_ok: bool,
    we_hid_ui: bool,
    looking: bool,
    leashed: bool,
    up: bool,
    down: bool,
    roll_l: bool,
    roll_r: bool,
    fast: bool,
    ate: u8,
    pos: [f32; 3],
    yaw: f32,
    pitch: f32,
    roll: f32,
    fov: f32,
    fov_entry: f32,
    leash_r: f32,
    origin_x: i32,
    origin_y: i32,
    mx: i32,
    my: i32,
    entries: i32,
    leash_hits: i32,
    /// SDL keycode of `photo.togglekey`; 0 = unbound.
    toggle_code: i32,
    /// SDL keycodes of `photo.{up,down,rollleft,rollright}key`; 0 = unbound.
    flight_codes: [i32; FLIGHT_KEY_COUNT],
    /// SDL keycode of `photo.panelkey`, which hides and shows the photo mode toolset; 0 = unbound.
    panel_code: i32,
    /// SDL keycode of `photo.playkey`, which plays and pauses the sky animation, toolset hidden or not; 0 = unbound.
    play_code: i32,
    /// SDL keycode of `photo.pointkey`, which adds a point to the camera's path; 0 = unbound.
    point_code: i32,
    /// SDL keycode of `photo.replacekey`, which stores the moment in the timeline's key it stands on; 0 = unbound.
    replace_code: i32,
    /// The toolset is hidden (`photo.panelkey` or its own button): every entry starts it shown.
    panel_hidden: bool,
    /// Flying by hand comes to speed and to rest by `photo.smooth`.
    glide: Glide,
    /// The yaw and pitch shown: `yaw` and `pitch` are where the look is wanted.
    eye: [f32; 2],
    /// Where the character stood last frame.
    anchor: [f32; 3],
    /// The mouse turned the camera since the last frame.
    looked: bool,
    /// The server holds `photo.fov`: no path or slider moves it.
    fov_held: bool,
}

impl FreeCamState {
    const fn new() -> Self {
        Self {
            armed: false,
            keymap_ok: false,
            we_hid_ui: false,
            looking: false,
            leashed: false,
            up: false,
            down: false,
            roll_l: false,
            roll_r: false,
            fast: false,
            ate: 0,
            pos: [0.0; 3],
            yaw: 0.0,
            pitch: 0.0,
            roll: 0.0,
            fov: 0.0,
            fov_entry: 0.0,
            leash_r: 0.0,
            origin_x: 0,
            origin_y: 0,
            mx: 0,
            my: 0,
            entries: 0,
            leash_hits: 0,
            toggle_code: 0,
            flight_codes: [b' ' as i32, b'c' as i32, b'z' as i32, b'x' as i32],
            panel_code: b'\t' as i32,
            play_code: b'p' as i32,
            point_code: b'k' as i32,
            replace_code: b'r' as i32,
            panel_hidden: false,
            glide: Glide::new(),
            eye: [0.0; 2],
            anchor: [0.0; 3],
            looked: false,
            fov_held: false,
        }
    }

    #[inline]
    fn flight_held(&self, slot: usize) -> bool {
        match slot {
            FLIGHT_UP => self.up,
            FLIGHT_DOWN => self.down,
            FLIGHT_ROLL_L => self.roll_l,
            FLIGHT_ROLL_R => self.roll_r,
            _ => false,
        }
    }

    #[inline]
    fn set_flight_held(&mut self, slot: usize, held: bool) {
        match slot {
            FLIGHT_UP => self.up = held,
            FLIGHT_DOWN => self.down = held,
            FLIGHT_ROLL_L => self.roll_l = held,
            FLIGHT_ROLL_R => self.roll_r = held,
            _ => {}
        }
    }
}

static STATE: SpinMutex<FreeCamState> = SpinMutex::new(FreeCamState::new());
static ACTIVE: AtomicBool = AtomicBool::new(false);
static PENDING_WHY: AtomicU8 = AtomicU8::new(WHY_NONE);
static NEXT_WIN_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NOTICE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static TOGGLE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeCamStats {
    pub active: u8,
    pub leashed: u8,
    pub armed: u8,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub roll: f32,
    pub fov: f32,
    pub leash_r: f32,
    pub entries: i32,
    pub leash_hits: i32,
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FreeCamToggleResult {
    /// 0 = turned off, 1 = entered, 2 = refused.
    pub outcome: u8,
    /// Refusal code when `outcome == 2`:
    /// 0 = not armed, 1 = not live camera, 2 = camera gate up, 3 = no creature, 4 = in combat, 5 = no world camera, 6 = disabled (`photo.enabled = 0`).
    pub refusal_kind: u8,
    pub gate: u8,
    pub leash_r: f32,
    pub server_max: f32,
}

#[inline]
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

#[inline]
fn exit_on_combat() -> bool {
    FREE_EXIT_ON_COMBAT.bool_or(true)
}

#[inline]
fn gui_ptr() -> isize {
    let a = crate::services::camera::service::app();
    if a == 0 {
        0
    } else {
        unsafe { CClientExoApp::new(a).internal().in_game_gui().ptr }
    }
}

fn apply_look_delta(dx: i32, dy: i32) {
    let m = crate::services::camera::service::mode();
    let free_sens = FREE_SENS.f32_or(1.0);
    let ml_sens = mode_sens(m);
    let inv = if mode_invert(m) { -1.0 } else { 1.0 };
    let (vw, _) = crate::platform::sdl::viewport_size();
    let kx = ml_sens * free_sens / (vw.max(1) as f32);
    let mut st = STATE.lock();
    st.yaw = wrap_deg(st.yaw + (dx as f32) * TURN_PER_PX * kx);
    st.pitch = (st.pitch + (dy as f32) * TILT_PER_PX * kx * inv)
        .clamp(FREE_PITCH_FLOOR, FREE_PITCH_CEIL);
    st.looked |= dx != 0 || dy != 0;
}

fn pump_raw() {
    if !STATE.lock().looking {
        return;
    }
    if let Some((dx, dy)) = pointer_capture::drain_raw() {
        apply_look_delta(dx, dy);
    }
}

fn stop_look() {
    let (was, ox, oy) = {
        let mut s = STATE.lock();
        if !s.looking {
            return;
        }
        s.looking = false;
        (true, s.origin_x, s.origin_y)
    };
    if was {
        if let Some((dx, dy)) = pointer_capture::drain_raw() {
            apply_look_delta(dx, dy);
        }
        pointer_capture::end_at(ox, oy);
    }
}

pub fn leave(why: u8) {
    if !ACTIVE.swap(false, Ordering::AcqRel) {
        return;
    }
    stop_look();
    let mod_ptr = crate::services::camera::service::module();
    let cam_ptr = if mod_ptr != 0 {
        unsafe { CNWCModule::new(mod_ptr).camera().ptr }
    } else {
        0
    };
    let (fov_entry, hid_ui) = {
        let mut s = STATE.lock();
        s.up = false;
        s.down = false;
        s.roll_l = false;
        s.roll_r = false;
        s.fast = false;
        s.ate = 0;
        let hu = s.we_hid_ui;
        s.we_hid_ui = false;
        (s.fov_entry, hu)
    };
    if cam_ptr != 0 {
        let sink = CamSink::of(cam_ptr);
        if sink.ok() {
            sink.set_view_angle(fov_entry);
        }
    }
    if hid_ui {
        let gui = gui_ptr();
        if gui != 0 {
            unsafe { CGuiInGame::new(gui).gui_in_game_un_toggle_off() };
        }
    }
    if why != WHY_USER {
        PENDING_WHY.store(why, Ordering::Release);
    }
    notify_camera_cut();
}

#[inline]
const fn bool_axis(a: bool, b: bool) -> f32 {
    (if a { 1.0 } else { 0.0 }) - (if b { 1.0 } else { 0.0 })
}

pub fn frame(cam: &CamSink, g: u8, dt: f32) {
    if !FREE_ENABLED.bool_or(true) {
        leave(WHY_DISABLED);
        return;
    }
    if g == GATE_NOT_WORLD_CAMERA {
        return;
    }
    if g != GATE_ACTIVE && g != GATE_OFF {
        leave(WHY_GATE);
        return;
    }
    let cre = crate::services::camera::service::player_creature();
    if cre == 0 {
        leave(WHY_NO_CREATURE);
        return;
    }
    if exit_on_combat() && unsafe { CNWCCreature::new(cre).combat_state() != 0 } {
        leave(WHY_COMBAT);
        return;
    }
    let mod_ptr = crate::services::camera::service::module();
    let mod_view = CNWCModule::new(mod_ptr);
    unsafe {
        mod_view.set_chase_suppressed(1);
        mod_view.set_chase_was_idle(0);
    }
    let a = crate::services::camera::service::app();
    let intern = if a != 0 {
        unsafe { CClientExoApp::new(a).internal() }
    } else {
        CClientExoAppInternal::new(0)
    };
    let (f, s_ax, t) = if !intern.is_null() {
        let keys_ptr = intern.drive_keys_ptr();
        let (fs, ss, ta) = key_axes(
            true,
            unsafe { *keys_ptr.add(FWD) },
            unsafe { *keys_ptr.add(BACK) },
            unsafe { *keys_ptr.add(TURN_L) },
            unsafe { *keys_ptr.add(TURN_R) },
            unsafe { *keys_ptr.add(STRAFE_L) },
            unsafe { *keys_ptr.add(STRAFE_R) },
            unsafe { intern.drive_walk() },
        );
        (fs as f32, ss as f32, ta as f32)
    } else {
        (0.0, 0.0, 0.0)
    };

    let speed = FREE_SPEED.f32_or(8.0);
    let knob_leash = FREE_LEASH.f32_or(80.0);
    let turn_spd = FREE_TURN.f32_or(90.0);
    let server_max = unsafe { mod_view.camera_max_dist() };
    let leash_r = if server_max >= 0.0 { server_max } else { knob_leash };
    let anchor_v = unsafe { CNWCObject::new(cre).position() };
    let anchor = [anchor_v.x, anchor_v.y, anchor_v.z];

    pump_raw();
    // the timeline's lock and this module's are never held at once
    let film = sky_engine::photo_camera(anchor);
    let (pos, q_roll, fov, flown_off, cut) = {
        let mut st = STATE.lock();
        let v = bool_axis(st.up, st.down);
        let r = bool_axis(st.roll_r, st.roll_l);
        let looked = core::mem::replace(&mut st.looked, false);
        let by_hand = looked || [f, s_ax, t, v, r].iter().any(|a| *a != 0.0);
        let path = film.path.filter(|_| film.plays || !by_hand);
        let mut cut = false;
        let want = if let Some(c) = path {
            let far = |a: f32, b: f32, most: f32| a - b > most || b - a > most;
            cut = (0..3).any(|i| far(c.pos[i], st.pos[i], CUT_METRES))
                || far(wrap_deg(c.yaw - st.eye[0]), 0.0, CUT_DEGREES)
                || far(c.pitch, st.eye[1], CUT_DEGREES);
            (st.yaw, st.pitch, st.roll) = (c.yaw, c.pitch, c.roll);
            if !st.fov_held {
                st.fov = c.fov;
            }
            st.eye = [c.yaw, c.pitch];
            st.glide.stop();
            c.pos
        } else {
            let smooth = FREE_SMOOTH.f32_or(0.0);
            st.yaw = wrap_deg(st.yaw + t * turn_spd * dt);
            st.roll = wrap_deg(st.roll + r * FREE_ROLL_RATE * dt);
            let (yaw, pitch) = (st.yaw, st.pitch);
            let (eye_yaw, eye_pitch) = st.glide.look(yaw, pitch, smooth, dt);
            st.eye = [eye_yaw, eye_pitch];
            let flat = pose_roll_quat(eye_yaw, eye_pitch, 0.0);
            let fwd = quat_forward(flat);
            let right = quat_right(flat);
            let pace = speed * if st.fast { FREE_FAST_MUL } else { 1.0 };
            let vel = [
                (-fwd[0] * f + right[0] * s_ax) * pace,
                (-fwd[1] * f + right[1] * s_ax) * pace,
                (-fwd[2] * f + right[2] * s_ax + v) * pace,
            ];
            let step = st.glide.fly(vel, smooth, dt);
            [st.pos[0] + step[0], st.pos[1] + step[1], st.pos[2] + step[2]]
        };
        st.leash_r = leash_r;
        st.anchor = anchor;
        let (clamped, hit) = leash_clamp(want, anchor, leash_r);
        if hit {
            if !st.leashed {
                st.leashed = true;
                st.leash_hits += 1;
                let _ = PENDING_WHY.compare_exchange(
                    WHY_NONE,
                    WHY_LEASH,
                    Ordering::AcqRel,
                    Ordering::Acquire,
                );
            }
        } else {
            st.leashed = false;
        }
        st.pos = clamped;
        let shown = pose_roll_quat(st.eye[0] + film.shake[0], st.eye[1] + film.shake[1], st.roll + film.shake[2]);
        (clamped, shown, st.fov, film.path.is_some() && path.is_none(), cut)
    };
    if flown_off {
        sky_engine::photo_camera_release();
    }
    if cut {
        notify_camera_cut();
    }

    cam.place(pos, q_roll);
    cam.set_view_angle(fov);
}

#[inline]
unsafe fn forward_win(ev: isize) -> i32 {
    if let Some(next) = unsafe { read_slot::<fns::WinMessageHandlerFn>(&NEXT_WIN_MSG) } {
        unsafe { next(ev) }
    } else {
        0
    }
}

/// Whether a key-down's `sym` is the bound toggle key (`code` 0 = unbound, never a hit).
#[inline]
const fn toggle_key_hit(code: i32, sym: i32) -> bool {
    code != 0 && sym == code
}

/// Handles a press of `photo.togglekey`, entering or leaving photo mode. Returns true when
/// the event was the toggle key's and is swallowed (its repeats too, so a held key fires once and
/// never reaches the key's stock binding). Typing, a CX keyboard owner, `photo.enabled` off or,
/// outside photo mode, a server's hotkey on the key leaves it alone.
unsafe fn toggle_key_press(ev: isize) -> bool {
    let code = STATE.lock().toggle_code;
    if code == 0 {
        return false;
    }
    let raw = SdlRawEvent::new(ev);
    if unsafe { raw.ev_type() } != SDL_KEYDOWN || !toggle_key_hit(code, unsafe { raw.sym() }) {
        return false;
    }
    if !FREE_ENABLED.bool_or(true)
        || chat_wants_key()
        || !ui_input::chord_gate_clear(false, !keyboard_free())
        || (!active() && crate::services::hotkeys::input::claims(raw))
    {
        return false;
    }
    if unsafe { raw.repeat() } == 0 {
        if let Some(cb) = unsafe { read_trampoline::<ToggleCb>(&TOGGLE_CB) } {
            unsafe { cb() };
        } else {
            let _ = toggle();
        }
    }
    true
}

fn flight_scancodes(codes: [i32; FLIGHT_KEY_COUNT]) -> [i32; FLIGHT_KEY_COUNT] {
    let mut out = [0i32; FLIGHT_KEY_COUNT];
    if let Some(to_sc) = fns::sdl_get_scancode_from_key() {
        for (dst, &code) in out.iter_mut().zip(codes.iter()) {
            if code > 0 {
                *dst = unsafe { to_sc(code) };
            }
        }
    }
    out
}

/// Applies one free-camera flight key event using pre-fetched engine drive and flight scancodes.
/// Returns true when the event was swallowed.
fn handle_flight_key_with(
    down: bool,
    sc: i32,
    sym: i32,
    chat_busy: bool,
    drive_scs: [i32; DRIVE_ACTION_COUNT],
    flight_scs: [i32; FLIGHT_KEY_COUNT],
) -> bool {
    let (codes, was_held) = {
        let st = STATE.lock();
        let slot = free_cam_flight_slot(st.flight_codes, sym);
        if slot < 0 {
            return false;
        }
        (st.flight_codes, st.flight_held(slot as usize))
    };
    let slot = free_cam_flight_slot(codes, sym);
    if slot < 0 {
        return false;
    }
    let slot = slot as usize;
    if down {
        if chat_busy {
            return false;
        }
        let yields = if !was_held {
            let mut fscs = flight_scs;
            if sc > 0 {
                fscs[slot] = sc;
            }
            free_cam_yields_to_drive(sc, drive_scs, fscs)
        } else {
            false
        };
        let (next_held, swallow) = free_cam_flight_key_step(true, was_held, yields);
        STATE.lock().set_flight_held(slot, next_held);
        swallow
    } else {
        let (next_held, swallow) = free_cam_flight_key_step(false, was_held, false);
        STATE.lock().set_flight_held(slot, next_held);
        swallow
    }
}

unsafe extern "C" fn on_win_message(ev: isize) -> i32 {
    if ev != 0 && crate::services::nui::window_keys::claims(SdlRawEvent::new(ev)) {
        return unsafe { forward_win(ev) };
    }
    if ev != 0 && unsafe { toggle_key_press(ev) } {
        return 0;
    }
    if !active() || ev == 0 {
        return unsafe { forward_win(ev) };
    }
    let raw = SdlRawEvent::new(ev);
    let ty = unsafe { raw.ev_type() };
    match ty {
        SDL_KEYDOWN | SDL_KEYUP => {
            let down = ty == SDL_KEYDOWN;
            let sc = unsafe { raw.scancode() };
            let sym = unsafe { raw.sym() };
            let rep = unsafe { raw.repeat() };
            // the chat, or a text box of CX's (the toolset's own name box is one): what is typed there flies nothing
            let chat_busy = chat_wants_key() || ui_any_keyboard_owner();
            if sc == SC_ESCAPE && !chat_busy {
                if down && rep == 0 {
                    leave(WHY_USER);
                }
                return 0;
            }
            if !chat_busy && toggle_key_hit(STATE.lock().panel_code, sym) {
                if down && rep == 0 {
                    let mut st = STATE.lock();
                    st.panel_hidden = !st.panel_hidden;
                }
                return 0;
            }
            if !chat_busy
                && toggle_key_hit(STATE.lock().play_code, sym)
                && crate::services::alloy::sky_engine::photo_anim_key_press(down && rep == 0)
            {
                return 0;
            }
            if !chat_busy && toggle_key_hit(STATE.lock().point_code, sym) {
                if down && rep == 0 {
                    sky_engine::photo_path_point(point_gap());
                }
                return 0;
            }
            if !chat_busy && toggle_key_hit(STATE.lock().replace_code, sym) {
                if down && rep == 0 {
                    sky_engine::photo_replace_key();
                }
                return 0;
            }
            // Ctrl+Z takes back a change of the toolset's, Ctrl+Y or Ctrl+Shift+Z brings it back; Z alone rolls
            let mods = unsafe { raw.key_mod() } as i32;
            if down && !chat_busy && mods & KMOD_CTRL != 0 && (sym == b'z' as i32 || sym == b'y' as i32) {
                if panel_shown() {
                    let back = sym == b'z' as i32 && mods & KMOD_SHIFT == 0;
                    sky_engine::photo_anim_do(if back { DO_UNDO } else { DO_REDO }, 0, 0.0);
                }
                return 0;
            }
            if (sc == SC_LSHIFT || sc == SC_RSHIFT) && (!chat_busy || !down) {
                STATE.lock().fast = down;
            } else {
                let (codes, keymap_ok, slot, was_held) = {
                    let st = STATE.lock();
                    let slot = free_cam_flight_slot(st.flight_codes, sym);
                    let was_held = if slot >= 0 { st.flight_held(slot as usize) } else { false };
                    (st.flight_codes, st.keymap_ok, slot, was_held)
                };
                if slot >= 0 {
                    let (drive_scs, fscs) = if down && !chat_busy && !was_held && keymap_ok {
                        (engine_drive_scancodes(), flight_scancodes(codes))
                    } else {
                        ([0; DRIVE_ACTION_COUNT], [0; FLIGHT_KEY_COUNT])
                    };
                    if handle_flight_key_with(down, sc, sym, chat_busy, drive_scs, fscs) {
                        return 0;
                    }
                }
            }
        }
        SDL_MOUSEBUTTONDOWN => {
            let b = unsafe { raw.button() };
            let mx = unsafe { raw.mouse_x() };
            let my = unsafe { raw.mouse_y() };
            let looking = STATE.lock().looking;
            if (b == SDL_BUTTON_LEFT || b == SDL_BUTTON_MIDDLE || b == SDL_BUTTON_RIGHT) && !looking
                && !engine_gui_wants_press()
                && !ui_hit_test(mx, my)
            {
                let mut begin_look = false;
                {
                    let mut st = STATE.lock();
                    st.ate |= 1u8 << b;
                    if b == SDL_BUTTON_RIGHT {
                        st.looking = true;
                        st.origin_x = mx;
                        st.origin_y = my;
                        begin_look = true;
                    }
                }
                if begin_look {
                    pointer_capture::begin(mx, my, false);
                }
                return 0;
            }
        }
        SDL_MOUSEBUTTONUP => {
            let b = unsafe { raw.button() };
            let mut eaten = false;
            let mut do_stop = false;
            {
                let mut st = STATE.lock();
                if (st.ate & (1u8 << b)) != 0 {
                    st.ate &= !(1u8 << b);
                    eaten = true;
                    if b == SDL_BUTTON_RIGHT {
                        do_stop = true;
                    }
                }
            }
            if eaten {
                if do_stop {
                    stop_look();
                }
                return 0;
            }
        }
        SDL_MOUSEMOTION => {
            let looking = {
                let mut st = STATE.lock();
                if !st.looking {
                    st.mx = unsafe { raw.mouse_x() };
                    st.my = unsafe { raw.mouse_y() };
                    false
                } else {
                    true
                }
            };
            if looking {
                if let Some((dx, dy)) = pointer_capture::delta(ev) {
                    apply_look_delta(dx, dy);
                }
                return 0;
            }
        }
        SDL_MOUSEWHEEL => {
            let (mx, my) = {
                let st = STATE.lock();
                (st.mx, st.my)
            };
            if !ui_hit_test(mx, my) {
                let wy = unsafe { raw.wheel_y() };
                let factor = if wy > 0 { 1.25 } else { 0.8 };
                let next_speed = (FREE_SPEED.f32_or(8.0) * factor).clamp(0.1, 200.0);
                if let Some(slot) = FREE_SPEED.slot() {
                    knobs::set_live(slot, cx_core::framework::knob_store::encode_f32(next_speed));
                }
                sync_free_cam_speed(next_speed);
                return 0;
            }
        }
        SDL_WINDOWEVENT => {
            if unsafe { raw.window_kind() } == SDL_WINDOW_FOCUS_LOST {
                stop_look();
                let mut st = STATE.lock();
                st.up = false;
                st.down = false;
                st.roll_l = false;
                st.roll_r = false;
                st.fast = false;
            }
        }
        _ => {}
    }
    unsafe { forward_win(ev) }
}

unsafe extern "C" fn on_frame_end(_ctx: usize) {
    crate::services::camera::photo_markers::frame_end();
    let why = PENDING_WHY.swap(WHY_NONE, Ordering::AcqRel);
    if why == WHY_NONE {
        return;
    }
    let leash_r = STATE.lock().leash_r;
    let mod_ptr = crate::services::camera::service::module();
    let server_max = if mod_ptr != 0 {
        unsafe { CNWCModule::new(mod_ptr).camera_max_dist() }
    } else {
        -1.0
    };
    let gate = crate::services::camera::service::gate();
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) } {
        unsafe { cb(why, leash_r, server_max, gate) };
    }
}

pub fn enabled_changed() {
    if !FREE_ENABLED.bool_or(true) && active() {
        leave(WHY_DISABLED);
    }
}

pub fn fov_changed() {
    if active() {
        let v = FREE_FOV.f32_or(0.0);
        sky_engine::photo_camera_release();
        let mut st = STATE.lock();
        st.fov = if v > 0.0 { v } else { st.fov_entry };
    }
}

/// `photo.pointgap`: the seconds between two points `photo.pointkey` sets.
fn point_gap() -> f64 {
    FREE_POINT_GAP.f32_or(4.0) as f64
}

/// The server holds `photo.fov`, or lets go of it.
pub fn set_fov_held(held: bool) {
    STATE.lock().fov_held = held;
}

/// The toolset's field of view (`roll` false) or roll slider: into the selected camera key, else the camera as it flies.
pub fn set_lens(roll: bool, deg: f32) {
    if !deg.is_finite() || (!roll && STATE.lock().fov_held) {
        return;
    }
    if sky_engine::photo_anim_do(DO_CAM_LENS, i32::from(roll), deg as f64) == DONE {
        return;
    }
    sky_engine::photo_camera_release();
    let mut st = STATE.lock();
    if roll {
        st.roll = wrap_deg(deg);
    } else {
        st.fov = deg.clamp(1.0, 170.0);
    }
}

/// The camera as it stands now, for a key: its `from` is where the character stands.
pub fn here() -> CamState {
    let st = STATE.lock();
    CamState { pos: st.pos, from: st.anchor, yaw: st.eye[0], pitch: st.eye[1], roll: st.roll, fov: st.fov, shake: 0.0 }
}

/// Where the character stood last frame.
pub fn anchor() -> [f32; 3] {
    STATE.lock().anchor
}

/// `places` as window pixels into `out`, NaN for one behind the camera.
fn on_screen(places: &[[f32; 3]], out: &mut [[f32; 2]]) -> bool {
    let m = module();
    if m == 0 {
        return false;
    }
    let cam = unsafe { CNWCModule::new(m).camera().ptr };
    let Some((proj, _, _)) = crate::services::camera::service::read_camera_projector(cam) else {
        return false;
    };
    for (p, o) in places.iter().zip(out.iter_mut()) {
        *o = proj.screen(*p).map_or([f32::NAN; 2], |(at, _)| at);
    }
    true
}

/// The most places [`path_on_screen`] and [`keys_on_screen`] work out.
const SCREEN_PLACES: usize = 256;

/// The camera's path on the screen, `out` evenly timed places of it; false with no path or no camera to see it by.
pub fn path_on_screen(out: &mut [[f32; 2]]) -> bool {
    let n = out.len().min(SCREEN_PLACES);
    let mut places = [[0.0f32; 3]; SCREEN_PLACES];
    active() && sky_engine::photo_camera_path(anchor(), &mut places[..n]) && on_screen(&places[..n], &mut out[..n])
}

/// The camera keys on the screen, as many as fit; how many.
pub fn keys_on_screen(out: &mut [[f32; 2]]) -> usize {
    if !active() {
        return 0;
    }
    let at = anchor();
    let mut places = [[0.0f32; 3]; SCREEN_PLACES];
    let mut n = 0;
    while n < out.len().min(SCREEN_PLACES) {
        let Some(p) = sky_engine::photo_camera_key(n, at) else { break };
        places[n] = p;
        n += 1;
    }
    if n > 0 && on_screen(&places[..n], out) { n } else { 0 }
}

/// The mouse finds nothing in the world: no glow and no name comes up under it (`photo.hidehover`).
#[inline]
pub fn hover_off() -> bool {
    active() && FREE_HIDE_HOVER.bool_or(true)
}

/// The walk ring and the rings round action targets are out of the world (`photo.hidemarkers`).
#[inline]
pub fn markers_off() -> bool {
    active() && FREE_HIDE_MARKERS.bool_or(true)
}

/// The pointer goes with the toolset (`photo.hidepointer`).
#[inline]
pub fn pointer_off() -> bool {
    active() && panel_hidden() && FREE_HIDE_POINTER.bool_or(true)
}

/// The path plays and the move keys walk the character meanwhile (`photo.walk`).
#[inline]
pub fn walks() -> bool {
    active() && FREE_WALK.bool_or(false) && sky_engine::photo_camera_plays()
}

pub fn roll_changed() {
    if active() {
        let v = FREE_ROLL.f32_or(0.0);
        STATE.lock().roll = v;
    }
}

pub fn toggle() -> FreeCamToggleResult {
    if active() {
        leave(WHY_USER);
        return FreeCamToggleResult {
            outcome: 0,
            ..Default::default()
        };
    }
    if !FREE_ENABLED.bool_or(true) {
        return FreeCamToggleResult {
            outcome: 2,
            refusal_kind: 6,
            gate: crate::services::camera::service::gate(),
            ..Default::default()
        };
    }
    let armed = STATE.lock().armed;
    let g = crate::services::camera::service::gate();
    if !armed {
        return FreeCamToggleResult {
            outcome: 2,
            refusal_kind: 0,
            gate: g,
            ..Default::default()
        };
    }
    if !crate::services::camera::service::live() {
        return FreeCamToggleResult {
            outcome: 2,
            refusal_kind: 1,
            gate: g,
            ..Default::default()
        };
    }
    if crate::services::camera::service::gate_up() {
        return FreeCamToggleResult {
            outcome: 2,
            refusal_kind: 2,
            gate: g,
            ..Default::default()
        };
    }
    let cre = crate::services::camera::service::player_creature();
    if cre == 0 {
        return FreeCamToggleResult {
            outcome: 2,
            refusal_kind: 3,
            gate: g,
            ..Default::default()
        };
    }
    if exit_on_combat() && unsafe { CNWCCreature::new(cre).combat_state() != 0 } {
        return FreeCamToggleResult {
            outcome: 2,
            refusal_kind: 4,
            gate: g,
            ..Default::default()
        };
    }
    let mod_ptr = crate::services::camera::service::module();
    if mod_ptr == 0 || unsafe { CNWCModule::new(mod_ptr).camera().is_null() } {
        return FreeCamToggleResult {
            outcome: 2,
            refusal_kind: 5,
            gate: g,
            ..Default::default()
        };
    }
    let (pos, yaw, pitch, fov_entry) = crate::services::camera::service::rendered();
    let stands = unsafe { CNWCObject::new(cre).position() };
    let fov_knob = FREE_FOV.f32_or(0.0);
    let roll_knob = FREE_ROLL.f32_or(0.0);
    let gui = gui_ptr();
    let hid_ui = if gui != 0 && unsafe { CGuiInGame::new(gui).toggled_off() == 0 } {
        unsafe { CGuiInGame::new(gui).gui_in_game_toggle_off() };
        true
    } else {
        false
    };
    {
        let mut st = STATE.lock();
        st.pos = pos;
        st.yaw = yaw;
        st.pitch = pitch.clamp(FREE_PITCH_FLOOR, FREE_PITCH_CEIL);
        st.fov_entry = fov_entry;
        st.fov = if fov_knob > 0.0 { fov_knob } else { fov_entry };
        st.roll = roll_knob;
        st.leashed = false;
        st.glide.stop();
        st.eye = [st.yaw, st.pitch];
        st.anchor = [stands.x, stands.y, stands.z];
        st.looked = false;
        st.ate = 0;
        st.we_hid_ui = hid_ui;
        st.entries += 1;
        st.panel_hidden = false;
    }
    PENDING_WHY.store(WHY_NONE, Ordering::Release);
    ACTIVE.store(true, Ordering::Release);
    notify_camera_cut();
    let server_max = unsafe { CNWCModule::new(mod_ptr).camera_max_dist() };
    let leash_r = if server_max >= 0.0 {
        server_max
    } else {
        FREE_LEASH.f32_or(80.0)
    };
    FreeCamToggleResult {
        outcome: 1,
        refusal_kind: 0,
        gate: g,
        leash_r,
        server_max,
    }
}

pub fn why_name(w: u8) -> &'static str {
    if w == WHY_GATE {
        return gate_name(crate::services::camera::service::gate().min((GATE_COUNT - 1) as u8));
    }
    let idx = (w as usize).min(WHY_COUNT - 1);
    WHY_NAMES[idx]
}

pub fn gate_name_ref() -> &'static str {
    let idx = (crate::services::camera::service::gate() as usize).min(GATE_NAMES.len() - 1);
    GATE_NAMES[idx]
}

pub fn stats() -> FreeCamStats {
    let st = STATE.lock();
    FreeCamStats {
        active: u8::from(active()),
        leashed: u8::from(st.leashed),
        armed: u8::from(st.armed),
        pos: st.pos,
        yaw: st.yaw,
        pitch: st.pitch,
        roll: st.roll,
        fov: st.fov,
        leash_r: st.leash_r,
        entries: st.entries,
        leash_hits: st.leash_hits,
    }
}

pub fn set_notice_cb(cb: Option<NoticeCb>) {
    store_opt_fn(&NOTICE_CB, cb);
}

pub fn set_toggle_cb(cb: Option<ToggleCb>) {
    store_opt_fn(&TOGGLE_CB, cb);
}

/// Binds `photo.togglekey` to SDL keycode `code`; 0 unbinds it.
pub fn set_toggle_key(code: i32) {
    STATE.lock().toggle_code = code.max(0);
}

/// Binds `photo.panelkey` to SDL keycode `code`; 0 unbinds it (the toolset's own button still hides it).
pub fn set_panel_key(code: i32) {
    STATE.lock().panel_code = code.max(0);
}

/// Binds `photo.playkey` to SDL keycode `code`; 0 unbinds it (the strip's own button still plays).
pub fn set_play_key(code: i32) {
    STATE.lock().play_code = code.max(0);
}

/// Binds `photo.pointkey` to SDL keycode `code`; 0 unbinds it (the Camera tab's button still adds a point).
pub fn set_point_key(code: i32) {
    STATE.lock().point_code = code.max(0);
}

/// Binds `photo.replacekey` to SDL keycode `code`; 0 unbinds it (the strip's own button still replaces a key).
pub fn set_replace_key(code: i32) {
    STATE.lock().replace_code = code.max(0);
}

/// Whether the toolset was hidden this photo mode session.
#[inline]
pub fn panel_hidden() -> bool {
    STATE.lock().panel_hidden
}

/// Hides or shows the toolset (its own hide button); the next entry shows it again.
pub fn set_panel_hidden(hidden: bool) {
    STATE.lock().panel_hidden = hidden;
}

/// Photo mode is on and its toolset is up: the cursor stays visible for it.
#[inline]
pub fn panel_shown() -> bool {
    active() && !panel_hidden()
}

/// Binds `photo.{up,down,rollleft,rollright}key` to SDL keycodes; 0 unbinds a slot.
pub fn set_flight_keys(up: i32, down: i32, roll_l: i32, roll_r: i32) {
    let mut st = STATE.lock();
    st.flight_codes = [up.max(0), down.max(0), roll_l.max(0), roll_r.max(0)];
    st.up = false;
    st.down = false;
    st.roll_l = false;
    st.roll_r = false;
}

pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
        return false;
    }
    if !crate::services::require_syms(
        ctx,
        &[
            SymId::WinMessageHandler,
            SymId::GuiInGameToggleOff,
            SymId::GuiInGameUnToggleOff,
        ],
        "PhotoMode",
    ) {
        return false;
    }
    let next = ctx.hooks.chain_sym(
        SymId::WinMessageHandler,
        on_win_message as *const () as usize as isize,
        110,
    );
    NEXT_WIN_MSG.store(next.cast::<c_void>(), Ordering::Release);
    if next.is_null() {
        ctx.log.info("PhotoMode: standing down (WinMessageHandler chain refused)");
        return false;
    }
    let _ = ctx.frames.register_native(
        PHASE_POST_PRESENT,
        51,
        on_frame_end,
        0,
        "PhotoMode",
    );
    crate::services::camera::photo_markers::init(ctx);
    let keymap_ok = ctx.builds.require_classes(&KEYMAP_CLASSES);
    let mut st = STATE.lock();
    st.keymap_ok = keymap_ok;
    st.armed = true;
    drop(st);
    ctx.log.info("PhotoMode: ready (/photomode or /pm)");
    true
}

pub fn reset_for_test() {
    *STATE.lock() = FreeCamState::new();
    ACTIVE.store(false, Ordering::Release);
    PENDING_WHY.store(WHY_NONE, Ordering::Release);
    NEXT_WIN_MSG.store(core::ptr::null_mut(), Ordering::Release);
    NOTICE_CB.store(core::ptr::null_mut(), Ordering::Release);
    TOGGLE_CB.store(core::ptr::null_mut(), Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn free_enabled_gates_toggle_and_leaves_active_cam() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        let _ = knobs::bind_bool(b"photo.enabled", false, true);
        let refused = toggle();
        assert_eq!(refused.outcome, 2);
        assert_eq!(refused.refusal_kind, 6);

        ACTIVE.store(true, Ordering::Release);
        enabled_changed();
        assert!(!active());
        assert_eq!(PENDING_WHY.load(Ordering::Acquire), WHY_DISABLED);
        assert_eq!(why_name(WHY_DISABLED), "disabled");

        let _ = knobs::bind_bool(b"photo.enabled", true, true);
        let not_armed = toggle();
        assert_eq!(not_armed.outcome, 2);
        assert_eq!(not_armed.refusal_kind, 0);
        reset_for_test();
    }

    #[test]
    fn free_exit_on_combat_knob_controls_combat_break() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        assert!(exit_on_combat());
        let _ = knobs::bind_bool(b"photo.exitoncombat", false, false);
        assert!(!exit_on_combat());
        let _ = knobs::bind_bool(b"photo.exitoncombat", true, true);
        assert!(exit_on_combat());
        reset_for_test();
    }

    #[test]
    fn toggle_key_is_unbound_by_default_and_hits_only_its_own_key() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        assert_eq!(STATE.lock().toggle_code, 0);
        assert!(!toggle_key_hit(0, 0) && !toggle_key_hit(0, b'f' as i32));
        set_toggle_key(b'f' as i32);
        let code = STATE.lock().toggle_code;
        assert!(toggle_key_hit(code, b'f' as i32) && !toggle_key_hit(code, b'g' as i32));
        set_toggle_key(-4);
        assert_eq!(STATE.lock().toggle_code, 0, "a mouse button code binds nothing");
        reset_for_test();
    }

    #[test]
    fn panel_key_defaults_to_tab_and_the_toolset_shows_only_while_active() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        assert_eq!(STATE.lock().panel_code, b'\t' as i32);
        assert!(!panel_shown(), "no toolset outside photo mode");
        ACTIVE.store(true, Ordering::Release);
        assert!(panel_shown());
        set_panel_hidden(true);
        assert!(!panel_shown() && panel_hidden());
        set_panel_hidden(false);
        assert!(panel_shown());
        set_panel_key(-1);
        assert_eq!(STATE.lock().panel_code, 0, "a mouse button code binds nothing");
        set_panel_key(b'p' as i32);
        assert!(toggle_key_hit(STATE.lock().panel_code, b'p' as i32));
        assert_eq!(STATE.lock().play_code, b'p' as i32, "photo.playkey is P until it is bound");
        set_play_key(-1);
        assert_eq!(STATE.lock().play_code, 0, "a mouse button code binds nothing");
        assert_eq!(STATE.lock().point_code, b'k' as i32, "photo.pointkey is K until it is bound");
        set_point_key(-1);
        assert_eq!(STATE.lock().point_code, 0, "a mouse button code binds nothing");
        assert_eq!(STATE.lock().replace_code, b'r' as i32, "photo.replacekey is R until it is bound");
        set_replace_key(-1);
        assert_eq!(STATE.lock().replace_code, 0, "a mouse button code binds nothing");
        reset_for_test();
    }

    #[test]
    fn a_clean_picture_is_photo_modes_alone_and_the_pointer_goes_with_the_toolset() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        assert!(!hover_off() && !markers_off() && !pointer_off() && !walks(), "outside photo mode the game is as it was");
        ACTIVE.store(true, Ordering::Release);
        assert!(hover_off() && markers_off() && !pointer_off(), "the toolset needs its pointer");
        set_panel_hidden(true);
        assert!(hover_off() && pointer_off());
        let _ = knobs::bind_bool(b"photo.hidehover", false, false);
        let _ = knobs::bind_bool(b"photo.hidepointer", false, false);
        let _ = knobs::bind_bool(b"photo.hidemarkers", false, false);
        assert!(!hover_off() && !markers_off() && !pointer_off());
        let _ = knobs::bind_bool(b"photo.hidehover", true, true);
        let _ = knobs::bind_bool(b"photo.hidepointer", true, true);
        let _ = knobs::bind_bool(b"photo.hidemarkers", true, true);
        reset_for_test();
    }

    #[test]
    fn the_lens_sliders_move_the_flown_camera_and_a_held_field_of_view_stays() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        set_lens(false, 35.0);
        set_lens(true, 200.0);
        set_lens(true, f32::NAN);
        let c = here();
        assert_eq!((c.fov, c.roll), (35.0, -160.0));
        set_fov_held(true);
        set_lens(false, 90.0);
        assert_eq!(here().fov, 35.0);
        reset_for_test();
    }

    #[test]
    fn flight_keys_rebind_clear_and_reset_held_flags() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        assert_eq!(
            STATE.lock().flight_codes,
            [b' ' as i32, b'c' as i32, b'z' as i32, b'x' as i32]
        );
        {
            let mut st = STATE.lock();
            st.up = true;
            st.down = true;
            st.roll_l = true;
            st.roll_r = true;
        }
        set_flight_keys(b'r' as i32, 0, -4, b't' as i32);
        let st = STATE.lock();
        assert_eq!(st.flight_codes, [b'r' as i32, 0, 0, b't' as i32]);
        assert!(!st.up && !st.down && !st.roll_l && !st.roll_r);
        drop(st);
        reset_for_test();
    }

    #[test]
    fn flight_keys_reported_setup_and_drive_conflict_handling() {
        const SC_C: i32 = 6;
        const SC_W: i32 = 26;
        const SC_S: i32 = 22;
        const SC_Q: i32 = 20;
        const SC_E: i32 = 8;
        const SC_A: i32 = 4;
        const SC_D: i32 = 7;
        const SC_X: i32 = 27;
        const SC_Z: i32 = 29;
        const SC_R: i32 = 21;
        const SC_SPACE: i32 = 44;

        let _guard = TEST_LOCK.lock();
        reset_for_test();

        // Reported setup: W = fwd_walk, Space = fwd_run. Space keeps Up because W provides forward.
        let reported_drive = [SC_Q, SC_E, SC_W, SC_SPACE, SC_S, SC_A, SC_D];
        let default_fscs = [SC_SPACE, SC_C, SC_Z, SC_X];
        assert!(handle_flight_key_with(true, SC_SPACE, b' ' as i32, false, reported_drive, default_fscs));
        assert!(STATE.lock().up);
        assert!(handle_flight_key_with(false, SC_SPACE, b' ' as i32, false, reported_drive, default_fscs));
        assert!(!STATE.lock().up);

        // Rebinding upkey to R (or clearing to 0) lets Space pass through to engine drive.
        set_flight_keys(b'r' as i32, b'c' as i32, b'z' as i32, b'x' as i32);
        let rebound_fscs = [SC_R, SC_C, SC_Z, SC_X];
        assert!(!handle_flight_key_with(true, SC_SPACE, b' ' as i32, false, reported_drive, rebound_fscs));
        assert!(!STATE.lock().up);
        assert!(handle_flight_key_with(true, SC_R, b'r' as i32, false, reported_drive, rebound_fscs));
        assert!(STATE.lock().up);
        // Key-up clears even if chat became busy while held.
        assert!(handle_flight_key_with(false, SC_R, b'r' as i32, true, reported_drive, rebound_fscs));
        assert!(!STATE.lock().up);

        set_flight_keys(0, b'c' as i32, b'z' as i32, b'x' as i32);
        assert!(!handle_flight_key_with(true, SC_SPACE, b' ' as i32, false, reported_drive, [0, SC_C, SC_Z, SC_X]));

        // Sole forward key on Space: yields so forward movement is not stranded.
        set_flight_keys(b' ' as i32, b'c' as i32, b'z' as i32, b'x' as i32);
        let sole_fwd_space = [SC_Q, SC_E, 0, SC_SPACE, SC_S, SC_A, SC_D];
        assert!(!handle_flight_key_with(true, SC_SPACE, b' ' as i32, false, sole_fwd_space, default_fscs));
        assert!(!STATE.lock().up);

        // Pre-entry held Space (up == false) released inside Free-Cam forwards the key-up.
        assert!(!handle_flight_key_with(false, SC_SPACE, b' ' as i32, false, reported_drive, default_fscs));
        assert!(!STATE.lock().up);

        reset_for_test();
    }
}
