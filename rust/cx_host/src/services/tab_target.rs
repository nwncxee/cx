//! Pure-Rust MMO tab-target state machine & hooks (`managed/Services/Camera/TabTargetService.cs`).
//!
//! Chains `PerformDefaultActionOnObject` (click-to-lock), `WinMessageHandler` (priority 50),
//! and `FramePhase::PostPresent` (priority 61) for target validation, out-of-combat drop, and lock hiliting.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicPtr, AtomicU32, Ordering};

use cx_core::camera_solve::{OBJECT_INVALID, sqrt_f32};
use cx_core::tab_target::{
    Candidate, CastEvent, CastMode, CastVerdict, ClickVerdict, DropReason, MAX_CANDIDATES,
    TYPE_CREATURE, TYPE_DOOR, TYPE_PLACEABLE, click as tab_click, cycle as tab_cycle,
    decide as tab_decide, idle_remaining as tab_idle_remaining, should_drop as tab_should_drop,
};

use crate::abi::{Vec3, VectorArg};
use crate::clock;
use crate::engine_gen::views::{
    CClientExoApp, CGameObject, CNWCArea, CNWCCreature, CNWCModule, CNWCObject,
};
use crate::engine_gen::{SymId, fns};
use crate::game_gate;
use crate::knobs::KnobRef;
use crate::sdl::{SC_LCTRL, SC_RGUI, SDL_KEYDOWN, SDL_KEYUP, SDL_TAB, SdlRawEvent};
use crate::service::HostContext;
use crate::services::camera::{app, module, player_creature, read_camera_projector};
use crate::services::camera_bridge::keyboard_free;
use crate::services::{mouse_look, read_slot, read_trampoline, ui_input};
use crate::sync::SpinMutex;

const REQUIRED_CLASSES: [&str; 10] = [
    "CNWCObject",
    "CNWCArea",
    "CNWCCreature",
    "CGameObject",
    "CClientExoAppInternal",
    "CActionTarget",
    "Camera",
    "CNWCModule",
    "CClientExoApp",
    "CGuiMan",
];

const CHAIN_PRIORITY: i32 = 50;
const PHASE_POST_PRESENT: usize = 2;
const LOCK_CHANNEL: u8 = 4;
const GLOW: i32 = 1;
const ATTITUDE_NEUTRAL: u8 = 0;
const ATTITUDE_FRIEND: u8 = 1;
const CAMERA_TURN: i32 = 1;
const CAMERA_LOCK: i32 = 2;
const AIM_NONE: u8 = 0;
const AIM_ONCE: u8 = 1;
const AIM_LOCKED: u8 = 2;
const SDL_MOD_SHIFT: i32 = 0x0001 | 0x0002;

static ENABLED_KNOB: KnobRef = KnobRef::new(b"tabtarget.enabled");
static CAST_KNOB: KnobRef = KnobRef::new(b"tabtarget.cast");
static FILTER_KNOB: KnobRef = KnobRef::new(b"tabtarget.filter");
static CAMERA_KNOB: KnobRef = KnobRef::new(b"tabtarget.camera");
static OBJECTS_KNOB: KnobRef = KnobRef::new(b"tabtarget.objects");
static RANGE_KNOB: KnobRef = KnobRef::new(b"tabtarget.range");
static CLEAR_AFTER_KNOB: KnobRef = KnobRef::new(b"tabtarget.clearafter");

struct TabTargetState {
    lock_area: isize,
    ring: [u32; MAX_CANDIDATES],
    ring_count: usize,
    live_scratch: [Candidate; MAX_CANDIDATES],

    pending: isize,
    pending_key: i32,
    last_key_down: i32,
    cycle_code: i32,
    clear_code: i32,
    lock_code: i32,

    cycles: i32,
    clicks: i32,
    clears: i32,
    drops: i32,
    lock_fires: i32,
    cursor_fires: i32,
    release_fires: i32,

    last_active_ms: u64,
    out_of_combat_drops: i32,
    remaining: f32,
    in_combat: bool,
}

