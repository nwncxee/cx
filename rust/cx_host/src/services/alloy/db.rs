//! Live pure-Rust `RustService` implementations and runtime state hosts for Phase 17 Slice 5
//! (`alloy_db`):
//! - `DbTriggersRustService` (`managed/Alloy/Db/DbTriggers.cs`)
//! - `EditSelectRustService` (`managed/Alloy/Db/EditSelect.cs`)
//! - `door_cache` epoch-safe `DoorFadeTable` host (`managed/Alloy/Scene/DoorFade.cs`)
//! - `text_pool` generational `TextSlotPool` host (`managed/Alloy/Db/TextSlots.cs`)

use core::sync::atomic::{AtomicBool, AtomicI64, AtomicUsize, Ordering};

use cx_core::alloy::db::{
    DOOR_MAX_CACHE, DOOR_MAX_OBJECTS, DoorFadeTable, EditSelectState, TEXT_POOL_MAX_CAP,
    TRIGGER_MAX_SLOTS, TextSlotPool, TriggerRegistry, edit_clear_collapsed_anchor,
    edit_state_on_focus_change, edit_state_on_mouse_down, edit_state_on_mouse_up,
    trigger_next_synthetic_id,
};

use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

// ===========================================================================
// 1. DbTriggersRustService
// ===========================================================================

static TRIGGERS_ARMED: AtomicBool = AtomicBool::new(false);
static TRIGGERS_SYNTH_ID: AtomicI64 = AtomicI64::new(0);
static TRIGGERS_REG: LazyGlobal<SpinMutex<TriggerRegistry>> = LazyGlobal::new();

#[inline]
fn triggers_lock() -> &'static SpinMutex<TriggerRegistry> {
    TRIGGERS_REG.get_or_init(|| SpinMutex::new(TriggerRegistry::new(TRIGGER_MAX_SLOTS)))
}

/// Live `RustService` backing `CX.Alloy.Db.DbTriggersService`.
pub struct DbTriggersRustService;

impl RustService for DbTriggersRustService {
    fn name(&self) -> &'static str {
        "DbTriggers"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let _ = triggers_lock();
        TRIGGERS_ARMED.store(true, Ordering::Release);
        ctx.log
            .info("DbTriggers: Rust trigger registry and service armed");
        Ok(())
    }
}

/// Whether `DbTriggersRustService` has been initialized.
#[inline]
pub fn triggers_is_armed() -> bool {
    TRIGGERS_ARMED.load(Ordering::Acquire)
}

/// Insert or update a trigger entry in the verified Rust trigger registry.
#[inline]
pub fn triggers_upsert(ptr: usize, raw_verts: i32, highlight: bool) -> bool {
    triggers_lock().lock().upsert(ptr, raw_verts, highlight)
}

/// Remove a trigger entry by native pointer.
#[inline]
pub fn triggers_remove(ptr: usize) -> bool {
    triggers_lock().lock().remove(ptr)
}

/// Update highlight status for a tracked trigger.
#[inline]
pub fn triggers_set_highlight(ptr: usize, enabled: bool) -> bool {
    triggers_lock().lock().set_highlight(ptr, enabled)
}

/// Clear all tracked triggers on area/scene reset.
#[inline]
pub fn triggers_clear() {
    triggers_lock().lock().clear();
}

/// Current number of tracked triggers.
#[inline]
pub fn triggers_count() -> usize {
    triggers_lock().lock().ptrs.len()
}

/// Monotonic mutation version of the trigger registry.
#[inline]
pub fn triggers_version() -> u64 {
    triggers_lock().lock().version
}

/// Allocate the next monotonic negative synthetic trigger pointer (collision-free across removals).
#[inline]
pub fn triggers_next_synthetic_id() -> i64 {
    let mut cur = TRIGGERS_SYNTH_ID.load(Ordering::Acquire);
    loop {
        if cur <= i64::MIN + 1 {
            return i64::MIN;
        }
        let mut next = cur;
        let id = trigger_next_synthetic_id(&mut next);
        match TRIGGERS_SYNTH_ID.compare_exchange_weak(
            cur,
            next,
            Ordering::AcqRel,
            Ordering::Acquire,
        ) {
            Ok(_) => return id,
            Err(observed) => cur = observed,
        }
    }
}

// ===========================================================================
// 2. EditSelectRustService
// ===========================================================================

struct EditRuntime {
    state: EditSelectState,
    focused_edit: usize,
}

static EDIT_ARMED: AtomicBool = AtomicBool::new(false);
static EDIT_ENABLED: AtomicBool = AtomicBool::new(true);
static EDIT_GUI_MAN: AtomicUsize = AtomicUsize::new(0);
static EDIT_RT: LazyGlobal<SpinMutex<EditRuntime>> = LazyGlobal::new();

