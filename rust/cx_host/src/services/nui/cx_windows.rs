//! Pure-Rust NUI JSON diagnostics, window `cx` policy bridge, and event push
//! (`managed/Services/Nui/Cx/{CxWindows,CxTranslate,NuiJsonRead}.cs`).

use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use cx_core::nui::cx_windows::{
    CX_EVENTS_PER_TICK, CX_EVENT_MAX_TEXT, CX_MAX_BINDS, CX_MAX_WINDOWS, CX_STALE_MS, CxRefusal,
    DEQUE_CAP, DEQUE_GCC_PER_NODE, JSON_MAX_DEPTH, JSON_MAX_NODES, JSON_MAX_TEXT, JSON_VALUE_BYTES,
    JTYPE_ARRAY, JTYPE_BOOL, JTYPE_FLOAT, JTYPE_INT, JTYPE_NULL, JTYPE_OBJECT, JTYPE_STRING,
    JTYPE_UINT, STD_STRING_BYTES, STD_STRING_INLINE_MAX, StdAbiLayout, bound_policy_value_from_json,
    can_queue_outbox, fmt_json_float, json_array_range_valid, msvc_deque_bounded_size,
    msvc_string_is_inline, translate, translate_policy_update, write_json_quoted,
};
use cx_core::framework::policy_store::RefusalKind;

use crate::engine::builds;
use crate::platform::clock;
use crate::engine::engine_gen::fns::{
    NuiJsonWindowCtorFn, NuiJsonWindowUpdateFn, nui_dynamic_binding_dtor, nui_event_push,
};
use crate::engine::engine_gen::views::Nui__JSON__JsonWindow;
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::knobs::KnobRef;
use crate::runtime::policy;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_opt_fn};
use crate::platform::sync::{LazyGlobal, SpinMutex};

pub type PolicySetCb = unsafe extern "C" fn(
    key_ptr: *const u8,
    key_len: usize,
    val_ptr: *const u8,
    val_len: usize,
) -> u8;

static K_ENABLED: KnobRef = KnobRef::new(b"nui.enabled");
static K_CX_JSON: KnobRef = KnobRef::new(b"nui.cxjson");

static CTOR_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static UPDATE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static POLICY_SET_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ARMED: AtomicBool = AtomicBool::new(false);

struct BoundSetting {
    name: String,
    key: String,
    registered: bool,
}

struct PayloadBind {
    name: String,
    registered: bool,
}

struct CxWindowState {
    id: String,
    seen_ms: u64,
    headless: bool,
    keys: BTreeSet<String>,
    binds: Vec<BoundSetting>,
    payload_bind: Option<PayloadBind>,
    outbox: Vec<CxRefusal>,
    json_ptr: isize,
}

struct CxState {
    windows: BTreeMap<isize, CxWindowState>,
    owner: BTreeMap<String, isize>,
    late_seq: i32,
    sweep_at_ms: u64,
}

impl CxState {
    const fn new() -> Self {
        Self {
            windows: BTreeMap::new(),
            owner: BTreeMap::new(),
            late_seq: 0,
            sweep_at_ms: 0,
        }
    }
}

static STATE: LazyGlobal<SpinMutex<CxState>> = LazyGlobal::new();

#[inline]
fn state_lock() -> &'static SpinMutex<CxState> {
    STATE.get_or_init(|| SpinMutex::new(CxState::new()))
}

#[inline]
fn call_policy_set(key: &str, val: &str) {
    if let Some(cb) = unsafe { read_trampoline::<PolicySetCb>(&POLICY_SET_CB) } {
        unsafe { cb(key.as_ptr(), key.len(), val.as_ptr(), val.len()) };
    }
}

/// Initialize `CxWindows` hooks (`NuiJsonWindowCtor`, `NuiJsonWindowUpdate`) and C# `ServerPolicy.Set` callback.
pub fn init(ctx: &mut HostContext<'_>, policy_set_cb: Option<PolicySetCb>) -> bool {
    store_opt_fn(&POLICY_SET_CB, policy_set_cb);
    let _ = state_lock();
    let classes = [
        "Nui::JSON::JsonWindow",
        "Nui::JSON::BindUpdate",
        "Nui::JSON::DynamicBinding",
    ];
    let syms = [
        SymId::NuiJsonWindowCtor,
        SymId::NuiJsonWindowUpdate,
        SymId::NuiEventPush,
        SymId::NuiJsonWindowBind,
        SymId::NuiDynamicBindingDtor,
    ];
    if !crate::services::require_classes(ctx, &classes, "CxWindows")
        || !crate::services::require_syms(ctx, &syms, "CxWindows")
    {
        ctx.log.always(
            "CxWindows: the NUI window symbols or layout rows did not resolve -- \"cx\" members in a window's JSON are ignored",
        );
        return false;
    }
    let ctor_orig = ctx.hooks.install_sym(
        SymId::NuiJsonWindowCtor,
        on_ctor as *const () as usize as isize,
    );
    let update_orig = ctx.hooks.install_sym(
        SymId::NuiJsonWindowUpdate,
        on_update as *const () as usize as isize,
    );
    let ctor_ok = crate::services::store_trampoline(&CTOR_ORIG, ctor_orig);
    let update_ok = crate::services::store_trampoline(&UPDATE_ORIG, update_orig);
    let armed = ctor_ok && update_ok;
    ARMED.store(armed, Ordering::Release);
    if !armed {
        ctx.log.always(
            "CxWindows: the window constructor or Update did not hook -- \"cx\" members are ignored",
        );
    }
    armed
}

unsafe extern "C" fn on_ctor(self_ptr: isize, id: i32, name: isize, json: isize) -> isize {
    let Some(orig) = (unsafe { read_trampoline::<NuiJsonWindowCtorFn>(&CTOR_ORIG) }) else {
        return self_ptr;
    };
    let r = unsafe { orig(self_ptr, id, name, json) };
    if ARMED.load(Ordering::Acquire) {
        let allow_window_cx = K_ENABLED.bool_or(true) && K_CX_JSON.bool_or(true);
        unsafe { open_window(self_ptr, allow_window_cx) };
        unsafe { super::hydration::on_ctor(self_ptr) };
    }
    r
}

