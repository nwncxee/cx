//! Phase 13 Slice 3 FFI exports: cold NUI Kiwi layout diagnostics (`NuiLayoutErrors`)
//! and `CxWindows` / `CxTranslate` / `NuiJsonRead` / `CxEvent`.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::size_of;

use cx_core::nui::cx_windows::{
    CxPlan, CxRefusal, CxSet, StdAbiLayout, bound_text_from_json, translate,
};
use cx_core::nui::layout_err::{
    Capture, Elem, ElemKind, REQUIRED_STRENGTH, Rule, Term, UNSATISFIABLE, explain, render_rule,
    why_rule, zero_pins,
};
use cx_core::framework::policy_store::RefusalKind;
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::platform::image::try_read_ptr;
use cx_host::services::nui::cx_windows as nui_cx_windows;
use cx_host::services::nui::cx_windows::{CxEventArena, PolicySetCb, dump_json, find_bind, push_refusal, read_std_string_utf8, string_is};
use cx_host::services::nui::layout_errors as nui_layout_errors;
use cx_host::services::nui::layout_errors::{NoticeCb};

use crate::host::services::{slice_or_empty, with_ffi_host_ctx};

#[inline]
unsafe fn opt_fn<T: Copy>(addr: usize) -> Option<T> {
    if addr == 0 || size_of::<T>() != size_of::<usize>() {
        None
    } else {
        let p = core::ptr::with_exposed_provenance::<()>(addr);
        Some(unsafe { core::mem::transmute_copy::<*const (), T>(&p) })
    }
}

#[inline]
fn abi_from_u8(abi: u8) -> StdAbiLayout {
    if abi != 0 {
        StdAbiLayout::MSVC
    } else {
        StdAbiLayout::GCC
    }
}

#[inline]
fn copy_str_out(s: &str, out_buf: *mut u8, out_cap: usize, out_len: *mut usize) -> u8 {
    let bytes = s.as_bytes();
    if !out_len.is_null() {
        unsafe { *out_len = bytes.len() };
    }
    if out_buf.is_null() || bytes.len() > out_cap {
        return 0;
    }
    if !bytes.is_empty() {
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len()) };
    }
    1
}

