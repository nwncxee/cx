//! The world programs' loose blocks' C ABI (`cx_alloy::frame::fill`), for the shim's `AlloyRenderer.VkStageLoose`
//! and `VkEffect`.
//!
//! **Calls:** one per block filled, or one for a run of draws that differ in a member or two; a world bind whose terms compare equal to its program's last reuses the slice without one.
//! **Thread:** every export is the game thread's.

use alloc::vec::Vec;

use cx_alloy::frame::effect::{Call, bytes_of};
use cx_alloy::frame::feat::{FeatTerms, NativeTerms};
use cx_alloy::frame::fill::{BindTerms, FILLS, LitTerms, Terms};
use cx_alloy::programs::source::on_game_thread;
use cx_alloy::programs::graphics;
use cx_alloy::reflect::{Loose, LooseField};
use cx_core::graphics::vk::glsl::GlslLooseOut;
use cx_vk::Device;
use cx_vk::types::ShaderKind;

use super::pass::{bytes_in, bytes_out, dev_in, out_ok, slice_in};
use super::pass_gui::read_in;
use crate::graphics::vk_glsl::{P16GlslBuf, vec_to_buf};

/// A block's size that no uniform binding takes.
const BLOCK_MAX: usize = 1 << 20;

/// The layout of a program's loose block, `bytes` long, for its fills: `n` members named in the blob `names`. Its handle,
/// or 0 when refused. `dev` null for a check's.
///
/// # Safety
/// `dev` null or alive for the call; the others null or valid for their counts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_loose_add(
    dev: *const Device,
    label: *const u8,
    label_len: usize,
    names: *const u8,
    names_len: usize,
    fields: *const LooseField,
    n: usize,
    bytes: usize,
) -> u64 {
    if !on_game_thread() || bytes > BLOCK_MAX || (!dev.is_null() && unsafe { dev_in(dev) }.is_none()) {
        return 0;
    }
    let (label, names, fields) = unsafe { (bytes_in(label, label_len), bytes_in(names, names_len), slice_in(fields, n)) };
    let (Some(label), Some(names), Some(fields)) = (label, names, fields) else { return 0 };
    let (Ok(label), Ok(names)) = (core::str::from_utf8(label), core::str::from_utf8(names)) else { return 0 };
    Loose::of_shim(label, names, fields, bytes).map_or(0, |l| FILLS.lock().add(dev as usize, l))
}

/// The loose block of program `prog` of the table (`graphics::Handle`), for its fills: a handle of its own, which
/// [`cxrs_alloy_loose_remove`] retires with the program and the device with everything on it. 0 for a program `dev` does not
/// hold. Cold: once per program.
///
/// # Safety
/// `dev` null or alive for the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_loose_of(dev: *const Device, prog: u64) -> u64 {
    let Some(d) = (unsafe { dev_in(dev) }).filter(|_| on_game_thread()) else { return 0 };
    let of = graphics::with(d, prog, |v| Loose::of(v.label, &v.declares.loose, &v.layout.members, v.layout.bytes));
    of.flatten().map_or(0, |l| FILLS.lock().add(dev as usize, l))
}

/// The loose block of a program a check holds and no device does, laid out as the table's are (`graphics::laid_out`,
/// `Loose::of`): `declared` has a line a uniform, its type, name and array apart by tabs, `first` and `fragment` are its
/// modules, either empty. 0 when refused.
///
/// # Safety
/// Each pointer null or valid for its length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_loose_laid_out(
    label: *const u8,
    label_len: usize,
    declared: *const u8,
    declared_len: usize,
    first: *const u8,
    first_len: usize,
    fragment: *const u8,
    fragment_len: usize,
) -> u64 {
    if !on_game_thread() {
        return 0;
    }
    let texts = unsafe { (bytes_in(label, label_len), bytes_in(declared, declared_len)) };
    let modules = unsafe { (bytes_in(first, first_len), bytes_in(fragment, fragment_len)) };
    let ((Some(label), Some(declared)), (Some(first), Some(fragment))) = (texts, modules) else { return 0 };
    let (Ok(label), Ok(declared)) = (core::str::from_utf8(label), core::str::from_utf8(declared)) else { return 0 };
    let mut loose = Vec::new();
    for l in declared.lines() {
        let mut f = l.split('\t').map(Into::into);
        let (Some(ty), Some(name), Some(array)) = (f.next(), f.next(), f.next()) else { return 0 };
        loose.push(GlslLooseOut { ty, name, array });
    }
    let modules = [(ShaderKind::Vertex, first.to_vec()), (ShaderKind::Fragment, fragment.to_vec())];
    let at = graphics::laid_out(&loose, &modules);
    Loose::of(label, &loose, &at.members, at.bytes).map_or(0, |l| FILLS.lock().add(0, l))
}

/// The program behind `h` was freed. 1 when `key`'s device had it.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_loose_remove(key: usize, h: u64) -> u8 {
    u8::from(on_game_thread() && FILLS.lock().remove(key, h))
}

