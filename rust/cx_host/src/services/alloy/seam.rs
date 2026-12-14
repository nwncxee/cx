//! Live pure-Rust `SeamRustService`, quarantine clock & 4-kind FIFO ring host,
//! refusal/census state, and vtable-table descriptor validator for Phase 17 Slice 4
//! (`managed/Alloy/Seam/SeamService.cs`, `SeamShell.cs`, `PartShell.cs`, `Facade*.cs`).

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::AtomicPtr;

use cx_core::alloy::seam::{
    FACADE_KIND_COUNT, PERIOD_FRAMES, Pow2CountOutcome, QuarantineEntry, QuarantineRing,
    RingRetireResult, RingReuseResult, SHELL_RETIRE_EVICTED_AND_RING, SHELL_RETIRE_HELD,
    SHELL_RETIRE_IGNORED, SHELL_RETIRE_OVERFLOW, SHELL_RETIRE_RING, SeamCensusSnapshot,
    TABLE_COUNT, VtableValidationResult, advance_frame_u32, held_runaway, is_power_of_two_u64,
    is_unmarked_shell, new_quarantine_ring, period_tick, quarantine_elapsed_u32,
    retire_shell_policy, validate_table_slots, vtable_layout_words, vtable_live_slot_total,
};

use crate::engine::seam_vtables_gen::{self, ALL_TABLES, DIGEST, SeamTableId};
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_trampoline, store_opt_fn};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// `FramePhase.PostPresent` index in `FrameHost`.
pub const PHASE_POST_PRESENT: usize = 2;

/// Priority for the per-frame quarantine clock (`"seam.quarantine"`).
pub const SEAM_QUARANTINE_PRIORITY: i32 = 40;

/// Priority for the periodic census line (`"seam.period"`).
pub const SEAM_PERIOD_PRIORITY: i32 = 41;

/// Managed callback executed once per published frame to drain expired shells/parts.
pub type QuarantineTickCb = unsafe extern "C" fn();

/// Managed callback executed once every `PERIOD_FRAMES` (600) frames to emit the seam census line.
pub type PeriodEmitCb = unsafe extern "C" fn();

struct SeamHostState {
    frame_no: u32,
    period_frames: u32,
    stood_down: bool,
    rings: [QuarantineRing; FACADE_KIND_COUNT],
    overflow: Vec<QuarantineEntry>,
    held_blocks: Vec<usize>,
    live: i64,
    quarantined: i64,
    unmarked: i64,
    allocated: i64,
    reused: i64,
    overflowed: i64,
    foreign_arrays_leaked: i64,
    part_alive: i64,
    part_quarantined: i64,
    part_spares: i64,
    part_held: i64,
    part_after_death: i64,
    unimplemented_calls: i64,
    poison_calls: i64,
    stale_calls: i64,
    alien_calls: i64,
    redundant_retires: i64,
    base_destructors: i64,
    degenerate_bounds: i64,
    unresolved_attaches: i64,
    hit_too_deep: i64,
}

