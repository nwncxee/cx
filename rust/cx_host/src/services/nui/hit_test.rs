//! Pure-Rust NUI pointer hit-test, top-window watcher, id-map resolver, and
//! GL image-spot tracker (`managed/Services/Nui/NuiHitTest.cs`, `NuiImageSpot.cs`).

use alloc::format;
use alloc::string::String;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicI64, AtomicIsize, AtomicPtr, Ordering};

use cx_core::alloy::pass::gui;
use cx_core::nui::hit::{
    HitDepthState, IMAGE_CAP, MAX_ID_NODES, MAX_SPOTS, MAX_WINDOWS, NK_WINDOW_NAME_BYTES,
    NuiHit, SpotTable, WIN_OUT_OF_PLAY, contains, cstr_len, resref_length,
};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::{NkSdlRenderFn, NuiJsonWindowRenderFn, sdl_get_mouse_state};
use crate::engine::engine_gen::views::{
    NkCommand, NkCommandImage, NkContext, NkWindow, Nui__JSON__IdNode, Nui__JSON__JsonWindow,
    Nui__Layout__Layoutable,
};
use crate::runtime::knobs::KnobRef;
use crate::platform::native::std_string_parts;
use crate::runtime::service::HostContext;
use crate::services::{read_slot, read_trampoline};
use crate::platform::sync::{LazyGlobal, SpinMutex};

use crate::services::nui::widget::{WidgetBox, end_row, read_clip, start_row};

const FLUSH_PRIORITY: i32 = 1000;
const CMD_IMAGE: i32 = 17;
const ACTIVE_STACK_CAP: usize = 32;

#[derive(Copy, Clone)]
struct ActiveWidget {
    element: isize,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl ActiveWidget {
    const fn zeroed() -> Self {
        Self {
            element: 0,
            x: 0.0,
            y: 0.0,
            w: 0.0,
            h: 0.0,
        }
    }
}

static K_HIT_DEBUG: KnobRef = KnobRef::new(b"nui.hitdebug");

static WINDOW_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static NK_SLOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static IMAGE_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ARRAY_INDEX: AtomicPtr<i32> = AtomicPtr::new(core::ptr::null_mut());
static SPACE_FN: AtomicIsize = AtomicIsize::new(0);
static CTX_SLOT: AtomicPtr<isize> = AtomicPtr::new(core::ptr::null_mut());

static ARMED: AtomicBool = AtomicBool::new(false);
static USE_NK_POINTER: AtomicBool = AtomicBool::new(false);
static CUR_WINDOW: AtomicIsize = AtomicIsize::new(0);

static WATCHING: AtomicBool = AtomicBool::new(false);
static WATCH: Watch = Watch {
    want: AtomicBool::new(false),
    gone: AtomicBool::new(false),
    pointer: AtomicBool::new(false),
};

/// What is asked of the window walk each flush: follow the window pressed, tell that it went, note the one under the
/// pointer.
struct Watch {
    want: AtomicBool,
    gone: AtomicBool,
    pointer: AtomicBool,
}

static HITS_COUNT: AtomicI64 = AtomicI64::new(0);
static TOO_LONG_COUNT: AtomicI64 = AtomicI64::new(0);

/// The longest window id kept: what a policy key can name.
pub const WINDOW_ID_CAP: usize = 64;

/// The id a server gave `NuiCreate`, copied while its window is alive; empty for a window without one or a longer one.
#[derive(Copy, Clone)]
pub struct WindowId {
    len: usize,
    bytes: [u8; WINDOW_ID_CAP],
}

impl WindowId {
    pub const fn none() -> Self {
        Self {
            len: 0,
            bytes: [0; WINDOW_ID_CAP],
        }
    }

    /// # Safety
    /// `window` must be zero or a live `Nui::JSON::JsonWindow`.
    pub unsafe fn read(window: isize) -> Self {
        let mut id = Self::none();
        if window == 0 {
            return id;
        }
        let name = Nui__JSON__JsonWindow::new(window).window_name_ptr() as *const u8;
        let parts = unsafe { std_string_parts(name, cfg!(target_os = "windows")) };
        let len = parts.len as usize;
        if !parts.buf.is_null() && len > 0 && len <= WINDOW_ID_CAP {
            let src = unsafe { core::slice::from_raw_parts(parts.buf, len) };
            id.bytes[..len].copy_from_slice(src);
            id.len = len;
        }
        id
    }

    /// The id in a nuklear window's name, cut to what the name has room for; empty for a window no server made.
    pub(super) fn of_name(name: &[u8]) -> Self {
        let mut id = Self::none();
        if let Some(shown) = gui::name_bytes(name).strip_prefix(gui::JSON_PREFIX) {
            id.len = shown.len();
            id.bytes[..shown.len()].copy_from_slice(shown);
        }
        id
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes[..self.len]
    }
}

struct HitWorkState {
    depth: HitDepthState,
    cap: [u8; IMAGE_CAP],
    active: [ActiveWidget; ACTIVE_STACK_CAP],
    active_len: usize,
    pending: NuiHit,
    pending_window: WindowId,
    logged: NuiHit,
    watch_name: [u8; NK_WINDOW_NAME_BYTES],
}

impl HitWorkState {
    const fn new() -> Self {
        Self {
            depth: HitDepthState::new(),
            cap: [0; IMAGE_CAP],
            active: [ActiveWidget::zeroed(); ACTIVE_STACK_CAP],
            active_len: 0,
            pending: NuiHit::zeroed(),
            pending_window: WindowId::none(),
            logged: NuiHit::zeroed(),
            watch_name: [0; NK_WINDOW_NAME_BYTES],
        }
    }
}

struct PublishedState {
    has_published: bool,
    published: NuiHit,
    published_window: WindowId,
}

impl PublishedState {
    const fn new() -> Self {
        Self {
            has_published: false,
            published: NuiHit::zeroed(),
            published_window: WindowId::none(),
        }
    }
}

static WORK: LazyGlobal<SpinMutex<HitWorkState>> = LazyGlobal::new();
static GATE: LazyGlobal<SpinMutex<PublishedState>> = LazyGlobal::new();
static SPOTS: LazyGlobal<SpinMutex<SpotTable>> = LazyGlobal::new();
/// The server window under the pointer at the last flush, `None` until a flush came since [`follow_pointer`].
static POINTED: SpinMutex<Option<WindowId>> = SpinMutex::new(None);

#[inline]
fn work_lock() -> &'static SpinMutex<HitWorkState> {
    WORK.get_or_init(|| SpinMutex::new(HitWorkState::new()))
}

