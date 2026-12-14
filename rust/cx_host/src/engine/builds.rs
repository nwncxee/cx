//! Embedded client-build table loader, active-build lock, and O(1) layout/symbol offset cache.

use alloc::boxed::Box;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicPtr, AtomicU8, Ordering};

use cx_core::framework::client_builds::{ParsedBuild, find_build_index, parse_build_tsv};

use crate::engine::engine_gen::{EMBEDDED_BUILDS, LAYOUT_META, LayoutId, SYM_META, SymId};
use crate::platform::image::{ImageIdentity, detect_image_identity};

/// Resolved offset, RVA, LVA, and build-rot table for the running client binary.
pub struct BuildRegistry {
    pub builds: Vec<ParsedBuild>,
    pub current_index: Option<usize>,
    pub identity: ImageIdentity,
    offsets: Vec<i32>,
    offsets_opt: Vec<(Option<i32>, Option<i32>)>,
    rvas: Vec<i32>,
    lvas: Vec<i32>,
    pub unresolved_win_count: usize,
    pub missing_os_count: usize,
}

#[inline]
fn class_bloom_bit(cls: &[u8]) -> (usize, u64) {
    let b0 = cls.first().copied().unwrap_or(0);
    let b1 = cls.last().copied().unwrap_or(0);
    let b2 = cls.get(cls.len() / 2).copied().unwrap_or(0);
    let h = (b0.wrapping_mul(31)
        ^ b1.wrapping_mul(17)
        ^ b2.wrapping_mul(7)
        ^ (cls.len() as u8)) as usize;
    (h >> 6, 1u64 << (h & 63))
}

impl BuildRegistry {
    /// Load all embedded `Builds/*.tsv` tables and resolve against `identity`.
    pub fn from_embedded_with_id(identity: ImageIdentity) -> Self {
        Self::from_sources_with_id(EMBEDDED_BUILDS, identity)
    }