unsafe extern "C" fn on_update(self_ptr: isize) {
    let has_windows = !state_lock().lock().windows.is_empty();
    if has_windows {
        unsafe { tick_window(self_ptr) };
    }
    let hyd_action = unsafe { super::hydration::on_update_before(self_ptr) };
    if let Some(orig) = unsafe { read_trampoline::<NuiJsonWindowUpdateFn>(&UPDATE_ORIG) } {
        unsafe { orig(self_ptr) };
    }
    unsafe { super::hydration::on_update_after(self_ptr, hyd_action) };
}

#[inline]
fn is_wildcard_key(key: &str) -> bool {
    key == "*" || key.ends_with(".*")
}

/// Bytes of a window id a log line shows: a server-built id can be the whole 200,000-byte JSON text cap.
const WINDOW_LABEL_BYTES: usize = 64;

#[inline]
fn window_label(id: &str) -> &str {
    if id.is_empty() {
        return "<anonymous>";
    }
    let mut e = id.len().min(WINDOW_LABEL_BYTES);
    while !id.is_char_boundary(e) {
        e -= 1;
    }
    &id[..e]
}

fn queue_refusal(outbox: &mut Vec<CxRefusal>, r: &CxRefusal) {
    let dup = outbox
        .iter()
        .any(|o| o.key == r.key && o.reason == r.reason);
    if can_queue_outbox(outbox.len(), dup) {
        outbox.push(r.clone());
    }
}

fn record_refusals(refused: &[CxRefusal], outbox: &mut Vec<CxRefusal>) {
    for r in refused {
        policy::refusal_add(
            r.kind,
            r.key.as_bytes(),
            r.value.as_bytes(),
            r.reason.as_bytes(),
            false,
        );
        queue_refusal(outbox, r);
    }
}

const MAX_OWNER_KEYS: usize = 8192;

fn register_owner_keys(
    owner: &mut BTreeMap<String, isize>,
    sets: &[cx_core::nui::cx_windows::CxSet],
    self_ptr: isize,
) {
    for s in sets {
        if !is_wildcard_key(&s.key) {
            let low = ascii_lower(&s.key);
            if owner.contains_key(&low) || owner.len() < MAX_OWNER_KEYS {
                owner.insert(low, self_ptr);
            }
        }
    }
}

unsafe fn open_window(self_ptr: isize, allow_window_cx: bool) {
    let win = Nui__JSON__JsonWindow::new(self_ptr);
    let json_ptr = win.window_json_ptr() as isize;
    let abi = native_abi();
    let Some(json) = (unsafe { dump_json(json_ptr, abi) }) else {
        return;
    };
    let has_policy = json.contains("\"cx_policy\"");
    if !has_policy && (!allow_window_cx || !json.contains("\"cx\"")) {
        return;
    }
    let id = unsafe { read_std_string_utf8(win.window_name_ptr(), abi) }.unwrap_or_default();
    let plan = translate(&id, &json);
    if !plan.headless && (!allow_window_cx || id.is_empty()) {
        return;
    }
    if plan.headless {
        // Skip JsonWindow::Initialize (which parses WindowJ and throws on non-NUI JSON)
        // and keep RenderWindow closed while Update() continues ingesting NuiSetBind updates.
        unsafe {
            win.set_initialized(1);
            win.set_pending_open(0);
            win.set_closed(1);
        }
    }

    let now = clock::monotonic_ms();
    let mut released: Vec<String> = Vec::new();
    let cap_full = {
        let mut st = state_lock().lock();
        collect_sweeps(&mut st, now, true, &mut released);
        if let Some(old) = st.windows.remove(&self_ptr) {
            release_window(&mut st, self_ptr, &old, &mut released);
        }
        st.windows.len() >= CX_MAX_WINDOWS
    };
    for k in released {
        call_policy_set(&k, "");
    }
    if cap_full {
        return;
    }

    let mut to_set: Vec<(String, String)> = Vec::new();
    let mut win_state = CxWindowState {
        id: id.clone(),
        seen_ms: now,
        headless: plan.headless,
        keys: BTreeSet::new(),
        binds: Vec::new(),
        payload_bind: plan
            .payload_bind
            .clone()
            .map(|name| PayloadBind { name, registered: false }),
        outbox: Vec::new(),
        json_ptr,
    };
    for s in &plan.sets {
        if !plan.headless {
            win_state.keys.insert(ascii_lower(&s.key));
        }
        if let Some(ref bind) = s.bind {
            if win_state.binds.len() < CX_MAX_BINDS {
                win_state.binds.push(BoundSetting {
                    name: bind.clone(),
                    key: s.key.clone(),
                    registered: false,
                });
            }
        } else {
            to_set.push((s.key.clone(), s.value.clone()));
        }
    }
    record_refusals(&plan.refused, &mut win_state.outbox);
    let binds_count = win_state.binds.len() + usize::from(win_state.payload_bind.is_some());
    {
        let mut st = state_lock().lock();
        if st.windows.is_empty() {
            st.late_seq = policy::last_refusal_seq();
        }
        register_owner_keys(&mut st.owner, &plan.sets, self_ptr);
        st.windows.insert(self_ptr, win_state);
    }
    for (k, v) in to_set {
        call_policy_set(&k, &v);
    }
    let kind_label = if plan.headless { "policy" } else { "window" };
    let label = window_label(&id);
    crate::runtime::log::global_info(&format!(
        "CxWindows: {kind_label} '{label}' set {} key(s), {} refused, {binds_count} bound",
        plan.sets.len(),
        plan.refused.len()
    ));
}