#[inline]
fn gate_lock() -> &'static SpinMutex<PublishedState> {
    GATE.get_or_init(|| SpinMutex::new(PublishedState::new()))
}

#[inline]
fn spots_lock() -> &'static SpinMutex<SpotTable> {
    SPOTS.get_or_init(|| SpinMutex::new(SpotTable::new()))
}

#[inline]
pub fn armed() -> bool {
    ARMED.load(Ordering::Acquire)
}

/// Initialize `NuiImageSpot` (`g_pNuklear`).
pub fn init_image_spot(ctx: &mut HostContext<'_>) {
    let _ = spots_lock();
    let sym = ctx.symbols.resolve(ctx.builds, SymId::Nuklear);
    CTX_SLOT.store(
        core::ptr::with_exposed_provenance_mut(sym as usize),
        Ordering::Release,
    );
}

/// Initialize `NuiHitTest` and `NuiImageSpot` (`NuiHitTest.Init`).
pub fn init(ctx: &mut HostContext<'_>) -> bool {
    let _ = (work_lock(), gate_lock(), spots_lock());
    let syms = [
        SymId::NuiJsonWindowRender,
        SymId::NuiArrayIndex,
        SymId::NkSdlRender,
        SymId::NkLayoutWidgetSpace,
    ];
    if !crate::services::require_syms(ctx, &syms, "NuiHitTest")
        || !crate::services::require_classes(ctx, &["Nui::JSON::JsonWindow", "Nui::JSON::IdNode"], "NuiHitTest")
    {
        ctx.log.always(
            "NuiHitTest: its symbols or layout rows did not resolve -- the pointer's NUI element is unknown",
        );
        return false;
    }
    let arr = ctx.symbols.resolve(ctx.builds, SymId::NuiArrayIndex);
    let space = ctx.symbols.resolve(ctx.builds, SymId::NkLayoutWidgetSpace);
    ARRAY_INDEX.store(
        core::ptr::with_exposed_provenance_mut(arr as usize),
        Ordering::Release,
    );
    SPACE_FN.store(space, Ordering::Release);
    init_image_spot(ctx);

    let w_orig = ctx.hooks.install_sym(
        SymId::NuiJsonWindowRender,
        on_window_render as *const () as usize as isize,
    );
    let nk_slot = ctx.hooks.chain_sym(
        SymId::NkSdlRender,
        on_flush as *const () as usize as isize,
        FLUSH_PRIORITY,
    );
    #[cfg(target_os = "windows")]
    let img_cb = on_get_image_win as *const () as usize as isize;
    #[cfg(not(target_os = "windows"))]
    let img_cb = on_get_image_sysv as *const () as usize as isize;
    let img_orig = ctx.hooks.install_sym(SymId::NuiGetImageWithCache, img_cb);

    let w_ok = crate::services::store_trampoline(&WINDOW_ORIG, w_orig);
    NK_SLOT.store(nk_slot.cast::<c_void>(), Ordering::Release);
    let _ = crate::services::store_trampoline(&IMAGE_ORIG, img_orig);

    let ok = arr > 0 && space > 0 && w_ok && !nk_slot.is_null();
    ARMED.store(ok, Ordering::Release);
    if !ok {
        ctx.log.always(
            "NuiHitTest: JsonWindow::Render, nk_sdl_render or the row global did not resolve -- the pointer's NUI element is unknown",
        );
    }
    ok
}

unsafe extern "C" fn on_window_render(self_ptr: isize) {
    let outer = CUR_WINDOW.swap(self_ptr, Ordering::AcqRel);
    unsafe { super::window_place::before_render() };
    unsafe { super::window_lock::note_title_bar(crate::platform::sdl::nuklear_ctx()) };
    unsafe { super::overlay::window_begin(self_ptr) };
    unsafe { super::window_keys::window_render(self_ptr) };
    if !unsafe { super::hydration::on_render(self_ptr) }
        && let Some(orig) = unsafe { read_trampoline::<NuiJsonWindowRenderFn>(&WINDOW_ORIG) }
    {
        unsafe { orig(self_ptr) };
    }
    super::overlay::window_end();
    CUR_WINDOW.store(outer, Ordering::Release);
}

#[cfg(not(target_os = "windows"))]
type GetImageFn = unsafe extern "C" fn(isize, isize, isize, isize) -> isize;
#[cfg(target_os = "windows")]
type GetImageFn = unsafe extern "C" fn(isize, isize, isize, isize) -> isize;

