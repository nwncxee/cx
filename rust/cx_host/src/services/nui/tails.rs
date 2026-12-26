//! Pure-Rust host services for the remaining NUI hooks and state:
//! - `KiwiOptimizeHook` (`SymId::KiwiOptimize`, 1 hook via `native/cxthunk.c`)
//! - `NuiItemIcons` (`SymId::ExoResManGet` Linux Itanium + Win64, `SymId::NkLoadImg`, 3 hooks)
//! - `NuiModelVfx` sound muting (`SymId::ExoSoundPlay3DOneShot`, `SymId::ExoSoundSourcePlay`, 2 hooks)
//! - `HeldPicks` policy store (`cx_core::nui::tails::HeldPickStore`)

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicIsize, AtomicPtr, AtomicU64, Ordering};

use cx_core::nui::card_fetch::CardFetchState;
use cx_core::nui::tails::{
    HeldPickStore, ITEM_REF_LEN, matches_resref_16,
};

use crate::engine::abi::VectorArg;
use crate::platform::clock;
use crate::engine::engine_gen::fns::{
    ExoSoundPlay3DOneShotFn, ExoSoundSourcePlayFn, NkLoadImgFn, data_block_from_base64,
};
use crate::engine::engine_gen::SymId;
use crate::runtime::service::HostContext;
use crate::services::{read_trampoline, store_opt_fn, store_trampoline};
use crate::platform::sync::{LazyGlobal, SpinMutex};

/// `ResTypes.Tga` (`3`).
const RES_TYPE_TGA: u16 = 3;

// ---------------------------------------------------------------------------
// 1. KiwiOptimizeHook (1 hook: SymId::KiwiOptimize)
// ---------------------------------------------------------------------------

static KIWI_OPT_TRIED: AtomicBool = AtomicBool::new(false);
static KIWI_OPT_ORIG: AtomicIsize = AtomicIsize::new(0);

/// Install `native/cxthunk.c`'s `cx_optimize_thunk` on `SymId::KiwiOptimize` once, returning
/// the trampoline address (or `0` on failure). Subsequent calls return the cached trampoline.
pub fn kiwi_optimize_add(ctx: &mut HostContext<'_>, thunk: isize) -> isize {
    if KIWI_OPT_TRIED.swap(true, Ordering::AcqRel) {
        return KIWI_OPT_ORIG.load(Ordering::Acquire);
    }
    if thunk == 0 {
        return 0;
    }
    let orig = ctx.hooks.install_sym(SymId::KiwiOptimize, thunk);
    let ok = if orig > 0 { orig } else { 0 };
    KIWI_OPT_ORIG.store(ok, Ordering::Release);
    ok
}

// ---------------------------------------------------------------------------
// 2. NuiItemIcons (SymId::ExoResManGet Linux/Win + SymId::NkLoadImg)
// ---------------------------------------------------------------------------

/// Managed callback invoked when `nk_loadimg` receives an `@`-prefixed resref.
/// Returns `0` = passthrough, `1` = `@item:`/`@look:` prepared, `2` = `@model:` prepared.
pub type ItemIconPrepareCb = unsafe extern "C" fn(resref: *mut u8, out_type: *mut u16) -> u8;

/// Managed callback invoked after `nk_loadimg` finishes loading a `@model:` image.
pub type ModelLoadedCb = unsafe extern "C" fn(resref: *mut u8, ret: isize);

#[cfg(not(target_os = "windows"))]
type ExoResManGetFn =
    unsafe extern "C" fn(ret: isize, self_ptr: isize, resref: *mut u8, res_type: u16) -> isize;

#[cfg(target_os = "windows")]
type ExoResManGetFn =
    unsafe extern "C" fn(self_ptr: isize, ret: isize, resref: *mut u8, res_type: u16) -> isize;

static ITEM_ICONS_READY: AtomicBool = AtomicBool::new(false);
static NK_LOAD_IMG_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static EXO_RESMAN_GET_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static PREPARE_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static MODEL_LOADED_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

struct PendingIconState {
    resref: [u8; ITEM_REF_LEN + 1],
    b64: Vec<u8>,
}

impl PendingIconState {
    const fn new() -> Self {
        Self {
            resref: [0u8; ITEM_REF_LEN + 1],
            b64: Vec::new(),
        }
    }
}

static PENDING_ICON: LazyGlobal<SpinMutex<PendingIconState>> = LazyGlobal::new();

