//! Live pure-Rust `RustService` for `NullGl` (`managed/Graphics/NullGl*.cs`).
//!
//! Owns all 7 SDL/engine hooks (`SDL_CreateWindow`, `SDL_GL_CreateContext`,
//! `SDL_GL_SetSwapInterval`, `SDL_GL_GetSwapInterval`, `SDL_GL_GetDrawableSize`,
//! `RenderInterface::ReadPixelsFromBuffer`, `CAurora::Snapshot`), the native `PrePresent`
//! snapshot participant (`NullGl.snapshot`), and the complete native `extern "C"` GL stub
//! table and runtime state (`StubRuntime`) that nwmain's GOT/IAT slots and GLEW resolve into.

use alloc::boxed::Box;
use alloc::collections::{BTreeMap, BTreeSet};
use alloc::format;
use alloc::vec;
use alloc::vec::Vec;
use core::ffi::{CStr, c_void};
use core::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr, Ordering};

use cx_core::graphics::null_gl::{
    CONTEXT_TOKEN, FRAME_PHASE_PRE_PRESENT, GL_ALREADY_SIGNALED, GL_COLOR_CLEAR_VALUE,
    GL_EXTENSIONS, GL_FRAMEBUFFER_COMPLETE, GL_INVALID_INDEX, GL_LINEAR,
    GL_MAX_TEXTURE_MAX_ANISOTROPY, GL_NEAREST_MIPMAP_LINEAR, GL_RENDERER, GL_REPEAT,
    GL_SHADING_LANGUAGE_VERSION, GL_TEXTURE_2D, GL_TEXTURE_MAG_FILTER, GL_TEXTURE_MIN_FILTER,
    GL_TEXTURE_WRAP_S, GL_TEXTURE_WRAP_T, GL_UNPACK_ALIGNMENT, GL_UNPACK_ROW_LENGTH, GL_VENDOR,
    GL_VERSION, MAX_UNITS, NameGen, SNAPSHOT_PHASE, bounds_inside, clamp_active_unit, int_query,
    is_shader_ok_pname, normalize_unpack_align, pixel_upload_bpp, unpack_src_extent,
    unpack_to_rgba8, window_flags_for_vulkan,
};

use crate::engine::engine_gen::fns::{
    AurSnapshotFn, RiReadPixelsFromBufferFn, SdlCreateWindowFn, SdlGlCreateContextFn,
    SdlGlGetDrawableSizeFn, SdlGlGetSwapIntervalFn, SdlGlSetSwapIntervalFn,
};
use crate::engine::engine_gen::{SymId, fns};
use crate::runtime::log::global_always;
use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

// ---------------------------------------------------------------------------
// Managed Callback Bridge
// ---------------------------------------------------------------------------

/// Managed decision + GOT/IAT patch callback: runs Alloy/VkBackend readiness checks,
/// patches imports, arms stub strings, and returns patched import count (`> 0` = active).
pub type DecideAndPatchCb = unsafe extern "C" fn() -> i32;

/// Managed Vulkan screen readback callback for `RenderInterface::ReadPixelsFromBuffer`.
pub type ReadPixelsVkCb = unsafe extern "C" fn(i32, i32, i32, i32, i32, *mut u8);

/// Managed Vulkan screen availability probe (`1` when `VulkanMade.ScreenNow` is non-null).
pub type HasVkScreenCb = unsafe extern "C" fn() -> u8;

/// Optional managed fallback for `SDL_Vulkan_GetDrawableSize`.
pub type DrawableSizeVkCb = unsafe extern "C" fn(isize, *mut i32, *mut i32);

/// Managed callback notifying `GuiPassVk.ForgetEngine(tex_name)` on texture upload/delete.
pub type ForgetEngineTexCb = unsafe extern "C" fn(u32);

#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct NullGlManagedCallbacks {
    pub decide_and_patch: usize,
    pub read_pixels_vk: usize,
    pub has_vk_screen: usize,
    pub drawable_size_vk: usize,
    pub forget_engine_tex: usize,
}

/// Metadata snapshot for one engine texture held by the GL stubs.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NullGlTexMeta {
    pub w: i32,
    pub h: i32,
    pub min_filter: i32,
    pub mag_filter: i32,
    pub wrap_s: i32,
    pub wrap_t: i32,
    pub byte_len: usize,
}

/// Snapshot of `NullGl` session and stub counts for `/alloy` status output.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct NullGlStatus {
    pub decided: u8,
    pub active: u8,
    pub _pad: [u8; 2],
    pub patched: i32,
    pub textures: usize,
    pub buffers: usize,
}

// ---------------------------------------------------------------------------
// Held Texture & Stub Runtime State
// ---------------------------------------------------------------------------

/// One engine texture's level 0 as RGBA8 plus the sampler parameters set on it.
#[derive(Clone, Debug)]
pub struct HeldTexture {
    pub rgba: Option<Vec<u8>>,
    pub w: i32,
    pub h: i32,
    pub min_filter: i32,
    pub mag_filter: i32,
    pub wrap_s: i32,
    pub wrap_t: i32,
}

impl Default for HeldTexture {
    fn default() -> Self {
        Self {
            rgba: None,
            w: 0,
            h: 0,
            min_filter: GL_NEAREST_MIPMAP_LINEAR,
            mag_filter: GL_LINEAR,
            wrap_s: GL_REPEAT,
            wrap_t: GL_REPEAT,
        }
    }
}

/// Live state owned by the native GL stubs between calls.
pub struct StubRuntime {
    pub name_gen: NameGen,
    pub unit: usize,
    pub bound_tex: [u32; MAX_UNITS],
    pub bound_buffers: BTreeMap<u32, u32>,
    pub host_buffers: BTreeMap<u32, Vec<u8>>,
    pub held_textures: BTreeMap<u32, HeldTexture>,
    pub unpack_align: usize,
    pub unpack_row: usize,
    pub clear_rgba: [f32; 4],
    pub said: BTreeSet<i64>,
    strings_arena: Vec<*mut [u8]>,
}

// SAFETY: `strings_arena` raw slice pointers are exclusively owned by `StubRuntime` (immutable once
// allocated and only freed on `Drop`).
unsafe impl Send for StubRuntime {}

impl Drop for StubRuntime {
    fn drop(&mut self) {
        for raw in self.strings_arena.drain(..) {
            if !raw.is_null() {
                unsafe { drop(Box::from_raw(raw)) };
            }
        }
    }
}

impl Default for StubRuntime {
    fn default() -> Self {
        Self::new()
    }
}

