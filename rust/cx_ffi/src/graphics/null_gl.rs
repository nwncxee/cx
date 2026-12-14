//! Phase 16 Slice 2 FFI exports (`null_gl_p16`): `NullGl` service initialization, session queries,
//! native GL stub lookup and state management, pixel unpack/widening, and snapshot RGB packing.

use core::ffi::c_void;

use cx_core::graphics::null_gl::{
    alloy_present_refusal_code, int_query, snapshot_pack_rgb_bottom_up, unpack_to_rgba8,
    window_flags_for_vulkan,
};
use cx_host::runtime::frame::FrameHost;
use cx_host::runtime::hooks::HookManager;
use cx_host::services::graphics::null_gl::{
    self, NullGlManagedCallbacks, NullGlRustService, NullGlStatus, NullGlTexMeta,
};

use crate::bytes_from_raw_mut;
use crate::host::services::{init_rust_service, slice_or_empty};

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn ptr_mut_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn ranges_overlap(a_start: usize, a_bytes: usize, b_start: usize, b_bytes: usize) -> bool {
    if a_bytes == 0 || b_bytes == 0 {
        return false;
    }
    let Some(a_end) = a_start.checked_add(a_bytes) else {
        return true;
    };
    let Some(b_end) = b_start.checked_add(b_bytes) else {
        return true;
    };
    a_start < b_end && b_start < a_end
}