/// Fills program `h`'s block and stages it (`FillState::stage`): its offset in the arena of `key`, or -1.
///
/// # Safety
/// Each pointer null or readable; `bind` and `feat` are needed, `lit` by a lit program, `native` by one built from a
/// native stage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_loose_stage(
    key: usize,
    h: u64,
    bind: *const BindTerms,
    feat: *const FeatTerms,
    lit: *const LitTerms,
    native: *const NativeTerms,
    reuse: i32,
) -> i32 {
    if !on_game_thread() {
        return -1;
    }
    let (Some(bind), Some(feat)) = (unsafe { (read_in(bind), read_in(feat)) }) else { return -1 };
    let (lit, native) = unsafe { (read_in(lit), read_in(native)) };
    FILLS.lock().stage(key, h, &Terms { bind: &bind, feat: &feat, lit: lit.as_ref(), native: native.as_ref() }, reuse)
}

/// One effect's terms as the shim gathered them (C# mirror `RustAlloyEffectCall`): `kind` and its struct
/// (`cx_alloy::frame::effect`), the engine's state for a kind that takes any, a native stage's frame terms or null.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct EffectCall {
    pub terms: *const u8,
    pub feat: *const FeatTerms,
    pub native: *const NativeTerms,
    pub terms_len: u32,
    pub kind: u32,
}

/// `f` over `c`'s terms, copied in; `None` for a bad pointer or off the game's thread.
///
/// # Safety
/// `c` null or readable, its pointers null or valid for their counts.
pub(super) unsafe fn with_effect<R>(c: *const EffectCall, f: impl FnOnce(&Call<'_>) -> R) -> Option<R> {
    if !on_game_thread() {
        return None;
    }
    let c = unsafe { read_in(c) }?;
    let terms = unsafe { bytes_in(c.terms, c.terms_len as usize) }?;
    let (feat, native) = unsafe { (read_in(c.feat), read_in(c.native)) };
    Some(f(&Call { kind: c.kind, terms, feat: feat.as_ref(), native: native.as_ref() }))
}

/// Fills program `h`'s block with an effect's terms and stages it (`FillState::effect`), at `reuse` when the slice there holds
/// the same bytes (negative for none): its offset in the arena of `key`, or -1.
///
/// # Safety
/// As [`EffectCall`]'s pointers say.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_effect_stage(key: usize, h: u64, call: *const EffectCall, reuse: i32) -> i32 {
    unsafe { with_effect(call, |c| FILLS.lock().effect(key, h, c, reuse)) }.unwrap_or(-1)
}

/// The same into `out`, which is the block's `len` bytes (`FillState::effect_into`). 1 when it was filled.
///
/// # Safety
/// As [`cxrs_alloy_effect_stage`]; `out` null or writable for `len` bytes, and apart from what `call` names.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_effect_fill(key: usize, h: u64, call: *const EffectCall, out: *mut u8, len: usize) -> u8 {
    let Some(into) = (unsafe { bytes_out(out, len) }) else { return 0 };
    u8::from(unsafe { with_effect(call, |c| FILLS.lock().effect_into(key, h, c, into)) }.unwrap_or(false))
}

/// The blocks of `n` draws that differ in `words` words each has of its own (`FillState::effect_each`): their offsets into
/// `at`. 1 when every one was staged.
///
/// # Safety
/// As [`cxrs_alloy_effect_stage`]; `own` null or valid for `n * words` floats, `at` null or writable for `n`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_effect_each(
    key: usize,
    h: u64,
    call: *const EffectCall,
    own: *const f32,
    words: usize,
    n: usize,
    at: *mut i32,
) -> u8 {
    let Some(total) = n.checked_mul(words).filter(|&t| t <= BLOCK_MAX) else { return 0 };
    let Some(own) = (unsafe { slice_in(own, total) }) else { return 0 };
    if n == 0 || !out_ok(at) {
        return 0;
    }
    let at = unsafe { core::slice::from_raw_parts_mut(at, n) };
    u8::from(unsafe { with_effect(call, |c| FILLS.lock().effect_each(key, h, c, own, at)) }.unwrap_or(false))
}

/// The byte size of effect `kind`'s terms, for the shim's mirror check; 0 for no kind. The call's own for `u32::MAX`.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_effect_abi_size(kind: u32) -> usize {
    if kind == u32::MAX { size_of::<EffectCall>() } else { bytes_of(kind) }
}