#[inline]
unsafe fn keep_image_key(key: isize) {
    if key == 0 {
        return;
    }
    let mut w = work_lock().lock();
    if !w.depth.capturing {
        return;
    }
    let parts = unsafe { std_string_parts(key as *const u8, cfg!(target_os = "windows")) };
    let n = (parts.len as usize).min(IMAGE_CAP);
    if !parts.buf.is_null() && n > 0 {
        let src = unsafe { core::slice::from_raw_parts(parts.buf, n) };
        w.cap[..n].copy_from_slice(src);
        w.depth.cap_len = resref_length(&w.cap[..n]);
    } else {
        w.depth.cap_len = 0;
    }
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_get_image_sysv(
    ret: isize,
    window: isize,
    key: isize,
    loader: isize,
) -> isize {
    unsafe { keep_image_key(key) };
    match unsafe { read_trampoline::<GetImageFn>(&IMAGE_ORIG) } {
        Some(orig) => unsafe { orig(ret, window, key, loader) },
        None => ret,
    }
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_get_image_win(
    window: isize,
    ret: isize,
    key: isize,
    loader: isize,
) -> isize {
    unsafe { keep_image_key(key) };
    match unsafe { read_trampoline::<GetImageFn>(&IMAGE_ORIG) } {
        Some(orig) => unsafe { orig(window, ret, key, loader) },
        None => ret,
    }
}

unsafe extern "C" fn on_flush(aa: f32) {
    publish();
    unsafe { track_window() };
    unsafe { track_spots() };
    let ctx_slot = CTX_SLOT.load(Ordering::Acquire);
    unsafe { super::overlay::publish(if ctx_slot.is_null() { 0 } else { *ctx_slot }) };
    unsafe { super::window_keys::publish(if ctx_slot.is_null() { 0 } else { *ctx_slot }) };
    if let Some(next) = unsafe { read_slot::<NkSdlRenderFn>(&NK_SLOT) } {
        unsafe { next(aa) };
    }
}

/// Begin hit candidate capture before a hovered leaf widget renders, tracking the active widget
/// so hooks invoked during `Widget::Render` (such as `nk_tooltip`) can query the live hit.
#[inline]
pub fn begin_widget(element: isize, b: &WidgetBox) {
    let can_cap = !IMAGE_ORIG.load(Ordering::Acquire).is_null();
    let mut w = work_lock().lock();
    w.depth.begin(can_cap);
    let idx = w.active_len;
    if idx < ACTIVE_STACK_CAP {
        w.active[idx] = ActiveWidget {
            element,
            x: b.x,
            y: b.y,
            w: b.w,
            h: b.h,
        };
    }
    w.active_len = idx.saturating_add(1);
}

/// Begin hit candidate capture before a hovered leaf widget renders.
#[inline]
pub fn begin() {
    begin_widget(0, &WidgetBox::default());
}

/// Record a rendered widget candidate; deepest widget wins, then latest sibling.
///
/// # Safety
/// Current `ARRAY_INDEX` and `CUR_WINDOW` / `ids_head` pointers must be valid if non-null.
pub unsafe fn record(element: isize, b: &WidgetBox) {
    let cur_win = CUR_WINDOW.load(Ordering::Acquire);
    let arr_ptr = ARRAY_INDEX.load(Ordering::Acquire);
    let row = if arr_ptr.is_null() {
        -1
    } else {
        unsafe { core::ptr::read_unaligned(arr_ptr) }
    };

    let mut w = work_lock().lock();
    w.active_len = w.active_len.saturating_sub(1);
    if !w.depth.finish_record() {
        return;
    }
    HITS_COUNT.fetch_add(1, Ordering::Relaxed);
    let cap_len = w.depth.cap_len.min(IMAGE_CAP);
    let mut hit = NuiHit {
        window: cur_win,
        element,
        row,
        x: b.x,
        y: b.y,
        w: b.w,
        h: b.h,
        token_len: 0,
        image_len: cap_len as i32,
        token_bytes: [0; 64],
        image_bytes: [0; IMAGE_CAP],
    };
    if cap_len > 0 {
        hit.image_bytes[..cap_len].copy_from_slice(&w.cap[..cap_len]);
    }
    let tok_res = if cur_win == 0 {
        0
    } else {
        unsafe { resolve_id(cur_win, element, &mut hit.token_bytes, cfg!(target_os = "windows")) }
    };
    if tok_res < 0 {
        TOO_LONG_COUNT.fetch_add(1, Ordering::Relaxed);
        hit.token_len = 0;
    } else {
        hit.token_len = tok_res;
    }
    w.pending = hit;
    w.pending_window = unsafe { WindowId::read(cur_win) };
}

/// Publish the frame's deepest hovered widget hit and reset pending state.
pub fn publish() {
    let mut w = work_lock().lock();
    let (changed, pub_now) = w.depth.publish();
    w.active_len = 0;
    if !changed {
        return;
    }
    let next_hit = w.pending;
    let next_window = w.pending_window;
    {
        let mut g = gate_lock().lock();
        g.has_published = pub_now;
        if pub_now {
            g.published = next_hit;
            g.published_window = next_window;
        }
    }
    if K_HIT_DEBUG.bool_or(false) {
        if !pub_now {
            w.logged.element = 0;
        } else if next_hit.element != w.logged.element || next_hit.row != w.logged.row {
            w.logged = next_hit;
            let tlen = (next_hit.token_len.max(0) as usize).min(next_hit.token_bytes.len());
            let ilen = (next_hit.image_len.max(0) as usize).min(next_hit.image_bytes.len());
            let tok = String::from_utf8_lossy(&next_hit.token_bytes[..tlen]);
            let img = String::from_utf8_lossy(&next_hit.image_bytes[..ilen]);
            crate::runtime::log::global_always(&format!(
                "NuiHitTest: \"{tok}\" image=\"{img}\" element={:x} row={} rect={:.1},{:.1} {:.1}x{:.1}",
                next_hit.element, next_hit.row, next_hit.x, next_hit.y, next_hit.w, next_hit.h
            ));
        }
    }
}

/// Thread-safe read of the latest published frame hit.
#[inline]
pub fn try_get() -> Option<NuiHit> {
    let g = gate_lock().lock();
    if g.has_published {
        Some(g.published)
    } else {
        None
    }
}

/// Thread-safe read of the currently-rendering hovered widget hit (inside `begin_widget`..`record`,
/// before `publish()`), falling back to the latest published frame hit outside `Widget::Render`.
///
/// # Safety
/// Current `ARRAY_INDEX` and `CUR_WINDOW` / `ids_head` pointers must be valid if non-null.
pub unsafe fn try_get_current() -> Option<NuiHit> {
    let active_snap = {
        let w = work_lock().lock();
        if w.active_len > 0 && w.active_len <= ACTIVE_STACK_CAP {
            let top = w.active[w.active_len - 1];
            if top.element != 0 {
                let cap_len = if w.depth.capturing {
                    w.depth.cap_len.min(IMAGE_CAP)
                } else {
                    0
                };
                let mut cap = [0u8; IMAGE_CAP];
                if cap_len > 0 {
                    cap[..cap_len].copy_from_slice(&w.cap[..cap_len]);
                }
                Some((top, cap, cap_len))
            } else {
                None
            }
        } else {
            None
        }
    };
    let Some((top, cap, cap_len)) = active_snap else {
        return try_get();
    };
    let cur_win = CUR_WINDOW.load(Ordering::Acquire);
    let arr_ptr = ARRAY_INDEX.load(Ordering::Acquire);
    let row = if arr_ptr.is_null() {
        -1
    } else {
        unsafe { core::ptr::read_unaligned(arr_ptr) }
    };
    let mut hit = NuiHit {
        window: cur_win,
        element: top.element,
        row,
        x: top.x,
        y: top.y,
        w: top.w,
        h: top.h,
        token_len: 0,
        image_len: cap_len as i32,
        token_bytes: [0; 64],
        image_bytes: cap,
    };
    let tok_res = if cur_win == 0 {
        0
    } else {
        unsafe { resolve_id(cur_win, top.element, &mut hit.token_bytes, cfg!(target_os = "windows")) }
    };
    if tok_res >= 0 {
        hit.token_len = tok_res;
    }
    Some(hit)
}

/// Pointer coordinates inside Nuklear layout space.
///
/// # Safety
/// `ctx` must point to a valid `nk_context` when non-zero.
#[inline]
pub unsafe fn pointer(ctx: isize) -> Option<(f32, f32)> {
    if ctx == 0 {
        return None;
    }
    let m = NkContext::new(ctx).mouse_pos_ptr();
    Some(unsafe { (*m, *m.add(1)) })
}

#[inline]
unsafe fn held_pointer(ctx: isize) -> Option<(f32, f32)> {
    if USE_NK_POINTER.load(Ordering::Acquire) {
        return unsafe { pointer(ctx) };
    }
    if let Some(sdl) = sdl_get_mouse_state() {
        let mut ix = 0i32;
        let mut iy = 0i32;
        unsafe { sdl(&mut ix, &mut iy) };
        return Some((ix as f32, iy as f32));
    }
    unsafe { pointer(ctx) }
}

/// True when the pointer is over `ctx->current` and not occluded by a window stacked later.
///
/// # Safety
/// `ctx` must point to a valid `nk_context`.
pub unsafe fn over_current(ctx: isize) -> bool {
    let Some((mx, my)) = (unsafe { pointer(ctx) }) else {
        return false;
    };
    let cur = unsafe { NkContext::new(ctx).current() };
    if cur == 0 {
        return false;
    }
    let b = NkWindow::new(cur).bounds_ptr();
    let (bx, by, bw, bh) = unsafe { (*b, *b.add(1), *b.add(2), *b.add(3)) };
    if !contains(bx, by, bw, bh, mx, my) {
        return false;
    }
    !unsafe { covered_above(ctx, mx, my) }
}

/// True when the pointer lies within `b`'s widget rect and its panel's clip.
///
/// # Safety
/// `ctx` must point to a valid `nk_context`.
#[inline]
pub unsafe fn inside(ctx: isize, b: &WidgetBox) -> bool {
    let Some((mx, my)) = (unsafe { pointer(ctx) }) else {
        return false;
    };
    contains(b.x, b.y, b.w, b.h, mx, my)
        && contains(b.clip_x, b.clip_y, b.clip_w, b.clip_h, mx, my)
}

/// Query non-free-space row placement using `nk_layout_widget_space(..., modify = 0)`.
///
/// # Safety
/// `self_ptr` and `ctx` must point to valid engine objects.
pub unsafe fn query(self_ptr: isize, ctx: isize) -> Option<WidgetBox> {
    if self_ptr == 0 || ctx == 0 {
        return None;
    }
    if unsafe { Nui__Layout__Layoutable::new(self_ptr).no_push() } != 0 {
        return None;
    }
    let win = unsafe { NkContext::new(ctx).current() };
    if win == 0 {
        return None;
    }
    let p = unsafe { NkWindow::new(win).layout() };
    if p == 0 {
        return None;
    }
    let space = SPACE_FN.load(Ordering::Acquire);
    if space <= 0 {
        return None;
    }
    let mut r = [0.0f32; 4];
    let save = unsafe { start_row(p) };
    #[cfg(target_os = "windows")]
    unsafe {
        let f: unsafe extern "C" fn(*mut f32, isize, isize, i32) =
            core::mem::transmute::<*const (), _>(core::ptr::with_exposed_provenance::<()>(space as usize));
        f(r.as_mut_ptr(), ctx, win, 0);
    }
    #[cfg(not(target_os = "windows"))]
    unsafe {
        let f: unsafe extern "C" fn(*mut f32, isize, i32) =
            core::mem::transmute::<*const (), _>(core::ptr::with_exposed_provenance::<()>(space as usize));
        f(r.as_mut_ptr(), ctx, 0);
    }
    unsafe { end_row(p, &save) };
    let mut b = WidgetBox {
        panel: p,
        left: 0.0,
        x: r[0],
        y: r[1],
        w: r[2],
        h: r[3],
        clip_x: 0.0,
        clip_y: 0.0,
        clip_w: 0.0,
        clip_h: 0.0,
    };
    unsafe { read_clip(p, &mut b) };
    Some(b)
}

/// True when any visible window later than `ctx->current` contains `(mx, my)`.
///
/// # Safety
/// `ctx` and its linked `nk_window` nodes must be valid.
pub unsafe fn covered_above(ctx: isize, mx: f32, my: f32) -> bool {
    let cur = unsafe { NkContext::new(ctx).current() };
    if cur == 0 {
        return false;
    }
    let mut w = unsafe { NkWindow::new(cur).next() };
    let mut i = 0;
    while w != 0 && i < MAX_WINDOWS {
        let win = NkWindow::new(w);
        if (unsafe { win.flags() } & WIN_OUT_OF_PLAY) == 0 {
            let b = win.bounds_ptr();
            if contains(
                unsafe { *b },
                unsafe { *b.add(1) },
                unsafe { *b.add(2) },
                unsafe { *b.add(3) },
                mx,
                my,
            ) {
                return true;
            }
        }
        w = unsafe { win.next() };
        i += 1;
    }
    false
}

/// Resolve an element's JSON `id` using explicit field offsets (allowing standalone Miri tests).
///
/// # Safety
/// `window` and nodes along `ids_head_off` must be valid readable memory for the specified ABI.
pub unsafe fn resolve_id_at(
    window: isize,
    element: isize,
    dst: &mut [u8],
    is_windows: bool,
    ids_head_off: isize,
    node_key_off: isize,
    node_elem_off: isize,
) -> i32 {
    if window == 0 {
        return 0;
    }
    let head = unsafe {
        core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(
            (window + ids_head_off) as usize,
        ))
    };
    let mut node = if is_windows {
        if head == 0 {
            0
        } else {
            unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(head as usize)) }
        }
    } else {
        head
    };
    let end = if is_windows { head } else { 0 };
    let mut i = 0;
    while node != 0 && node != end && i < MAX_ID_NODES {
        let el = unsafe {
            core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(
                (node + node_elem_off) as usize,
            ))
        };
        if el == element {
            let key_ptr = core::ptr::with_exposed_provenance::<u8>((node + node_key_off) as usize);
            let parts = unsafe { std_string_parts(key_ptr, is_windows) };
            let len = parts.len as usize;
            if len > dst.len() {
                return -1;
            }
            if !parts.buf.is_null() && len > 0 {
                let src = unsafe { core::slice::from_raw_parts(parts.buf, len) };
                dst[..len].copy_from_slice(src);
            }
            return len as i32;
        }
        node = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(node as usize)) };
        i += 1;
    }
    0
}