impl StubRuntime {
    pub fn new() -> Self {
        Self {
            name_gen: NameGen::new(),
            unit: 0,
            bound_tex: [0; MAX_UNITS],
            bound_buffers: BTreeMap::new(),
            host_buffers: BTreeMap::new(),
            held_textures: BTreeMap::new(),
            unpack_align: 4,
            unpack_row: 0,
            clear_rgba: [0.0, 0.0, 0.0, 0.0],
            said: BTreeSet::new(),
            strings_arena: Vec::new(),
        }
    }

    #[inline]
    pub fn fresh(&mut self, key: i64) -> bool {
        self.said.insert(key)
    }

    #[inline]
    pub fn next_name_with_wrap(&mut self) -> (u32, bool) {
        self.name_gen.next_with_wrap()
    }

    #[inline]
    pub fn set_clear_color(&mut self, r: f32, g: f32, b: f32, a: f32) {
        self.clear_rgba = [r, g, b, a];
    }

    #[inline]
    pub fn clear_color(&self) -> [f32; 4] {
        self.clear_rgba
    }

    #[inline]
    pub fn bind_buffer(&mut self, target: u32, name: u32) {
        self.bound_buffers.insert(target, name);
    }

    /// Resize and/or fill the host-memory backing of the buffer bound on `target`.
    ///
    /// # Safety
    /// When `data` is non-null and `size > 0`, `data` must be readable for `size` bytes.
    pub unsafe fn buffer_data(&mut self, target: u32, size: isize, data: *const c_void) {
        let Some(&name) = self.bound_buffers.get(&target) else {
            return;
        };
        if name == 0 || size <= 0 {
            return;
        }
        let sz = size as usize;
        let buf = self.host_buffers.entry(name).or_default();
        if buf.len() < sz {
            *buf = vec![0u8; sz];
        }
        if !data.is_null() {
            unsafe {
                core::ptr::copy_nonoverlapping(data.cast::<u8>(), buf.as_mut_ptr(), sz);
            }
        }
    }

    pub fn map_buffer(&mut self, target: u32, offset: isize) -> *mut c_void {
        if offset != 0 {
            return core::ptr::null_mut();
        }
        let Some(&name) = self.bound_buffers.get(&target) else {
            return core::ptr::null_mut();
        };
        match self.host_buffers.get_mut(&name) {
            Some(buf) if !buf.is_empty() => buf.as_mut_ptr().cast::<c_void>(),
            _ => core::ptr::null_mut(),
        }
    }

    pub fn delete_buffer_names(&mut self, names: &[u32]) {
        for &name in names {
            self.host_buffers.remove(&name);
        }
    }

    #[inline]
    pub fn active_texture(&mut self, tex_enum: u32) {
        if let Some(u) = clamp_active_unit(tex_enum) {
            self.unit = u;
        }
    }

    #[inline]
    pub fn bind_texture(&mut self, target: u32, name: u32) {
        if target == GL_TEXTURE_2D && self.unit < MAX_UNITS {
            self.bound_tex[self.unit] = name;
        }
    }

    #[inline]
    pub fn pixel_storei(&mut self, pname: u32, v: i32) {
        if pname == GL_UNPACK_ALIGNMENT {
            self.unpack_align = normalize_unpack_align(v);
        } else if pname == GL_UNPACK_ROW_LENGTH {
            self.unpack_row = if v > 0 { v as usize } else { 0 };
        }
    }

    pub fn tex_param(&mut self, target: u32, pname: u32, v: i32) {
        if target != GL_TEXTURE_2D || self.unit >= MAX_UNITS {
            return;
        }
        let name = self.bound_tex[self.unit];
        if name == 0 {
            return;
        }
        let t = self.held_textures.entry(name).or_default();
        match pname {
            GL_TEXTURE_MIN_FILTER => t.min_filter = v,
            GL_TEXTURE_MAG_FILTER => t.mag_filter = v,
            GL_TEXTURE_WRAP_S => t.wrap_s = v,
            GL_TEXTURE_WRAP_T => t.wrap_t = v,
            _ => {}
        }
    }

    pub fn current_bound_tex(&self) -> (u32, usize, usize) {
        let name = if self.unit < MAX_UNITS {
            self.bound_tex[self.unit]
        } else {
            0
        };
        (name, self.unpack_align, self.unpack_row)
    }

    pub fn store_tex_image(&mut self, name: u32, w: i32, h: i32, rgba: Option<Vec<u8>>) {
        if name == 0 {
            return;
        }
        let t = self.held_textures.entry(name).or_default();
        t.rgba = rgba;
        t.w = w;
        t.h = h;
    }

    pub fn update_tex_sub_image(
        &mut self,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        fmt: u32,
        ty: u32,
        src: &[u8],
    ) -> Option<u32> {
        if self.unit >= MAX_UNITS {
            return None;
        }
        let name = self.bound_tex[self.unit];
        if name == 0 {
            return None;
        }
        let bpp = pixel_upload_bpp(fmt, ty);
        if bpp == 0 {
            return None;
        }
        let align = self.unpack_align;
        let row_len = self.unpack_row;
        let t = self.held_textures.get_mut(&name)?;
        if !bounds_inside(x, w, t.w) || !bounds_inside(y, h, t.h) {
            return None;
        }
        let rgba = t.rgba.as_mut()?;
        if w > 0 && h > 0 {
            let ok = unpack_to_rgba8(
                src,
                x as usize,
                y as usize,
                w as usize,
                h as usize,
                t.w as usize,
                t.h as usize,
                fmt,
                align,
                row_len,
                rgba,
            );
            if !ok {
                return None;
            }
        }
        Some(name)
    }

    pub fn delete_texture_one(&mut self, name: u32) {
        self.held_textures.remove(&name);
        for slot in &mut self.bound_tex {
            if *slot == name {
                *slot = 0;
            }
        }
    }

    pub fn read_texture(&self, name: u32) -> Option<(NullGlTexMeta, &[u8])> {
        let t = self.held_textures.get(&name)?;
        let rgba = t.rgba.as_deref()?;
        let meta = NullGlTexMeta {
            w: t.w,
            h: t.h,
            min_filter: t.min_filter,
            mag_filter: t.mag_filter,
            wrap_s: t.wrap_s,
            wrap_t: t.wrap_t,
            byte_len: rgba.len(),
        };
        Some((meta, rgba))
    }

    fn alloc_cstr(&mut self, bytes: &[u8], suffix: &[u8]) -> *mut u8 {
        let mut v = Vec::with_capacity(bytes.len() + suffix.len() + 1);
        for &b in bytes {
            if b == 0 {
                break;
            }
            v.push(b);
        }
        v.extend_from_slice(suffix);
        v.push(0);
        let raw = Box::into_raw(v.into_boxed_slice());
        let ptr = raw.cast::<u8>();
        self.strings_arena.push(raw);
        ptr
    }
}

// ---------------------------------------------------------------------------
// Global Statics
// ---------------------------------------------------------------------------

