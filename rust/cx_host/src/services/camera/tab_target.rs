//! Pure-Rust MMO tab-target state machine & hooks (`managed/Services/Camera/TabTargetService.cs`).
//!
//! Chains `PerformDefaultActionOnObject` (click-to-lock / native click-attack parity),
//! `CPanelPartyMember::HandlePortraitClick` (party-bar lock), `WinMessageHandler` (priority 50),
//! and `FramePhase::PostPresent` (priority 61) for target validation, out-of-combat drop,
//! invalidated-target action queue cleanup, and lock hiliting.

use core::ffi::{CStr, c_char, c_void};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicIsize, AtomicPtr, AtomicU32, Ordering};

use cx_core::camera::solve::{OBJECT_INVALID, sqrt_f32};
use cx_core::camera::tab_target::{
    CANCEL_MASK_BITS, Candidate, CastEvent, CastMode, CastVerdict, ClickVerdict, DOUBLE_CLICK_MS,
    DropReason, MAX_CANDIDATES, SELECT_HOLD_MS, TYPE_CREATURE, TYPE_DOOR, TYPE_PLACEABLE,
    TargetFilter, cancel_mask_add_label, click as tab_click, cycle as tab_cycle,
    decide as tab_decide, effective_cast_mode as tab_effective_cast_mode,
    follow_attack_target as tab_follow_attack_target, idle_remaining as tab_idle_remaining,
    is_double_click_hit as tab_is_double_click_hit, passes_kind as tab_passes_kind,
    pick_nearest_hostile as tab_pick_nearest_hostile,
    should_auto_retarget_on_drop as tab_should_auto_retarget_on_drop,
    should_cancel_queued_action as tab_should_cancel_action,
    should_cycle_on_release as tab_should_cycle_on_release, should_drop as tab_should_drop,
};

use crate::engine::abi::{Vec3, VectorArg};
use crate::platform::clock;
use crate::engine::engine_gen::views::{
    C2DA, CClientExoApp, CGameObject, CGuiInGame, CNWCArea, CNWCCreature, CNWCModule, CNWCObject,
    CNWRules, CPanelActionQueueButton, CPanelPartyMember, CTwoDimArrays,
};
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::game_gate;
use crate::runtime::knobs::KnobRef;
use crate::platform::sdl::{SC_LCTRL, SC_RGUI, SDL_KEYDOWN, SDL_KEYUP, SDL_TAB, SdlRawEvent};
use crate::runtime::service::HostContext;
use crate::services::camera::service::{app, module, player_creature, read_camera_projector};
use crate::services::camera::bridge::keyboard_free;
use crate::services::{read_slot, read_trampoline};
use crate::services::camera::mouse_look;
use crate::services::ui::ui_input;
use crate::engine::symbols;
use crate::platform::sync::SpinMutex;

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
const AI_STATE_ATTACKING: u8 = 2;
const ATTITUDE_NEUTRAL: u8 = 0;
const ATTITUDE_FRIEND: u8 = 1;
const CAMERA_TURN: i32 = 1;
const CAMERA_LOCK: i32 = 2;
const AIM_NONE: u8 = 0;
const AIM_ONCE: u8 = 1;
const AIM_LOCKED: u8 = 2;
const SDL_MOD_SHIFT: i32 = 0x0001 | 0x0002;
const SDL_MOD_CTRL: i32 = 0x0040 | 0x0080;
const PREVIEW_KEY_WINDOW_MS: u64 = 150;
const OFFSCREEN_PARTY_DIST_BIAS: f32 = 10_000.0;
const MAX_TRACKED_TARGETS: usize = 8;
const MAX_ACTION_QUEUE: usize = 64;
const MAX_PARTY_MEMBERS: usize = 64;

static ENABLED_KNOB: KnobRef = KnobRef::new(b"tabtarget.enabled");
static CAST_KNOB: KnobRef = KnobRef::new(b"tabtarget.cast");
static CLICK_ATTACK_KNOB: KnobRef = KnobRef::new(b"tabtarget.clickattack");
static MANUAL_AREA_KNOB: KnobRef = KnobRef::new(b"tabtarget.manualarea");
static AUTO_TARGET_KNOB: KnobRef = KnobRef::new(b"tabtarget.autotarget");
static FILTER_KNOB: KnobRef = KnobRef::new(b"tabtarget.filter");
static PARTY_LOCK_KNOB: KnobRef = KnobRef::new(b"tabtarget.partylock");
static CAMERA_KNOB: KnobRef = KnobRef::new(b"tabtarget.camera");
static OBJECTS_KNOB: KnobRef = KnobRef::new(b"tabtarget.objects");
static RANGE_KNOB: KnobRef = KnobRef::new(b"tabtarget.range");
static CLEAR_AFTER_KNOB: KnobRef = KnobRef::new(b"tabtarget.clearafter");

#[derive(Copy, Clone, Default)]
struct TrackedTarget {
    id: u32,
    requires_hostile: bool,
}

struct TabTargetState {
    lock_area: isize,
    lock_auto: bool,
    explicit_filter: Option<TargetFilter>,
    ring: [u32; MAX_CANDIDATES],
    ring_count: usize,
    ring_filter: u8,
    live_scratch: [Candidate; MAX_CANDIDATES],
    last_ai_target: u32,
    last_ai_area: isize,

    tracked: [TrackedTarget; MAX_TRACKED_TARGETS],
    tracked_area: isize,
    cancel_mask: u64,
    cancel_mask_table: isize,

    pending: isize,
    pending_key: i32,
    last_key_down: i32,
    last_key_down_ms: u64,
    cycle_held_sc: i32,
    cycle_down_ms: u64,
    cycle_reverse: bool,
    cycle_used_mod: bool,
    ally_held_sc: i32,
    ally_down_ms: u64,
    ally_reverse: bool,
    ally_used_mod: bool,
    last_click_id: u32,
    last_click_ms: u64,
    cycle_code: i32,
    ally_code: i32,
    attack_code: i32,
    clear_code: i32,
    lock_code: i32,

    cycles: i32,
    clicks: i32,
    party_locks: i32,
    attack_keys: i32,
    clears: i32,
    drops: i32,
    lock_fires: i32,
    cursor_fires: i32,
    release_fires: i32,
    queue_cancels: i32,
    auto_retargets: i32,

    last_active_ms: u64,
    out_of_combat_drops: i32,
    remaining: f32,
    in_combat: bool,
}