impl TabTargetState {
    const fn new() -> Self {
        Self {
            lock_area: 0,
            ring: [0; MAX_CANDIDATES],
            ring_count: 0,
            live_scratch: [Candidate {
                id: 0,
                screen_dist: 0.0,
                range: 0.0,
                hostile: 0,
                kind: 0,
            }; MAX_CANDIDATES],
            pending: 0,
            pending_key: 0,
            last_key_down: 0,
            cycle_code: 0,
            clear_code: 0,
            lock_code: 0,
            cycles: 0,
            clicks: 0,
            clears: 0,
            drops: 0,
            lock_fires: 0,
            cursor_fires: 0,
            release_fires: 0,
            last_active_ms: 0,
            out_of_combat_drops: 0,
            remaining: 1.0,
            in_combat: false,
        }
    }
}

static STATE: SpinMutex<TabTargetState> = SpinMutex::new(TabTargetState::new());
static READY: AtomicBool = AtomicBool::new(false);
static LOCK: AtomicU32 = AtomicU32::new(0);
static AIM_MODE: AtomicI32 = AtomicI32::new(AIM_NONE as i32);
static FRAME_DRAGGING: AtomicBool = AtomicBool::new(false);

static NEXT_WIN_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DEFAULT_ACTION_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static COL_ENEMY: AtomicIsize = AtomicIsize::new(0);
static COL_FRIEND: AtomicIsize = AtomicIsize::new(0);
static COL_NEUTRAL: AtomicIsize = AtomicIsize::new(0);
static COL_PLACEABLE: AtomicIsize = AtomicIsize::new(0);
static COL_DOOR: AtomicIsize = AtomicIsize::new(0);

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct TabTargetStats {
    pub ready: u8,
    pub enabled: u8,
    pub active: u8,
    pub aim: u8,
    pub pending: u8,
    pub in_combat: u8,
    pub cast_mode: i32,
    pub lock: u32,
    pub idle_remaining: f32,
    pub cycles: i32,
    pub clicks: i32,
    pub clears: i32,
    pub drops: i32,
    pub out_of_combat_drops: i32,
    pub lock_fires: i32,
    pub cursor_fires: i32,
    pub release_fires: i32,
}

#[inline]
fn on() -> bool {
    READY.load(Ordering::Acquire) && ENABLED_KNOB.bool_or(false) && game_gate::in_game()
}

#[inline]
pub fn active() -> bool {
    on()
}

#[inline]
pub fn lock() -> u32 {
    LOCK.load(Ordering::Acquire)
}

#[inline]
pub fn locked_on() -> bool {
    AIM_MODE.load(Ordering::Acquire) == (AIM_LOCKED as i32) && on() && lock() != 0
}

#[inline]
pub fn idle_remaining() -> f32 {
    STATE.lock().remaining
}

#[inline]
pub fn set_frame_dragging(dragging: bool) {
    FRAME_DRAGGING.store(dragging, Ordering::Release);
}

#[inline]
pub fn set_keys(cycle_code: i32, clear_code: i32, lock_code: i32) {
    let mut s = STATE.lock();
    s.cycle_code = cycle_code;
    s.clear_code = clear_code;
    s.lock_code = lock_code;
}