unsafe fn tick_window(self_ptr: isize) {
    let now = clock::monotonic_ms();
    let seq = policy::last_refusal_seq();
    let (need_late, late_from) = {
        let mut st = state_lock().lock();
        if seq == st.late_seq {
            (false, 0)
        } else {
            let from = if seq < st.late_seq { 0 } else { st.late_seq };
            st.late_seq = seq;
            (true, from)
        }
    };
    if need_late {
        let late = policy::refusals_since(late_from);
        let mut st = state_lock().lock();
        for r in late {
            // A refusal caused by the player's machine (a typeface not installed) stays in `/policy`: relaying it
            // would let a server enumerate local state one probe at a time.
            if r.local_only {
                continue;
            }
            let key_str = String::from_utf8_lossy(&r.key).into_owned();
            let key_low = ascii_lower(&key_str);
            let Some(&owner) = st.owner.get(&key_low) else {
                continue;
            };
            let Some(ow) = st.windows.get_mut(&owner) else {
                continue;
            };
            let item = CxRefusal {
                kind: r.kind,
                key: key_str,
                value: String::from_utf8_lossy(&r.value).into_owned(),
                reason: String::from_utf8_lossy(&r.reason).into_owned(),
            };
            queue_refusal(&mut ow.outbox, &item);
        }
    }

    let mut reg_tasks: Vec<(String, isize)> = Vec::new();
    let mut push_tasks: Vec<CxRefusal> = Vec::new();
    let mut has_binds = false;
    let mut payload_bind_name: Option<String> = None;
    let json_ptr = {
        let mut st = state_lock().lock();
        if let Some(w) = st.windows.get_mut(&self_ptr) {
            w.seen_ms = now;
            has_binds = !w.binds.is_empty();
            for b in &mut w.binds {
                if !b.registered {
                    b.registered = true;
                    reg_tasks.push((b.name.clone(), w.json_ptr));
                }
            }
            if let Some(ref mut pb) = w.payload_bind {
                if !pb.registered {
                    pb.registered = true;
                    reg_tasks.push((pb.name.clone(), w.json_ptr));
                }
                payload_bind_name = Some(pb.name.clone());
            }
            for _ in 0..CX_EVENTS_PER_TICK {
                if w.outbox.is_empty() {
                    break;
                }
                push_tasks.push(w.outbox.remove(0));
            }
            w.json_ptr
        } else {
            0
        }
    };

    if !reg_tasks.is_empty()
        && crate::engine::symbols::resolve_sym(SymId::NuiJsonWindowBind) != 0
        && let Some(dtor_fn) = nui_dynamic_binding_dtor()
    {
        let abi = native_abi();
        let dyn_words = ((builds::offset(LayoutId::NuiDynamicBindingSize).max(64) as usize) + 7) / 8;
        let win = Nui__JSON__JsonWindow::new(self_ptr);
        for (name, _) in reg_tasks {
            let leaf = unsafe { find_bind(json_ptr, &name, abi) };
            if leaf == 0 {
                continue;
            }
            let mut buf = alloc::vec![0u64; dyn_words];
            unsafe {
                win.nui_json_window_bind(buf.as_mut_ptr().cast::<c_void>(), leaf);
                dtor_fn(buf.as_mut_ptr() as isize);
            }
        }
    }

    if has_binds || payload_bind_name.is_some() {
        let bind_names: Vec<(String, String)> = if has_binds {
            let st = state_lock().lock();
            st.windows
                .get(&self_ptr)
                .map(|w| w.binds.iter().map(|b| (b.name.clone(), b.key.clone())).collect())
                .unwrap_or_default()
        } else {
            Vec::new()
        };
        let (per_key_updates, payload_updates) =
            unsafe { ingest_bind_updates(self_ptr, &bind_names, payload_bind_name.as_deref()) };
        for (k, v) in per_key_updates {
            call_policy_set(&k, &v);
        }
        for raw in payload_updates {
            let plan = translate_policy_update(&raw);
            let mut deferred_outbox: Vec<CxRefusal> = Vec::new();
            record_refusals(&plan.refused, &mut deferred_outbox);
            {
                let mut st = state_lock().lock();
                register_owner_keys(&mut st.owner, &plan.sets, self_ptr);
                if let Some(w) = st.windows.get_mut(&self_ptr) {
                    for r in &deferred_outbox {
                        queue_refusal(&mut w.outbox, r);
                    }
                }
            }
            for s in &plan.sets {
                call_policy_set(&s.key, &s.value);
            }
        }
    }

    for r in push_tasks {
        unsafe { push_refusal(self_ptr, &r) };
    }

    let mut released = Vec::new();
    {
        let mut st = state_lock().lock();
        collect_sweeps(&mut st, now, false, &mut released);
    }
    for k in released {
        call_policy_set(&k, "");
    }
}

fn collect_sweeps(st: &mut CxState, now: u64, force: bool, released: &mut Vec<String>) {
    if !force && now < st.sweep_at_ms {
        return;
    }
    st.sweep_at_ms = now + 1000;
    let gone: Vec<isize> = st
        .windows
        .iter()
        .filter(|(_, w)| now.saturating_sub(w.seen_ms) > CX_STALE_MS)
        .map(|(&p, _)| p)
        .collect();
    for p in gone {
        if let Some(old) = st.windows.remove(&p) {
            release_window(st, p, &old, released);
        }
    }
}

fn release_window(
    st: &mut CxState,
    p: isize,
    w: &CxWindowState,
    released: &mut Vec<String>,
) {
    if w.headless {
        st.owner.retain(|_, owner| *owner != p);
        crate::runtime::log::global_info(&format!(
            "CxWindows: policy '{}' closed (holds stay for the session)",
            window_label(&w.id),
        ));
        return;
    }
    for key in &w.keys {
        if st.owner.get(key).copied() == Some(p) {
            released.push(key.clone());
        }
    }
    st.owner.retain(|_, owner| *owner != p);
    crate::runtime::log::global_info(&format!(
        "CxWindows: window '{}' closed, {} key(s) released",
        w.id,
        w.keys.len()
    ));
}

unsafe fn ingest_bind_updates(
    window: isize,
    binds: &[(String, String)],
    payload_bind: Option<&str>,
) -> (Vec<(String, String)>, Vec<String>) {
    let q = Nui__JSON__JsonWindow::new(window).bind_ingest_ptr() as isize;
    let stride = builds::offset(LayoutId::NuiBindUpdateStride);
    let name_off = builds::offset(LayoutId::NuiBindUpdateName);
    let json_off = builds::offset(LayoutId::NuiBindUpdateJson);
    let abi = native_abi();
    let mut per_key = Vec::new();
    let mut payload = Vec::new();
    unsafe {
        walk_bind_queue(q, stride, name_off, json_off, cfg!(target_os = "windows"), |name_ptr, json_ptr| {
            for (bname, bkey) in binds {
                if string_is(name_ptr, abi, bname.as_bytes())
                    && let Some(text) = dump_json(json_ptr, abi)
                    && let Some(val) = bound_policy_value_from_json(bkey, &text)
                {
                    per_key.push((bkey.clone(), val));
                }
            }
            if let Some(pname) = payload_bind
                && string_is(name_ptr, abi, pname.as_bytes())
                && let Some(text) = dump_json(json_ptr, abi)
            {
                payload.push(text);
            }
        });
    }
    (per_key, payload)
}

