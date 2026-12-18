//! C ABI exports for the Verus-verified buffer barrier tracker (`cx_core::graphics::vk::barriers`) that the
//! managed read-only storage check drives directly, and the SPIR-V writable-storage scan.

extern crate alloc;

use alloc::boxed::Box;
use alloc::vec::Vec;

use cx_core::graphics::vk::barriers::{
    BarrierBatch, MAX_BATCH_EPOCH, MAX_BUF_SLOTS, spirv_writable_storage_mask,
};

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_vk_barriers_new(mesh_stages: u64) -> *mut BarrierBatch {
    Box::into_raw(Box::new(BarrierBatch::new(mesh_stages)))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_free(b: *mut BarrierBatch) {
    if !b.is_null() {
        unsafe { drop(Box::from_raw(b)) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_reset_buf(b: *mut BarrierBatch, slot: u32) {
    if !b.is_null() && (slot as usize) < MAX_BUF_SLOTS {
        unsafe { (*b).reset_buf(slot as usize) };
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_epoch(b: *const BarrierBatch) -> i64 {
    if b.is_null() { 0 } else { unsafe { (*b).epoch } }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_use_buffer_checked(
    b: *mut BarrierBatch,
    slot: u32,
    stages: u64,
    access: u64,
    rendering: u8,
) -> u8 {
    if b.is_null() || (slot as usize) >= MAX_BUF_SLOTS {
        return 0;
    }
    let batch = unsafe { &mut *b };
    if batch.epoch < MAX_BATCH_EPOCH {
        batch.use_buffer_checked(slot as usize, stages, access, rendering != 0)
    } else if batch.has_pending() {
        cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
    } else {
        0
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_use_buffers(
    b: *mut BarrierBatch,
    slots: *const u32,
    stages: *const u64,
    accesses: *const u64,
    len: usize,
    rendering: u8,
) -> u8 {
    if b.is_null() {
        return 0;
    }
    let batch = unsafe { &mut *b };
    if len == 0 {
        return if batch.has_pending() {
            cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
        } else {
            0
        };
    }
    if slots.is_null() || stages.is_null() || accesses.is_null() {
        return if batch.has_pending() {
            cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
        } else {
            0
        };
    }
    if len > MAX_BUF_SLOTS || batch.epoch > MAX_BATCH_EPOCH - (len as i64) {
        return if batch.has_pending() {
            cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
        } else {
            0
        };
    }
    let s_slice = unsafe { core::slice::from_raw_parts(slots, len) };
    let st_slice = unsafe { core::slice::from_raw_parts(stages, len) };
    let ac_slice = unsafe { core::slice::from_raw_parts(accesses, len) };
    for &sl in s_slice {
        if (sl as usize) >= MAX_BUF_SLOTS {
            return if batch.has_pending() {
                cx_core::graphics::vk::barriers::USE_FLAG_HAS_PENDING
            } else {
                0
            };
        }
    }
    batch.use_buffers(s_slice, st_slice, ac_slice, rendering != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_barriers_drop(b: *mut BarrierBatch) {
    if b.is_null() {
        return;
    }
    let batch = unsafe { &mut *b };
    if batch.batch < MAX_BATCH_EPOCH {
        batch.drop_batch();
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_vk_spirv_writable_storage_mask(
    bytes: *const u8,
    bytes_len: usize,
    storage_base: u32,
) -> u32 {
    if bytes.is_null() || bytes_len < 20 || (bytes_len & 3) != 0 {
        return u32::MAX;
    }
    let raw = unsafe { core::slice::from_raw_parts(bytes, bytes_len) };
    let mut words = Vec::with_capacity(bytes_len / 4);
    for chunk in raw.chunks_exact(4) {
        words.push(u32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]));
    }
    spirv_writable_storage_mask(&words, storage_base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use cx_core::graphics::vk::barriers::{
        ACCESS_SHADER_STORAGE_READ, ACCESS_SHADER_STORAGE_WRITE, STAGE_COMPUTE_SHADER,
        STAGE_VERTEX_SHADER,
    };

    #[test]
    fn ffi_barriers_roundtrip() {
        unsafe {
            let bars = cxrs_vk_barriers_new(0);
            cxrs_vk_barriers_reset_buf(bars, 3);
            assert_eq!((*bars).buf_epoch_of(3), -1);
            assert_eq!(cxrs_vk_barriers_epoch(bars), 0);
            assert_eq!(cxrs_vk_barriers_epoch(core::ptr::null()), 0);

            // A read after a write of the same buffer orders the two and opens a new epoch.
            cxrs_vk_barriers_use_buffer_checked(bars, 3, STAGE_COMPUTE_SHADER, ACCESS_SHADER_STORAGE_WRITE, 0);
            cxrs_vk_barriers_use_buffer_checked(bars, 3, STAGE_VERTEX_SHADER, ACCESS_SHADER_STORAGE_READ, 0);
            assert_eq!(cxrs_vk_barriers_epoch(bars), 1);
            cxrs_vk_barriers_drop(bars);

            // Batched & checked buffer barriers: read-after-read does not order; write-after-read does.
            cxrs_vk_barriers_reset_buf(bars, 4);
            cxrs_vk_barriers_reset_buf(bars, 5);
            let slots = [4u32, 5u32];
            let stages = [STAGE_VERTEX_SHADER, STAGE_VERTEX_SHADER];
            let ro = [ACCESS_SHADER_STORAGE_READ, ACCESS_SHADER_STORAGE_READ];
            assert_eq!(cxrs_vk_barriers_use_buffers(bars, slots.as_ptr(), stages.as_ptr(), ro.as_ptr(), 2, 0), 0);
            assert_eq!(cxrs_vk_barriers_use_buffers(bars, slots.as_ptr(), stages.as_ptr(), ro.as_ptr(), 2, 0), 0);
            let rw_flag = cxrs_vk_barriers_use_buffer_checked(bars, 4, STAGE_COMPUTE_SHADER, ACCESS_SHADER_STORAGE_WRITE, 0);
            assert_eq!(rw_flag, 3);
            cxrs_vk_barriers_drop(bars);
            assert_eq!(cxrs_vk_spirv_writable_storage_mask(core::ptr::null(), 0, 64), u32::MAX);

            cxrs_vk_barriers_free(bars);
        }
    }

    #[test]
    fn ffi_barriers_refuse_bad_arguments() {
        unsafe {
            let null = core::ptr::null_mut();
            cxrs_vk_barriers_free(null);
            cxrs_vk_barriers_reset_buf(null, 0);
            cxrs_vk_barriers_drop(null);
            assert_eq!(cxrs_vk_barriers_use_buffer_checked(null, 0, STAGE_VERTEX_SHADER, ACCESS_SHADER_STORAGE_READ, 0), 0);
            assert_eq!(cxrs_vk_barriers_use_buffers(null, core::ptr::null(), core::ptr::null(), core::ptr::null(), 1, 0), 0);

            let bars = cxrs_vk_barriers_new(0);
            let past = MAX_BUF_SLOTS as u32;
            cxrs_vk_barriers_reset_buf(bars, past);
            assert_eq!(cxrs_vk_barriers_use_buffer_checked(bars, past, STAGE_VERTEX_SHADER, ACCESS_SHADER_STORAGE_READ, 0), 0);
            let slots = [past];
            let stages = [STAGE_VERTEX_SHADER];
            let ro = [ACCESS_SHADER_STORAGE_READ];
            assert_eq!(cxrs_vk_barriers_use_buffers(bars, slots.as_ptr(), stages.as_ptr(), ro.as_ptr(), 1, 0), 0);
            assert_eq!(cxrs_vk_barriers_use_buffers(bars, core::ptr::null(), stages.as_ptr(), ro.as_ptr(), 1, 0), 0);
            assert_eq!(cxrs_vk_barriers_use_buffers(bars, slots.as_ptr(), stages.as_ptr(), ro.as_ptr(), 0, 0), 0);
            assert_eq!(cxrs_vk_barriers_epoch(bars), 0);

            // A SPIR-V blob shorter than its header, or not a whole number of words, is refused.
            let short = [0u8; 16];
            assert_eq!(cxrs_vk_spirv_writable_storage_mask(short.as_ptr(), short.len(), 64), u32::MAX);
            let ragged = [0u8; 22];
            assert_eq!(cxrs_vk_spirv_writable_storage_mask(ragged.as_ptr(), ragged.len(), 64), u32::MAX);

            cxrs_vk_barriers_free(bars);
        }
    }
}