static EMPTY_CSTR: &[u8] = b"\0";
static DEFAULT_VENDOR_CSTR: &[u8] = b"CX\0";
static DEFAULT_RENDERER_CSTR: &[u8] = b"Vulkan, no GL\0";
static VERSION_CSTR: &[u8] = b"4.6.0 CX no-GL\0";
static GLSL_CSTR: &[u8] = b"4.60\0";

static ORIG_WINDOW: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_CONTEXT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_SET_INTERVAL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_GET_INTERVAL: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_DRAWABLE: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_READ_PIXELS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ORIG_SNAPSHOT: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static CB_DECIDE_AND_PATCH: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_READ_PIXELS_VK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_HAS_VK_SCREEN: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_DRAWABLE_SIZE_VK: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static CB_FORGET_ENGINE_TEX: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

static DECIDED: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static PATCHED: AtomicI32 = AtomicI32::new(0);
static SWAP_INTERVAL: AtomicI32 = AtomicI32::new(0);
static HAS_SNAPSHOT_PATH: AtomicBool = AtomicBool::new(false);

static STR_VENDOR: AtomicPtr<u8> = AtomicPtr::new(DEFAULT_VENDOR_CSTR.as_ptr().cast_mut());
static STR_RENDERER: AtomicPtr<u8> = AtomicPtr::new(DEFAULT_RENDERER_CSTR.as_ptr().cast_mut());
static STR_VERSION: AtomicPtr<u8> = AtomicPtr::new(VERSION_CSTR.as_ptr().cast_mut());
static STR_GLSL: AtomicPtr<u8> = AtomicPtr::new(GLSL_CSTR.as_ptr().cast_mut());
static STR_EMPTY: AtomicPtr<u8> = AtomicPtr::new(EMPTY_CSTR.as_ptr().cast_mut());

static SNAPSHOT_PATH: LazyGlobal<SpinMutex<Option<Vec<u8>>>> = LazyGlobal::new();
static STUB_STATE: LazyGlobal<SpinMutex<StubRuntime>> = LazyGlobal::new();

#[inline]
fn snapshot_path() -> &'static SpinMutex<Option<Vec<u8>>> {
    SNAPSHOT_PATH.get_or_init(|| SpinMutex::new(None))
}

#[inline]
pub fn stub_state() -> &'static SpinMutex<StubRuntime> {
    STUB_STATE.get_or_init(|| SpinMutex::new(StubRuntime::new()))
}

#[inline]
fn store_cb(slot: &AtomicPtr<c_void>, addr: usize) {
    slot.store(core::ptr::with_exposed_provenance_mut(addr), Ordering::Release);
}

pub fn set_callbacks(cbs: &NullGlManagedCallbacks) {
    store_cb(&CB_DECIDE_AND_PATCH, cbs.decide_and_patch);
    store_cb(&CB_READ_PIXELS_VK, cbs.read_pixels_vk);
    store_cb(&CB_HAS_VK_SCREEN, cbs.has_vk_screen);
    store_cb(&CB_DRAWABLE_SIZE_VK, cbs.drawable_size_vk);
    store_cb(&CB_FORGET_ENGINE_TEX, cbs.forget_engine_tex);
}

#[inline]
pub fn active() -> bool {
    ACTIVE.load(Ordering::Acquire)
}

#[inline]
pub fn decided() -> bool {
    DECIDED.load(Ordering::Acquire)
}

#[inline]
pub fn swap_interval() -> i32 {
    SWAP_INTERVAL.load(Ordering::Acquire)
}

#[inline]
pub fn fresh(key: i64) -> bool {
    stub_state().lock().fresh(key)
}

pub fn status_snapshot() -> NullGlStatus {
    let (textures, buffers) = {
        let st = stub_state().lock();
        (st.held_textures.len(), st.host_buffers.len())
    };
    NullGlStatus {
        decided: u8::from(DECIDED.load(Ordering::Acquire)),
        active: u8::from(ACTIVE.load(Ordering::Acquire)),
        _pad: [0; 2],
        patched: PATCHED.load(Ordering::Acquire),
        textures,
        buffers,
    }
}

/// Arm the `glGetString` answers from the probed Vulkan vendor and device strings.
pub fn arm_strings(vendor: &[u8], device: &[u8]) {
    let (v_ptr, r_ptr) = {
        let mut st = stub_state().lock();
        let vp = if vendor.is_empty() {
            DEFAULT_VENDOR_CSTR.as_ptr().cast_mut()
        } else {
            st.alloc_cstr(vendor, b"")
        };
        let rp = if device.is_empty() {
            DEFAULT_RENDERER_CSTR.as_ptr().cast_mut()
        } else {
            st.alloc_cstr(device, b" (Vulkan, no GL)")
        };
        (vp, rp)
    };
    STR_VENDOR.store(v_ptr, Ordering::Release);
    STR_RENDERER.store(r_ptr, Ordering::Release);
    STR_VERSION.store(VERSION_CSTR.as_ptr().cast_mut(), Ordering::Release);
    STR_GLSL.store(GLSL_CSTR.as_ptr().cast_mut(), Ordering::Release);
    STR_EMPTY.store(EMPTY_CSTR.as_ptr().cast_mut(), Ordering::Release);
}

#[inline]
pub fn get_string_ptr(name: u32) -> *const u8 {
    let slot = match name {
        GL_VENDOR => &STR_VENDOR,
        GL_RENDERER => &STR_RENDERER,
        GL_VERSION => &STR_VERSION,
        GL_SHADING_LANGUAGE_VERSION => &STR_GLSL,
        GL_EXTENSIONS => &STR_EMPTY,
        _ => &STR_EMPTY,
    };
    slot.load(Ordering::Acquire).cast_const()
}

#[inline]
fn notify_forget_engine_tex(name: u32) {
    if let Some(cb) = unsafe { crate::services::read_trampoline::<ForgetEngineTexCb>(&CB_FORGET_ENGINE_TEX) } {
        unsafe { cb(name) };
    }
}

#[inline]
unsafe fn cstr_to_str<'a>(ptr: *const u8) -> &'a str {
    if ptr.is_null() {
        return "";
    }
    unsafe { CStr::from_ptr(ptr.cast()) }.to_str().unwrap_or("")
}

// ---------------------------------------------------------------------------
// 7 Native Engine/SDL Hooks & PrePresent Snapshot Participant
// ---------------------------------------------------------------------------