#[inline]
fn pending_icon() -> &'static SpinMutex<PendingIconState> {
    PENDING_ICON.get_or_init(|| SpinMutex::new(PendingIconState::new()))
}

/// Install `CExoResMan::Get` (platform-specific sret ABI) and `nk_loadimg` hooks.
pub fn item_icons_init(
    ctx: &mut HostContext<'_>,
    prepare_cb: Option<ItemIconPrepareCb>,
    model_loaded_cb: Option<ModelLoadedCb>,
) -> bool {
    let _ = pending_icon();
    store_opt_fn(&PREPARE_CB, prepare_cb);
    store_opt_fn(&MODEL_LOADED_CB, model_loaded_cb);

    #[cfg(target_os = "windows")]
    let get_handler = on_exo_resman_get_win64 as *const () as usize as isize;
    #[cfg(not(target_os = "windows"))]
    let get_handler = on_exo_resman_get_itanium as *const () as usize as isize;

    let get_orig = ctx.hooks.install_sym(SymId::ExoResManGet, get_handler);
    let load_orig = ctx.hooks.install_sym(
        SymId::NkLoadImg,
        on_nk_load_img as *const () as usize as isize,
    );
    let ok_get = store_trampoline(&EXO_RESMAN_GET_ORIG, get_orig);
    let ok_load = store_trampoline(&NK_LOAD_IMG_ORIG, load_orig);
    let ready = ok_get && ok_load;
    ITEM_ICONS_READY.store(ready, Ordering::Release);
    ready
}

/// Set the pending synthetic resref (zero-padded to 16+1 bytes) and optional base64 TGA payload.
/// Stores a trailing NUL byte after non-empty payloads so `build_borrowed_std_string` satisfies
/// C++11 `std::string`'s `data[size] == '\0'` invariant.
pub fn item_icons_set_pending(resref: &[u8], b64: &[u8]) {
    let mut g = pending_icon().lock();
    g.resref = [0u8; ITEM_REF_LEN + 1];
    let n = resref.len().min(ITEM_REF_LEN);
    g.resref[..n].copy_from_slice(&resref[..n]);
    g.b64.clear();
    if !b64.is_empty() {
        g.b64.reserve(b64.len() + 1);
        g.b64.extend_from_slice(b64);
        g.b64.push(0u8);
    }
}

/// Clear the pending base64 payload.
pub fn item_icons_clear_pending() {
    pending_icon().lock().b64.clear();
}

/// Build a borrowed `std::string` header pointing at `(data, len)` for `DataBlock::FromBase64`.
/// `data` must be NUL-terminated at `data[len] == 0` (C++11 `std::string` invariant).
///
/// - libstdc++ (Linux): `[0] = ptr`, `[1] = size`
/// - MSVC (Windows): `[0] = ptr`, `[2] = size`, `[3] = max(size, 16)` (forces heap/pointer mode)
#[inline]
pub fn build_borrowed_std_string(buf: &mut [u64; 4], data: *const u8, len: usize, is_msvc: bool) {
    *buf = [0u64; 4];
    buf[0] = data as usize as u64;
    if is_msvc {
        buf[2] = len as u64;
        buf[3] = (len as u64).max(16);
    } else {
        buf[1] = len as u64;
    }
}

/// Check if `(resref, res_type)` matches the in-flight synthetic TGA, cloning its NUL-terminated
/// base64 payload if so.
fn take_matching_b64(resref: *mut u8, res_type: u16) -> Option<Vec<u8>> {
    if res_type != RES_TYPE_TGA || resref.is_null() {
        return None;
    }
    let g = pending_icon().lock();
    if g.b64.is_empty() {
        return None;
    }
    let incoming = unsafe { core::slice::from_raw_parts(resref, ITEM_REF_LEN) };
    if !matches_resref_16(incoming, &g.resref[..ITEM_REF_LEN]) {
        return None;
    }
    Some(g.b64.clone())
}

/// Construct `shared_ptr<DataBlock>` in `ret` via the engine's `DataBlock::FromBase64`.
/// `b64` must include a trailing NUL terminator byte (`b64[b64.len() - 1] == 0`).
unsafe fn answer_from_base64(ret: isize, b64: &[u8]) -> isize {
    let Some(from_b64) = data_block_from_base64() else {
        return ret;
    };
    if b64.is_empty() {
        return ret;
    }
    let len = b64.len() - 1;
    debug_assert_eq!(b64[len], 0);
    let mut str_buf = [0u64; 4];
    build_borrowed_std_string(&mut str_buf, b64.as_ptr(), len, cfg!(target_os = "windows"));
    unsafe { from_b64(ret, str_buf.as_mut_ptr() as isize) }
}