/// Walk `std::deque<Nui::JSON::BindUpdate>` in either GCC libstdc++ or MSVC layout (bounded at `DEQUE_CAP`).
///
/// # Safety
/// `queue` and deque node pointers must be valid initialized C++ deque memory matching `is_windows`.
pub unsafe fn walk_bind_queue(
    queue: isize,
    stride: isize,
    name_off: isize,
    json_off: isize,
    is_windows: bool,
    mut cb: impl FnMut(isize, isize),
) {
    if queue == 0 || stride <= 0 {
        return;
    }
    if is_windows {
        let map = unsafe { read_isize(queue + 8) };
        let map_size = unsafe { read_u64(queue + 16) };
        let off = unsafe { read_u64(queue + 24) };
        let size = msvc_deque_bounded_size(unsafe { read_u64(queue + 32) }, map == 0);
        if size == 0 || map_size == 0 {
            return;
        }
        let mask = map_size.wrapping_sub(1);
        for i in 0..size {
            let slot = ((off.wrapping_add(i)) & mask) as isize;
            let rec = unsafe { read_isize(map + slot * 8) };
            if rec != 0 {
                cb(rec + name_off, rec + json_off);
            }
        }
        return;
    }

    const GCC_START: isize = 16;
    const GCC_FINISH: isize = 48;
    const GCC_NODE: isize = 24;
    const GCC_LAST: isize = 16;
    let mut p = unsafe { read_isize(queue + GCC_START) };
    let end = unsafe { read_isize(queue + GCC_FINISH) };
    if p == end {
        return;
    }
    let mut last = unsafe { read_isize(queue + GCC_START + GCC_LAST) };
    let mut node = unsafe { read_isize(queue + GCC_START + GCC_NODE) };
    let mut count = 0usize;
    while p != end && count < DEQUE_CAP {
        if p != 0 {
            cb(p + name_off, p + json_off);
        }
        count += 1;
        p += stride;
        if p == last {
            node += 8;
            p = unsafe { read_isize(node) };
            last = p + stride * DEQUE_GCC_PER_NODE as isize;
        }
    }
}

// ---------------------------------------------------------------------------
// StdAbi / NuiJsonRead / CxEvent FFI-backed memory readers & writers
// ---------------------------------------------------------------------------

#[inline]
pub const fn native_abi() -> StdAbiLayout {
    if cfg!(target_os = "windows") {
        StdAbiLayout::MSVC
    } else {
        StdAbiLayout::GCC
    }
}

#[inline]
unsafe fn read_u8(addr: isize) -> u8 {
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u8>(addr as usize)) }
}

#[inline]
unsafe fn read_u64(addr: isize) -> u64 {
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<u64>(addr as usize)) }
}

#[inline]
unsafe fn read_i64(addr: isize) -> i64 {
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<i64>(addr as usize)) }
}

#[inline]
unsafe fn read_f64(addr: isize) -> f64 {
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<f64>(addr as usize)) }
}

#[inline]
unsafe fn read_isize(addr: isize) -> isize {
    unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(addr as usize)) }
}

#[inline]
unsafe fn write_u8(addr: isize, v: u8) {
    unsafe {
        core::ptr::write_unaligned(
            core::ptr::with_exposed_provenance_mut::<u8>(addr as usize),
            v,
        );
    }
}

#[inline]
unsafe fn write_u64(addr: isize, v: u64) {
    unsafe {
        core::ptr::write_unaligned(
            core::ptr::with_exposed_provenance_mut::<u64>(addr as usize),
            v,
        );
    }
}

#[inline]
unsafe fn write_isize(addr: isize, v: isize) {
    unsafe {
        core::ptr::write_unaligned(
            core::ptr::with_exposed_provenance_mut::<isize>(addr as usize),
            v,
        );
    }
}

#[inline]
pub(super) unsafe fn std_string_slice<'a>(s: isize, abi: StdAbiLayout) -> Option<&'a [u8]> {
    if s == 0 {
        return None;
    }
    let len = unsafe { read_u64(s + abi.str_size_at as isize) };
    if len > JSON_MAX_TEXT as u64 {
        return None;
    }
    let ptr = if abi.str_cap_at >= 0
        && msvc_string_is_inline(unsafe { read_u64(s + abi.str_cap_at) })
    {
        s
    } else {
        unsafe { read_isize(s) }
    };
    if ptr == 0 {
        return None;
    }
    Some(unsafe {
        core::slice::from_raw_parts(
            core::ptr::with_exposed_provenance::<u8>(ptr as usize),
            len as usize,
        )
    })
}

/// Decode a compiler `std::string` into a `String` if its length is within `JSON_MAX_TEXT`.
///
/// # Safety
/// `s` must point to a valid `std::string` for `abi`.
pub unsafe fn read_std_string_utf8(s: *const u8, abi: StdAbiLayout) -> Option<String> {
    let slice = unsafe { std_string_slice(s as isize, abi)? };
    Some(String::from_utf8_lossy(slice).into_owned())
}

/// Compare a compiler `std::string` byte-for-byte against `utf8`.
///
/// # Safety
/// `s` must point to a valid `std::string` for `abi`.
pub unsafe fn string_is(s: isize, abi: StdAbiLayout, utf8: &[u8]) -> bool {
    unsafe { std_string_slice(s, abi) }.is_some_and(|bytes| bytes == utf8)
}

#[inline]
unsafe fn map_root_and_head(map: isize, abi: StdAbiLayout) -> (isize, isize) {
    if !abi.map_head_node {
        (unsafe { read_isize(map + abi.map_root_at as isize) }, 0)
    } else {
        let head = unsafe { read_isize(map + abi.map_root_at as isize) };
        let root = if head == 0 {
            0
        } else {
            unsafe { read_isize(head + abi.map_head_parent_at as isize) }
        };
        (root, head)
    }
}

#[inline]
unsafe fn map_node_is_end(node: isize, head: isize, abi: StdAbiLayout) -> bool {
    node == 0 || (abi.map_head_node && (node == head || unsafe { read_u8(node + abi.node_nil_at as isize) } != 0))
}

/// Dump an engine `nlohmann::json` tree into compact JSON text (`None` if bounds or unknown tags hit).
///
/// # Safety
/// `json` and referenced C++ containers must be readable memory matching `abi`.
pub unsafe fn dump_json(json: isize, abi: StdAbiLayout) -> Option<String> {
    let mut out = String::new();
    let mut nodes = 0usize;
    let mut over = false;
    unsafe { write_json_val(&mut out, json, abi, 0, &mut nodes, &mut over) };
    if over { None } else { Some(out) }
}