/// Resolve an element's JSON `id` from `JsonWindow::IdsHead`, supporting both libstdc++ and MSVC shapes.
/// Returns byte length copied into `dst`, `0` if none, or `-1` if longer than `dst.len()`.
///
/// # Safety
/// `window` must point to a valid `Nui::JSON::JsonWindow` and its id-map chain must contain readable nodes.
pub unsafe fn resolve_id(window: isize, element: isize, dst: &mut [u8], is_windows: bool) -> i32 {
    if window == 0 {
        return 0;
    }
    let head = unsafe { Nui__JSON__JsonWindow::new(window).ids_head() };
    let mut node = if is_windows {
        if head == 0 {
            0
        } else {
            unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(head as usize)) }
        }
    } else {
        head
    };
    let end = if is_windows { head } else { 0 };
    let mut i = 0;
    while node != 0 && node != end && i < MAX_ID_NODES {
        let id_node = Nui__JSON__IdNode::new(node);
        if unsafe { id_node.element() } == element {
            let parts = unsafe { std_string_parts(id_node.key_ptr().cast_const(), is_windows) };
            let len = parts.len as usize;
            if len > dst.len() {
                return -1;
            }
            if !parts.buf.is_null() && len > 0 {
                let src = unsafe { core::slice::from_raw_parts(parts.buf, len) };
                dst[..len].copy_from_slice(src);
            }
            return len as i32;
        }
        node = unsafe { core::ptr::read_unaligned(core::ptr::with_exposed_provenance::<isize>(node as usize)) };
        i += 1;
    }
    0
}