unsafe extern "C" fn on_nk_load_img(ret: isize, resref: *mut u8, res_type: u16) -> isize {
    let Some(orig) = (unsafe { read_trampoline::<NkLoadImgFn>(&NK_LOAD_IMG_ORIG) }) else {
        return ret;
    };
    if !ITEM_ICONS_READY.load(Ordering::Acquire) || resref.is_null() {
        return unsafe { orig(ret, resref, res_type) };
    }
    if unsafe { *resref } != b'@' {
        return unsafe { orig(ret, resref, res_type) };
    }
    let Some(prepare) = (unsafe { read_trampoline::<ItemIconPrepareCb>(&PREPARE_CB) }) else {
        return unsafe { orig(ret, resref, res_type) };
    };
    let mut load_type: u16 = RES_TYPE_TGA;
    let kind = unsafe { prepare(resref, &mut load_type) };
    if kind == 0 {
        return unsafe { orig(ret, resref, res_type) };
    }
    let mut ref_local = pending_icon().lock().resref;
    let result = unsafe { orig(ret, ref_local.as_mut_ptr(), load_type) };
    item_icons_clear_pending();
    if kind == 2
        && let Some(loaded) = unsafe { read_trampoline::<ModelLoadedCb>(&MODEL_LOADED_CB) }
    {
        unsafe { loaded(resref, ret) };
    }
    result
}

const RES_TYPE_TTF: u16 = 2074;

/// If `CExoResMan::Get` returned a `shared_ptr<DataBlock>` for a `.ttf` resource whose bytes fail
/// SFNT structural validation, clear the returned `DataBlock*` slot (leaving the `shared_ptr` control
/// block intact so the caller's destructor frees it cleanly) before `stb_truetype` can touch it.
unsafe fn guard_ttf_datablock(ret: isize, res_type: u16) {
    if res_type != RES_TYPE_TTF || ret == 0 {
        return;
    }
    let db_slot = ret as *mut *const *const usize;
    let db = unsafe { *db_slot };
    if db.is_null() {
        return;
    }
    let impl_ptr = unsafe { *db };
    if impl_ptr.is_null() {
        return;
    }
    let data_ptr = unsafe { *impl_ptr } as *const u8;
    let used = unsafe { *impl_ptr.add(1) };
    let alloc = unsafe { *impl_ptr.add(2) };
    let valid = !data_ptr.is_null()
        && used >= 12
        && used <= alloc
        && used <= cx_core::formats::var_font::MAX_UNTRUSTED_FONT_BYTES
        && cx_core::formats::var_font::sfnt_validate_untrusted_font(unsafe {
            core::slice::from_raw_parts(data_ptr, used)
        });
    if !valid {
        let tag = if !data_ptr.is_null() && used >= 4 && used <= alloc {
            let hdr = unsafe { core::slice::from_raw_parts(data_ptr, 4) };
            u32::from_be_bytes([hdr[0], hdr[1], hdr[2], hdr[3]])
        } else {
            0
        };
        crate::runtime::log::global_always(&alloc::format!(
            "NuiTails: refused CExoResMan::Get .ttf resource ({used} bytes, tag=0x{tag:08x}) -- failed SFNT validation"
        ));
        unsafe { *db_slot = core::ptr::null(); }
    }
}

#[cfg(not(target_os = "windows"))]
unsafe extern "C" fn on_exo_resman_get_itanium(
    ret: isize,
    self_ptr: isize,
    resref: *mut u8,
    res_type: u16,
) -> isize {
    if let Some(b64) = take_matching_b64(resref, res_type) {
        return unsafe { answer_from_base64(ret, &b64) };
    }
    let out = if let Some(orig) = unsafe { read_trampoline::<ExoResManGetFn>(&EXO_RESMAN_GET_ORIG) } {
        unsafe { orig(ret, self_ptr, resref, res_type) }
    } else {
        ret
    };
    unsafe { guard_ttf_datablock(out, res_type) };
    out
}