unsafe fn write_json_val(
    out: &mut String,
    v: isize,
    abi: StdAbiLayout,
    depth: usize,
    nodes: &mut usize,
    over: &mut bool,
) {
    if *over {
        return;
    }
    *nodes += 1;
    if v == 0 || *nodes > JSON_MAX_NODES || depth > JSON_MAX_DEPTH || out.len() > JSON_MAX_TEXT {
        *over = true;
        return;
    }
    let ty = unsafe { read_u8(v) };
    let payload = v + 8;
    match ty {
        JTYPE_OBJECT => {
            let map = unsafe { read_isize(payload) };
            if map == 0 {
                *over = true;
                return;
            }
            out.push('{');
            let mut first = true;
            let (root, head) = unsafe { map_root_and_head(map, abi) };
            unsafe { walk_json_obj(out, root, head, abi, &mut first, depth, 0, nodes, over) };
            out.push('}');
        }
        JTYPE_ARRAY => {
            let vec = unsafe { read_isize(payload) };
            if vec == 0 {
                *over = true;
                return;
            }
            let first = unsafe { read_isize(vec) } as usize;
            let last = unsafe { read_isize(vec + 8) } as usize;
            if !json_array_range_valid(first, last) {
                *over = true;
                return;
            }
            out.push('[');
            let mut e = first;
            while e < last {
                if e != first {
                    out.push(',');
                }
                unsafe { write_json_val(out, e as isize, abi, depth + 1, nodes, over) };
                if *over {
                    return;
                }
                e += JSON_VALUE_BYTES;
            }
            out.push(']');
        }
        JTYPE_STRING => {
            let s = unsafe { read_isize(payload) };
            let Some(text) = (unsafe { read_std_string_utf8(s as *const u8, abi) }) else {
                *over = true;
                return;
            };
            write_json_quoted(out, &text);
        }
        JTYPE_BOOL => {
            if unsafe { read_u8(payload) } != 0 {
                out.push_str("true");
            } else {
                out.push_str("false");
            }
        }
        JTYPE_INT => {
            let i = unsafe { read_i64(payload) };
            out.push_str(&format!("{i}"));
        }
        JTYPE_UINT => {
            let u = unsafe { read_u64(payload) };
            out.push_str(&format!("{u}"));
        }
        JTYPE_FLOAT => {
            fmt_json_float(out, unsafe { read_f64(payload) });
        }
        JTYPE_NULL => out.push_str("null"),
        _ => *over = true,
    }
}

#[allow(clippy::too_many_arguments)]
unsafe fn walk_json_obj(
    out: &mut String,
    n: isize,
    head: isize,
    abi: StdAbiLayout,
    first: &mut bool,
    depth: usize,
    level: usize,
    nodes: &mut usize,
    over: &mut bool,
) {
    if *over || unsafe { map_node_is_end(n, head, abi) } {
        return;
    }
    *nodes += 1;
    if *nodes > JSON_MAX_NODES || level > JSON_MAX_DEPTH {
        *over = true;
        return;
    }
    let left = unsafe { read_isize(n + abi.node_left_at as isize) };
    let right = unsafe { read_isize(n + abi.node_right_at as isize) };
    unsafe { walk_json_obj(out, left, head, abi, first, depth, level + 1, nodes, over) };
    if *over {
        return;
    }
    let Some(key) = (unsafe { read_std_string_utf8((n + 32) as *const u8, abi) }) else {
        *over = true;
        return;
    };
    if !*first {
        out.push(',');
    }
    *first = false;
    write_json_quoted(out, &key);
    out.push(':');
    unsafe { write_json_val(out, n + 64, abi, depth + 1, nodes, over) };
    unsafe { walk_json_obj(out, right, head, abi, first, depth, level + 1, nodes, over) };
}

/// Find the first JSON object inside `json` with `"bind": <name>`, returning its `nlohmann::json*` or `0`.
///
/// # Safety
/// `json` and referenced C++ containers must be readable memory matching `abi`.
pub unsafe fn find_bind(json: isize, name: &str, abi: StdAbiLayout) -> isize {
    let mut budget = JSON_MAX_NODES as i32;
    unsafe { find_bind_inner(json, name.as_bytes(), abi, 0, &mut budget) }
}

unsafe fn find_bind_inner(
    v: isize,
    name: &[u8],
    abi: StdAbiLayout,
    depth: usize,
    budget: &mut i32,
) -> isize {
    *budget -= 1;
    if v == 0 || *budget < 0 || depth > JSON_MAX_DEPTH {
        return 0;
    }
    let ty = unsafe { read_u8(v) };
    let payload = v + 8;
    if ty == JTYPE_ARRAY {
        let vec = unsafe { read_isize(payload) };
        if vec == 0 {
            return 0;
        }
        let first = unsafe { read_isize(vec) } as usize;
        let last = unsafe { read_isize(vec + 8) } as usize;
        if last < first {
            return 0;
        }
        let mut e = first;
        while e < last && *budget > 0 {
            let f = unsafe { find_bind_inner(e as isize, name, abi, depth + 1, budget) };
            if f != 0 {
                return f;
            }
            e += JSON_VALUE_BYTES;
        }
        return 0;
    }
    if ty != JTYPE_OBJECT {
        return 0;
    }
    let map = unsafe { read_isize(payload) };
    if map == 0 {
        return 0;
    }
    let (root, head) = unsafe { map_root_and_head(map, abi) };
    unsafe { find_bind_in_map(root, head, v, name, abi, depth, 0, budget) }
}