// ---------------------------------------------------------------------------
// 1. Live Host Service & Session Queries
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_init(
    hooks: *mut HookManager,
    frames: *mut FrameHost,
    cbs: *const NullGlManagedCallbacks,
) -> u8 {
    if !cbs.is_null() {
        if !cbs.is_aligned() {
            return 0;
        }
        null_gl::set_callbacks(unsafe { &*cbs });
    }
    let mut svc = NullGlRustService;
    unsafe { init_rust_service(&mut svc, hooks, frames) }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_active() -> u8 {
    u8::from(null_gl::active())
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_swap_interval() -> i32 {
    null_gl::swap_interval()
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_refusal_code(
    renderer_on: u8,
    alloy_armed: u8,
    gui_armed: u8,
    screen_armed: u8,
) -> u8 {
    alloy_present_refusal_code(
        renderer_on != 0,
        alloy_armed != 0,
        gui_armed != 0,
        screen_armed != 0,
    )
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_window_flags(flags: u32, active: u8) -> u32 {
    window_flags_for_vulkan(flags, active != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_arm_strings(
    vendor_ptr: *const u8,
    vendor_len: usize,
    device_ptr: *const u8,
    device_len: usize,
) {
    let vendor = unsafe { slice_or_empty(vendor_ptr, vendor_len) };
    let device = unsafe { slice_or_empty(device_ptr, device_len) };
    null_gl::arm_strings(vendor, device);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_fresh(key: i64) -> u8 {
    u8::from(null_gl::fresh(key))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_status(out: *mut NullGlStatus) -> u8 {
    if !ptr_mut_ok(out) {
        return 0;
    }
    unsafe { *out = null_gl::status_snapshot() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_proc(name_ptr: *const u8, name_len: usize) -> usize {
    let name = unsafe { slice_or_empty(name_ptr, name_len) };
    null_gl::lookup_proc(name)
}

// ---------------------------------------------------------------------------
// 2. Pure Core & GL Stub State FFI Exports
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_int_query(pname: u32) -> i32 {
    int_query(pname)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_next_name() -> u32 {
    null_gl::stub_state().lock().next_name_with_wrap().0
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_get_string(name: u32) -> *const u8 {
    null_gl::get_string_ptr(name)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_clear_color(r: f32, g: f32, b: f32, a: f32) {
    null_gl::stub_state().lock().set_clear_color(r, g, b, a);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_get_clear_color(out_rgba: *mut f32) -> u8 {
    if !ptr_mut_ok(out_rgba) {
        return 0;
    }
    let c = null_gl::stub_state().lock().clear_color();
    unsafe {
        core::ptr::copy_nonoverlapping(c.as_ptr(), out_rgba, 4);
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_nullgl_unpack_rgba8(
    src_ptr: *const u8,
    src_len: usize,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    dst_w: i32,
    dst_h: i32,
    format: u32,
    align: i32,
    row_len: i32,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> u8 {
    if x < 0 || y < 0 || w < 0 || h < 0 || dst_w < 0 || dst_h < 0 || align <= 0 || row_len < 0 {
        return 0;
    }
    if src_len > 0 && src_ptr.is_null() {
        return 0;
    }
    if dst_len > 0 && dst_ptr.is_null() {
        return 0;
    }
    if !src_ptr.is_null()
        && !dst_ptr.is_null()
        && ranges_overlap(src_ptr.addr(), src_len, dst_ptr.addr(), dst_len)
    {
        return 0;
    }
    let src = unsafe { slice_or_empty(src_ptr, src_len) };
    let dst = unsafe { bytes_from_raw_mut(dst_ptr, dst_len) };
    u8::from(unpack_to_rgba8(
        src,
        x as usize,
        y as usize,
        w as usize,
        h as usize,
        dst_w as usize,
        dst_h as usize,
        format,
        align as usize,
        row_len as usize,
        dst,
    ))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_nullgl_snapshot_pack_rgb(
    rgba_ptr: *const u8,
    rgba_len: usize,
    cw: i32,
    ch: i32,
    dst_w: i32,
    dst_h: i32,
    bgra_src: u8,
    dst_ptr: *mut u8,
    dst_len: usize,
) -> u8 {
    if cw < 0 || ch < 0 || dst_w < 0 || dst_h < 0 {
        return 0;
    }
    if rgba_len > 0 && rgba_ptr.is_null() {
        return 0;
    }
    if dst_len > 0 && dst_ptr.is_null() {
        return 0;
    }
    if !rgba_ptr.is_null()
        && !dst_ptr.is_null()
        && ranges_overlap(rgba_ptr.addr(), rgba_len, dst_ptr.addr(), dst_len)
    {
        return 0;
    }
    let rgba = unsafe { slice_or_empty(rgba_ptr, rgba_len) };
    let dst = unsafe { bytes_from_raw_mut(dst_ptr, dst_len) };
    u8::from(snapshot_pack_rgb_bottom_up(
        rgba,
        cw as usize,
        ch as usize,
        dst_w as usize,
        dst_h as usize,
        bgra_src != 0,
        dst,
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_stub_active_tex(tex_enum: u32) {
    null_gl::stub_state().lock().active_texture(tex_enum);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_stub_bind_tex(target: u32, name: u32) {
    null_gl::stub_state().lock().bind_texture(target, name);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_stub_pixel_store(pname: u32, v: i32) {
    null_gl::stub_state().lock().pixel_storei(pname, v);
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_stub_tex_param(target: u32, pname: u32, v: i32) {
    null_gl::stub_state().lock().tex_param(target, pname, v);
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_nullgl_stub_tex_image(
    target: u32,
    level: i32,
    ifmt: i32,
    w: i32,
    h: i32,
    border: i32,
    fmt: u32,
    ty: u32,
    data: *const u8,
) {
    unsafe { null_gl::stub_tex_image_2d(target, level, ifmt, w, h, border, fmt, ty, data) };
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_nullgl_stub_tex_sub_image(
    target: u32,
    level: i32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    fmt: u32,
    ty: u32,
    data: *const u8,
) {
    unsafe { null_gl::stub_tex_sub_image_2d(target, level, x, y, w, h, fmt, ty, data) };
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_stub_delete_tex(n: i32, names: *const u32) {
    if n <= 0 || !ptr_ok(names) {
        return;
    }
    unsafe { null_gl::stub_delete_textures(n, names) };
}

/// Read a held engine texture's metadata and RGBA8 pixels.
///
/// Returns `-1` when `name` has no held RGBA8 texture or `out_meta` is misaligned; otherwise returns
/// the RGBA8 byte length and copies pixels into `out_buf` when `!out_buf.is_null() && cap >= byte_len`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_stub_read_tex(
    name: u32,
    out_meta: *mut NullGlTexMeta,
    out_buf: *mut u8,
    cap: usize,
) -> isize {
    if !out_meta.is_null() && !out_meta.is_aligned() {
        return -1;
    }
    let st = null_gl::stub_state().lock();
    let Some((meta, rgba)) = st.read_texture(name) else {
        return -1;
    };
    if !out_meta.is_null() {
        unsafe { *out_meta = meta };
    }
    if !out_buf.is_null() && cap >= rgba.len() && !rgba.is_empty() {
        unsafe { core::ptr::copy_nonoverlapping(rgba.as_ptr(), out_buf, rgba.len()) };
    }
    rgba.len() as isize
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_stub_bind_buffer(target: u32, name: u32) {
    null_gl::stub_state().lock().bind_buffer(target, name);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_stub_buffer_data(
    target: u32,
    size: isize,
    data: *const c_void,
    usage: u32,
) {
    unsafe { null_gl::stub_buffer_data(target, size, data, usage) };
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_nullgl_stub_map_buffer(target: u32, offset: isize) -> *mut c_void {
    null_gl::stub_state().lock().map_buffer(target, offset)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_nullgl_stub_delete_buffers(n: i32, names: *const u32) {
    if n <= 0 || !ptr_ok(names) {
        return;
    }
    unsafe { null_gl::stub_delete_buffers(n, names) };
}

// ---------------------------------------------------------------------------
// Unit Tests & Miri Alignment-Guard Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use core::ffi::CStr;
    use core::ptr;
    use cx_core::graphics::null_gl::{
        GL_ALPHA, GL_BGRA, GL_LINEAR, GL_MAJOR_VERSION, GL_RGB, GL_RGBA, GL_TEXTURE_2D,
        GL_TEXTURE_MIN_FILTER, GL_TEXTURE0, GL_UNPACK_ALIGNMENT, GL_UNSIGNED_BYTE, GL_VENDOR,
        GL_RENDERER, REFUSAL_ALLOY_NOT_ARMED, REFUSAL_OK, SDL_WINDOW_OPENGL, SDL_WINDOW_VULKAN,
    };

    #[test]
    fn null_gl_p16_ffi_roundtrip_and_null_safety() {
        unsafe {
            assert_eq!(
                cxrs_p16_nullgl_init(ptr::null_mut(), ptr::null_mut(), ptr::null()),
                0
            );
            assert_eq!(cxrs_p16_nullgl_refusal_code(1, 1, 1, 1), REFUSAL_OK);
            assert_eq!(cxrs_p16_nullgl_refusal_code(1, 0, 1, 1), REFUSAL_ALLOY_NOT_ARMED);
            assert_eq!(
                cxrs_p16_nullgl_window_flags(SDL_WINDOW_OPENGL, 1),
                SDL_WINDOW_VULKAN
            );
            assert_eq!(cxrs_p16_nullgl_int_query(GL_MAJOR_VERSION), 4);
            assert!(cxrs_p16_nullgl_next_name() >= 1);

            // Strings
            let v = b"NVIDIA Corporation";
            let d = b"RTX 4090";
            cxrs_p16_nullgl_arm_strings(v.as_ptr(), v.len(), d.as_ptr(), d.len());
            let vp = cxrs_p16_nullgl_get_string(GL_VENDOR);
            let rp = cxrs_p16_nullgl_get_string(GL_RENDERER);
            assert_eq!(CStr::from_ptr(vp.cast()).to_bytes(), b"NVIDIA Corporation");
            assert_eq!(
                CStr::from_ptr(rp.cast()).to_bytes(),
                b"RTX 4090 (Vulkan, no GL)"
            );

            // Clear color
            cxrs_p16_nullgl_clear_color(0.25, 0.5, 0.75, 1.0);
            let mut rgba = [0.0f32; 4];
            assert_eq!(cxrs_p16_nullgl_get_clear_color(rgba.as_mut_ptr()), 1);
            assert_eq!(rgba, [0.25, 0.5, 0.75, 1.0]);
            assert_eq!(cxrs_p16_nullgl_get_clear_color(ptr::null_mut()), 0);

            // Proc lookup (repeat to deterministically catch non-canonical fn-item casts under Miri)
            let p_get = cxrs_p16_nullgl_proc(b"glGetString".as_ptr(), 11);
            let p_unk1 = cxrs_p16_nullgl_proc(b"glUnknown1".as_ptr(), 10);
            assert_ne!(p_get, 0);
            assert_ne!(p_get, p_unk1);
            for _ in 0..16 {
                let p_unk2 = cxrs_p16_nullgl_proc(b"glUnknown2".as_ptr(), 10);
                assert_eq!(p_unk1, p_unk2);
                assert_eq!(
                    cxrs_p16_nullgl_proc(b"wglGetProcAddress".as_ptr(), 17),
                    cxrs_p16_nullgl_proc(b"glXGetProcAddressARB".as_ptr(), 20),
                );
            }

            // Unpack RGBA8 + overlap guard
            let rgb = [1u8, 2, 3, 4, 5, 6, 0xEE, 0xEE, 7, 8, 9, 10, 11, 12, 0xEE, 0xEE];
            let mut out = [0u8; 16];
            assert_eq!(
                cxrs_p16_nullgl_unpack_rgba8(
                    rgb.as_ptr(), rgb.len(), 0, 0, 2, 2, 2, 2, GL_RGB, 4, 0, out.as_mut_ptr(), out.len()
                ),
                1
            );
            assert_eq!(out[0], 1);
            assert_eq!(out[3], 255);
            assert_eq!(out[12], 10);
            assert_eq!(
                cxrs_p16_nullgl_unpack_rgba8(
                    out.as_ptr(), out.len(), 0, 0, 1, 1, 1, 1, GL_ALPHA, 1, 0, out.as_mut_ptr(), out.len()
                ),
                0
            );

            // Snapshot RGB pack + overlap guard
            let bgra_src = [30u8, 20, 10, 255];
            let mut rgb_dst = [0u8; 4];
            assert_eq!(
                cxrs_p16_nullgl_snapshot_pack_rgb(
                    bgra_src.as_ptr(), bgra_src.len(), 1, 1, 1, 1, 1, rgb_dst.as_mut_ptr(), rgb_dst.len()
                ),
                1
            );
            assert_eq!(&rgb_dst[0..3], &[10, 20, 30]);
            assert_eq!(
                cxrs_p16_nullgl_snapshot_pack_rgb(
                    rgb_dst.as_ptr(), rgb_dst.len(), 1, 1, 1, 1, 0, rgb_dst.as_mut_ptr(), rgb_dst.len()
                ),
                0
            );

            // Texture stub lifecycle via FFI
            let tex_id = 9001u32;
            cxrs_p16_nullgl_stub_active_tex(GL_TEXTURE0);
            cxrs_p16_nullgl_stub_bind_tex(GL_TEXTURE_2D, tex_id);
            cxrs_p16_nullgl_stub_pixel_store(GL_UNPACK_ALIGNMENT, 4);
            cxrs_p16_nullgl_stub_tex_param(GL_TEXTURE_2D, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
            let px = [10u8, 20, 30, 40];
            cxrs_p16_nullgl_stub_tex_image(
                GL_TEXTURE_2D, 0, 0, 1, 1, 0, GL_BGRA, GL_UNSIGNED_BYTE, px.as_ptr()
            );
            let mut meta = NullGlTexMeta::default();
            let mut read_buf = [0u8; 4];
            let n = cxrs_p16_nullgl_stub_read_tex(tex_id, &mut meta, read_buf.as_mut_ptr(), read_buf.len());
            assert_eq!(n, 4);
            assert_eq!((meta.w, meta.h, meta.min_filter), (1, 1, GL_LINEAR));
            assert_eq!(read_buf, [30, 20, 10, 40]);

            let sub = [1u8, 2, 3, 4];
            cxrs_p16_nullgl_stub_tex_sub_image(
                GL_TEXTURE_2D, 0, 0, 0, 1, 1, GL_RGBA, GL_UNSIGNED_BYTE, sub.as_ptr()
            );
            assert_eq!(
                cxrs_p16_nullgl_stub_read_tex(tex_id, &mut meta, read_buf.as_mut_ptr(), read_buf.len()),
                4
            );
            assert_eq!(read_buf, sub);
            cxrs_p16_nullgl_stub_delete_tex(1, &tex_id);
            assert_eq!(cxrs_p16_nullgl_stub_read_tex(tex_id, &mut meta, ptr::null_mut(), 0), -1);

            // Buffer stub lifecycle via FFI
            let buf_id = 9002u32;
            cxrs_p16_nullgl_stub_bind_buffer(0x8892, buf_id);
            let bdata = [7u8, 8, 9, 10];
            cxrs_p16_nullgl_stub_buffer_data(0x8892, 4, bdata.as_ptr().cast(), 0);
            let mapped = cxrs_p16_nullgl_stub_map_buffer(0x8892, 0);
            assert!(!mapped.is_null());
            assert_eq!(core::slice::from_raw_parts(mapped.cast::<u8>(), 4), &bdata);
            cxrs_p16_nullgl_stub_delete_buffers(1, &buf_id);
            assert!(cxrs_p16_nullgl_stub_map_buffer(0x8892, 0).is_null());

            let mut st = NullGlStatus::default();
            assert_eq!(cxrs_p16_nullgl_status(&mut st), 1);
            assert_eq!(cxrs_p16_nullgl_status(ptr::null_mut()), 0);
        }
    }

    #[test]
    fn null_gl_p16_ffi_rejects_misaligned_pointers_under_miri() {
        let mut buf = MisalignedBuf::<128>::zeroed();
        unsafe {
            assert_eq!(
                cxrs_p16_nullgl_init(
                    ptr::null_mut(),
                    ptr::null_mut(),
                    buf.ptr::<NullGlManagedCallbacks>()
                ),
                0
            );
            assert_eq!(cxrs_p16_nullgl_status(buf.mut_ptr::<NullGlStatus>()), 0);
            assert_eq!(cxrs_p16_nullgl_get_clear_color(buf.mut_ptr::<f32>()), 0);
            assert_eq!(
                cxrs_p16_nullgl_stub_read_tex(1, buf.mut_ptr::<NullGlTexMeta>(), ptr::null_mut(), 0),
                -1
            );
            cxrs_p16_nullgl_stub_delete_tex(1, buf.ptr::<u32>());
            cxrs_p16_nullgl_stub_delete_buffers(1, buf.ptr::<u32>());
        }
    }
}
