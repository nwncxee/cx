use alloc::boxed::Box;
use cx_core::graphics::tex_table::{
    AcquireHitOutcome, AcquireNewOutcome, ContextLostOutcome, FailOutcome, HASH_MASK, HASH_SIZE,
    LandOutcome, MAX_SLOTS, PEND_FLIGHT, PreviewOutcome, ReleaseOutcome, ResetOutcome,
    RetireOutcome, STATE_FREE, TexTable, hash_bucket, key_of_utf16,
};

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_key_of(chars: *const u16, len: i32, cell: i32) -> u64 {
    let slice = if len <= 0 || chars.is_null() {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(chars, len as usize) }
    };
    key_of_utf16(slice, cell)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_resref_fold(
    chars: *const u16,
    char_len: i32,
    dst: *mut u8,
    dst_len: i32,
    max_bytes: i32,
) {
    if dst.is_null() || dst_len <= 0 {
        return;
    }
    let out = unsafe { core::slice::from_raw_parts_mut(dst, dst_len as usize) };
    out.fill(0);
    if chars.is_null() || char_len <= 0 || max_bytes <= 0 || dst_len <= 1 {
        return;
    }
    let src = unsafe { core::slice::from_raw_parts(chars, char_len as usize) };
    let n = src.len().min((dst_len as usize) - 1).min(max_bytes as usize);
    for i in 0..n {
        let mut c = src[i] as u32;
        if c >= 65 && c <= 90 {
            c += 32;
        }
        out[i] = c as u8;
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_tex_table_new() -> *mut TexTable {
    Box::into_raw(Box::new(TexTable::new()))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_table_free(table: *mut TexTable) {
    if !table.is_null() {
        unsafe {
            drop(Box::from_raw(table));
        }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_table_clone(table: *const TexTable) -> *mut TexTable {
    if table.is_null() {
        return core::ptr::null_mut();
    }
    let cloned = unsafe { (*table).clone() };
    Box::into_raw(Box::new(cloned))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_table_restore(dst: *mut TexTable, src: *const TexTable) {
    if dst.is_null() || src.is_null() {
        return;
    }
    unsafe {
        (*dst).clone_from(&*src);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_valid(table: *const TexTable, id: u32) -> i32 {
    if table.is_null() {
        return 0;
    }
    i32::from(unsafe { (*table).valid(id) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_current_image(
    table: *const TexTable,
    id: u32,
    revision: u32,
) -> i32 {
    if table.is_null() {
        return 0;
    }
    i32::from(unsafe { (*table).current_image(id, revision) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_check_arrival(
    table: *mut TexTable,
    id: u32,
    revision: u32,
) -> i32 {
    if table.is_null() {
        return 0;
    }
    i32::from(unsafe { (*table).check_arrival(id, revision) })
}

/// Probe open-addressed chain starting at `step_in` for `(key, cell)`.
/// Returns a candidate slot index `> 0` if `(key, cell)` matches (caller confirms resref equality
/// and resumes from `*next_step` on collision), or `0` on end-of-chain with `*first_free` set to
/// the first tombstone or empty bucket.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_probe_step(
    table: *const TexTable,
    key: u64,
    cell: i32,
    step_in: i32,
    first_free_in: i32,
    first_free_out: *mut i32,
    next_step_out: *mut i32,
) -> i32 {
    if table.is_null() || step_in < 0 {
        return 0;
    }
    let t = unsafe { &*table };
    let h = hash_bucket(key);
    let mut free = first_free_in;
    let mut step = step_in as usize;
    while step < HASH_SIZE {
        let b = (h + step) & HASH_MASK;
        let slot = t.hash[b];
        if slot == 0 {
            if free < 0 {
                free = b as i32;
            }
            if !first_free_out.is_null() {
                unsafe { *first_free_out = free };
            }
            if !next_step_out.is_null() {
                unsafe { *next_step_out = HASH_SIZE as i32 };
            }
            return 0;
        }
        if slot > 0 {
            let s = slot as usize;
            if s < MAX_SLOTS && t.key[s] == key && t.state[s] != STATE_FREE && t.cell[s] == cell {
                if !first_free_out.is_null() {
                    unsafe { *first_free_out = free };
                }
                if !next_step_out.is_null() {
                    unsafe { *next_step_out = (step + 1) as i32 };
                }
                return slot;
            }
        } else if free < 0 {
            free = b as i32;
        }
        step += 1;
    }
    if !first_free_out.is_null() {
        unsafe { *first_free_out = free };
    }
    if !next_step_out.is_null() {
        unsafe { *next_step_out = HASH_SIZE as i32 };
    }
    0
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_acquire_hit(
    table: *mut TexTable,
    slot: i32,
    now_ms: i64,
    out: *mut AcquireHitOutcome,
) {
    if table.is_null() || out.is_null() || slot <= 0 {
        return;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s >= t.high || t.state[s] == STATE_FREE || t.refs[s] == i32::MAX {
        return;
    }
    let res = t.acquire_hit(s, now_ms);
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_acquire_new(
    table: *mut TexTable,
    key: u64,
    cell: i32,
    bucket: i32,
    out: *mut AcquireNewOutcome,
) {
    if table.is_null() || out.is_null() || bucket < 0 || (bucket as usize) >= HASH_SIZE {
        return;
    }
    let t = unsafe { &mut *table };
    let b = bucket as usize;
    if t.hash[b] > 0 {
        return;
    }
    let res = t.acquire_new(key, cell, b);
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_release(
    table: *mut TexTable,
    id: u32,
    out: *mut ReleaseOutcome,
) {
    if table.is_null() || out.is_null() {
        return;
    }
    let res = unsafe { (*table).release(id) };
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_land(
    table: *mut TexTable,
    id: u32,
    bytes: i64,
    has_handle: i32,
    out: *mut LandOutcome,
) {
    if table.is_null() || out.is_null() || bytes < 0 {
        return;
    }
    let t = unsafe { &mut *table };
    if t.resident_bytes.saturating_add(t.idle_bytes) > i64::MAX - bytes {
        return;
    }
    let res = t.land(id, bytes, has_handle != 0);
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_land_preview(
    table: *mut TexTable,
    id: u32,
    has_handle: i32,
    out: *mut PreviewOutcome,
) {
    if table.is_null() || out.is_null() {
        return;
    }
    let res = unsafe { (*table).land_preview(id, has_handle != 0) };
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_fail(
    table: *mut TexTable,
    slot: i32,
    retry_at: i64,
    out: *mut FailOutcome,
) {
    if table.is_null() || out.is_null() || slot <= 0 {
        return;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s >= t.high {
        return;
    }
    let res = t.fail(s, retry_at);
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_retry_failed(table: *mut TexTable, id: u32, now_ms: i64) -> u8 {
    if table.is_null() {
        return 0;
    }
    unsafe { (*table).retry_failed(id, now_ms) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_retire(
    table: *mut TexTable,
    slot: i32,
    out: *mut RetireOutcome,
) {
    if table.is_null() || out.is_null() || slot <= 0 {
        return;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s >= t.high || t.state[s] == STATE_FREE {
        unsafe {
            *out = RetireOutcome {
                retired: 0,
                drop_handle: 0,
                drop_name: 0,
            };
        }
        return;
    }
    let res = t.retire(s);
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_detach(table: *mut TexTable, slot: i32) {
    if table.is_null() || slot <= 0 {
        return;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s >= t.high || t.state[s] == STATE_FREE || t.state[s] == cx_core::graphics::tex_table::STATE_IDLE || t.detached[s] {
        return;
    }
    t.detach(s);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_drop_handle(table: *mut TexTable, slot: i32) -> i32 {
    if table.is_null() || slot <= 0 {
        return 0;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s >= t.high || t.state[s] == STATE_FREE {
        return 0;
    }
    i32::from(t.drop_handle(s))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_reset_slot(
    table: *mut TexTable,
    slot: i32,
    out: *mut ResetOutcome,
) {
    if table.is_null() || out.is_null() || slot <= 0 {
        return;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s >= t.high || t.state[s] == STATE_FREE {
        return;
    }
    let res = t.reset_slot(s);
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_context_lost_slot(
    table: *mut TexTable,
    slot: i32,
    out: *mut ContextLostOutcome,
) {
    if table.is_null() || out.is_null() || slot <= 0 {
        return;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s >= t.high {
        return;
    }
    let res = t.context_lost_slot(s);
    unsafe { *out = res };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_publish_clone(
    table: *mut TexTable,
    slot: i32,
    same_name: i32,
    has_fresh_handle: i32,
) -> i32 {
    if table.is_null() || slot <= 0 {
        return 0;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s >= t.high {
        return 0;
    }
    i32::from(t.publish_clone(s, same_name != 0, has_fresh_handle != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_rewind_to(table: *mut TexTable, mark: i32) -> i32 {
    if table.is_null() || mark < 1 {
        return 0;
    }
    i32::from(unsafe { (*table).rewind_to(mark as usize) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_slots_short(table: *const TexTable, want: i32) -> i32 {
    if table.is_null() || want <= 0 {
        return 0;
    }
    i32::from(unsafe { (*table).slots_short(want) })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_set_pend(table: *mut TexTable, slot: i32, pend: u8) {
    if table.is_null() || slot <= 0 || pend > PEND_FLIGHT {
        return;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s < t.high && t.state[s] != STATE_FREE {
        t.pend[s] = pend;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_get_pend(table: *const TexTable, slot: i32) -> u8 {
    if table.is_null() || slot <= 0 || (slot as usize) >= MAX_SLOTS {
        return 0;
    }
    let t = unsafe { &*table };
    t.pend[slot as usize]
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_set_handle_flag_for_check(
    table: *mut TexTable,
    slot: i32,
    has_handle: i32,
) {
    if table.is_null() || slot <= 0 {
        return;
    }
    let t = unsafe { &mut *table };
    let s = slot as usize;
    if s < t.high && t.state[s] != STATE_FREE && t.state[s] != cx_core::graphics::tex_table::STATE_IDLE {
        t.has_handle[s] = has_handle != 0;
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_bump_serial(table: *mut TexTable) -> i32 {
    if table.is_null() {
        return 0;
    }
    let t = unsafe { &mut *table };
    t.bump_serial()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_high(table: *const TexTable) -> i32 {
    if table.is_null() { 1 } else { unsafe { (*table).high as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_live(table: *const TexTable) -> i32 {
    if table.is_null() { 0 } else { unsafe { (*table).live as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_has_free(table: *const TexTable) -> i32 {
    if table.is_null() { 0 } else { i32::from(!unsafe { (*table).free_list.is_empty() }) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_idle_head(table: *const TexTable) -> i32 {
    if table.is_null() { -1 } else { unsafe { (*table).idle.head } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_idle_tail(table: *const TexTable) -> i32 {
    if table.is_null() { -1 } else { unsafe { (*table).idle.tail } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_resident_bytes(table: *const TexTable) -> i64 {
    if table.is_null() { 0 } else { unsafe { (*table).resident_bytes } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_idle_bytes(table: *const TexTable) -> i64 {
    if table.is_null() { 0 } else { unsafe { (*table).idle_bytes } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_peak_bytes(table: *const TexTable) -> i64 {
    if table.is_null() { 0 } else { unsafe { (*table).peak_bytes } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_table_serial(table: *const TexTable) -> i32 {
    if table.is_null() { 1 } else { unsafe { (*table).table_serial } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_slot_gen(table: *const TexTable, slot: i32) -> u32 {
    if table.is_null() || slot < 0 || (slot as usize) >= MAX_SLOTS {
        return 0;
    }
    let t = unsafe { &*table };
    t.slot_gen[slot as usize]
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_slot_state(table: *const TexTable, slot: i32) -> u8 {
    if table.is_null() || slot < 0 || (slot as usize) >= MAX_SLOTS {
        return 0;
    }
    let t = unsafe { &*table };
    t.state[slot as usize]
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_slot_refs(table: *const TexTable, slot: i32) -> i32 {
    if table.is_null() || slot < 0 || (slot as usize) >= MAX_SLOTS {
        return 0;
    }
    let t = unsafe { &*table };
    t.refs[slot as usize]
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_slot_bytes(table: *const TexTable, slot: i32) -> i64 {
    if table.is_null() || slot < 0 || (slot as usize) >= MAX_SLOTS {
        return 0;
    }
    let t = unsafe { &*table };
    t.bytes[slot as usize]
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_slot_revision(table: *const TexTable, slot: i32) -> u32 {
    if table.is_null() || slot < 0 || (slot as usize) >= MAX_SLOTS {
        return 0;
    }
    let t = unsafe { &*table };
    t.image_revision[slot as usize]
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_tex_slot_detached(table: *const TexTable, slot: i32) -> i32 {
    if table.is_null() || slot < 0 || (slot as usize) >= MAX_SLOTS {
        return 0;
    }
    let t = unsafe { &*table };
    i32::from(t.detached[slot as usize])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ffi_tex_table_roundtrip_clone_and_null_safe() {
        unsafe {
            cxrs_tex_table_free(core::ptr::null_mut());
            assert_eq!(cxrs_tex_valid(core::ptr::null(), 1), 0);
            let t = cxrs_tex_table_new();
            assert!(!t.is_null());

            let name: [u16; 5] = [b'T' as u16, b'E' as u16, b'X' as u16, b'0' as u16, b'5' as u16];
            let mut folded = [0xFFu8; 17];
            cxrs_tex_resref_fold(name.as_ptr(), 5, folded.as_mut_ptr(), 17, 16);
            assert_eq!(&folded[..6], b"tex05\0");

            let key = cxrs_tex_key_of(name.as_ptr(), 5, 0);
            let mut free_bucket: i32 = -1;
            let mut next_step: i32 = 0;
            assert_eq!(cxrs_tex_probe_step(t, key, 0, 0, -1, &mut free_bucket, &mut next_step), 0);
            assert!(free_bucket >= 0);

            let snap = cxrs_tex_table_clone(t);
            let mut acq = AcquireNewOutcome {
                tex_id: 0, slot: -1, evicted_slot: -1, evicted_had_name: 0, evicted_had_handle: 0, ok: 0,
            };
            cxrs_tex_acquire_new(t, key, 0, free_bucket, &mut acq);
            assert_eq!(acq.ok, 1);
            assert_eq!(cxrs_tex_valid(t, acq.tex_id), 1);

            cxrs_tex_table_restore(t, snap);
            cxrs_tex_table_free(snap);
            assert_eq!(cxrs_tex_valid(t, acq.tex_id), 0);
            assert_eq!(cxrs_tex_high(t), 1);
            cxrs_tex_table_free(t);
        }
    }

    #[test]
    fn ffi_bump_serial_is_the_table_serial_and_null_safe() {
        unsafe {
            assert_eq!(cxrs_tex_bump_serial(core::ptr::null_mut()), 0);
            let t = cxrs_tex_table_new();
            let s0 = cxrs_tex_table_serial(t);
            let s1 = cxrs_tex_bump_serial(t);
            assert_eq!(s1, s0.wrapping_add(1));
            assert_eq!(cxrs_tex_table_serial(t), s1);
            cxrs_tex_table_free(t);
        }
    }
}
