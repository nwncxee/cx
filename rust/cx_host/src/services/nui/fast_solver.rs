//! Pure-Rust NUI Cassowary/Kiwi solver host service.
//!
//! Hooks `kiwi::impl::SolverImpl`'s five throwing lifecycle methods through
//! `native/cxthunk.c`'s C++ exception-safe thunks plus destructor cleanup hooks
//! (`~SolverImpl` on both OSes and `Layoutable::~Layoutable` on Linux where GCC
//! inlines `~SolverImpl` into `LayoutGroup`/`SingleGroup`).
//!
//! Restricted strictly to NUI `LayoutGroup` / `SingleGroup` solvers (verified via
//! vtable pointer); NWScript `Cassowary` solvers pass straight to stock. Any error
//! (unsatisfiable layout, duplicate constraint, etc.) replays active state into
//! stock C++ `SolverImpl` so C++ throws natively and `NuiLayoutErrors` explains
//! the exact offending widgets with zero cross-FFI C++ unwinding.
//!
//! Ownership changes only at a solver's reset point (`m_id_tick == 1`, empty): the
//! server-settable `nui.enabled` / `nui.solve` / `nui.solvecheck` knobs are read there and
//! never move a live solver between Rust and stock. A solver error is the only eviction.
//!
//! Lifetime invariant (checked on the Linux build 8193.37-17 only; Windows unverified):
//! the shadow keys constraints and variables by raw `ConstraintData*` / `VariableData*`
//! and holds no kiwi reference. It dereferences a recorded constraint only inside a hooked
//! call (rebuild, eviction replay), and the group keeps every such constraint alive until
//! the solver is reset or the constraint is removed:
//! - `Nui::Layout::LayoutGroup::SetChildren` clears the solver, calls `addEditVariable`
//!   (where the shadow resets), and only then releases the old constraints of its own
//!   vector and adds the new ones from that vector.
//! - `Nui::Layout::LayoutGroup::OnGeometryChanged` calls `removeConstraint` for each scale
//!   constraint while its vector still holds them, then adds the replacement.
//! - `Nui::Layout::SingleGroup::SetChild` first calls the virtual `SetChildren` (reset as
//!   above), then `addConstraint` for its two constraints while a local vector holds them,
//!   then moves them into the group's vector; it never calls `removeConstraint`.
//! Variables belong to the group or to its children; `SetChildren` replaces the children
//! before it clears the solver and makes no solver call of its own in between (what a
//! child's attach callback does was not traced).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, AtomicUsize, Ordering};

use cx_core::nui::kiwi_solver::{
    KiwiSolver, MAX_CONSTRAINTS, MAX_ROWS, MAX_VARS, OWN_ADOPT_FRESH, OWN_PASS_STOCK,
    OWN_USE_RUST, RUST_ID_TICK_SENTINEL, SolveError, binary_search_row_id, decide_ownership,
    parse_term_count,
};

use crate::engine::builds;
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::knobs::KnobRef;
use crate::platform::image::current_thread_id;
#[cfg(not(test))]
use crate::platform::image::try_read_ptr;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_opt_fn, store_trampoline};
use crate::platform::sync::{LazyGlobal, SpinMutex};

pub type NoticeCb = unsafe extern "C" fn(msg: *const u8, len: usize);

/// Action codes returned to `native/cxthunk.c`'s Kiwi thunks.
pub const CX_KIWI_HANDLED: i32 = 0;
pub const CX_KIWI_CALL_ORIG: i32 = 1;
pub const CX_KIWI_REPLAY_AND_ORIG: i32 = 2;
pub const CX_KIWI_CHECK_ORIG: i32 = 3;

/// `(VariableData*, double)` pair matching `cx_kiwi_var_val` in `native/cxthunk.c`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct KiwiVarVal {
    pub var_data: usize,
    pub val: f64,
}

/// Replay plan passed back to `native/cxthunk.c` (`cx_kiwi_replay`).
#[repr(C)]
#[derive(Copy, Clone)]
pub struct KiwiReplay {
    pub edits: *const KiwiVarVal,
    pub edit_count: usize,
    pub cns: *const usize,
    pub cn_count: usize,
    pub sugs: *const KiwiVarVal,
    pub sug_count: usize,
}

/// Six callback function pointers registered with `cx_kiwi_set_cbs` in `native/cxthunk.c`.
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct KiwiCallbacks {
    pub add_cn: usize,
    pub rem_cn: usize,
    pub add_edit: usize,
    pub rem_edit: usize,
    pub suggest: usize,
    pub post_check: usize,
}

/// Status snapshot reported by `/nui` (`NuiSolver.Status`).
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct NuiFastSolverStatus {
    pub active: u8,
    pub broken: u8,
    pub constraints: u64,
    pub folded_pins: u64,
    pub folded_consts: u64,
    pub deduped_eqs: u64,
    pub suggests: u64,
    pub fallbacks: u64,
}

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_SOLVE: KnobRef = KnobRef::new(b"nui.solve");
static K_CHECK: KnobRef = KnobRef::new(b"nui.solvecheck");

static ARMED: AtomicBool = AtomicBool::new(false);
static BROKEN: AtomicBool = AtomicBool::new(false);
static TRACKED_COUNT: AtomicUsize = AtomicUsize::new(0);
static NOTICE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static GROUP_VPTR: AtomicIsize = AtomicIsize::new(0);
static SINGLE_VPTR: AtomicIsize = AtomicIsize::new(0);
static GROUP_SOLVER_OFF: AtomicUsize = AtomicUsize::new(0);
static DTOR_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
#[cfg(not(target_os = "windows"))]
static LAYOUTABLE_DTOR_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[cfg(test)]
#[derive(Copy, Clone, Default)]
struct TestOffsets {
    cn_terms: isize,
    cn_terms_end: isize,
    cn_constant: isize,
    cn_strength: isize,
    cn_op: isize,
    term_variable: isize,
    term_coefficient: isize,
    term_stride: isize,
    var_value: isize,
    solver_cns: isize,
    solver_cns_end: isize,
    solver_edits: isize,
    solver_edits_end: isize,
    solver_vars: isize,
    solver_vars_end: isize,
    solver_rows: isize,
    solver_rows_end: isize,
    solver_id_tick: isize,
    pair_id: isize,
    pair_value: isize,
    pair_stride: isize,
    row_constant: isize,
}

#[cfg(test)]
static TEST_OFFSETS: SpinMutex<Option<TestOffsets>> = SpinMutex::new(None);

#[inline]
fn field_offset(id: LayoutId) -> isize {
    #[cfg(test)]
    {
        if let Some(o) = *TEST_OFFSETS.lock() {
            return match id {
                LayoutId::KiwiCnTerms => o.cn_terms,
                LayoutId::KiwiCnTermsEnd => o.cn_terms_end,
                LayoutId::KiwiCnConstant => o.cn_constant,
                LayoutId::KiwiCnStrength => o.cn_strength,
                LayoutId::KiwiCnOp => o.cn_op,
                LayoutId::KiwiTermVariable => o.term_variable,
                LayoutId::KiwiTermCoefficient => o.term_coefficient,
                LayoutId::KiwiTermStride => o.term_stride,
                LayoutId::KiwiVarValue => o.var_value,
                LayoutId::KiwiCns => o.solver_cns,
                LayoutId::KiwiCnsEnd => o.solver_cns_end,
                LayoutId::KiwiEdits => o.solver_edits,
                LayoutId::KiwiEditsEnd => o.solver_edits_end,
                LayoutId::KiwiVars => o.solver_vars,
                LayoutId::KiwiVarsEnd => o.solver_vars_end,
                LayoutId::KiwiRows => o.solver_rows,
                LayoutId::KiwiRowsEnd => o.solver_rows_end,
                LayoutId::KiwiIdTick => o.solver_id_tick,
                LayoutId::KiwiPairId => o.pair_id,
                LayoutId::KiwiPairValue => o.pair_value,
                LayoutId::KiwiPairStride => o.pair_stride,
                LayoutId::KiwiRowConstant => o.row_constant,
                _ => builds::offset(id),
            };
        }
    }
    builds::offset(id)
}

#[inline]
fn add_off(base: usize, off: isize) -> Option<usize> {
    if off < 0 {
        None
    } else {
        base.checked_add(off as usize)
    }
}

#[inline]
unsafe fn read_unaligned_at<T: Copy>(addr: usize) -> T {
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<T>(addr)) }
}

#[inline]
unsafe fn write_unaligned_at<T>(addr: usize, val: T) {
    unsafe { core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<T>(addr), val) }
}

#[inline]
fn values_match_check(rust_val: f64, stock_val: f64) -> bool {
    if !rust_val.is_finite() || !stock_val.is_finite() {
        return false;
    }
    let diff = if rust_val >= stock_val {
        rust_val - stock_val
    } else {
        stock_val - rust_val
    };
    diff <= 1.0e-2
}

struct ActiveSolver {
    solver: KiwiSolver,
    /// True when this solver is shadowed in `nui.solvecheck=1` dual-run mode (stock also runs).
    check_mode: bool,
}

struct FastSolverState {
    owner_tid: u64,
    solvers: BTreeMap<usize, ActiveSolver>,
    bypass: BTreeSet<usize>,
    // Stable replay buffers whose pointers are handed to `native/cxthunk.c` on fallback.
    replay_edits: Vec<KiwiVarVal>,
    replay_cns: Vec<usize>,
    replay_sugs: Vec<KiwiVarVal>,
    // Reusable scratch buffers.
    scratch_terms: Vec<(usize, f64)>,
    scratch_dirty: Vec<(usize, f64)>,
    scratch_all: Vec<(usize, f64)>,
    scratch_sugs: Vec<(usize, f64)>,
    scratch_row_ids: Vec<u64>,
    // Aggregate diagnostic counters (reset on `/nui`).
    constraints: u64,
    folded_pins: u64,
    folded_consts: u64,
    deduped_eqs: u64,
    suggests: u64,
    fallbacks: u64,
}

