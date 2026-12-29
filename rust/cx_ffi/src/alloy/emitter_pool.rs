use cx_core::alloy::db::mesh_bvh::f32_bits_to_ord;
use cx_core::alloy::sims::emitter_pool::{DrawKey, order_round_gas};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_emitter_dist_ord(dist: f32) -> u32 {
    f32_bits_to_ord(dist.to_bits())
}

/// [`order_round_gas`] over `count` keys; 1 where there is gas among them.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_emitter_order_round_gas(keys: *mut DrawKey, count: usize) -> i32 {
    if keys.is_null() || count == 0 {
        return 0;
    }
    order_round_gas(unsafe { core::slice::from_raw_parts_mut(keys, count) }) as i32
}