/// The id of the window a hit names (`NuiHit::window`), read off the window only while it is the one drawing; a
/// published hit answers from the copy taken as it was recorded, since its window may be gone by now.
pub fn window_id_of(window: isize) -> WindowId {
    if window == 0 {
        return WindowId::none();
    }
    if CUR_WINDOW.load(Ordering::Acquire) == window {
        // SAFETY: the window whose `Render` is on the stack is alive.
        return unsafe { WindowId::read(window) };
    }
    let g = gate_lock().lock();
    if g.has_published && g.published.window == window {
        g.published_window
    } else {
        WindowId::none()
    }
}

pub fn watch_top_window() {
    WATCHING.store(false, Ordering::Release);
    WATCH.gone.store(false, Ordering::Release);
    let has_ctx = !CTX_SLOT.load(Ordering::Acquire).is_null();
    WATCH.want.store(has_ctx, Ordering::Release);
}

pub fn stop_watching() {
    WATCH.want.store(false, Ordering::Release);
    WATCHING.store(false, Ordering::Release);
    WATCH.gone.store(false, Ordering::Release);
}

pub fn take_window_gone() -> bool {
    WATCH.gone.swap(false, Ordering::AcqRel)
}

/// Starts or stops noting, each flush, which server window the pointer is over. What was noted before is forgotten.
pub fn follow_pointer(on: bool) {
    WATCH.pointer.store(on, Ordering::Release);
    *POINTED.lock() = None;
}