fn decide_once() -> bool {
    DECIDED.store(true, Ordering::Release);
    if ORIG_CONTEXT.load(Ordering::Acquire).is_null()
        || ORIG_SET_INTERVAL.load(Ordering::Acquire).is_null()
        || ORIG_GET_INTERVAL.load(Ordering::Acquire).is_null()
        || ORIG_DRAWABLE.load(Ordering::Acquire).is_null()
    {
        return false;
    }
    let Some(cb) = (unsafe { crate::services::read_trampoline::<DecideAndPatchCb>(&CB_DECIDE_AND_PATCH) }) else {
        return false;
    };
    let patched = unsafe { cb() };
    if patched > 0 {
        PATCHED.store(patched, Ordering::Release);
        true
    } else {
        false
    }
}

unsafe extern "C" fn on_create_window(
    title: *mut u8,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    flags: u32,
) -> isize {
    if !DECIDED.load(Ordering::Acquire) {
        let act = decide_once();
        ACTIVE.store(act, Ordering::Release);
    }
    let is_active = ACTIVE.load(Ordering::Acquire);
    let final_flags = if crate::services::alloy::model_compile::is_headless() {
        crate::services::alloy::model_compile::headless_window_flags(flags)
    } else {
        window_flags_for_vulkan(flags, is_active)
    };
    let window = match unsafe { crate::services::read_trampoline::<SdlCreateWindowFn>(&ORIG_WINDOW) } {
        Some(orig) => unsafe { orig(title, x, y, w, h, final_flags) },
        None => 0,
    };
    if is_active && window == 0 {
        global_always(
            "NullGl: SDL_CreateWindow refused the Vulkan window -- the client has no window to draw to",
        );
    }
    window
}

unsafe extern "C" fn on_create_context(window: isize) -> isize {
    if active() {
        return CONTEXT_TOKEN as isize;
    }
    match unsafe { crate::services::read_trampoline::<SdlGlCreateContextFn>(&ORIG_CONTEXT) } {
        Some(orig) => unsafe { orig(window) },
        None => 0,
    }
}

unsafe extern "C" fn on_set_swap_interval(interval: i32) -> i32 {
    if !active() {
        return match unsafe { crate::services::read_trampoline::<SdlGlSetSwapIntervalFn>(&ORIG_SET_INTERVAL) } {
            Some(orig) => unsafe { orig(interval) },
            None => 0,
        };
    }
    SWAP_INTERVAL.store(interval, Ordering::Release);
    0
}

unsafe extern "C" fn on_get_swap_interval() -> i32 {
    if active() {
        return SWAP_INTERVAL.load(Ordering::Acquire);
    }
    match unsafe { crate::services::read_trampoline::<SdlGlGetSwapIntervalFn>(&ORIG_GET_INTERVAL) } {
        Some(orig) => unsafe { orig() },
        None => 0,
    }
}

unsafe extern "C" fn on_get_drawable_size(window: isize, w: *mut i32, h: *mut i32) {
    if !active() {
        if let Some(orig) = unsafe { crate::services::read_trampoline::<SdlGlGetDrawableSizeFn>(&ORIG_DRAWABLE) } {
            unsafe { orig(window, w, h) };
        }
        return;
    }
    if let Some(vk) = fns::sdl_vulkan_get_drawable_size() {
        unsafe { vk(window, w, h) };
    } else if let Some(cb) = unsafe { crate::services::read_trampoline::<DrawableSizeVkCb>(&CB_DRAWABLE_SIZE_VK) } {
        unsafe { cb(window, w, h) };
    } else {
        if !w.is_null() {
            unsafe { core::ptr::write_unaligned(w, 0) };
        }
        if !h.is_null() {
            unsafe { core::ptr::write_unaligned(h, 0) };
        }
    }
}

unsafe extern "C" fn on_read_pixels(
    fb: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    format: i32,
    dst: *mut u8,
) {
    if !active() {
        if let Some(orig) =
            unsafe { crate::services::read_trampoline::<RiReadPixelsFromBufferFn>(&ORIG_READ_PIXELS) }
        {
            unsafe { orig(fb, x, y, w, h, format, dst) };
        }
        return;
    }
    if let Some(cb) = unsafe { crate::services::read_trampoline::<ReadPixelsVkCb>(&CB_READ_PIXELS_VK) } {
        unsafe { cb(x, y, w, h, format, dst) };
    }
}

unsafe extern "C" fn on_snapshot(path: *mut u8, pano: u8) {
    if !active() || pano != 0 || path.is_null() {
        if let Some(orig) = unsafe { crate::services::read_trampoline::<AurSnapshotFn>(&ORIG_SNAPSHOT) } {
            unsafe { orig(path, pano) };
        }
        return;
    }
    let bytes = unsafe { CStr::from_ptr(path.cast()).to_bytes_with_nul() };
    let mut copy = Vec::with_capacity(bytes.len());
    copy.extend_from_slice(bytes);
    {
        let mut slot = snapshot_path().lock();
        *slot = Some(copy);
    }
    HAS_SNAPSHOT_PATH.store(true, Ordering::Release);
}

unsafe extern "C" fn on_frame_take_snapshot(_ctx: usize) {
    if !HAS_SNAPSHOT_PATH.load(Ordering::Acquire) {
        return;
    }
    let ready = match unsafe { crate::services::read_trampoline::<HasVkScreenCb>(&CB_HAS_VK_SCREEN) } {
        Some(cb) => (unsafe { cb() }) != 0,
        None => false,
    };
    if !ready {
        return;
    }
    let taken = {
        let mut slot = snapshot_path().lock();
        let p = slot.take();
        HAS_SNAPSHOT_PATH.store(false, Ordering::Release);
        p
    };
    if let Some(mut path) = taken
        && let Some(orig) = unsafe { crate::services::read_trampoline::<AurSnapshotFn>(&ORIG_SNAPSHOT) }
    {
        unsafe { orig(path.as_mut_ptr(), 0) };
    }
}

// ---------------------------------------------------------------------------
// Native `extern "C"` GL Stub Entry Points (Linux System V & Win64 ABI)
// ---------------------------------------------------------------------------

pub unsafe extern "C" fn stub_noop() -> isize {
    0
}

pub unsafe extern "C" fn stub_get_string(name: u32) -> *const u8 {
    let ptr = get_string_ptr(name);
    if fresh((1i64 << 32) | (name as i64)) {
        let text = unsafe { cstr_to_str(ptr) };
        global_always(&format!("NullGl: glGetString(0x{name:x}) answered '{text}'"));
    }
    ptr
}

pub unsafe extern "C" fn stub_get_stringi(_name: u32, _index: u32) -> *const u8 {
    STR_EMPTY.load(Ordering::Acquire).cast_const()
}

pub unsafe extern "C" fn stub_get_integerv(pname: u32, v: *mut i32) {
    if v.is_null() {
        return;
    }
    let a = int_query(pname);
    unsafe { core::ptr::write_unaligned(v, a) };
    if fresh((2i64 << 32) | (pname as i64)) {
        global_always(&format!("NullGl: glGetIntegerv(0x{pname:x}) answered {a}"));
    }
}