impl SeamHostState {
    fn new() -> Self {
        Self {
            frame_no: 0,
            period_frames: 0,
            stood_down: false,
            rings: [
                new_quarantine_ring(),
                new_quarantine_ring(),
                new_quarantine_ring(),
                new_quarantine_ring(),
            ],
            overflow: Vec::new(),
            held_blocks: Vec::new(),
            live: 0,
            quarantined: 0,
            unmarked: 0,
            allocated: 0,
            reused: 0,
            overflowed: 0,
            foreign_arrays_leaked: 0,
            part_alive: 0,
            part_quarantined: 0,
            part_spares: 0,
            part_held: 0,
            part_after_death: 0,
            unimplemented_calls: 0,
            poison_calls: 0,
            stale_calls: 0,
            alien_calls: 0,
            redundant_retires: 0,
            base_destructors: 0,
            degenerate_bounds: 0,
            unresolved_attaches: 0,
            hit_too_deep: 0,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<SeamHostState>> = LazyGlobal::new();
static QUARANTINE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PERIOD_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
fn state_lock() -> &'static SpinMutex<SeamHostState> {
    STATE.get_or_init(|| SpinMutex::new(SeamHostState::new()))
}

/// Live `RustService` backing `CX.Alloy.Seam.SeamService`'s frame-walk hooks and quarantine state.
pub struct SeamRustService;

impl RustService for SeamRustService {
    fn name(&self) -> &'static str {
        "Seam"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        let ok_q = ctx.frames.register_native(
            PHASE_POST_PRESENT,
            SEAM_QUARANTINE_PRIORITY,
            on_quarantine_tick,
            0,
            "seam.quarantine",
        );
        if !ok_q {
            return Err("Seam: FrameHost already sealed (quarantine)");
        }
        let ok_p = ctx.frames.register_native(
            PHASE_POST_PRESENT,
            SEAM_PERIOD_PRIORITY,
            on_period_tick,
            0,
            "seam.period",
        );
        if !ok_p {
            return Err("Seam: FrameHost already sealed (period)");
        }
        ctx.log
            .info("Seam: Rust quarantine clock & census hooks armed");
        Ok(())
    }
}

unsafe extern "C" fn on_quarantine_tick(_ctx: usize) {
    if let Some(cb) = unsafe { read_trampoline::<QuarantineTickCb>(&QUARANTINE_CB) } {
        unsafe { cb() };
    } else {
        let _ = frame_advance();
    }
}

unsafe extern "C" fn on_period_tick(_ctx: usize) {
    if period_step() {
        if let Some(cb) = unsafe { read_trampoline::<PeriodEmitCb>(&PERIOD_CB) } {
            unsafe { cb() };
        }
    }
}

/// Install or clear the managed quarantine-tick and period-emit callbacks.
#[inline]
pub fn set_callbacks(quarantine_cb: Option<QuarantineTickCb>, period_cb: Option<PeriodEmitCb>) {
    store_opt_fn(&QUARANTINE_CB, quarantine_cb);
    store_opt_fn(&PERIOD_CB, period_cb);
}

/// Session stand-down flag (`SeamService.StoodDown`).
#[inline]
pub fn stood_down() -> bool {
    state_lock().lock().stood_down
}

/// Set session stand-down flag.
#[inline]
pub fn set_stood_down(v: bool) {
    state_lock().lock().stood_down = v;
}

/// Current monotonic quarantine frame clock (`SeamShell.FrameNo`).
#[inline]
pub fn frame_no() -> u32 {
    state_lock().lock().frame_no
}

/// Advance the quarantine frame clock monotonically (saturating at `u32::MAX`).
#[inline]
pub fn frame_advance() -> u32 {
    let mut st = state_lock().lock();
    st.frame_no = advance_frame_u32(st.frame_no);
    st.frame_no
}

/// Step the periodic census counter; returns `true` once every `PERIOD_FRAMES` (600) frames.
#[inline]
pub fn period_step() -> bool {
    let mut st = state_lock().lock();
    let (next, fire) = period_tick(st.period_frames, PERIOD_FRAMES);
    st.period_frames = next;
    fire
}

// ===========================================================================
// Shell Quarantine Ring, Overflow & Held Pool (`SeamShell`)
// ===========================================================================

/// Attempt to reuse the oldest quarantined shell in a full ring for `kind`.
/// If reused, increments `reused` and `live`, decrements `quarantined`, and returns the shell address.
pub fn shell_try_reuse(kind: u8) -> RingReuseResult {
    if (kind as usize) >= FACADE_KIND_COUNT {
        return RingReuseResult::default();
    }
    let mut st = state_lock().lock();
    let frame = st.frame_no;
    let res = st.rings[kind as usize].try_reuse(frame);
    if res.reused != 0 {
        st.quarantined = st.quarantined.saturating_sub(1);
        st.reused = st.reused.saturating_add(1);
        st.live = st.live.saturating_add(1);
    }
    res
}

/// Record a fresh native heap allocation of a facade shell.
#[inline]
pub fn shell_note_alloc() {
    let mut st = state_lock().lock();
    st.allocated = st.allocated.saturating_add(1);
    st.live = st.live.saturating_add(1);
}

/// Retire a facade shell into the permanent held set, its per-kind quarantine ring, or the overflow list.
pub fn shell_retire(shell: usize, kind: u8, state: u8, scenes: u8) -> RingRetireResult {
    if shell == 0 {
        return RingRetireResult::default();
    }
    let route = retire_shell_policy(state, kind, scenes);
    if route == SHELL_RETIRE_IGNORED {
        return RingRetireResult::default();
    }
    let mut st = state_lock().lock();
    st.live = st.live.saturating_sub(1);

    let unmarked = is_unmarked_shell(kind, scenes);
    if unmarked {
        st.unmarked = st.unmarked.saturating_add(1);
    }

    if route == SHELL_RETIRE_HELD {
        st.held_blocks.push(shell);
        let warn_held = u8::from(held_runaway(st.held_blocks.len() as u64));
        return RingRetireResult {
            evicted_shell: 0,
            evicted_retired_at: 0,
            action: SHELL_RETIRE_HELD,
            warn_overflow: 0,
            warn_held,
            unmarked: u8::from(unmarked),
        };
    }

    let frame = st.frame_no;
    let mut res = st.rings[kind as usize].push_or_evict(shell, frame);
    res.unmarked = u8::from(unmarked);
    match res.action {
        SHELL_RETIRE_RING => {
            st.quarantined = st.quarantined.saturating_add(1);
        }
        SHELL_RETIRE_EVICTED_AND_RING => {
            // One evicted and one pushed: net quarantined count is unchanged.
        }
        SHELL_RETIRE_OVERFLOW => {
            st.overflowed = st.overflowed.saturating_add(1);
            st.quarantined = st.quarantined.saturating_add(1);
            st.overflow.push(QuarantineEntry {
                shell,
                retired_at: frame,
                _pad: 0,
            });
            res.warn_overflow = u8::from(is_power_of_two_u64(st.overflowed as u64));
        }
        _ => {}
    }
    res
}

/// Pop one overflowed shell whose quarantine window has elapsed, or `0` if none is eligible yet.
pub fn shell_pop_expired_overflow() -> usize {
    let mut st = state_lock().lock();
    let frame = st.frame_no;
    let mut i = st.overflow.len();
    while i > 0 {
        i -= 1;
        if quarantine_elapsed_u32(frame, st.overflow[i].retired_at) {
            let entry = st.overflow.swap_remove(i);
            st.quarantined = st.quarantined.saturating_sub(1);
            return entry.shell;
        }
    }
    0
}

/// Drain one block from rings, overflow, or held sets for shutdown/self-check cleanup (`SeamShell.DropAll`).
/// When all pools are empty, resets `quarantined = 0` and `unmarked = 0` (matching C#'s `DropAll`
/// while fixing both the ring head/tail skew bug and the `_overflow` leak!).
pub fn shell_drop_all_pop() -> usize {
    let mut st = state_lock().lock();
    for k in 0..FACADE_KIND_COUNT {
        if st.rings[k].live > 0 {
            let e = st.rings[k].pop_any();
            if e.shell != 0 {
                return e.shell;
            }
        }
    }
    if let Some(e) = st.overflow.pop() {
        return e.shell;
    }
    if let Some(b) = st.held_blocks.pop() {
        return b;
    }
    // Ensure all rings have head == 0 && tail == 0 even if already empty.
    for k in 0..FACADE_KIND_COUNT {
        let _ = st.rings[k].pop_any();
    }
    st.quarantined = 0;
    st.unmarked = 0;
    0
}

/// Record a leaked foreign SafePointer backing array (Windows static CRT).
#[inline]
pub fn note_foreign_array() -> i64 {
    let mut st = state_lock().lock();
    st.foreign_arrays_leaked = st.foreign_arrays_leaked.saturating_add(1);
    st.foreign_arrays_leaked
}

// ===========================================================================
// PartShell Accounting
// ===========================================================================

/// Record minting a live `PartShell` (from spare list or fresh heap allocation).
#[inline]
pub fn part_note_alloc(from_spare: bool) {
    let mut st = state_lock().lock();
    if from_spare {
        st.part_spares = st.part_spares.saturating_sub(1);
    }
    st.part_alive = st.part_alive.saturating_add(1);
}

/// Record retiring a `PartShell` to either the permanent held set or the quarantine list.
#[inline]
pub fn part_note_retire(held: bool) -> Pow2CountOutcome {
    let mut st = state_lock().lock();
    st.part_alive = st.part_alive.saturating_sub(1);
    if held {
        st.part_held = st.part_held.saturating_add(1);
        Pow2CountOutcome {
            count: st.part_held,
            should_log: u8::from(held_runaway(st.part_held as u64)),
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
        }
    } else {
        st.part_quarantined = st.part_quarantined.saturating_add(1);
        Pow2CountOutcome {
            count: st.part_quarantined,
            should_log: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            _pad3: 0,
        }
    }
}

/// Record moving one quarantined `PartShell` past its window into the spare list.
#[inline]
pub fn part_note_drain_to_spare() {
    let mut st = state_lock().lock();
    st.part_quarantined = st.part_quarantined.saturating_sub(1);
    st.part_spares = st.part_spares.saturating_add(1);
}

/// Record a `Part::GetWorld` call arriving on a retired part shell.
#[inline]
pub fn part_note_after_death() -> Pow2CountOutcome {
    let mut st = state_lock().lock();
    st.part_after_death = st.part_after_death.saturating_add(1);
    Pow2CountOutcome {
        count: st.part_after_death,
        should_log: u8::from(is_power_of_two_u64(st.part_after_death as u64)),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
    }
}

// ===========================================================================
// Refusal, Poison, Stale, Alien & Hit Counters
// ===========================================================================

#[inline]
fn bump_pow2(slot: &mut i64) -> Pow2CountOutcome {
    *slot = slot.saturating_add(1);
    let c = *slot;
    Pow2CountOutcome {
        count: c,
        should_log: u8::from(c > 0 && is_power_of_two_u64(c as u64)),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
        _pad3: 0,
    }
}

#[inline]
pub fn note_unimplemented() -> Pow2CountOutcome {
    let mut st = state_lock().lock();
    bump_pow2(&mut st.unimplemented_calls)
}

#[inline]
pub fn note_poison_call() -> i64 {
    let mut st = state_lock().lock();
    st.poison_calls = st.poison_calls.saturating_add(1);
    st.poison_calls
}

#[inline]
pub fn note_stale_call() -> Pow2CountOutcome {
    let mut st = state_lock().lock();
    st.poison_calls = st.poison_calls.saturating_add(1);
    bump_pow2(&mut st.stale_calls)
}

#[inline]
pub fn note_alien_call() -> Pow2CountOutcome {
    let mut st = state_lock().lock();
    bump_pow2(&mut st.alien_calls)
}

#[inline]
pub fn note_redundant_retire() -> i64 {
    let mut st = state_lock().lock();
    st.redundant_retires = st.redundant_retires.saturating_add(1);
    st.redundant_retires
}

#[inline]
pub fn note_base_destructor() -> i64 {
    let mut st = state_lock().lock();
    st.base_destructors = st.base_destructors.saturating_add(1);
    st.base_destructors
}

#[inline]
pub fn note_degenerate_bounds() -> i64 {
    let mut st = state_lock().lock();
    st.degenerate_bounds = st.degenerate_bounds.saturating_add(1);
    st.degenerate_bounds
}

#[inline]
pub fn note_unresolved_attach() -> i64 {
    let mut st = state_lock().lock();
    st.unresolved_attaches = st.unresolved_attaches.saturating_add(1);
    st.unresolved_attaches
}

#[inline]
pub fn note_hit_too_deep() -> i64 {
    let mut st = state_lock().lock();
    st.hit_too_deep = st.hit_too_deep.saturating_add(1);
    st.hit_too_deep
}

/// Capture an atomic snapshot of all seam shell, part, and refusal counters.
pub fn census_snapshot() -> SeamCensusSnapshot {
    let st = state_lock().lock();
    SeamCensusSnapshot {
        live: st.live,
        quarantined: st.quarantined,
        held: st.held_blocks.len() as i64,
        unmarked: st.unmarked,
        allocated: st.allocated,
        reused: st.reused,
        overflowed: st.overflowed,
        foreign_arrays_leaked: st.foreign_arrays_leaked,
        part_alive: st.part_alive,
        part_quarantined: st.part_quarantined,
        part_spares: st.part_spares,
        part_held: st.part_held,
        part_after_death: st.part_after_death,
        unimplemented_calls: st.unimplemented_calls,
        poison_calls: st.poison_calls,
        stale_calls: st.stale_calls,
        alien_calls: st.alien_calls,
        redundant_retires: st.redundant_retires,
        base_destructors: st.base_destructors,
        degenerate_bounds: st.degenerate_bounds,
        unresolved_attaches: st.unresolved_attaches,
        hit_too_deep: st.hit_too_deep,
        frame_no: st.frame_no,
        stood_down: u8::from(st.stood_down),
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

// ===========================================================================
// Vtable Descriptor Host (wrapping `seam_vtables_gen`)
// ===========================================================================

/// Verify all 6 generated vtables for both Linux and Windows against all measured invariants:
/// digest match, zero holes / out-of-range logical ids, exact slot counts, cross-OS Rules 1/2/3,
/// secondary vftable override preservation, and offset-to-top words.
pub fn vtable_selfcheck() -> VtableValidationResult {
    if seam_vtables_gen::compute_digest() != DIGEST {
        return VtableValidationResult {
            total_slots: 0,
            bad_table: -1,
            bad_index: -1,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }

    const EXPECTED: [(SeamTableId, usize, usize, i32); TABLE_COUNT] = [
        (SeamTableId::Gob, 94, 93, 0),
        (SeamTableId::Scene, 88, 87, 0),
        (SeamTableId::Camera, 41, 33, 0),
        (SeamTableId::StringGob, 143, 97, 0),
        (SeamTableId::CAurString, 52, 51, -0x4c0),
        (SeamTableId::CameraGob, 94, 93, -8),
    ];

    let mut total: u32 = 0;
    for &(t, exp_lin, exp_win, exp_off) in &EXPECTED {
        let lin = seam_vtables_gen::linux(t);
        let win = seam_vtables_gen::windows(t);
        if lin.len() != exp_lin
            || win.len() != exp_win
            || seam_vtables_gen::offset_to_top(t) != exp_off
        {
            return VtableValidationResult {
                total_slots: total,
                bad_table: t as i32,
                bad_index: -1,
                ok: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let bad_lin = validate_table_slots(lin);
        if bad_lin >= 0 {
            return VtableValidationResult {
                total_slots: total,
                bad_table: t as i32,
                bad_index: bad_lin,
                ok: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        let bad_win = validate_table_slots(win);
        if bad_win >= 0 {
            return VtableValidationResult {
                total_slots: total,
                bad_table: t as i32,
                bad_index: bad_win,
                ok: 0,
                _pad0: 0,
                _pad1: 0,
                _pad2: 0,
            };
        }
        total += (lin.len() + win.len()) as u32;
    }

    // Cross-OS rules:
    // Rule 1: deleting destructor collapses Linux 0/1 -> Windows 0.
    let gl = seam_vtables_gen::linux(SeamTableId::Gob);
    let gw = seam_vtables_gen::windows(SeamTableId::Gob);
    if gw[0] != gl[1] {
        return VtableValidationResult {
            total_slots: total,
            bad_table: SeamTableId::Gob as i32,
            bad_index: 0,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    // Rule 2: adjacent ReplaceTexture overloads reverse on Windows; distant GetMinimumBoundingBox do not.
    if gw[11] != gl[13] || gw[12] != gl[12] || gw[63] != gl[64] || gw[88] != gl[89] {
        return VtableValidationResult {
            total_slots: total,
            bad_table: SeamTableId::Gob as i32,
            bad_index: 11,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }
    // Rule 3: Camera's Windows Gob table carries 8 overrides; StringGob[30] == CAurString[8].
    let wcg = seam_vtables_gen::windows(SeamTableId::CameraGob);
    let mut diffs = 0usize;
    for i in 0..gw.len().min(wcg.len()) {
        if gw[i] != wcg[i] {
            diffs += 1;
        }
    }
    let wsg = seam_vtables_gen::windows(SeamTableId::StringGob);
    let wcs = seam_vtables_gen::windows(SeamTableId::CAurString);
    if diffs != 8 || wcs[0] == gw[0] || wsg[30] != wcs[8] {
        return VtableValidationResult {
            total_slots: total,
            bad_table: SeamTableId::CameraGob as i32,
            bad_index: diffs as i32,
            ok: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
        };
    }

    VtableValidationResult {
        total_slots: total,
        bad_table: -1,
        bad_index: -1,
        ok: 1,
        _pad0: 0,
        _pad1: 0,
        _pad2: 0,
    }
}

#[inline]
pub fn vtable_logical(table: u8, linux_slot: i32) -> i32 {
    match SeamTableId::from_u8(table) {
        Some(t) => seam_vtables_gen::logical(t, linux_slot),
        None => -1,
    }
}

#[inline]
pub fn vtable_by_value(logical: i32) -> bool {
    seam_vtables_gen::by_value(logical)
}

#[inline]
pub fn vtable_offset_to_top(table: u8) -> i32 {
    match SeamTableId::from_u8(table) {
        Some(t) => seam_vtables_gen::offset_to_top(t),
        None => 0,
    }
}

#[inline]
pub fn vtable_order_len(table: u8, is_windows: bool) -> usize {
    match SeamTableId::from_u8(table) {
        Some(t) => seam_vtables_gen::order(t, is_windows).len(),
        None => 0,
    }
}

#[inline]
pub fn vtable_slot_at(table: u8, is_windows: bool, slot: usize) -> i16 {
    match SeamTableId::from_u8(table) {
        Some(t) => seam_vtables_gen::order(t, is_windows)
            .get(slot)
            .copied()
            .unwrap_or(-1),
        None => -1,
    }
}

#[inline]
pub fn vtable_digest() -> u64 {
    DIGEST
}

#[inline]
pub fn vtable_computed_digest() -> u64 {
    seam_vtables_gen::compute_digest()
}

pub fn vtable_layout_words_for_os(is_windows: bool) -> usize {
    let mut counts = [0usize; TABLE_COUNT];
    for t in ALL_TABLES {
        counts[t as usize] = seam_vtables_gen::order(t, is_windows).len();
    }
    vtable_layout_words(&counts)
}

pub fn vtable_live_slots_for_os(is_windows: bool) -> usize {
    let mut counts = [0usize; TABLE_COUNT];
    for t in ALL_TABLES {
        counts[t as usize] = seam_vtables_gen::order(t, is_windows).len();
    }
    vtable_live_slot_total(&counts)
}

/// Reset global seam host state (unit tests only).
#[cfg(test)]
pub fn reset_for_test() {
    *state_lock().lock() = SeamHostState::new();
    set_callbacks(None, None);
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicU32, Ordering};
    use cx_core::alloy::seam::{
        FACADE_KIND_OBJECT, QUARANTINE_FRAMES, RING_SIZE, SCENE_IN_GUI, SCENE_IN_WORLD, SCENE_NONE,
        STATE_LIVE, STATE_RETIRED,
    };

    use crate::runtime::hooks::FunchookApi;
    use crate::runtime::log::NullLogSink;
    use crate::platform::image::ImageIdentity;
    use crate::runtime::service::HostRuntime;

    static Q_TICKS: AtomicU32 = AtomicU32::new(0);
    static P_EMITS: AtomicU32 = AtomicU32::new(0);

    unsafe extern "C" fn test_q_cb() {
        Q_TICKS.fetch_add(1, Ordering::AcqRel);
        let _ = frame_advance();
    }

    unsafe extern "C" fn test_p_cb() {
        P_EMITS.fetch_add(1, Ordering::AcqRel);
    }

    #[test]
    fn vtable_selfcheck_passes_all_cross_os_invariants() {
        let res = vtable_selfcheck();
        assert_eq!(res.ok, 1);
        assert_eq!(res.bad_table, -1);
        assert_eq!(res.bad_index, -1);
        assert_eq!(vtable_digest(), vtable_computed_digest());
        assert_eq!(vtable_live_slots_for_os(false), 94 + 88 + 41 + 143 + 52 + 94);
        assert_eq!(vtable_live_slots_for_os(true), 93 + 87 + 33 + 97 + 51 + 93);
        assert_eq!(
            vtable_layout_words_for_os(false),
            2 * (12 + 94 + 88 + 41 + 143 + 52 + 94)
        );
        assert_eq!(
            vtable_layout_words_for_os(true),
            2 * (12 + 93 + 87 + 33 + 97 + 51 + 93)
        );
        assert_eq!(vtable_logical(4, 4), vtable_logical(3, 94));
        assert!(vtable_by_value(vtable_logical(0, 25)));
        assert!(!vtable_by_value(vtable_logical(0, 3)));
        assert_eq!(vtable_offset_to_top(4), -0x4c0);
        assert_eq!(vtable_offset_to_top(5), -8);
        assert_eq!(vtable_offset_to_top(99), 0);
    }

    static TEST_LOCK: SpinMutex<()> = SpinMutex::new(());

    #[test]
    fn seam_service_registers_post_present_hooks_and_drives_quarantine_and_period() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();
        Q_TICKS.store(0, Ordering::Release);
        P_EMITS.store(0, Ordering::Release);
        set_callbacks(Some(test_q_cb), Some(test_p_cb));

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
        let mut rt = HostRuntime::with_sources(
            &[(
                "builds/test.tsv",
                "name\t8193.37-17\nlinux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\nwindows\t29431F05E0F2461A8BECCFC9E80D8F271\n",
            )],
            id,
            FunchookApi::default(),
        );
        let mut svc = SeamRustService;
        assert_eq!(rt.init_services(&mut [&mut svc], &NullLogSink), 1);
        assert_eq!(
            rt.frames.ordered_names(PHASE_POST_PRESENT),
            ["seam.quarantine", "seam.period"]
        );
        rt.seal_frames();

        for _ in 0..PERIOD_FRAMES {
            rt.frames.run_phase(PHASE_POST_PRESENT, None);
        }
        assert_eq!(Q_TICKS.load(Ordering::Acquire), PERIOD_FRAMES);
        assert_eq!(P_EMITS.load(Ordering::Acquire), 1);
        assert_eq!(frame_no(), PERIOD_FRAMES);

        reset_for_test();
    }

    #[test]
    fn quarantine_lifecycle_overflow_hold_and_drop_all_zero_leak() {
        let _guard = TEST_LOCK.lock();
        reset_for_test();

        // Fill ring + 2 overflow + 1 GUI held + 1 unmarked held.
        for k in 0..RING_SIZE {
            shell_note_alloc();
            let r = shell_retire(0x10_0000 + k * 64, FACADE_KIND_OBJECT, STATE_LIVE, SCENE_IN_WORLD);
            assert_eq!(r.action, SHELL_RETIRE_RING);
        }
        shell_note_alloc();
        let ov1 = shell_retire(0x20_0000, FACADE_KIND_OBJECT, STATE_LIVE, SCENE_IN_WORLD);
        assert_eq!(ov1.action, SHELL_RETIRE_OVERFLOW);
        assert_eq!(ov1.warn_overflow, 1);

        shell_note_alloc();
        let gui = shell_retire(0x30_0000, FACADE_KIND_OBJECT, STATE_LIVE, SCENE_IN_GUI);
        assert_eq!(gui.action, SHELL_RETIRE_HELD);
        assert_eq!(gui.unmarked, 0);

        shell_note_alloc();
        let unm = shell_retire(0x40_0000, FACADE_KIND_OBJECT, STATE_LIVE, SCENE_NONE);
        assert_eq!(unm.action, SHELL_RETIRE_HELD);
        assert_eq!(unm.unmarked, 1);

        // Double retire ignored.
        let dup = shell_retire(0x40_0000, FACADE_KIND_OBJECT, STATE_RETIRED, SCENE_IN_WORLD);
        assert_eq!(dup.action, SHELL_RETIRE_IGNORED);

        let snap = census_snapshot();
        assert_eq!(snap.live, 0);
        assert_eq!(snap.quarantined, (RING_SIZE + 1) as i64);
        assert_eq!(snap.held, 2);
        assert_eq!(snap.unmarked, 1);
        assert_eq!(snap.overflowed, 1);

        // Advance QUARANTINE_FRAMES - 1: nothing eligible yet.
        for _ in 0..(QUARANTINE_FRAMES - 1) {
            let _ = frame_advance();
        }
        assert_eq!(shell_try_reuse(FACADE_KIND_OBJECT).reused, 0);
        assert_eq!(shell_pop_expired_overflow(), 0);

        // One more frame: overflow drains AND oldest ring entry reuses.
        let _ = frame_advance();
        assert_eq!(shell_pop_expired_overflow(), 0x20_0000);
        assert_eq!(shell_pop_expired_overflow(), 0);
        let reused = shell_try_reuse(FACADE_KIND_OBJECT);
        assert_eq!(reused.reused, 1);
        assert_eq!(reused.shell, 0x10_0000);

        // DropAll drains ALL remaining ring + held blocks cleanly!
        let mut freed = 0usize;
        while shell_drop_all_pop() != 0 {
            freed += 1;
        }
        assert_eq!(freed, (RING_SIZE - 1) + 2);
        let after = census_snapshot();
        assert_eq!(after.quarantined, 0);
        assert_eq!(after.held, 0);
        assert_eq!(after.unmarked, 0);

        reset_for_test();
    }
}
