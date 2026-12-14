use alloc::boxed::Box;
use cx_core::alloy::assets::model_cache::{
    BeginChainOutcome, DelRefOutcome, EvictOutcome, LinkSuperOutcome, MAX_MODEL_BYTES, ModelTable,
    strcasecmp_ascii,
};

use crate::bytes_from_raw;

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_strcasecmp(
    a: *const u8,
    a_len: usize,
    b: *const u8,
    b_len: usize,
) -> i32 {
    let sa = unsafe { bytes_from_raw(a, a_len) };
    let sb = unsafe { bytes_from_raw(b, b_len) };
    strcasecmp_ascii(sa, sb)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_model_table_new() -> *mut ModelTable {
    Box::into_raw(Box::new(ModelTable::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_free(t: *mut ModelTable) {
    if !t.is_null() {
        unsafe {
            drop(Box::from_raw(t));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_clear(t: *mut ModelTable) {
    if !t.is_null() {
        unsafe {
            (*t).clear();
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_resident(t: *const ModelTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).sorted.len() as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_sorted_slot(t: *const ModelTable, idx: i32) -> i32 {
    if t.is_null() || idx < 0 {
        return -1;
    }
    let tbl = unsafe { &*t };
    let i = idx as usize;
    if i >= tbl.sorted.len() {
        -1
    } else {
        tbl.sorted[i] as i32
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_bytes(t: *const ModelTable) -> i64 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).total_bytes }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_idle_bytes(t: *const ModelTable) -> i64 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).idle_bytes }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_loaders(t: *const ModelTable) -> i32 {
    if t.is_null() {
        return 0;
    }
    unsafe { (*t).loaders }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_refs(t: *const ModelTable, slot: i32) -> i32 {
    if t.is_null() || slot < 0 {
        return 0;
    }
    let tbl = unsafe { &*t };
    let s = slot as usize;
    if s >= tbl.live.len() || !tbl.live[s] {
        0
    } else {
        tbl.refs[s]
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_depth(t: *const ModelTable, slot: i32) -> i32 {
    if t.is_null() || slot < 0 {
        return -1;
    }
    let tbl = unsafe { &*t };
    let s = slot as usize;
    if s >= tbl.live.len() || !tbl.live[s] {
        -1
    } else {
        tbl.depth[s]
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_is_live(t: *const ModelTable, slot: i32) -> i32 {
    if t.is_null() || slot < 0 {
        return 0;
    }
    let tbl = unsafe { &*t };
    let s = slot as usize;
    if s < tbl.live.len() && tbl.live[s] { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_binary_search(
    t: *const ModelTable,
    name: *const u8,
    name_len: usize,
    lo: i32,
    hi: i32,
) -> i32 {
    if t.is_null() {
        return -1;
    }
    let slice = unsafe { bytes_from_raw(name, name_len) };
    unsafe { (*t).binary_search(slice, lo, hi) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_insert(
    t: *mut ModelTable,
    name: *const u8,
    name_len: usize,
    bytes: i64,
    drip: i64,
) -> i32 {
    if t.is_null() {
        return -1;
    }
    let slice = unsafe { bytes_from_raw(name, name_len) };
    let clamped = if bytes < 0 {
        0
    } else if bytes > MAX_MODEL_BYTES {
        MAX_MODEL_BYTES
    } else {
        bytes
    };
    unsafe { (*t).insert_model(slice.to_vec(), clamped, drip) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_acquire_ref(t: *mut ModelTable, slot: i32) {
    if t.is_null() || slot < 0 {
        return;
    }
    let tbl = unsafe { &mut *t };
    let s = slot as usize;
    if s < tbl.live.len() && tbl.live[s] && tbl.refs[s] < i32::MAX {
        tbl.acquire_slot_ref(s);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_add_ref(t: *mut ModelTable, slot: i32) {
    if t.is_null() || slot < 0 {
        return;
    }
    let tbl = unsafe { &mut *t };
    let s = slot as usize;
    if s < tbl.live.len() && tbl.live[s] && tbl.refs[s] < i32::MAX {
        tbl.add_ref(s);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_del_ref(
    t: *mut ModelTable,
    slot: i32,
    out: *mut DelRefOutcome,
) {
    let res = if t.is_null() || slot < 0 {
        DelRefOutcome {
            valid: 0,
            over_release: 0,
            became_idle: 0,
            should_evict: 0,
        }
    } else {
        unsafe { (*t).del_ref(slot as usize) }
    };
    if !out.is_null() {
        unsafe {
            *out = res;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_drop_loader_ref(
    t: *mut ModelTable,
    slot: i32,
    out: *mut DelRefOutcome,
) {
    let res = if t.is_null() || slot < 0 {
        DelRefOutcome {
            valid: 0,
            over_release: 0,
            became_idle: 0,
            should_evict: 0,
        }
    } else {
        let tbl = unsafe { &mut *t };
        let s = slot as usize;
        if s < tbl.live.len() && tbl.live[s] && tbl.loader[s] {
            tbl.drop_loader_ref(s)
        } else {
            DelRefOutcome {
                valid: 0,
                over_release: 0,
                became_idle: 0,
                should_evict: 0,
            }
        }
    };
    if !out.is_null() {
        unsafe {
            *out = res;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_find_expired_loader(
    t: *const ModelTable,
    drip: i64,
    grace: i64,
) -> i32 {
    if t.is_null() {
        return -1;
    }
    unsafe { (*t).find_expired_loader(drip, grace) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_detach_at(t: *mut ModelTable, sorted_idx: i32) -> i32 {
    if t.is_null() || sorted_idx < 0 {
        return 0;
    }
    let tbl = unsafe { &mut *t };
    let idx = sorted_idx as usize;
    if idx < tbl.sorted.len() && tbl.detach_at(idx) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_evict_slot(
    t: *mut ModelTable,
    slot: i32,
    out: *mut EvictOutcome,
) {
    let res = if t.is_null() || slot < 0 {
        EvictOutcome {
            evicted: 0,
            super_slot: -1,
        }
    } else {
        unsafe { (*t).evict_slot(slot as usize) }
    };
    if !out.is_null() {
        unsafe {
            *out = res;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_lru_victim(t: *const ModelTable) -> i32 {
    if t.is_null() {
        return -1;
    }
    unsafe { (*t).lru_victim() }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_begin_chain(
    t: *mut ModelTable,
    slot: i32,
    out: *mut BeginChainOutcome,
) {
    let res = if t.is_null() || slot < 0 {
        BeginChainOutcome { action: 0 }
    } else {
        let tbl = unsafe { &mut *t };
        let s = slot as usize;
        if s < tbl.live.len() && tbl.live[s] {
            tbl.begin_chain(s)
        } else {
            BeginChainOutcome { action: 0 }
        }
    };
    if !out.is_null() {
        unsafe {
            *out = res;
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_end_chain_guard(t: *mut ModelTable, slot: i32) {
    if t.is_null() || slot < 0 {
        return;
    }
    let tbl = unsafe { &mut *t };
    let s = slot as usize;
    if s < tbl.live.len() && tbl.chaining_depth > 0 {
        tbl.end_chain_guard(s);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_mark_chain_root(t: *mut ModelTable, slot: i32) {
    if t.is_null() || slot < 0 {
        return;
    }
    let tbl = unsafe { &mut *t };
    let s = slot as usize;
    if s < tbl.live.len() && tbl.live[s] {
        tbl.mark_chain_root(s);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_record_chain_miss(t: *mut ModelTable, slot: i32) -> i32 {
    if t.is_null() || slot < 0 {
        return 0;
    }
    let tbl = unsafe { &mut *t };
    let s = slot as usize;
    if s < tbl.live.len() && tbl.live[s] && tbl.record_chain_miss(s) {
        1
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_model_table_link_super(
    t: *mut ModelTable,
    slot: i32,
    sup_slot: i32,
    out: *mut LinkSuperOutcome,
) {
    let res = if t.is_null() || slot < 0 || sup_slot < 0 {
        LinkSuperOutcome {
            linked: 0,
            cycle: 0,
            depth: 0,
        }
    } else {
        let tbl = unsafe { &mut *t };
        let s = slot as usize;
        let sup = sup_slot as usize;
        if s < tbl.live.len() && tbl.live[s] && sup < tbl.live.len() && tbl.live[sup] {
            tbl.link_super(s, sup)
        } else {
            LinkSuperOutcome {
                linked: 0,
                cycle: 0,
                depth: 0,
            }
        }
    };
    if !out.is_null() {
        unsafe {
            *out = res;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_model_table_lifecycle_and_null_safe() {
        unsafe {
            assert_eq!(cxrs_model_table_resident(core::ptr::null()), 0);
            assert_eq!(cxrs_model_table_lru_victim(core::ptr::null()), -1);

            let t = cxrs_model_table_new();
            let a = b"base";
            let b = b"top";
            let sa = cxrs_model_table_insert(t, a.as_ptr(), a.len(), 2048, 1);
            let sb = cxrs_model_table_insert(t, b.as_ptr(), b.len(), 4096, 1);
            assert!(sa >= 0 && sb >= 0);
            assert_eq!(cxrs_model_table_resident(t), 2);
            assert_eq!(cxrs_model_table_loaders(t), 2);
            cxrs_model_table_acquire_ref(t, sa);
            cxrs_model_table_acquire_ref(t, sb);
            assert_eq!(cxrs_model_table_loaders(t), 0);

            let mut lk = LinkSuperOutcome {
                linked: 0,
                cycle: 0,
                depth: 0,
            };
            cxrs_model_table_link_super(t, sb, sa, &mut lk);
            assert_eq!((lk.linked, lk.cycle, lk.depth), (1, 0, 1));
            assert_eq!(cxrs_model_table_depth(t, sb), 1);

            let mut dr = DelRefOutcome {
                valid: 0,
                over_release: 0,
                became_idle: 0,
                should_evict: 0,
            };
            cxrs_model_table_del_ref(t, sb, &mut dr);
            assert_eq!(dr.became_idle, 1);
            assert_eq!(cxrs_model_table_lru_victim(t), sb);

            let mut ev = EvictOutcome {
                evicted: 0,
                super_slot: -1,
            };
            cxrs_model_table_evict_slot(t, sb, &mut ev);
            assert_eq!((ev.evicted, ev.super_slot), (1, sa));
            assert_eq!(cxrs_model_table_bytes(t), 2048);
            cxrs_model_table_free(t);
        }
    }
}
