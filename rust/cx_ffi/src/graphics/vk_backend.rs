//! C ABI exports of the pure `cx_core::graphics::vk::backend` rules the managed side still asks for: latency
//! present ids and timing sums, the present mode of a swap interval, the scissor row flip, and the image size and
//! copy-region checks.
//!
//! Multi-field struct outputs are returned via out-pointers for Win64 ABI compliance.

use cx_core::graphics::vk::backend::{
    FlipRowsResult, ImageRegionCheck, NvTimingAccum, vk_accumulate_nv_timing, vk_copy_size_mismatch,
    vk_flip_rows, vk_image_bytes, vk_image_region_inside, vk_next_present_id,
    vk_next_submit_present_id, vk_pick_low_latency, vk_present_mode_for_interval,
};

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

// ===========================================================================
// Latency pacing
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_pick_low_latency(
    vendor_id: u32,
    has_nv_ext: u8,
    has_present_id_ext: u8,
    has_present_id_feature: u8,
    has_amd_ext: u8,
    has_amd_feature: u8,
) -> u8 {
    vk_pick_low_latency(
        vendor_id,
        has_nv_ext != 0,
        has_present_id_ext != 0,
        has_present_id_feature != 0,
        has_amd_ext != 0,
        has_amd_feature != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_next_present_id(frame_id: u64, last_present_id: u64) -> u64 {
    vk_next_present_id(frame_id, last_present_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_next_submit_present_id(frame_id: u64, last_submit_id: u64) -> u64 {
    vk_next_submit_present_id(frame_id, last_submit_id)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_accumulate_nv_timing(
    present_id: u64,
    sim_start_us: u64,
    render_submit_end_us: u64,
    gpu_start_us: u64,
    gpu_end_us: u64,
    min_present_id: u64,
    acc: *mut NvTimingAccum,
) -> u8 {
    if !mut_ptr_ok(acc) {
        return 0;
    }
    u8::from(vk_accumulate_nv_timing(
        present_id,
        sim_start_us,
        render_submit_end_us,
        gpu_start_us,
        gpu_end_us,
        min_present_id,
        unsafe { &mut *acc },
    ))
}

// ===========================================================================
// Present and screen
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_present_mode_for_interval(interval: i32) -> i32 {
    vk_present_mode_for_interval(interval)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_vk_flip_rows(
    height: i32,
    y: i32,
    h: i32,
    out_res: *mut FlipRowsResult,
) -> u8 {
    if !mut_ptr_ok(out_res) {
        return 0;
    }
    unsafe { *out_res = vk_flip_rows(height, y, h) };
    1
}

// ===========================================================================
// Image size and copy checks
// ===========================================================================

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub extern "C" fn cxrs_p16_vk_image_bytes(
    kind: u8,
    fmt: u8,
    w: i32,
    h: i32,
    d: i32,
    mips: i32,
    layers: i32,
    samples: i32,
) -> i64 {
    if w < 0
        || h < 0
        || d < 0
        || mips < 0
        || mips > 32
        || w > 65_536
        || h > 65_536
        || d > 4_096
        || layers < 0
        || layers > 16_384
        || samples < 0
        || samples > 64
    {
        return 0;
    }
    vk_image_bytes(kind, fmt, w, h, d, mips, layers, samples)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_vk_copy_size_mismatch(src_fmt: u8, dst_fmt: u8) -> u8 {
    vk_copy_size_mismatch(src_fmt, dst_fmt)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_vk_image_region_inside(
    kind: u8,
    img_w: i32,
    img_h: i32,
    img_d: i32,
    mips: i32,
    layers: i32,
    mip: i32,
    x: i32,
    y: i32,
    z: i32,
    w: i32,
    h: i32,
    d: i32,
    out_check: *mut ImageRegionCheck,
) -> u8 {
    if !mut_ptr_ok(out_check)
        || img_w < 0
        || img_h < 0
        || img_d < 0
        || layers < 0
        || layers > i32::MAX / 6
    {
        return 0;
    }
    unsafe {
        *out_check = vk_image_region_inside(
            kind, img_w, img_h, img_d, mips, layers, mip, x, y, z, w, h, d,
        );
    }
    1
}

// ===========================================================================
// Miri-clean FFI tests and alignment guards
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::graphics::vk::backend::{
        COPY_SIZE_OK, FMT_RGBA8, IMAGE_KIND_TEX2D, LOW_LATENCY_NV2, REGION_OK,
        VK_PRESENT_MODE_FIFO, VK_PRESENT_MODE_FIFO_RELAXED, VK_PRESENT_MODE_IMMEDIATE,
    };

    #[test]
    fn ffi_roundtrip_all_subsystems() {
        unsafe {
            assert_eq!(cxrs_p16_vk_pick_low_latency(0x10DE, 1, 1, 1, 0, 0), LOW_LATENCY_NV2);
            let mut acc = NvTimingAccum::default();
            assert_eq!(
                cxrs_p16_vk_accumulate_nv_timing(11, 1000, 3000, 5000, 13000, 10, &mut acc),
                1
            );
            assert_eq!(acc.sample_count, 1);

            assert_eq!(cxrs_p16_vk_next_present_id(7, 3), 7);
            assert_eq!(cxrs_p16_vk_next_present_id(3, 7), 8);
            assert_eq!(cxrs_p16_vk_next_present_id(0, u64::MAX), u64::MAX);
            assert_eq!(cxrs_p16_vk_next_submit_present_id(7, 3), 7);
            assert_eq!(cxrs_p16_vk_next_submit_present_id(3, 7), 7);
            assert_eq!(cxrs_p16_vk_next_submit_present_id(0, 0), 1);

            assert_eq!(cxrs_p16_vk_present_mode_for_interval(0), VK_PRESENT_MODE_IMMEDIATE);
            assert_eq!(cxrs_p16_vk_present_mode_for_interval(1), VK_PRESENT_MODE_FIFO);
            assert_eq!(cxrs_p16_vk_present_mode_for_interval(-1), VK_PRESENT_MODE_FIFO_RELAXED);

            let mut flip = FlipRowsResult::default();
            assert_eq!(cxrs_p16_vk_flip_rows(4, 0, 2, &mut flip), 1);
            assert_eq!((flip.y, flip.h), (2, 2));

            let mut reg = ImageRegionCheck::default();
            assert_eq!(
                cxrs_p16_vk_image_region_inside(
                    IMAGE_KIND_TEX2D, 64, 64, 1, 4, 1, 0, 0, 0, 0, 64, 64, 1, &mut reg
                ),
                1
            );
            assert_eq!(reg.code, REGION_OK);

            assert_eq!(cxrs_p16_vk_copy_size_mismatch(FMT_RGBA8, FMT_RGBA8), COPY_SIZE_OK);
        }
    }

    #[test]
    fn image_bytes_refuses_sizes_outside_the_verified_range() {
        assert_eq!(cxrs_p16_vk_image_bytes(IMAGE_KIND_TEX2D, FMT_RGBA8, -1, 4, 1, 1, 1, 1), 0);
        assert_eq!(cxrs_p16_vk_image_bytes(IMAGE_KIND_TEX2D, FMT_RGBA8, 4, 4, 1, 33, 1, 1), 0);
        assert_eq!(cxrs_p16_vk_image_bytes(IMAGE_KIND_TEX2D, FMT_RGBA8, 65_537, 4, 1, 1, 1, 1), 0);
        assert_eq!(cxrs_p16_vk_image_bytes(IMAGE_KIND_TEX2D, FMT_RGBA8, 4, 4, 1, 1, 1, 65), 0);
        assert_eq!(
            cxrs_p16_vk_image_bytes(IMAGE_KIND_TEX2D, FMT_RGBA8, 4, 4, 1, 1, 1, 1),
            vk_image_bytes(IMAGE_KIND_TEX2D, FMT_RGBA8, 4, 4, 1, 1, 1, 1)
        );
    }

    #[test]
    fn ffi_alignment_and_null_guards_under_miri() {
        let mut buf_a = MisalignedBuf::<128>::zeroed();

        unsafe {
            assert_eq!(
                cxrs_p16_vk_accumulate_nv_timing(1, 10, 20, 30, 40, 0, buf_a.mut_ptr::<NvTimingAccum>()),
                0
            );
            assert_eq!(cxrs_p16_vk_accumulate_nv_timing(1, 10, 20, 30, 40, 0, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p16_vk_flip_rows(4, 0, 2, buf_a.mut_ptr::<FlipRowsResult>()), 0);
            assert_eq!(cxrs_p16_vk_flip_rows(4, 0, 2, core::ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p16_vk_image_region_inside(
                    0, 4, 4, 1, 1, 1, 0, 0, 0, 0, 4, 4, 1, buf_a.mut_ptr::<ImageRegionCheck>()
                ),
                0
            );
            assert_eq!(
                cxrs_p16_vk_image_region_inside(0, 4, 4, 1, 1, 1, 0, 0, 0, 0, 4, 4, 1, core::ptr::null_mut()),
                0
            );
        }
    }
}
