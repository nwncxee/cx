//! Zero-dependency bridge into NWN:EE's embedded Tracy 0.10 C API (`___tracy_*`).
//!
//! Linux `nwmain-linux` exports the complete Tracy 0.10 C ABI dynamically; Windows `nwmain.exe`
//! does not export `___tracy_*` symbols, so this bridge is a clean no-op on non-Linux hosts.
//! Every hot call gates on `g_bTracyEnabled != 0 && ___tracy_connected() != 0`, adding a single
//! branch (~1 ns) and zero allocations when Tracy is disabled or disconnected.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::platform::sync::{LazyGlobal, SpinMutex};

/// Packed `TracyCZoneCtx` (`{ uint32_t id; int32_t active; }`) returned by `___tracy_emit_zone_begin`.
pub const TRACY_GPU_CTX_GRAPHICS: u8 = 1;
const TRACY_GPU_TYPE_VULKAN: u8 = 2;
const MAX_INTERNED_SRCLOCS: usize = 256;

#[repr(C)]
struct TracySourceLocation {
    name: *const u8,
    function: *const u8,
    file: *const u8,
    line: u32,
    color: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TracyGpuNewContextData {
    gpu_time: i64,
    period: f32,
    context: u8,
    flags: u8,
    kind: u8,
    _pad: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TracyGpuContextNameData {
    context: u8,
    name: *const u8,
    len: u16,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TracyGpuZoneBeginData {
    srcloc: u64,
    query_id: u16,
    context: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TracyGpuZoneEndData {
    query_id: u16,
    context: u8,
    _pad: u8,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct TracyGpuTimeData {
    gpu_time: i64,
    query_id: u16,
    context: u8,
}

type FnConnected = unsafe extern "C" fn() -> i32;
type FnEmitZoneBegin = unsafe extern "C" fn(*const TracySourceLocation, i32) -> u64;
type FnEmitZoneEnd = unsafe extern "C" fn(u64);
type FnEmitPlot = unsafe extern "C" fn(*const u8, f64);
type FnEmitGpuNewContext = unsafe extern "C" fn(TracyGpuNewContextData);
type FnEmitGpuContextName = unsafe extern "C" fn(TracyGpuContextNameData);
type FnEmitGpuZoneBegin = unsafe extern "C" fn(TracyGpuZoneBeginData);
type FnEmitGpuZoneEnd = unsafe extern "C" fn(TracyGpuZoneEndData);
type FnEmitGpuTime = unsafe extern "C" fn(TracyGpuTimeData);

struct TracyApi {
    enabled_flag: *const u8,
    connected: Option<FnConnected>,
    zone_begin: Option<FnEmitZoneBegin>,
    zone_end: Option<FnEmitZoneEnd>,
    plot: Option<FnEmitPlot>,
    gpu_new_context: Option<FnEmitGpuNewContext>,
    gpu_context_name: Option<FnEmitGpuContextName>,
    gpu_zone_begin: Option<FnEmitGpuZoneBegin>,
    gpu_zone_end: Option<FnEmitGpuZoneEnd>,
    gpu_time: Option<FnEmitGpuTime>,
}

// SAFETY: Resolved function pointers and `g_bTracyEnabled` live in the host image for process lifetime.
unsafe impl Send for TracyApi {}
unsafe impl Sync for TracyApi {}

struct InternedLoc {
    _name: Box<[u8]>,
    loc: Box<TracySourceLocation>,
}

// SAFETY: `InternedLoc` pointers are immutable after creation and remain pinned in heap boxes for process lifetime.
unsafe impl Send for InternedLoc {}

struct TracyState {
    api: TracyApi,
    locs: SpinMutex<BTreeMap<u64, InternedLoc>>,
}

static STATE: LazyGlobal<TracyState> = LazyGlobal::new();

static CX_FUNC_Z: &[u8] = b"CX\0";
static CX_FILE_Z: &[u8] = b"cx/alloy\0";

#[cfg(all(target_os = "linux", not(miri)))]
fn resolve_api() -> TracyApi {
    use crate::platform::image::find_export;
    let enabled_addr = find_export("g_bTracyEnabled");
    let connected_addr = find_export("___tracy_connected");
    if enabled_addr == 0 || connected_addr == 0 {
        return empty_api();
    }
    macro_rules! resolve_fn {
        ($sym:expr, $ty:ty) => {{
            let addr = find_export($sym);
            if addr != 0 {
                // SAFETY: Exported C ABI function verified in nwmain-linux Tracy 0.10.
                Some(unsafe { core::mem::transmute::<usize, $ty>(addr as usize) })
            } else {
                None
            }
        }};
    }
    TracyApi {
        enabled_flag: enabled_addr as usize as *const u8,
        connected: resolve_fn!("___tracy_connected", FnConnected),
        zone_begin: resolve_fn!("___tracy_emit_zone_begin", FnEmitZoneBegin),
        zone_end: resolve_fn!("___tracy_emit_zone_end", FnEmitZoneEnd),
        plot: resolve_fn!("___tracy_emit_plot", FnEmitPlot),
        gpu_new_context: resolve_fn!("___tracy_emit_gpu_new_context_serial", FnEmitGpuNewContext),
        gpu_context_name: resolve_fn!("___tracy_emit_gpu_context_name_serial", FnEmitGpuContextName),
        gpu_zone_begin: resolve_fn!("___tracy_emit_gpu_zone_begin_serial", FnEmitGpuZoneBegin),
        gpu_zone_end: resolve_fn!("___tracy_emit_gpu_zone_end_serial", FnEmitGpuZoneEnd),
        gpu_time: resolve_fn!("___tracy_emit_gpu_time_serial", FnEmitGpuTime),
    }
}

#[cfg(any(not(target_os = "linux"), miri))]
fn resolve_api() -> TracyApi {
    empty_api()
}

const fn empty_api() -> TracyApi {
    TracyApi {
        enabled_flag: core::ptr::null(),
        connected: None,
        zone_begin: None,
        zone_end: None,
        plot: None,
        gpu_new_context: None,
        gpu_context_name: None,
        gpu_zone_begin: None,
        gpu_zone_end: None,
        gpu_time: None,
    }
}

#[inline]
fn state() -> &'static TracyState {
    STATE.get_or_init(|| TracyState {
        api: resolve_api(),
        locs: SpinMutex::new(BTreeMap::new()),
    })
}

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut h = 14695981039346656037u64;
    for &b in bytes {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

/// Trim trailing NUL bytes from a UTF-8 label slice.
fn trim_nul(mut s: &[u8]) -> &[u8] {
    while let Some(&0) = s.last() {
        s = &s[..s.len() - 1];
    }
    s
}

/// Return a permanent static-lifetime `TracySourceLocation` pointer for `name` (zero-alloc on hit).
fn intern_srcloc(st: &TracyState, name: &[u8]) -> *const TracySourceLocation {
    let clean = trim_nul(name);
    if clean.is_empty() {
        return core::ptr::null();
    }
    let key = fnv1a_64(clean);
    let mut map = st.locs.lock();
    if let Some(entry) = map.get(&key) {
        return &*entry.loc as *const TracySourceLocation;
    }
    if map.len() >= MAX_INTERNED_SRCLOCS {
        return core::ptr::null();
    }
    let mut buf = Vec::with_capacity(clean.len() + 1);
    buf.extend_from_slice(clean);
    buf.push(0);
    let boxed_name = buf.into_boxed_slice();
    let name_ptr = boxed_name.as_ptr();
    let loc = Box::new(TracySourceLocation {
        name: name_ptr,
        function: CX_FUNC_Z.as_ptr(),
        file: CX_FILE_Z.as_ptr(),
        line: 0,
        color: 0,
    });
    let ptr = &*loc as *const TracySourceLocation;
    map.insert(
        key,
        InternedLoc {
            _name: boxed_name,
            loc,
        },
    );
    ptr
}

/// True when `nwmain` started Tracy (`instrumentation.tracy.enabled=true`) and a Tracy UI is connected.
#[inline]
pub fn is_connected() -> bool {
    let st = state();
    let api = &st.api;
    if api.enabled_flag.is_null() {
        return false;
    }
    // SAFETY: `g_bTracyEnabled` is a 1-byte static boolean in `nwmain-linux`.
    let enabled = unsafe { core::ptr::read_volatile(api.enabled_flag) } != 0;
    if !enabled {
        return false;
    }
    let Some(f) = api.connected else {
        return false;
    };
    // SAFETY: Verified C ABI `bool ___tracy_connected(void)`.
    unsafe { f() != 0 }
}

/// Emit a named scalar plot sample into `nwmain`'s Tracy capture (no-op unless connected).
///
/// # Safety
/// `name_z` must point to a NUL-terminated string valid for the duration of the Tracy capture.
#[inline]
pub unsafe fn plot(name_z: *const u8, value: f64) {
    if name_z.is_null() || !is_connected() {
        return;
    }
    if let Some(f) = state().api.plot {
        // SAFETY: Caller guarantees `name_z` is a persistent NUL-terminated string.
        unsafe { f(name_z, value) };
    }
}

/// Open a CPU zone in `nwmain`'s Tracy capture. Returns `0` when inactive.
#[inline]
pub fn zone_begin(name: &[u8]) -> u64 {
    if !is_connected() {
        return 0;
    }
    let st = state();
    let Some(f) = st.api.zone_begin else {
        return 0;
    };
    let loc = intern_srcloc(st, name);
    if loc.is_null() {
        return 0;
    }
    // SAFETY: `loc` is pinned for process lifetime and Tracy is connected.
    unsafe { f(loc, 1) }
}

/// Close a CPU zone opened by [`zone_begin`].
#[inline]
pub fn zone_end(ctx: u64) {
    if ctx == 0 {
        return;
    }
    if let Some(f) = state().api.zone_end {
        // SAFETY: `ctx` was returned by `zone_begin` on this thread.
        unsafe { f(ctx) };
    }
}

/// Register a Vulkan GPU timeline context with `nwmain`'s Tracy server.
pub fn gpu_new_context(ctx_id: u8, gpu_time: i64, period_ns: f32, name: &[u8]) {
    if !is_connected() || !(period_ns > 0.0) {
        return;
    }
    let api = &state().api;
    let Some(new_ctx) = api.gpu_new_context else {
        return;
    };
    let data = TracyGpuNewContextData {
        gpu_time,
        period: period_ns,
        context: ctx_id,
        flags: 0,
        kind: TRACY_GPU_TYPE_VULKAN,
        _pad: 0,
    };
    // SAFETY: Tracy is connected and `data` matches Tracy 0.10 `___tracy_gpu_new_context_data`.
    unsafe { new_ctx(data) };
    if let Some(set_name) = api.gpu_context_name {
        let clean = trim_nul(name);
        if !clean.is_empty() && clean.len() <= u16::MAX as usize {
            let nd = TracyGpuContextNameData {
                context: ctx_id,
                name: clean.as_ptr(),
                len: clean.len() as u16,
            };
            // SAFETY: `___tracy_emit_gpu_context_name_serial` copies `len` bytes from `name` immediately.
            unsafe { set_name(nd) };
        }
    }
}

/// Record the start of a GPU pass zone against Vulkan timestamp query `query_id`.
#[inline]
pub fn gpu_zone_begin(ctx_id: u8, query_id: u16, name: &[u8]) {
    if !is_connected() {
        return;
    }
    let st = state();
    let Some(f) = st.api.gpu_zone_begin else {
        return;
    };
    let loc = intern_srcloc(st, name);
    if loc.is_null() {
        return;
    }
    let data = TracyGpuZoneBeginData {
        srcloc: loc as usize as u64,
        query_id,
        context: ctx_id,
    };
    // SAFETY: `loc` is pinned for process lifetime and Tracy is connected.
    unsafe { f(data) };
}

/// Record the end of a GPU pass zone against Vulkan timestamp query `query_id`.
#[inline]
pub fn gpu_zone_end(ctx_id: u8, query_id: u16) {
    if !is_connected() {
        return;
    }
    if let Some(f) = state().api.gpu_zone_end {
        let data = TracyGpuZoneEndData {
            query_id,
            context: ctx_id,
            _pad: 0,
        };
        // SAFETY: Tracy is connected and `data` matches Tracy 0.10 `___tracy_gpu_zone_end_data`.
        unsafe { f(data) };
    }
}

/// Deliver a resolved 64-bit GPU timestamp tick for `query_id` after the submit completes.
#[inline]
pub fn gpu_time(ctx_id: u8, query_id: u16, gpu_time: i64) {
    if !is_connected() {
        return;
    }
    if let Some(f) = state().api.gpu_time {
        let data = TracyGpuTimeData {
            gpu_time,
            query_id,
            context: ctx_id,
        };
        // SAFETY: Tracy is connected and `data` matches Tracy 0.10 `___tracy_gpu_time_data`.
        unsafe { f(data) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tracy_abi_struct_sizes_match_tracy_0_10() {
        assert_eq!(core::mem::size_of::<TracySourceLocation>(), 32);
        assert_eq!(core::mem::size_of::<TracyGpuNewContextData>(), 16);
        assert_eq!(core::mem::size_of::<TracyGpuContextNameData>(), 24);
        assert_eq!(core::mem::size_of::<TracyGpuZoneBeginData>(), 16);
        assert_eq!(core::mem::size_of::<TracyGpuZoneEndData>(), 4);
        assert_eq!(core::mem::size_of::<TracyGpuTimeData>(), 16);
    }

    #[test]
    fn tracy_disconnected_off_host_is_safe_noop() {
        assert!(!is_connected());
        assert_eq!(zone_begin(b"Alloy.Frame"), 0);
        zone_end(0);
        gpu_new_context(TRACY_GPU_CTX_GRAPHICS, 1000, 1.0, b"Alloy Graphics");
        gpu_zone_begin(TRACY_GPU_CTX_GRAPHICS, 0, b"Opaque");
        gpu_zone_end(TRACY_GPU_CTX_GRAPHICS, 1);
        gpu_time(TRACY_GPU_CTX_GRAPHICS, 0, 1000);
    }

    #[test]
    fn intern_srcloc_deduplicates_and_strips_nul() {
        let st = TracyState {
            api: empty_api(),
            locs: SpinMutex::new(BTreeMap::new()),
        };
        let a = intern_srcloc(&st, b"OIT\0");
        let b = intern_srcloc(&st, b"OIT");
        assert!(!a.is_null());
        assert_eq!(a, b);
        assert!(intern_srcloc(&st, b"\0").is_null());
    }
}
