//! Hook manager owning single-owner and priority-chain collision verification + slot wiring.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::ffi::c_void;

use cx_core::framework::hook_plan::{ChainLink, HookPlanErr, HookPlanner, order_and_wire};

use crate::engine::builds::BuildRegistry;
use crate::engine::engine_gen::SymId;
use crate::engine::symbols::SymbolResolver;

/// Function-pointer table supplied by the active host (C# `[UnmanagedCallersOnly]` or C funchook).
#[repr(C)]
#[derive(Copy, Clone, Default)]
pub struct FunchookApi {
    pub create: Option<unsafe extern "C" fn() -> *mut c_void>,
    pub prepare: Option<unsafe extern "C" fn(fh: *mut c_void, target: *mut usize, hook: usize) -> i32>,
    pub install: Option<unsafe extern "C" fn(fh: *mut c_void, flags: i32) -> i32>,
    pub uninstall: Option<unsafe extern "C" fn(fh: *mut c_void, flags: i32) -> i32>,
    pub destroy: Option<unsafe extern "C" fn(fh: *mut c_void) -> i32>,
}

/// Manages funchook preparation and priority-ordered handler chains without direct `libfunchook.a` link deps.
pub struct HookManager {
    api: FunchookApi,
    fh: *mut c_void,
    planner: HookPlanner,
    slots: Vec<*mut isize>,
}

impl HookManager {
    pub fn new(api: FunchookApi) -> Self {
        let fh = if let Some(create) = api.create {
            unsafe { create() }
        } else {
            core::ptr::null_mut()
        };
        Self {
            api,
            fh,
            planner: HookPlanner::new(),
            slots: Vec::new(),
        }
    }

    pub fn is_committed(&self) -> bool {
        self.planner.is_committed()
    }

    /// Install a single-owner hook directly on `target`. Returns trampoline or negative error (`-HookPlanErr`).
    pub fn install_at(&mut self, target: isize, handler: isize, out_rc: &mut i32) -> isize {
        *out_rc = 0;
        if target == 0 || handler == 0 {
            return -(HookPlanErr::ZeroArg as isize);
        }
        if let Err(e) = self.planner.register_single(target as u64) {
            return -(e as isize);
        }
        let mut tramp = target as usize;
        if let Some(prepare) = self.api.prepare {
            let rc = unsafe { prepare(self.fh, &mut tramp, handler as usize) };
            *out_rc = rc;
            if rc != 0 {
                return 0;
            }
        }
        tramp as isize
    }

    /// Resolve `sym` and install a single-owner hook (`0` when symbol did not resolve).
    pub fn install_sym_with(
        &mut self,
        reg: &BuildRegistry,
        syms: &SymbolResolver,
        sym: SymId,
        handler: isize,
        out_rc: &mut i32,
    ) -> isize {
        let target = syms.resolve(reg, sym);
        if target == 0 {
            *out_rc = 0;
            return 0;
        }
        self.install_at(target, handler, out_rc)
    }

    /// Typed convenience helper for generated engine hook methods.
    pub fn install_sym(&mut self, sym: SymId, handler: isize) -> isize {
        let mut rc = 0;
        self.install_sym_with(crate::engine::builds::global(), crate::engine::symbols::global(), sym, handler, &mut rc)
    }

    /// Chain `handler` onto `target` at `priority`. Returns slot pointer or negative error in `out_layer` (`< 0`).
    pub fn chain_at(&mut self, target: isize, handler: isize, priority: i32, out_layer: &mut i32) -> *mut isize {
        if target == 0 || handler == 0 {
            *out_layer = -(HookPlanErr::ZeroArg as i32);
            return core::ptr::null_mut();
        }
        let slot = Box::into_raw(Box::new(0isize));
        match self
            .planner
            .register_chain(target as u64, priority, handler as u64, slot as usize as u64)
        {
            Ok(layer) => {
                self.slots.push(slot);
                *out_layer = layer as i32;
                slot
            }
            Err(e) => {
                unsafe { drop(Box::from_raw(slot)) };
                *out_layer = -(e as i32);
                core::ptr::null_mut()
            }
        }
    }

    /// Typed convenience helper for generated engine chain methods.
    pub fn chain_sym(&mut self, sym: SymId, handler: isize, priority: i32) -> *mut isize {
        let target = crate::engine::symbols::resolve_sym(sym);
        if target == 0 {
            return core::ptr::null_mut();
        }
        let mut layer = 0;
        self.chain_at(target, handler, priority, &mut layer)
    }

