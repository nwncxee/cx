//! Pure-Rust area settings service (`managed/Services/AreaSettings/AreaSettingsService.cs`).

use alloc::vec::Vec;
use core::ffi::c_void;
use core::sync::atomic::{AtomicPtr, Ordering};

use cx_core::services::area_settings::diff_area_holds;

use crate::engine::abi::ResRef;
use crate::engine::engine_gen::fns::AreaLoadAreaFn;
use crate::engine::engine_gen::views::CNWCArea;
use crate::engine::engine_gen::{LayoutId, SymId};
use crate::runtime::service::{HostContext, RustService};
use crate::platform::sync::{LazyGlobal, SpinMutex};

const CHAIN_PRIORITY: i32 = 10;

pub type AreaEnterCb = unsafe extern "C" fn(resref_ptr: *const u8, resref_len: usize);

static SLOT_LOAD: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static ENTER_CB: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());
static HELD_KEYS: LazyGlobal<SpinMutex<Vec<Vec<u8>>>> = LazyGlobal::new();

fn held() -> &'static SpinMutex<Vec<Vec<u8>>> {
    HELD_KEYS.get_or_init(|| SpinMutex::new(Vec::new()))
}

pub fn set_enter_callback(cb: Option<AreaEnterCb>) {
    let p = match cb {
        Some(f) => f as *const () as *mut c_void,
        None => core::ptr::null_mut(),
    };
    ENTER_CB.store(p, Ordering::Release);
}

/// Diff `new_keys` against the previously held keys of the active area without mutating state.
/// Callers update the held set afterwards via [`record_actually_held`].
pub fn diff_held_keys(new_keys: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let g = held().lock();
    diff_area_holds(&g, new_keys)
}

pub fn record_actually_held(held_now: Vec<Vec<u8>>) {
    let mut g = held().lock();
    *g = held_now;
}

unsafe extern "C" fn on_load_area(area_ptr: isize, camera: isize, loadscreen: isize) -> i32 {
    let slot_ptr = SLOT_LOAD.load(Ordering::Acquire);
    let ok = if !slot_ptr.is_null() && core::mem::size_of::<AreaLoadAreaFn>() == core::mem::size_of::<isize>() {
        let raw = unsafe { core::ptr::read_volatile(slot_ptr.cast::<isize>()) };
        if raw != 0 {
            let fp = core::ptr::with_exposed_provenance::<()>(raw as usize);
            let orig: AreaLoadAreaFn = unsafe { core::mem::transmute::<*const (), AreaLoadAreaFn>(fp) };
            unsafe { orig(area_ptr, camera, loadscreen) }
        } else {
            0
        }
    } else {
        0
    };
    if ok != 0 && area_ptr != 0 {
        let cb_ptr = ENTER_CB.load(Ordering::Acquire);
        if !cb_ptr.is_null() {
            let area = CNWCArea::new(area_ptr);
            let rptr = area.resref_ptr();
            let resref = if rptr.is_null() {
                ResRef::default()
            } else {
                let raw = unsafe { core::slice::from_raw_parts(rptr, CNWCArea::RESREF_COUNT) };
                ResRef::of_bytes(raw, true)
            };
            let len = resref.len();
            let cb: AreaEnterCb = unsafe { core::mem::transmute::<*mut c_void, AreaEnterCb>(cb_ptr) };
            unsafe { cb(resref.bytes.as_ptr(), len) };
        }
    }
    ok
}

pub struct AreaSettingsRustService;

impl RustService for AreaSettingsRustService {
    fn name(&self) -> &'static str {
        "AreaSettingsService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if !ctx.builds.has_offset(LayoutId::AreaResRef) {
            return Err("AreaSettings: CNWCArea.ResRef layout offset unresolved");
        }
        if ctx.symbols.resolve(ctx.builds, SymId::AreaLoadArea) <= 0 {
            return Err("AreaSettings: AreaLoadArea symbol unresolved");
        }
        let slot = unsafe { ctx.hooks.chain_area_load_area(on_load_area, CHAIN_PRIORITY) };
        if slot.is_null() {
            ctx.log.always(
                "AreaSettings: the LoadArea chain was refused -- areas' cx.* variables hold nothing",
            );
            return Err("AreaSettings: LoadArea chain refused");
        }
        SLOT_LOAD.store(slot.cast::<c_void>(), Ordering::Release);
        Ok(())
    }
}
