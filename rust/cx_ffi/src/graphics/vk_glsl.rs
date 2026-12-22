//! Phase 16 Slice 3 (`vk_glsl_p16`) C ABI exports and Miri alignment-guard tests:
//! - `Rhi/Bounds` overflow-free range & word-alignment checks
//! - `LooseBlock` std140 alignment, ring capacity, type classification, and member write bounds
//! - `VkGlsl` comment masking, integer resolution, opaque declaration scanning, bindless rewriting,
//!   and full graphics/compute/mesh GLSL translation
//! - `VulkanToolchain` API version, vendor classification, device ranking/scoring & UUID matching,
//!   requirement refusal checks, `#include` scanner, ASCII sanitization, and SPIR-V header validation

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::ManuallyDrop;

use cx_core::graphics::vk::glsl::{
    GlslProgramOut, PushTailMember, TcDeviceRequirements, bounds_in_words, bounds_in_words_i64,
    bounds_inside, bounds_inside_i64, glsl_bindless_rewrite, glsl_mask_comments, glsl_resolve_int,
    glsl_scan_opaques, glsl_translate_compute, glsl_translate_graphics, glsl_translate_mesh,
    loose_align_up, loose_array_stride, loose_block_align_bytes, loose_is_int_kind,
    loose_member_write_offset, loose_ring_capacity, loose_std140_pack_member,
    loose_std140_type_layout, tc_cache_key_header, tc_check_device_refusal, tc_classify_vendor,
    tc_device_type_rank, tc_has_unresolved_include, tc_is_no_usable_driver_result,
    tc_precompile_workers, tc_sanitize_ascii_in_place, tc_score_device, tc_spirv_header_valid,
    tc_uuid_matches, vk_make_api_version, vk_version_at_least,
};

use crate::{bytes_from_raw, bytes_from_raw_mut};