pub unsafe extern "C" fn stub_get_floatv(pname: u32, v: *mut f32) {
    if v.is_null() {
        return;
    }
    let first = if pname == GL_COLOR_CLEAR_VALUE {
        let c = stub_state().lock().clear_color();
        unsafe {
            core::ptr::write_unaligned(v, c[0]);
            core::ptr::write_unaligned(v.add(1), c[1]);
            core::ptr::write_unaligned(v.add(2), c[2]);
            core::ptr::write_unaligned(v.add(3), c[3]);
        }
        c[0]
    } else {
        let a = if pname == GL_MAX_TEXTURE_MAX_ANISOTROPY {
            16.0f32
        } else {
            int_query(pname) as f32
        };
        unsafe { core::ptr::write_unaligned(v, a) };
        a
    };
    if fresh((3i64 << 32) | (pname as i64)) {
        global_always(&format!("NullGl: glGetFloatv(0x{pname:x}) answered {first}"));
    }
}

pub unsafe extern "C" fn stub_get_booleanv(_pname: u32, v: *mut u8) {
    if !v.is_null() {
        unsafe { *v = 0 };
    }
}

pub unsafe extern "C" fn stub_clear_color(r: f32, g: f32, b: f32, a: f32) {
    stub_state().lock().set_clear_color(r, g, b, a);
}

fn issue_one_name() -> u32 {
    let (n, wrapped) = stub_state().lock().next_name_with_wrap();
    if wrapped && fresh(4i64 << 32) {
        global_always("NullGl: the stubs' GL names reached VkTextures' range -- names wrap to 1");
    }
    n
}

pub unsafe extern "C" fn stub_gen_names(n: i32, names: *mut u32) {
    if names.is_null() || n <= 0 {
        return;
    }
    let mut wrapped_any = false;
    {
        let mut st = stub_state().lock();
        for i in 0..(n as usize) {
            let (id, wrapped) = st.next_name_with_wrap();
            if wrapped {
                wrapped_any = true;
            }
            unsafe { core::ptr::write_unaligned(names.add(i), id) };
        }
    }
    if wrapped_any && fresh(4i64 << 32) {
        global_always("NullGl: the stubs' GL names reached VkTextures' range -- names wrap to 1");
    }
}

pub unsafe extern "C" fn stub_new_object() -> u32 {
    issue_one_name()
}

pub unsafe extern "C" fn stub_new_shader(_ty: u32) -> u32 {
    issue_one_name()
}

pub unsafe extern "C" fn stub_get_shaderiv(_obj: u32, pname: u32, v: *mut i32) {
    if !v.is_null() {
        unsafe { core::ptr::write_unaligned(v, i32::from(is_shader_ok_pname(pname))) };
    }
}

pub unsafe extern "C" fn stub_get_info_log(
    _obj: u32,
    max: i32,
    len: *mut i32,
    log: *mut u8,
) {
    if !len.is_null() {
        unsafe { core::ptr::write_unaligned(len, 0) };
    }
    if !log.is_null() && max > 0 {
        unsafe { *log = 0 };
    }
}

pub unsafe extern "C" fn stub_get_location(_program: u32, _name: *const u8) -> i32 {
    -1
}

pub unsafe extern "C" fn stub_get_block_index(_program: u32, _name: *const u8) -> u32 {
    GL_INVALID_INDEX
}

pub unsafe extern "C" fn stub_framebuffer_status(_target: u32) -> u32 {
    GL_FRAMEBUFFER_COMPLETE
}

pub unsafe extern "C" fn stub_fence_sync(_condition: u32, _flags: u32) -> isize {
    1
}

pub unsafe extern "C" fn stub_client_wait_sync(_sync: isize, _flags: u32, _timeout: u64) -> u32 {
    GL_ALREADY_SIGNALED
}

pub unsafe extern "C" fn stub_true() -> u8 {
    1
}

pub unsafe extern "C" fn stub_bind_buffer(target: u32, name: u32) {
    stub_state().lock().bind_buffer(target, name);
}

pub unsafe extern "C" fn stub_buffer_data(
    target: u32,
    size: isize,
    data: *const c_void,
    _usage: u32,
) {
    unsafe { stub_state().lock().buffer_data(target, size, data) };
}

fn map_buffer_logged(target: u32, offset: isize) -> *mut c_void {
    let p = stub_state().lock().map_buffer(target, offset);
    if fresh((5i64 << 32) | (target as i64)) {
        if p.is_null() {
            global_always(&format!(
                "NullGl: glMapBuffer on target 0x{target:x} with no buffer data, or a range past its start -- answered null"
            ));
        } else {
            global_always(&format!(
                "NullGl: glMapBuffer on target 0x{target:x} answered host memory"
            ));
        }
    }
    p
}

pub unsafe extern "C" fn stub_map_buffer(target: u32, _access: u32) -> *mut c_void {
    map_buffer_logged(target, 0)
}

pub unsafe extern "C" fn stub_map_buffer_range(
    target: u32,
    offset: isize,
    _length: isize,
    _access: u32,
) -> *mut c_void {
    map_buffer_logged(target, offset)
}

pub unsafe extern "C" fn stub_delete_buffers(n: i32, names: *const u32) {
    if names.is_null() || n <= 0 {
        return;
    }
    let mut st = stub_state().lock();
    for i in 0..(n as usize) {
        let name = unsafe { core::ptr::read_unaligned(names.add(i)) };
        st.host_buffers.remove(&name);
    }
}

pub unsafe extern "C" fn stub_active_texture(unit: u32) {
    stub_state().lock().active_texture(unit);
}

pub unsafe extern "C" fn stub_bind_texture(target: u32, name: u32) {
    stub_state().lock().bind_texture(target, name);
}

pub unsafe extern "C" fn stub_pixel_storei(pname: u32, v: i32) {
    stub_state().lock().pixel_storei(pname, v);
}

pub unsafe extern "C" fn stub_tex_parameteri(target: u32, pname: u32, v: i32) {
    stub_state().lock().tex_param(target, pname, v);
}

pub unsafe extern "C" fn stub_tex_parameterf(target: u32, pname: u32, v: f32) {
    stub_state().lock().tex_param(target, pname, v as i32);
}

pub unsafe extern "C" fn stub_tex_parameteriv(target: u32, pname: u32, v: *const i32) {
    if !v.is_null() {
        let val = unsafe { core::ptr::read_unaligned(v) };
        stub_state().lock().tex_param(target, pname, val);
    }
}

