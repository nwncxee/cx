//! Pure-Rust vanilla light halo toggle service.
//!
//! Hooks `LightManager::GetLensFlareLights`, the sole light-list source read by
//! `Scene::RenderLensFlares`. When light halos are disabled, the hook returns a
//! static empty `CExoArrayList<PartLight*>` (`num == 0`), so `Scene::RenderLensFlares`
//! skips all occlusion raycasts and flare draws while still running its exact
//! `RenderInterface` setup/teardown. Alloy's own halo pass reads the same
//! `halos.enabled` knob directly.

use core::ffi::c_void;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

use crate::engine::engine_gen::SymId;
use crate::engine::engine_gen::fns::LightManagerGetLensFlareLightsFn;
use crate::runtime::service::{HostContext, RustService};
use crate::services::{read_trampoline, store_opt_fn};

/// Minimal `CExoArrayList<PartLight*>` / `List<PartLight*>` header layout (`data`, `num`, `alloc`).
/// `Scene::RenderLensFlares` reads `num` at `+0x8` on both Linux and Windows and skips the loop
/// without dereferencing `data` or writing to the list when `num <= 0`.
#[repr(C)]
struct EmptyFlareList {
    data: usize,
    num: i32,
    alloc: i32,
}

static EMPTY_FLARE_LIST: EmptyFlareList = EmptyFlareList {
    data: 0,
    num: 0,
    alloc: 0,
};

struct HalosState {
    enabled: AtomicBool,
    armed: AtomicBool,
}

static STATE: HalosState = HalosState {
    enabled: AtomicBool::new(true),
    armed: AtomicBool::new(false),
};

static ORIG_GET_LENS_FLARE_LIGHTS: AtomicPtr<c_void> = AtomicPtr::new(core::ptr::null_mut());

#[inline]
pub fn set_enabled(enabled: bool) {
    STATE.enabled.store(enabled, Ordering::Relaxed);
}

#[inline]
pub fn is_enabled() -> bool {
    STATE.enabled.load(Ordering::Relaxed)
}

#[inline]
pub fn is_armed() -> bool {
    STATE.armed.load(Ordering::Acquire)
}

/// Hot hook on `LightManager::GetLensFlareLights`: zero allocations.
unsafe extern "C" fn on_get_lens_flare_lights(mgr: isize) -> isize {
    if !STATE.enabled.load(Ordering::Relaxed) {
        return core::ptr::addr_of!(EMPTY_FLARE_LIST) as isize;
    }
    if let Some(orig) = unsafe {
        read_trampoline::<LightManagerGetLensFlareLightsFn>(&ORIG_GET_LENS_FLARE_LIGHTS)
    } {
        return unsafe { orig(mgr) };
    }
    core::ptr::addr_of!(EMPTY_FLARE_LIST) as isize
}

pub struct HalosRustService;

impl RustService for HalosRustService {
    fn name(&self) -> &'static str {
        "HalosService"
    }

    fn initialize(&mut self, ctx: &mut HostContext<'_>) -> Result<(), &'static str> {
        if ctx.symbols.resolve(ctx.builds, SymId::LightManagerGetLensFlareLights) <= 0 {
            ctx.log.always(
                "Halos: LightManager::GetLensFlareLights symbol unresolved -- vanilla light halo toggle unavailable",
            );
            return Err("Halos: LightManagerGetLensFlareLights symbol unresolved");
        }
        let Some(orig) = (unsafe {
            ctx.hooks
                .install_light_manager_get_lens_flare_lights(on_get_lens_flare_lights)
        }) else {
            ctx.log.always(
                "Halos: LightManager::GetLensFlareLights hook refused -- vanilla light halo toggle unavailable",
            );
            return Err("Halos: LightManagerGetLensFlareLights hook refused");
        };
        store_opt_fn(&ORIG_GET_LENS_FLARE_LIGHTS, Some(orig));
        STATE.armed.store(true, Ordering::Release);
        ctx.log.info(if is_enabled() {
            "Halos: vanilla lens flare hook armed (halos on)"
        } else {
            "Halos: vanilla lens flare hook armed (halos off)"
        });
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::AtomicUsize;

    static FAKE_CALLS: AtomicUsize = AtomicUsize::new(0);
    static FAKE_LIST: EmptyFlareList = EmptyFlareList {
        data: 0x1000,
        num: 3,
        alloc: 4,
    };

    unsafe extern "C" fn fake_get_lens_flare_lights(_mgr: isize) -> isize {
        FAKE_CALLS.fetch_add(1, Ordering::Relaxed);
        core::ptr::addr_of!(FAKE_LIST) as isize
    }

    #[test]
    fn empty_flare_list_matches_exo_array_list_header() {
        assert_eq!(core::mem::offset_of!(EmptyFlareList, data), 0);
        assert_eq!(core::mem::offset_of!(EmptyFlareList, num), 8);
        assert_eq!(core::mem::offset_of!(EmptyFlareList, alloc), 12);
        assert_eq!(EMPTY_FLARE_LIST.data, 0);
        assert_eq!(EMPTY_FLARE_LIST.num, 0);
        assert_eq!(EMPTY_FLARE_LIST.alloc, 0);
    }

    #[test]
    fn hook_gates_vanilla_flare_list_by_enabled_flag() {
        let prev_enabled = is_enabled();
        let prev_orig = ORIG_GET_LENS_FLARE_LIGHTS.load(Ordering::Acquire);
        FAKE_CALLS.store(0, Ordering::Relaxed);
        store_opt_fn::<LightManagerGetLensFlareLightsFn>(
            &ORIG_GET_LENS_FLARE_LIGHTS,
            Some(fake_get_lens_flare_lights),
        );

        set_enabled(true);
        let ret_on = unsafe { on_get_lens_flare_lights(0x42) };
        assert_eq!(ret_on, core::ptr::addr_of!(FAKE_LIST) as isize);
        assert_eq!(FAKE_CALLS.load(Ordering::Relaxed), 1);

        set_enabled(false);
        let ret_off = unsafe { on_get_lens_flare_lights(0x42) };
        assert_eq!(ret_off, core::ptr::addr_of!(EMPTY_FLARE_LIST) as isize);
        assert_eq!(FAKE_CALLS.load(Ordering::Relaxed), 1);
        let list = unsafe { &*(ret_off as *const EmptyFlareList) };
        assert_eq!(list.num, 0);

        set_enabled(true);
        let ret_back_on = unsafe { on_get_lens_flare_lights(0x42) };
        assert_eq!(ret_back_on, core::ptr::addr_of!(FAKE_LIST) as isize);
        assert_eq!(FAKE_CALLS.load(Ordering::Relaxed), 2);

        ORIG_GET_LENS_FLARE_LIGHTS.store(prev_orig, Ordering::Release);
        set_enabled(prev_enabled);
    }
}
