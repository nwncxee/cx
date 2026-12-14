//! Cached engine symbol resolver matching `managed/Framework/SymbolMap.cs` Linux and Windows policies.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicIsize, AtomicPtr, AtomicU8, Ordering};

use crate::engine::builds::BuildRegistry;
use crate::engine::engine_gen::{SymId, WinSpec};
use crate::platform::image::find_export;

const UNRESOLVED: isize = isize::MIN;

/// Fixed-slot lock-free symbol address cache indexed by `SymId`.
pub struct SymbolResolver {
    slots: Vec<AtomicIsize>,
}

impl Default for SymbolResolver {
    fn default() -> Self {
        Self::new()
    }
}

impl SymbolResolver {
    pub fn new() -> Self {
        let mut slots = Vec::with_capacity(SymId::COUNT);
        for _ in 0..SymId::COUNT {
            slots.push(AtomicIsize::new(UNRESOLVED));
        }
        Self { slots }
    }

    /// Resolve `id` against `reg`, caching `0` on permanent miss.
    pub fn resolve(&self, reg: &BuildRegistry, id: SymId) -> isize {
        let idx = id as usize;
        let cached = self.slots[idx].load(Ordering::Acquire);
        if cached != UNRESOLVED {
            return cached;
        }
        let addr = Self::resolve_uncached(reg, id);
        self.slots[idx].store(addr, Ordering::Release);
        addr
    }

    fn resolve_uncached(reg: &BuildRegistry, id: SymId) -> isize {
        let meta = id.meta();
        if !cfg!(target_os = "windows") {
            if meta.linux_anchored {
                let lva = reg.lva(id);
                if lva <= 0 || reg.identity.base == 0 {
                    return 0;
                }
                let at = reg.identity.base.wrapping_add(lva as usize);
                let at64 = at as u64;
                if at64 >= reg.identity.image_lo && at64 < reg.identity.image_hi {
                    return at as isize;
                }
                return 0;
            }
            return find_export(meta.linux_name);
        }

        match meta.win {
            WinSpec::LinuxOnly(_) | WinSpec::Hole(_) => 0,
            WinSpec::Nm(msvc) => find_export(msvc),
            WinSpec::At => {
                let rva = reg.rva(id);
                let stamp_ok = reg
                    .current()
                    .is_some_and(|b| b.stamp == reg.identity.pe_stamp);
                if stamp_ok && reg.identity.base != 0 && rva > 0 {
                    reg.identity.base.wrapping_add(rva as usize) as isize
                } else {
                    0
                }
            }
        }
    }

    /// Resolve by Linux mangled name (`SymId` fast path with dynamic export fallback on Linux).
    pub fn resolve_by_name(&self, reg: &BuildRegistry, linux_name: &str) -> isize {
        if let Some(id) = SymId::from_linux_name(linux_name) {
            return self.resolve(reg, id);
        }
        if !cfg!(target_os = "windows") {
            return find_export(linux_name);
        }
        0
    }
}

static SYM_STATE: AtomicU8 = AtomicU8::new(0);
static SYM_PTR: AtomicPtr<SymbolResolver> = AtomicPtr::new(core::ptr::null_mut());

pub fn global() -> &'static SymbolResolver {
    if SYM_STATE.load(Ordering::Acquire) == 2 {
        return unsafe { &*SYM_PTR.load(Ordering::Acquire) };
    }
    if SYM_STATE
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        let r = Box::into_raw(Box::new(SymbolResolver::new()));
        SYM_PTR.store(r, Ordering::Release);
        SYM_STATE.store(2, Ordering::Release);
        return unsafe { &*r };
    }
    while SYM_STATE.load(Ordering::Acquire) != 2 {
        core::hint::spin_loop();
    }
    unsafe { &*SYM_PTR.load(Ordering::Acquire) }
}

/// Resolve typed `SymId` through the global cache and active build table.
#[inline]
pub fn resolve_sym(id: SymId) -> isize {
    global().resolve(crate::engine::builds::global(), id)
}

#[inline]
pub fn resolve_by_name(linux_name: &str) -> isize {
    global().resolve_by_name(crate::engine::builds::global(), linux_name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::image::ImageIdentity;
    use alloc::string::String;

    #[test]
    fn anchored_lva_respects_image_bounds() {
        let mut id = ImageIdentity {
            key: String::from(if cfg!(target_os = "windows") {
                "29431F05E0F2461A8BECCFC9E80D8F271"
            } else {
                "3e2500a82e0c32008d24c3e74bbff3021da5e1b7"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x68E4_08BC,
            base: 0x0040_0000,
        };
        let fixture = [(
            "builds/test.tsv",
            "name\t8193.37-17\n\
             linux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\n\
             windows\t29431F05E0F2461A8BECCFC9E80D8F271\n\
             stamp\t0x68e408bc\n\
             lva\tnk_sdl.ogl.cmds\t0x1a12a28\n",
        )];
        let reg = BuildRegistry::from_sources_with_id(&fixture, id.clone());
        let res = SymbolResolver::new();
        let addr = res.resolve(&reg, SymId::NkCmds);
        if !cfg!(target_os = "windows") {
            assert_eq!(addr, 0x0040_0000isize + 0x1a12a28);
        } else {
            assert_eq!(addr, 0);
        }

        // Stub-size image range outside LVA must refuse.
        id.image_hi = 0x0040_1000;
        let reg_small = BuildRegistry::from_sources_with_id(&fixture, id);
        let res2 = SymbolResolver::new();
        assert_eq!(res2.resolve(&reg_small, SymId::NkCmds), 0);
    }
}