impl FastSolverState {
    fn new() -> Self {
        Self {
            owner_tid: 0,
            solvers: BTreeMap::new(),
            bypass: BTreeSet::new(),
            replay_edits: Vec::new(),
            replay_cns: Vec::new(),
            replay_sugs: Vec::new(),
            scratch_terms: Vec::with_capacity(64),
            scratch_dirty: Vec::with_capacity(64),
            scratch_all: Vec::with_capacity(128),
            scratch_sugs: Vec::with_capacity(8),
            scratch_row_ids: Vec::with_capacity(64),
            constraints: 0,
            folded_pins: 0,
            folded_consts: 0,
            deduped_eqs: 0,
            suggests: 0,
            fallbacks: 0,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<FastSolverState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<FastSolverState> {
    STATE.get_or_init(|| SpinMutex::new(FastSolverState::new()))
}

#[inline]
fn solve_enabled() -> bool {
    ARMED.load(Ordering::Acquire)
        && !BROKEN.load(Ordering::Acquire)
        && K_ENABLED.bool_or(true)
        && K_SOLVE.bool_or(true)
}

#[inline]
fn check_enabled() -> bool {
    K_CHECK.bool_or(false)
}

/// Return the 6 C-callable handler pointers to register with `native/cxthunk.c`.
pub fn callbacks() -> KiwiCallbacks {
    KiwiCallbacks {
        add_cn: (on_add_constraint as *const ()).expose_provenance(),
        rem_cn: (on_remove_constraint as *const ()).expose_provenance(),
        add_edit: (on_add_edit_variable as *const ()).expose_provenance(),
        rem_edit: (on_remove_edit_variable as *const ()).expose_provenance(),
        suggest: (on_suggest_value as *const ()).expose_provenance(),
        post_check: (on_post_check as *const ()).expose_provenance(),
    }
}

/// The five lifecycle entry points, in `cx_kiwi_get_thunks` order.
const LIFECYCLE_SYMS: [SymId; 5] = [
    SymId::KiwiAddConstraint,
    SymId::KiwiRemoveConstraint,
    SymId::KiwiAddEditVariable,
    SymId::KiwiRemoveEditVariable,
    SymId::KiwiSuggestValue,
];

/// Every symbol that must resolve before any hook is prepared. On Linux GCC inlines
/// `~SolverImpl` into the group destructors, so `Layoutable::~Layoutable` is the only cleanup
/// path there and is required: without it every group ever created would leak its shadow.
#[cfg(not(target_os = "windows"))]
const REQUIRED_SYMS: [SymId; 9] = [
    SymId::KiwiAddConstraint,
    SymId::KiwiRemoveConstraint,
    SymId::KiwiAddEditVariable,
    SymId::KiwiRemoveEditVariable,
    SymId::KiwiSuggestValue,
    SymId::KiwiSolverDtor,
    SymId::NuiLayoutGroupVtbl,
    SymId::NuiSingleGroupVtbl,
    SymId::NuiLayoutableDtor,
];
#[cfg(target_os = "windows")]
const REQUIRED_SYMS: [SymId; 8] = [
    SymId::KiwiAddConstraint,
    SymId::KiwiRemoveConstraint,
    SymId::KiwiAddEditVariable,
    SymId::KiwiRemoveEditVariable,
    SymId::KiwiSuggestValue,
    SymId::KiwiSolverDtor,
    SymId::NuiLayoutGroupVtbl,
    SymId::NuiSingleGroupVtbl,
];

/// Prepare the five C thunks through `install`, recording each trampoline in `out_origs` as
/// soon as its hook is prepared, so a later failure still leaves every prepared thunk with
/// its original. Returns the index and code of the first hook that failed.
fn install_lifecycle_hooks(
    install: &mut dyn FnMut(SymId, isize) -> isize,
    thunks: &[usize; 5],
    out_origs: &mut [usize; 5],
) -> Result<(), (usize, isize)> {
    for i in 0..5 {
        let orig = install(LIFECYCLE_SYMS[i], thunks[i] as isize);
        if orig <= 0 {
            return Err((i, orig));
        }
        out_origs[i] = orig as usize;
    }
    Ok(())
}

/// Install the 5 C thunks and destructor cleanup hooks.
/// `thunks` holds `[add_cn, rem_cn, add_edit, rem_edit, suggest]` from `cx_kiwi_get_thunks`.
///
/// `out_origs` receives the trampoline of every thunk that was prepared, on success AND on
/// failure (zero for one that was not): the caller must always pass it to `cx_kiwi_set_origs`,
/// and register the callbacks (`cx_kiwi_set_cbs`) only when this returns `true`. A partial
/// install then degrades to thunk -> trampoline pass-through instead of dropping the call.
/// funchook fills the trampoline address at prepare time, before the hooks commit.
pub fn init(
    ctx: &mut HostContext<'_>,
    notice_cb: Option<NoticeCb>,
    thunks: &[usize; 5],
    out_origs: &mut [usize; 5],
) -> bool {
    *out_origs = [0; 5];
    store_opt_fn(&NOTICE_CB, notice_cb);
    let _ = state_lock();

    // Everything that can fail without a hook is checked before the first hook is prepared.
    if thunks.iter().any(|&t| t == 0) {
        return false;
    }

    let classes = [
        "kiwi::impl::SolverImpl",
        "kiwi::impl::Row",
        "kiwi::impl::SymbolPair",
        "kiwi::ConstraintData",
        "kiwi::Term",
        "kiwi::VariableData",
        "Nui::Layout::LayoutGroup",
    ];
    if !crate::services::require_classes(ctx, &classes, "NuiFastSolver")
        || !crate::services::require_syms(ctx, &REQUIRED_SYMS, "NuiFastSolver")
    {
        return false;
    }

    let group_off = builds::offset(LayoutId::NuiGroupSolver);
    let var_val_off = builds::offset(LayoutId::KiwiVarValue);
    let term_stride = builds::offset(LayoutId::KiwiTermStride);
    let pair_stride = builds::offset(LayoutId::KiwiPairStride);
    if group_off <= 0 || var_val_off <= 0 || term_stride <= 0 || pair_stride < 16 {
        return false;
    }

    let gv = crate::engine::abi::vtbl(ctx.symbols.resolve(ctx.builds, SymId::NuiLayoutGroupVtbl));
    let sv = crate::engine::abi::vtbl(ctx.symbols.resolve(ctx.builds, SymId::NuiSingleGroupVtbl));
    if gv == 0 || sv == 0 {
        return false;
    }

    GROUP_VPTR.store(gv, Ordering::Release);
    SINGLE_VPTR.store(sv, Ordering::Release);
    GROUP_SOLVER_OFF.store(group_off as usize, Ordering::Release);

    // Cleanup hooks first: if one fails, no lifecycle thunk has been prepared at all.
    let dtor_orig = ctx
        .hooks
        .install_sym(SymId::KiwiSolverDtor, on_solver_dtor as *const () as isize);
    if !store_trampoline(&DTOR_ORIG, dtor_orig) {
        crate::runtime::log::global_always("NuiSolver: KiwiSolverDtor hook failed -- Rust solver disabled");
        return false;
    }

    #[cfg(not(target_os = "windows"))]
    {
        let ld_orig = ctx.hooks.install_sym(
            SymId::NuiLayoutableDtor,
            on_layoutable_dtor as *const () as isize,
        );
        if !store_trampoline(&LAYOUTABLE_DTOR_ORIG, ld_orig) {
            crate::runtime::log::global_always(
                "NuiSolver: NuiLayoutableDtor hook failed -- Rust solver disabled",
            );
            return false;
        }
    }

    let hooks = &mut *ctx.hooks;
    if let Err((i, rc)) = install_lifecycle_hooks(
        &mut |sym, handler| hooks.install_sym(sym, handler),
        thunks,
        out_origs,
    ) {
        // The thunks prepared so far keep their trampolines in `out_origs` and pass through.
        crate::runtime::log::global_always(&format!(
            "NuiSolver: lifecycle hook {i} failed (rc={rc}) -- Rust solver disabled"
        ));
        return false;
    }

    ARMED.store(true, Ordering::Release);
    true
}

pub fn mark_broken() {
    BROKEN.store(true, Ordering::Release);
}

pub fn is_active() -> bool {
    ARMED.load(Ordering::Acquire)
}

pub fn is_broken() -> bool {
    BROKEN.load(Ordering::Acquire)
}

pub fn status_and_reset() -> NuiFastSolverStatus {
    let mut st = state_lock().lock();
    let out = NuiFastSolverStatus {
        active: u8::from(ARMED.load(Ordering::Acquire)),
        broken: u8::from(
            BROKEN.load(Ordering::Acquire) || !K_ENABLED.bool_or(true) || !K_SOLVE.bool_or(true),
        ),
        constraints: st.constraints,
        folded_pins: st.folded_pins,
        folded_consts: st.folded_consts,
        deduped_eqs: st.deduped_eqs,
        suggests: st.suggests,
        fallbacks: st.fallbacks,
    };
    st.constraints = 0;
    st.folded_pins = 0;
    st.folded_consts = 0;
    st.deduped_eqs = 0;
    st.suggests = 0;
    st.fallbacks = 0;
    out
}

fn emit_fail(why: &str) {
    BROKEN.store(true, Ordering::Release);
    crate::runtime::log::global_always(&format!(
        "NuiSolver: {why} -- NUI layouts solve the stock way"
    ));
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) } {
        let msg = format!("Faster NUI layout solving is off: {why}");
        unsafe { cb(msg.as_ptr(), msg.len()) };
    }
}

#[inline]
unsafe fn read_vptr_safe(g: isize) -> Option<isize> {
    #[cfg(test)]
    {
        if g == 0 {
            None
        } else {
            Some(unsafe { read_unaligned_at::<isize>(g as usize) })
        }
    }
    #[cfg(not(test))]
    unsafe {
        try_read_ptr(g)
    }
}

#[inline]
unsafe fn is_nui_group_solver(solver_ptr: usize) -> bool {
    let off = GROUP_SOLVER_OFF.load(Ordering::Acquire);
    if off == 0 || solver_ptr < off {
        return false;
    }
    let g = (solver_ptr - off) as isize;
    let Some(vptr) = (unsafe { read_vptr_safe(g) }) else {
        return false;
    };
    let gv = GROUP_VPTR.load(Ordering::Acquire);
    let sv = SINGLE_VPTR.load(Ordering::Acquire);
    vptr != 0 && (vptr == gv || vptr == sv)
}

#[inline]
unsafe fn read_ptr(addr: usize) -> usize {
    if addr == 0 {
        0
    } else {
        unsafe { read_unaligned_at::<usize>(addr) }
    }
}

/// Read an engine `kiwi::ConstraintData*` into `out_terms` + `(constant, op, strength)`.
unsafe fn read_constraint_data(
    cn_data: usize,
    out_terms: &mut Vec<(usize, f64)>,
) -> Option<(f64, u32, f64)> {
    out_terms.clear();
    if cn_data == 0 {
        return None;
    }
    let term_stride = field_offset(LayoutId::KiwiTermStride);
    let terms_off = field_offset(LayoutId::KiwiCnTerms);
    let terms_end_off = field_offset(LayoutId::KiwiCnTermsEnd);
    let const_off = field_offset(LayoutId::KiwiCnConstant);
    let strength_off = field_offset(LayoutId::KiwiCnStrength);
    let op_off = field_offset(LayoutId::KiwiCnOp);
    let term_var_off = field_offset(LayoutId::KiwiTermVariable);
    let term_coeff_off = field_offset(LayoutId::KiwiTermCoefficient);
    if term_stride <= 0
        || terms_off < 0
        || terms_end_off < 0
        || const_off < 0
        || strength_off < 0
        || op_off < 0
        || term_var_off < 0
        || term_coeff_off < 0
    {
        return None;
    }
    let stride = term_stride as usize;
    let constant = unsafe { read_unaligned_at::<f64>(add_off(cn_data, const_off)?) };
    let strength = unsafe { read_unaligned_at::<f64>(add_off(cn_data, strength_off)?) };
    let op = unsafe { read_unaligned_at::<i32>(add_off(cn_data, op_off)?) };
    if op < 0 {
        return None;
    }
    let t0 = unsafe { read_unaligned_at::<usize>(add_off(cn_data, terms_off)?) };
    let t_end = unsafe { read_unaligned_at::<usize>(add_off(cn_data, terms_end_off)?) };
    let n = parse_term_count(t0, t_end, stride, MAX_CONSTRAINTS)?;
    out_terms.reserve(n);
    for i in 0..n {
        let ti = t0.checked_add(i.checked_mul(stride)?)?;
        let vp = unsafe { read_unaligned_at::<usize>(add_off(ti, term_var_off)?) };
        let coeff = unsafe { read_unaligned_at::<f64>(add_off(ti, term_coeff_off)?) };
        out_terms.push((vp, coeff));
    }
    Some((constant, op as u32, strength))
}

#[inline]
unsafe fn write_var_values(pairs: &[(usize, f64)]) {
    let var_val_off = field_offset(LayoutId::KiwiVarValue);
    if var_val_off < 0 {
        return;
    }
    for &(vp, val) in pairs {
        if vp != 0 {
            if let Some(addr) = add_off(vp, var_val_off) {
                unsafe { write_unaligned_at::<f64>(addr, val) };
            }
        }
    }
}

/// Flush dirty solved variable values directly into engine `VariableData::m_value`.
unsafe fn flush_dirty(solver: &mut KiwiSolver, scratch: &mut Vec<(usize, f64)>) {
    solver.drain_dirty_values(scratch);
    unsafe { write_var_values(scratch) };
}

#[inline]
fn sync_tracked_count(st: &FastSolverState) {
    TRACKED_COUNT.store(st.solvers.len() + st.bypass.len(), Ordering::Release);
}

#[inline]
fn drop_shadow_for_check(st: &mut FastSolverState, solver_ptr: usize) -> i32 {
    st.solvers.remove(&solver_ptr);
    sync_tracked_count(st);
    CX_KIWI_CALL_ORIG
}

/// Fill `replay` with the solver's recorded edits, constraints, and active non-zero suggestions,
/// drop Rust ownership, restore `m_id_tick = 1`, and mark `solver_ptr` as bypassed until reset.
/// Reached only from a solver error, never from a knob change.
///
/// Everything Rust-side is final before this returns, because stock may throw on any replayed
/// item and the C thunk then never comes back: the shadow is gone, the solver is in `bypass`
/// (so calls stock makes into the hooked entry points while replaying pass straight through,
/// and nothing re-adopts it before its next reset), the tick is stock's, and the state lock is
/// released by the caller's return. After such a throw stock holds a prefix of the recorded
/// state, exactly as if it had been fed those calls itself.
unsafe fn evict_to_stock(
    st: &mut FastSolverState,
    solver_ptr: usize,
    replay: *mut KiwiReplay,
) -> i32 {
    st.fallbacks += 1;
    st.replay_edits.clear();
    st.replay_cns.clear();
    st.replay_sugs.clear();
    if let Some(active) = st.solvers.remove(&solver_ptr) {
        for &(vp, strength) in active.solver.recorded_edits() {
            st.replay_edits.push(KiwiVarVal {
                var_data: vp,
                val: strength,
            });
        }
        st.replay_cns.extend_from_slice(active.solver.recorded_cns());
        active.solver.collect_active_suggestions(&mut st.scratch_sugs);
        for &(vp, val) in &st.scratch_sugs {
            st.replay_sugs.push(KiwiVarVal { var_data: vp, val });
        }
    }
    st.bypass.insert(solver_ptr);
    sync_tracked_count(st);
    if let Some(addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiIdTick)) {
        unsafe { write_unaligned_at::<u64>(addr, 1) };
    }