/// Owned Rust byte buffer returned across FFI; must be freed via `cxrs_p16_glsl_buf_free`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct P16GlslBuf {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl Default for P16GlslBuf {
    fn default() -> Self {
        Self {
            ptr: core::ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

pub(crate) fn vec_to_buf(v: Vec<u8>) -> P16GlslBuf {
    if v.capacity() == 0 {
        return P16GlslBuf::default();
    }
    let mut md = ManuallyDrop::new(v);
    P16GlslBuf {
        ptr: md.as_mut_ptr(),
        len: md.len(),
        cap: md.capacity(),
    }
}

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_glsl_buf_free(ptr: *mut u8, len: usize, cap: usize) {
    if !ptr.is_null() && cap > 0 && len <= cap {
        unsafe { drop(Vec::from_raw_parts(ptr, len, cap)) };
    }
}

// ===========================================================================
// 1. Rhi/Bounds
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_bounds_inside(at: u64, n: u64, size: u64) -> u8 {
    u8::from(bounds_inside(at, n, size))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_bounds_inside_i64(at: i64, n: i64, size: i64) -> u8 {
    u8::from(bounds_inside_i64(at, n, size))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_bounds_in_words(at: u64, n: u64, size: u64) -> u8 {
    u8::from(bounds_in_words(at, n, size))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_bounds_in_words_i64(at: i64, n: i64, size: i64) -> u8 {
    u8::from(bounds_in_words_i64(at, n, size))
}

// ===========================================================================
// 2. LooseBlock
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_loose_align_up(
    offset: usize,
    align: usize,
    out_aligned: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_aligned) {
        return 0;
    }
    match loose_align_up(offset, align) {
        Some(v) => {
            unsafe { *out_aligned = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_loose_ring_capacity(
    current: usize,
    needed: usize,
    out_cap: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_cap) {
        return 0;
    }
    match loose_ring_capacity(current, needed) {
        Some(v) => {
            unsafe { *out_cap = v };
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_loose_block_align(bytes: i32) -> i32 {
    loose_block_align_bytes(bytes)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_loose_member_span(
    offset: i32,
    bytes: i32,
    stride: i32,
    elem: i32,
    write_bytes: i32,
    block_len: i32,
) -> i32 {
    loose_member_write_offset(offset, bytes, stride, elem, write_bytes, block_len)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_loose_is_int_kind(ty_ptr: *const u8, ty_len: usize) -> u8 {
    u8::from(loose_is_int_kind(unsafe { bytes_from_raw(ty_ptr, ty_len) }))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_loose_array_stride(size: i32, count: i32) -> i32 {
    loose_array_stride(size, count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_loose_std140_type(
    ty_ptr: *const u8,
    ty_len: usize,
    array_len: u32,
    out_align: *mut u32,
    out_size: *mut u32,
    out_stride: *mut u32,
) -> u8 {
    if !mut_ptr_ok(out_align) || !mut_ptr_ok(out_size) || !mut_ptr_ok(out_stride) {
        return 0;
    }
    match loose_std140_type_layout(unsafe { bytes_from_raw(ty_ptr, ty_len) }, array_len) {
        Some((al, sz, st)) => {
            unsafe {
                *out_align = al;
                *out_size = sz;
                *out_stride = st;
            }
            1
        }
        None => 0,
    }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_loose_std140_pack(
    cur_offset: usize,
    base_align: usize,
    byte_size: usize,
    out_off: *mut usize,
    out_next: *mut usize,
) -> u8 {
    if !mut_ptr_ok(out_off) || !mut_ptr_ok(out_next) {
        return 0;
    }
    match loose_std140_pack_member(cur_offset, base_align, byte_size) {
        Some((off, next)) => {
            unsafe {
                *out_off = off;
                *out_next = next;
            }
            1
        }
        None => 0,
    }
}

// ===========================================================================
// 3. VkGlsl — wire codecs + exports
// ===========================================================================

fn read_u32_le(buf: &[u8], pos: &mut usize) -> Option<u32> {
    if buf.len().saturating_sub(*pos) < 4 {
        return None;
    }
    let v = u32::from_le_bytes([buf[*pos], buf[*pos + 1], buf[*pos + 2], buf[*pos + 3]]);
    *pos += 4;
    Some(v)
}

fn read_i32_le(buf: &[u8], pos: &mut usize) -> Option<i32> {
    read_u32_le(buf, pos).map(|v| v as i32)
}

fn read_str<'a>(buf: &'a [u8], pos: &mut usize) -> Option<&'a str> {
    let len = read_u32_le(buf, pos)? as usize;
    if buf.len().saturating_sub(*pos) < len {
        return None;
    }
    let s = core::str::from_utf8(&buf[*pos..*pos + len]).ok()?;
    *pos += len;
    Some(s)
}

fn push_str(dst: &mut Vec<u8>, s: &str) {
    dst.extend_from_slice(&(s.len() as u32).to_le_bytes());
    dst.extend_from_slice(s.as_bytes());
}

fn unpack_units(raw: &[u8]) -> BTreeMap<String, u32> {
    let mut map = BTreeMap::new();
    let mut pos = 0usize;
    let Some(count) = read_u32_le(raw, &mut pos) else {
        return map;
    };
    for _ in 0..count {
        let Some(name) = read_str(raw, &mut pos) else {
            break;
        };
        let Some(binding) = read_u32_le(raw, &mut pos) else {
            break;
        };
        map.insert(String::from(name), binding);
    }
    map
}

fn unpack_tail<'a>(raw: &'a [u8]) -> Vec<PushTailMember<'a>> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    let Some(count) = read_u32_le(raw, &mut pos) else {
        return out;
    };
    for _ in 0..count {
        let Some(glsl_type) = read_str(raw, &mut pos) else {
            break;
        };
        let Some(name) = read_str(raw, &mut pos) else {
            break;
        };
        let Some(at) = read_i32_le(raw, &mut pos) else {
            break;
        };
        if pos >= raw.len() {
            break;
        }
        let fill_kind = raw[pos];
        pos += 1;
        let Some(fill_name) = read_str(raw, &mut pos) else {
            break;
        };
        out.push(PushTailMember {
            glsl_type,
            name,
            at,
            fill_kind,
            fill_name,
        });
    }
    out
}

fn pack_program(r: &GlslProgramOut) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        r.vs.len() + r.fs.len() + r.cs.len() + r.ts.len() + r.ms.len() + 256,
    );
    match &r.error {
        Some(err) => {
            out.push(1);
            push_str(&mut out, err);
        }
        None => {
            out.push(0);
            push_str(&mut out, "");
        }
    }
    push_str(&mut out, &r.vs);
    push_str(&mut out, &r.fs);
    push_str(&mut out, &r.cs);
    push_str(&mut out, &r.ts);
    push_str(&mut out, &r.ms);

    out.extend_from_slice(&(r.loose.len() as u32).to_le_bytes());
    for l in &r.loose {
        push_str(&mut out, &l.ty);
        push_str(&mut out, &l.name);
        push_str(&mut out, &l.array);
    }

    out.extend_from_slice(&(r.opaques.len() as u32).to_le_bytes());
    for o in &r.opaques {
        push_str(&mut out, &o.name);
        push_str(&mut out, &o.ty);
        out.extend_from_slice(&o.set.to_le_bytes());
        out.extend_from_slice(&o.binding.to_le_bytes());
        out.push(o.kind);
    }

    out.extend_from_slice(&(r.initializers.len() as u32).to_le_bytes());
    for init in &r.initializers {
        push_str(&mut out, init);
    }
    out
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_glsl_mask(
    src_ptr: *const u8,
    src_len: usize,
    out_buf: *mut P16GlslBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let masked = glsl_mask_comments(unsafe { bytes_from_raw(src_ptr, src_len) });
    unsafe { *out_buf = vec_to_buf(masked) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_glsl_resolve_int(
    expr_ptr: *const u8,
    expr_len: usize,
    src_ptr: *const u8,
    src_len: usize,
    out_val: *mut i32,
) -> u8 {
    if !mut_ptr_ok(out_val) {
        return 0;
    }
    let Ok(expr) = core::str::from_utf8(unsafe { bytes_from_raw(expr_ptr, expr_len) }) else {
        return 0;
    };
    let Ok(src) = core::str::from_utf8(unsafe { bytes_from_raw(src_ptr, src_len) }) else {
        return 0;
    };
    match glsl_resolve_int(expr, src) {
        Some(v) => {
            unsafe { *out_val = v };
            1
        }
        None => 0,
    }
}

/// Scan file-scope opaque declarations into packed LE bytes:
/// `[count: u32, (type_start: u32, type_len: u32, name_start: u32, name_len: u32, set: u32, binding: u32, array_len: i32, has_set: u8, has_binding: u8, bind_kind: u8, pad: u8)*]`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_glsl_scan_opaques(
    src_ptr: *const u8,
    src_len: usize,
    out_buf: *mut P16GlslBuf,
) -> usize {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let spans = glsl_scan_opaques(unsafe { bytes_from_raw(src_ptr, src_len) });
    let count = spans.len();
    let mut packed = Vec::with_capacity(4 + count * 32);
    packed.extend_from_slice(&(count as u32).to_le_bytes());
    for s in &spans {
        packed.extend_from_slice(&s.type_start.to_le_bytes());
        packed.extend_from_slice(&s.type_len.to_le_bytes());
        packed.extend_from_slice(&s.name_start.to_le_bytes());
        packed.extend_from_slice(&s.name_len.to_le_bytes());
        packed.extend_from_slice(&s.set.to_le_bytes());
        packed.extend_from_slice(&s.binding.to_le_bytes());
        packed.extend_from_slice(&s.array_len.to_le_bytes());
        packed.push(s.has_set);
        packed.push(s.has_binding);
        packed.push(s.bind_kind);
        packed.push(0);
    }
    unsafe { *out_buf = vec_to_buf(packed) };
    count
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_glsl_bindless_cap(
    src_ptr: *const u8,
    src_len: usize,
    out_used: *mut u8,
    out_buf: *mut P16GlslBuf,
    out_err: *mut P16GlslBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) || !mut_ptr_ok(out_err) || out_used.is_null() {
        return 0;
    }
    unsafe {
        *out_used = 0;
        *out_buf = P16GlslBuf::default();
        *out_err = P16GlslBuf::default();
    }
    let Ok(src) = core::str::from_utf8(unsafe { bytes_from_raw(src_ptr, src_len) }) else {
        return 0;
    };
    match glsl_bindless_rewrite(src) {
        Ok((text, used, maybe_err)) => {
            unsafe {
                *out_used = u8::from(used);
                *out_buf = vec_to_buf(text.into_bytes());
            }
            if let Some(err) = maybe_err {
                unsafe { *out_err = vec_to_buf(err.into_bytes()) };
                0
            } else {
                1
            }
        }
        Err(err) => {
            unsafe { *out_err = vec_to_buf(err.into_bytes()) };
            0
        }
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_glsl_translate(
    vs_ptr: *const u8,
    vs_len: usize,
    fs_ptr: *const u8,
    fs_len: usize,
    units_ptr: *const u8,
    units_len: usize,
    tail_ptr: *const u8,
    tail_len: usize,
    tail_bytes: i32,
    gl_depth: u8,
    pull: u8,
    scalar_blocks: u8,
    out_buf: *mut P16GlslBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    unsafe { *out_buf = P16GlslBuf::default() };
    let Ok(vs) = core::str::from_utf8(unsafe { bytes_from_raw(vs_ptr, vs_len) }) else {
        return 0;
    };
    let Ok(fs) = core::str::from_utf8(unsafe { bytes_from_raw(fs_ptr, fs_len) }) else {
        return 0;
    };
    let units = unpack_units(unsafe { bytes_from_raw(units_ptr, units_len) });
    let tail_raw = unsafe { bytes_from_raw(tail_ptr, tail_len) };
    let tail = unpack_tail(tail_raw);
    let res = glsl_translate_graphics(
        vs,
        fs,
        &units,
        gl_depth != 0,
        &tail,
        tail_bytes,
        pull != 0,
        scalar_blocks != 0,
    );
    unsafe { *out_buf = vec_to_buf(pack_program(&res)) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_glsl_compute(
    cs_ptr: *const u8,
    cs_len: usize,
    units_ptr: *const u8,
    units_len: usize,
    tail_ptr: *const u8,
    tail_len: usize,
    tail_bytes: i32,
    scalar_blocks: u8,
    out_buf: *mut P16GlslBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    unsafe { *out_buf = P16GlslBuf::default() };
    let Ok(cs) = core::str::from_utf8(unsafe { bytes_from_raw(cs_ptr, cs_len) }) else {
        return 0;
    };
    let units = unpack_units(unsafe { bytes_from_raw(units_ptr, units_len) });
    let tail_raw = unsafe { bytes_from_raw(tail_ptr, tail_len) };
    let tail = unpack_tail(tail_raw);
    let res = glsl_translate_compute(cs, &units, &tail, tail_bytes, scalar_blocks != 0);
    unsafe { *out_buf = vec_to_buf(pack_program(&res)) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p16_glsl_mesh(
    ts_ptr: *const u8,
    ts_len: usize,
    ms_ptr: *const u8,
    ms_len: usize,
    fs_ptr: *const u8,
    fs_len: usize,
    units_ptr: *const u8,
    units_len: usize,
    scalar_blocks: u8,
    out_buf: *mut P16GlslBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    unsafe { *out_buf = P16GlslBuf::default() };
    let Ok(ts) = core::str::from_utf8(unsafe { bytes_from_raw(ts_ptr, ts_len) }) else {
        return 0;
    };
    let Ok(ms) = core::str::from_utf8(unsafe { bytes_from_raw(ms_ptr, ms_len) }) else {
        return 0;
    };
    let Ok(fs) = core::str::from_utf8(unsafe { bytes_from_raw(fs_ptr, fs_len) }) else {
        return 0;
    };
    let units = unpack_units(unsafe { bytes_from_raw(units_ptr, units_len) });
    let res = glsl_translate_mesh(ts, ms, fs, &units, scalar_blocks != 0);
    unsafe { *out_buf = vec_to_buf(pack_program(&res)) };
    1
}

// ===========================================================================
// 4. VulkanToolchain
// ===========================================================================

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_tc_version_pack(
    variant: u32,
    major: u32,
    minor: u32,
    patch: u32,
) -> u32 {
    vk_make_api_version(variant, major, minor, patch)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_tc_version_at_least(
    api: u32,
    min_major: u32,
    min_minor: u32,
    min_patch: u32,
) -> u8 {
    u8::from(vk_version_at_least(api, min_major, min_minor, min_patch))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_tc_classify_vendor(vendor_id: u32) -> u8 {
    tc_classify_vendor(vendor_id)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_tc_device_rank(dev_type: u32) -> i32 {
    tc_device_type_rank(dev_type)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_tc_uuid_matches(
    a_ptr: *const u8,
    a_len: usize,
    b_ptr: *const u8,
    b_len: usize,
) -> u8 {
    u8::from(tc_uuid_matches(
        unsafe { bytes_from_raw(a_ptr, a_len) },
        unsafe { bytes_from_raw(b_ptr, b_len) },
    ))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_tc_score_device(
    dev_type: u32,
    api_version: u32,
    uuid_matched: u8,
    has_required: u8,
) -> i32 {
    tc_score_device(dev_type, api_version, uuid_matched != 0, has_required != 0)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_tc_check_refusal(req: *const TcDeviceRequirements) -> u8 {
    if !ptr_ok(req) {
        return cx_core::graphics::vk::glsl::TC_REFUSE_API_VERSION;
    }
    tc_check_device_refusal(unsafe { *req })
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_tc_is_no_usable_driver(vk_result: i32) -> u8 {
    u8::from(tc_is_no_usable_driver_result(vk_result))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_tc_has_unresolved_include(
    src_ptr: *const u8,
    src_len: usize,
) -> u8 {
    u8::from(tc_has_unresolved_include(unsafe {
        bytes_from_raw(src_ptr, src_len)
    }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_tc_sanitize_ascii(buf: *mut u8, len: usize) {
    tc_sanitize_ascii_in_place(unsafe { bytes_from_raw_mut(buf, len) });
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p16_tc_precompile_workers(misses: usize, cpu_count: usize) -> usize {
    tc_precompile_workers(misses, cpu_count)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_tc_spirv_header_valid(bytes: *const u8, len: usize) -> u8 {
    u8::from(tc_spirv_header_valid(unsafe { bytes_from_raw(bytes, len) }))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_tc_cache_key_header(
    cache_version: u32,
    shader_kind: u32,
    out8: *mut u8,
    out_cap: usize,
) -> u8 {
    u8::from(tc_cache_key_header(
        cache_version,
        shader_kind,
        unsafe { bytes_from_raw_mut(out8, out_cap) },
    ))
}

// ===========================================================================
// Miri-clean Unit & Alignment-Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::graphics::vk::glsl::{
        SPIRV_MAGIC, SPIRV_VERSION_1_6, TC_REFUSE_API_VERSION, TC_REFUSE_NONE,
        VK_API_VERSION_1_3, VK_DEV_TYPE_DISCRETE, VK_VENDOR_KIND_NVIDIA, VK_VENDOR_NVIDIA,
    };

    #[test]
    fn miri_bounds_and_loose_roundtrip() {
        assert_eq!(cxrs_p16_bounds_inside(96, 4, 100), 1);
        assert_eq!(cxrs_p16_bounds_inside(u64::MAX - 1, 4, 100), 0);
        assert_eq!(cxrs_p16_bounds_inside_i64(-1, 4, 100), 0);
        assert_eq!(cxrs_p16_bounds_in_words(8, 16, 100), 1);
        assert_eq!(cxrs_p16_bounds_in_words(2, 4, 100), 0);
        assert_eq!(cxrs_p16_bounds_in_words_i64(8, 16, 100), 1);

        let mut aligned = 0usize;
        let mut cap = 0usize;
        let mut al = 0u32;
        let mut sz = 0u32;
        let mut st = 0u32;
        let mut off = 0usize;
        let mut next = 0usize;
        unsafe {
            assert_eq!(cxrs_p16_loose_align_up(5, 16, &mut aligned), 1);
            assert_eq!(aligned, 16);
            assert_eq!(cxrs_p16_loose_ring_capacity(16, 20, &mut cap), 1);
            assert_eq!(cap, 32);
            assert_eq!(cxrs_p16_loose_block_align(4), 16);
            assert_eq!(cxrs_p16_loose_member_span(16, 32, 16, 1, 16, 48), 32);
            assert_eq!(cxrs_p16_loose_is_int_kind(b"ivec3".as_ptr(), 5), 1);
            assert_eq!(cxrs_p16_loose_array_stride(32, 2), 16);
            assert_eq!(
                cxrs_p16_loose_std140_type(b"vec4".as_ptr(), 4, 3, &mut al, &mut sz, &mut st),
                1
            );
            assert_eq!((al, sz, st), (16, 48, 16));
            assert_eq!(cxrs_p16_loose_std140_pack(4, 16, 12, &mut off, &mut next), 1);
            assert_eq!((off, next), (16, 28));
        }
    }

    #[test]
    fn miri_glsl_and_toolchain_roundtrip() {
        let vs = b"#version 460 core\nvoid main() { gl_Position = vec4(0.0); }\n";
        let fs = b"#version 460 core\nuniform sampler2D uTex;\nout vec4 frag;\nvoid main() { frag = texture(uTex, vec2(0.0)); }\n";
        let mut units = Vec::new();
        units.extend_from_slice(&1u32.to_le_bytes());
        units.extend_from_slice(&4u32.to_le_bytes());
        units.extend_from_slice(b"uTex");
        units.extend_from_slice(&0u32.to_le_bytes());

        unsafe {
            let mut op_buf = P16GlslBuf::default();
            let n_ops = cxrs_p16_glsl_scan_opaques(fs.as_ptr(), fs.len(), &mut op_buf);
            assert_eq!(n_ops, 1);
            cxrs_p16_glsl_buf_free(op_buf.ptr, op_buf.len, op_buf.cap);

            let mut mask_buf = P16GlslBuf::default();
            assert_eq!(cxrs_p16_glsl_mask(b"// hi\nint a;".as_ptr(), 12, &mut mask_buf), 1);
            assert_eq!(mask_buf.len, 12);
            cxrs_p16_glsl_buf_free(mask_buf.ptr, mask_buf.len, mask_buf.cap);

            let mut val = 0i32;
            assert_eq!(
                cxrs_p16_glsl_resolve_int(b"N".as_ptr(), 1, b"#define N 7\n".as_ptr(), 12, &mut val),
                1
            );
            assert_eq!(val, 7);

            let mut tr_buf = P16GlslBuf::default();
            assert_eq!(
                cxrs_p16_glsl_translate(
                    vs.as_ptr(),
                    vs.len(),
                    fs.as_ptr(),
                    fs.len(),
                    units.as_ptr(),
                    units.len(),
                    core::ptr::null(),
                    0,
                    0,
                    1,
                    0,
                    0,
                    &mut tr_buf,
                ),
                1
            );
            assert!(tr_buf.len > 0);
            cxrs_p16_glsl_buf_free(tr_buf.ptr, tr_buf.len, tr_buf.cap);

            let mut cs_buf = P16GlslBuf::default();
            let cs = b"#version 460\nlayout(local_size_x = 1) in;\nvoid main() {}\n";
            assert_eq!(
                cxrs_p16_glsl_compute(
                    cs.as_ptr(),
                    cs.len(),
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    0,
                    0,
                    &mut cs_buf,
                ),
                1
            );
            cxrs_p16_glsl_buf_free(cs_buf.ptr, cs_buf.len, cs_buf.cap);

            let mut mesh_buf = P16GlslBuf::default();
            assert_eq!(
                cxrs_p16_glsl_mesh(
                    vs.as_ptr(),
                    vs.len(),
                    vs.as_ptr(),
                    vs.len(),
                    fs.as_ptr(),
                    fs.len(),
                    units.as_ptr(),
                    units.len(),
                    0,
                    &mut mesh_buf,
                ),
                1
            );
            cxrs_p16_glsl_buf_free(mesh_buf.ptr, mesh_buf.len, mesh_buf.cap);

            let mut used = 0u8;
            let mut bl_buf = P16GlslBuf::default();
            let mut bl_err = P16GlslBuf::default();
            let bl_src = b"vec4 c = texture(sampler2D(h), uv);";
            assert_eq!(
                cxrs_p16_glsl_bindless_cap(
                    bl_src.as_ptr(),
                    bl_src.len(),
                    &mut used,
                    &mut bl_buf,
                    &mut bl_err,
                ),
                1
            );
            assert_eq!(used, 1);
            cxrs_p16_glsl_buf_free(bl_buf.ptr, bl_buf.len, bl_buf.cap);
            cxrs_p16_glsl_buf_free(bl_err.ptr, bl_err.len, bl_err.cap);

            // Toolchain
            assert_eq!(cxrs_p16_tc_version_pack(0, 1, 3, 0), VK_API_VERSION_1_3);
            assert_eq!(cxrs_p16_tc_version_at_least(VK_API_VERSION_1_3, 1, 3, 0), 1);
            assert_eq!(cxrs_p16_tc_classify_vendor(VK_VENDOR_NVIDIA), VK_VENDOR_KIND_NVIDIA);
            assert_eq!(cxrs_p16_tc_device_rank(VK_DEV_TYPE_DISCRETE), 3);
            let u = [3u8; 16];
            assert_eq!(cxrs_p16_tc_uuid_matches(u.as_ptr(), 16, u.as_ptr(), 16), 1);
            assert_eq!(cxrs_p16_tc_score_device(VK_DEV_TYPE_DISCRETE, VK_API_VERSION_1_3, 1, 1), 103);
            let req = TcDeviceRequirements {
                api_version: VK_API_VERSION_1_3,
                max_push_constants_size: 128,
                max_bindless_samplers: 1024,
                has_swapchain: 1,
                has_vk13_core: 1,
                has_draw_parameters: 1,
                has_draw_indirect_count: 1,
                has_timeline_semaphore: 1,
                has_shader_output_layer: 1,
                has_descriptor_indexing: 1,
                has_multi_draw_indirect: 1,
                has_draw_indirect_first_instance: 1,
                has_texture_compression_bc: 1,
                has_image_cube_array: 1,
                has_independent_blend: 1,
                has_robust_buffer_access: 1,
                has_geometry_shader: 1,
                has_graphics_compute_queue: 1,
                _pad: 0,
            };
            assert_eq!(cxrs_p16_tc_check_refusal(&req), TC_REFUSE_NONE);
            assert_eq!(cxrs_p16_tc_is_no_usable_driver(-9), 1);
            assert_eq!(
                cxrs_p16_tc_has_unresolved_include(b"#include \"x.h\"\n".as_ptr(), 15),
                1
            );
            let mut ascii_buf = *b"hi \xe2\x80\x94";
            cxrs_p16_tc_sanitize_ascii(ascii_buf.as_mut_ptr(), ascii_buf.len());
            assert!(ascii_buf.iter().all(|&b| b < 128));
            assert_eq!(cxrs_p16_tc_precompile_workers(20, 8), 8);

            let mut spv = [0u8; 20];
            spv[0..4].copy_from_slice(&SPIRV_MAGIC.to_le_bytes());
            spv[4..8].copy_from_slice(&SPIRV_VERSION_1_6.to_le_bytes());
            spv[12..16].copy_from_slice(&5u32.to_le_bytes());
            assert_eq!(cxrs_p16_tc_spirv_header_valid(spv.as_ptr(), spv.len()), 1);

            let mut hdr8 = [0u8; 8];
            assert_eq!(cxrs_p16_tc_cache_key_header(2, 5, hdr8.as_mut_ptr(), 8), 1);
            assert_eq!(u32::from_le_bytes([hdr8[0], hdr8[1], hdr8[2], hdr8[3]]), 2);
            assert_eq!(u32::from_le_bytes([hdr8[4], hdr8[5], hdr8[6], hdr8[7]]), 5);
        }
    }

    #[test]
    fn miri_null_and_misaligned_guards() {
        let mut mis_usize = MisalignedBuf::<32>::zeroed();
        let mut mis_u32 = MisalignedBuf::<32>::zeroed();
        let mut mis_i32 = MisalignedBuf::<32>::zeroed();
        let mut mis_buf = MisalignedBuf::<64>::zeroed();
        let mis_req = MisalignedBuf::<64>::zeroed();

        unsafe {
            cxrs_p16_glsl_buf_free(core::ptr::null_mut(), 0, 0);

            assert_eq!(cxrs_p16_loose_align_up(1, 16, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p16_loose_align_up(1, 16, mis_usize.mut_ptr::<usize>()), 0);

            assert_eq!(cxrs_p16_loose_ring_capacity(1, 16, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p16_loose_ring_capacity(1, 16, mis_usize.mut_ptr::<usize>()), 0);

            let mut ok_u32 = 0u32;
            assert_eq!(
                cxrs_p16_loose_std140_type(
                    b"vec4".as_ptr(),
                    4,
                    1,
                    mis_u32.mut_ptr::<u32>(),
                    &mut ok_u32,
                    &mut ok_u32,
                ),
                0
            );
            assert_eq!(
                cxrs_p16_loose_std140_pack(0, 16, 16, mis_usize.mut_ptr::<usize>(), core::ptr::null_mut()),
                0
            );

            assert_eq!(cxrs_p16_glsl_mask(core::ptr::null(), 0, core::ptr::null_mut()), 0);
            assert_eq!(cxrs_p16_glsl_mask(core::ptr::null(), 0, mis_buf.mut_ptr::<P16GlslBuf>()), 0);

            assert_eq!(
                cxrs_p16_glsl_resolve_int(b"1".as_ptr(), 1, core::ptr::null(), 0, mis_i32.mut_ptr::<i32>()),
                0
            );

            assert_eq!(cxrs_p16_glsl_scan_opaques(core::ptr::null(), 0, core::ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p16_glsl_scan_opaques(core::ptr::null(), 0, mis_buf.mut_ptr::<P16GlslBuf>()),
                0
            );

            let mut used = 0u8;
            let mut ok_buf = P16GlslBuf::default();
            assert_eq!(
                cxrs_p16_glsl_bindless_cap(
                    core::ptr::null(),
                    0,
                    &mut used,
                    mis_buf.mut_ptr::<P16GlslBuf>(),
                    &mut ok_buf,
                ),
                0
            );
            assert_eq!(
                cxrs_p16_glsl_translate(
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    0,
                    1,
                    0,
                    0,
                    mis_buf.mut_ptr::<P16GlslBuf>(),
                ),
                0
            );
            assert_eq!(
                cxrs_p16_glsl_compute(
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    0,
                    0,
                    mis_buf.mut_ptr::<P16GlslBuf>(),
                ),
                0
            );
            assert_eq!(
                cxrs_p16_glsl_mesh(
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    core::ptr::null(),
                    0,
                    0,
                    mis_buf.mut_ptr::<P16GlslBuf>(),
                ),
                0
            );

            assert_eq!(cxrs_p16_tc_check_refusal(core::ptr::null()), TC_REFUSE_API_VERSION);
            assert_eq!(
                cxrs_p16_tc_check_refusal(mis_req.ptr::<TcDeviceRequirements>()),
                TC_REFUSE_API_VERSION
            );
            assert_eq!(cxrs_p16_tc_cache_key_header(2, 0, core::ptr::null_mut(), 0), 0);
        }
    }
}