/// The id of the server window under the pointer at the last flush, empty over none; `None` while none was noted.
pub fn pointed_window() -> Option<WindowId> {
    *POINTED.lock()
}

/// The topmost window in play this frame that holds the point, 0 for none.
///
/// # Safety
/// `ctx` must point to a valid `nk_context` and its linked `nk_window` nodes must be valid.
unsafe fn top_window_at(ctx: isize, mx: f32, my: f32) -> isize {
    let c = NkContext::new(ctx);
    let seq = unsafe { c.seq() };
    let mut top = 0isize;
    let mut w = unsafe { c.window_begin() };
    let mut n = 0;
    while w != 0 && n < MAX_WINDOWS {
        let win = NkWindow::new(w);
        let b = win.bounds_ptr();
        if unsafe { win.seq() } == seq
            && (unsafe { win.flags() } & WIN_OUT_OF_PLAY) == 0
            && contains(
                unsafe { *b },
                unsafe { *b.add(1) },
                unsafe { *b.add(2) },
                unsafe { *b.add(3) },
                mx,
                my,
            )
        {
            top = w;
        }
        w = unsafe { win.next() };
        n += 1;
    }
    top
}

/// Notes the server window under the pointer while [`follow_pointer`] is on.
///
/// # Safety
/// `ctx` must point to a valid `nk_context` and its linked `nk_window` nodes must be valid.
unsafe fn note_pointed(ctx: isize) {
    let Some((mx, my)) = (unsafe { pointer(ctx) }) else {
        return;
    };
    let top = unsafe { top_window_at(ctx, mx, my) };
    let id = if top == 0 {
        WindowId::none()
    } else {
        WindowId::of_name(unsafe {
            core::slice::from_raw_parts(NkWindow::new(top).name_ptr(), NK_WINDOW_NAME_BYTES)
        })
    };
    *POINTED.lock() = Some(id);
}

/// Advance top-window follow state for one flush frame (`NuiHitTest.TrackWindow`).
///
/// # Safety
/// `CTX_SLOT` and Nuklear window list pointers must be valid when non-null.
pub unsafe fn track_window() {
    let want = WATCH.want.load(Ordering::Acquire);
    let watching = WATCHING.load(Ordering::Acquire);
    let follow = WATCH.pointer.load(Ordering::Acquire);
    if !want && !watching && !follow {
        return;
    }
    let ctx_slot = CTX_SLOT.load(Ordering::Acquire);
    if ctx_slot.is_null() {
        return;
    }
    let ctx = unsafe { *ctx_slot };
    if ctx == 0 {
        return;
    }
    if follow {
        unsafe { note_pointed(ctx) };
        if !want && !watching {
            return;
        }
    }
    let c = NkContext::new(ctx);
    let seq = unsafe { c.seq() };
    if want {
        WATCH.want.store(false, Ordering::Release);
        let Some((mx, my)) = (unsafe { held_pointer(ctx) }) else {
            return;
        };
        let top = unsafe { top_window_at(ctx, mx, my) };
        if top == 0 {
            crate::runtime::log::global_info(&format!(
                "NuiHitTest: the pointer ({mx},{my}) is over no NUI window -- none followed"
            ));
            return;
        }
        let name_src = unsafe { core::slice::from_raw_parts(NkWindow::new(top).name_ptr(), NK_WINDOW_NAME_BYTES) };
        {
            let mut work = work_lock().lock();
            work.watch_name.copy_from_slice(name_src);
        }
        WATCHING.store(true, Ordering::Release);
        let z = cstr_len(name_src);
        let label = String::from_utf8_lossy(&name_src[..z]);
        crate::runtime::log::global_info(&format!("NuiHitTest: following {label}"));
        return;
    }

    let watch_name = work_lock().lock().watch_name;
    let mut w = unsafe { c.window_begin() };
    let mut seen = 0;
    while w != 0 && seen < MAX_WINDOWS {
        let win = NkWindow::new(w);
        if unsafe { win.seq() } == seq && (unsafe { win.flags() } & WIN_OUT_OF_PLAY) == 0 {
            let name_src = unsafe { core::slice::from_raw_parts(win.name_ptr(), NK_WINDOW_NAME_BYTES) };
            if name_src == watch_name {
                return;
            }
        }
        w = unsafe { win.next() };
        seen += 1;
    }
    WATCHING.store(false, Ordering::Release);
    WATCH.gone.store(true, Ordering::Release);
    crate::runtime::log::global_info("NuiHitTest: the followed window is gone");
}

// ---------------------------------------------------------------------------
// NuiImageSpot helpers
// ---------------------------------------------------------------------------

/// Watch GL texture `tex` in doll slot `slot_idx` (`0` stops watching).
pub fn spot_watch(slot_idx: usize, tex: u32) {
    if slot_idx < MAX_SPOTS {
        spots_lock().lock().watch(slot_idx, tex);
    }
}

