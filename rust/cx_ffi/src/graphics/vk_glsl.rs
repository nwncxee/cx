//! Phase 16 Slice 3 (`vk_glsl_p16`) C ABI exports and Miri alignment-guard tests:
//! - `Rhi/Bounds` overflow-free range & word-alignment checks
//! - `LooseBlock` alignment, integer kinds, array strides and member write bounds
//! - the GLSL translator for a pair or a compute stage the shim composed, and the opaque declarations of a text; the
//!   packed form a program crosses to C# in

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::mem::ManuallyDrop;

use cx_alloy::colour::declared;
use cx_core::graphics::vk::glsl::{
    GlslProgramOut, PushTailMember, bounds_in_words, bounds_in_words_i64, bounds_inside, bounds_inside_i64,
    glsl_scan_opaques, glsl_translate_compute, glsl_translate_graphics, loose_array_stride, loose_block_align_bytes,
    loose_is_int_kind, loose_member_write_offset,
};

use cx_core::graphics::vk::spirv_exact;

use crate::bytes_from_raw;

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

// ===========================================================================
// 3. The GLSL translator: wire codecs + exports
// ===========================================================================

pub(crate) fn read_u32_le(buf: &[u8], pos: &mut usize) -> Option<u32> {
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

pub(crate) fn read_str<'a>(buf: &'a [u8], pos: &mut usize) -> Option<&'a str> {
    let len = read_u32_le(buf, pos)? as usize;
    if buf.len().saturating_sub(*pos) < len {
        return None;
    }
    let s = core::str::from_utf8(&buf[*pos..*pos + len]).ok()?;
    *pos += len;
    Some(s)
}

pub(crate) fn push_str(dst: &mut Vec<u8>, s: &str) {
    dst.extend_from_slice(&(s.len() as u32).to_le_bytes());
    dst.extend_from_slice(s.as_bytes());
}

pub(crate) fn unpack_units(raw: &[u8]) -> BTreeMap<String, u32> {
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

/// A binding table as [`unpack_units`] reads it.
pub(crate) fn pack_units(units: &BTreeMap<String, u32>) -> Vec<u8> {
    let mut out = Vec::with_capacity(4 + units.len() * 24);
    out.extend_from_slice(&(units.len() as u32).to_le_bytes());
    for (name, binding) in units {
        push_str(&mut out, name);
        out.extend_from_slice(&binding.to_le_bytes());
    }
    out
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

pub(crate) fn pack_program(r: &GlslProgramOut) -> Vec<u8> {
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

    // its bind plan and what that reads, as `cx_alloy::colour` has them
    declared::pack(&r.opaques, &mut out);
    out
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
    exact: u8,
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
    let mut res = glsl_translate_graphics(
        vs,
        fs,
        &units,
        gl_depth != 0,
        &tail,
        tail_bytes,
        pull != 0,
        scalar_blocks != 0,
    );
    if exact != 0 {
        spirv_exact::mark(&mut res);
    }
    unsafe { *out_buf = vec_to_buf(pack_program(&res)) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p16_glsl_compute(
    cs_ptr: *const u8,
    cs_len: usize,
    units_ptr: *const u8,
    units_len: usize,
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
    let res = glsl_translate_compute(cs, &units, &[], 0, scalar_blocks != 0);
    unsafe { *out_buf = vec_to_buf(pack_program(&res)) };
    1
}

// ===========================================================================
// Miri-clean Unit & Alignment-Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;

    #[test]
    fn miri_bounds_and_loose_roundtrip() {
        assert_eq!(cxrs_p16_bounds_inside(96, 4, 100), 1);
        assert_eq!(cxrs_p16_bounds_inside(u64::MAX - 1, 4, 100), 0);
        assert_eq!(cxrs_p16_bounds_inside_i64(-1, 4, 100), 0);
        assert_eq!(cxrs_p16_bounds_in_words(8, 16, 100), 1);
        assert_eq!(cxrs_p16_bounds_in_words(2, 4, 100), 0);
        assert_eq!(cxrs_p16_bounds_in_words_i64(8, 16, 100), 1);

        unsafe {
            assert_eq!(cxrs_p16_loose_block_align(4), 16);
            assert_eq!(cxrs_p16_loose_member_span(16, 32, 16, 1, 16, 48), 32);
            assert_eq!(cxrs_p16_loose_is_int_kind(b"ivec3".as_ptr(), 5), 1);
            assert_eq!(cxrs_p16_loose_array_stride(32, 2), 16);
        }
    }

    #[test]
    fn miri_glsl_roundtrip() {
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
                    0,
                    &mut cs_buf,
                ),
                1
            );
            cxrs_p16_glsl_buf_free(cs_buf.ptr, cs_buf.len, cs_buf.cap);
        }
    }

    #[test]
    fn miri_null_and_misaligned_guards() {
        let mut mis_buf = MisalignedBuf::<64>::zeroed();

        unsafe {
            cxrs_p16_glsl_buf_free(core::ptr::null_mut(), 0, 0);

            assert_eq!(cxrs_p16_glsl_scan_opaques(core::ptr::null(), 0, core::ptr::null_mut()), 0);
            assert_eq!(
                cxrs_p16_glsl_scan_opaques(core::ptr::null(), 0, mis_buf.mut_ptr::<P16GlslBuf>()),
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
                    0,
                    mis_buf.mut_ptr::<P16GlslBuf>(),
                ),
                0
            );
        }
    }
}