#[inline]
fn edit_lock() -> &'static SpinMutex<EditRuntime> {
    EDIT_RT.get_or_init(|| {
        SpinMutex::new(EditRuntime {
            state: EditSelectState {
                anchor: -1,
                dragging: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            },
            focused_edit: 0,
        })
    })
}

/// Live `RustService` backing `CX.Alloy.Db.EditSelectService`.
pub struct EditSelectRustService;

impl RustService for EditSelectRustService {
    fn name(&self) -> &'static str {
        "EditSelect"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let _ = edit_lock();
        EDIT_ARMED.store(true, Ordering::Release);
        ctx.log
            .info("EditSelect: Rust selection state service armed");
        Ok(())
    }
}

/// Whether `EditSelectRustService` has been initialized.
#[inline]
pub fn edit_is_armed() -> bool {
    EDIT_ARMED.load(Ordering::Acquire)
}

/// Read or update whether edit selection is active.
#[inline]
pub fn edit_enabled() -> bool {
    EDIT_ENABLED.load(Ordering::Acquire)
}

#[inline]
pub fn edit_set_enabled(v: bool) {
    EDIT_ENABLED.store(v, Ordering::Release);
}

/// Record resolved `CGuiMan*` pointer if captured by the host.
#[inline]
pub fn edit_set_gui_man(ptr: usize) {
    EDIT_GUI_MAN.store(ptr, Ordering::Release);
}

#[inline]
pub fn edit_gui_man() -> usize {
    EDIT_GUI_MAN.load(Ordering::Acquire)
}

/// Update focused edit box pointer and clear selection/drag state.
#[inline]
pub fn edit_on_focus(edit_ptr: usize) {
    let mut rt = edit_lock().lock();
    rt.focused_edit = edit_ptr;
    edit_state_on_focus_change(&mut rt.state);
}

/// Currently focused edit box pointer (`0` when none).
#[inline]
pub fn edit_focused() -> usize {
    edit_lock().lock().focused_edit
}

/// Apply mouse-down transition and return updated `EditSelectState`.
#[inline]
pub fn edit_on_mouse_down(caret: i32, shift: bool) -> EditSelectState {
    let safe_caret = if caret < 0 { 0 } else { caret };
    let mut rt = edit_lock().lock();
    edit_state_on_mouse_down(&mut rt.state, safe_caret, shift);
    rt.state
}

/// Apply mouse-up transition (clearing drag and collapsing stale anchor).
#[inline]
pub fn edit_on_mouse_up(caret: i32, total: i32) -> EditSelectState {
    let mut rt = edit_lock().lock();
    edit_state_on_mouse_up(&mut rt.state, caret, total);
    rt.state
}

/// Snapshot current `EditSelectState`.
#[inline]
pub fn edit_get_state() -> EditSelectState {
    edit_lock().lock().state
}

/// Explicitly set selection anchor (clamped to `>= -1`).
#[inline]
pub fn edit_set_anchor(anchor: i32) {
    let mut rt = edit_lock().lock();
    rt.state.anchor = if anchor < -1 { -1 } else { anchor };
}

/// Collapse anchor if equal to caret or past total, returning the resulting anchor.
#[inline]
pub fn edit_clear_collapsed(caret: i32, total: i32) -> i32 {
    let mut rt = edit_lock().lock();
    let next = edit_clear_collapsed_anchor(rt.state.anchor, caret, total);
    rt.state.anchor = next;
    next
}

// ===========================================================================
// 3. Epoch-Safe DoorFadeTable Host (`DoorFade`)
// ===========================================================================

static DOOR_TABLE: LazyGlobal<SpinMutex<DoorFadeTable>> = LazyGlobal::new();

#[inline]
fn door_table_lock() -> &'static SpinMutex<DoorFadeTable> {
    DOOR_TABLE.get_or_init(|| SpinMutex::new(DoorFadeTable::new(DOOR_MAX_CACHE, DOOR_MAX_OBJECTS)))
}

/// Reset all tracked door cache mappings for a new scene/area epoch.
#[inline]
pub fn door_cache_reset(scene_epoch: u64) {
    door_table_lock().lock().reset_for_scene(scene_epoch);
}

/// Track `obj` in the bijective door cache table, returning its slot index (`0..DOOR_MAX_CACHE`)
/// or `-1` if full/out-of-range.
#[inline]
pub fn door_cache_track(obj: usize) -> i32 {
    let slot = door_table_lock().lock().track(obj);
    if slot == usize::MAX || slot > i32::MAX as usize {
        -1
    } else {
        slot as i32
    }
}

/// Untrack `obj` in O(1), returning `true` if it was tracked.
#[inline]
pub fn door_cache_untrack(obj: usize) -> bool {
    door_table_lock().lock().untrack(obj)
}

/// Look up `obj`'s cache slot index, or `-1` if absent.
#[inline]
pub fn door_cache_lookup(obj: usize) -> i32 {
    let slot = door_table_lock().lock().lookup(obj);
    if slot == usize::MAX || slot > i32::MAX as usize {
        -1
    } else {
        slot as i32
    }
}