#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn stub_tex_image_2d(
    target: u32,
    level: i32,
    _ifmt: i32,
    w: i32,
    h: i32,
    _border: i32,
    fmt: u32,
    ty: u32,
    data: *const u8,
) {
    if target != GL_TEXTURE_2D || level != 0 {
        return;
    }
    let (name, align, row_len) = stub_state().lock().current_bound_tex();
    if name == 0 {
        return;
    }
    let bpp = pixel_upload_bpp(fmt, ty);
    if bpp == 0 || w <= 0 || h <= 0 {
        if fresh((6i64 << 32) | ((fmt as i64) << 16) | ((ty as i64) & 0xFFFF)) {
            global_always(&format!(
                "NullGl: glTexImage2D format 0x{fmt:x} type 0x{ty:x} is not kept -- a texture uploaded so draws nothing on Vulkan"
            ));
        }
        stub_state().lock().store_tex_image(name, w, h, None);
        notify_forget_engine_tex(name);
        return;
    }
    let wu = w as usize;
    let hu = h as usize;
    let Some(total_rgba) = wu.checked_mul(hu).and_then(|n| n.checked_mul(4)) else {
        stub_state().lock().store_tex_image(name, w, h, None);
        notify_forget_engine_tex(name);
        return;
    };
    let mut px = vec![0u8; total_rgba];
    if !data.is_null()
        && let Some(ext) = unpack_src_extent(wu, hu, bpp, align, row_len)
    {
        let src = unsafe { core::slice::from_raw_parts(data, ext) };
        let _ = unpack_to_rgba8(src, 0, 0, wu, hu, wu, hu, fmt, align, row_len, &mut px);
    }
    stub_state().lock().store_tex_image(name, w, h, Some(px));
    notify_forget_engine_tex(name);
}

#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn stub_tex_sub_image_2d(
    target: u32,
    level: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    fmt: u32,
    ty: u32,
    data: *const u8,
) {
    if target != GL_TEXTURE_2D || level != 0 || data.is_null() {
        return;
    }
    let bpp = pixel_upload_bpp(fmt, ty);
    if bpp == 0 {
        return;
    }
    let updated_name = {
        let mut st = stub_state().lock();
        let (name, align, row_len) = st.current_bound_tex();
        let ok_bounds = if name != 0 {
            st.held_textures.get(&name).is_some_and(|t| {
                t.rgba.is_some() && bounds_inside(x, w, t.w) && bounds_inside(y, h, t.h)
            })
        } else {
            false
        };
        if !ok_bounds {
            None
        } else if w == 0 || h == 0 {
            Some(name)
        } else {
            match unpack_src_extent(w as usize, h as usize, bpp, align, row_len) {
                Some(ext) => {
                    let src = unsafe { core::slice::from_raw_parts(data, ext) };
                    st.update_tex_sub_image(x, y, w, h, fmt, ty, src)
                }
                None => None,
            }
        }
    };
    if let Some(name) = updated_name {
        notify_forget_engine_tex(name);
    }
}

pub unsafe extern "C" fn stub_delete_textures(n: i32, names: *const u32) {
    if names.is_null() || n <= 0 {
        return;
    }
    for i in 0..(n as usize) {
        let name = unsafe { core::ptr::read_unaligned(names.add(i)) };
        stub_state().lock().delete_texture_one(name);
        notify_forget_engine_tex(name);
    }
}

pub unsafe extern "C" fn stub_query_version(
    _dpy: isize,
    major: *mut i32,
    minor: *mut i32,
) -> i32 {
    if !major.is_null() {
        unsafe { core::ptr::write_unaligned(major, 1) };
    }
    if !minor.is_null() {
        unsafe { core::ptr::write_unaligned(minor, 4) };
    }
    1
}

pub unsafe extern "C" fn stub_client_string(_dpy: isize, _name: i32) -> *const u8 {
    STR_EMPTY.load(Ordering::Acquire).cast_const()
}

pub unsafe extern "C" fn stub_get_proc(name: *const u8) -> isize {
    if name.is_null() {
        return 0;
    }
    let bytes = unsafe { CStr::from_ptr(name.cast()).to_bytes() };
    lookup_proc(bytes) as isize
}

/// Canonical native stub addresses cached once per process so repeated lookups of the same stub
/// or alias always return the exact same address (including under Miri's fn-item randomization).
struct StubProcAddrs {
    get_string: usize,
    get_stringi: usize,
    get_integerv: usize,
    get_floatv: usize,
    get_booleanv: usize,
    clear_color: usize,
    new_shader: usize,
    new_object: usize,
    get_shaderiv: usize,
    get_info_log: usize,
    get_location: usize,
    get_block_index: usize,
    framebuffer_status: usize,
    fence_sync: usize,
    client_wait_sync: usize,
    ret_true: usize,
    bind_buffer: usize,
    buffer_data: usize,
    map_buffer: usize,
    map_buffer_range: usize,
    delete_buffers: usize,
    active_texture: usize,
    bind_texture: usize,
    pixel_storei: usize,
    tex_parameteri: usize,
    tex_parameterf: usize,
    tex_parameteriv: usize,
    tex_image_2d: usize,
    tex_sub_image_2d: usize,
    delete_textures: usize,
    query_version: usize,
    client_string: usize,
    get_proc: usize,
    gen_names: usize,
    noop: usize,
}

static PROC_ADDRS: LazyGlobal<StubProcAddrs> = LazyGlobal::new();

fn proc_addrs() -> &'static StubProcAddrs {
    PROC_ADDRS.get_or_init(|| StubProcAddrs {
        get_string: stub_get_string as *const () as usize,
        get_stringi: stub_get_stringi as *const () as usize,
        get_integerv: stub_get_integerv as *const () as usize,
        get_floatv: stub_get_floatv as *const () as usize,
        get_booleanv: stub_get_booleanv as *const () as usize,
        clear_color: stub_clear_color as *const () as usize,
        new_shader: stub_new_shader as *const () as usize,
        new_object: stub_new_object as *const () as usize,
        get_shaderiv: stub_get_shaderiv as *const () as usize,
        get_info_log: stub_get_info_log as *const () as usize,
        get_location: stub_get_location as *const () as usize,
        get_block_index: stub_get_block_index as *const () as usize,
        framebuffer_status: stub_framebuffer_status as *const () as usize,
        fence_sync: stub_fence_sync as *const () as usize,
        client_wait_sync: stub_client_wait_sync as *const () as usize,
        ret_true: stub_true as *const () as usize,
        bind_buffer: stub_bind_buffer as *const () as usize,
        buffer_data: stub_buffer_data as *const () as usize,
        map_buffer: stub_map_buffer as *const () as usize,
        map_buffer_range: stub_map_buffer_range as *const () as usize,
        delete_buffers: stub_delete_buffers as *const () as usize,
        active_texture: stub_active_texture as *const () as usize,
        bind_texture: stub_bind_texture as *const () as usize,
        pixel_storei: stub_pixel_storei as *const () as usize,
        tex_parameteri: stub_tex_parameteri as *const () as usize,
        tex_parameterf: stub_tex_parameterf as *const () as usize,
        tex_parameteriv: stub_tex_parameteriv as *const () as usize,
        tex_image_2d: stub_tex_image_2d as *const () as usize,
        tex_sub_image_2d: stub_tex_sub_image_2d as *const () as usize,
        delete_textures: stub_delete_textures as *const () as usize,
        query_version: stub_query_version as *const () as usize,
        client_string: stub_client_string as *const () as usize,
        get_proc: stub_get_proc as *const () as usize,
        gen_names: stub_gen_names as *const () as usize,
        noop: stub_noop as *const () as usize,
    })
}

