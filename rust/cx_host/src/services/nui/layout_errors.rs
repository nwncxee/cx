//! Pure-Rust NUI Kiwi layout contradiction explainer
//! (`managed/Services/Nui/NuiLayoutErrors.cs`).

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicPtr, Ordering};

use cx_core::nui::layout_err::{
    Capture, DUMMY_TYPE, Elem, ElemKind, GIVEN_HEIGHT, GIVEN_WIDTH, MAX_ELEMENTS, NEAR_ZERO,
    Rule, Term, UNSATISFIABLE, explain, walk_skip_children, walk_skip_node,
};

use crate::engine::builds;
use crate::engine::engine_gen::fns::NuiHandleErrorFn;
use crate::engine::engine_gen::views::{
    Nui__JSON__IdNode, Nui__JSON__JsonWindow, Nui__Layout__LayoutGroup,
    Nui__Layout__Layoutable, Nui__Layout__Span, kiwi__ConstraintData, kiwi__impl__Row,
    kiwi__impl__SolverImpl, kiwi__impl__SymbolPair,
};
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::knobs::KnobRef;
use crate::platform::native::{c_chars, std_string_parts};
use crate::platform::image::try_read_ptr;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_opt_fn};
use crate::platform::sync::{LazyGlobal, SpinMutex};

pub type NoticeCb = unsafe extern "C" fn(msg: *const u8, len: usize);

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_EXPLAIN: KnobRef = KnobRef::new(b"nui.explain");

static CREATE_ROW_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HANDLE_ERROR_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NOTICE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static GROUP_VPTR: AtomicIsize = AtomicIsize::new(0);
static SINGLE_VPTR: AtomicIsize = AtomicIsize::new(0);
static SPAN_VPTR: AtomicIsize = AtomicIsize::new(0);

static BROKEN: AtomicBool = AtomicBool::new(false);
static EXPLAINED: AtomicI64 = AtomicI64::new(0);
static UNEXPLAINED: AtomicI64 = AtomicI64::new(0);

/// A window explained within this long is not explained again, and at most
/// `EXPLAIN_BURST` windows are explained per period: each explanation logs and posts a notice.
const EXPLAIN_REPEAT_MS: u64 = 10_000;
const EXPLAIN_BURST: u32 = 8;

struct ErrState {
    adding: isize,
    adding_solver: isize,
    pending: Option<Capture>,
    last_window: isize,
    last_window_ms: u64,
    period_start_ms: u64,
    period_count: u32,
}

impl ErrState {
    const fn new() -> Self {
        Self {
            adding: 0,
            adding_solver: 0,
            pending: None,
            last_window: 0,
            last_window_ms: 0,
            period_start_ms: 0,
            period_count: 0,
        }
    }

    /// Whether `window` may be explained at `now_ms`; counts it when it may.
    fn admit(&mut self, window: isize, now_ms: u64) -> bool {
        if window == self.last_window && now_ms.wrapping_sub(self.last_window_ms) < EXPLAIN_REPEAT_MS {
            return false;
        }
        if now_ms.wrapping_sub(self.period_start_ms) >= EXPLAIN_REPEAT_MS {
            self.period_start_ms = now_ms;
            self.period_count = 0;
        }
        if self.period_count >= EXPLAIN_BURST {
            return false;
        }
        self.period_count += 1;
        self.last_window = window;
        self.last_window_ms = now_ms;
        true
    }
}

static STATE: LazyGlobal<SpinMutex<ErrState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<ErrState> {
    STATE.get_or_init(|| SpinMutex::new(ErrState::new()))
}

#[inline]
fn on() -> bool {
    !BROKEN.load(Ordering::Acquire) && K_ENABLED.bool_or(true) && K_EXPLAIN.bool_or(true)
}

fn emit_fail(ctx: Option<&mut HostContext<'_>>, why: &str) {
    BROKEN.store(true, Ordering::Release);
    let line = format!("NuiLayoutErrors: {why} -- a broken NUI layout shows only the stock message");
    if let Some(c) = ctx {
        c.log.always(&line);
    } else {
        crate::runtime::log::global_always(&line);
    }
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) } {
        let msg = format!("Explaining broken NUI layouts is off: {why}");
        unsafe { cb(msg.as_ptr(), msg.len()) };
    }
}

/// Expose `AfterOptimize` callback pointer for `KiwiOptimizeHook.Add(hooks, null, ...)`.
#[inline]
pub fn after_optimize_ptr() -> usize {
    after_optimize as *const () as usize
}