    /// Load build TSVs from `(resource_name, content)` pairs and resolve against `identity`.
    pub fn from_sources_with_id(sources: &[(&str, &str)], identity: ImageIdentity) -> Self {
        let mut builds: Vec<ParsedBuild> = sources
            .iter()
            .map(|(res, text)| parse_build_tsv(text.as_bytes(), res.as_bytes()))
            .collect();
        builds.sort_by(|a, b| a.name.cmp(&b.name));

        let is_win = cfg!(target_os = "windows");
        let current_index = find_build_index(&builds, is_win, identity.key.as_bytes());

        let mut offsets = vec![0i32; LayoutId::COUNT];
        let mut offsets_opt = vec![(None, None); LayoutId::COUNT];
        let mut rvas = vec![0i32; SymId::COUNT];
        let mut lvas = vec![0i32; SymId::COUNT];
        let mut unresolved_win_count = 0usize;
        let mut missing_os_count = 0usize;

        if let Some(b) = current_index.map(|idx| &builds[idx]) {
            if b.offsets.is_empty() {
                missing_os_count = LAYOUT_META.len();
                unresolved_win_count = LAYOUT_META.len();
            } else {
                let mut cls_bloom = [0u64; 4];
                for e in &b.offsets {
                    let (w, bit) = class_bloom_bit(e.class_name.as_slice());
                    cls_bloom[w] |= bit;
                }
                let mut off_idx: Vec<usize> = (0..b.offsets.len()).collect();
                off_idx.sort_by(|&a, &c| {
                    b.offsets[a]
                        .class_name
                        .cmp(&b.offsets[c].class_name)
                        .then_with(|| b.offsets[a].field_name.cmp(&b.offsets[c].field_name))
                });

                for (i, meta) in LAYOUT_META.iter().enumerate() {
                    let cls = meta.class_name.as_bytes();
                    let (w, bit) = class_bloom_bit(cls);
                    if (cls_bloom[w] & bit) == 0 {
                        unresolved_win_count += 1;
                        missing_os_count += 1;
                        continue;
                    }
                    let target = (cls, meta.field_name.as_bytes());
                    let found = off_idx
                        .binary_search_by(|&idx| {
                            let e = &b.offsets[idx];
                            (e.class_name.as_slice(), e.field_name.as_slice()).cmp(&target)
                        })
                        .ok()
                        .map(|pos| &b.offsets[off_idx[pos]]);
                    let (lin, win) = found.map(|e| (e.linux, e.windows)).unwrap_or((None, None));
                    offsets_opt[i] = (lin, win);
                    let mine = if is_win { win } else { lin };
                    if win.is_none() {
                        unresolved_win_count += 1;
                    }
                    if mine.is_none() {
                        missing_os_count += 1;
                    }
                    offsets[i] = mine.unwrap_or(0);
                }
            }

            if !b.rvas.is_empty() {
                let mut rva_idx: Vec<usize> = (0..b.rvas.len()).collect();
                rva_idx.sort_by(|&a, &c| b.rvas[a].name.cmp(&b.rvas[c].name));
                for (i, meta) in SYM_META.iter().enumerate() {
                    let lname = meta.linux_name.as_bytes();
                    if let Ok(pos) = rva_idx.binary_search_by(|&idx| b.rvas[idx].name.as_slice().cmp(lname)) {
                        rvas[i] = b.rvas[rva_idx[pos]].value;
                    }
                }
            }
            if !b.lvas.is_empty() {
                let mut lva_idx: Vec<usize> = (0..b.lvas.len()).collect();
                lva_idx.sort_by(|&a, &c| b.lvas[a].name.cmp(&b.lvas[c].name));
                for (i, meta) in SYM_META.iter().enumerate() {
                    let lname = meta.linux_name.as_bytes();
                    if let Ok(pos) = lva_idx.binary_search_by(|&idx| b.lvas[idx].name.as_slice().cmp(lname)) {
                        lvas[i] = b.lvas[lva_idx[pos]].value;
                    }
                }
            }
        } else {
            if is_win {
                missing_os_count = LAYOUT_META.len();
            } else {
                missing_os_count = LAYOUT_META.len();
            }
            unresolved_win_count = LAYOUT_META.len();
        }

        Self {
            builds,
            current_index,
            identity,
            offsets,
            offsets_opt,
            rvas,
            lvas,
            unresolved_win_count,
            missing_os_count,
        }
    }

    #[inline]
    pub fn current(&self) -> Option<&ParsedBuild> {
        self.current_index.map(|idx| &self.builds[idx])
    }

    #[inline]
    pub fn is_key_ok(&self) -> bool {
        self.current_index.is_some()
    }

    #[inline]
    pub fn offset(&self, id: LayoutId) -> isize {
        self.offsets[id as usize] as isize
    }

    #[inline]
    pub fn offset_pair(&self, id: LayoutId) -> (Option<i32>, Option<i32>) {
        self.offsets_opt[id as usize]
    }

    #[inline]
    fn has_offset_idx(&self, idx: usize) -> bool {
        if !self.is_key_ok() {
            return false;
        }
        let Some(&(lin, win)) = self.offsets_opt.get(idx) else {
            return false;
        };
        if cfg!(target_os = "windows") {
            win.is_some()
        } else {
            lin.is_some()
        }
    }

    #[inline]
    pub fn has_offset(&self, id: LayoutId) -> bool {
        self.has_offset_idx(id as usize)
    }

    pub fn require_classes(&self, classes: &[&str]) -> bool {
        if !self.is_key_ok() {
            return false;
        }
        for (i, meta) in crate::engine::engine_gen::LAYOUT_META.iter().enumerate() {
            if !classes.is_empty() && !classes.contains(&meta.class_name) {
                continue;
            }
            if !self.has_offset_idx(i) {
                return false;
            }
        }
        true
    }