#[cfg(target_os = "windows")]
unsafe extern "C" fn on_exo_resman_get_win64(
    self_ptr: isize,
    ret: isize,
    resref: *mut u8,
    res_type: u16,
) -> isize {
    if let Some(b64) = take_matching_b64(resref, res_type) {
        return unsafe { answer_from_base64(ret, &b64) };
    }
    let out = if let Some(orig) = unsafe { read_trampoline::<ExoResManGetFn>(&EXO_RESMAN_GET_ORIG) } {
        unsafe { orig(self_ptr, ret, resref, res_type) }
    } else {
        ret
    };
    unsafe { guard_ttf_datablock(out, res_type) };
    out
}

// ---------------------------------------------------------------------------
// 3. NuiModelVfx sound mute hooks (2 hooks)
// ---------------------------------------------------------------------------

static VFX_SOUND_READY: AtomicBool = AtomicBool::new(false);
static VFX_MUTE_TID: AtomicU64 = AtomicU64::new(0);
static VFX_ONE_SHOT_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static VFX_SOURCE_PLAY_ORIG: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

/// Install `CExoSound::Play3DOneShot` and `CExoSoundSource::Play` hooks for `vfxmute`.
pub fn vfx_sound_init(ctx: &mut HostContext<'_>) -> bool {
    let o1 = ctx.hooks.install_sym(
        SymId::ExoSoundPlay3DOneShot,
        on_vfx_one_shot as *const () as usize as isize,
    );
    let o2 = ctx.hooks.install_sym(
        SymId::ExoSoundSourcePlay,
        on_vfx_source_play as *const () as usize as isize,
    );
    let ok1 = store_trampoline(&VFX_ONE_SHOT_ORIG, o1);
    let ok2 = store_trampoline(&VFX_SOURCE_PLAY_ORIG, o2);
    let ready = ok1 && ok2;
    VFX_SOUND_READY.store(ready, Ordering::Release);
    ready
}

/// Enable or disable VFX sound muting for the calling OS thread.
#[inline]
pub fn vfx_set_mute(mute: bool) {
    if mute && VFX_SOUND_READY.load(Ordering::Acquire) {
        VFX_MUTE_TID.store(clock::current_tid(), Ordering::Release);
    } else {
        VFX_MUTE_TID.store(0, Ordering::Release);
    }
}

/// True when the calling OS thread currently has VFX sound muting active.
#[inline]
pub fn vfx_is_muted_here() -> bool {
    let muted = VFX_MUTE_TID.load(Ordering::Acquire);
    muted != 0 && muted == clock::current_tid()
}

unsafe extern "C" fn on_vfx_one_shot(
    self_ptr: isize,
    resref: isize,
    at: VectorArg,
    volume: f32,
    group: u8,
    a: u32,
    b: u8,
) -> isize {
    if vfx_is_muted_here() {
        return 0;
    }
    if let Some(orig) = unsafe { read_trampoline::<ExoSoundPlay3DOneShotFn>(&VFX_ONE_SHOT_ORIG) } {
        unsafe { orig(self_ptr, resref, at, volume, group, a, b) }
    } else {
        0
    }
}

unsafe extern "C" fn on_vfx_source_play(self_ptr: isize) -> isize {
    if vfx_is_muted_here() {
        return 0;
    }
    if let Some(orig) = unsafe { read_trampoline::<ExoSoundSourcePlayFn>(&VFX_SOURCE_PLAY_ORIG) } {
        unsafe { orig(self_ptr) }
    } else {
        0
    }
}

// ---------------------------------------------------------------------------
// 4. HeldPicks global store
// ---------------------------------------------------------------------------

static HELD_PICKS: LazyGlobal<SpinMutex<HeldPickStore>> = LazyGlobal::new();

#[inline]
fn held_picks() -> &'static SpinMutex<HeldPickStore> {
    HELD_PICKS.get_or_init(|| SpinMutex::new(HeldPickStore::new()))
}

pub fn held_picks_count() -> usize {
    held_picks().lock().count()
}

pub fn held_picks_set(key: &str, value: &str) -> u8 {
    held_picks().lock().set(key, value)
}

pub fn held_picks_release(family: &str, prefix: &str) {
    held_picks().lock().release(family, prefix);
}

pub fn held_picks_reset() {
    held_picks().lock().reset();
}

/// Copy the pick value for element `id` of window `window` into `out` and return its byte length, or `-1` on miss.
/// When the value exceeds `out.len()`, returns the full required byte length (truncated in `out`).
pub fn held_picks_find(window: &str, id: &str, out: &mut [u8]) -> i32 {
    let g = held_picks().lock();
    let Some(val) = g.find(window, id) else {
        return -1;
    };
    let bytes = val.as_bytes();
    let n = bytes.len().min(out.len());
    out[..n].copy_from_slice(&bytes[..n]);
    bytes.len() as i32
}