/// Initialize hooks on `kiwi::impl::SolverImpl::createRow` and `Nui::HandleError`.
/// Note: `KiwiOptimizeHook` after-slot is registered by managed caller alongside `NuiSolver`.
pub fn init(ctx: &mut HostContext<'_>, notice_cb: Option<NoticeCb>) -> bool {
    store_opt_fn(&NOTICE_CB, notice_cb);
    let _ = state_lock();
    let classes = [
        "kiwi::impl::SolverImpl",
        "kiwi::impl::Row",
        "kiwi::impl::SymbolPair",
        "kiwi::impl::CnPair",
        "kiwi::ConstraintData",
        "kiwi::Term",
        "Nui::Layout::Layoutable",
        "Nui::Layout::Span",
        "Nui::Layout::LayoutGroup",
        "Nui::JSON::JsonWindow",
        "Nui::JSON::IdNode",
    ];
    let syms = [
        SymId::KiwiCreateRow,
        SymId::KiwiOptimize,
        SymId::NuiHandleError,
        SymId::NuiLayoutGroupVtbl,
        SymId::NuiSingleGroupVtbl,
        SymId::NuiSpanVtbl,
    ];
    if !crate::services::require_classes(ctx, &classes, "NuiLayoutErrors")
        || !crate::services::require_syms(ctx, &syms, "NuiLayoutErrors")
    {
        emit_fail(Some(ctx), "the kiwi or NUI symbols or layout rows did not resolve");
        return false;
    }

    GROUP_VPTR.store(
        crate::engine::abi::vtbl(ctx.symbols.resolve(ctx.builds, SymId::NuiLayoutGroupVtbl)),
        Ordering::Release,
    );
    SINGLE_VPTR.store(
        crate::engine::abi::vtbl(ctx.symbols.resolve(ctx.builds, SymId::NuiSingleGroupVtbl)),
        Ordering::Release,
    );
    SPAN_VPTR.store(
        crate::engine::abi::vtbl(ctx.symbols.resolve(ctx.builds, SymId::NuiSpanVtbl)),
        Ordering::Release,
    );

    #[cfg(target_os = "windows")]
    let cr_cb = on_create_row_win as *const () as usize as isize;
    #[cfg(not(target_os = "windows"))]
    let cr_cb = on_create_row_sysv as *const () as usize as isize;

    let cr_orig = ctx.hooks.install_sym(SymId::KiwiCreateRow, cr_cb);
    let he_orig = ctx.hooks.install_sym(
        SymId::NuiHandleError,
        on_handle_error as *const () as usize as isize,
    );
    let cr_ok = crate::services::store_trampoline(&CREATE_ROW_ORIG, cr_orig);
    let he_ok = crate::services::store_trampoline(&HANDLE_ERROR_ORIG, he_orig);
    let ok = cr_ok && he_ok;
    if !ok {
        emit_fail(Some(ctx), "createRow or HandleError did not hook");
    }
    ok
}

pub fn mark_optimize_failed() {
    emit_fail(None, "createRow, optimize or HandleError did not hook");
}

#[cfg(not(target_os = "windows"))]
type CreateRowFn = unsafe extern "C" fn(isize, isize, isize, isize) -> isize;
#[cfg(target_os = "windows")]
type CreateRowFn = unsafe extern "C" fn(isize, isize, isize, isize) -> isize;

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_create_row_sysv(
    ret: isize,
    self_ptr: isize,
    constraint: isize,
    tag: isize,
) -> isize {
    let Some(orig) = (unsafe { read_trampoline::<CreateRowFn>(&CREATE_ROW_ORIG) }) else {
        return ret;
    };
    let r = unsafe { orig(ret, self_ptr, constraint, tag) };
    unsafe { created(self_ptr, constraint, ret) };
    r
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_create_row_win(
    self_ptr: isize,
    ret: isize,
    constraint: isize,
    tag: isize,
) -> isize {
    let Some(orig) = (unsafe { read_trampoline::<CreateRowFn>(&CREATE_ROW_ORIG) }) else {
        return ret;
    };
    let r = unsafe { orig(self_ptr, ret, constraint, tag) };
    unsafe { created(self_ptr, constraint, ret) };
    r
}

#[inline]
unsafe fn read_ptr_word(addr: isize) -> isize {
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(addr as usize)) }
}