    /// Validate a live engine instance against every non-embedded probed layout field registered for `cls`.
    ///
    /// # Safety
    /// When non-null, `base` must point to a valid instance (or readable test fixture) of `cls`.
    pub unsafe fn probe_class_ptr(&self, cls: &str, base: *const u8) -> bool {
        if base.is_null() || !self.is_key_ok() {
            return false;
        }
        for (i, meta) in crate::engine::engine_gen::LAYOUT_META.iter().enumerate() {
            if meta.class_name != cls
                || meta.embedded
                || meta.probe == crate::engine::engine_gen::ProbeKind::None
            {
                continue;
            }
            let Some(&(lin, win)) = self.offsets_opt.get(i) else {
                return false;
            };
            let Some(off) = (if cfg!(target_os = "windows") { win } else { lin }) else {
                return false;
            };
            if off < 0 {
                return false;
            }
            let off = off as usize;
            match meta.probe {
                crate::engine::engine_gen::ProbeKind::None => {}
                crate::engine::engine_gen::ProbeKind::Byte01 => {
                    let v = unsafe { base.add(off).cast::<u32>().read_unaligned() };
                    if (v & !1u32) != 0 {
                        return false;
                    }
                }
                crate::engine::engine_gen::ProbeKind::Bool8 => {
                    let b = unsafe { base.add(off).read() };
                    if (b & !1u8) != 0 {
                        return false;
                    }
                }
                crate::engine::engine_gen::ProbeKind::VtblSlot => {
                    let vtbl = unsafe { base.cast::<*const u8>().read_unaligned() };
                    if vtbl.is_null() {
                        return false;
                    }
                    let slot = unsafe {
                        vtbl.add(off).cast::<*const u8>().read_unaligned() as usize as u64
                    };
                    if self.identity.image_lo >= self.identity.image_hi
                        || slot < self.identity.image_lo
                        || slot >= self.identity.image_hi
                    {
                        return false;
                    }
                }
            }
        }
        true
    }

    /// Address wrapper for [`Self::probe_class_ptr`].
    ///
    /// # Safety
    /// When non-zero, `obj` must point to a valid instance of `cls`.
    pub unsafe fn probe_class(&self, cls: &str, obj: usize) -> bool {
        if obj == 0 {
            return false;
        }
        unsafe { self.probe_class_ptr(cls, core::ptr::with_exposed_provenance::<u8>(obj)) }
    }

    #[inline]
    pub fn rva(&self, id: SymId) -> i32 {
        self.rvas[id as usize]
    }

    #[inline]
    pub fn lva(&self, id: SymId) -> i32 {
        self.lvas[id as usize]
    }

    /// Look up raw active-OS offset by `(class_name, field_name)` matching `ClientBuilds.Offset`.
    pub fn offset_by_name(&self, cls: &[u8], field: &[u8]) -> (Option<i32>, Option<i32>) {
        let Some(b) = self.current() else {
            return (None, None);
        };
        for e in &b.offsets {
            if e.class_name.as_slice() == cls && e.field_name.as_slice() == field {
                return (e.linux, e.windows);
            }
        }
        (None, None)
    }

    pub fn rva_by_name(&self, linux: &[u8]) -> i32 {
        let Some(b) = self.current() else {
            return 0;
        };
        for e in &b.rvas {
            if e.name.as_slice() == linux {
                return e.value;
            }
        }
        0
    }

    pub fn lva_by_name(&self, linux: &[u8]) -> i32 {
        let Some(b) = self.current() else {
            return 0;
        };
        for e in &b.lvas {
            if e.name.as_slice() == linux {
                return e.value;
            }
        }
        0
    }

    pub fn known_summary(&self) -> String {
        if self.builds.is_empty() {
            return String::from("none");
        }
        let is_win = cfg!(target_os = "windows");
        let mut out = String::new();
        for (idx, b) in self.builds.iter().enumerate() {
            if idx > 0 {
                out.push_str(", ");
            }
            let name = core::str::from_utf8(&b.name).unwrap_or("");
            let key_bytes = if is_win { &b.windows_key } else { &b.linux_key };
            let key = core::str::from_utf8(key_bytes).unwrap_or("");
            out.push_str(name);
            out.push_str(" (");
            out.push_str(key);
            out.push(')');
        }
        out
    }