    if !replay.is_null() {
        unsafe {
            core::ptr::write_unaligned(
                replay,
                KiwiReplay {
                    edits: st.replay_edits.as_ptr(),
                    edit_count: st.replay_edits.len(),
                    cns: st.replay_cns.as_ptr(),
                    cn_count: st.replay_cns.len(),
                    sugs: st.replay_sugs.as_ptr(),
                    sug_count: st.replay_sugs.len(),
                },
            );
        }
    }
    CX_KIWI_REPLAY_AND_ORIG
}

/// Rebuild a clean `KiwiSolver` in Rust after removing a referenced pinned/deduped constraint
/// or editing an already-pinned variable (e.g. `guiScale` change in `OnGeometryChanged`).
unsafe fn rebuild_in_rust(
    st: &mut FastSolverState,
    solver_ptr: usize,
    drop_cn: Option<usize>,
    add_edit: Option<(usize, f64)>,
) -> bool {
    let Some(old_active) = st.solvers.get(&solver_ptr) else {
        return false;
    };
    let check_mode = old_active.check_mode;
    old_active.solver.collect_all_values(&mut st.scratch_all);
    let edits_copy: Vec<(usize, f64)> = old_active.solver.recorded_edits().to_vec();
    let cns_copy: Vec<usize> = old_active
        .solver
        .recorded_cns()
        .iter()
        .copied()
        .filter(|&p| Some(p) != drop_cn)
        .collect();
    old_active
        .solver
        .collect_active_suggestions(&mut st.scratch_sugs);
    let sugs_copy: Vec<(usize, f64)> = st.scratch_sugs.clone();

    let mut fresh = KiwiSolver::new();
    if let Some((vp, _)) = add_edit {
        fresh.mark_unpinnable(vp);
    }
    for (vp, strength) in edits_copy {
        if fresh.add_edit_variable(vp, strength).is_err() {
            return false;
        }
    }
    if let Some((vp, strength)) = add_edit {
        if fresh.add_edit_variable(vp, strength).is_err() {
            return false;
        }
    }
    for cn_ptr in cns_copy {
        let Some((constant, op, strength)) =
            (unsafe { read_constraint_data(cn_ptr, &mut st.scratch_terms) })
        else {
            return false;
        };
        if fresh
            .add_constraint(cn_ptr, &st.scratch_terms, constant, op, strength)
            .is_err()
        {
            return false;
        }
    }
    for (vp, val) in sugs_copy {
        if fresh.suggest_value(vp, val).is_err() {
            return false;
        }
    }

    if !check_mode {
        let var_val_off = field_offset(LayoutId::KiwiVarValue);
        if var_val_off >= 0 {
            // Zero any variable that was in the old solver and dropped, then write all current values.
            for &(vp, _) in &st.scratch_all {
                if vp != 0 {
                    if let Some(addr) = add_off(vp, var_val_off) {
                        unsafe { write_unaligned_at::<f64>(addr, fresh.value_of(vp)) };
                    }
                }
            }
        }
        fresh.collect_all_values(&mut st.scratch_dirty);
        unsafe { write_var_values(&st.scratch_dirty) };
        fresh.drain_dirty_values(&mut st.scratch_dirty);
    }

    if let Some(slot) = st.solvers.get_mut(&solver_ptr) {
        slot.solver = fresh;
        true
    } else {
        false
    }
}

/// Resolve ownership of `solver_ptr` for an incoming lifecycle call.
/// Returns `true` if Rust owns `solver_ptr` (and may be in `check_mode`), `false` to forward
/// straight to stock (`CX_KIWI_CALL_ORIG`). Never evicts: the knobs only decide adoption.
unsafe fn prepare_solver(st: &mut FastSolverState, solver_ptr: usize, is_add_edit: bool) -> bool {
    let tid = current_thread_id();
    if st.owner_tid == 0 {
        st.owner_tid = tid;
    } else if st.owner_tid != tid {
        return false;
    }

    let enabled = solve_enabled();
    let want_check = check_enabled();
    let Some(cns_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiCns)) else {
        return false;
    };
    let Some(cns_end_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiCnsEnd)) else {
        return false;
    };
    let Some(edits_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiEdits)) else {
        return false;
    };
    let Some(edits_end_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiEditsEnd)) else {
        return false;
    };
    let Some(id_tick_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiIdTick)) else {
        return false;
    };

    let cns_empty = unsafe { read_unaligned_at::<usize>(cns_addr) == read_unaligned_at::<usize>(cns_end_addr) };
    let edits_empty = unsafe { read_unaligned_at::<usize>(edits_addr) == read_unaligned_at::<usize>(edits_end_addr) };
    let id_tick = unsafe { read_unaligned_at::<u64>(id_tick_addr) };

    // Handle active `solvecheck` dual-run solvers cleanly (re-verifying vptr against ABA reuse).
    if let Some(active) = st.solvers.get(&solver_ptr) {
        if active.check_mode {
            if !unsafe { is_nui_group_solver(solver_ptr) } {
                st.solvers.remove(&solver_ptr);
                st.bypass.remove(&solver_ptr);
                sync_tracked_count(st);
                return false;
            }
            if !enabled || !want_check {
                // Stock already holds full state; drop shadow and let stock continue.
                st.solvers.remove(&solver_ptr);
                sync_tracked_count(st);
                return false;
            }
            if cns_empty && edits_empty && id_tick == 1 {
                // LayoutGroup::SetChildren reset stock -> reset shadow too.
                st.solvers.get_mut(&solver_ptr).unwrap().solver.reset();
            }
            return true;
        }
        // A Rust-owned solver ignores a live `nui.solvecheck` flip until its next reset.
    }

    let has_entry = st.solvers.contains_key(&solver_ptr);
    // Whenever `id_tick != RUST_ID_TICK_SENTINEL`, always re-verify the enclosing NUI vtable
    // pointer to defeat ABA address reuse by non-NUI solvers (e.g. NWScript Cassowary).
    let is_nui = if has_entry && id_tick == RUST_ID_TICK_SENTINEL {
        true
    } else {
        unsafe { is_nui_group_solver(solver_ptr) }
    };
    if !is_nui {
        if st.solvers.remove(&solver_ptr).is_some() | st.bypass.remove(&solver_ptr) {
            sync_tracked_count(st);
        }
        return false;
    }

    let in_bypass = st.bypass.contains(&solver_ptr);
    let decision = decide_ownership(
        is_nui,
        enabled,
        has_entry,
        in_bypass,
        is_add_edit,
        cns_empty,
        edits_empty,
        id_tick,
    );

    match decision {
        OWN_USE_RUST => true,
        OWN_PASS_STOCK => {
            if has_entry && id_tick != RUST_ID_TICK_SENTINEL {
                // Stale Rust entry for a solver that was reset while fast solve was off.
                st.solvers.remove(&solver_ptr);
                sync_tracked_count(st);
            }
            false
        }
        OWN_ADOPT_FRESH => {
            st.bypass.remove(&solver_ptr);
            if let Some(existing) = st.solvers.get_mut(&solver_ptr) {
                existing.solver.reset();
                existing.check_mode = want_check;
            } else {
                st.solvers.insert(
                    solver_ptr,
                    ActiveSolver {
                        solver: KiwiSolver::new(),
                        check_mode: want_check,
                    },
                );
            }
            sync_tracked_count(st);
            if !want_check {
                unsafe { write_unaligned_at::<u64>(id_tick_addr, RUST_ID_TICK_SENTINEL) };
            }
            true
        }
        _ => false,
    }
}

fn record_delta_stats(
    st: &mut FastSolverState,
    before: cx_core::nui::kiwi_solver::SolverStats,
    after: cx_core::nui::kiwi_solver::SolverStats,
) {
    st.constraints += after.constraints_added.saturating_sub(before.constraints_added);
    st.folded_pins += after.folded_pins.saturating_sub(before.folded_pins);
    st.folded_consts += after.folded_consts.saturating_sub(before.folded_consts);
    st.deduped_eqs += after.deduped_eqs.saturating_sub(before.deduped_eqs);
    st.suggests += after.suggest_calls.saturating_sub(before.suggest_calls);
}