impl TabTargetState {
    const fn new() -> Self {
        Self {
            lock_area: 0,
            lock_auto: false,
            explicit_filter: None,
            ring: [0; MAX_CANDIDATES],
            ring_count: 0,
            ring_filter: 0,
            live_scratch: [Candidate {
                id: 0,
                screen_dist: 0.0,
                range: 0.0,
                hostile: 0,
                kind: 0,
                party: 0,
            }; MAX_CANDIDATES],
            last_ai_target: 0,
            last_ai_area: 0,
            tracked: [TrackedTarget {
                id: 0,
                requires_hostile: false,
            }; MAX_TRACKED_TARGETS],
            tracked_area: 0,
            cancel_mask: 0,
            cancel_mask_table: 0,
            pending: 0,
            pending_key: 0,
            last_key_down: 0,
            last_key_down_ms: 0,
            cycle_held_sc: 0,
            cycle_down_ms: 0,
            cycle_reverse: false,
            cycle_used_mod: false,
            ally_held_sc: 0,
            ally_down_ms: 0,
            ally_reverse: false,
            ally_used_mod: false,
            last_click_id: 0,
            last_click_ms: 0,
            cycle_code: 0,
            ally_code: 0,
            attack_code: 0,
            clear_code: 0,
            lock_code: 0,
            cycles: 0,
            clicks: 0,
            party_locks: 0,
            attack_keys: 0,
            clears: 0,
            drops: 0,
            lock_fires: 0,
            cursor_fires: 0,
            release_fires: 0,
            queue_cancels: 0,
            auto_retargets: 0,
            last_active_ms: 0,
            out_of_combat_drops: 0,
            remaining: 1.0,
            in_combat: false,
        }
    }

    fn track_living(&mut self, id: u32, area: isize, requires_hostile: bool) {
        if id == 0 || id == OBJECT_INVALID || area == 0 {
            return;
        }
        if self.tracked_area != area {
            self.tracked = [TrackedTarget::default(); MAX_TRACKED_TARGETS];
            self.tracked_area = area;
        }
        let mut empty_idx = None;
        for i in 0..MAX_TRACKED_TARGETS {
            if self.tracked[i].id == id {
                self.tracked[i].requires_hostile = requires_hostile;
                return;
            }
            if self.tracked[i].id == 0 && empty_idx.is_none() {
                empty_idx = Some(i);
            }
        }
        if let Some(i) = empty_idx {
            self.tracked[i] = TrackedTarget {
                id,
                requires_hostile,
            };
        } else {
            for i in 1..MAX_TRACKED_TARGETS {
                self.tracked[i - 1] = self.tracked[i];
            }
            self.tracked[MAX_TRACKED_TARGETS - 1] = TrackedTarget {
                id,
                requires_hostile,
            };
        }
    }

    fn clear_tracked(&mut self) {
        self.tracked = [TrackedTarget::default(); MAX_TRACKED_TARGETS];
        self.tracked_area = 0;
        self.cancel_mask_table = 0;
    }

    fn has_tracked(&self) -> bool {
        let mut i = 0;
        while i < MAX_TRACKED_TARGETS {
            if self.tracked[i].id != 0 {
                return true;
            }
            i += 1;
        }
        false
    }
}

static STATE: SpinMutex<TabTargetState> = SpinMutex::new(TabTargetState::new());
static READY: AtomicBool = AtomicBool::new(false);
static PARTY_BAR_READY: AtomicBool = AtomicBool::new(false);
static ACTION_QUEUE_READY: AtomicBool = AtomicBool::new(false);
static LOCK: AtomicU32 = AtomicU32::new(0);
static AIM_MODE: AtomicI32 = AtomicI32::new(AIM_NONE as i32);
static FRAME_DRAGGING: AtomicBool = AtomicBool::new(false);

static NEXT_WIN_MSG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static DEFAULT_ACTION_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PARTY_CLICK_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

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
    pub party_locks: i32,
    pub attack_keys: i32,
    pub clears: i32,
    pub drops: i32,
    pub out_of_combat_drops: i32,
    pub lock_fires: i32,
    pub cursor_fires: i32,
    pub release_fires: i32,
    pub queue_cancels: i32,
    pub auto_retargets: i32,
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
pub fn set_keys(cycle_code: i32, ally_code: i32, attack_code: i32, clear_code: i32, lock_code: i32) {
    let mut s = STATE.lock();
    s.cycle_code = cycle_code;
    s.ally_code = ally_code;
    s.attack_code = attack_code;
    s.clear_code = clear_code;
    s.lock_code = lock_code;
    s.cycle_held_sc = 0;
    s.cycle_used_mod = false;
    s.ally_held_sc = 0;
    s.ally_used_mod = false;
}