pub fn resolve_target_ptr(app_ptr: isize, id: u32) -> (isize, u8) {
    if app_ptr == 0 || id == 0 || id == OBJECT_INVALID {
        return (0, 0);
    }
    let Some(go) = (unsafe { CClientExoApp::new(app_ptr).get_game_object(id) }) else {
        return (0, 0);
    };
    if go.is_null() {
        return (0, 0);
    }
    let obj = unsafe { go.as_nwc_object() };
    if obj.is_null() {
        return (0, 0);
    }
    let kind = unsafe { obj.r#type() };
    if kind == TYPE_PLACEABLE && unsafe { obj.retired() == 1 } {
        return (0, kind);
    }
    if kind == TYPE_CREATURE || kind == TYPE_PLACEABLE || kind == TYPE_DOOR {
        (obj.ptr, kind)
    } else {
        (0, kind)
    }
}

fn pickable_object(app_ptr: isize, id: u32) -> (isize, u8) {
    let (obj_ptr, kind) = resolve_target_ptr(app_ptr, id);
    if obj_ptr == 0 || unsafe { CNWCObject::new(obj_ptr).visible() == 0 } {
        return (0, kind);
    }
    let hil = if kind != TYPE_PLACEABLE {
        CNWCObject::new(obj_ptr)
    } else {
        unsafe { CGameObject::new(obj_ptr).as_nwc_placeable() }
    };
    if hil.is_null() || unsafe { hil.highlightable() == 0 } {
        (0, kind)
    } else {
        (obj_ptr, kind)
    }
}

#[inline]
fn hostile_of(obj_ptr: isize) -> bool {
    let att = unsafe { CNWCCreature::new(obj_ptr).attitude() };
    att != ATTITUDE_NEUTRAL && att != ATTITUDE_FRIEND
}

#[inline]
pub fn dead_of(obj_ptr: isize) -> bool {
    unsafe { CNWCCreature::new(obj_ptr).ai_flags() == 0 }
}

fn un_hilite() {
    let id = lock();
    let app_ptr = app();
    if id == 0 || app_ptr == 0 {
        return;
    }
    let Some(go) = (unsafe { CClientExoApp::new(app_ptr).get_game_object(id) }) else {
        return;
    };
    if go.is_null() {
        return;
    }
    let obj = unsafe { go.as_nwc_object() };
    if obj.is_null() {
        return;
    }
    unsafe {
        let _ = obj.un_hilite(LOCK_CHANNEL);
        obj.mouse_off();
    }
}

fn set_lock(id: u32, area: isize) {
    let cur = lock();
    if cur != 0 && cur != id {
        un_hilite();
    }
    LOCK.store(id, Ordering::Release);
    if id == 0 {
        AIM_MODE.store(AIM_NONE as i32, Ordering::Release);
        let mut s = STATE.lock();
        s.lock_area = area;
        s.ring_count = 0;
        s.remaining = 1.0;
        s.in_combat = false;
        return;
    }
    let cam_pref = CAMERA_KNOB.i32_or(0);
    let next_aim = match cam_pref {
        CAMERA_TURN => AIM_ONCE,
        CAMERA_LOCK => AIM_LOCKED,
        _ => AIM_NONE,
    };
    AIM_MODE.store(next_aim as i32, Ordering::Release);
    let now = clock::monotonic_ms();
    let mut s = STATE.lock();
    s.lock_area = area;
    s.last_active_ms = now;
    s.remaining = 1.0;
}

fn clear() {
    {
        let mut s = STATE.lock();
        s.pending = 0;
        s.pending_key = 0;
    }
    set_lock(0, 0);
}

pub fn clear_from_ui() {
    if lock() != 0 {
        clear();
        STATE.lock().clears += 1;
    }
}

pub fn master_changed() {
    if ENABLED_KNOB.bool_or(false) || !READY.load(Ordering::Acquire) {
        return;
    }
    clear();
}

pub fn aim_point() -> Option<[f32; 3]> {
    if AIM_MODE.load(Ordering::Acquire) == (AIM_NONE as i32) || !on() {
        return None;
    }
    let a = app();
    if a == 0 {
        return None;
    }
    let (obj_ptr, _) = resolve_target_ptr(a, lock());
    if obj_ptr == 0 {
        return None;
    }
    let w = unsafe { CNWCObject::new(obj_ptr).position() };
    Some([w.x, w.y, w.z])
}

pub fn aim_settled() {
    let _ = AIM_MODE.compare_exchange(
        AIM_ONCE as i32,
        AIM_NONE as i32,
        Ordering::AcqRel,
        Ordering::Acquire,
    );
}

fn in_view(mod_ptr: isize, obj_ptr: isize) -> bool {
    let cam_ptr = unsafe { CNWCModule::new(mod_ptr).camera().ptr };
    let Some((proj, cx, cy)) = read_camera_projector(cam_ptr) else {
        return true;
    };
    let pos = unsafe { CNWCObject::new(obj_ptr).position() };
    let Some(([sx, sy], _)) = proj.screen([pos.x, pos.y, pos.z]) else {
        return false;
    };
    sx >= 0.0 && sy >= 0.0 && sx <= (2 * cx) as f32 && sy <= (2 * cy) as f32
}

fn pick(held: u32, reverse: bool) -> (u32, isize) {
    let mod_ptr = module();
    let app_ptr = app();
    if mod_ptr == 0 || app_ptr == 0 {
        return (held, 0);
    }
    let m = CNWCModule::new(mod_ptr);
    let cam_ptr = unsafe { m.camera().ptr };
    let area = unsafe { m.current_area().ptr };
    let player = player_creature();
    if cam_ptr == 0 || area == 0 || player == 0 {
        return (held, area);
    }
    let Some((proj, cx, cy)) = read_camera_projector(cam_ptr) else {
        return (held, area);
    };
    let av = CNWCArea::new(area);
    let n = unsafe { av.object_count() };
    let ids = unsafe { av.object_ids() as *const u32 };
    if n <= 0 || ids.is_null() {
        return (held, area);
    }
    let intern = unsafe { CClientExoApp::new(app_ptr).internal() };
    if intern.is_null() {
        return (held, area);
    }
    let player_id = unsafe { intern.player_creature_id() };
    let me = unsafe { CNWCObject::new(player).position() };
    let hostile_only = FILTER_KNOB.i32_or(0) == 0;
    let objects = OBJECTS_KNOB.bool_or(false);
    let max_range = RANGE_KNOB.f32_or(30.0);

    let mut s = STATE.lock();
    let mut count = 0usize;
    for i in 0..(n as usize) {
        if count >= MAX_CANDIDATES {
            break;
        }
        let id = unsafe { *ids.add(i) };
        if id == player_id || id == OBJECT_INVALID {
            continue;
        }
        let (obj_ptr, kind) = pickable_object(app_ptr, id);
        if obj_ptr == 0 || (kind == TYPE_CREATURE && dead_of(obj_ptr)) {
            continue;
        }
        let pos = unsafe { CNWCObject::new(obj_ptr).position() };
        let Some(([sx, sy], _)) = proj.screen([pos.x, pos.y, pos.z]) else {
            continue;
        };
        if sx < 0.0 || sy < 0.0 || sx > (2 * cx) as f32 || sy > (2 * cy) as f32 {
            continue;
        }
        let dx = sx - cx as f32;
        let dy = sy - cy as f32;
        let rx = pos.x - me.x;
        let ry = pos.y - me.y;
        let rz = pos.z - me.z;
        s.live_scratch[count] = Candidate {
            id,
            screen_dist: sqrt_f32(dx * dx + dy * dy),
            range: sqrt_f32(rx * rx + ry * ry + rz * rz),
            hostile: u8::from(kind == TYPE_CREATURE && hostile_of(obj_ptr)),
            kind,
        };
        count += 1;
    }
    let mut ring = s.ring;
    let mut ring_count = s.ring_count;
    let picked = tab_cycle(
        &s.live_scratch[..count],
        hostile_only,
        objects,
        max_range,
        held,
        reverse,
        &mut ring,
        &mut ring_count,
    );
    s.ring = ring;
    s.ring_count = ring_count;
    (picked, area)
}

fn cycle(reverse: bool) {
    let cur = lock();
    let (next_id, area) = pick(cur, reverse);
    STATE.lock().cycles += 1;
    if next_id != 0 && next_id != cur {
        set_lock(next_id, area);
    } else if next_id != 0 {
        STATE.lock().last_active_ms = clock::monotonic_ms();
    }
}

fn lock_on() {
    if AIM_MODE.load(Ordering::Acquire) == (AIM_LOCKED as i32) {
        AIM_MODE.store(AIM_NONE as i32, Ordering::Release);
        return;
    }
    let (next_id, area) = pick(0, false);
    if next_id != 0 && next_id != lock() {
        set_lock(next_id, area);
    }
    if lock() != 0 {
        AIM_MODE.store(AIM_LOCKED as i32, Ordering::Release);
        STATE.lock().last_active_ms = clock::monotonic_ms();
    }
}

fn hilite(obj_ptr: isize, kind: u8) {
    let obj = CNWCObject::new(obj_ptr);
    let cptr = obj.hilite_colour_ptr();
    let mut colour = if !cptr.is_null() && unsafe { *cptr >= 0.0 } {
        unsafe { Vec3 { x: *cptr, y: *cptr.add(1), z: *cptr.add(2) } }
    } else {
        let sym_ptr = if kind == TYPE_PLACEABLE {
            COL_PLACEABLE.load(Ordering::Acquire)
        } else if kind == TYPE_DOOR {
            COL_DOOR.load(Ordering::Acquire)
        } else {
            match unsafe { CNWCCreature::new(obj_ptr).attitude() } {
                ATTITUDE_FRIEND => COL_FRIEND.load(Ordering::Acquire),
                ATTITUDE_NEUTRAL => COL_NEUTRAL.load(Ordering::Acquire),
                _ => COL_ENEMY.load(Ordering::Acquire),
            }
        };
        if sym_ptr == 0 {
            return;
        }
        let fp = core::ptr::with_exposed_provenance::<f32>(sym_ptr as usize);
        unsafe { Vec3 { x: *fp, y: *fp.add(1), z: *fp.add(2) } }
    };
    unsafe { obj.hilite(VectorArg::of(&colour), LOCK_CHANNEL, 0.0, GLOW) };
    let _ = &mut colour;
}

unsafe extern "C" fn on_frame_end(_ctx: usize) {
    let id = lock();
    if id == 0 {
        return;
    }
    let mod_ptr = module();
    let app_ptr = app();
    let lock_area = STATE.lock().lock_area;
    if !on()
        || mod_ptr == 0
        || app_ptr == 0
        || unsafe { CNWCModule::new(mod_ptr).current_area().ptr != lock_area }
    {
        clear();
        return;
    }
    let (obj_ptr, kind) = resolve_target_ptr(app_ptr, id);
    if obj_ptr == 0 {
        clear();
        return;
    }
    let is_cre = kind == TYPE_CREATURE;
    let dead = is_cre && dead_of(obj_ptr);
    let hostile = is_cre && hostile_of(obj_ptr);
    let player = player_creature();
    let in_combat = (player != 0 && unsafe { CNWCCreature::new(player).combat_state() != 0 })
        || (is_cre && unsafe { CNWCCreature::new(obj_ptr).combat_state() != 0 });
    let active_drag = in_combat || FRAME_DRAGGING.load(Ordering::Acquire);
    let now = clock::monotonic_ms();
    let (idle_ms, clear_after, hostile_only) = {
        let mut s = STATE.lock();
        if active_drag {
            s.last_active_ms = now;
        }
        let idle = now.saturating_sub(s.last_active_ms) as i64;
        (idle, CLEAR_AFTER_KNOB.f32_or(5.0), FILTER_KNOB.i32_or(0) == 0)
    };
    let drop_reason = tab_should_drop(
        kind,
        dead,
        hostile,
        hostile_only,
        in_view(mod_ptr, obj_ptr),
        active_drag,
        idle_ms,
        clear_after,
    );
    if drop_reason != DropReason::None {
        {
            let mut s = STATE.lock();
            if drop_reason == DropReason::OffScreen {
                s.drops += 1;
            } else if drop_reason == DropReason::OutOfCombat {
                s.out_of_combat_drops += 1;
            }
        }
        clear();
        return;
    }
    let rem = tab_idle_remaining(active_drag, idle_ms, clear_after);
    {
        let mut s = STATE.lock();
        s.in_combat = in_combat;
        s.remaining = rem;
    }
    hilite(obj_ptr, kind);
    unsafe { CNWCObject::new(obj_ptr).mouse_over(1) };
}

fn fire_at_lock(self_ptr: isize) {
    let app_ptr = app();
    if app_ptr == 0 {
        return;
    }
    let (obj_ptr, _) = resolve_target_ptr(app_ptr, lock());
    if obj_ptr == 0 {
        return;
    }
    let now = clock::monotonic_ms();
    {
        let mut s = STATE.lock();
        s.last_active_ms = now;
        s.remaining = 1.0;
        s.lock_fires += 1;
    }
    mouse_look::target_fire(self_ptr, obj_ptr);
}

fn arm(self_ptr: isize) {
    let mut n = 0i32;
    let state = fns::sdl_get_keyboard_state().map_or(core::ptr::null_mut(), |f| unsafe { f(&mut n) });
    let pending_key = {
        let mut s = STATE.lock();
        let key = s.last_key_down;
        let held = !state.is_null() && key > 0 && key < n && unsafe { *state.add(key as usize) != 0 };
        let pk = if held { key } else { 0 };
        s.pending_key = pk;
        s.pending = self_ptr;
        pk
    };
    if pending_key == 0 {
        if lock() != 0 && !mouse_look::action_held() && mouse_look::takes_an_object(self_ptr) {
            resolve_pending();
        } else {
            STATE.lock().pending = 0;
        }
    }
}

fn resolve_pending() {
    let self_ptr = {
        let mut s = STATE.lock();
        let p = s.pending;
        s.pending = 0;
        p
    };
    let app_ptr = app();
    if self_ptr == 0 || app_ptr == 0 {
        return;
    }
    let intern = unsafe { CClientExoApp::new(app_ptr).internal() };
    if intern.is_null() || unsafe { intern.action_target().ptr != self_ptr } {
        return;
    }
    let has_lock = lock() != 0 && !mouse_look::action_held();
    STATE.lock().release_fires += 1;
    match tab_decide(
        CastMode::Preview,
        has_lock,
        mouse_look::takes_an_object(self_ptr),
        CastEvent::Release,
    ) {
        CastVerdict::FireAtLock => fire_at_lock(self_ptr),
        CastVerdict::FireAtCursor => {
            STATE.lock().cursor_fires += 1;
            mouse_look::aim_assist_resolve(self_ptr);
        }
        _ => {}
    }
}

pub fn on_activate(self_ptr: isize) -> bool {
    if !on() {
        return false;
    }
    STATE.lock().pending = 0;
    let mode_val = match CAST_KNOB.i32_or(0) {
        1 => CastMode::Quick,
        2 => CastMode::Preview,
        _ => CastMode::Normal,
    };
    if mouse_look::action_held() && mode_val == CastMode::Quick {
        return false;
    }
    let has_lock = lock() != 0 && !mouse_look::action_held();
    let takes_obj = mouse_look::takes_an_object(self_ptr);
    match tab_decide(mode_val, has_lock, takes_obj, CastEvent::Open) {
        CastVerdict::FireAtLock => fire_at_lock(self_ptr),
        CastVerdict::FireAtCursor => {
            STATE.lock().cursor_fires += 1;
            mouse_look::aim_assist_resolve(self_ptr);
        }
        CastVerdict::LeaveUp if mode_val == CastMode::Preview => arm(self_ptr),
        _ => {}
    }
    true
}

pub fn vanilla_default_action(self_ptr: isize, obj_ptr: isize) -> i32 {
    if let Some(orig) = unsafe { read_trampoline::<fns::PerformDefaultActionOnObjectFn>(&DEFAULT_ACTION_ORIG) } {
        return unsafe { orig(self_ptr, obj_ptr) };
    }
    if let Some(f) = fns::perform_default_action_on_object() {
        return unsafe { f(self_ptr, obj_ptr) };
    }
    0
}

unsafe extern "C" fn on_default_action(self_ptr: isize, obj_ptr: isize) -> i32 {
    let call_orig = |s: isize, o: isize| -> i32 {
        if let Some(orig) = unsafe { read_trampoline::<fns::PerformDefaultActionOnObjectFn>(&DEFAULT_ACTION_ORIG) } {
            unsafe { orig(s, o) }
        } else {
            0
        }
    };
    if !on() || obj_ptr == 0 || mouse_look::target_fire_in_flight() {
        return call_orig(self_ptr, obj_ptr);
    }
    let app_ptr = app();
    let intern = if app_ptr != 0 {
        unsafe { CClientExoApp::new(app_ptr).internal() }
    } else {
        crate::engine_gen::views::CClientExoAppInternal::new(0)
    };
    let target = CNWCObject::new(obj_ptr);
    let id = unsafe { target.id() };
    if intern.is_null() || unsafe { id == intern.player_creature_id() } {
        return call_orig(self_ptr, obj_ptr);
    }
    let kind = unsafe { target.r#type() };
    let is_cre = kind == TYPE_CREATURE;
    let verdict = tab_click(
        kind,
        is_cre && dead_of(obj_ptr),
        is_cre && hostile_of(obj_ptr),
        FILTER_KNOB.i32_or(0) == 0,
        OBJECTS_KNOB.bool_or(false),
        id == lock(),
        mouse_look::action_held(),
    );
    if verdict == ClickVerdict::Vanilla {
        return call_orig(self_ptr, obj_ptr);
    }
    let mod_ptr = module();
    let area = if mod_ptr != 0 {
        unsafe { CNWCModule::new(mod_ptr).current_area().ptr }
    } else {
        0
    };
    set_lock(id, area);
    STATE.lock().clicks += 1;
    if verdict == ClickVerdict::LockAndVanilla {
        call_orig(self_ptr, obj_ptr)
    } else {
        1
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

/// Tab is also NWN's highlight-all key (`CClientExoAppInternal::HandleTooltip`): swallowing the
/// initial key-down delays highlights and nameplates until the first OS key-repeat arrives
/// (0.5–1 s) and breaks double-tap permanent highlight. Forward Tab so both work immediately;
/// swallow any other rebound cycle key so it does not trigger its stock binding.
#[inline]
const fn should_swallow_cycle_key(sym: i32) -> bool {
    sym != SDL_TAB
}

unsafe extern "C" fn on_win_message(ev: isize) -> i32 {
    if ev == 0 || !on() {
        return unsafe { forward_win(ev) };
    }
    let raw = SdlRawEvent::new(ev);
    let ty = unsafe { raw.ev_type() };
    if ty == SDL_KEYUP {
        let should_resolve = {
            let s = STATE.lock();
            s.pending != 0 && s.pending_key != 0 && unsafe { raw.scancode() == s.pending_key }
        };
        if should_resolve {
            resolve_pending();
        }
        return unsafe { forward_win(ev) };
    }
    if ty != SDL_KEYDOWN || unsafe { raw.repeat() != 0 } {
        return unsafe { forward_win(ev) };
    }
    let sc = unsafe { raw.scancode() };
    let sym = unsafe { raw.sym() };
    let (cycle_code, clear_code, lock_code) = {
        let mut s = STATE.lock();
        if sc < SC_LCTRL || sc > SC_RGUI {
            s.last_key_down = sc;
        }
        (s.cycle_code, s.clear_code, s.lock_code)
    };
    if !ui_input::chord_gate_clear(false, !keyboard_free()) {
        return unsafe { forward_win(ev) };
    }
    if cycle_code != 0 && sym == cycle_code {
        let mods = crate::sdl::raw_mods();
        cycle((mods & SDL_MOD_SHIFT) != 0);
        if should_swallow_cycle_key(sym) {
            return 0;
        }
        return unsafe { forward_win(ev) };
    }
    if clear_code != 0 && sym == clear_code && lock() != 0 {
        clear();
        STATE.lock().clears += 1;
        return 0;
    }
    if lock_code != 0 && sym == lock_code {
        lock_on();
        return 0;
    }
    unsafe { forward_win(ev) }
}

pub fn stats() -> TabTargetStats {
    let s = STATE.lock();
    TabTargetStats {
        ready: u8::from(READY.load(Ordering::Acquire)),
        enabled: u8::from(ENABLED_KNOB.bool_or(false)),
        active: u8::from(on()),
        aim: AIM_MODE.load(Ordering::Acquire) as u8,
        pending: u8::from(s.pending != 0),
        in_combat: u8::from(s.in_combat),
        cast_mode: CAST_KNOB.i32_or(0),
        lock: lock(),
        idle_remaining: s.remaining,
        cycles: s.cycles,
        clicks: s.clicks,
        clears: s.clears,
        drops: s.drops,
        out_of_combat_drops: s.out_of_combat_drops,
        lock_fires: s.lock_fires,
        cursor_fires: s.cursor_fires,
        release_fires: s.release_fires,
    }
}

pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if fns::get_game_object().is_none() {
        return false;
    }
    if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
        return false;
    }
    if !super::require_syms(
        ctx,
        &[
            SymId::WinMessageHandler,
            SymId::PerformDefaultActionOnObject,
            SymId::GuiObjectHitCheck,
            SymId::SdlGetKeyboardState,
            SymId::SdlGetKeyFromName,
            SymId::SdlGetModState,
            SymId::GetGameObject,
            SymId::GetModule,
            SymId::AppManager,
            SymId::HiliteEnemy,
            SymId::HiliteFriend,
            SymId::HiliteNeutral,
            SymId::HilitePlaceable,
            SymId::HiliteDoor,
        ],
        "TabTarget",
    ) {
        return false;
    }
    if !mouse_look::target_fire_ready() {
        ctx.log
            .info("TabTarget: standing down (the action camera's target-mode or pick hooks are not up)");
        return false;
    }
    COL_ENEMY.store(ctx.symbols.resolve(ctx.builds, SymId::HiliteEnemy), Ordering::Release);
    COL_FRIEND.store(ctx.symbols.resolve(ctx.builds, SymId::HiliteFriend), Ordering::Release);
    COL_NEUTRAL.store(ctx.symbols.resolve(ctx.builds, SymId::HiliteNeutral), Ordering::Release);
    COL_PLACEABLE.store(ctx.symbols.resolve(ctx.builds, SymId::HilitePlaceable), Ordering::Release);
    COL_DOOR.store(ctx.symbols.resolve(ctx.builds, SymId::HiliteDoor), Ordering::Release);

    let orig = ctx.hooks.install_sym(
        SymId::PerformDefaultActionOnObject,
        on_default_action as *const () as usize as isize,
    );
    let next = ctx.hooks.chain_sym(
        SymId::WinMessageHandler,
        on_win_message as *const () as usize as isize,
        CHAIN_PRIORITY,
    );
    DEFAULT_ACTION_ORIG.store(
        core::ptr::with_exposed_provenance_mut(orig as usize),
        Ordering::Release,
    );
    NEXT_WIN_MSG.store(next.cast::<c_void>(), Ordering::Release);
    if orig == 0 || next.is_null() {
        ctx.log.info("TabTarget: standing down (a hook install was refused)");
        return false;
    }
    let _ = ctx
        .frames
        .register_native(PHASE_POST_PRESENT, 61, on_frame_end, 0, "TabTarget");
    READY.store(true, Ordering::Release);
    let msg = alloc::format!(
        "TabTarget: ready ({}); hooks PerformDefaultActionOnObject, chained on WinMessageHandler",
        if ENABLED_KNOB.bool_or(false) { "on" } else { "off" }
    );
    ctx.log.info(&msg);
    true
}

pub fn test_swap_default_action_orig(new_fn: usize) -> usize {
    let p = core::ptr::with_exposed_provenance_mut(new_fn);
    DEFAULT_ACTION_ORIG.swap(p, Ordering::AcqRel) as usize
}

pub fn test_set_lock(id: u32) {
    LOCK.store(id, Ordering::Release);
}

pub fn reset_for_test() {
    *STATE.lock() = TabTargetState::new();
    READY.store(false, Ordering::Release);
    LOCK.store(0, Ordering::Release);
    AIM_MODE.store(AIM_NONE as i32, Ordering::Release);
    FRAME_DRAGGING.store(false, Ordering::Release);
    NEXT_WIN_MSG.store(core::ptr::null_mut(), Ordering::Release);
    DEFAULT_ACTION_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    COL_ENEMY.store(0, Ordering::Release);
    COL_FRIEND.store(0, Ordering::Release);
    COL_NEUTRAL.store(0, Ordering::Release);
    COL_PLACEABLE.store(0, Ordering::Release);
    COL_DOOR.store(0, Ordering::Release);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tab_cycle_key_is_not_swallowed_so_highlight_all_stays_instant() {
        assert!(!should_swallow_cycle_key(SDL_TAB));
        assert!(should_swallow_cycle_key(b'q' as i32));
        assert!(should_swallow_cycle_key(b'c' as i32));
    }
}