unsafe extern "C" fn on_add_constraint(
    solver_ptr: usize,
    cn_ref: usize,
    replay: *mut KiwiReplay,
) -> i32 {
    if solver_ptr == 0 || cn_ref == 0 {
        return CX_KIWI_CALL_ORIG;
    }
    let mut st = state_lock().lock();
    if !unsafe { prepare_solver(&mut st, solver_ptr, false) } {
        return CX_KIWI_CALL_ORIG;
    }

    let check_mode = st
        .solvers
        .get(&solver_ptr)
        .map(|a| a.check_mode)
        .unwrap_or(false);
    let cn_data = unsafe { read_ptr(cn_ref) };
    let Some((constant, op, strength)) =
        (unsafe { read_constraint_data(cn_data, &mut st.scratch_terms) })
    else {
        if check_mode {
            return drop_shadow_for_check(&mut st, solver_ptr);
        }
        return unsafe { evict_to_stock(&mut st, solver_ptr, replay) };
    };

    let (before, res) = {
        let FastSolverState {
            solvers,
            scratch_terms,
            scratch_dirty,
            ..
        } = &mut *st;
        let active = solvers.get_mut(&solver_ptr).unwrap();
        let before = active.solver.stats();
        let res = active
            .solver
            .add_constraint(cn_data, scratch_terms, constant, op, strength);
        if res.is_ok() && !active.check_mode {
            unsafe { flush_dirty(&mut active.solver, scratch_dirty) };
        }
        (before, res)
    };

    match res {
        Ok(()) => {
            let after = st.solvers.get(&solver_ptr).unwrap().solver.stats();
            record_delta_stats(&mut st, before, after);
            if check_mode {
                // In solvecheck mode, stock runs alongside Rust; verify full variable parity
                // on suggestValue / removeConstraint (when viewport sizes are fixed, avoiding
                // false positives from tied optimal vertices before suggestValue).
                CX_KIWI_CALL_ORIG
            } else {
                CX_KIWI_HANDLED
            }
        }
        Err(_) => {
            if check_mode {
                // In solvecheck mode stock already has prior state; drop shadow and let stock throw.
                drop_shadow_for_check(&mut st, solver_ptr)
            } else {
                unsafe { evict_to_stock(&mut st, solver_ptr, replay) }
            }
        }
    }
}

unsafe extern "C" fn on_remove_constraint(
    solver_ptr: usize,
    cn_ref: usize,
    replay: *mut KiwiReplay,
) -> i32 {
    if solver_ptr == 0 || cn_ref == 0 {
        return CX_KIWI_CALL_ORIG;
    }
    let mut st = state_lock().lock();
    if !unsafe { prepare_solver(&mut st, solver_ptr, false) } {
        return CX_KIWI_CALL_ORIG;
    }

    let cn_data = unsafe { read_ptr(cn_ref) };
    let (res, check_mode) = {
        let FastSolverState {
            solvers,
            scratch_dirty,
            ..
        } = &mut *st;
        let active = solvers.get_mut(&solver_ptr).unwrap();
        let res = active.solver.remove_constraint(cn_data);
        if res.is_ok() && !active.check_mode {
            unsafe { flush_dirty(&mut active.solver, scratch_dirty) };
        }
        (res, active.check_mode)
    };

    match res {
        Ok(()) => {
            if check_mode {
                CX_KIWI_CHECK_ORIG
            } else {
                CX_KIWI_HANDLED
            }
        }
        Err(SolveError::NeedsRebuild) => {
            if unsafe { rebuild_in_rust(&mut st, solver_ptr, Some(cn_data), None) } {
                if check_mode {
                    CX_KIWI_CHECK_ORIG
                } else {
                    CX_KIWI_HANDLED
                }
            } else if check_mode {
                drop_shadow_for_check(&mut st, solver_ptr)
            } else {
                unsafe { evict_to_stock(&mut st, solver_ptr, replay) }
            }
        }
        Err(_) => {
            if check_mode {
                drop_shadow_for_check(&mut st, solver_ptr)
            } else {
                unsafe { evict_to_stock(&mut st, solver_ptr, replay) }
            }
        }
    }
}

unsafe extern "C" fn on_add_edit_variable(
    solver_ptr: usize,
    var_ref: usize,
    strength: f64,
    replay: *mut KiwiReplay,
) -> i32 {
    if solver_ptr == 0 || var_ref == 0 {
        return CX_KIWI_CALL_ORIG;
    }
    let mut st = state_lock().lock();
    if !unsafe { prepare_solver(&mut st, solver_ptr, true) } {
        return CX_KIWI_CALL_ORIG;
    }

    let var_data = unsafe { read_ptr(var_ref) };
    let (res, check_mode) = {
        let FastSolverState {
            solvers,
            scratch_dirty,
            ..
        } = &mut *st;
        let active = solvers.get_mut(&solver_ptr).unwrap();
        let res = active.solver.add_edit_variable(var_data, strength);
        if res.is_ok() && !active.check_mode {
            unsafe { flush_dirty(&mut active.solver, scratch_dirty) };
        }
        (res, active.check_mode)
    };

    match res {
        Ok(()) => {
            if check_mode {
                CX_KIWI_CHECK_ORIG
            } else {
                CX_KIWI_HANDLED
            }
        }
        Err(SolveError::NeedsRebuild) => {
            if unsafe { rebuild_in_rust(&mut st, solver_ptr, None, Some((var_data, strength))) } {
                if check_mode {
                    CX_KIWI_CHECK_ORIG
                } else {
                    CX_KIWI_HANDLED
                }
            } else if check_mode {
                drop_shadow_for_check(&mut st, solver_ptr)
            } else {
                unsafe { evict_to_stock(&mut st, solver_ptr, replay) }
            }
        }
        Err(_) => {
            if check_mode {
                drop_shadow_for_check(&mut st, solver_ptr)
            } else {
                unsafe { evict_to_stock(&mut st, solver_ptr, replay) }
            }
        }
    }
}

unsafe extern "C" fn on_remove_edit_variable(
    solver_ptr: usize,
    var_ref: usize,
    replay: *mut KiwiReplay,
) -> i32 {
    if solver_ptr == 0 || var_ref == 0 {
        return CX_KIWI_CALL_ORIG;
    }
    let mut st = state_lock().lock();
    if !unsafe { prepare_solver(&mut st, solver_ptr, false) } {
        return CX_KIWI_CALL_ORIG;
    }

    let var_data = unsafe { read_ptr(var_ref) };
    let (res, check_mode) = {
        let FastSolverState {
            solvers,
            scratch_dirty,
            ..
        } = &mut *st;
        let active = solvers.get_mut(&solver_ptr).unwrap();
        let res = active.solver.remove_edit_variable(var_data);
        if res.is_ok() && !active.check_mode {
            unsafe { flush_dirty(&mut active.solver, scratch_dirty) };
        }
        (res, active.check_mode)
    };

    match res {
        Ok(()) => {
            if check_mode {
                CX_KIWI_CHECK_ORIG
            } else {
                CX_KIWI_HANDLED
            }
        }
        Err(_) => {
            if check_mode {
                drop_shadow_for_check(&mut st, solver_ptr)
            } else {
                unsafe { evict_to_stock(&mut st, solver_ptr, replay) }
            }
        }
    }
}

unsafe extern "C" fn on_suggest_value(
    solver_ptr: usize,
    var_ref: usize,
    value: f64,
    replay: *mut KiwiReplay,
) -> i32 {
    if solver_ptr == 0 || var_ref == 0 {
        return CX_KIWI_CALL_ORIG;
    }
    let mut st = state_lock().lock();
    if !unsafe { prepare_solver(&mut st, solver_ptr, false) } {
        return CX_KIWI_CALL_ORIG;
    }

    let var_data = unsafe { read_ptr(var_ref) };
    let (before, res, check_mode) = {
        let FastSolverState {
            solvers,
            scratch_dirty,
            ..
        } = &mut *st;
        let active = solvers.get_mut(&solver_ptr).unwrap();
        let before = active.solver.stats();
        let res = active.solver.suggest_value(var_data, value);
        if res.is_ok() && !active.check_mode {
            unsafe { flush_dirty(&mut active.solver, scratch_dirty) };
        }
        (before, res, active.check_mode)
    };

    match res {
        Ok(()) => {
            let after = st.solvers.get(&solver_ptr).unwrap().solver.stats();
            record_delta_stats(&mut st, before, after);
            if check_mode {
                // In solvecheck mode, stock runs alongside Rust; verify full variable parity
                // right after suggestValue completes in stock.
                CX_KIWI_CHECK_ORIG
            } else {
                CX_KIWI_HANDLED
            }
        }
        Err(_) => {
            if check_mode {
                drop_shadow_for_check(&mut st, solver_ptr)
            } else {
                unsafe { evict_to_stock(&mut st, solver_ptr, replay) }
            }
        }
    }
}

/// `nui.solvecheck=1` parity verification: read every variable's solved value from stock's
/// `m_vars`/`m_rows` and compare against our Rust shadow solver.
unsafe extern "C" fn on_post_check(solver_ptr: usize) {
    if solver_ptr == 0 || BROKEN.load(Ordering::Acquire) {
        return;
    }
    let pair_stride_raw = field_offset(LayoutId::KiwiPairStride);
    let pair_id_raw = field_offset(LayoutId::KiwiPairId);
    let pair_val_raw = field_offset(LayoutId::KiwiPairValue);
    let row_const_raw = field_offset(LayoutId::KiwiRowConstant);
    if pair_stride_raw < 16 || pair_id_raw < 0 || pair_val_raw < 0 || row_const_raw < 0 {
        return;
    }
    let pair_stride = pair_stride_raw as usize;
    let pair_id_off = pair_id_raw as usize;
    let pair_val_off = pair_val_raw as usize;
    let row_const_off = row_const_raw as usize;
    if pair_id_off.saturating_add(8) > pair_stride
        || pair_val_off.saturating_add(core::mem::size_of::<usize>()) > pair_stride
    {
        return;
    }

    let Some(vars_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiVars)) else {
        return;
    };
    let Some(vars_end_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiVarsEnd)) else {
        return;
    };
    let Some(rows_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiRows)) else {
        return;
    };
    let Some(rows_end_addr) = add_off(solver_ptr, field_offset(LayoutId::KiwiRowsEnd)) else {
        return;
    };

    let mut st = state_lock().lock();
    let Some(is_check) = st.solvers.get(&solver_ptr).map(|a| a.check_mode) else {
        return;
    };
    if !is_check {
        return;
    }

    let vars_begin = unsafe { read_unaligned_at::<usize>(vars_addr) };
    let vars_end = unsafe { read_unaligned_at::<usize>(vars_end_addr) };
    let rows_begin = unsafe { read_unaligned_at::<usize>(rows_addr) };
    let rows_end = unsafe { read_unaligned_at::<usize>(rows_end_addr) };
    let Some(n_vars) = parse_term_count(vars_begin, vars_end, pair_stride, MAX_VARS) else {
        return;
    };
    let Some(n_rows) = parse_term_count(rows_begin, rows_end, pair_stride, MAX_ROWS) else {
        return;
    };

    let mismatch: Option<(usize, f64, f64)> = {
        let FastSolverState {
            solvers,
            scratch_row_ids,
            ..
        } = &mut *st;
        let active = solvers.get(&solver_ptr).unwrap();
        scratch_row_ids.clear();
        scratch_row_ids.reserve(n_rows);
        for j in 0..n_rows {
            let row_pair = rows_begin + j * pair_stride;
            let id = unsafe { read_unaligned_at::<u64>(row_pair + pair_id_off) };
            scratch_row_ids.push(id);
        }

        let mut found = None;
        for i in 0..n_vars {
            let entry = vars_begin + i * pair_stride;
            let var_ptr = unsafe { read_unaligned_at::<usize>(entry) };
            let sym_id = unsafe { read_unaligned_at::<u64>(entry + 8) };
            let mut stock_val = 0.0f64;
            if let Some(mid) = binary_search_row_id(scratch_row_ids, sym_id) {
                let row_pair = rows_begin + mid * pair_stride;
                let row_ptr = unsafe { read_unaligned_at::<usize>(row_pair + pair_val_off) };
                if row_ptr != 0 {
                    if let Some(c_addr) = row_ptr.checked_add(row_const_off) {
                        stock_val = unsafe { read_unaligned_at::<f64>(c_addr) };
                    }
                }
            }
            let rust_val = active.solver.value_of(var_ptr);
            if !values_match_check(rust_val, stock_val) {
                found = Some((var_ptr, rust_val, stock_val));
                break;
            }
        }
        found
    };

    if let Some((vp, rv, sv_val)) = mismatch {
        // Only dual-run shadows can be dropped: stock holds their full state. A solver Rust
        // owns outright has no stock state and stays Rust-owned until its next reset.
        st.solvers.retain(|_, a| !a.check_mode);
        sync_tracked_count(&st);
        drop(st);
        emit_fail(&format!(
            "solvecheck mismatch on var 0x{vp:x}: rust={rv:.6} stock={sv_val:.6}"
        ));
    }
}