/// True when Nuklear's pointer lies over where `slot_idx`'s watched texture was drawn last frame.
pub fn spot_pointer_on(slot_idx: usize) -> bool {
    if slot_idx >= MAX_SPOTS {
        return false;
    }
    let ctx_slot = CTX_SLOT.load(Ordering::Acquire);
    if ctx_slot.is_null() {
        return false;
    }
    let e = { spots_lock().lock().entries[slot_idx] };
    if !e.found {
        return false;
    }
    let ctx = unsafe { *ctx_slot };
    let Some((x, y)) = (unsafe { pointer(ctx) }) else {
        return false;
    };
    contains(e.x, e.y, e.w, e.h, x, y)
}

/// Where `slot_idx`'s watched texture was drawn last frame (x, y, width, height), `None` when it was not.
pub fn spot_rect(slot_idx: usize) -> Option<[f32; 4]> {
    let e = *spots_lock().lock().entries.get(slot_idx)?;
    e.found.then_some([e.x, e.y, e.w, e.h])
}

/// Update all watched image spots from this frame's Nuklear draw command queues.
///
/// # Safety
/// `CTX_SLOT` and Nuklear window/command buffer pointers must be valid when `spots.any` is true.
pub unsafe fn track_spots() {
    let mut spots = spots_lock().lock();
    if !spots.any {
        return;
    }
    let ctx_slot = CTX_SLOT.load(Ordering::Acquire);
    if ctx_slot.is_null() {
        return;
    }
    let ctx = unsafe { *ctx_slot };
    if ctx == 0 {
        return;
    }
    let c = NkContext::new(ctx);
    let allocated = unsafe { c.mem_allocated() };
    let seq = unsafe { c.seq() };
    let mem_ptr = unsafe { c.mem_ptr() };
    spots.clear_found();

    let mut w = unsafe { c.window_begin() };
    let mut n = 0;
    while w != 0 && n < MAX_WINDOWS {
        let win = NkWindow::new(w);
        if unsafe { win.seq() } == seq && (unsafe { win.flags() } & WIN_OUT_OF_PLAY) == 0 {
            let mut off = unsafe { win.buf_begin() };
            let end = unsafe { win.buf_end() }.min(allocated);
            while off < end {
                let cmd_ptr = mem_ptr + off as isize;
                let cmd = NkCommand::new(cmd_ptr);
                if unsafe { cmd.r#type() } == CMD_IMAGE {
                    let img = NkCommandImage::new(cmd_ptr);
                    spots.record_image(
                        unsafe { img.handle() } as u32,
                        unsafe { img.x() } as f32,
                        unsafe { img.y() } as f32,
                        unsafe { img.w() } as f32,
                        unsafe { img.h() } as f32,
                    );
                }
                let next = unsafe { cmd.next() };
                if next <= off {
                    break;
                }
                off = next;
            }
        }
        w = unsafe { win.next() };
        n += 1;
    }
}

// ---------------------------------------------------------------------------
// SelfCheck isolation snapshot & debug setters
// ---------------------------------------------------------------------------

pub struct HitSelfCheckSnapshot {
    armed: bool,
    use_nk_pointer: bool,
    cur_window: isize,
    array_index: *mut i32,
    ctx_slot: *mut isize,
    watching: bool,
    watch_want: bool,
    watch_gone: bool,
    hits: i64,
    too_long: i64,
    work_depth: HitDepthState,
    work_active: [ActiveWidget; ACTIVE_STACK_CAP],
    work_active_len: usize,
    work_pending: NuiHit,
    work_watch_name: [u8; NK_WINDOW_NAME_BYTES],
    has_published: bool,
    published: NuiHit,
}

/// Swap in isolated hit-test state for C# `NuiHitTest.SelfCheck` and return snapshot for `end_selfcheck`.
///
/// # Safety
/// Must be paired with `end_selfcheck` on the same test thread.
pub unsafe fn begin_selfcheck(window_map: isize, array_index: *mut i32, ctx_slot: *mut isize) -> *mut HitSelfCheckSnapshot {
    let snap = {
        let mut w = work_lock().lock();
        let mut g = gate_lock().lock();
        let out = HitSelfCheckSnapshot {
            armed: ARMED.load(Ordering::Acquire),
            use_nk_pointer: USE_NK_POINTER.swap(true, Ordering::AcqRel),
            cur_window: CUR_WINDOW.swap(window_map, Ordering::AcqRel),
            array_index: ARRAY_INDEX.swap(array_index, Ordering::AcqRel),
            ctx_slot: CTX_SLOT.swap(ctx_slot, Ordering::AcqRel),
            watching: WATCHING.swap(false, Ordering::AcqRel),
            watch_want: WATCH.want.swap(false, Ordering::AcqRel),
            watch_gone: WATCH.gone.swap(false, Ordering::AcqRel),
            hits: HITS_COUNT.swap(0, Ordering::AcqRel),
            too_long: TOO_LONG_COUNT.swap(0, Ordering::AcqRel),
            work_depth: w.depth,
            work_active: w.active,
            work_active_len: w.active_len,
            work_pending: w.pending,
            work_watch_name: w.watch_name,
            has_published: g.has_published,
            published: g.published,
        };
        w.depth = HitDepthState::new();
        w.active = [ActiveWidget::zeroed(); ACTIVE_STACK_CAP];
        w.active_len = 0;
        w.pending = NuiHit::zeroed();
        w.watch_name = [0; NK_WINDOW_NAME_BYTES];
        g.has_published = false;
        g.published = NuiHit::zeroed();
        out
    };
    alloc::boxed::Box::into_raw(alloc::boxed::Box::new(snap))
}