unsafe fn created(solver: isize, constraint: isize, ret: isize) {
    let adding = if constraint != 0 {
        unsafe { read_ptr_word(constraint) }
    } else {
        0
    };
    {
        let mut st = state_lock().lock();
        st.adding_solver = solver;
        st.adding = adding;
    }
    if !on() || ret == 0 {
        return;
    }
    let row_ptr = unsafe { read_ptr_word(ret) };
    let row = kiwi__impl__Row::new(row_ptr);
    if unsafe { row.constant() }.abs() < NEAR_ZERO || !unsafe { all_dummies(row_ptr) } {
        return;
    }
    unsafe { catch_layout(solver, row_ptr) };
}

unsafe extern "C" fn after_optimize(solver: isize, objective: isize) {
    if !on() || solver == 0 || objective == 0 {
        return;
    }
    if objective != unsafe { kiwi__impl__SolverImpl::new(solver).artificial() } {
        return;
    }
    if unsafe { kiwi__impl__Row::new(objective).constant() }.abs() < NEAR_ZERO {
        return;
    }
    unsafe { catch_layout(solver, objective) };
}

unsafe fn catch_layout(solver: isize, row: isize) {
    let group = unsafe { find_group(solver) };
    if group == 0 {
        return;
    }
    let mut cap = Capture::default();
    let vars = unsafe { walk_group(group, &mut cap) };
    let adding = {
        let st = state_lock().lock();
        if st.adding_solver == solver {
            st.adding
        } else {
            0
        }
    };
    unsafe { prove_with_strides(solver, row, adding, &vars, &mut cap) };
    state_lock().lock().pending = Some(cap);
}

unsafe extern "C" fn on_handle_error(self_ptr: isize, tag: isize, message: isize) {
    let cap = state_lock().lock().pending.take();
    let orig = unsafe { read_trampoline::<NuiHandleErrorFn>(&HANDLE_ERROR_ORIG) };
    let msg_bytes = unsafe {
        c_chars(
            core::ptr::with_exposed_provenance::<u8>(message as usize),
            1 << 20,
        )
        .0
    };
    let msg = core::str::from_utf8(msg_bytes).unwrap_or("");
    if !on() || !msg.contains(UNSATISFIABLE) {
        if let Some(f) = orig {
            unsafe { f(self_ptr, tag, message) };
        }
        return;
    }
    let Some(cap) = cap else {
        UNEXPLAINED.fetch_add(1, Ordering::Relaxed);
        crate::runtime::log::global_always(&format!(
            "NuiLayoutErrors: \"{msg}\" but no failing rule was caught (not an addConstraint failure?)"
        ));
        if let Some(f) = orig {
            unsafe { f(self_ptr, tag, message) };
        }
        return;
    };
    let now = crate::platform::clock::monotonic_ms();
    if !state_lock().lock().admit(self_ptr, now) {
        if let Some(f) = orig {
            unsafe { f(self_ptr, tag, message) };
        }
        return;
    }
    let ids = unsafe { collect_ids(self_ptr) };
    let text = explain(msg, &cap, &|ptr| ids.get(&ptr).map(|s| s.as_str()));
    EXPLAINED.fetch_add(1, Ordering::Relaxed);
    crate::runtime::log::global_always(&format!(
        "NuiLayoutErrors: a server window could not lay out --\n{text}"
    ));
    if let Some(cb) = unsafe { read_trampoline::<NoticeCb>(&NOTICE_CB) } {
        let notice = format!(
            "A server window could not lay out: {} of its rules contradict each other. The window lists them; so does cx.log.",
            cap.rules.len()
        );
        unsafe { cb(notice.as_ptr(), notice.len()) };
    }
    let mut nul = Vec::with_capacity(text.len() + 1);
    nul.extend_from_slice(text.as_bytes());
    nul.push(0);
    if let Some(f) = orig {
        unsafe { f(self_ptr, tag, nul.as_ptr() as isize) };
    }
}

unsafe fn find_group(solver: isize) -> isize {
    let g = solver - builds::offset(LayoutId::NuiGroupSolver);
    let Some(vptr) = (unsafe { try_read_ptr(g) }) else {
        return 0;
    };
    let gv = GROUP_VPTR.load(Ordering::Acquire);
    let sv = SINGLE_VPTR.load(Ordering::Acquire);
    if vptr == gv || vptr == sv { g } else { 0 }
}

unsafe fn walk_group(group: isize, cap: &mut Capture) -> BTreeMap<isize, (i32, usize)> {
    let mut vars = BTreeMap::new();
    unsafe { visit_elem(group, -1, 0, 0, cap, &mut vars) };
    let g = Nui__Layout__LayoutGroup::new(group);
    vars.entry(unsafe { g.edit_width() }).or_insert((0, GIVEN_WIDTH));
    vars.entry(unsafe { g.edit_height() }).or_insert((0, GIVEN_HEIGHT));
    let sc = unsafe { g.scale_constraints() };
    if sc != 0 {
        let scale = unsafe { read_ptr_word(sc) };
        if scale != 0 {
            let cd = kiwi__ConstraintData::new(scale);
            let terms = unsafe { cd.terms() };
            if unsafe { cd.terms_end() } != terms.ptr {
                vars.entry(unsafe { terms.variable() }).or_insert((-1, 0));
            }
        }
    }
    vars
}