/// Resolve one GL/GLX/WGL entry name to its canonical native Rust stub function address (never zero).
pub fn lookup_proc(name: &[u8]) -> usize {
    let a = proc_addrs();
    match name {
        b"glGetString" => a.get_string,
        b"glGetStringi" => a.get_stringi,
        b"glGetIntegerv" => a.get_integerv,
        b"glGetFloatv" => a.get_floatv,
        b"glGetBooleanv" => a.get_booleanv,
        b"glClearColor" => a.clear_color,
        b"glCreateShader" => a.new_shader,
        b"glCreateProgram" => a.new_object,
        b"glGetShaderiv" | b"glGetProgramiv" => a.get_shaderiv,
        b"glGetShaderInfoLog" | b"glGetProgramInfoLog" => a.get_info_log,
        b"glGetUniformLocation" | b"glGetAttribLocation" => a.get_location,
        b"glGetUniformBlockIndex" => a.get_block_index,
        b"glCheckFramebufferStatus" => a.framebuffer_status,
        b"glFenceSync" => a.fence_sync,
        b"glClientWaitSync" => a.client_wait_sync,
        b"glUnmapBuffer" => a.ret_true,
        b"glBindBuffer" => a.bind_buffer,
        b"glBufferData" => a.buffer_data,
        b"glMapBuffer" => a.map_buffer,
        b"glMapBufferRange" => a.map_buffer_range,
        b"glDeleteBuffers" => a.delete_buffers,
        b"glActiveTexture" => a.active_texture,
        b"glBindTexture" => a.bind_texture,
        b"glPixelStorei" => a.pixel_storei,
        b"glTexParameteri" => a.tex_parameteri,
        b"glTexParameterf" => a.tex_parameterf,
        b"glTexParameteriv" => a.tex_parameteriv,
        b"glTexImage2D" => a.tex_image_2d,
        b"glTexSubImage2D" => a.tex_sub_image_2d,
        b"glDeleteTextures" => a.delete_textures,
        b"glXQueryVersion" => a.query_version,
        b"glXGetClientString" => a.client_string,
        b"glXGetProcAddressARB" | b"glXGetProcAddress" | b"wglGetProcAddress" => a.get_proc,
        b"glGenTextures"
        | b"glGenBuffers"
        | b"glGenVertexArrays"
        | b"glGenFramebuffers"
        | b"glGenRenderbuffers"
        | b"glGenQueries"
        | b"glGenSamplers"
        | b"glGenProgramPipelines" => a.gen_names,
        _ => a.noop,
    }
}

// ---------------------------------------------------------------------------
// RustService Implementation
// ---------------------------------------------------------------------------

pub struct NullGlRustService;

impl RustService for NullGlRustService {
    fn name(&self) -> &'static str {
        "NullGl"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        // Warm SdlVulkanGetDrawableSize so OnGetDrawableSize resolves without a cold lookup.
        let _ = ctx.symbols.resolve(ctx.builds, SymId::SdlVulkanGetDrawableSize);

        let w_orig = unsafe { ctx.hooks.install_sdl_create_window(on_create_window) };
        let c_orig = unsafe { ctx.hooks.install_sdl_gl_create_context(on_create_context) };
        let si_orig = unsafe { ctx.hooks.install_sdl_gl_set_swap_interval(on_set_swap_interval) };
        let gi_orig = unsafe { ctx.hooks.install_sdl_gl_get_swap_interval(on_get_swap_interval) };
        let dr_orig = unsafe { ctx.hooks.install_sdl_gl_get_drawable_size(on_get_drawable_size) };
        let rp_orig = unsafe { ctx.hooks.install_ri_read_pixels_from_buffer(on_read_pixels) };
        let sn_orig = unsafe { ctx.hooks.install_aur_snapshot(on_snapshot) };

        crate::services::store_opt_fn(&ORIG_WINDOW, w_orig);
        crate::services::store_opt_fn(&ORIG_CONTEXT, c_orig);
        crate::services::store_opt_fn(&ORIG_SET_INTERVAL, si_orig);
        crate::services::store_opt_fn(&ORIG_GET_INTERVAL, gi_orig);
        crate::services::store_opt_fn(&ORIG_DRAWABLE, dr_orig);
        crate::services::store_opt_fn(&ORIG_READ_PIXELS, rp_orig);
        crate::services::store_opt_fn(&ORIG_SNAPSHOT, sn_orig);

        let _ = ctx.frames.register_native(
            FRAME_PHASE_PRE_PRESENT,
            SNAPSHOT_PHASE,
            on_frame_take_snapshot,
            0,
            "NullGl.snapshot",
        );

        if w_orig.is_none()
            || c_orig.is_none()
            || si_orig.is_none()
            || gi_orig.is_none()
            || dr_orig.is_none()
        {
            ctx.log.always(
                "NullGl: SDL_CreateWindow / SDL_GL_CreateContext / the swap-interval or drawable calls did not hook -- a Vulkan session keeps the engine's GL context",
            );
        }
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Unit Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::graphics::null_gl::{
        GL_RGB, GL_RGBA, GL_TEXTURE0, GL_UNSIGNED_BYTE, SDL_WINDOW_OPENGL, SDL_WINDOW_VULKAN,
    };