#[allow(clippy::too_many_arguments)]
unsafe fn find_bind_in_map(
    n: isize,
    head: isize,
    owner: isize,
    name: &[u8],
    abi: StdAbiLayout,
    depth: usize,
    level: usize,
    budget: &mut i32,
) -> isize {
    *budget -= 1;
    if unsafe { map_node_is_end(n, head, abi) } || *budget < 0 || level > JSON_MAX_DEPTH {
        return 0;
    }
    let left = unsafe { read_isize(n + abi.node_left_at as isize) };
    let hit = unsafe { find_bind_in_map(left, head, owner, name, abi, depth, level + 1, budget) };
    if hit != 0 {
        return hit;
    }
    let val = n + 64;
    if unsafe { string_is(n + 32, abi, b"bind") } && unsafe { read_u8(val) } == JTYPE_STRING {
        let s = unsafe { read_isize(val + 8) };
        if s != 0 && unsafe { string_is(s, abi, name) } {
            return owner;
        }
    } else {
        let f = unsafe { find_bind_inner(val, name, abi, depth + 1, budget) };
        if f != 0 {
            return f;
        }
    }
    let right = unsafe { read_isize(n + abi.node_right_at as isize) };
    unsafe { find_bind_in_map(right, head, owner, name, abi, depth, level + 1, budget) }
}

/// Summary extracted from a `JsonWindow`'s `nlohmann::json` at construction for hydration gating.
pub(super) struct WindowHydrationScan {
    pub declared: BTreeSet<u64>,
    pub declared_overflow: bool,
    pub is_hud: bool,
    pub groups: u32,
}

/// Scan a top-level NUI window JSON object for HUD flags (`transparent`, `border`, `accepts_input`)
/// and unique content `{"bind": "..."}` hashes inside `root` and `title`.
///
/// Top-level `geometry` / `collapsed` watched binds are intentionally excluded so static windows
/// that only persist geometry open on frame 1 with zero hold.
///
/// # Safety
/// `json` and referenced C++ containers must be readable memory matching `abi`.
pub(super) unsafe fn scan_window_hydration(json: isize, abi: StdAbiLayout) -> WindowHydrationScan {
    let mut scan = WindowHydrationScan {
        declared: BTreeSet::new(),
        declared_overflow: false,
        is_hud: false,
        groups: 0,
    };
    if json == 0 || unsafe { read_u8(json) } != JTYPE_OBJECT {
        return scan;
    }
    let map = unsafe { read_isize(json + 8) };
    if map == 0 {
        return scan;
    }
    let (root, head) = unsafe { map_root_and_head(map, abi) };
    let mut budget = cx_core::nui::hydration::HYDRATION_SCAN_MAX_NODES;
    unsafe { scan_top_level_map(root, head, abi, 0, &mut budget, &mut scan) };
    scan
}

unsafe fn scan_top_level_map(
    n: isize,
    head: isize,
    abi: StdAbiLayout,
    level: usize,
    budget: &mut i32,
    scan: &mut WindowHydrationScan,
) {
    if unsafe { map_node_is_end(n, head, abi) } {
        return;
    }
    *budget -= 1;
    if *budget < 0 || level > JSON_MAX_DEPTH {
        scan.declared_overflow = true;
        return;
    }
    let left = unsafe { read_isize(n + abi.node_left_at as isize) };
    unsafe { scan_top_level_map(left, head, abi, level + 1, budget, scan) };

    let key_ptr = n + 32;
    let val = n + 64;
    if unsafe { string_is(key_ptr, abi, b"transparent") } {
        if unsafe { read_u8(val) } == JTYPE_BOOL && unsafe { read_u8(val + 8) } != 0 {
            scan.is_hud = true;
        }
    } else if unsafe { string_is(key_ptr, abi, b"border") } {
        if unsafe { read_u8(val) } == JTYPE_BOOL && unsafe { read_u8(val + 8) } == 0 {
            scan.is_hud = true;
        }
    } else if unsafe { string_is(key_ptr, abi, b"accepts_input") } {
        if unsafe { read_u8(val) } == JTYPE_BOOL && unsafe { read_u8(val + 8) } == 0 {
            scan.is_hud = true;
        }
    } else if unsafe { string_is(key_ptr, abi, b"root") }
        || unsafe { string_is(key_ptr, abi, b"title") }
    {
        unsafe { collect_binds_val(val, abi, 1, budget, scan) };
    }

    let right = unsafe { read_isize(n + abi.node_right_at as isize) };
    unsafe { scan_top_level_map(right, head, abi, level + 1, budget, scan) };
}

unsafe fn collect_binds_val(
    v: isize,
    abi: StdAbiLayout,
    depth: usize,
    budget: &mut i32,
    scan: &mut WindowHydrationScan,
) {
    if v == 0 {
        return;
    }
    *budget -= 1;
    if *budget < 0 || depth > JSON_MAX_DEPTH {
        scan.declared_overflow = true;
        return;
    }
    let ty = unsafe { read_u8(v) };
    let payload = v + 8;
    if ty == JTYPE_ARRAY {
        let vec = unsafe { read_isize(payload) };
        if vec == 0 {
            return;
        }
        let first = unsafe { read_isize(vec) } as usize;
        let last = unsafe { read_isize(vec + 8) } as usize;
        if last < first || ((last - first) / JSON_VALUE_BYTES) > 65_536 {
            scan.declared_overflow = true;
            return;
        }
        let mut e = first;
        while e < last && *budget > 0 {
            unsafe { collect_binds_val(e as isize, abi, depth + 1, budget, scan) };
            e += JSON_VALUE_BYTES;
        }
        if e < last {
            scan.declared_overflow = true;
        }
        return;
    }
    if ty != JTYPE_OBJECT {
        return;
    }
    let map = unsafe { read_isize(payload) };
    if map == 0 {
        return;
    }
    let (root, head) = unsafe { map_root_and_head(map, abi) };
    unsafe { collect_binds_map(root, head, abi, depth, 0, budget, scan) };
}

unsafe fn collect_binds_map(
    n: isize,
    head: isize,
    abi: StdAbiLayout,
    depth: usize,
    level: usize,
    budget: &mut i32,
    scan: &mut WindowHydrationScan,
) {
    if unsafe { map_node_is_end(n, head, abi) } {
        return;
    }
    *budget -= 1;
    if *budget < 0 || level > JSON_MAX_DEPTH {
        scan.declared_overflow = true;
        return;
    }
    let left = unsafe { read_isize(n + abi.node_left_at as isize) };
    unsafe { collect_binds_map(left, head, abi, depth, level + 1, budget, scan) };

    let val = n + 64;
    if unsafe { string_is(n + 32, abi, b"bind") } && unsafe { read_u8(val) } == JTYPE_STRING {
        let s = unsafe { read_isize(val + 8) };
        if let Some(bytes) = unsafe { std_string_slice(s, abi) }
            && !bytes.is_empty()
        {
            let h = cx_core::nui::hydration::fnv1a64(bytes);
            if scan.declared.contains(&h) {
                // already tracked
            } else if scan.declared.len() < cx_core::nui::hydration::MAX_DECLARED_BINDS {
                scan.declared.insert(h);
            } else {
                scan.declared_overflow = true;
            }
        }
    } else if unsafe { string_is(n + 32, abi, b"type") } && unsafe { read_u8(val) } == JTYPE_STRING
    {
        let s = unsafe { read_isize(val + 8) };
        if s != 0 && unsafe { string_is(s, abi, b"group") } {
            scan.groups = scan.groups.saturating_add(1);
        }
    } else {
        unsafe { collect_binds_val(val, abi, depth + 1, budget, scan) };
    }

    let right = unsafe { read_isize(n + abi.node_right_at as isize) };
    unsafe { collect_binds_map(right, head, abi, depth, level + 1, budget, scan) };
}

