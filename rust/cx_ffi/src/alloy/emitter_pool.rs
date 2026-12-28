use alloc::boxed::Box;
use cx_core::alloy::sims::emitter_pool::{
    draw_key_before, order_round_gas, round_block_size, sort_draw_keys, DrawKey, EmitterPool, FindOutcome,
    GrowOutcome, FIND_FULL, RESERVE_FAIL,
};
use cx_core::alloy::db::mesh_bvh::f32_bits_to_ord;

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_emitter_pool_new(
    max_emitters: i32,
    max_parts: i32,
    min_slots: u32,
    max_slots: u32,
) -> *mut EmitterPool {
    let me = if max_emitters <= 0 { 1 } else { max_emitters as usize };
    let mp = if max_parts < 0 { 0 } else { max_parts as usize };
    Box::into_raw(Box::new(EmitterPool::new(me, mp, min_slots, max_slots)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_free(p: *mut EmitterPool) {
    if !p.is_null() {
        unsafe { drop(Box::from_raw(p)); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_set_frame(p: *mut EmitterPool, frame: i32) {
    if !p.is_null() {
        unsafe { (*p).frame = frame; }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_tab_n(p: *const EmitterPool) -> i32 {
    if p.is_null() { 0 } else { unsafe { (*p).tab_n as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_arena_cap(p: *const EmitterPool) -> i32 {
    if p.is_null() { 0 } else { unsafe { (*p).arena_cap as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_slot_top(p: *const EmitterPool) -> i32 {
    if p.is_null() { 0 } else { unsafe { (*p).slot_top as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_map_entry(p: *const EmitterPool, part: i32) -> i32 {
    if p.is_null() || part < 0 {
        return 0;
    }
    let pool = unsafe { &*p };
    let idx = part as usize;
    if idx >= pool.slot_of_part.len() { 0 } else { pool.slot_of_part[idx] as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_set_map_raw(
    p: *mut EmitterPool,
    part: i32,
    val: i32,
) {
    if !p.is_null() && part >= 0 && val >= 0 {
        unsafe { (*p).set_map_raw(part as usize, val as u32); }
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_find_db(
    p: *mut EmitterPool,
    part: i32,
    slot_gen: u32,
    out: *mut FindOutcome,
) -> i32 {
    let res = if p.is_null() || part < 0 {
        FindOutcome { action: FIND_FULL, _pad0: 0, _pad1: 0, _pad2: 0, slot: -1 }
    } else {
        unsafe { (*p).find_db(part, slot_gen) }
    };
    if !out.is_null() {
        unsafe { *out = res; }
    }
    res.slot
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_forget_part(p: *mut EmitterPool, part: i32) -> i32 {
    if p.is_null() || part < 0 {
        return -1;
    }
    unsafe { (*p).forget_part(part) }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_reset_slot(p: *mut EmitterPool, slot: i32) {
    if p.is_null() || slot < 0 {
        return;
    }
    let pool = unsafe { &mut *p };
    if (slot as usize) < pool.tab_n {
        pool.reset_slot(slot as usize);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_grow_slot(
    p: *mut EmitterPool,
    slot: i32,
    want_raw: i32,
    out: *mut GrowOutcome,
) -> u8 {
    let res = if p.is_null() || slot < 0 {
        GrowOutcome {
            status: RESERVE_FAIL, capped: 0, _pad0: 0, _pad1: 0,
            arena_cap: 0, old_base: 0, old_cap: 0, old_live: 0, new_base: 0, new_cap: 0,
        }
    } else {
        let pool = unsafe { &mut *p };
        if (slot as usize) >= pool.tab_n {
            GrowOutcome {
                status: RESERVE_FAIL, capped: 0, _pad0: 0, _pad1: 0,
                arena_cap: pool.arena_cap, old_base: 0, old_cap: 0, old_live: 0, new_base: 0, new_cap: 0,
            }
        } else {
            pool.grow_slot(slot as usize, want_raw)
        }
    };
    if !out.is_null() {
        unsafe { *out = res; }
    }
    res.status
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_free_count(p: *const EmitterPool) -> i32 {
    if p.is_null() { 0 } else { unsafe { (*p).free_count() as i32 } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_sync_arena_cap(p: *mut EmitterPool, cap: u32) -> i32 {
    if p.is_null() {
        return 0;
    }
    let pool = unsafe { &mut *p };
    if cap > pool.max_slots {
        return 0;
    }
    if pool.sync_arena_cap(cap) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_reserve_arena(p: *mut EmitterPool, want: u32) -> u8 {
    if p.is_null() {
        return RESERVE_FAIL;
    }
    let pool = unsafe { &mut *p };
    if want > pool.max_slots {
        return RESERVE_FAIL;
    }
    pool.reserve_arena(want)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_set_live(p: *mut EmitterPool, slot: i32, live: i32) {
    if p.is_null() || slot < 0 {
        return;
    }
    let pool = unsafe { &mut *p };
    if (slot as usize) < pool.tab_n {
        let clamped = if live < 0 { 0 } else { live as u32 };
        pool.set_live(slot as usize, clamped);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_touch_seen(p: *mut EmitterPool, slot: i32) {
    if p.is_null() || slot < 0 {
        return;
    }
    let pool = unsafe { &mut *p };
    if (slot as usize) < pool.tab_n {
        pool.touch_seen(slot as usize);
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_reclaim_one(p: *mut EmitterPool) -> i32 {
    if p.is_null() { -1 } else { unsafe { (*p).reclaim_one() } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_reset_all(p: *mut EmitterPool) {
    if !p.is_null() {
        unsafe { (*p).reset_all(); }
    }
}

/// Ensure slot `slot` exists inside `0..tab_n` for self-check fixtures (`Slot0`).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_pool_seed_slot(p: *mut EmitterPool, slot: i32, part: i32) {
    if p.is_null() || slot < 0 {
        return;
    }
    let pool = unsafe { &mut *p };
    let s = slot as usize;
    if s >= pool.max_emitters {
        return;
    }
    pool.ensure_slots(s + 1);
    if s >= pool.tab_n {
        pool.tab_n = s + 1;
    }
    pool.reset_slot(s);
    if part >= 0 {
        // Maintain parts_unique by clearing any previous slot holding `part`.
        pool.forget_part(part);
        pool.slots[s].part = part;
        let idx = part as usize;
        if idx < pool.slot_of_part.len() {
            pool.slot_of_part[idx] = (s as u32) + 1;
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_emitter_round_block(want: i32, max_slots: u32) -> u32 {
    let ms = if max_slots == 0 {
        1
    } else if max_slots > 0x4000_0000 {
        0x4000_0000
    } else {
        max_slots
    };
    round_block_size(want, ms)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_emitter_dist_ord(dist: f32) -> u32 {
    f32_bits_to_ord(dist.to_bits())
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_draw_key_before(a: *const DrawKey, b: *const DrawKey) -> i32 {
    if a.is_null() || b.is_null() {
        return 0;
    }
    if draw_key_before(unsafe { *a }, unsafe { *b }) { 1 } else { 0 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_sort_draw_keys(keys: *mut DrawKey, count: usize) {
    if keys.is_null() || count <= 1 {
        return;
    }
    let slice = unsafe { core::slice::from_raw_parts_mut(keys, count) };
    sort_draw_keys(slice);
}

/// [`order_round_gas`] over `count` keys; 1 where there is gas among them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_order_round_gas(keys: *mut DrawKey, count: usize) -> i32 {
    if keys.is_null() || count == 0 {
        return 0;
    }
    order_round_gas(unsafe { core::slice::from_raw_parts_mut(keys, count) }) as i32
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::alloy::sims::emitter_pool::{FIND_HIT, FIND_NEW, RESERVE_GREW, RESERVE_OK};

    #[test]
    fn miri_emitter_pool_and_sort() {
        unsafe {
            let p = cxrs_emitter_pool_new(512, 512, 8, 64);
            cxrs_emitter_pool_set_frame(p, 5);
            let mut fo = FindOutcome { action: 0, _pad0: 0, _pad1: 0, _pad2: 0, slot: -1 };
            assert_eq!(cxrs_emitter_pool_find_db(p, 3, 1, &mut fo), 0);
            assert_eq!(fo.action, FIND_NEW);
            assert_eq!(cxrs_emitter_pool_map_entry(p, 3), 1);

            cxrs_emitter_pool_set_map_raw(p, 3, 0);
            assert_eq!(cxrs_emitter_pool_find_db(p, 3, 1, &mut fo), 0);
            assert_eq!(fo.action, FIND_HIT);
            assert_eq!(cxrs_emitter_pool_map_entry(p, 3), 1);

            let mut go = GrowOutcome {
                status: 0, capped: 0, _pad0: 0, _pad1: 0,
                arena_cap: 0, old_base: 0, old_cap: 0, old_live: 0, new_base: 0, new_cap: 0,
            };
            assert_eq!(cxrs_emitter_pool_grow_slot(p, 0, 4, &mut go), RESERVE_GREW);
            assert_eq!(go.arena_cap, 8);
            assert_eq!(go.new_base, 0);
            assert_eq!(go.new_cap, 4);
            cxrs_emitter_pool_set_live(p, 0, 3);

            assert_eq!(cxrs_emitter_pool_find_db(p, 4, 1, &mut fo), 1);
            assert_eq!(cxrs_emitter_pool_grow_slot(p, 1, 4, &mut go), RESERVE_OK);
            assert_eq!(go.new_base, 4);

            // Grow slot 0 -> 8: grows arena to 16, moves slot 0 to 8..16 keeping old_live == 3, frees 0..4.
            assert_eq!(cxrs_emitter_pool_grow_slot(p, 0, 8, &mut go), RESERVE_GREW);
            assert_eq!(go.arena_cap, 16);
            assert_eq!(go.old_live, 3);
            assert_eq!(go.new_base, 8);
            assert_eq!(cxrs_emitter_pool_free_count(p), 1);

            // Seed past INITIAL_EMITTERS (256) to verify dynamic slots growth via FFI.
            cxrs_emitter_pool_seed_slot(p, 300, 305);
            assert_eq!(cxrs_emitter_pool_tab_n(p), 301);
            assert_eq!(cxrs_emitter_pool_map_entry(p, 305), 301);

            assert_eq!(cxrs_emitter_pool_forget_part(p, 3), 0);
            assert_eq!(cxrs_emitter_pool_map_entry(p, 3), 0);
            cxrs_emitter_pool_reset_all(p);
            assert_eq!(cxrs_emitter_pool_free_count(p), 0);
            cxrs_emitter_pool_free(p);

            let mut keys = [
                DrawKey { slot: 0, dist_ord: cxrs_emitter_dist_ord(9.0), gob: 0, order: 0, _pad0: 0, _pad1: 0 },
                DrawKey { slot: 1, dist_ord: cxrs_emitter_dist_ord(1.0), gob: 0, order: 0, _pad0: 0, _pad1: 0 },
            ];
            cxrs_emitter_sort_draw_keys(keys.as_mut_ptr(), 2);
            assert_eq!(keys[0].slot, 1);
            assert_eq!(keys[1].slot, 0);
            assert_eq!(cxrs_emitter_order_round_gas(keys.as_mut_ptr(), 2), 0);
            keys[0]._pad0 = 1;
            assert_eq!(cxrs_emitter_order_round_gas(keys.as_mut_ptr(), 2), 1);
            assert_eq!(keys[1].slot, 1, "the gas is drawn over what is behind it");
            assert_eq!(cxrs_emitter_order_round_gas(core::ptr::null_mut(), 2), 0);
        }
    }
}