    pub fn current_name(&self) -> &str {
        self.current()
            .and_then(|b| core::str::from_utf8(&b.name).ok())
            .unwrap_or("")
    }

    pub fn current_stamp(&self) -> u32 {
        self.current().map(|b| b.stamp).unwrap_or(0)
    }
}

static GLOBAL_STATE: AtomicU8 = AtomicU8::new(0);
static GLOBAL_PTR: AtomicPtr<BuildRegistry> = AtomicPtr::new(core::ptr::null_mut());

/// Lazily initialized singleton build registry safe before `ServiceHost.Run()`.
pub fn global() -> &'static BuildRegistry {
    if GLOBAL_STATE.load(Ordering::Acquire) == 2 {
        return unsafe { &*GLOBAL_PTR.load(Ordering::Acquire) };
    }
    if GLOBAL_STATE
        .compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire)
        .is_ok()
    {
        #[cfg(miri)]
        let loaded = BuildRegistry::from_sources_with_id(&[], detect_image_identity());
        #[cfg(not(miri))]
        let loaded = BuildRegistry::from_embedded_with_id(detect_image_identity());
        let reg = Box::into_raw(Box::new(loaded));
        GLOBAL_PTR.store(reg, Ordering::Release);
        GLOBAL_STATE.store(2, Ordering::Release);
        return unsafe { &*reg };
    }
    while GLOBAL_STATE.load(Ordering::Acquire) != 2 {
        core::hint::spin_loop();
    }
    unsafe { &*GLOBAL_PTR.load(Ordering::Acquire) }
}

/// Active-OS byte offset of `id`, or `0` if unresolved or no matching build.
#[inline]
pub fn offset(id: LayoutId) -> isize {
    global().offset(id)
}

#[inline]
pub fn has_offset(id: LayoutId) -> bool {
    global().has_offset(id)
}

#[inline]
pub fn require_classes(classes: &[&str]) -> bool {
    global().require_classes(classes)
}

#[inline]
pub fn rva(id: SymId) -> i32 {
    global().rva(id)
}