/// Owned temporary C++ string + `nlohmann::json` string array block for `NuiEventPush` / tests.
pub struct CxEventArena {
    blocks: Vec<alloc::vec::Vec<u64>>,
}

impl CxEventArena {
    pub fn new() -> Self {
        Self { blocks: Vec::new() }
    }

    fn alloc_zeroed(&mut self, bytes: usize) -> isize {
        let words = (bytes.max(16) + 7) / 8;
        let v = alloc::vec![0u64; words];
        let ptr = v.as_ptr() as isize;
        self.blocks.push(v);
        ptr
    }

    pub fn new_string(&mut self, text: &[u8], abi: StdAbiLayout) -> isize {
        let mut n = text.len().min(CX_EVENT_MAX_TEXT);
        if n < text.len() {
            while n > 0 && (text[n] & 0xC0) == 0x80 {
                n -= 1;
            }
        }
        let s = self.alloc_zeroed(STD_STRING_BYTES);
        let chars = if n <= STD_STRING_INLINE_MAX {
            s + abi.str_inline_at as isize
        } else {
            self.alloc_zeroed(n + 1)
        };
        unsafe {
            for (i, &b) in text[..n].iter().enumerate() {
                write_u8(chars + i as isize, b);
            }
            let heap = n > STD_STRING_INLINE_MAX;
            if heap || abi.str_cap_at < 0 {
                write_isize(s, chars);
            }
            write_u64(s + abi.str_size_at as isize, n as u64);
            if abi.str_cap_at >= 0 {
                write_u64(
                    s + abi.str_cap_at,
                    if heap {
                        n as u64
                    } else {
                        STD_STRING_INLINE_MAX as u64
                    },
                );
            } else if heap {
                write_u64(s + abi.str_inline_at as isize, n as u64);
            }
        }
        s
    }

    pub fn new_array(&mut self, abi: StdAbiLayout, items: &[&[u8]]) -> isize {
        let vec = self.alloc_zeroed(24);
        let elems = self.alloc_zeroed(JSON_VALUE_BYTES * items.len().max(1));
        for (i, &item) in items.iter().enumerate() {
            let e = elems + (i * JSON_VALUE_BYTES) as isize;
            let s = self.new_string(item, abi);
            unsafe {
                write_u8(e, JTYPE_STRING);
                write_isize(e + 8, s);
            }
        }
        let end = elems + (items.len() * JSON_VALUE_BYTES) as isize;
        unsafe {
            write_isize(vec, elems);
            write_isize(vec + 8, end);
            write_isize(vec + 16, end);
        }
        let top = self.alloc_zeroed(JSON_VALUE_BYTES);
        unsafe {
            write_u8(top, JTYPE_ARRAY);
            write_isize(top + 8, vec);
        }
        top
    }
}

impl Default for CxEventArena {
    fn default() -> Self {
        Self::new()
    }
}

#[inline]
pub fn refusal_kind_str(kind: RefusalKind) -> &'static [u8] {
    match kind {
        RefusalKind::Line => b"line",
        RefusalKind::Knob => b"knob",
        RefusalKind::Window => b"window",
        RefusalKind::Card => b"card",
        RefusalKind::Style => b"style",
        RefusalKind::Model => b"model",
        RefusalKind::Held => b"held",
        RefusalKind::Property => b"property",
    }
}

/// Queue a refusal NUI event (`[kind, key, value, reason]`) on element `"cx"` event `"refused"`.
///
/// # Safety
/// `window` must point to a valid `Nui::JSON::JsonWindow`.
pub unsafe fn push_refusal(window: isize, r: &CxRefusal) -> bool {
    let Some(push) = nui_event_push() else {
        return false;
    };
    let abi = native_abi();
    let mut arena = CxEventArena::new();
    let name = arena.new_string(b"refused", abi);
    let element = arena.new_string(b"cx", abi);
    let kind_bytes = refusal_kind_str(r.kind);
    let payload = arena.new_array(
        abi,
        &[
            kind_bytes,
            r.key.as_bytes(),
            r.value.as_bytes(),
            r.reason.as_bytes(),
        ],
    );
    let target = if cfg!(target_os = "windows") {
        window
    } else {
        Nui__JSON__JsonWindow::new(window).window_id_ptr() as isize
    };
    unsafe { push(target, name, element, -1, payload) };
    true
}

/// The object of a window's JSON whose `id` is `id`, or 0.
unsafe fn find_element(v: isize, id: &[u8], abi: StdAbiLayout, depth: usize, budget: &mut i32) -> isize {
    *budget -= 1;
    if v == 0 || *budget < 0 || depth > JSON_MAX_DEPTH {
        return 0;
    }
    let held = unsafe { read_isize(v + 8) };
    match unsafe { read_u8(v) } {
        JTYPE_ARRAY if held != 0 => {
            let (first, last) = unsafe { (read_isize(held) as usize, read_isize(held + 8) as usize) };
            let mut e = first;
            while e < last && *budget > 0 {
                let f = unsafe { find_element(e as isize, id, abi, depth + 1, budget) };
                if f != 0 {
                    return f;
                }
                e += JSON_VALUE_BYTES;
            }
            0
        }
        JTYPE_OBJECT if held != 0 => {
            if unsafe { string_member(v, b"id", abi) } == Some(id) {
                return v;
            }
            let (root, head) = unsafe { map_root_and_head(held, abi) };
            unsafe { find_element_in_map(root, head, id, abi, depth, 0, budget) }
        }
        _ => 0,
    }
}

