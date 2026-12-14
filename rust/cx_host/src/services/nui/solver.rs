//! Pure-Rust NUI kiwi layout-solver tableau index (`managed/Services/Nui/NuiSolver.cs`).

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::nui::solver::{
    DUMMY_TYPE, INIT_CAND_CAP, NuiSolverIndex, SLOTS, binary_search_u64, binary_search_usize,
    select_lru_slot, should_compact, should_evict_solver, should_use_stock_walk,
    sort_and_dedup_candidates, valid_empty_id_tick,
};

use crate::engine::builds;
use crate::platform::clock;
use crate::engine::engine_gen::views::{kiwi__impl__Row, kiwi__impl__SolverImpl, kiwi__impl__SymbolPair};
use crate::engine::engine_gen::{LayoutId, SymId, fns};
use crate::runtime::knobs::KnobRef;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_trampoline};
use crate::platform::sync::{LazyGlobal, SpinMutex};

pub type NoticeCb = unsafe extern "C" fn(msg: *const u8, len: usize);

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_SOLVE: KnobRef = KnobRef::new(b"nui.solve");
static K_CHECK: KnobRef = KnobRef::new(b"nui.solvecheck");

static SUB_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NOTICE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static BROKEN: AtomicBool = AtomicBool::new(false);

struct NuiSolverState {
    slots: [NuiSolverIndex; SLOTS],
    clock: u64,
    cand: Vec<usize>,
    buf: Vec<u8>,
    owner_tid: u64,
    calls: i64,
    visited: i64,
    total: i64,
}

impl NuiSolverState {
    fn new() -> Self {
        Self {
            slots: core::array::from_fn(|_| NuiSolverIndex::new()),
            clock: 0,
            cand: Vec::with_capacity(INIT_CAND_CAP),
            buf: Vec::new(),
            owner_tid: 0,
            calls: 0,
            visited: 0,
            total: 0,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<NuiSolverState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<NuiSolverState> {
    STATE.get_or_init(|| SpinMutex::new(NuiSolverState::new()))
}

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct NuiSolverStatus {
    pub off: u8,
    pub calls: i64,
    pub visited: i64,
    pub total: i64,
}

pub fn init(ctx: &mut HostContext<'_>, notice_cb: Option<NoticeCb>) -> bool {
    crate::services::store_opt_fn(&NOTICE_CB, notice_cb);
    let _ = state_lock();
    let orig = ctx.hooks.install_sym(
        SymId::KiwiSubstitute,
        on_substitute as *const () as usize as isize,
    );
    store_trampoline(&SUB_ORIG, orig)
}

pub fn mark_broken() {
    BROKEN.store(true, Ordering::Release);
    let mut st = state_lock().lock();
    for ix in &mut st.slots {
        ix.solver = 0;
    }
}

pub fn is_broken() -> bool {
    BROKEN.load(Ordering::Acquire)
}

fn emit_fail(why: &str) {
    crate::runtime::log::global_always(&format!("NuiSolver: {why} -- NUI layouts solve the stock way"));
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) } {
        let msg = format!("Faster NUI layout solving is off: {why}");
        unsafe { cb(msg.as_ptr(), msg.len()) };
    }
}

fn find_slot_mut<'a>(
    slots: &'a mut [NuiSolverIndex; SLOTS],
    clock: &mut u64,
    solver: usize,
) -> Option<&'a mut NuiSolverIndex> {
    for ix in slots.iter_mut() {
        if ix.solver == solver {
            *clock += 1;
            ix.used = *clock;
            return Some(ix);
        }
    }
    None
}

fn forget_solver(slots: &mut [NuiSolverIndex; SLOTS], solver: usize) {
    for ix in slots.iter_mut() {
        if ix.solver == solver {
            ix.solver = 0;
        }
    }
}