/// Restore saved hit-test state after `NuiHitTest.SelfCheck`.
///
/// # Safety
/// `snap` must have been returned by `begin_selfcheck`.
pub unsafe fn end_selfcheck(snap: *mut HitSelfCheckSnapshot) {
    if snap.is_null() {
        return;
    }
    let saved = unsafe { alloc::boxed::Box::from_raw(snap) };
    let mut w = work_lock().lock();
    let mut g = gate_lock().lock();
    ARMED.store(saved.armed, Ordering::Release);
    USE_NK_POINTER.store(saved.use_nk_pointer, Ordering::Release);
    CUR_WINDOW.store(saved.cur_window, Ordering::Release);
    ARRAY_INDEX.store(saved.array_index, Ordering::Release);
    CTX_SLOT.store(saved.ctx_slot, Ordering::Release);
    WATCHING.store(saved.watching, Ordering::Release);
    WATCH.want.store(saved.watch_want, Ordering::Release);
    WATCH.gone.store(saved.watch_gone, Ordering::Release);
    HITS_COUNT.store(saved.hits, Ordering::Release);
    TOO_LONG_COUNT.store(saved.too_long, Ordering::Release);
    w.depth = saved.work_depth;
    w.active = saved.work_active;
    w.active_len = saved.work_active_len;
    w.pending = saved.work_pending;
    w.watch_name = saved.work_watch_name;
    g.has_published = saved.has_published;
    g.published = saved.published;
}

pub fn set_selfcheck_ctx_slot(ctx_slot: *mut isize) {
    CTX_SLOT.store(ctx_slot, Ordering::Release);
}

pub fn selfcheck_watch_state() -> (bool, [u8; NK_WINDOW_NAME_BYTES]) {
    let w = work_lock().lock();
    (WATCHING.load(Ordering::Acquire), w.watch_name)
}

#[inline]
pub fn stats() -> (i64, i64) {
    (
        HITS_COUNT.load(Ordering::Relaxed),
        TOO_LONG_COUNT.load(Ordering::Relaxed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_id_is_read_off_the_name_nuklear_holds() {
        let mut name = [0u8; NK_WINDOW_NAME_BYTES];
        name[..15].copy_from_slice(b"JsonWindow::hub");
        assert_eq!(WindowId::of_name(&name).as_bytes(), b"hub");
        name[..15].copy_from_slice(b"EngineWindow::x");
        assert_eq!(WindowId::of_name(&name).as_bytes(), b"", "a window no server made has no id");
    }

    #[test]
    fn try_get_current_returns_live_widget_before_publish_and_falls_back_outside() {
        let mut row = 3i32;
        let row_ptr = core::ptr::addr_of_mut!(row);
        let mut ctx_cell = 0isize;
        let snap = unsafe { begin_selfcheck(0, row_ptr, &mut ctx_cell) };

        let b1 = WidgetBox {
            x: 10.0,
            y: 20.0,
            w: 100.0,
            h: 24.0,
            ..WidgetBox::default()
        };
        let b2 = WidgetBox {
            x: 40.0,
            y: 50.0,
            w: 64.0,
            h: 64.0,
            ..WidgetBox::default()
        };
        let b3 = WidgetBox {
            x: 44.0,
            y: 54.0,
            w: 32.0,
            h: 32.0,
            ..WidgetBox::default()
        };

        // Frame N-1: publish widget 0x1111 at row 3.
        begin_widget(0x1111, &b1);
        unsafe { record(0x1111, &b1) };
        publish();
        assert_eq!(try_get().map(|h| (h.element, h.row)), Some((0x1111, 3)));
        assert_eq!(
            unsafe { try_get_current() }.map(|h| (h.element, h.row)),
            Some((0x1111, 3))
        );

        // Frame N: enter widget 0x2222 at row 7 before record/publish; simulate captured image key.
        unsafe { *row_ptr = 7 };
        begin_widget(0x2222, &b2);
        {
            let mut w = work_lock().lock();
            let img = b"@item:1234";
            w.cap[..img.len()].copy_from_slice(img);
            w.depth.capturing = true;
            w.depth.cap_len = img.len();
        }
        // Published hit is still frame N-1's widget, while try_get_current returns the live widget.
        assert_eq!(try_get().map(|h| h.element), Some(0x1111));
        let live = unsafe { try_get_current() }.expect("live hit during render");
        assert_eq!(live.element, 0x2222);
        assert_eq!(live.row, 7);
        assert_eq!((live.x, live.y, live.w, live.h), (40.0, 50.0, 64.0, 64.0));
        assert_eq!(&live.image_bytes[..live.image_len as usize], b"@item:1234");

        // Nested child widget 0x3333 takes over as current, then pops back to parent 0x2222.
        begin_widget(0x3333, &b3);
        let child = unsafe { try_get_current() }.expect("nested child live hit");
        assert_eq!(child.element, 0x3333);
        assert_eq!((child.x, child.y, child.w, child.h), (44.0, 54.0, 32.0, 32.0));
        unsafe { record(0x3333, &b3) };

        let back_to_parent = unsafe { try_get_current() }.expect("parent live hit after child record");
        assert_eq!(back_to_parent.element, 0x2222);
        assert_eq!(back_to_parent.image_len, 0);

        // After parent finishes rendering (before publish), try_get_current falls back to published frame N-1.
        unsafe { record(0x2222, &b2) };
        assert_eq!(unsafe { try_get_current() }.map(|h| h.element), Some(0x1111));

        // After publish, deepest child 0x3333 is published.
        publish();
        assert_eq!(try_get().map(|h| h.element), Some(0x3333));
        assert_eq!(unsafe { try_get_current() }.map(|h| h.element), Some(0x3333));

        unsafe { end_selfcheck(snap) };
    }
}