#[inline]
fn live_filter() -> TargetFilter {
    TargetFilter::from_i32(FILTER_KNOB.i32_or(0))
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

fn is_party_member(oid: u32) -> bool {
    if oid == 0 || oid == OBJECT_INVALID || !PARTY_BAR_READY.load(Ordering::Acquire) {
        return false;
    }
    let gui = game_gate::in_game_gui() as isize;
    if gui == 0 {
        return false;
    }
    let bar = unsafe { CGuiInGame::new(gui).party_bar_panel() };
    if bar.is_null() {
        return false;
    }
    let count = unsafe { bar.member_count() };
    let items = unsafe { bar.members() as *const isize };
    if count <= 0 || items.is_null() {
        return false;
    }
    let n = (count as usize).min(MAX_PARTY_MEMBERS);
    for i in 0..n {
        let member_ptr = unsafe { *items.add(i) };
        if member_ptr != 0 && unsafe { CPanelPartyMember::new(member_ptr).object_id() } == oid {
            return true;
        }
    }
    false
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

fn set_lock_with(
    id: u32,
    area: isize,
    explicit_filter: Option<TargetFilter>,
    track_creature: Option<bool>,
    auto_acquired: bool,
) {
    let cur = lock();
    if cur != 0 && cur != id {
        un_hilite();
    }
    LOCK.store(id, Ordering::Release);
    if id == 0 {
        AIM_MODE.store(AIM_NONE as i32, Ordering::Release);
        let mut s = STATE.lock();
        s.lock_area = area;
        s.lock_auto = false;
        s.explicit_filter = None;
        s.ring_count = 0;
        s.remaining = 1.0;
        s.in_combat = false;
        s.last_click_id = 0;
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
    if cur != id {
        s.last_click_id = 0;
    }
    s.lock_area = area;
    s.lock_auto = auto_acquired;
    s.explicit_filter = explicit_filter;
    s.last_active_ms = now;
    s.remaining = 1.0;
    if let Some(requires_hostile) = track_creature {
        s.track_living(id, area, requires_hostile);
    }
}

fn clear() {
    {
        let mut s = STATE.lock();
        s.pending = 0;
        s.pending_key = 0;
    }
    set_lock_with(0, 0, None, None, false);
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
    {
        let mut s = STATE.lock();
        s.clear_tracked();
        s.last_ai_target = 0;
        s.last_ai_area = 0;
        s.cycle_held_sc = 0;
        s.cycle_used_mod = false;
        s.ally_held_sc = 0;
        s.ally_used_mod = false;
        s.last_click_id = 0;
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

fn pick_for_filter(
    filter: TargetFilter,
    objects: bool,
    include_offscreen_party: bool,
    held: u32,
    reverse: bool,
) -> (u32, isize, bool) {
    let mod_ptr = module();
    let app_ptr = app();
    if mod_ptr == 0 || app_ptr == 0 {
        return (held, 0, false);
    }
    let m = CNWCModule::new(mod_ptr);
    let cam_ptr = unsafe { m.camera().ptr };
    let area = unsafe { m.current_area().ptr };
    let player = player_creature();
    if cam_ptr == 0 || area == 0 || player == 0 {
        return (held, area, false);
    }
    let Some((proj, cx, cy)) = read_camera_projector(cam_ptr) else {
        return (held, area, false);
    };
    let av = CNWCArea::new(area);
    let n = unsafe { av.object_count() };
    let ids = unsafe { av.object_ids() as *const u32 };
    if n <= 0 || ids.is_null() {
        return (held, area, false);
    }
    let intern = unsafe { CClientExoApp::new(app_ptr).internal() };
    if intern.is_null() {
        return (held, area, false);
    }
    let player_id = unsafe { intern.player_creature_id() };
    let me = unsafe { CNWCObject::new(player).position() };
    let max_range = RANGE_KNOB.f32_or(30.0);

    let mut s = STATE.lock();
    let mut count = 0usize;
    let mut any_party_in_range = false;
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
        let rx = pos.x - me.x;
        let ry = pos.y - me.y;
        let rz = pos.z - me.z;
        let range = sqrt_f32(rx * rx + ry * ry + rz * rz);
        if range > max_range {
            continue;
        }
        let hostile = kind == TYPE_CREATURE && hostile_of(obj_ptr);
        let party = kind == TYPE_CREATURE && is_party_member(id);
        if !tab_passes_kind(id, kind, hostile, party, filter, objects) {
            continue;
        }
        let screen_dist = match proj.screen([pos.x, pos.y, pos.z]) {
            Some(([sx, sy], _))
                if sx >= 0.0 && sy >= 0.0 && sx <= (2 * cx) as f32 && sy <= (2 * cy) as f32 =>
            {
                let dx = sx - cx as f32;
                let dy = sy - cy as f32;
                sqrt_f32(dx * dx + dy * dy)
            }
            _ if include_offscreen_party && party && !hostile => OFFSCREEN_PARTY_DIST_BIAS + range,
            _ => continue,
        };
        if party && !hostile {
            any_party_in_range = true;
        }
        s.live_scratch[count] = Candidate {
            id,
            screen_dist,
            range,
            hostile: u8::from(hostile),
            kind,
            party: u8::from(party),
        };
        count += 1;
    }
    if s.ring_filter != (filter as u8) {
        s.ring_count = 0;
        s.ring_filter = filter as u8;
    }
    let mut ring = s.ring;
    let mut ring_count = s.ring_count;
    let picked = tab_cycle(
        &s.live_scratch[..count],
        filter,
        objects,
        max_range,
        held,
        reverse,
        &mut ring,
        &mut ring_count,
    );
    s.ring = ring;
    s.ring_count = ring_count;
    (picked, area, any_party_in_range)
}

fn creature_tracking_for(app_ptr: isize, id: u32, effective_filter: TargetFilter) -> Option<bool> {
    let (obj_ptr, kind) = resolve_target_ptr(app_ptr, id);
    if obj_ptr == 0 || kind != TYPE_CREATURE {
        return None;
    }
    let hostile = hostile_of(obj_ptr);
    Some(effective_filter == TargetFilter::Hostile && hostile)
}

fn cycle(reverse: bool) {
    let cur = lock();
    let filter = live_filter();
    let objects = OBJECTS_KNOB.bool_or(false);
    let (next_id, area, _) = pick_for_filter(filter, objects, filter == TargetFilter::Party, cur, reverse);
    STATE.lock().cycles += 1;
    if next_id != 0 && next_id != cur {
        let track = creature_tracking_for(app(), next_id, filter);
        set_lock_with(next_id, area, None, track, false);
    } else if next_id != 0 {
        let mut s = STATE.lock();
        s.lock_auto = false;
        s.last_active_ms = clock::monotonic_ms();
    }
}

fn cycle_ally(reverse: bool) {
    let cur = lock();
    let (party_id, area, has_party) = pick_for_filter(TargetFilter::Party, false, true, cur, reverse);
    let (next_id, chosen_filter) = if has_party && party_id != 0 {
        (party_id, TargetFilter::Party)
    } else {
        let (friendly_id, _, _) = pick_for_filter(TargetFilter::Friendly, false, false, cur, reverse);
        (friendly_id, TargetFilter::Friendly)
    };
    STATE.lock().cycles += 1;
    if next_id != 0 && next_id != cur {
        set_lock_with(next_id, area, Some(chosen_filter), Some(false), false);
    } else if next_id != 0 {
        let mut s = STATE.lock();
        s.lock_auto = false;
        s.last_active_ms = clock::monotonic_ms();
    }
}

fn attack_locked() {
    let app_ptr = app();
    if app_ptr == 0 {
        return;
    }
    if lock() == 0 {
        let (next_id, area, _) = pick_for_filter(TargetFilter::Hostile, false, false, 0, false);
        if next_id != 0 {
            set_lock_with(next_id, area, Some(TargetFilter::Hostile), Some(true), false);
        }
    }
    let id = lock();
    if id == 0 {
        return;
    }
    let (obj_ptr, kind) = resolve_target_ptr(app_ptr, id);
    if obj_ptr == 0 {
        return;
    }
    let can_attack = match kind {
        TYPE_CREATURE => !dead_of(obj_ptr) && hostile_of(obj_ptr),
        TYPE_PLACEABLE | TYPE_DOOR => true,
        _ => false,
    };
    if !can_attack {
        return;
    }
    let Some(send_attack) = fns::send_input_attack() else {
        return;
    };
    let Some(msg) = (unsafe { CClientExoApp::new(app_ptr).get_nwc_message() }) else {
        return;
    };
    if msg == 0 {
        return;
    }
    unsafe { send_attack(msg, id) };
    let now = clock::monotonic_ms();
    let mut s = STATE.lock();
    s.last_active_ms = now;
    s.remaining = 1.0;
    s.attack_keys += 1;
}

/// Pure lock-on camera toggle transition: preserves an existing lock instead of replacing it,
/// and only requests a fresh candidate pick when nothing is currently locked.
#[inline]
const fn lock_on_action(current_aim: i32, current_lock: u32) -> (bool, bool) {
    if current_aim == (AIM_LOCKED as i32) {
        (true, false) // release camera lock, do not pick
    } else {
        (false, current_lock == 0) // engage camera lock; pick only when lock == 0
    }
}

fn lock_on() {
    let (release, need_pick) = lock_on_action(AIM_MODE.load(Ordering::Acquire), lock());
    if release {
        AIM_MODE.store(AIM_NONE as i32, Ordering::Release);
        return;
    }
    if need_pick {
        let filter = live_filter();
        let objects = OBJECTS_KNOB.bool_or(false);
        let (next_id, area, _) = pick_for_filter(filter, objects, filter == TargetFilter::Party, 0, false);
        if next_id != 0 {
            let track = creature_tracking_for(app(), next_id, filter);
            set_lock_with(next_id, area, None, track, false);
        }
    }
    if lock() != 0 {
        AIM_MODE.store(AIM_LOCKED as i32, Ordering::Release);
        STATE.lock().last_active_ms = clock::monotonic_ms();
    }
}

/// Lazily builds the bitmask of cancelable rows from the engine's live `actions.2da` `LABEL`
/// column, cached by table pointer (and refreshed across area/table reloads).
fn resolve_cancel_mask() -> u64 {
    let rules_sym = symbols::resolve_sym(SymId::Rules);
    if rules_sym <= 0 {
        return 0;
    }
    let rules = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(rules_sym as usize))
    };
    if rules == 0 {
        return 0;
    }
    let arrays = unsafe { CNWRules::new(rules).two_dim_arrays() };
    if arrays == 0 {
        return 0;
    }
    let table = unsafe { CTwoDimArrays::new(arrays).actions() };
    if table == 0 {
        return 0;
    }
    {
        let s = STATE.lock();
        if s.cancel_mask_table == table {
            return s.cancel_mask;
        }
    }
    let (Some(get_str), Some(exo_init), Some(exo_dtor)) = (
        fns::c2_da_get_c_exo_string_entry(),
        fns::exo_string_init(),
        fns::exo_string_dtor(),
    ) else {
        return 0;
    };
    let raw_rows = unsafe { C2DA::new(table).rows() };
    let count = if raw_rows <= 0 {
        0
    } else {
        (raw_rows as usize).min(CANCEL_MASK_BITS as usize)
    };

    #[repr(C, align(8))]
    struct AlignedExo([u8; 32]);
    let mut col_buf = AlignedExo([0u8; 32]);
    let mut cell_buf = AlignedExo([0u8; 32]);
    let mut col_name = *b"LABEL\0";
    let col_ptr = col_buf.0.as_mut_ptr() as usize as isize;
    let cell_ptr = cell_buf.0.as_mut_ptr() as usize as isize;
    unsafe { exo_init(col_ptr, col_name.as_mut_ptr(), u32::MAX) };

    let mut mask = 0u64;
    for row in 0..count {
        if unsafe { get_str(table, row as i32, col_ptr, cell_ptr) } != 0 {
            let s_ptr = unsafe { *(cell_ptr as *const *const c_char) };
            if !s_ptr.is_null() {
                let bytes = unsafe { CStr::from_ptr(s_ptr).to_bytes() };
                mask = cancel_mask_add_label(mask, row as u16, bytes);
            }
        }
    }
    unsafe {
        exo_dtor(cell_ptr);
        exo_dtor(col_ptr);
    }

    let mut s = STATE.lock();
    s.cancel_mask = mask;
    s.cancel_mask_table = table;
    mask
}

fn cancel_actions_for_target(app_ptr: isize, invalid_id: u32) {
    if invalid_id == 0 || invalid_id == OBJECT_INVALID || !ACTION_QUEUE_READY.load(Ordering::Acquire) {
        return;
    }
    let gui = game_gate::in_game_gui() as isize;
    if gui == 0 {
        return;
    }
    let panel = unsafe { CGuiInGame::new(gui).action_queue_panel() };
    if panel.is_null() {
        return;
    }
    let Some(cancel_fn) = fns::send_input_cancel_action() else {
        return;
    };
    let Some(msg) = (unsafe { CClientExoApp::new(app_ptr).get_nwc_message() }) else {
        return;
    };
    if msg == 0 {
        return;
    }
    let cancel_mask = resolve_cancel_mask();

    let mut to_cancel = [(0u16, 0u16); MAX_ACTION_QUEUE];
    let mut n_cancel = 0usize;

    let mut push_if_match = |btn_ptr: isize| {
        if btn_ptr == 0 || n_cancel >= MAX_ACTION_QUEUE {
            return;
        }
        let btn = CPanelActionQueueButton::new(btn_ptr);
        let tid = unsafe { btn.target_id() };
        let atype = unsafe { btn.action_type() };
        let group = unsafe { btn.group_id() };
        if !tab_should_cancel_action(atype, cancel_mask, tid, invalid_id) {
            return;
        }
        let mut i = 0;
        while i < n_cancel {
            if to_cancel[i] == (atype, group) {
                return;
            }
            i += 1;
        }
        to_cancel[n_cancel] = (atype, group);
        n_cancel += 1;
    };

    let cur = unsafe { panel.current() };
    push_if_match(cur);

    let qcount = unsafe { panel.queued_count() };
    let qitems = unsafe { panel.queued_items() as *const isize };
    if qcount > 0 && !qitems.is_null() {
        let limit = (qcount as usize).min(MAX_ACTION_QUEUE);
        for i in 0..limit {
            let p = unsafe { *qitems.add(i) };
            push_if_match(p);
        }
    }

    if n_cancel > 0 {
        for i in 0..n_cancel {
            let (atype, group) = to_cancel[i];
            unsafe { cancel_fn(msg, atype, group) };
        }
        STATE.lock().queue_cancels += n_cancel as i32;
    }
}

fn check_tracked_queue(app_ptr: isize, mod_ptr: isize) {
    let snapshot = {
        let mut s = STATE.lock();
        if !s.has_tracked() {
            return;
        }
        let area_now = unsafe { CNWCModule::new(mod_ptr).current_area().ptr };
        if area_now == 0 || area_now != s.tracked_area {
            s.clear_tracked();
            return;
        }
        s.tracked
    };
    let mut invalidated = [0u32; MAX_TRACKED_TARGETS];
    let mut n_inv = 0usize;
    for i in 0..MAX_TRACKED_TARGETS {
        let t = snapshot[i];
        if t.id == 0 {
            continue;
        }
        let (obj_ptr, kind) = resolve_target_ptr(app_ptr, t.id);
        let invalid = if obj_ptr == 0 {
            true
        } else if kind == TYPE_CREATURE {
            dead_of(obj_ptr) || (t.requires_hostile && !hostile_of(obj_ptr))
        } else {
            false
        };
        if invalid {
            invalidated[n_inv] = t.id;
            n_inv += 1;
        }
    }
    if n_inv == 0 {
        return;
    }
    {
        let mut s = STATE.lock();
        for j in 0..n_inv {
            let bad = invalidated[j];
            for i in 0..MAX_TRACKED_TARGETS {
                if s.tracked[i].id == bad {
                    s.tracked[i] = TrackedTarget::default();
                }
            }
        }
    }
    for j in 0..n_inv {
        cancel_actions_for_target(app_ptr, invalidated[j]);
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

/// Observe the player's server-streamed attack target (`CNWCCreature::aiState == 2` -> `aiTarget`).
///
/// Resets `last_ai_target` when the player stops attacking or changes areas, leaves it untouched
/// while an attack target is temporarily dead or off-screen (so an off-screen retarget still
/// locks once it enters view and a dead/off-screen target never flickers), and returns
/// `(id, kind, hostile)` when the attack target is live, visible, and on-screen.
fn observe_attack_target(app_ptr: isize, mod_ptr: isize, area_now: isize, player: isize) -> (u32, u8, bool) {
    if area_now == 0 || player == 0 {
        let mut s = STATE.lock();
        s.last_ai_target = 0;
        s.last_ai_area = area_now;
        return (0, 0, false);
    }
    {
        let mut s = STATE.lock();
        if s.last_ai_area != area_now {
            s.last_ai_target = 0;
            s.last_ai_area = area_now;
        }
    }
    let intern = unsafe { CClientExoApp::new(app_ptr).internal() };
    if intern.is_null() {
        STATE.lock().last_ai_target = 0;
        return (0, 0, false);
    }
    let player_id = unsafe { intern.player_creature_id() };
    let cre = CNWCCreature::new(player);
    let attacking = unsafe { cre.ai_state() == AI_STATE_ATTACKING };
    let raw_id = if attacking { unsafe { cre.ai_target() } } else { 0 };
    if raw_id == 0 || raw_id == OBJECT_INVALID || raw_id == player_id {
        STATE.lock().last_ai_target = 0;
        return (0, 0, false);
    }
    let (obj_ptr, kind) = resolve_target_ptr(app_ptr, raw_id);
    if obj_ptr == 0 || unsafe { CNWCObject::new(obj_ptr).visible() == 0 } {
        return (0, 0, false);
    }
    if kind == TYPE_CREATURE && dead_of(obj_ptr) {
        return (0, 0, false);
    }
    if !in_view(mod_ptr, obj_ptr) {
        return (0, 0, false);
    }
    let hostile = kind == TYPE_CREATURE && hostile_of(obj_ptr);
    (raw_id, kind, hostile)
}

/// Pick the nearest living hostile creature in view and within `tabtarget.range` (excluding
/// `exclude_id`), preferring enemies currently in combat.
fn pick_nearest_hostile_live(app_ptr: isize, mod_ptr: isize, area: isize, player: isize, exclude_id: u32) -> u32 {
    if app_ptr == 0 || mod_ptr == 0 || area == 0 || player == 0 {
        return 0;
    }
    let cam_ptr = unsafe { CNWCModule::new(mod_ptr).camera().ptr };
    let Some((proj, cx, cy)) = read_camera_projector(cam_ptr) else {
        return 0;
    };
    let av = CNWCArea::new(area);
    let n = unsafe { av.object_count() };
    let ids = unsafe { av.object_ids() as *const u32 };
    if n <= 0 || ids.is_null() {
        return 0;
    }
    let intern = unsafe { CClientExoApp::new(app_ptr).internal() };
    if intern.is_null() {
        return 0;
    }
    let player_id = unsafe { intern.player_creature_id() };
    let me = unsafe { CNWCObject::new(player).position() };
    let max_range = RANGE_KNOB.f32_or(30.0);

    let mut s = STATE.lock();
    let mut count = 0usize;
    let mut combat_mask = 0u64;
    for i in 0..(n as usize) {
        if count >= MAX_CANDIDATES {
            break;
        }
        let id = unsafe { *ids.add(i) };
        if id == player_id || id == OBJECT_INVALID || id == exclude_id {
            continue;
        }
        let (obj_ptr, kind) = pickable_object(app_ptr, id);
        if obj_ptr == 0 || kind != TYPE_CREATURE || dead_of(obj_ptr) || !hostile_of(obj_ptr) {
            continue;
        }
        let pos = unsafe { CNWCObject::new(obj_ptr).position() };
        let rx = pos.x - me.x;
        let ry = pos.y - me.y;
        let rz = pos.z - me.z;
        let range = sqrt_f32(rx * rx + ry * ry + rz * rz);
        if range > max_range {
            continue;
        }
        let screen_dist = match proj.screen([pos.x, pos.y, pos.z]) {
            Some(([sx, sy], _))
                if sx >= 0.0 && sy >= 0.0 && sx <= (2 * cx) as f32 && sy <= (2 * cy) as f32 =>
            {
                let dx = sx - cx as f32;
                let dy = sy - cy as f32;
                sqrt_f32(dx * dx + dy * dy)
            }
            _ => continue,
        };
        if unsafe { CNWCCreature::new(obj_ptr).combat_state() != 0 } {
            combat_mask |= 1u64 << (count as u64);
        }
        s.live_scratch[count] = Candidate {
            id,
            screen_dist,
            range,
            hostile: 1,
            kind,
            party: 0,
        };
        count += 1;
    }
    tab_pick_nearest_hostile(&s.live_scratch[..count], combat_mask, max_range, exclude_id)
}

unsafe extern "C" fn on_frame_end(_ctx: usize) {
    let mod_ptr = module();
    let app_ptr = app();
    if !on() || mod_ptr == 0 || app_ptr == 0 {
        if lock() != 0 {
            clear();
        }
        let mut s = STATE.lock();
        s.clear_tracked();
        s.last_ai_target = 0;
        s.last_ai_area = 0;
        return;
    }
    check_tracked_queue(app_ptr, mod_ptr);

    let area_now = unsafe { CNWCModule::new(mod_ptr).current_area().ptr };
    let player = player_creature();
    let auto_target = AUTO_TARGET_KNOB.bool_or(true);
    let (live_ai_id, live_ai_kind, live_ai_hostile) = observe_attack_target(app_ptr, mod_ptr, area_now, player);
    if live_ai_id != 0 {
        let cur_id = lock();
        let (cur_auto, prev_ai) = {
            let s = STATE.lock();
            (s.lock_auto, s.last_ai_target)
        };
        let filter_now = live_filter();
        let follow_id = tab_follow_attack_target(
            auto_target,
            filter_now,
            OBJECTS_KNOB.bool_or(false),
            cur_id,
            cur_auto,
            prev_ai,
            live_ai_id,
            live_ai_kind,
            live_ai_hostile,
        );
        STATE.lock().last_ai_target = live_ai_id;
        if follow_id != 0 {
            let track = if live_ai_kind == TYPE_CREATURE {
                Some(filter_now == TargetFilter::Hostile && live_ai_hostile)
            } else {
                None
            };
            set_lock_with(follow_id, area_now, None, track, true);
            STATE.lock().auto_retargets += 1;
        }
    }

    let id = lock();
    if id == 0 {
        return;
    }
    let lock_area = STATE.lock().lock_area;
    if area_now != lock_area {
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
    let party = is_cre && is_party_member(id);
    let in_combat = (player != 0 && unsafe { CNWCCreature::new(player).combat_state() != 0 })
        || (is_cre && unsafe { CNWCCreature::new(obj_ptr).combat_state() != 0 });
    let active_drag = in_combat || FRAME_DRAGGING.load(Ordering::Acquire);
    let now = clock::monotonic_ms();
    let (idle_ms, clear_after, effective_filter) = {
        let mut s = STATE.lock();
        if active_drag {
            s.last_active_ms = now;
        }
        let idle = now.saturating_sub(s.last_active_ms) as i64;
        let ef = s.explicit_filter.unwrap_or_else(live_filter);
        (idle, CLEAR_AFTER_KNOB.f32_or(5.0), ef)
    };
    let allow_offscreen = is_cre && !hostile;
    let drop_reason = tab_should_drop(
        kind,
        dead,
        hostile,
        party,
        effective_filter,
        in_view(mod_ptr, obj_ptr),
        allow_offscreen,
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
        if tab_should_auto_retarget_on_drop(auto_target, drop_reason, kind, hostile, effective_filter) {
            let next_id = if live_ai_id != 0
                && live_ai_id != id
                && live_ai_kind == TYPE_CREATURE
                && live_ai_hostile
            {
                live_ai_id
            } else {
                pick_nearest_hostile_live(app_ptr, mod_ptr, area_now, player, id)
            };
            if next_id != 0 {
                let explicit = match live_filter() {
                    TargetFilter::Hostile | TargetFilter::All => None,
                    _ => Some(TargetFilter::Hostile),
                };
                let track = Some(explicit.unwrap_or_else(live_filter) == TargetFilter::Hostile);
                set_lock_with(next_id, area_now, explicit, track, true);
                {
                    let mut s = STATE.lock();
                    s.auto_retargets += 1;
                    s.in_combat = in_combat;
                    s.remaining = 1.0;
                }
                let (new_ptr, new_kind) = resolve_target_ptr(app_ptr, next_id);
                if new_ptr != 0 {
                    hilite(new_ptr, new_kind);
                    unsafe { CNWCObject::new(new_ptr).mouse_over(1) };
                }
                return;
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
    let now = clock::monotonic_ms();
    let pending_key = {
        let mut s = STATE.lock();
        let key = s.last_key_down;
        let fresh = key > 0 && now.saturating_sub(s.last_key_down_ms) <= PREVIEW_KEY_WINDOW_MS;
        let held = fresh && !state.is_null() && key < n && unsafe { *state.add(key as usize) != 0 };
        let pk = if held { key } else { 0 };
        s.pending_key = pk;
        s.pending = self_ptr;
        pk
    };
    if pending_key == 0 {
        let manual_area = MANUAL_AREA_KNOB.bool_or(false);
        let allows_ground = mouse_look::allows_ground(self_ptr);
        let fire_obj = mouse_look::takes_an_object(self_ptr) && !(manual_area && allows_ground);
        if lock() != 0 && !mouse_look::action_held() && fire_obj {
            resolve_pending();
        } else {
            STATE.lock().pending = 0;
        }
    }
}

/// Whether a "Quick with preview" cast waits for its key to come up: the aim is where the camera looks, not a click.
pub fn preview_pending() -> bool {
    STATE.lock().pending != 0
}

fn resolve_pending() {
    let self_ptr = {
        let mut s = STATE.lock();
        let p = s.pending;
        s.pending = 0;
        s.pending_key = 0;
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
    let manual_area = MANUAL_AREA_KNOB.bool_or(false);
    STATE.lock().release_fires += 1;
    match tab_decide(
        CastMode::Preview,
        has_lock,
        mouse_look::takes_an_object(self_ptr),
        mouse_look::allows_ground(self_ptr),
        manual_area,
        CastEvent::Release,
    ) {
        CastVerdict::FireAtLock => fire_at_lock(self_ptr),
        CastVerdict::FireAtCursor => {
            STATE.lock().cursor_fires += 1;
            mouse_look::resolve_cursor_or_self(self_ptr);
        }
        _ => {}
    }
}

#[inline]
fn is_scancode_down(state: *const u8, len: i32, sc: i32) -> bool {
    if state.is_null() {
        return sc > 0;
    }
    sc > 0 && sc < len && unsafe { *state.add(sc as usize) != 0 }
}

/// Returns true when a target-selection key (`CycleKey` or `AllyKey`) is currently held down,
/// marking the active hold as consumed so releasing it does not cycle targets. Self-heals stale
/// scancode state against `SDL_GetKeyboardState` if a key-up was lost across focus changes.
pub fn consume_select_hold() -> bool {
    let mut n = 0i32;
    let state = fns::sdl_get_keyboard_state().map_or(core::ptr::null(), |f| unsafe { f(&mut n) as *const u8 });
    let mut s = STATE.lock();
    let mut held = false;
    if s.cycle_held_sc > 0 {
        if is_scancode_down(state, n, s.cycle_held_sc) {
            s.cycle_used_mod = true;
            held = true;
        } else {
            s.cycle_held_sc = 0;
            s.cycle_used_mod = false;
        }
    }
    if s.ally_held_sc > 0 {
        if is_scancode_down(state, n, s.ally_held_sc) {
            s.ally_used_mod = true;
            held = true;
        } else {
            s.ally_held_sc = 0;
            s.ally_used_mod = false;
        }
    }
    held
}

pub fn on_activate(self_ptr: isize) -> bool {
    if !on() {
        return false;
    }
    {
        let mut s = STATE.lock();
        s.pending = 0;
        s.pending_key = 0;
    }
    let mode_val = match CAST_KNOB.i32_or(1) {
        1 => CastMode::Quick,
        2 => CastMode::Preview,
        _ => CastMode::Normal,
    };
    if mouse_look::action_held() && mode_val == CastMode::Quick {
        return false;
    }
    let has_lock = lock() != 0 && !mouse_look::action_held();
    let select_held = has_lock && consume_select_hold();
    let eff_mode = tab_effective_cast_mode(mode_val, select_held);
    let takes_obj = mouse_look::takes_an_object(self_ptr);
    let allows_gnd = mouse_look::allows_ground(self_ptr);
    let manual_area = MANUAL_AREA_KNOB.bool_or(false);
    match tab_decide(eff_mode, has_lock, takes_obj, allows_gnd, manual_area, CastEvent::Open) {
        CastVerdict::FireAtLock => fire_at_lock(self_ptr),
        CastVerdict::FireAtCursor => {
            STATE.lock().cursor_fires += 1;
            mouse_look::resolve_cursor_or_self(self_ptr);
        }
        CastVerdict::LeaveUp if eff_mode == CastMode::Preview => arm(self_ptr),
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
        crate::engine::engine_gen::views::CClientExoAppInternal::new(0)
    };
    let target = CNWCObject::new(obj_ptr);
    let id = unsafe { target.id() };
    if intern.is_null() || unsafe { id == intern.player_creature_id() } {
        return call_orig(self_ptr, obj_ptr);
    }
    let kind = unsafe { target.r#type() };
    let is_cre = kind == TYPE_CREATURE;
    let dead = is_cre && dead_of(obj_ptr);
    let hostile = is_cre && hostile_of(obj_ptr);
    let party = is_cre && is_party_member(id);
    let filter = live_filter();
    let now = clock::monotonic_ms();
    let already_locked = id == lock();
    let double_click = {
        let s = STATE.lock();
        tab_is_double_click_hit(s.last_click_id, id, now.saturating_sub(s.last_click_ms), DOUBLE_CLICK_MS)
    };
    let verdict = tab_click(
        kind,
        dead,
        hostile,
        party,
        filter,
        OBJECTS_KNOB.bool_or(false),
        already_locked,
        double_click,
        mouse_look::action_held(),
        CLICK_ATTACK_KNOB.bool_or(true),
    );
    if verdict == ClickVerdict::Vanilla {
        STATE.lock().last_click_id = 0;
        return call_orig(self_ptr, obj_ptr);
    }
    let mod_ptr = module();
    let area = if mod_ptr != 0 {
        unsafe { CNWCModule::new(mod_ptr).current_area().ptr }
    } else {
        0
    };
    let track = if is_cre {
        Some(filter == TargetFilter::Hostile && hostile)
    } else {
        None
    };
    set_lock_with(id, area, None, track, false);
    {
        let mut s = STATE.lock();
        s.clicks += 1;
        if already_locked && double_click {
            s.last_click_id = 0;
        } else {
            s.last_click_id = id;
            s.last_click_ms = now;
        }
    }
    if verdict == ClickVerdict::LockAndVanilla {
        call_orig(self_ptr, obj_ptr)
    } else {
        1
    }
}

unsafe extern "C" fn on_party_portrait_click(this_ptr: isize) {
    let call_orig = |p: isize| {
        if let Some(orig) = unsafe { read_trampoline::<fns::PartyMemberPortraitClickFn>(&PARTY_CLICK_ORIG) } {
            unsafe { orig(p) };
        }
    };
    if !on()
        || this_ptr == 0
        || !PARTY_LOCK_KNOB.bool_or(true)
        || (crate::platform::sdl::raw_mods() & SDL_MOD_CTRL) != 0
    {
        call_orig(this_ptr);
        return;
    }
    let app_ptr = app();
    let mod_ptr = module();
    if app_ptr == 0 || mod_ptr == 0 {
        call_orig(this_ptr);
        return;
    }
    let oid = unsafe { CPanelPartyMember::new(this_ptr).object_id() };
    let intern = unsafe { CClientExoApp::new(app_ptr).internal() };
    if intern.is_null() || unsafe { oid == intern.player_creature_id() } {
        call_orig(this_ptr);
        return;
    }
    let (obj_ptr, kind) = resolve_target_ptr(app_ptr, oid);
    if obj_ptr == 0 || kind != TYPE_CREATURE || dead_of(obj_ptr) {
        call_orig(this_ptr);
        return;
    }
    let area = unsafe { CNWCModule::new(mod_ptr).current_area().ptr };
    if area == 0 {
        call_orig(this_ptr);
        return;
    }
    // A dominated/PvP party member is temporarily hostile; lock under All so the lock holds
    // instead of dropping next frame under Party filter, while keeping offscreen lock gated on !hostile.
    let explicit = if hostile_of(obj_ptr) {
        TargetFilter::All
    } else {
        TargetFilter::Party
    };
    set_lock_with(oid, area, Some(explicit), Some(false), false);
    let mut s = STATE.lock();
    s.clicks += 1;
    s.party_locks += 1;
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
        let sc = unsafe { raw.scancode() };
        let now = clock::monotonic_ms();
        let (should_resolve, cycle_on_up, ally_on_up) = {
            let mut s = STATE.lock();
            if s.last_key_down == sc {
                s.last_key_down = 0;
            }
            let resolve = s.pending != 0 && s.pending_key != 0 && sc == s.pending_key;
            let cyc = if s.cycle_held_sc != 0 && sc == s.cycle_held_sc {
                let used = s.cycle_used_mod;
                let down_ms = s.cycle_down_ms;
                let rev = s.cycle_reverse;
                s.cycle_held_sc = 0;
                s.cycle_used_mod = false;
                if tab_should_cycle_on_release(used, now.saturating_sub(down_ms), SELECT_HOLD_MS) {
                    Some(rev)
                } else {
                    None
                }
            } else {
                None
            };
            let ally = if s.ally_held_sc != 0 && sc == s.ally_held_sc {
                let used = s.ally_used_mod;
                let down_ms = s.ally_down_ms;
                let rev = s.ally_reverse;
                s.ally_held_sc = 0;
                s.ally_used_mod = false;
                if tab_should_cycle_on_release(used, now.saturating_sub(down_ms), SELECT_HOLD_MS) {
                    Some(rev)
                } else {
                    None
                }
            } else {
                None
            };
            (resolve, cyc, ally)
        };
        if should_resolve {
            resolve_pending();
        }
        if (cycle_on_up.is_some() || ally_on_up.is_some()) && ui_input::chord_gate_clear(false, !keyboard_free()) {
            if let Some(rev) = cycle_on_up {
                cycle(rev);
            }
            if let Some(rev) = ally_on_up {
                cycle_ally(rev);
            }
        }
        return unsafe { forward_win(ev) };
    }
    if ty != SDL_KEYDOWN {
        return unsafe { forward_win(ev) };
    }
    let sc = unsafe { raw.scancode() };
    let sym = unsafe { raw.sym() };
    if unsafe { raw.repeat() != 0 } {
        let swallow_repeat = {
            let s = STATE.lock();
            should_swallow_cycle_key(sym)
                && ((s.cycle_held_sc != 0 && sc == s.cycle_held_sc)
                    || (s.ally_held_sc != 0 && sc == s.ally_held_sc))
        };
        if swallow_repeat {
            return 0;
        }
        return unsafe { forward_win(ev) };
    }
    let (cycle_code, ally_code, attack_code, clear_code, lock_code) = {
        let mut s = STATE.lock();
        let is_tab_key = (s.cycle_code != 0 && sym == s.cycle_code)
            || (s.ally_code != 0 && sym == s.ally_code)
            || (s.attack_code != 0 && sym == s.attack_code)
            || (s.clear_code != 0 && sym == s.clear_code)
            || (s.lock_code != 0 && sym == s.lock_code);
        if !is_tab_key && (sc < SC_LCTRL || sc > SC_RGUI) {
            s.last_key_down = sc;
            s.last_key_down_ms = clock::monotonic_ms();
        }
        (s.cycle_code, s.ally_code, s.attack_code, s.clear_code, s.lock_code)
    };
    if ui_input::claimed(raw) || !ui_input::chord_gate_clear(false, !keyboard_free()) {
        return unsafe { forward_win(ev) };
    }
    if cycle_code != 0 && sym == cycle_code {
        let reverse = (crate::platform::sdl::raw_mods() & SDL_MOD_SHIFT) != 0;
        let now = clock::monotonic_ms();
        {
            let mut s = STATE.lock();
            s.cycle_held_sc = sc;
            s.cycle_down_ms = now;
            s.cycle_reverse = reverse;
            s.cycle_used_mod = false;
        }
        if should_swallow_cycle_key(sym) {
            return 0;
        }
        return unsafe { forward_win(ev) };
    }
    if ally_code != 0 && sym == ally_code {
        let reverse = (crate::platform::sdl::raw_mods() & SDL_MOD_SHIFT) != 0;
        let now = clock::monotonic_ms();
        {
            let mut s = STATE.lock();
            s.ally_held_sc = sc;
            s.ally_down_ms = now;
            s.ally_reverse = reverse;
            s.ally_used_mod = false;
        }
        if should_swallow_cycle_key(sym) {
            return 0;
        }
        return unsafe { forward_win(ev) };
    }
    if attack_code != 0 && sym == attack_code {
        attack_locked();
        return 0;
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
        cast_mode: CAST_KNOB.i32_or(1),
        lock: lock(),
        idle_remaining: s.remaining,
        cycles: s.cycles,
        clicks: s.clicks,
        party_locks: s.party_locks,
        attack_keys: s.attack_keys,
        clears: s.clears,
        drops: s.drops,
        out_of_combat_drops: s.out_of_combat_drops,
        lock_fires: s.lock_fires,
        cursor_fires: s.cursor_fires,
        release_fires: s.release_fires,
        queue_cancels: s.queue_cancels,
        auto_retargets: s.auto_retargets,
    }
}

pub fn init(ctx: &mut HostContext<'_>) -> bool {
    if fns::get_game_object().is_none() {
        return false;
    }
    if !ctx.builds.require_classes(&REQUIRED_CLASSES) {
        return false;
    }
    if !crate::services::require_syms(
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

    let party_ok = ctx
        .builds
        .require_classes(&["CGuiInGame", "CPanelPartyBar", "CPanelPartyMember"]);
    PARTY_BAR_READY.store(party_ok, Ordering::Release);
    if party_ok && ctx.symbols.resolve(ctx.builds, SymId::PartyMemberPortraitClick) > 0 {
        let p_orig = ctx.hooks.install_sym(
            SymId::PartyMemberPortraitClick,
            on_party_portrait_click as *const () as usize as isize,
        );
        if p_orig > 0 {
            PARTY_CLICK_ORIG.store(
                core::ptr::with_exposed_provenance_mut(p_orig as usize),
                Ordering::Release,
            );
        }
    }

    let aq_ok = ctx.builds.require_classes(&[
        "CGuiInGame",
        "CPanelActionQueue",
        "CPanelActionQueueButton",
        "CNWRules",
        "CTwoDimArrays",
        "C2DA",
    ]) && fns::get_nwc_message().is_some()
        && fns::send_input_cancel_action().is_some();
    ACTION_QUEUE_READY.store(aq_ok, Ordering::Release);

    let _ = ctx
        .frames
        .register_native(PHASE_POST_PRESENT, 61, on_frame_end, 0, "TabTarget");
    READY.store(true, Ordering::Release);
    let msg = alloc::format!(
        "TabTarget: ready ({}); hooks PerformDefaultActionOnObject{}, chained on WinMessageHandler",
        if ENABLED_KNOB.bool_or(false) { "on" } else { "off" },
        if !PARTY_CLICK_ORIG.load(Ordering::Acquire).is_null() {
            " + HandlePortraitClick"
        } else {
            ""
        }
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
    PARTY_BAR_READY.store(false, Ordering::Release);
    ACTION_QUEUE_READY.store(false, Ordering::Release);
    LOCK.store(0, Ordering::Release);
    AIM_MODE.store(AIM_NONE as i32, Ordering::Release);
    FRAME_DRAGGING.store(false, Ordering::Release);
    NEXT_WIN_MSG.store(core::ptr::null_mut(), Ordering::Release);
    DEFAULT_ACTION_ORIG.store(core::ptr::null_mut(), Ordering::Release);
    PARTY_CLICK_ORIG.store(core::ptr::null_mut(), Ordering::Release);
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

    #[test]
    fn lock_on_preserves_existing_lock_and_picks_only_when_empty() {
        assert_eq!(lock_on_action(AIM_NONE as i32, 42), (false, false));
        assert_eq!(lock_on_action(AIM_ONCE as i32, 42), (false, false));
        assert_eq!(lock_on_action(AIM_NONE as i32, 0), (false, true));
        assert_eq!(lock_on_action(AIM_LOCKED as i32, 42), (true, false));
    }

    #[test]
    fn tracked_ring_dedups_and_resets_on_area_change() {
        let mut s = TabTargetState::new();
        assert!(!s.has_tracked());
        s.track_living(10, 0x100, true);
        s.track_living(20, 0x100, false);
        s.track_living(10, 0x100, false);
        assert!(s.has_tracked());
        assert_eq!(s.tracked[0].id, 10);
        assert!(!s.tracked[0].requires_hostile);
        assert_eq!(s.tracked[1].id, 20);
        // Area change wipes previous area's tracked ids
        s.track_living(30, 0x200, true);
        assert_eq!(s.tracked[0].id, 30);
        assert_eq!(s.tracked[1].id, 0);
    }

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn consume_select_hold_marks_both_hostile_and_ally_holds_and_clears_on_set_keys() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        assert!(!consume_select_hold());
        {
            let mut s = STATE.lock();
            s.cycle_held_sc = 43;
            s.cycle_used_mod = false;
        }
        assert!(consume_select_hold());
        assert!(STATE.lock().cycle_used_mod);

        set_keys(SDL_TAB, b'v' as i32, 0, 0, 0);
        assert!(!consume_select_hold());
        {
            let mut s = STATE.lock();
            s.ally_held_sc = 25;
            s.ally_used_mod = false;
        }
        assert!(consume_select_hold());
        assert!(STATE.lock().ally_used_mod);
        reset_for_test();
    }

    #[test]
    fn clear_preserves_last_ai_target_while_reset_wipes_it() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        set_lock_with(10, 0x100, None, None, true);
        {
            let mut s = STATE.lock();
            s.last_ai_target = 10;
            s.last_ai_area = 0x100;
        }
        assert_eq!(lock(), 10);
        assert!(STATE.lock().lock_auto);

        // Manual clear drops the lock and lock_auto, but retains last_ai_target so on_frame_end
        // does not immediately re-lock the same attack target on the next frame.
        clear();
        assert_eq!(lock(), 0);
        {
            let s = STATE.lock();
            assert!(!s.lock_auto);
            assert_eq!(s.last_ai_target, 10);
        }

        // Follow-attack decision stays quiet for the same attack target (10) after manual clear,
        // then re-engages once combat switches to a new enemy (20).
        let prev = STATE.lock().last_ai_target;
        assert_eq!(
            tab_follow_attack_target(true, TargetFilter::Hostile, false, lock(), false, prev, 10, TYPE_CREATURE, true),
            0
        );
        assert_eq!(
            tab_follow_attack_target(true, TargetFilter::Hostile, false, lock(), false, prev, 20, TYPE_CREATURE, true),
            20
        );

        reset_for_test();
        assert_eq!(STATE.lock().last_ai_target, 0);
        assert_eq!(STATE.lock().last_ai_area, 0);
    }
}