/// Number of currently active door cache slots.
#[inline]
pub fn door_cache_active_count() -> usize {
    door_table_lock().lock().active_count
}

/// Current scene epoch tracked by `DoorFadeTable`.
#[inline]
pub fn door_cache_scene_epoch() -> u64 {
    door_table_lock().lock().scene_epoch
}

// ===========================================================================
// 4. Generational TextSlotPool Host (`TextSlots`)
// ===========================================================================

static TEXT_POOL: LazyGlobal<SpinMutex<TextSlotPool>> = LazyGlobal::new();

#[inline]
fn text_pool_lock() -> &'static SpinMutex<TextSlotPool> {
    TEXT_POOL.get_or_init(|| SpinMutex::new(TextSlotPool::new(TEXT_POOL_MAX_CAP)))
}

/// Allocate a generational text-slot handle (`0` if full).
#[inline]
pub fn text_pool_alloc() -> u32 {
    text_pool_lock().lock().alloc()
}

/// Validate a generational text-slot handle.
#[inline]
pub fn text_pool_valid(handle: u32) -> bool {
    text_pool_lock().lock().valid(handle)
}

/// Free a generational text-slot handle (rejects double-free & stale ABA handles).
#[inline]
pub fn text_pool_free(handle: u32) -> bool {
    text_pool_lock().lock().free(handle)
}

/// Live slot count in `TextSlotPool`.
#[inline]
pub fn text_pool_live_count() -> usize {
    text_pool_lock().lock().live_count
}

/// Reset all global `alloy_db` service state (unit tests only).
#[cfg(test)]
pub fn reset_for_test() {
    TRIGGERS_ARMED.store(false, Ordering::Release);
    TRIGGERS_SYNTH_ID.store(0, Ordering::Release);
    triggers_lock().lock().clear();

    EDIT_ARMED.store(false, Ordering::Release);
    EDIT_ENABLED.store(true, Ordering::Release);
    EDIT_GUI_MAN.store(0, Ordering::Release);
    edit_on_focus(0);

    door_cache_reset(0);
    *text_pool_lock().lock() = TextSlotPool::new(TEXT_POOL_MAX_CAP);
}

// ===========================================================================
// Unit Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::platform::image::ImageIdentity;
    use crate::runtime::service::{HostRuntime, RustService};

    fn test_runtime() -> HostRuntime {
        let id = ImageIdentity {
            key: alloc::string::String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        )
    }

    #[test]
    fn alloy_db_services_init_and_state_lifecycle() {
        reset_for_test();
        let mut rt = test_runtime();
        let mut trig_svc = DbTriggersRustService;
        let mut edit_svc = EditSelectRustService;
        let mut svcs: [&mut dyn RustService; 2] = [&mut trig_svc, &mut edit_svc];
        assert_eq!(rt.init_services(&mut svcs, &NullLogSink), 2);
        assert!(triggers_is_armed());
        assert!(edit_is_armed());

        // Trigger registry & monotonic synthetic ids.
        let v0 = triggers_version();
        assert!(triggers_upsert(0x1000, 9, false));
        assert!(triggers_set_highlight(0x1000, true));
        assert_eq!(triggers_count(), 1);
        assert!(triggers_version() > v0);
        assert!(triggers_remove(0x1000));
        assert_eq!(triggers_count(), 0);
        let id1 = triggers_next_synthetic_id();
        let id2 = triggers_next_synthetic_id();
        assert!(id1 < 0 && id2 == id1 - 1);

        // EditSelect state transitions.
        edit_on_focus(0x2000);
        assert_eq!(edit_focused(), 0x2000);
        let st1 = edit_on_mouse_down(5, false);
        assert_eq!((st1.anchor, st1.dragging), (5, 1));
        let st2 = edit_on_mouse_up(5, 10);
        assert_eq!((st2.anchor, st2.dragging), (-1, 0));

        // DoorFadeTable scene reset clears all entries cleanly.
        door_cache_reset(1);
        assert_eq!(door_cache_track(42), 0);
        assert_eq!(door_cache_lookup(42), 0);
        assert_eq!(door_cache_active_count(), 1);
        door_cache_reset(2);
        assert_eq!(door_cache_lookup(42), -1);
        assert_eq!(door_cache_active_count(), 0);
        assert_eq!(door_cache_scene_epoch(), 2);

        // TextSlotPool ABA & double-free protection.
        let h1 = text_pool_alloc();
        assert!(h1 != 0 && text_pool_valid(h1));
        assert!(text_pool_free(h1));
        assert!(!text_pool_free(h1));
        let h2 = text_pool_alloc();
        assert_ne!(h1, h2);
        assert!(!text_pool_valid(h1));
        assert!(text_pool_valid(h2));

        reset_for_test();
    }
}