unsafe fn row_has_indexed(row_ptr: isize, stride: isize) -> bool {
    let r = kiwi__impl__Row::new(row_ptr);
    let cells_begin = unsafe { r.cells() };
    let cells_end = unsafe { r.cells_end() };
    if cells_begin == 0 || cells_end <= cells_begin || stride <= 0 {
        return false;
    }
    let cells = kiwi__impl__SymbolPair::new(cells_begin);
    let n = (cells_end - cells_begin) / stride;
    for c in 0..n {
        if unsafe { cells.at(c).r#type() } != DUMMY_TYPE {
            return true;
        }
    }
    false
}

unsafe fn row_may_pivot(obj_ptr: isize, stride: isize) -> bool {
    if obj_ptr == 0 || stride <= 0 {
        return false;
    }
    let r = kiwi__impl__Row::new(obj_ptr);
    let cells_begin = unsafe { r.cells() };
    let cells_end = unsafe { r.cells_end() };
    if cells_begin == 0 || cells_end <= cells_begin {
        return false;
    }
    let cells = kiwi__impl__SymbolPair::new(cells_begin);
    let n = (cells_end - cells_begin) / stride;
    for c in 0..n {
        let cell = cells.at(c);
        if unsafe { cell.r#type() } != DUMMY_TYPE {
            let bits = unsafe { cell.value() } as i64 as u64;
            if f64::from_bits(bits) < 0.0 {
                return true;
            }
        }
    }
    false
}