    #[test]
    fn stub_runtime_buffers_textures_and_params_roundtrip() {
        let mut st = StubRuntime::new();
        assert_eq!(st.next_name_with_wrap(), (1, false));
        assert_eq!(st.next_name_with_wrap(), (2, false));

        st.set_clear_color(0.1, 0.2, 0.3, 1.0);
        assert_eq!(st.clear_color(), [0.1, 0.2, 0.3, 1.0]);

        // Host buffers
        st.bind_buffer(0x8892, 1);
        let payload = [10u8, 20, 30, 40];
        unsafe { st.buffer_data(0x8892, 4, payload.as_ptr().cast()) };
        let mapped = st.map_buffer(0x8892, 0);
        assert!(!mapped.is_null());
        assert_eq!(unsafe { core::slice::from_raw_parts(mapped.cast::<u8>(), 4) }, &payload);
        assert!(st.map_buffer(0x8892, 1).is_null());
        st.delete_buffer_names(&[1]);
        assert!(st.map_buffer(0x8892, 0).is_null());

        // Held textures
        st.active_texture(GL_TEXTURE0 + 2);
        st.bind_texture(GL_TEXTURE_2D, 7);
        st.tex_param(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        st.tex_param(GL_TEXTURE_2D, GL_TEXTURE_WRAP_S, 0x812F);
        st.pixel_storei(GL_UNPACK_ALIGNMENT, 4);
        st.pixel_storei(GL_UNPACK_ROW_LENGTH, 0);

        let rgb = [1u8, 2, 3, 4, 5, 6, 0xEE, 0xEE, 7, 8, 9, 10, 11, 12, 0xEE, 0xEE];
        let mut px = vec![0u8; 16];
        assert!(unpack_to_rgba8(&rgb, 0, 0, 2, 2, 2, 2, GL_RGB, 4, 0, &mut px));
        st.store_tex_image(7, 2, 2, Some(px));

        let sub = [99u8, 88, 77, 66];
        assert_eq!(st.update_tex_sub_image(1, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, &sub), Some(7));
        let (meta, bytes) = st.read_texture(7).expect("held texture");
        assert_eq!((meta.w, meta.h, meta.min_filter, meta.wrap_s), (2, 2, GL_LINEAR, 0x812F));
        assert_eq!(&bytes[4..8], &[99, 88, 77, 66]);

        st.delete_texture_one(7);
        assert!(st.read_texture(7).is_none());
        assert_eq!(st.bound_tex[2], 0);
    }

    #[test]
    fn proc_table_identities_and_hooks_lifecycle() {
        assert_ne!(lookup_proc(b"glGetString"), 0);
        assert_ne!(lookup_proc(b"glNoSuchEntry"), 0);
        assert_ne!(lookup_proc(b"glGetString"), lookup_proc(b"glNoSuchEntry"));
        // Canonical proc identity must hold across repeated lookups even under Miri's fn-item randomization.
        for _ in 0..16 {
            assert_eq!(lookup_proc(b"glNoSuchEntry"), lookup_proc(b"glAnotherUnknown"));
            assert_eq!(lookup_proc(b"wglGetProcAddress"), lookup_proc(b"glXGetProcAddressARB"));
            assert_eq!(lookup_proc(b"glGenTextures"), lookup_proc(b"glGenBuffers"));
        }

        // Exercise hook trampolines in a single serialized test.
        static SEEN_FLAGS: AtomicI32 = AtomicI32::new(0);
        static SNAP_SEEN: AtomicBool = AtomicBool::new(false);

        unsafe extern "C" fn fake_win(_: *mut u8, _: i32, _: i32, _: i32, _: i32, flags: u32) -> isize {
            SEEN_FLAGS.store(flags as i32, Ordering::Release);
            0x1234
        }
        unsafe extern "C" fn fake_ctx(_: isize) -> isize { 0x5678 }
        unsafe extern "C" fn fake_set_int(v: i32) -> i32 { v }
        unsafe extern "C" fn fake_get_int() -> i32 { 1 }
        unsafe extern "C" fn fake_draw(_: isize, w: *mut i32, h: *mut i32) {
            unsafe { *w = 800; *h = 600; }
        }
        unsafe extern "C" fn fake_snap(_: *mut u8, _: u8) {
            SNAP_SEEN.store(true, Ordering::Release);
        }
        unsafe extern "C" fn fake_decide() -> i32 { 42 }
        unsafe extern "C" fn fake_has_screen() -> u8 { 1 }

        DECIDED.store(false, Ordering::Release);
        ACTIVE.store(false, Ordering::Release);
        PATCHED.store(0, Ordering::Release);
        SWAP_INTERVAL.store(0, Ordering::Release);
        HAS_SNAPSHOT_PATH.store(false, Ordering::Release);
        SNAP_SEEN.store(false, Ordering::Release);

        crate::services::store_opt_fn(&ORIG_WINDOW, Some(fake_win as SdlCreateWindowFn));
        crate::services::store_opt_fn(&ORIG_CONTEXT, Some(fake_ctx as SdlGlCreateContextFn));
        crate::services::store_opt_fn(&ORIG_SET_INTERVAL, Some(fake_set_int as SdlGlSetSwapIntervalFn));
        crate::services::store_opt_fn(&ORIG_GET_INTERVAL, Some(fake_get_int as SdlGlGetSwapIntervalFn));
        crate::services::store_opt_fn(&ORIG_DRAWABLE, Some(fake_draw as SdlGlGetDrawableSizeFn));
        crate::services::store_opt_fn(&ORIG_SNAPSHOT, Some(fake_snap as AurSnapshotFn));
        set_callbacks(&NullGlManagedCallbacks {
            decide_and_patch: fake_decide as *const () as usize,
            has_vk_screen: fake_has_screen as *const () as usize,
            ..NullGlManagedCallbacks::default()
        });

        let win = unsafe { on_create_window(core::ptr::null_mut(), 0, 0, 640, 480, SDL_WINDOW_OPENGL) };
        assert_eq!(win, 0x1234);
        assert!(active());
        assert_eq!(SEEN_FLAGS.load(Ordering::Acquire) as u32, SDL_WINDOW_VULKAN);
        assert_eq!(unsafe { on_create_context(win) }, CONTEXT_TOKEN as isize);
        assert_eq!(unsafe { on_set_swap_interval(-1) }, 0);
        assert_eq!(unsafe { on_get_swap_interval() }, -1);

        let mut path = *b"/tmp/shot.tga\0";
        unsafe { on_snapshot(path.as_mut_ptr(), 0) };
        assert!(!SNAP_SEEN.load(Ordering::Acquire));
        unsafe { on_frame_take_snapshot(0) };
        assert!(SNAP_SEEN.load(Ordering::Acquire));

        // Reset globals cleanly after test.
        DECIDED.store(false, Ordering::Release);
        ACTIVE.store(false, Ordering::Release);
        PATCHED.store(0, Ordering::Release);
        SWAP_INTERVAL.store(0, Ordering::Release);
        ORIG_WINDOW.store(core::ptr::null_mut(), Ordering::Release);
        ORIG_CONTEXT.store(core::ptr::null_mut(), Ordering::Release);
        ORIG_SET_INTERVAL.store(core::ptr::null_mut(), Ordering::Release);
        ORIG_GET_INTERVAL.store(core::ptr::null_mut(), Ordering::Release);
        ORIG_DRAWABLE.store(core::ptr::null_mut(), Ordering::Release);
        ORIG_SNAPSHOT.store(core::ptr::null_mut(), Ordering::Release);
        set_callbacks(&NullGlManagedCallbacks::default());
    }
}