/// The members of program `h`'s block into `*out`, packed: how many, then each one's name, offset, bytes, stride and whether it
/// holds integers. The block's size; 0 with nothing written for no program of `key`. Cold: a check, a line of the log, a
/// pass that writes two members of its own.
///
/// # Safety
/// `out` null or writable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_alloy_loose_members(key: usize, h: u64, out: *mut P16GlslBuf) -> usize {
    if !on_game_thread() || !out_ok(out) {
        return 0;
    }
    let packed = FILLS.lock().loose(key, h).map(|l| {
        let mut b = Vec::new();
        b.extend_from_slice(&(l.members().count() as u32).to_le_bytes());
        for (name, d) in l.members() {
            b.extend_from_slice(&(name.len() as u32).to_le_bytes());
            b.extend_from_slice(name.as_bytes());
            [d.offset, d.bytes, d.stride, i32::from(d.ints)].iter().for_each(|w| b.extend_from_slice(&w.to_le_bytes()));
        }
        (b, l.bytes())
    });
    let Some((b, bytes)) = packed else { return 0 };
    unsafe { out.write(vec_to_buf(b)) };
    bytes
}

/// The byte size of a shared struct, for the shim's mirror check: 0 `BindTerms`, 1 `LitTerms`, 2 `NativeTerms`,
/// 3 `LooseField`; 0 for another.
#[unsafe(no_mangle)]
pub extern "C" fn cxrs_alloy_loose_abi_size(which: u8) -> usize {
    match which {
        0 => size_of::<BindTerms>(),
        1 => size_of::<LitTerms>(),
        2 => size_of::<NativeTerms>(),
        3 => size_of::<LooseField>(),
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::vk_glsl::cxrs_p16_glsl_buf_free;
    use cx_alloy::reflect::Span;

    #[test]
    fn bad_pointers_and_unknown_programs_are_refused() {
        let null = core::ptr::null();
        assert_eq!(unsafe { cxrs_alloy_loose_add(null, core::ptr::null(), 3, core::ptr::null(), 0, core::ptr::null(), 0, 16) }, 0);
        assert_eq!(unsafe { cxrs_alloy_loose_add(null, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 2, 16) }, 0);
        assert_eq!(unsafe { cxrs_alloy_loose_add(null, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0, BLOCK_MAX + 1) }, 0);
        assert_eq!(unsafe { cxrs_alloy_loose_add(1 as *const Device, core::ptr::null(), 0, core::ptr::null(), 0, core::ptr::null(), 0, 16) }, 0);
        let (p, q, r) = (core::ptr::null(), core::ptr::null(), core::ptr::null());
        assert_eq!(unsafe { cxrs_alloy_loose_stage(0, 1, p, q, r, core::ptr::null(), -1) }, -1);
        assert_eq!(cxrs_alloy_loose_remove(0, u64::MAX), 0);
        assert_eq!(unsafe { cxrs_alloy_loose_of(null, 1) }, 0);
        let (line, none) = (b"mat4\tuVP", core::ptr::null());
        assert_eq!(unsafe { cxrs_alloy_loose_laid_out(none, 3, none, 0, none, 0, none, 0) }, 0);
        assert_eq!(unsafe { cxrs_alloy_loose_laid_out(none, 0, line.as_ptr(), 8, none, 0, none, 0) }, 0);
        assert_eq!(unsafe { cxrs_alloy_loose_members(0, u64::MAX, core::ptr::null_mut()) }, 0);
        let mut out = P16GlslBuf::default();
        assert_eq!(unsafe { cxrs_alloy_loose_members(0, u64::MAX, &mut out) }, 0);
        assert!(out.ptr.is_null());
    }

    #[test]
    fn a_block_s_members_are_read_back_as_they_were_handed_over() {
        let f = [
            LooseField { name: Span { at: 0, len: 2 }, offset: 0, bytes: 4, stride: 0, ints: 1 },
            LooseField { name: Span { at: 2, len: 3 }, offset: 16, bytes: 32, stride: 16, ints: 0 },
        ];
        let (label, names) = (b"two", b"uAuVs");
        let h = unsafe { cxrs_alloy_loose_add(core::ptr::null(), label.as_ptr(), 3, names.as_ptr(), 5, f.as_ptr(), 2, 48) };
        assert_ne!(h, 0);
        let mut out = P16GlslBuf::default();
        assert_eq!(unsafe { cxrs_alloy_loose_members(0, h, &mut out) }, 48);
        let mut want = vec![2, 0, 0, 0, 2, 0, 0, 0, b'u', b'A'];
        [0i32, 4, 0, 1, 3].iter().for_each(|w| want.extend_from_slice(&w.to_le_bytes()));
        want.extend_from_slice(b"uVs");
        [16i32, 32, 16, 0].iter().for_each(|w| want.extend_from_slice(&w.to_le_bytes()));
        assert_eq!(unsafe { core::slice::from_raw_parts(out.ptr, out.len) }, want);
        unsafe { cxrs_p16_glsl_buf_free(out.ptr, out.len, out.cap) };
        assert_eq!(cxrs_alloy_loose_remove(0, h), 1);
        assert_eq!(unsafe { cxrs_alloy_loose_members(0, h, &mut out) }, 0);
    }

    #[test]
    fn the_mirrors_have_their_sizes() {
        assert_eq!([0, 1, 2, 3, 4].map(|k| cxrs_alloy_loose_abi_size(k)), [144, 400, 164, 24, 0]);
    }
}