    /// Prepare all chained outermost handlers, wire layer slots, and invoke `funchook_install`. Idempotent.
    pub fn commit(&mut self) -> i32 {
        if self.planner.is_committed() {
            return 0;
        }
        let commits = self.planner.plan_commit();
        for c in commits {
            let mut tramp = c.target as usize;
            if let Some(prepare) = self.api.prepare {
                let prc = unsafe { prepare(self.fh, &mut tramp, c.outermost_handler as usize) };
                if prc != 0 {
                    continue;
                }
            }
            for step in c.steps {
                if step.slot_addr == 0 {
                    continue;
                }
                let next_ptr = if step.next_target != 0 {
                    step.next_target as usize as isize
                } else {
                    tramp as isize
                };
                unsafe {
                    *core::ptr::with_exposed_provenance_mut::<isize>(step.slot_addr as usize) = next_ptr;
                }
            }
        }
        if let Some(install) = self.api.install {
            unsafe { install(self.fh, 0) }
        } else {
            0
        }
    }

    /// Verify chain ordering and trampoline wiring cleanly using verified `order_and_wire`.
    pub fn selfcheck() -> bool {
        let mut slots = [0isize; 3];
        let s0 = (&raw mut slots[0]) as usize as u64;
        let s1 = (&raw mut slots[1]) as usize as u64;
        let s2 = (&raw mut slots[2]) as usize as u64;
        let mut links = [
            ChainLink { priority: 10, _pad: 0, seq: 0, handler: 0xA0, slot_addr: s0 },
            ChainLink { priority: 90, _pad: 0, seq: 1, handler: 0xB0, slot_addr: s1 },
            ChainLink { priority: 90, _pad: 0, seq: 2, handler: 0xC0, slot_addr: s2 },
        ];
        let steps = order_and_wire(&mut links, 0xEE);
        for st in &steps {
            if st.slot_addr != 0 {
                unsafe {
                    *core::ptr::with_exposed_provenance_mut::<isize>(st.slot_addr as usize) =
                        st.next_target as usize as isize;
                }
            }
        }
        links[0].handler == 0xB0
            && links[1].handler == 0xC0
            && links[2].handler == 0xA0
            && slots[1] == 0xC0
            && slots[2] == 0xA0
            && slots[0] == 0xEE
    }
}

impl Drop for HookManager {
    fn drop(&mut self) {
        if !self.fh.is_null() {
            if let Some(uninstall) = self.api.uninstall {
                unsafe { uninstall(self.fh, 0) };
            }
            if let Some(destroy) = self.api.destroy {
                unsafe { destroy(self.fh) };
            }
            self.fh = core::ptr::null_mut();
        }
        for p in self.slots.drain(..) {
            if !p.is_null() {
                unsafe { drop(Box::from_raw(p)) };
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicI32, Ordering};

    static PREPARE_COUNT: AtomicI32 = AtomicI32::new(0);
    static INSTALL_COUNT: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn fake_create() -> *mut c_void {
        0x1234usize as *mut c_void
    }
    unsafe extern "C" fn fake_prepare(_fh: *mut c_void, target: *mut usize, _hook: usize) -> i32 {
        PREPARE_COUNT.fetch_add(1, Ordering::Relaxed);
        unsafe { *target = (*target).wrapping_add(0x55) };
        0
    }
    unsafe extern "C" fn fake_install(_fh: *mut c_void, _flags: i32) -> i32 {
        INSTALL_COUNT.fetch_add(1, Ordering::Relaxed);
        0
    }
    unsafe extern "C" fn fake_uninstall(_fh: *mut c_void, _flags: i32) -> i32 {
        0
    }
    unsafe extern "C" fn fake_destroy(_fh: *mut c_void) -> i32 {
        0
    }

    #[test]
    fn hook_manager_chains_wires_and_drops_cleanly_under_miri() {
        assert!(HookManager::selfcheck());

        let api = FunchookApi {
            create: Some(fake_create),
            prepare: Some(fake_prepare),
            install: Some(fake_install),
            uninstall: Some(fake_uninstall),
            destroy: Some(fake_destroy),
        };
        let mut hm = HookManager::new(api);
        let mut rc = 0;
        let t1 = hm.install_at(0x1000, 0xA000, &mut rc);
        assert_eq!(t1, 0x1055);
        assert_eq!(rc, 0);
        // Duplicate install refused
        assert_eq!(hm.install_at(0x1000, 0xA001, &mut rc), -(HookPlanErr::DuplicateTarget as isize));

        let mut layer = 0;
        let s1 = hm.chain_at(0x2000, 0xB001, 5, &mut layer);
        assert!(!s1.is_null() && layer == 1);
        let s2 = hm.chain_at(0x2000, 0xB002, 10, &mut layer);
        assert!(!s2.is_null() && layer == 2);

        assert_eq!(hm.commit(), 0);
        unsafe {
            assert_eq!(*s2, 0xB001);
            assert_eq!(*s1, 0x2055);
        }
    }
}