unsafe fn visit_elem(
    el: isize,
    parent: i32,
    index: i32,
    depth: usize,
    cap: &mut Capture,
    vars: &mut BTreeMap<isize, (i32, usize)>,
) {
    if walk_skip_node(el, cap.elems.len()) {
        return;
    }
    let vptr = unsafe { read_ptr_word(el) };
    let is_group = vptr == GROUP_VPTR.load(Ordering::Acquire) || vptr == SINGLE_VPTR.load(Ordering::Acquire);
    let is_span = vptr == SPAN_VPTR.load(Ordering::Acquire);
    let kind = if is_group {
        ElemKind::Group
    } else if is_span {
        if unsafe { Nui__Layout__Span::new(el).direction() } == 1 {
            ElemKind::Col
        } else {
            ElemKind::Row
        }
    } else {
        ElemKind::Widget
    };
    let me = cap.elems.len() as i32;
    cap.elems.push(Elem {
        ptr: el,
        parent,
        index,
        kind,
    });
    let view = Nui__Layout__Layoutable::new(el);
    let vptr_arr = view.vars_ptr();
    for f in 0..12 {
        let var_ptr = unsafe { core::ptr::read_unaligned(vptr_arr.add(f)) };
        vars.entry(var_ptr).or_insert((me, f));
    }
    if walk_skip_children(is_group, parent, depth) {
        return;
    }
    let c_begin = unsafe { view.children() };
    let c_end = unsafe { view.children_end() };
    let bytes = c_end - c_begin;
    if c_begin == 0 || bytes <= 0 {
        return;
    }
    let child_count = (bytes + 15) / 16;
    for i in 0..child_count {
        let child = unsafe { read_ptr_word(c_begin + i * 16) };
        unsafe { visit_elem(child, me, i as i32, depth + 1, cap, vars) };
    }
}

/// Inspect `solver->m_cns` and `row->m_cells` to collect the contradicting `Rule`s (`Prove`).
///
/// # Safety
/// `solver` and `row` must point to valid Kiwi engine structs (or scratch fixtures).
pub unsafe fn prove_with_strides(
    solver: isize,
    row: isize,
    adding: isize,
    vars: &BTreeMap<isize, (i32, usize)>,
    cap: &mut Capture,
) {
    let cn_stride = builds::offset(LayoutId::KiwiCnStride);
    let pair_stride = builds::offset(LayoutId::KiwiPairStride);
    let term_stride = builds::offset(LayoutId::KiwiTermStride);
    if cn_stride <= 0 || pair_stride <= 0 || term_stride <= 0 {
        return;
    }
    let sv = kiwi__impl__SolverImpl::new(solver);
    let cns = unsafe { sv.cns() };
    let n = (unsafe { sv.cns_end() } - cns.ptr) / cn_stride;
    let mut seen: Vec<isize> = Vec::new();
    let mut unknown: BTreeMap<isize, usize> = BTreeMap::new();
    if adding != 0 && !seen.contains(&adding) {
        seen.push(adding);
        cap.rules
            .push(unsafe { decode_rule(adding, term_stride, vars, &mut unknown, true) });
    }
    let r = kiwi__impl__Row::new(row);
    let r_begin = unsafe { r.cells() };
    let r_end = unsafe { r.cells_end() };
    let m = (r_end - r_begin) / pair_stride;
    let cells = kiwi__impl__SymbolPair::new(r_begin);
    for c in 0..m {
        let id = unsafe { cells.at(c).id() };
        for k in 0..n {
            let e = cns.at(k);
            if unsafe { e.marker() } != id && unsafe { e.other() } != id {
                continue;
            }
            let d = unsafe { e.data() }.ptr;
            if !seen.contains(&d) {
                seen.push(d);
                cap.rules
                    .push(unsafe { decode_rule(d, term_stride, vars, &mut unknown, false) });
            }
            break;
        }
    }
}