#[inline]
pub fn lva(id: SymId) -> i32 {
    global().lva(id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_embedded_build_tables_and_matches_key() {
        assert!(!EMBEDDED_BUILDS.is_empty());
        let id = ImageIdentity {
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
        #[cfg(not(miri))]
        let reg = BuildRegistry::from_embedded_with_id(id);
        #[cfg(miri)]
        let reg = BuildRegistry::from_sources_with_id(
            &[(
                "builds/8193.37-17.tsv",
                "name\t8193.37-17\n\
                 linux\t3e2500a82e0c32008d24c3e74bbff3021da5e1b7\n\
                 windows\t29431F05E0F2461A8BECCFC9E80D8F271\n\
                 stamp\t0x68e408bc\n\
                 offset\tCClientExoApp\tinternal\t0x8\t0x8\n",
            )],
            id,
        );
        assert!(reg.is_key_ok());
        assert_eq!(reg.current_name(), "8193.37-17");
        assert_eq!(reg.current_stamp(), 0x68E4_08BC);
        assert!(reg.current().unwrap().errors.is_empty());
        let app_off = reg.offset(LayoutId::ExoAppInternal);
        assert!(app_off > 0);
        #[cfg(not(miri))]
        assert_eq!(reg.missing_os_count, 0);
    }

    #[test]
    fn has_offset_require_classes_and_probe_class_miri_safe() {
        let mut id = ImageIdentity {
            key: String::from(if cfg!(target_os = "windows") {
                "WKEY"
            } else {
                "lkey"
            }),
            image_lo: 0x0040_0000,
            image_hi: 0x0400_0000,
            pe_stamp: 0x1234,
            base: 0x0040_0000,
        };
        let tsv = "\
name\ttest-build\n\
linux\tlkey\n\
windows\tWKEY\n\
stamp\t0x1234\n\
offset\tCClientExoApp\tinternal\t0x0\t0x0\n\
offset\tCNWCArea\tresRef\t-\t-\n\
offset\tCExoInputInternal\tdescLists\t0x0\t0x0\n\
offset\tCExoInputInternal\tkeyScancodes\t0x4\t0x4\n\
offset\tCExoInputInternal\tshiftHeld\t0x8\t0x8\n\
offset\tCExoInputInternal\tctrlHeld\t0xc\t0xc\n\
offset\tGob\tvtbl.Delete\t0x0\t0x0\n\
offset\tGob\tvtbl.SetColorShifting\t0x8\t0x8\n\
offset\tGob\tvtbl.PlayAnimation\t0x10\t0x10\n\
offset\tGob\twindSource\t0x8\t0x8\n";
        let reg = BuildRegistry::from_sources_with_id(&[("builds/t.tsv", tsv)], id.clone());
        assert!(reg.is_key_ok());
        // Offset 0x0 is valid, `-` is missing.
        assert!(reg.has_offset(LayoutId::ExoAppInternal));
        assert!(!reg.has_offset(LayoutId::AreaResRef));
        assert!(reg.require_classes(&["CClientExoApp", "CExoInputInternal"]));
        assert!(!reg.require_classes(&["CNWCArea"]));
        assert!(!reg.require_classes(&[]));

        // Unknown build key rejects everything.
        id.key = String::from("other");
        id.pe_stamp = 0;
        let bad_reg = BuildRegistry::from_sources_with_id(&[("builds/t.tsv", tsv)], id);
        assert!(!bad_reg.is_key_ok());
        assert!(!bad_reg.has_offset(LayoutId::ExoAppInternal));
        assert!(!bad_reg.require_classes(&["CExoInputInternal"]));

        unsafe {
            // Byte01 probe on CExoInputInternal.
            let mut input_ok = [0u32; 4];
            input_ok[2] = 1;
            input_ok[3] = 0;
            assert!(reg.probe_class_ptr("CExoInputInternal", (&raw const input_ok).cast::<u8>()));
            input_ok[2] = 2;
            assert!(!reg.probe_class_ptr("CExoInputInternal", (&raw const input_ok).cast::<u8>()));
            assert!(!reg.probe_class("CExoInputInternal", 0));

            // VtblSlot + Bool8 probe on Gob (neighbouring bytes at +0x9..+0xb hold non-0/1 padding!).
            let in_image = core::ptr::without_provenance::<u8>(0x0045_0000);
            let vtbl: [*const u8; 3] = [in_image, in_image, in_image];
            #[repr(C)]
            struct FakeGob {
                vtbl: *const *const u8,
                pad: [u8; 4],
            }
            let mut gob = FakeGob {
                vtbl: vtbl.as_ptr(),
                pad: [1, 0xAB, 0xCD, 0xEF],
            };
            assert!(reg.probe_class_ptr("Gob", (&raw const gob).cast::<u8>()));

            // Bool8 == 2 fails.
            gob.pad[0] = 2;
            assert!(!reg.probe_class_ptr("Gob", (&raw const gob).cast::<u8>()));
            gob.pad[0] = 0;

            // Out-of-image vtable slot fails.
            let vtbl_bad = [
                in_image,
                core::ptr::without_provenance::<u8>(0x0500_0000),
                in_image,
            ];
            gob.vtbl = vtbl_bad.as_ptr();
            assert!(!reg.probe_class_ptr("Gob", (&raw const gob).cast::<u8>()));

            // Null vtable fails.
            gob.vtbl = core::ptr::null();
            assert!(!reg.probe_class_ptr("Gob", (&raw const gob).cast::<u8>()));
        }
    }
}