unsafe fn find_element_in_map(
    n: isize,
    head: isize,
    id: &[u8],
    abi: StdAbiLayout,
    depth: usize,
    level: usize,
    budget: &mut i32,
) -> isize {
    if unsafe { map_node_is_end(n, head, abi) } || *budget < 0 || level > JSON_MAX_DEPTH {
        return 0;
    }
    let (left, right) =
        unsafe { (read_isize(n + abi.node_left_at as isize), read_isize(n + abi.node_right_at as isize)) };
    let f = unsafe { find_element_in_map(left, head, id, abi, depth, level + 1, budget) };
    if f != 0 {
        return f;
    }
    let f = unsafe { find_element(n + 64, id, abi, depth + 1, budget) };
    if f != 0 {
        return f;
    }
    unsafe { find_element_in_map(right, head, id, abi, depth, level + 1, budget) }
}

/// The value of an object's member, or 0. The map is ordered by its keys' bytes.
unsafe fn json_member(object: isize, key: &[u8], abi: StdAbiLayout) -> isize {
    if object == 0 || unsafe { read_u8(object) } != JTYPE_OBJECT {
        return 0;
    }
    let map = unsafe { read_isize(object + 8) };
    if map == 0 {
        return 0;
    }
    let (mut n, head) = unsafe { map_root_and_head(map, abi) };
    for _ in 0..JSON_MAX_DEPTH {
        if unsafe { map_node_is_end(n, head, abi) } {
            return 0;
        }
        let Some(k) = (unsafe { std_string_slice(n + 32, abi) }) else {
            return 0;
        };
        let at = match key.cmp(k) {
            core::cmp::Ordering::Equal => return n + 64,
            core::cmp::Ordering::Less => abi.node_left_at as isize,
            core::cmp::Ordering::Greater => abi.node_right_at as isize,
        };
        n = unsafe { read_isize(n + at) };
    }
    0
}

unsafe fn string_member<'a>(object: isize, key: &[u8], abi: StdAbiLayout) -> Option<&'a [u8]> {
    let v = unsafe { json_member(object, key, abi) };
    if v == 0 || unsafe { read_u8(v) } != JTYPE_STRING {
        return None;
    }
    unsafe { std_string_slice(read_isize(v + 8), abi) }
}

/// Is the member `false` in the layout itself? A bound one is not read.
unsafe fn plain_false(object: isize, key: &[u8], abi: StdAbiLayout) -> bool {
    let v = unsafe { json_member(object, key, abi) };
    v != 0 && unsafe { read_u8(v) == JTYPE_BOOL && read_u8(v + 8) == 0 }
}

/// Queues what a left click on the element `id` of a window does: `mousedown`, `click` when it is a button, and
/// `mouseup`, through the call the engine's own widgets make. The array index is -1, and the payload null, which reads as
/// button 0. An element the layout itself disables or hides takes no press.
///
/// # Safety
/// `window` must point to a live `Nui::JSON::JsonWindow`.
pub(super) unsafe fn press_element(window: isize, id: &[u8]) -> bool {
    let Some(push) = nui_event_push() else {
        return false;
    };
    let abi = native_abi();
    let win = Nui__JSON__JsonWindow::new(window);
    let mut budget = JSON_MAX_NODES as i32;
    let found = unsafe { find_element(win.window_json_ptr() as isize, id, abi, 0, &mut budget) };
    if unsafe { plain_false(found, b"enabled", abi) || plain_false(found, b"visible", abi) } {
        return false;
    }
    let click = cx_core::nui::window_keys::clicks(unsafe { string_member(found, b"type", abi) });
    let mut arena = CxEventArena::new();
    let element = arena.new_string(id, abi);
    let null = arena.alloc_zeroed(JSON_VALUE_BYTES);
    let target = if cfg!(target_os = "windows") { window } else { win.window_id_ptr() as isize };
    let events: [(&[u8], bool); 3] = [(b"mousedown", true), (b"click", click), (b"mouseup", true)];
    for (name, sent) in events {
        if sent {
            let name = arena.new_string(name, abi);
            unsafe { push(target, name, element, -1, null) };
        }
    }
    true
}

#[inline]
fn ascii_lower(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        out.push((if b.is_ascii_uppercase() { b + 32 } else { b }) as char);
    }
    out
}

#[inline]
pub fn is_armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn release_window_keeps_headless_holds_and_releases_visual_keys() {
        let mut st = CxState::new();
        let headless_ptr: isize = 0x1000;
        let visual_ptr: isize = 0x2000;

        let headless_win = CxWindowState {
            id: String::new(),
            seen_ms: 100,
            headless: true,
            keys: BTreeSet::new(),
            binds: Vec::new(),
            payload_bind: Some(PayloadBind {
                name: String::from("pol"),
                registered: true,
            }),
            outbox: Vec::new(),
            json_ptr: 0,
        };
        let mut visual_keys = BTreeSet::new();
        visual_keys.insert(String::from("nui.w1.fadein"));
        visual_keys.insert(String::from("held.size"));
        let visual_win = CxWindowState {
            id: String::from("w1"),
            seen_ms: 100,
            headless: false,
            keys: visual_keys,
            binds: Vec::new(),
            payload_bind: None,
            outbox: Vec::new(),
            json_ptr: 0,
        };

        st.owner.insert(String::from("vfog.haze"), headless_ptr);
        st.owner.insert(String::from("nui.w1.fadein"), visual_ptr);
        st.owner.insert(String::from("held.size"), visual_ptr);

        let mut released = Vec::new();
        release_window(&mut st, headless_ptr, &headless_win, &mut released);
        assert!(released.is_empty(), "headless release must keep session holds");
        assert!(!st.owner.contains_key("vfog.haze"));
        assert!(st.owner.contains_key("nui.w1.fadein"));

        release_window(&mut st, visual_ptr, &visual_win, &mut released);
        assert_eq!(
            released,
            vec![String::from("held.size"), String::from("nui.w1.fadein")]
        );
        assert!(st.owner.is_empty());
    }

    #[test]
    fn window_label_is_clipped_on_a_char_boundary() {
        assert_eq!(window_label(""), "<anonymous>");
        assert_eq!(window_label("w1"), "w1");
        let long = "\u{e9}".repeat(WINDOW_LABEL_BYTES);
        let l = window_label(&long);
        assert!(l.len() <= WINDOW_LABEL_BYTES && !l.is_empty());
    }
}