// ---------------------------------------------------------------------------
// 5. Fetched cards (`managed/Services/Cards/CardRegistry.cs`)
// ---------------------------------------------------------------------------

static CARD_FETCH: LazyGlobal<SpinMutex<CardFetchState>> = LazyGlobal::new();

/// The elements asked for and the pool their cards are held in.
#[inline]
pub fn card_fetch() -> &'static SpinMutex<CardFetchState> {
    CARD_FETCH.get_or_init(|| SpinMutex::new(CardFetchState::new()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn borrowed_std_string_matches_gcc_and_msvc() {
        let payload = b"AAAA\0";
        let len = payload.len() - 1;
        let mut gcc = [0u64; 4];
        build_borrowed_std_string(&mut gcc, payload.as_ptr(), len, false);
        assert_eq!(gcc[0], payload.as_ptr() as usize as u64);
        assert_eq!(gcc[1], 4);
        assert_eq!(gcc[2], 0);
        assert_eq!(gcc[3], 0);
        assert_eq!(payload[gcc[1] as usize], 0);

        let mut msvc_small = [0u64; 4];
        build_borrowed_std_string(&mut msvc_small, payload.as_ptr(), len, true);
        assert_eq!(msvc_small[0], payload.as_ptr() as usize as u64);
        assert_eq!(msvc_small[1], 0);
        assert_eq!(msvc_small[2], 4);
        assert_eq!(msvc_small[3], 16);
        assert_eq!(payload[msvc_small[2] as usize], 0);

        let mut msvc_big = [0u64; 4];
        build_borrowed_std_string(&mut msvc_big, payload.as_ptr(), 100, true);
        assert_eq!(msvc_big[2], 100);
        assert_eq!(msvc_big[3], 100);
    }

    #[test]
    fn pending_icon_match_and_clear() {
        item_icons_set_pending(b"cx12345678", b"AQID");
        let mut rr = [0u8; ITEM_REF_LEN];
        rr[..10].copy_from_slice(b"cx12345678");
        let got = take_matching_b64(rr.as_mut_ptr(), RES_TYPE_TGA).unwrap();
        let len = got.len() - 1;
        assert_eq!(&got[..len], b"AQID");
        assert_eq!(got[len], 0);
        let mut str_buf = [0u64; 4];
        build_borrowed_std_string(&mut str_buf, got.as_ptr(), len, false);
        assert_eq!(str_buf[0], got.as_ptr() as usize as u64);
        assert_eq!(str_buf[1], 4);
        assert_eq!(got[str_buf[1] as usize], 0);
        // Wrong ResType does not match
        assert!(take_matching_b64(rr.as_mut_ptr(), 0xFFFF).is_none());
        // Different resref does not match
        rr[0] = b'z';
        assert!(take_matching_b64(rr.as_mut_ptr(), RES_TYPE_TGA).is_none());
        item_icons_clear_pending();
        rr[0] = b'c';
        assert!(take_matching_b64(rr.as_mut_ptr(), RES_TYPE_TGA).is_none());
    }

    #[test]
    fn vfx_mute_is_scoped_to_calling_thread() {
        VFX_SOUND_READY.store(true, Ordering::Release);
        vfx_set_mute(false);
        assert!(!vfx_is_muted_here());
        vfx_set_mute(true);
        assert!(vfx_is_muted_here());
        let other = std::thread::spawn(vfx_is_muted_here).join().unwrap();
        assert!(!other);
        vfx_set_mute(false);
        assert!(!vfx_is_muted_here());
    }

    #[test]
    fn held_picks_host_roundtrip() {
        held_picks_reset();
        assert_eq!(held_picks_set("slot_*", "iit_swd"), 0);
        assert_eq!(held_picks_set("slot_0", "iit_belt"), 0);
        assert_eq!(held_picks_count(), 2);
        let mut buf = [0u8; 64];
        let n = held_picks_find("", "SLOT_0", &mut buf);
        assert_eq!(n, 8);
        assert_eq!(&buf[..8], b"iit_belt");
        let n2 = held_picks_find("", "slot_9", &mut buf);
        assert_eq!(n2, 7);
        assert_eq!(&buf[..7], b"iit_swd");
        assert_eq!(held_picks_find("", "none", &mut buf), -1);
        held_picks_reset();
    }
}