unsafe fn decode_rule(
    data: isize,
    term_stride: isize,
    vars: &BTreeMap<isize, (i32, usize)>,
    unknown: &mut BTreeMap<isize, usize>,
    added: bool,
) -> Rule {
    let cd = kiwi__ConstraintData::new(data);
    let constant = unsafe { cd.constant() };
    let strength = unsafe { cd.strength() };
    let op = unsafe { cd.op() };
    let t = unsafe { cd.terms() };
    let n = (unsafe { cd.terms_end() } - t.ptr) / term_stride;
    let mut terms = Vec::with_capacity(n.max(0) as usize);
    for i in 0..n {
        let ti = t.at(i);
        let v = unsafe { ti.variable() };
        let coef = unsafe { ti.coefficient() };
        if let Some(&(elem, field)) = vars.get(&v) {
            terms.push(Term { elem, field, coef });
        } else {
            let next_id = unknown.len() + 1;
            let u = *unknown.entry(v).or_insert(next_id);
            terms.push(Term {
                elem: -2,
                field: u,
                coef,
            });
        }
    }
    Rule {
        terms,
        constant,
        strength,
        op,
        added,
    }
}

/// True when every symbol cell of `row` has type `DUMMY_TYPE` (`AllDummies`).
///
/// # Safety
/// `row` must point to a valid `kiwi::impl::Row`.
pub unsafe fn all_dummies(row: isize) -> bool {
    let stride = builds::offset(LayoutId::KiwiPairStride);
    if row == 0 || stride <= 0 {
        return false;
    }
    let r = kiwi__impl__Row::new(row);
    let begin = unsafe { r.cells() };
    let end = unsafe { r.cells_end() };
    let n = (end - begin) / stride;
    let cells = kiwi__impl__SymbolPair::new(begin);
    for c in 0..n {
        if unsafe { cells.at(c).r#type() } != DUMMY_TYPE {
            return false;
        }
    }
    true
}

/// Longest JSON id kept for naming an element; a server's id can be any length.
const MAX_ID_BYTES: usize = 64;

/// The id as text, cut to `MAX_ID_BYTES` on a char boundary with "..." when longer.
fn clip_id(bytes: &[u8]) -> String {
    let s = String::from_utf8_lossy(bytes);
    if s.len() <= MAX_ID_BYTES {
        return s.into_owned();
    }
    let mut end = MAX_ID_BYTES;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}...", &s[..end])
}

unsafe fn collect_ids(window: isize) -> BTreeMap<isize, String> {
    let mut ids = BTreeMap::new();
    if window == 0 {
        return ids;
    }
    let head = unsafe { Nui__JSON__JsonWindow::new(window).ids_head() };
    let win = cfg!(target_os = "windows");
    let mut node = if win {
        if head == 0 {
            0
        } else {
            unsafe { read_ptr_word(head) }
        }
    } else {
        head
    };
    let end = if win { head } else { 0 };
    let mut i = 0usize;
    while node != 0 && node != end && i < MAX_ELEMENTS {
        let id_node = Nui__JSON__IdNode::new(node);
        let el = unsafe { id_node.element() };
        let parts = unsafe { std_string_parts(id_node.key_ptr().cast_const(), win) };
        if !parts.buf.is_null() {
            let len = (parts.len as usize).min(MAX_ID_BYTES + 1);
            let bytes = unsafe { core::slice::from_raw_parts(parts.buf, len) };
            ids.entry(el).or_insert_with(|| clip_id(bytes));
        }
        node = unsafe { read_ptr_word(node) };
        i += 1;
    }
    ids
}

#[inline]
pub fn status() -> (bool, i64, i64) {
    (
        BROKEN.load(Ordering::Acquire),
        EXPLAINED.load(Ordering::Relaxed),
        UNEXPLAINED.load(Ordering::Relaxed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_id_cuts_on_a_char_boundary() {
        assert_eq!(clip_id(b"short"), "short");
        let mut long = alloc::vec![b'a'; MAX_ID_BYTES - 1];
        long.extend_from_slice("étail".as_bytes());
        let c = clip_id(&long);
        assert_eq!(c.len(), MAX_ID_BYTES - 1 + 3);
        assert!(c.ends_with("a..."));
    }

    #[test]
    fn explainer_admits_a_window_once_per_period_and_caps_the_burst() {
        let mut st = ErrState::new();
        assert!(st.admit(1, 100));
        assert!(!st.admit(1, 200));
        assert!(st.admit(1, 100 + EXPLAIN_REPEAT_MS));
        let mut s2 = ErrState::new();
        let passed = (0..20).filter(|w| s2.admit(*w + 10, 5)).count();
        assert_eq!(passed, EXPLAIN_BURST as usize);
        assert!(s2.admit(99, 5 + EXPLAIN_REPEAT_MS));
    }
}
