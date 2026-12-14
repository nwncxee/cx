//! Mixed native + managed 3-phase frame host backed by `cx_core::framework::frame_plan::FramePlanner`.

use alloc::string::String;
use alloc::vec::Vec;

use cx_core::framework::frame_plan::{FrameEntry, FramePlanner, KIND_MANAGED, KIND_NATIVE};

pub type NativeFrameFn = unsafe extern "C" fn(ctx: usize);
pub type ManagedFrameDispatchFn = unsafe extern "C" fn(slot: usize);

/// Coordinates frame participants across Start / PrePresent / PostPresent with zero per-frame allocation.
pub struct FrameHost {
    planner: FramePlanner,
    names_by_seq: Vec<String>,
}

impl Default for FrameHost {
    fn default() -> Self {
        Self::new()
    }
}

impl FrameHost {
    pub fn new() -> Self {
        Self {
            planner: FramePlanner::new(),
            names_by_seq: Vec::new(),
        }
    }

    #[inline]
    pub fn is_sealed(&self) -> bool {
        self.planner.is_sealed()
    }

    pub fn register_native(
        &mut self,
        phase: usize,
        priority: i32,
        f: NativeFrameFn,
        ctx: usize,
        name: &str,
    ) -> bool {
        if !self
            .planner
            .register(phase, priority, KIND_NATIVE, f as *const () as usize, ctx)
        {
            return false;
        }
        self.names_by_seq.push(String::from(name));
        true
    }

    pub fn register_managed(
        &mut self,
        phase: usize,
        priority: i32,
        slot: usize,
        name: &str,
    ) -> bool {
        if !self.planner.register(phase, priority, KIND_MANAGED, slot, 0) {
            return false;
        }
        self.names_by_seq.push(String::from(name));
        true
    }

    #[inline]
    pub fn seal(&mut self) {
        self.planner.seal();
    }

    /// Hot-path phase execution: zero heap allocations, direct call for native and dispatch thunk for managed.
    #[inline]
    pub fn run_phase(&self, phase: usize, managed_dispatch: Option<ManagedFrameDispatchFn>) {
        let slice = self.planner.sealed_slice(phase);
        for e in slice {
            if e.kind == KIND_NATIVE {
                if e.fn_or_slot != 0 {
                    let fp = core::ptr::with_exposed_provenance::<()>(e.fn_or_slot);
                    let f: NativeFrameFn = unsafe { core::mem::transmute::<*const (), NativeFrameFn>(fp) };
                    unsafe { f(e.ctx) };
                }
            } else if let Some(dispatch) = managed_dispatch {
                unsafe { dispatch(e.fn_or_slot) };
            }
        }
    }

    pub fn ordered_entries(&self, phase: usize) -> Vec<FrameEntry> {
        self.planner.ordered_entries(phase)
    }

    pub fn ordered_names(&self, phase: usize) -> Vec<&str> {
        self.planner
            .ordered_entries(phase)
            .into_iter()
            .map(|e| {
                self.names_by_seq
                    .get(e.seq as usize)
                    .map(|s| s.as_str())
                    .unwrap_or("")
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core::sync::atomic::{AtomicI32, Ordering};

    static TRACE: AtomicI32 = AtomicI32::new(0);

    unsafe extern "C" fn nat_cb(ctx: usize) {
        let cur = TRACE.load(Ordering::Relaxed);
        TRACE.store(cur * 10 + ctx as i32, Ordering::Relaxed);
    }

    unsafe extern "C" fn mgr_dispatch(slot: usize) {
        let cur = TRACE.load(Ordering::Relaxed);
        TRACE.store(cur * 10 + (slot as i32 + 5), Ordering::Relaxed);
    }

    #[test]
    fn runs_mixed_native_and_managed_in_priority_then_seq_order() {
        TRACE.store(0, Ordering::Relaxed);
        let mut h = FrameHost::new();
        assert!(!h.is_sealed());
        assert!(h.register_managed(1, 10, 1, "m1")); // pushes 6
        assert!(h.register_native(1, 10, nat_cb, 2, "n2")); // pushes 2
        assert!(h.register_native(1, 0, nat_cb, 1, "n1")); // pushes 1
        assert_eq!(h.ordered_names(1), vec!["n1", "m1", "n2"]);

        h.seal();
        assert!(h.is_sealed());
        assert!(!h.register_native(1, 0, nat_cb, 9, "late"));
        h.run_phase(1, Some(mgr_dispatch));
        assert_eq!(TRACE.load(Ordering::Relaxed), 162);
    }
}