unsafe fn search_pair(begin: isize, count: usize, stride: isize, target: u64) -> Option<usize> {
    if begin == 0 || count == 0 || stride <= 0 {
        return None;
    }
    if stride == core::mem::size_of::<u64>() as isize && builds::offset(LayoutId::KiwiPairId) == 0 {
        let ids = unsafe {
            core::slice::from_raw_parts(
                core::ptr::with_exposed_provenance::<u64>(begin as usize),
                count,
            )
        };
        return binary_search_u64(ids, target);
    }
    let pairs = kiwi__impl__SymbolPair::new(begin);
    let mut lo = 0usize;
    let mut hi = count;
    while lo < hi {
        let mid = lo + (hi - lo) / 2;
        let id = unsafe { pairs.at(mid as isize).id() };
        if id < target {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    if lo < count && unsafe { pairs.at(lo as isize).id() } == target {
        Some(lo)
    } else {
        None
    }
}

unsafe fn consider_candidate(
    cand: &mut Vec<usize>,
    key: u64,
    sym: u64,
    begin: isize,
    count: usize,
    stride: isize,
) {
    let Some(at) = (unsafe { search_pair(begin, count, stride, key) }) else {
        return;
    };
    let row_ptr = unsafe { kiwi__impl__SymbolPair::new(begin).at(at as isize).value() };
    let r = kiwi__impl__Row::new(row_ptr);
    let cells = unsafe { r.cells() };
    let cells_end = unsafe { r.cells_end() };
    let n = if cells != 0 && cells_end > cells && stride > 0 {
        ((cells_end - cells) / stride) as usize
    } else {
        0
    };
    if unsafe { search_pair(cells, n, stride, sym) }.is_none() {
        return;
    }
    cand.push(at);
}

pub unsafe fn rebuild_index(ix: &mut NuiSolverIndex, begin: isize, end: isize, stride: isize) {
    ix.reset();
    if begin == 0 || end <= begin || stride <= 0 {
        return;
    }
    let count = ((end - begin) / stride) as usize;
    let mut cost = count as i64;
    let entries = kiwi__impl__SymbolPair::new(begin);
    for i in 0..count {
        let e = entries.at(i as isize);
        let row_ptr = unsafe { e.value() };
        let r = kiwi__impl__Row::new(row_ptr);
        let cells_begin = unsafe { r.cells() };
        let cells_end = unsafe { r.cells_end() };
        let n = if cells_begin != 0 && cells_end > cells_begin {
            ((cells_end - cells_begin) / stride) as usize
        } else {
            0
        };
        cost += n as i64;
        let eid = unsafe { e.id() };
        let cells = kiwi__impl__SymbolPair::new(cells_begin);
        for c in 0..n {
            let cell = cells.at(c as isize);
            if unsafe { cell.r#type() } != DUMMY_TYPE {
                ix.add(unsafe { cell.id() }, eid);
            }
        }
    }
    ix.live = ix.nodes;
    ix.cost = cost;
}

pub unsafe fn collect_candidates(
    ix: &NuiSolverIndex,
    cand: &mut Vec<usize>,
    sym: u64,
    begin: isize,
    count: usize,
    art: u64,
    stride: isize,
) -> usize {
    cand.clear();
    let mut node = ix.head_of(sym);
    while node >= 0 {
        let idx = node as usize;
        unsafe { consider_candidate(cand, ix.key_of(idx), sym, begin, count, stride) };
        node = ix.next_of(idx);
    }
    if art != 0 {
        unsafe { consider_candidate(cand, art, sym, begin, count, stride) };
    }
    sort_and_dedup_candidates(cand);
    cand.len()
}

pub unsafe fn check_covered(
    cand: &[usize],
    sym: u64,
    begin: isize,
    count: usize,
    stride: isize,
) -> Option<u64> {
    let entries = kiwi__impl__SymbolPair::new(begin);
    for i in 0..count {
        let e = entries.at(i as isize);
        let r = kiwi__impl__Row::new(unsafe { e.value() });
        let cells_begin = unsafe { r.cells() };
        let cells_end = unsafe { r.cells_end() };
        let n = if cells_begin != 0 && cells_end > cells_begin && stride > 0 {
            ((cells_end - cells_begin) / stride) as usize
        } else {
            0
        };
        if unsafe { search_pair(cells_begin, n, stride, sym) }.is_none() {
            continue;
        }
        if !binary_search_usize(cand, i) {
            return Some(unsafe { e.id() });
        }
    }
    None
}

unsafe fn call_orig(self_ptr: isize, symbol: isize, row: isize) {
    if let Some(orig) = unsafe { read_trampoline::<fns::KiwiSubstituteFn>(&SUB_ORIG) } {
        unsafe { orig(self_ptr, symbol, row) };
    }
}

/// Compiled on both OSes so `cxrs_nui_solver_before_optimize_ptr` is always present.
/// On Windows, `KiwiOptimize` inlines `substitute`, so a negative-coef objective marks the index stale.
pub unsafe extern "C" fn before_optimize(self_ptr: isize, objective: isize) {
    let stride = builds::offset(LayoutId::KiwiPairStride);
    let mut st = state_lock().lock();
    let NuiSolverState {
        ref mut slots,
        ref mut clock,
        ..
    } = *st;
    if let Some(ix) = find_slot_mut(slots, clock, self_ptr as usize) {
        if unsafe { row_may_pivot(objective, stride) } {
            ix.stale = true;
        }
    }
}

pub fn before_optimize_ptr() -> usize {
    before_optimize as *const () as usize
}

pub unsafe extern "C" fn on_substitute(self_ptr: isize, symbol: isize, row: isize) {
    let stride = builds::offset(LayoutId::KiwiPairStride);
    if self_ptr == 0 || symbol == 0 || row == 0 || stride <= 0 {
        unsafe { call_orig(self_ptr, symbol, row) };
        return;
    }

    let sv = kiwi__impl__SolverImpl::new(self_ptr);
    let begin = unsafe { sv.rows() };
    let end = unsafe { sv.rows_end() };
    let count = if end > begin {
        ((end - begin) / stride) as usize
    } else {
        0
    };
    let s = kiwi__impl__SymbolPair::new(symbol);
    let sym = unsafe { s.id() };
    let sym_type = unsafe { s.r#type() };

    let tid = clock::current_tid();
    let enabled = K_ENABLED.bool_or(true);
    let solve = K_SOLVE.bool_or(true);
    let check = K_CHECK.bool_or(false);

    let mut fail_why: Option<String> = None;
    let mut slot_idx: Option<usize> = None;
    let mut k = 0usize;
    let mut used_fast = false;
    let mut taken_cand: Vec<usize> = Vec::new();
    let mut taken_buf: Vec<u8> = Vec::new();

    {
        let mut st = state_lock().lock();
        if st.owner_tid == 0 {
            st.owner_tid = tid;
        }
        let on = enabled && solve && !is_broken() && tid == st.owner_tid;

        if !on {
            forget_solver(&mut st.slots, self_ptr as usize);
        } else {
            let existing = st.slots.iter().position(|ix| ix.solver == self_ptr as usize);
            if begin == end {
                let tick = unsafe { sv.id_tick() };
                if !valid_empty_id_tick(tick) {
                    BROKEN.store(true, Ordering::Release);
                    for ix in &mut st.slots {
                        ix.solver = 0;
                    }
                    fail_why = Some(format!(
                        "an empty kiwi tableau reads symbol counter {tick} (layout rows wrong for this build?)"
                    ));
                } else {
                    let chosen = match existing {
                        Some(idx) => idx,
                        None => {
                            let used: [u64; SLOTS] = core::array::from_fn(|i| st.slots[i].used);
                            select_lru_slot(&used)
                        }
                    };
                    st.slots[chosen].reset();
                    st.slots[chosen].solver = self_ptr as usize;
                    st.clock += 1;
                    st.slots[chosen].used = st.clock;
                    slot_idx = Some(chosen);
                }
            } else if let Some(idx) = existing {
                st.clock += 1;
                st.slots[idx].used = st.clock;
                slot_idx = Some(idx);
            }
        }

        if fail_why.is_none() {
            if let Some(idx) = slot_idx {
                let evict = {
                    let ix = &st.slots[idx];
                    should_evict_solver(sym, ix.stale, ix.saved, ix.cost)
                };
                if evict {
                    st.slots[idx].solver = 0;
                }
            }

            let tracked = slot_idx.is_some_and(|idx| st.slots[idx].solver != 0);
            if should_use_stock_walk(tracked, sym_type) {
                if tracked && unsafe { row_has_indexed(row, stride) } {
                    if let Some(idx) = slot_idx {
                        st.slots[idx].stale = true;
                    }
                }
                st.calls += 1;
                st.visited += count as i64;
                st.total += count as i64;
                drop(st);
                unsafe { call_orig(self_ptr, symbol, row) };
                return;
            }

            let idx = slot_idx.unwrap_or(0);
            if st.slots[idx].stale || st.slots[idx].compact {
                unsafe { rebuild_index(&mut st.slots[idx], begin, end, stride) };
            }
            if st.slots[idx].solver == 0 {
                drop(st);
                unsafe { call_orig(self_ptr, symbol, row) };
                return;
            }

            let art = if unsafe { sv.artificial() } != 0 {
                unsafe { sv.id_tick().wrapping_sub(1) }
            } else {
                0
            };

            let NuiSolverState {
                ref mut slots,
                ref mut cand,
                ref mut buf,
                ..
            } = *st;
            k = unsafe { collect_candidates(&slots[idx], cand, sym, begin, count, art, stride) };

            if check {
                if let Some(missed_id) = unsafe { check_covered(cand, sym, begin, count, stride) } {
                    BROKEN.store(true, Ordering::Release);
                    for s_ix in slots.iter_mut() {
                        s_ix.solver = 0;
                    }
                    fail_why = Some(format!(
                        "the row index missed row {missed_id} holding symbol {sym}"
                    ));
                }
            }

            if fail_why.is_none() && !check && unsafe { sv.infeasible() == sv.infeasible_end() } {
                let need = k * (stride as usize);
                if buf.len() < need {
                    let grow = need.max(buf.len().saturating_mul(2)).max(1);
                    buf.resize(grow, 0);
                }
                let buf_base = buf.as_mut_ptr();
                let entries = kiwi__impl__SymbolPair::new(begin);
                for i in 0..k {
                    let src = core::ptr::with_exposed_provenance::<u8>(
                        entries.at(cand[i] as isize).ptr as usize,
                    );
                    unsafe {
                        core::ptr::copy_nonoverlapping(
                            src,
                            buf_base.add(i * (stride as usize)),
                            stride as usize,
                        )
                    };
                }
                unsafe {
                    sv.set_rows(buf_base as isize);
                    sv.set_rows_end(buf_base.add(k * (stride as usize)) as isize);
                }
                taken_buf = core::mem::take(buf);
                used_fast = true;
            }
            taken_cand = core::mem::take(cand);
        }
    }

    if let Some(why) = fail_why {
        emit_fail(&why);
        unsafe { call_orig(self_ptr, symbol, row) };
        let mut st = state_lock().lock();
        if !taken_cand.is_empty() && st.cand.is_empty() {
            st.cand = taken_cand;
        }
        if !taken_buf.is_empty() && st.buf.is_empty() {
            st.buf = taken_buf;
        }
        st.calls += 1;
        st.visited += count as i64;
        st.total += count as i64;
        return;
    }

    unsafe { call_orig(self_ptr, symbol, row) };

    if used_fast {
        unsafe {
            sv.set_rows(begin);
            sv.set_rows_end(end);
        }
    }

    let cur_begin = unsafe { sv.rows() };
    let mut st = state_lock().lock();
    st.cand = taken_cand;
    if taken_buf.capacity() >= st.buf.capacity() {
        st.buf = taken_buf;
    }

    if used_fast {
        st.visited += k as i64;
        if let Some(idx) = slot_idx {
            st.slots[idx].saved += (count as i64) - (k as i64);
        }
    } else {
        st.visited += count as i64;
    }
    st.calls += 1;
    st.total += count as i64;

    if let Some(idx) = slot_idx {
        let r = kiwi__impl__Row::new(row);
        let cells_begin = unsafe { r.cells() };
        let cells_end = unsafe { r.cells_end() };
        let n = if cells_begin != 0 && cells_end > cells_begin && stride > 0 {
            ((cells_end - cells_begin) / stride) as usize
        } else {
            0
        };
        let cells = kiwi__impl__SymbolPair::new(cells_begin);
        let entries = kiwi__impl__SymbolPair::new(cur_begin);
        let NuiSolverState {
            ref mut slots,
            ref cand,
            ..
        } = *st;
        let ix = &mut slots[idx];
        ix.clear_head(sym);
        for c in 0..n {
            let cell = cells.at(c as isize);
            if unsafe { cell.r#type() } == DUMMY_TYPE {
                continue;
            }
            let cid = unsafe { cell.id() };
            for &row_pos in cand.iter().take(k) {
                let key = unsafe { entries.at(row_pos as isize).id() };
                ix.add(cid, key);
            }
            ix.add(cid, sym);
        }
        if should_compact(ix.nodes, ix.live) {
            ix.compact = true;
        }
    }
}

pub fn status_and_reset() -> NuiSolverStatus {
    let mut st = state_lock().lock();
    let off = u8::from(is_broken() || SUB_ORIG.load(Ordering::Acquire).is_null());
    let status = NuiSolverStatus {
        off,
        calls: st.calls,
        visited: st.visited,
        total: st.total,
    };
    st.calls = 0;
    st.visited = 0;
    st.total = 0;
    status
}

// ---- Isolated SelfCheck handle context ----

pub struct SelfCheckCtx {
    pub ix: NuiSolverIndex,
    pub cand: Vec<usize>,
}

impl SelfCheckCtx {
    pub fn new() -> Self {
        Self {
            ix: NuiSolverIndex::new(),
            cand: Vec::with_capacity(INIT_CAND_CAP),
        }
    }
}

impl Default for SelfCheckCtx {
    fn default() -> Self {
        Self::new()
    }
}