unsafe extern "C" fn on_solver_dtor(solver_ptr: isize) {
    if solver_ptr != 0 && TRACKED_COUNT.load(Ordering::Acquire) != 0 {
        let key = solver_ptr as usize;
        let mut st = state_lock().lock();
        if st.solvers.remove(&key).is_some() | st.bypass.remove(&key) {
            sync_tracked_count(&st);
        }
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::KiwiSolverDtorFn>(&DTOR_ORIG) } {
        unsafe { orig(solver_ptr) };
    }
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_layoutable_dtor(layoutable_ptr: isize) {
    if layoutable_ptr != 0 && TRACKED_COUNT.load(Ordering::Acquire) != 0 {
        let off = GROUP_SOLVER_OFF.load(Ordering::Acquire);
        if off != 0 {
            let solver_key = (layoutable_ptr as usize).wrapping_add(off);
            let mut st = state_lock().lock();
            if st.solvers.remove(&solver_key).is_some() | st.bypass.remove(&solver_key) {
                sync_tracked_count(&st);
            }
        }
    }
    if let Some(orig) = unsafe { read_trampoline::<fns::NuiLayoutableDtorFn>(&LAYOUTABLE_DTOR_ORIG) }
    {
        unsafe { orig(layoutable_ptr) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::boxed::Box;
    use alloc::vec;
    use core::mem::{offset_of, size_of};
    use core::sync::atomic::AtomicUsize;

    use cx_core::nui::kiwi_solver::{OP_EQ, OP_GE, STRENGTH_REQUIRED};
    use cx_core::framework::knob_store::KnobScalarKind;

    static TEST_SERIAL: SpinMutex<()> = SpinMutex::new(());
    static NOTICE_HITS: AtomicUsize = AtomicUsize::new(0);

    const FAKE_GROUP_VPTR: isize = 0x1122_3344_5566_7780usize as isize;
    const FAKE_SINGLE_VPTR: isize = 0x1122_3344_5566_7790usize as isize;
    const NON_NUI_VPTR: isize = 0x7788_99AA_BBCC_DD00usize as isize;

    unsafe extern "C" fn test_notice_cb(_msg: *const u8, _len: usize) {
        NOTICE_HITS.fetch_add(1, Ordering::Relaxed);
    }

    #[repr(C)]
    struct FakeSolverImpl {
        cns: usize,
        cns_end: usize,
        edits: usize,
        edits_end: usize,
        vars: usize,
        vars_end: usize,
        rows: usize,
        rows_end: usize,
        id_tick: u64,
    }

    #[repr(C)]
    struct FakeLayoutGroup {
        vptr: isize,
        _pad: usize,
        solver: FakeSolverImpl,
    }

    #[repr(C)]
    struct FakeVariableData {
        _header: usize,
        value: f64,
    }

    #[repr(C)]
    struct FakeTerm {
        variable: usize,
        coefficient: f64,
    }

    #[repr(C)]
    struct FakeConstraintData {
        terms: usize,
        terms_end: usize,
        constant: f64,
        strength: f64,
        op: i32,
        _pad: i32,
    }

    #[repr(C)]
    struct FakeVarSymPair {
        var_ptr: usize,
        sym_id: u64,
    }

    #[repr(C)]
    struct FakeRowPair {
        sym_id: u64,
        row_ptr: usize,
    }

    #[repr(C)]
    struct FakeRow {
        _pad: usize,
        constant: f64,
    }

    /// Miri-clean raw-owned heap box exposing provenance with zero live `&mut` references.
    struct RawBox<T>(*mut T);

    impl<T> RawBox<T> {
        fn new(val: T) -> Self {
            let p = Box::into_raw(Box::new(val));
            let _ = p.expose_provenance();
            Self(p)
        }
        fn addr(&self) -> usize {
            self.0.expose_provenance()
        }
        fn ptr(&self) -> *mut T {
            self.0
        }
    }

    impl<T> Drop for RawBox<T> {
        fn drop(&mut self) {
            unsafe { drop(Box::from_raw(self.0)) };
        }
    }

    /// Miri-clean raw-owned contiguous array exposing full slice provenance without `&mut`.
    struct RawVec<T> {
        ptr: *mut T,
        len: usize,
        cap: usize,
    }

    impl<T> RawVec<T> {
        fn from_vec(v: Vec<T>) -> Self {
            let mut v = core::mem::ManuallyDrop::new(v);
            let len = v.len();
            let cap = v.capacity();
            let ptr = v.as_mut_ptr();
            let _ = ptr.expose_provenance();
            Self { ptr, len, cap }
        }
        fn begin(&self) -> usize {
            if self.len == 0 {
                0
            } else {
                self.ptr.expose_provenance()
            }
        }
        fn end(&self) -> usize {
            if self.len == 0 {
                0
            } else {
                self.begin() + self.len * size_of::<T>()
            }
        }
    }

    impl<T> Drop for RawVec<T> {
        fn drop(&mut self) {
            unsafe { drop(Vec::from_raw_parts(self.ptr, self.len, self.cap)) };
        }
    }

    fn synthetic_offsets() -> TestOffsets {
        TestOffsets {
            cn_terms: offset_of!(FakeConstraintData, terms) as isize,
            cn_terms_end: offset_of!(FakeConstraintData, terms_end) as isize,
            cn_constant: offset_of!(FakeConstraintData, constant) as isize,
            cn_strength: offset_of!(FakeConstraintData, strength) as isize,
            cn_op: offset_of!(FakeConstraintData, op) as isize,
            term_variable: offset_of!(FakeTerm, variable) as isize,
            term_coefficient: offset_of!(FakeTerm, coefficient) as isize,
            term_stride: size_of::<FakeTerm>() as isize,
            var_value: offset_of!(FakeVariableData, value) as isize,
            solver_cns: offset_of!(FakeSolverImpl, cns) as isize,
            solver_cns_end: offset_of!(FakeSolverImpl, cns_end) as isize,
            solver_edits: offset_of!(FakeSolverImpl, edits) as isize,
            solver_edits_end: offset_of!(FakeSolverImpl, edits_end) as isize,
            solver_vars: offset_of!(FakeSolverImpl, vars) as isize,
            solver_vars_end: offset_of!(FakeSolverImpl, vars_end) as isize,
            solver_rows: offset_of!(FakeSolverImpl, rows) as isize,
            solver_rows_end: offset_of!(FakeSolverImpl, rows_end) as isize,
            solver_id_tick: offset_of!(FakeSolverImpl, id_tick) as isize,
            pair_id: offset_of!(FakeRowPair, sym_id) as isize,
            pair_value: offset_of!(FakeRowPair, row_ptr) as isize,
            pair_stride: size_of::<FakeRowPair>() as isize,
            row_constant: offset_of!(FakeRow, constant) as isize,
        }
    }

    struct TestEnv {
        _lock: crate::platform::sync::SpinGuard<'static, ()>,
    }

    impl TestEnv {
        fn new(check_mode: bool) -> Self {
            let lock = TEST_SERIAL.lock();
            *TEST_OFFSETS.lock() = Some(synthetic_offsets());
            NOTICE_HITS.store(0, Ordering::Relaxed);
            store_opt_fn(&NOTICE_CB, Some(test_notice_cb as NoticeCb));
            GROUP_VPTR.store(FAKE_GROUP_VPTR, Ordering::Release);
            SINGLE_VPTR.store(FAKE_SINGLE_VPTR, Ordering::Release);
            GROUP_SOLVER_OFF.store(offset_of!(FakeLayoutGroup, solver), Ordering::Release);
            DTOR_ORIG.store(core::ptr::null_mut(), Ordering::Release);
            #[cfg(not(target_os = "windows"))]
            LAYOUTABLE_DTOR_ORIG.store(core::ptr::null_mut(), Ordering::Release);
            BROKEN.store(false, Ordering::Release);
            ARMED.store(true, Ordering::Release);
            crate::runtime::knobs::bind(b"nui.enabled", KnobScalarKind::Bool, 1, 1);
            crate::runtime::knobs::bind(b"nui.solve", KnobScalarKind::Bool, 1, 1);
            let chk = u64::from(check_mode);
            crate::runtime::knobs::bind(b"nui.solvecheck", KnobScalarKind::Bool, chk, chk);
            {
                let mut st = state_lock().lock();
                st.owner_tid = 0;
                st.solvers.clear();
                st.bypass.clear();
                st.constraints = 0;
                st.folded_pins = 0;
                st.folded_consts = 0;
                st.deduped_eqs = 0;
                st.suggests = 0;
                st.fallbacks = 0;
                sync_tracked_count(&st);
            }
            Self { _lock: lock }
        }
    }

    impl Drop for TestEnv {
        fn drop(&mut self) {
            {
                let mut st = state_lock().lock();
                st.owner_tid = 0;
                st.solvers.clear();
                st.bypass.clear();
                st.constraints = 0;
                st.folded_pins = 0;
                st.folded_consts = 0;
                st.deduped_eqs = 0;
                st.suggests = 0;
                st.fallbacks = 0;
                sync_tracked_count(&st);
            }
            ARMED.store(false, Ordering::Release);
            BROKEN.store(false, Ordering::Release);
            GROUP_VPTR.store(0, Ordering::Release);
            SINGLE_VPTR.store(0, Ordering::Release);
            GROUP_SOLVER_OFF.store(0, Ordering::Release);
            store_opt_fn::<NoticeCb>(&NOTICE_CB, None);
            crate::runtime::knobs::bind(b"nui.enabled", KnobScalarKind::Bool, 1, 1);
            crate::runtime::knobs::bind(b"nui.solve", KnobScalarKind::Bool, 1, 1);
            crate::runtime::knobs::bind(b"nui.solvecheck", KnobScalarKind::Bool, 0, 0);
            *TEST_OFFSETS.lock() = None;
        }
    }

    fn make_group(vptr: isize) -> RawBox<FakeLayoutGroup> {
        RawBox::new(FakeLayoutGroup {
            vptr,
            _pad: 0,
            solver: FakeSolverImpl {
                cns: 0,
                cns_end: 0,
                edits: 0,
                edits_end: 0,
                vars: 0,
                vars_end: 0,
                rows: 0,
                rows_end: 0,
                id_tick: 1,
            },
        })
    }

    fn solver_addr(g: &RawBox<FakeLayoutGroup>) -> usize {
        g.addr() + offset_of!(FakeLayoutGroup, solver)
    }

    fn make_var(init: f64) -> (RawBox<FakeVariableData>, RawBox<usize>) {
        let vd = RawBox::new(FakeVariableData {
            _header: 0,
            value: init,
        });
        let vref = RawBox::new(vd.addr());
        (vd, vref)
    }

    struct BuiltCn {
        _terms: RawVec<FakeTerm>,
        data: RawBox<FakeConstraintData>,
        cn_ref: RawBox<usize>,
    }

    fn make_cn(terms: Vec<(usize, f64)>, constant: f64, op: i32, strength: f64) -> BuiltCn {
        let raw_terms = RawVec::from_vec(
            terms
                .into_iter()
                .map(|(variable, coefficient)| FakeTerm {
                    variable,
                    coefficient,
                })
                .collect(),
        );
        let data = RawBox::new(FakeConstraintData {
            terms: raw_terms.begin(),
            terms_end: raw_terms.end(),
            constant,
            strength,
            op,
            _pad: 0,
        });
        let cn_ref = RawBox::new(data.addr());
        BuiltCn {
            _terms: raw_terms,
            data,
            cn_ref,
        }
    }

    fn empty_replay() -> KiwiReplay {
        KiwiReplay {
            edits: core::ptr::null(),
            edit_count: 0,
            cns: core::ptr::null(),
            cn_count: 0,
            sugs: core::ptr::null(),
            sug_count: 0,
        }
    }

    #[test]
    fn read_constraint_data_validates_all_bounds_and_null_guards() {
        let _env = TestEnv::new(false);
        let mut out = Vec::new();

        // 1. cn_data == 0 -> None
        assert_eq!(unsafe { read_constraint_data(0, &mut out) }, None);

        // 2. t0 == 0 && t_end != 0 -> None (NULL deref guard)
        let bad_null_terms = RawBox::new(FakeConstraintData {
            terms: 0,
            terms_end: size_of::<FakeTerm>(),
            constant: 0.0,
            strength: STRENGTH_REQUIRED,
            op: OP_EQ as i32,
            _pad: 0,
        });
        assert_eq!(
            unsafe { read_constraint_data(bad_null_terms.addr(), &mut out) },
            None
        );

        // 3. t_end < t0 -> None
        let bad_inv = RawBox::new(FakeConstraintData {
            terms: 0x2000,
            terms_end: 0x1000,
            constant: 0.0,
            strength: STRENGTH_REQUIRED,
            op: OP_EQ as i32,
            _pad: 0,
        });
        assert_eq!(unsafe { read_constraint_data(bad_inv.addr(), &mut out) }, None);

        // 4. Misaligned stride -> None
        let bad_align = RawBox::new(FakeConstraintData {
            terms: 0x1000,
            terms_end: 0x1000 + size_of::<FakeTerm>() + 1,
            constant: 0.0,
            strength: STRENGTH_REQUIRED,
            op: OP_EQ as i32,
            _pad: 0,
        });
        assert_eq!(
            unsafe { read_constraint_data(bad_align.addr(), &mut out) },
            None
        );

        // 5. n > MAX_CONSTRAINTS (1 << 20) -> None
        let bad_huge = RawBox::new(FakeConstraintData {
            terms: 0x1000,
            terms_end: 0x1000 + (MAX_CONSTRAINTS + 1) * size_of::<FakeTerm>(),
            constant: 0.0,
            strength: STRENGTH_REQUIRED,
            op: OP_EQ as i32,
            _pad: 0,
        });
        assert_eq!(
            unsafe { read_constraint_data(bad_huge.addr(), &mut out) },
            None
        );

        // 6. op < 0 -> None
        let bad_op = RawBox::new(FakeConstraintData {
            terms: 0,
            terms_end: 0,
            constant: 1.0,
            strength: STRENGTH_REQUIRED,
            op: -1,
            _pad: 0,
        });
        assert_eq!(unsafe { read_constraint_data(bad_op.addr(), &mut out) }, None);

        // 7. Valid 0-term constraint (both t0 == t_end == 0 and non-null empty)
        let zero_terms = RawBox::new(FakeConstraintData {
            terms: 0,
            terms_end: 0,
            constant: -5.0,
            strength: 100.0,
            op: OP_GE as i32,
            _pad: 0,
        });
        assert_eq!(
            unsafe { read_constraint_data(zero_terms.addr(), &mut out) },
            Some((-5.0, OP_GE, 100.0))
        );
        assert!(out.is_empty());

        // 8. Valid multi-term constraint
        let multi = make_cn(vec![(0x1000, 2.5), (0x1008, -1.25)], 7.0, OP_EQ as i32, STRENGTH_REQUIRED);
        assert_eq!(
            unsafe { read_constraint_data(multi.data.addr(), &mut out) },
            Some((7.0, OP_EQ, STRENGTH_REQUIRED))
        );
        assert_eq!(out, vec![(0x1000, 2.5), (0x1008, -1.25)]);

        // 9. term_stride <= 0 -> None
        {
            let mut o = TEST_OFFSETS.lock();
            o.as_mut().unwrap().term_stride = 0;
        }
        assert_eq!(
            unsafe { read_constraint_data(multi.data.addr(), &mut out) },
            None
        );
    }

    #[test]
    fn on_suggest_value_in_check_mode_returns_check_orig() {
        let _env = TestEnv::new(true);
        let group = make_group(FAKE_GROUP_VPTR);
        let s_addr = solver_addr(&group);
        let (vx, vx_ref) = make_var(0.0);
        let mut replay = empty_replay();

        let rc_edit =
            unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) };
        assert_eq!(rc_edit, CX_KIWI_CHECK_ORIG);
        // Simulate stock `SolverImpl::addEditVariable` advancing `m_id_tick` when called by the thunk.
        unsafe { (*group.ptr()).solver.id_tick = 2 };

        let cn = make_cn(vec![(vx.addr(), 1.0)], 0.0, OP_GE as i32, STRENGTH_REQUIRED);
        let rc_cn = unsafe { on_add_constraint(s_addr, cn.cn_ref.addr(), &mut replay) };
        assert_eq!(rc_cn, CX_KIWI_CALL_ORIG);

        let rc_sug = unsafe { on_suggest_value(s_addr, vx_ref.addr(), 42.0, &mut replay) };
        assert_eq!(
            rc_sug, CX_KIWI_CHECK_ORIG,
            "suggestValue in check_mode must trigger on_post_check"
        );
        assert!(!is_broken());
    }

    #[test]
    fn on_post_check_detects_mismatch_nan_empty_rows_and_malformed_ptrs() {
        // Pure helper unit check on NaN/Inf in either rust_val or stock_val
        assert!(values_match_check(10.0, 10.005));
        assert!(!values_match_check(10.0, 10.02));
        assert!(!values_match_check(f64::NAN, 0.0));
        assert!(!values_match_check(0.0, f64::NAN));
        assert!(!values_match_check(f64::NAN, f64::NAN));
        assert!(!values_match_check(f64::INFINITY, f64::INFINITY));
        assert!(!values_match_check(0.0, f64::NEG_INFINITY));

        // 1. Matching values pass
        {
            let _env = TestEnv::new(true);
            let group = make_group(FAKE_GROUP_VPTR);
            let s_addr = solver_addr(&group);
            let (vx, vx_ref) = make_var(0.0);
            let mut replay = empty_replay();
            assert_eq!(
                unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
                CX_KIWI_CHECK_ORIG
            );
            unsafe { (*group.ptr()).solver.id_tick = 2 };
            assert_eq!(
                unsafe { on_suggest_value(s_addr, vx_ref.addr(), 42.0, &mut replay) },
                CX_KIWI_CHECK_ORIG
            );

            let row = RawBox::new(FakeRow {
                _pad: 0,
                constant: 42.001,
            });
            let vars = RawVec::from_vec(vec![FakeVarSymPair {
                var_ptr: vx.addr(),
                sym_id: 7,
            }]);
            let rows = RawVec::from_vec(vec![FakeRowPair {
                sym_id: 7,
                row_ptr: row.addr(),
            }]);
            unsafe {
                (*group.ptr()).solver.vars = vars.begin();
                (*group.ptr()).solver.vars_end = vars.end();
                (*group.ptr()).solver.rows = rows.begin();
                (*group.ptr()).solver.rows_end = rows.end();
                on_post_check(s_addr);
            }
            assert!(!is_broken());
            assert_eq!(NOTICE_HITS.load(Ordering::Relaxed), 0);

            // Malformed m_vars / m_rows pointers safely no-op without UB
            unsafe {
                (*group.ptr()).solver.vars = 0;
                (*group.ptr()).solver.vars_end = size_of::<FakeVarSymPair>();
                on_post_check(s_addr);
                (*group.ptr()).solver.vars = 0x2000;
                (*group.ptr()).solver.vars_end = 0x1000;
                on_post_check(s_addr);
                (*group.ptr()).solver.vars = vars.begin();
                (*group.ptr()).solver.vars_end = vars.begin() + 3;
                on_post_check(s_addr);
            }
            assert!(!is_broken());
        }

        // 2. > 1e-2 mismatch marks BROKEN and triggers notice
        {
            let _env = TestEnv::new(true);
            let group = make_group(FAKE_GROUP_VPTR);
            let s_addr = solver_addr(&group);
            let (vx, vx_ref) = make_var(0.0);
            let mut replay = empty_replay();
            unsafe {
                on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay);
                (*group.ptr()).solver.id_tick = 2;
                on_suggest_value(s_addr, vx_ref.addr(), 42.0, &mut replay);
            }
            let row = RawBox::new(FakeRow {
                _pad: 0,
                constant: 43.0,
            });
            let vars = RawVec::from_vec(vec![FakeVarSymPair {
                var_ptr: vx.addr(),
                sym_id: 7,
            }]);
            let rows = RawVec::from_vec(vec![FakeRowPair {
                sym_id: 7,
                row_ptr: row.addr(),
            }]);
            unsafe {
                (*group.ptr()).solver.vars = vars.begin();
                (*group.ptr()).solver.vars_end = vars.end();
                (*group.ptr()).solver.rows = rows.begin();
                (*group.ptr()).solver.rows_end = rows.end();
                on_post_check(s_addr);
            }
            assert!(is_broken());
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 0);
            assert_eq!(NOTICE_HITS.load(Ordering::Relaxed), 1);
        }

        // 3. NaN in stock_val marks BROKEN (no NaN bypass!)
        {
            let _env = TestEnv::new(true);
            let group = make_group(FAKE_GROUP_VPTR);
            let s_addr = solver_addr(&group);
            let (vx, vx_ref) = make_var(0.0);
            let mut replay = empty_replay();
            unsafe {
                on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay);
                (*group.ptr()).solver.id_tick = 2;
                on_suggest_value(s_addr, vx_ref.addr(), 10.0, &mut replay);
            }
            let row = RawBox::new(FakeRow {
                _pad: 0,
                constant: f64::NAN,
            });
            let vars = RawVec::from_vec(vec![FakeVarSymPair {
                var_ptr: vx.addr(),
                sym_id: 9,
            }]);
            let rows = RawVec::from_vec(vec![FakeRowPair {
                sym_id: 9,
                row_ptr: row.addr(),
            }]);
            unsafe {
                (*group.ptr()).solver.vars = vars.begin();
                (*group.ptr()).solver.vars_end = vars.end();
                (*group.ptr()).solver.rows = rows.begin();
                (*group.ptr()).solver.rows_end = rows.end();
                on_post_check(s_addr);
            }
            assert!(is_broken());
            assert_eq!(NOTICE_HITS.load(Ordering::Relaxed), 1);
        }

        // 4. Empty m_rows compares rust_val against 0.0 (pass when 0.0, BROKEN when non-zero)
        {
            let _env = TestEnv::new(true);
            let group = make_group(FAKE_GROUP_VPTR);
            let s_addr = solver_addr(&group);
            let (vx, vx_ref) = make_var(0.0);
            let mut replay = empty_replay();
            unsafe {
                on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay);
                (*group.ptr()).solver.id_tick = 2;
            }
            let vars = RawVec::from_vec(vec![FakeVarSymPair {
                var_ptr: vx.addr(),
                sym_id: 3,
            }]);
            unsafe {
                (*group.ptr()).solver.vars = vars.begin();
                (*group.ptr()).solver.vars_end = vars.end();
                (*group.ptr()).solver.rows = 0;
                (*group.ptr()).solver.rows_end = 0;
                on_post_check(s_addr);
            }
            assert!(!is_broken());

            unsafe {
                on_suggest_value(s_addr, vx_ref.addr(), 5.0, &mut replay);
                on_post_check(s_addr);
            }
            assert!(is_broken());
        }
    }

    #[test]
    fn on_add_constraint_null_cn_data_in_check_mode_drops_shadow_without_replay() {
        // In check_mode: cn_data == 0 MUST drop shadow, sync TRACKED_COUNT, return CX_KIWI_CALL_ORIG
        {
            let _env = TestEnv::new(true);
            let group = make_group(FAKE_GROUP_VPTR);
            let s_addr = solver_addr(&group);
            let (_vx, vx_ref) = make_var(0.0);
            let null_cn_ref = RawBox::new(0usize);
            let mut replay = empty_replay();

            assert_eq!(
                unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
                CX_KIWI_CHECK_ORIG
            );
            unsafe { (*group.ptr()).solver.id_tick = 2 };
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 1);

            let rc = unsafe { on_add_constraint(s_addr, null_cn_ref.addr(), &mut replay) };
            assert_eq!(rc, CX_KIWI_CALL_ORIG);
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 0);
            assert_eq!(status_and_reset().fallbacks, 0);
        }

        // In normal mode: cn_data == 0 MUST evict_to_stock and return CX_KIWI_REPLAY_AND_ORIG
        {
            let _env = TestEnv::new(false);
            let group = make_group(FAKE_GROUP_VPTR);
            let s_addr = solver_addr(&group);
            let (_vx, vx_ref) = make_var(0.0);
            let null_cn_ref = RawBox::new(0usize);
            let mut replay = empty_replay();

            assert_eq!(
                unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
                CX_KIWI_HANDLED
            );
            let rc = unsafe { on_add_constraint(s_addr, null_cn_ref.addr(), &mut replay) };
            assert_eq!(rc, CX_KIWI_REPLAY_AND_ORIG);
            assert_eq!(replay.edit_count, 1);
            assert_eq!(unsafe { (*group.ptr()).solver.id_tick }, 1);
            assert_eq!(status_and_reset().fallbacks, 1);
        }
    }

    #[test]
    fn rebuild_in_rust_handles_referenced_pin_removal_and_edit_on_pinned_var() {
        let _env = TestEnv::new(false);
        let group = make_group(FAKE_GROUP_VPTR);
        let s_addr = solver_addr(&group);
        let (vx, vx_ref) = make_var(0.0);
        let (vy, _vy_ref) = make_var(0.0);
        let (vw, _vw_ref) = make_var(0.0);
        let (vz, vz_ref) = make_var(0.0);
        let mut replay = empty_replay();

        // 1. Add edit x, suggest x = 2.0, pin y == 5.0, pin w == 7.0, add x >= y + weak stay y == 0.0
        //    -> x becomes 5.0, y == 5.0, w == 7.0.
        assert_eq!(
            unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(
            unsafe { on_suggest_value(s_addr, vx_ref.addr(), 2.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        let cn_pin_y = make_cn(vec![(vy.addr(), 1.0)], -5.0, OP_EQ as i32, STRENGTH_REQUIRED);
        let cn_pin_w = make_cn(vec![(vw.addr(), 1.0)], -7.0, OP_EQ as i32, STRENGTH_REQUIRED);
        let cn_x_ge_y = make_cn(
            vec![(vx.addr(), 1.0), (vy.addr(), -1.0)],
            0.0,
            OP_GE as i32,
            STRENGTH_REQUIRED,
        );
        let cn_y_stay0 = make_cn(vec![(vy.addr(), 1.0)], 0.0, OP_EQ as i32, 1.0);
        assert_eq!(
            unsafe { on_add_constraint(s_addr, cn_pin_y.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(
            unsafe { on_add_constraint(s_addr, cn_pin_w.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(
            unsafe { on_add_constraint(s_addr, cn_x_ge_y.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(
            unsafe { on_add_constraint(s_addr, cn_y_stay0.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert!((unsafe { (*vx.ptr()).value } - 5.0).abs() < 1e-6);
        assert!((unsafe { (*vy.ptr()).value } - 5.0).abs() < 1e-6);
        assert!((unsafe { (*vw.ptr()).value } - 7.0).abs() < 1e-6);

        // Removing referenced pin y triggers rebuild_in_rust: weak stay pins y uniquely to 0.0 and x to 2.0.
        assert_eq!(
            unsafe { on_remove_constraint(s_addr, cn_pin_y.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert!((unsafe { (*vx.ptr()).value } - 2.0).abs() < 1e-6);
        assert!((unsafe { (*vy.ptr()).value } - 0.0).abs() < 1e-6);
        assert!((unsafe { (*vw.ptr()).value } - 7.0).abs() < 1e-6);

        // Removing unreferenced pin w also zeros dropped variable w cleanly to 0.0.
        assert_eq!(
            unsafe { on_remove_constraint(s_addr, cn_pin_w.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert!((unsafe { (*vw.ptr()).value } - 0.0).abs() < 1e-6);

        // 2. Pin z == 10.0, then add_edit_variable(z) triggers rebuild_in_rust with mark_unpinnable
        let cn_pin_z = make_cn(vec![(vz.addr(), 1.0)], -10.0, OP_EQ as i32, STRENGTH_REQUIRED);
        assert_eq!(
            unsafe { on_add_constraint(s_addr, cn_pin_z.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert!((unsafe { (*vz.ptr()).value } - 10.0).abs() < 1e-6);
        assert_eq!(
            unsafe { on_add_edit_variable(s_addr, vz_ref.addr(), 100.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        // z stays 10.0 because required z == 10.0 still holds; removing cn_pin_z lets suggest move z
        assert!((unsafe { (*vz.ptr()).value } - 10.0).abs() < 1e-6);
        assert_eq!(
            unsafe { on_remove_constraint(s_addr, cn_pin_z.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(
            unsafe { on_suggest_value(s_addr, vz_ref.addr(), 33.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        assert!((unsafe { (*vz.ptr()).value } - 33.0).abs() < 1e-6);
    }

    #[test]
    fn evict_to_stock_populates_replay_restores_tick_and_bypasses() {
        let _env = TestEnv::new(false);
        let group = make_group(FAKE_SINGLE_VPTR);
        let s_addr = solver_addr(&group);
        let (vx, vx_ref) = make_var(0.0);
        let mut replay = empty_replay();

        assert_eq!(
            unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 500.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(unsafe { (*group.ptr()).solver.id_tick }, RUST_ID_TICK_SENTINEL);
        let cn1 = make_cn(vec![(vx.addr(), 1.0)], -10.0, OP_GE as i32, STRENGTH_REQUIRED);
        assert_eq!(
            unsafe { on_add_constraint(s_addr, cn1.cn_ref.addr(), &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(
            unsafe { on_suggest_value(s_addr, vx_ref.addr(), 77.0, &mut replay) },
            CX_KIWI_HANDLED
        );

        // A solver error (non-finite coefficient) is what evicts.
        let bad = make_cn(vec![(vx.addr(), f64::NAN)], 0.0, OP_EQ as i32, STRENGTH_REQUIRED);
        let cn2 = make_cn(vec![(vx.addr(), 1.0)], -20.0, OP_GE as i32, STRENGTH_REQUIRED);
        let rc = unsafe { on_add_constraint(s_addr, bad.cn_ref.addr(), &mut replay) };
        assert_eq!(rc, CX_KIWI_REPLAY_AND_ORIG);
        // Rust owns nothing before C starts the replay (stock may throw on any item).
        assert!(!state_lock().lock().solvers.contains_key(&s_addr));
        assert!(state_lock().lock().bypass.contains(&s_addr));
        assert_eq!(unsafe { (*group.ptr()).solver.id_tick }, 1);
        assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 1); // in bypass

        assert_eq!(replay.edit_count, 1);
        assert_eq!(replay.cn_count, 1);
        assert_eq!(replay.sug_count, 1);
        let re0 = unsafe { *replay.edits };
        let rc0 = unsafe { *replay.cns };
        let rs0 = unsafe { *replay.sugs };
        assert_eq!(re0.var_data, vx.addr());
        assert_eq!(re0.val, 500.0);
        assert_eq!(rc0, cn1.data.addr());
        assert_eq!(rs0.var_data, vx.addr());
        assert_eq!(rs0.val, 77.0);

        // While bypassed, the addConstraint stock issues from inside a replayed addEditVariable
        // (stock still empty, tick 1) passes through and does NOT re-adopt.
        let rc_after = unsafe { on_add_constraint(s_addr, cn2.cn_ref.addr(), &mut replay) };
        assert_eq!(rc_after, CX_KIWI_CALL_ORIG);
        assert_eq!(status_and_reset().fallbacks, 1);
    }

    #[test]
    fn aba_address_reuse_by_non_nui_solver_drops_stale_entry_in_both_modes() {
        for check_mode in [false, true] {
            let _env = TestEnv::new(check_mode);
            let group = make_group(FAKE_GROUP_VPTR);
            let s_addr = solver_addr(&group);
            let (vx, vx_ref) = make_var(0.0);
            let mut replay = empty_replay();

            let expected_edit_rc = if check_mode {
                CX_KIWI_CHECK_ORIG
            } else {
                CX_KIWI_HANDLED
            };
            assert_eq!(
                unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
                expected_edit_rc
            );
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 1);

            // Simulate free (without dtor) + ABA allocation of a non-NUI solver at the same address
            unsafe {
                (*group.ptr()).vptr = NON_NUI_VPTR;
                (*group.ptr()).solver.id_tick = 1;
            }
            let cn = make_cn(vec![(vx.addr(), 1.0)], -1.0, OP_EQ as i32, STRENGTH_REQUIRED);
            let rc = unsafe { on_add_constraint(s_addr, cn.cn_ref.addr(), &mut replay) };
            assert_eq!(
                rc, CX_KIWI_CALL_ORIG,
                "check_mode={check_mode}: non-NUI ABA reuse must pass to stock"
            );
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 0);
            assert_eq!(unsafe { (*group.ptr()).solver.id_tick }, 1);
        }
    }

    #[test]
    fn dtor_hooks_clean_up_solvers_bypass_and_allow_address_reuse() {
        let _env = TestEnv::new(false);
        let group = make_group(FAKE_GROUP_VPTR);
        let s_addr = solver_addr(&group);
        let (vx, vx_ref) = make_var(0.0);
        let mut replay = empty_replay();

        // 1. Adopt -> on_solver_dtor cleans st.solvers
        assert_eq!(
            unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 1);
        unsafe { on_solver_dtor(s_addr as isize) };
        assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 0);

        // 2. Address reuse after dtor cleanly adopts a fresh solver
        unsafe { (*group.ptr()).solver.id_tick = 1 };
        assert_eq!(
            unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        // Evict to bypass -> on_solver_dtor cleans st.bypass too
        let bad_cn = make_cn(vec![(vx.addr(), f64::NAN)], 0.0, OP_EQ as i32, STRENGTH_REQUIRED);
        assert_eq!(
            unsafe { on_add_constraint(s_addr, bad_cn.cn_ref.addr(), &mut replay) },
            CX_KIWI_REPLAY_AND_ORIG
        );
        assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 1);
        unsafe { on_solver_dtor(s_addr as isize) };
        assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 0);

        // 3. On non-Windows, on_layoutable_dtor cleans the embedded solver at base + GROUP_SOLVER_OFF
        #[cfg(not(target_os = "windows"))]
        {
            unsafe { (*group.ptr()).solver.id_tick = 1 };
            assert_eq!(
                unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
                CX_KIWI_HANDLED
            );
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 1);
            unsafe { on_layoutable_dtor(group.addr() as isize) };
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 0);
        }
    }
    #[test]
    fn knob_change_never_evicts_live_rust_solver_and_applies_at_next_reset() {
        for knob in [&b"nui.solve"[..], &b"nui.enabled"[..]] {
            let _env = TestEnv::new(false);
            let group = make_group(FAKE_GROUP_VPTR);
            let s_addr = solver_addr(&group);
            let (vx, vx_ref) = make_var(0.0);
            let mut replay = empty_replay();

            assert_eq!(
                unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
                CX_KIWI_HANDLED
            );
            let cn1 = make_cn(vec![(vx.addr(), 1.0)], -10.0, OP_GE as i32, STRENGTH_REQUIRED);
            assert_eq!(
                unsafe { on_add_constraint(s_addr, cn1.cn_ref.addr(), &mut replay) },
                CX_KIWI_HANDLED
            );

            // The server flips the knob mid-session: every entry point keeps solving in Rust.
            crate::runtime::knobs::bind(knob, KnobScalarKind::Bool, 0, 0);
            let cn2 = make_cn(vec![(vx.addr(), 1.0)], -20.0, OP_GE as i32, STRENGTH_REQUIRED);
            assert_eq!(
                unsafe { on_add_constraint(s_addr, cn2.cn_ref.addr(), &mut replay) },
                CX_KIWI_HANDLED
            );
            assert_eq!(
                unsafe { on_suggest_value(s_addr, vx_ref.addr(), 77.0, &mut replay) },
                CX_KIWI_HANDLED
            );
            assert_eq!(
                unsafe { on_remove_constraint(s_addr, cn2.cn_ref.addr(), &mut replay) },
                CX_KIWI_HANDLED
            );
            assert!((unsafe { (*vx.ptr()).value } - 77.0).abs() < 1e-6);
            assert_eq!(replay.edit_count + replay.cn_count + replay.sug_count, 0);
            assert_eq!(unsafe { (*group.ptr()).solver.id_tick }, RUST_ID_TICK_SENTINEL);
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 1);

            // SetChildren resets the solver: the knob is honoured from here, stock takes over.
            unsafe { (*group.ptr()).solver.id_tick = 1 };
            assert_eq!(
                unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
                CX_KIWI_CALL_ORIG
            );
            assert_eq!(unsafe { (*group.ptr()).solver.id_tick }, 1);
            assert_eq!(TRACKED_COUNT.load(Ordering::Acquire), 0);
            assert_eq!(status_and_reset().fallbacks, 0);
        }
    }

    #[test]
    fn live_solvecheck_flip_and_mismatch_leave_rust_owned_solver_alone() {
        let _env = TestEnv::new(false);
        let owned = make_group(FAKE_GROUP_VPTR);
        let owned_addr = solver_addr(&owned);
        let (vx, vx_ref) = make_var(0.0);
        let mut replay = empty_replay();
        assert_eq!(
            unsafe { on_add_edit_variable(owned_addr, vx_ref.addr(), 1000.0, &mut replay) },
            CX_KIWI_HANDLED
        );

        // solvecheck turned on live: the Rust-owned solver is not evicted into stock.
        crate::runtime::knobs::bind(b"nui.solvecheck", KnobScalarKind::Bool, 1, 1);
        assert_eq!(
            unsafe { on_suggest_value(owned_addr, vx_ref.addr(), 5.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        assert_eq!(replay.edit_count, 0);

        // A second group adopted now runs dual; make its stock side disagree.
        let dual = make_group(FAKE_GROUP_VPTR);
        let dual_addr = solver_addr(&dual);
        let (vy, vy_ref) = make_var(0.0);
        unsafe {
            assert_eq!(
                on_add_edit_variable(dual_addr, vy_ref.addr(), 1000.0, &mut replay),
                CX_KIWI_CHECK_ORIG
            );
            (*dual.ptr()).solver.id_tick = 2;
            on_suggest_value(dual_addr, vy_ref.addr(), 42.0, &mut replay);
        }
        let row = RawBox::new(FakeRow {
            _pad: 0,
            constant: 43.0,
        });
        let vars = RawVec::from_vec(vec![FakeVarSymPair {
            var_ptr: vy.addr(),
            sym_id: 7,
        }]);
        let rows = RawVec::from_vec(vec![FakeRowPair {
            sym_id: 7,
            row_ptr: row.addr(),
        }]);
        unsafe {
            (*dual.ptr()).solver.vars = vars.begin();
            (*dual.ptr()).solver.vars_end = vars.end();
            (*dual.ptr()).solver.rows = rows.begin();
            (*dual.ptr()).solver.rows_end = rows.end();
            on_post_check(dual_addr);
        }
        assert!(is_broken());

        // The mismatch dropped the dual shadow only; the solver with no stock state is kept
        // and keeps solving in Rust until its reset.
        {
            let st = state_lock().lock();
            assert!(!st.solvers.contains_key(&dual_addr));
            assert!(st.solvers.contains_key(&owned_addr));
        }
        assert_eq!(
            unsafe { on_suggest_value(owned_addr, vx_ref.addr(), 9.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        assert!((unsafe { (*vx.ptr()).value } - 9.0).abs() < 1e-6);
    }

    #[test]
    fn partial_lifecycle_install_reports_every_prepared_trampoline() {
        let thunks = [0x10usize, 0x20, 0x30, 0x40, 0x50];

        // Third hook fails: the first two trampolines are still handed out, the rest stay 0.
        let mut origs = [0usize; 5];
        let mut seen = Vec::new();
        let res = install_lifecycle_hooks(
            &mut |sym, handler| {
                seen.push((sym as u32, handler));
                if seen.len() == 3 { 0 } else { 0x7000 + handler }
            },
            &thunks,
            &mut origs,
        );
        assert_eq!(res, Err((2, 0)));
        assert_eq!(origs, [0x7010, 0x7020, 0, 0, 0]);
        assert_eq!(seen.len(), 3, "nothing is prepared after the first failure");
        assert_eq!(seen[0].0, SymId::KiwiAddConstraint as u32);
        assert_eq!(seen[2], (SymId::KiwiAddEditVariable as u32, 0x30));

        // A negative HookPlanErr is a failure too and is never stored as a trampoline.
        let mut origs = [0usize; 5];
        let res = install_lifecycle_hooks(&mut |_, _| -4, &thunks, &mut origs);
        assert_eq!(res, Err((0, -4)));
        assert_eq!(origs, [0; 5]);

        let mut origs = [0usize; 5];
        let res = install_lifecycle_hooks(&mut |_, handler| 0x7000 + handler, &thunks, &mut origs);
        assert_eq!(res, Ok(()));
        assert_eq!(origs, [0x7010, 0x7020, 0x7030, 0x7040, 0x7050]);
    }

    #[test]
    fn required_symbols_cover_every_hook_and_the_only_cleanup_path() {
        for sym in LIFECYCLE_SYMS {
            assert!(REQUIRED_SYMS.contains(&sym));
        }
        assert!(REQUIRED_SYMS.contains(&SymId::KiwiSolverDtor));
        // Linux has no other cleanup: without it the solver must not arm.
        #[cfg(not(target_os = "windows"))]
        assert!(REQUIRED_SYMS.contains(&SymId::NuiLayoutableDtor));
        #[cfg(target_os = "windows")]
        assert!(!REQUIRED_SYMS.contains(&SymId::NuiLayoutableDtor));
    }

    #[test]
    fn removed_constraint_address_can_be_reused_by_a_new_constraint() {
        let _env = TestEnv::new(false);
        let group = make_group(FAKE_GROUP_VPTR);
        let s_addr = solver_addr(&group);
        let (vx, vx_ref) = make_var(0.0);
        let mut replay = empty_replay();
        assert_eq!(
            unsafe { on_add_edit_variable(s_addr, vx_ref.addr(), 1000.0, &mut replay) },
            CX_KIWI_HANDLED
        );
        let cn = make_cn(vec![(vx.addr(), 1.0)], -10.0, OP_GE as i32, STRENGTH_REQUIRED);
        for floor in [10.0, 30.0] {
            // Same ConstraintData address, new contents (freed and reallocated in the engine).
            unsafe { (*cn.data.ptr()).constant = -floor };
            assert_eq!(
                unsafe { on_add_constraint(s_addr, cn.cn_ref.addr(), &mut replay) },
                CX_KIWI_HANDLED
            );
            assert!((unsafe { (*vx.ptr()).value } - floor).abs() < 1e-6);
            assert_eq!(
                unsafe { on_remove_constraint(s_addr, cn.cn_ref.addr(), &mut replay) },
                CX_KIWI_HANDLED
            );
        }
        assert_eq!(status_and_reset().fallbacks, 0);
    }

}