// ---------------------------------------------------------------------------
// NuiLayoutErrors
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_layout_err_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    notice_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<NoticeCb>(notice_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_layout_errors::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_layout_err_after_optimize_ptr() -> usize {
    nui_layout_errors::after_optimize_ptr()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_layout_err_mark_opt_failed() {
    nui_layout_errors::mark_optimize_failed();
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_layout_err_status(
    out_broken: *mut u8,
    out_explained: *mut i64,
    out_unexplained: *mut i64,
) {
    let (broken, exp, unexp) = nui_layout_errors::status();
    if !out_broken.is_null() {
        unsafe { *out_broken = u8::from(broken) };
    }
    if !out_explained.is_null() {
        unsafe { *out_explained = exp };
    }
    if !out_unexplained.is_null() {
        unsafe { *out_unexplained = unexp };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_try_read_ptr(addr: isize, out_val: *mut isize) -> u8 {
    match unsafe { try_read_ptr(addr) } {
        Some(v) => {
            if !out_val.is_null() {
                unsafe { *out_val = v };
            }
            1
        }
        None => {
            if !out_val.is_null() {
                unsafe { *out_val = 0 };
            }
            0
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_layout_err_all_dummies(row: isize) -> u8 {
    u8::from(unsafe { nui_layout_errors::all_dummies(row) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_layout_err_sc_prove_explain(
    solver: isize,
    row: isize,
    adding: isize,
    width_var: isize,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
    out_rule_count: *mut i32,
    out_added0: *mut u8,
    out_added1: *mut u8,
) -> u8 {
    let mut cap = Capture::default();
    cap.elems.push(Elem {
        ptr: 1,
        parent: -1,
        index: 0,
        kind: ElemKind::Group,
    });
    cap.elems.push(Elem {
        ptr: 2,
        parent: 0,
        index: 0,
        kind: ElemKind::Row,
    });
    cap.elems.push(Elem {
        ptr: 3,
        parent: 1,
        index: 1,
        kind: ElemKind::Widget,
    });
    let mut vars = BTreeMap::new();
    vars.insert(width_var, (2, 2usize));
    unsafe { nui_layout_errors::prove_with_strides(solver, row, adding, &vars, &mut cap) };
    if !out_rule_count.is_null() {
        unsafe { *out_rule_count = cap.rules.len() as i32 };
    }
    if !out_added0.is_null() {
        unsafe { *out_added0 = cap.rules.first().map_or(0, |r| u8::from(r.added)) };
    }
    if !out_added1.is_null() {
        unsafe { *out_added1 = cap.rules.get(1).map_or(0, |r| u8::from(r.added)) };
    }
    let with_id = explain(UNSATISFIABLE, &cap, &|p| if p == 3 { Some("a") } else { None });
    let without_id = explain(UNSATISFIABLE, &cap, &|_| None);
    let combined = alloc::format!("{with_id}\n---\n{without_id}");
    copy_str_out(&combined, out_buf, out_cap, out_len)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_layout_err_sc_rules() -> u8 {
    let chain = Rule {
        terms: alloc::vec![
            Term { elem: 1, field: 1, coef: 1.0 },
            Term { elem: 1, field: 3, coef: 1.0 },
            Term { elem: 1, field: 11, coef: 1.0 },
            Term { elem: 2, field: 9, coef: 1.0 },
            Term { elem: 2, field: 1, coef: -1.0 },
        ],
        constant: 4.0,
        strength: REQUIRED_STRENGTH,
        op: 2,
        added: false,
    };
    let name_ab = |e: usize| if e == 1 { String::from("A") } else { String::from("B") };
    let chain_zero = alloc::vec![(1, 11usize), (2, 9usize)];
    if render_rule(&chain, &name_ab, &chain_zero) != "A.y + A.height + 4 == B.y" {
        return 0;
    }

    let bound = Rule {
        terms: alloc::vec![Term { elem: 2, field: 2, coef: 1.0 }],
        constant: 0.0,
        strength: REQUIRED_STRENGTH,
        op: 1,
        added: false,
    };
    let name_b = |_: usize| String::from("B");
    if render_rule(&bound, &name_b, &[]) != "B.width >= 0" || !why_rule(&bound).starts_with("NUI's own") {
        return 0;
    }

    let pin = Rule {
        terms: alloc::vec![Term { elem: 2, field: 9, coef: 1.0 }],
        constant: 0.0,
        strength: REQUIRED_STRENGTH,
        op: 2,
        added: false,
    };
    let zero = zero_pins(&Capture {
        elems: Vec::new(),
        rules: alloc::vec![pin.clone()],
    });
    if !zero.contains(&(2, 9)) || !render_rule(&pin, &name_b, &zero).is_empty() {
        return 0;
    }

    let margin = Rule {
        terms: alloc::vec![
            Term { elem: 2, field: 1, coef: 1.0 },
            Term { elem: 2, field: 9, coef: 1.0 },
        ],
        constant: 0.0,
        strength: REQUIRED_STRENGTH,
        op: 2,
        added: false,
    };
    if render_rule(&margin, &name_b, &zero) != "B.y == 0"
        || render_rule(&margin, &name_b, &[]) != "B.y + B.margin.top == 0"
    {
        return 0;
    }

    let sized = Rule {
        terms: alloc::vec![
            Term { elem: -1, field: 0, coef: 100.0 },
            Term { elem: 2, field: 2, coef: -1.0 },
        ],
        constant: 0.0,
        strength: REQUIRED_STRENGTH,
        op: 2,
        added: false,
    };
    if render_rule(&sized, &name_b, &[]) != "100 * UI scale == B.width"
        || why_rule(&sized) != "\"width\": 100 in the JSON"
    {
        return 0;
    }

    let aspect = Rule {
        terms: alloc::vec![
            Term { elem: 2, field: 2, coef: 0.5 },
            Term { elem: 2, field: 3, coef: -1.0 },
        ],
        constant: 0.0,
        strength: REQUIRED_STRENGTH,
        op: 2,
        added: false,
    };
    if why_rule(&aspect) != "\"aspect\": 2 in the JSON" {
        return 0;
    }
    1
}

// ---------------------------------------------------------------------------
// CxWindows + CxTranslate + NuiJsonRead + CxEvent
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    policy_set_cb: usize,
) -> u8 {
    let cb = unsafe { opt_fn::<PolicySetCb>(policy_set_cb) };
    unsafe { with_ffi_host_ctx(hooks, frames, |ctx| nui_cx_windows::init(ctx, cb)) }
        .map(u8::from)
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_cx_armed() -> u8 {
    u8::from(nui_cx_windows::is_armed())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_json_dump(
    json: isize,
    abi: u8,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> u8 {
    let Some(text) = (unsafe { dump_json(json, abi_from_u8(abi)) }) else {
        return 0;
    };
    copy_str_out(&text, out_buf, out_cap, out_len)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_json_read_string(
    s: *const u8,
    abi: u8,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> u8 {
    let Some(text) = (unsafe { read_std_string_utf8(s, abi_from_u8(abi)) }) else {
        return 0;
    };
    copy_str_out(&text, out_buf, out_cap, out_len)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_json_string_is(
    s: isize,
    abi: u8,
    utf8_ptr: *const u8,
    utf8_len: usize,
) -> u8 {
    let utf8 = unsafe { slice_or_empty(utf8_ptr, utf8_len) };
    u8::from(unsafe { string_is(s, abi_from_u8(abi), utf8) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_json_find_bind(
    json: isize,
    abi: u8,
    name_ptr: *const u8,
    name_len: usize,
) -> isize {
    let name_bytes = unsafe { slice_or_empty(name_ptr, name_len) };
    let Ok(name) = core::str::from_utf8(name_bytes) else {
        return 0;
    };
    unsafe { find_bind(json, name, abi_from_u8(abi)) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_nui_cx_arena_new() -> *mut CxEventArena {
    Box::into_raw(Box::new(CxEventArena::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_arena_free(arena: *mut CxEventArena) {
    if !arena.is_null() {
        drop(unsafe { Box::from_raw(arena) });
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_arena_new_array(
    arena: *mut CxEventArena,
    abi: u8,
    ptrs: *const *const u8,
    lens: *const usize,
    count: usize,
) -> isize {
    let Some(a) = (unsafe { arena.as_mut() }) else {
        return 0;
    };
    if count > 0 && (ptrs.is_null() || lens.is_null()) {
        return 0;
    }
    let mut slices: Vec<&[u8]> = Vec::with_capacity(count);
    for i in 0..count {
        let p = unsafe { *ptrs.add(i) };
        let l = unsafe { *lens.add(i) };
        slices.push(unsafe { slice_or_empty(p, l) });
    }
    a.new_array(abi_from_u8(abi), &slices)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_plan_translate(
    win_ptr: *const u8,
    win_len: usize,
    json_ptr: *const u8,
    json_len: usize,
) -> *mut CxPlan {
    let win = core::str::from_utf8(unsafe { slice_or_empty(win_ptr, win_len) }).unwrap_or("");
    let json = core::str::from_utf8(unsafe { slice_or_empty(json_ptr, json_len) }).unwrap_or("");
    Box::into_raw(Box::new(translate(win, json)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_plan_free(plan: *mut CxPlan) {
    if !plan.is_null() {
        drop(unsafe { Box::from_raw(plan) });
    }
}

#[inline]
fn copy_opt_str_out(
    opt: Option<&str>,
    buf: *mut u8,
    cap: usize,
    len: *mut usize,
    out_has: *mut u8,
) -> u8 {
    match opt {
        Some(s) => {
            if !out_has.is_null() {
                unsafe { *out_has = 1 };
            }
            copy_str_out(s, buf, cap, len)
        }
        None => {
            if !out_has.is_null() {
                unsafe { *out_has = 0 };
            }
            if !len.is_null() {
                unsafe { *len = 0 };
            }
            1
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_plan_counts(
    plan: *const CxPlan,
    out_sets: *mut usize,
    out_refused: *mut usize,
) {
    let Some(p) = (unsafe { plan.as_ref() }) else {
        return;
    };
    if !out_sets.is_null() {
        unsafe { *out_sets = p.sets.len() };
    }
    if !out_refused.is_null() {
        unsafe { *out_refused = p.refused.len() };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_plan_headless(plan: *const CxPlan) -> u8 {
    unsafe { plan.as_ref() }.map_or(0, |p| u8::from(p.headless))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_plan_payload_bind(
    plan: *const CxPlan,
    bind_buf: *mut u8,
    bind_cap: usize,
    bind_len: *mut usize,
    out_has_bind: *mut u8,
) -> u8 {
    let Some(p) = (unsafe { plan.as_ref() }) else {
        return copy_opt_str_out(None, bind_buf, bind_cap, bind_len, out_has_bind);
    };
    copy_opt_str_out(
        p.payload_bind.as_deref(),
        bind_buf,
        bind_cap,
        bind_len,
        out_has_bind,
    )
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_plan_set_at(
    plan: *const CxPlan,
    idx: usize,
    key_buf: *mut u8,
    key_cap: usize,
    key_len: *mut usize,
    val_buf: *mut u8,
    val_cap: usize,
    val_len: *mut usize,
    bind_buf: *mut u8,
    bind_cap: usize,
    bind_len: *mut usize,
    out_has_bind: *mut u8,
) -> u8 {
    let Some(p) = (unsafe { plan.as_ref() }) else {
        return 0;
    };
    let Some(CxSet { key, value, bind }) = p.sets.get(idx) else {
        return 0;
    };
    let a = copy_str_out(key, key_buf, key_cap, key_len);
    let b = copy_str_out(value, val_buf, val_cap, val_len);
    let c = copy_opt_str_out(bind.as_deref(), bind_buf, bind_cap, bind_len, out_has_bind);
    if a != 0 && b != 0 && c != 0 { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_plan_refusal_at(
    plan: *const CxPlan,
    idx: usize,
    out_kind: *mut u8,
    key_buf: *mut u8,
    key_cap: usize,
    key_len: *mut usize,
    val_buf: *mut u8,
    val_cap: usize,
    val_len: *mut usize,
    reason_buf: *mut u8,
    reason_cap: usize,
    reason_len: *mut usize,
) -> u8 {
    let Some(p) = (unsafe { plan.as_ref() }) else {
        return 0;
    };
    let Some(r) = p.refused.get(idx) else {
        return 0;
    };
    if !out_kind.is_null() {
        unsafe { *out_kind = r.kind as u8 };
    }
    let a = copy_str_out(&r.key, key_buf, key_cap, key_len);
    let b = copy_str_out(&r.value, val_buf, val_cap, val_len);
    let c = copy_str_out(&r.reason, reason_buf, reason_cap, reason_len);
    if a != 0 && b != 0 && c != 0 { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_bound_text(
    json_ptr: *const u8,
    json_len: usize,
    out_buf: *mut u8,
    out_cap: usize,
    out_len: *mut usize,
) -> u8 {
    let json = core::str::from_utf8(unsafe { slice_or_empty(json_ptr, json_len) }).unwrap_or("");
    let Some(text) = bound_text_from_json(json) else {
        if !out_len.is_null() {
            unsafe { *out_len = 0 };
        }
        return 0;
    };
    copy_str_out(&text, out_buf, out_cap, out_len)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_nui_cx_event_push_refusal(
    window: isize,
    kind: u8,
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
    reason_ptr: *const u8,
    reason_len: usize,
) -> u8 {
    let k = match kind {
        0 => RefusalKind::Line,
        1 => RefusalKind::Knob,
        2 => RefusalKind::Window,
        3 => RefusalKind::Card,
        4 => RefusalKind::Style,
        5 => RefusalKind::Model,
        6 => RefusalKind::Held,
        _ => RefusalKind::Property,
    };
    let r = CxRefusal {
        kind: k,
        key: String::from_utf8_lossy(unsafe { slice_or_empty(key_ptr, key_len) }).into_owned(),
        value: String::from_utf8_lossy(unsafe { slice_or_empty(val_ptr, val_len) }).into_owned(),
        reason: String::from_utf8_lossy(unsafe { slice_or_empty(reason_ptr, reason_len) })
            .into_owned(),
    };
    u8::from(unsafe { push_refusal(window, &r) })
}

// ---------------------------------------------------------------------------
// Miri-clean unit tests (GCC & MSVC containers + deques + CxTranslate + LayoutErr)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use cx_host::services::nui::cx_windows::walk_bind_queue;

    struct Arena(Vec<Vec<u64>>);

    impl Arena {
        fn new() -> Self {
            Self(Vec::new())
        }
        fn alloc(&mut self, bytes: usize) -> isize {
            let v = alloc::vec![0u64; (bytes.max(8) + 7) / 8];
            let p = v.as_ptr() as isize;
            self.0.push(v);
            p
        }
    }

    unsafe fn write_u8(p: isize, v: u8) {
        unsafe { core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<u8>(p as usize), v) };
    }
    unsafe fn write_i64(p: isize, v: i64) {
        unsafe { core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<i64>(p as usize), v) };
    }
    unsafe fn write_u64(p: isize, v: u64) {
        unsafe { core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<u64>(p as usize), v) };
    }
    unsafe fn write_f64(p: isize, v: f64) {
        unsafe { core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<f64>(p as usize), v) };
    }
    unsafe fn write_isize(p: isize, v: isize) {
        unsafe { core::ptr::write_unaligned(core::ptr::with_exposed_provenance_mut::<isize>(p as usize), v) };
    }
    unsafe fn copy_val(dst: isize, src: isize) {
        unsafe {
            core::ptr::copy_nonoverlapping(
                core::ptr::with_exposed_provenance::<u8>(src as usize),
                core::ptr::with_exposed_provenance_mut::<u8>(dst as usize),
                16,
            );
        }
    }

    unsafe fn set_std_str(a: &mut Arena, s: isize, abi: StdAbiLayout, text: &[u8]) {
        let chars = if text.len() > 15 {
            a.alloc(text.len() + 1)
        } else {
            s + abi.str_inline_at as isize
        };
        for (i, &b) in text.iter().enumerate() {
            unsafe { write_u8(chars + i as isize, b) };
        }
        let heap = text.len() > 15;
        if heap || abi.str_cap_at < 0 {
            unsafe { write_isize(s, chars) };
        }
        unsafe { write_u64(s + abi.str_size_at as isize, text.len() as u64) };
        if abi.str_cap_at >= 0 {
            unsafe { write_u64(s + abi.str_cap_at, if heap { text.len() as u64 } else { 15 }) };
        } else if heap {
            unsafe { write_u64(s + abi.str_inline_at as isize, text.len() as u64) };
        }
    }

    unsafe fn mk_str(a: &mut Arena, abi: StdAbiLayout, text: &str) -> isize {
        let s = a.alloc(32);
        unsafe { set_std_str(a, s, abi, text.as_bytes()) };
        let j = a.alloc(16);
        unsafe {
            write_u8(j, 3);
            write_isize(j + 8, s);
        }
        j
    }

    unsafe fn mk_int(a: &mut Arena, v: i64) -> isize {
        let j = a.alloc(16);
        unsafe {
            write_u8(j, 5);
            write_i64(j + 8, v);
        }
        j
    }

    unsafe fn mk_null(a: &mut Arena) -> isize {
        a.alloc(16)
    }

    unsafe fn mk_bool(a: &mut Arena, b: bool) -> isize {
        let j = a.alloc(16);
        unsafe {
            write_u8(j, 4);
            write_u8(j + 8, u8::from(b));
        }
        j
    }

    unsafe fn mk_float(a: &mut Arena, f: f64) -> isize {
        let j = a.alloc(16);
        unsafe {
            write_u8(j, 7);
            write_f64(j + 8, f);
        }
        j
    }

    unsafe fn mk_arr(a: &mut Arena, items: &[isize]) -> isize {
        let vec = a.alloc(24);
        let elems = a.alloc(16 * items.len().max(1));
        for (i, &it) in items.iter().enumerate() {
            unsafe { copy_val(elems + (i * 16) as isize, it) };
        }
        unsafe {
            write_isize(vec, elems);
            write_isize(vec + 8, elems + (items.len() * 16) as isize);
        }
        let j = a.alloc(16);
        unsafe {
            write_u8(j, 2);
            write_isize(j + 8, vec);
        }
        j
    }

    unsafe fn build_tree(
        a: &mut Arena,
        abi: StdAbiLayout,
        sorted: &[(&str, isize)],
        lo: isize,
        hi: isize,
        parent: isize,
        head: isize,
    ) -> isize {
        if lo > hi {
            return 0;
        }
        let mid = ((lo + hi) / 2) as usize;
        let n = a.alloc(80);
        let left = unsafe { build_tree(a, abi, sorted, lo, mid as isize - 1, n, head) };
        let right = unsafe { build_tree(a, abi, sorted, mid as isize + 1, hi, n, head) };
        unsafe {
            set_std_str(a, n + 32, abi, sorted[mid].0.as_bytes());
            copy_val(n + 64, sorted[mid].1);
            let none = if abi.map_head_node { head } else { 0 };
            write_isize(n + abi.node_left_at as isize, if left == 0 { none } else { left });
            write_isize(n + abi.node_parent_at as isize, if parent == 0 { none } else { parent });
            write_isize(n + abi.node_right_at as isize, if right == 0 { none } else { right });
        }
        n
    }

    unsafe fn mk_obj(a: &mut Arena, abi: StdAbiLayout, members: &[(&str, isize)]) -> isize {
        let mut sorted: Vec<(&str, isize)> = members.to_vec();
        sorted.sort_by(|x, y| x.0.cmp(y.0));
        let head = a.alloc(80);
        if abi.map_head_node {
            unsafe { write_u8(head + abi.node_nil_at as isize, 1) };
        }
        let root = if sorted.is_empty() {
            0
        } else {
            unsafe { build_tree(a, abi, &sorted, 0, sorted.len() as isize - 1, 0, head) }
        };
        let map = a.alloc(48);
        unsafe {
            if abi.map_head_node {
                write_isize(map + abi.map_root_at as isize, head);
                write_isize(head + abi.map_head_parent_at as isize, if root == 0 { head } else { root });
            } else {
                write_isize(map + abi.map_root_at as isize, root);
            }
        }
        let j = a.alloc(16);
        unsafe {
            write_u8(j, 1);
            write_isize(j + 8, map);
        }
        j
    }

    #[test]
    fn nui_cold_json_gcc_and_msvc_roundtrip_miri() {
        let mut a = Arena::new();
        for abi in [StdAbiLayout::GCC, StdAbiLayout::MSVC] {
            unsafe {
                let s_long = mk_str(&mut a, abi, "a \"quoted\" word that is longer than fifteen bytes");
                let s_x = mk_str(&mut a, abi, "x");
                let i42 = mk_int(&mut a, 42);
                let i1 = mk_int(&mut a, 1);
                let b1 = mk_bool(&mut a, true);
                let arr = mk_arr(&mut a, &[i1, s_x, b1]);
                let n0 = mk_null(&mut a);
                let n1 = mk_null(&mut a);
                let f25 = mk_float(&mut a, 2.5);
                let inner = mk_obj(&mut a, abi, &[("z", n1), ("a", f25)]);
                let doc = mk_obj(
                    &mut a,
                    abi,
                    &[
                        ("name", s_long),
                        ("n", i42),
                        ("list", arr),
                        ("zeta", n0),
                        ("inner", inner),
                    ],
                );
                let dumped = dump_json(doc, abi).unwrap();
                assert_eq!(
                    dumped,
                    "{\"inner\":{\"a\":2.5,\"z\":null},\"list\":[1,\"x\",true],\"n\":42,\"name\":\"a \\\"quoted\\\" word that is longer than fifteen bytes\",\"zeta\":null}"
                );
                let empty = mk_obj(&mut a, abi, &[]);
                assert_eq!(dump_json(empty, abi).as_deref(), Some("{}"));
                let esc = mk_str(&mut a, abi, "line\nbreak \u{00e9}");
                assert_eq!(dump_json(esc, abi).as_deref(), Some("\"line\\nbreak \u{00e9}\""));

                // FindBind in nested obj + arr
                let leaf_val = mk_str(&mut a, abi, "yaw");
                let leaf = mk_obj(&mut a, abi, &[("bind", leaf_val)]);
                let wrap = mk_obj(&mut a, abi, &[("v", leaf)]);
                let two = mk_int(&mut a, 2);
                let kids = mk_arr(&mut a, &[wrap, two]);
                let one = mk_int(&mut a, 1);
                let tree = mk_obj(&mut a, abi, &[("a", one), ("kids", kids)]);
                assert_ne!(find_bind(tree, "yaw", abi), 0);
                assert_eq!(find_bind(tree, "pitch", abi), 0);

                // CxEventArena array roundtrip
                let mut arena = CxEventArena::new();
                let ev_arr = arena.new_array(
                    abi,
                    &[
                        b"refused",
                        b"model",
                        b"model.k.zoom",
                        b"a reason that is longer than fifteen bytes",
                    ],
                );
                assert_eq!(
                    dump_json(ev_arr, abi).as_deref(),
                    Some("[\"refused\",\"model\",\"model.k.zoom\",\"a reason that is longer than fifteen bytes\"]")
                );
            }
        }
    }

    #[test]
    fn nui_cold_deque_gcc_and_msvc_shapes_miri() {
        let mut a = Arena::new();
        const STRIDE: isize = 48; // 32B std::string name @0 + 16B json @32
        const NAME_OFF: isize = 0;
        const JSON_OFF: isize = 32;

        // MSVC circular map deque
        unsafe {
            let q = a.alloc(48);
            let map = a.alloc(32); // 4 pointers (mask = 3)
            let r0 = a.alloc(STRIDE as usize);
            let r1 = a.alloc(STRIDE as usize);
            set_std_str(&mut a, r0 + NAME_OFF, StdAbiLayout::MSVC, b"alpha");
            set_std_str(&mut a, r1 + NAME_OFF, StdAbiLayout::MSVC, b"beta_long_key_name");
            write_isize(map + 3 * 8, r0);
            write_isize(map + 0 * 8, r1);
            write_isize(q + 8, map);
            write_u64(q + 16, 4);
            write_u64(q + 24, 3); // wrap around slot 3 -> 0
            write_u64(q + 32, 2);
            let mut seen = Vec::new();
            walk_bind_queue(q, STRIDE, NAME_OFF, JSON_OFF, true, |np, _| {
                seen.push(read_std_string_utf8(np as *const u8, StdAbiLayout::MSVC).unwrap());
            });
            assert_eq!(seen, alloc::vec!["alpha", "beta_long_key_name"]);
        }

        // GCC libstdc++ chunked deque crossing node boundary (rec #7 -> node[1][0])
        unsafe {
            let q = a.alloc(80);
            let nodes_arr = a.alloc(16);
            let chunk0 = a.alloc((8 * STRIDE) as usize);
            let chunk1 = a.alloc((8 * STRIDE) as usize);
            write_isize(nodes_arr, chunk0);
            write_isize(nodes_arr + 8, chunk1);
            let rec_first = chunk0 + 7 * STRIDE;
            let rec_second = chunk1;
            set_std_str(&mut a, rec_first + NAME_OFF, StdAbiLayout::GCC, b"k7");
            set_std_str(&mut a, rec_second + NAME_OFF, StdAbiLayout::GCC, b"k8_past_boundary");
            // start @16: cur=rec_first, first=chunk0, last=chunk0+8*STRIDE (@16+16=32), node=&nodes_arr[0] (@16+24=40)
            write_isize(q + 16, rec_first);
            write_isize(q + 32, chunk0 + 8 * STRIDE);
            write_isize(q + 40, nodes_arr);
            // finish @48: cur=chunk1 + STRIDE (1 past rec_second)
            write_isize(q + 48, chunk1 + STRIDE);
            let mut seen = Vec::new();
            walk_bind_queue(q, STRIDE, NAME_OFF, JSON_OFF, false, |np, _| {
                seen.push(read_std_string_utf8(np as *const u8, StdAbiLayout::GCC).unwrap());
            });
            assert_eq!(seen, alloc::vec!["k7", "k8_past_boundary"]);
        }
    }

    #[test]
    fn nui_cold_translate_and_try_read_ptr_miri() {
        unsafe {
            assert_eq!(try_read_ptr(0), None);
            let probe: isize = 0x1234;
            assert_eq!(try_read_ptr(&probe as *const isize as isize), Some(0x1234));
        }

        let p = translate(
            "w1",
            r#"{"type":"window","root":{"type":"col","children":[
              {"type":"image","value":"@model:doll","cx":{"model":{"target":"player","drag":1,"yaw":{"bind":"doll_yaw"},"rot":[0,90,0],"anim":true}}},
              {"type":"label","id":"tip","cx":{"card":[{"width":300}],"pick":"@item:1f"}}]},
              "cx":{"background":0,"fadein":150,"cardstyle":{"pad":4},"held":{"size":40}}}"#,
        );
        assert!(p.refused.is_empty());
        assert!(p.sets.iter().any(|s| s.key == "nui.w1.background" && s.value == "0"));
        assert!(p.sets.iter().any(|s| s.key == "nui.w1.fadein" && s.value == "150"));
        assert!(p.sets.iter().any(|s| s.key == "cardstyle" && s.value == "{\"pad\":4}"));
        assert!(p.sets.iter().any(|s| s.key == "held.size" && s.value == "40"));
        assert!(p.sets.iter().any(|s| s.key == "model.doll.rot" && s.value == "0,90,0"));
        assert!(p.sets.iter().any(|s| s.key == "model.doll.anim" && s.value == "1"));
        assert!(p.sets.iter().any(|s| s.key == "model.doll.yaw" && s.bind.as_deref() == Some("doll_yaw")));
        assert!(p.sets.iter().any(|s| s.key == "card.tip" && s.value == "[{\"width\":300}]"));
        assert!(p.sets.iter().any(|s| s.key == "held.pick.tip" && s.value == "@item:1f"));

        assert_eq!(cxrs_nui_layout_err_sc_rules(), 1);
    }
}
