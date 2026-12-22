//! Phase 17 Slice 2 (`alloy_core_p17`) C ABI exports and Miri alignment-guard tests for
//! `cx_core::alloy_core_stages`:
//! - `ContentStage` / `ContentStage.Split` / `ContentStage.Text`
//! - `VanillaShader`
//! - `ContentPrograms`
//! - `WorldImpulses`
//! - `RendererContract` & `RenderPasses`
//!
//! All multi-field struct outputs are returned via out-pointers for Win64 ABI compliance.

use alloc::vec::Vec;
use core::mem::{ManuallyDrop, size_of};

use cx_core::alloy::core::{
    BlastOutcome, BuildVersion, ContentPairFlags, ContentPairVerdict, ContentSettlePlan,
    HeavyWaveReq, IMP_MAX_SLOTS, ImpulseBlockRaw, IncludeSpan, LibRegionSpan, PassOrderResult,
    SpliceMarkerSpan, StageFacts, WaveEnvelopeOut, WorldImpulsesCore, ac_alloy_branch,
    ac_blank_comments, ac_block_safe, ac_brace_delta, ac_content_grow_cap, ac_content_pair_hash,
    ac_content_pair_verdict, ac_content_settle_plan, ac_content_slot_of_feat,
    ac_content_twin_mask, ac_defined_cx_mask, ac_depth_safe, ac_edge_cache_should_clear,
    ac_epoch_bump, ac_find_lib_region, ac_flare_safe, ac_gl_depth, ac_has_main_out, ac_has_splice,
    ac_imp_count_live, ac_imp_model_hash, ac_imp_wave_envelope, ac_include_allowed,
    ac_indexed_rewrite, ac_is_stock_pair, ac_join_clauses, ac_keeps_alpha, ac_keyholing_value,
    ac_main_text_transform, ac_map_slot_bits, ac_own_copies, ac_parse_build_version,
    ac_parse_include_line, ac_parse_splice_marker, ac_pass_id_of_name, ac_pass_safe,
    ac_pinned_end_step, ac_record_safe, ac_slot_safe, ac_split_main, ac_stage_branch,
    ac_stage_facts, ac_stock_shaped, ac_strip_comments_to_space, ac_strip_directives,
    ac_strip_line_comments, ac_to_working_colour, ac_unshadow, ac_validate_pass_order,
    ac_validate_stub, ac_writes_alpha,
};

use crate::bytes_from_raw;

/// Owned Rust byte buffer returned across FFI; must be freed via `cxrs_p17_ac_buf_free`.
#[repr(C)]
#[derive(Copy, Clone, Debug)]
pub struct P17AcBuf {
    pub ptr: *mut u8,
    pub len: usize,
    pub cap: usize,
}

impl Default for P17AcBuf {
    fn default() -> Self {
        Self {
            ptr: core::ptr::null_mut(),
            len: 0,
            cap: 0,
        }
    }
}

/// Fixed-size metadata returned by `cxrs_p17_ac_split_main`.
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct P17AcSplitMeta {
    pub post: u8,
    pub alpha_post: u8,
    pub unlit_post: u8,
    pub sets_alpha: u8,
    pub cuts: u8,
    pub has_refused: u8,
    pub self_illum: u8,
    pub _pad0: u8,
    pub note_count: u32,
}

#[inline]
fn ptr_ok<T>(p: *const T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
fn mut_ptr_ok<T>(p: *mut T) -> bool {
    !p.is_null() && p.is_aligned()
}

#[inline]
unsafe fn bytes_checked<'a>(ptr: *const u8, len: usize) -> Option<&'a [u8]> {
    if len == 0 {
        return Some(&[]);
    }
    if ptr.is_null() || len > isize::MAX as usize {
        return None;
    }
    Some(unsafe { bytes_from_raw(ptr, len) })
}

#[inline]
unsafe fn str_checked<'a>(ptr: *const u8, len: usize) -> Option<&'a str> {
    let bytes = unsafe { bytes_checked(ptr, len)? };
    core::str::from_utf8(bytes).ok()
}

#[inline]
unsafe fn slice_from_raw_mut<'a, T>(ptr: *mut T, len: usize) -> Option<&'a mut [T]> {
    if len == 0 {
        return Some(&mut []);
    }
    let elem = size_of::<T>();
    if ptr.is_null() || !ptr.is_aligned() || elem == 0 || len > (isize::MAX as usize) / elem {
        return None;
    }
    Some(unsafe { core::slice::from_raw_parts_mut(ptr, len) })
}

fn vec_to_buf(v: Vec<u8>) -> P17AcBuf {
    if v.capacity() == 0 {
        return P17AcBuf::default();
    }
    let mut md = ManuallyDrop::new(v);
    P17AcBuf {
        ptr: md.as_mut_ptr(),
        len: md.len(),
        cap: md.capacity(),
    }
}

fn push_len_prefixed(dst: &mut Vec<u8>, bytes: &[u8]) {
    let n = if bytes.len() <= u32::MAX as usize {
        bytes.len() as u32
    } else {
        u32::MAX
    };
    dst.extend_from_slice(&n.to_le_bytes());
    dst.extend_from_slice(&bytes[..n as usize]);
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_buf_free(ptr: *mut u8, len: usize, cap: usize) {
    if !ptr.is_null() && cap > 0 && len <= cap {
        unsafe { drop(Vec::from_raw_parts(ptr, len, cap)) };
    }
}

// ===========================================================================
// 1. ContentStage / Split / Text
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_parse_build_version(
    ptr: *const u8,
    len: usize,
    out: *mut BuildVersion,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = ac_parse_build_version(bytes) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_blank_comments(
    ptr: *const u8,
    len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_blank_comments(bytes)) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_strip_comments_to_space(
    ptr: *const u8,
    len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_strip_comments_to_space(s).into_bytes()) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_strip_directives(
    ptr: *const u8,
    len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_strip_directives(s).into_bytes()) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_strip_line_comments(
    ptr: *const u8,
    len: usize,
    in_block: *mut u8,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(in_block) || !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    let mut blk = unsafe { *in_block != 0 };
    let res = ac_strip_line_comments(s, &mut blk);
    unsafe {
        *in_block = u8::from(blk);
        *out_buf = vec_to_buf(res.into_bytes());
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_brace_delta(ptr: *const u8, len: usize) -> i32 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    ac_brace_delta(bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_keyholing_value(ptr: *const u8, len: usize) -> i32 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return -1;
    };
    ac_keyholing_value(bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_map_slot_bits(ptr: *const u8, len: usize) -> u32 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    ac_map_slot_bits(bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_defined_cx_mask(ptr: *const u8, len: usize) -> u32 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    ac_defined_cx_mask(bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_keeps_alpha(ptr: *const u8, len: usize, at: usize) -> u8 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    u8::from(ac_keeps_alpha(bytes, at))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_writes_alpha(ptr: *const u8, len: usize) -> u8 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    u8::from(ac_writes_alpha(bytes))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_stage_facts(
    text_ptr: *const u8,
    text_len: usize,
    flat_ptr: *const u8,
    flat_len: usize,
    fragment: u8,
    sky: u8,
    out: *mut StageFacts,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(text) = (unsafe { bytes_checked(text_ptr, text_len) }) else {
        return 0;
    };
    let Some(flat) = (unsafe { bytes_checked(flat_ptr, flat_len) }) else {
        return 0;
    };
    unsafe { *out = ac_stage_facts(text, flat, fragment != 0, sky != 0) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_stage_branch(
    ptr: *const u8,
    len: usize,
    fragment: u8,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_stage_branch(s, fragment != 0).into_bytes()) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_alloy_branch(
    ptr: *const u8,
    len: usize,
    cx_mask: u32,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_alloy_branch(s, cx_mask).into_bytes()) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_stock_shaped(
    ptr: *const u8,
    len: usize,
    fragment: u8,
) -> u8 {
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    u8::from(ac_stock_shaped(s, fragment != 0))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_unshadow(
    ptr: *const u8,
    len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_unshadow(s).into_bytes()) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_to_working_colour(
    ptr: *const u8,
    len: usize,
    target_ptr: *const u8,
    target_len: usize,
    has_target: u8,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    let target = if has_target != 0 {
        let Some(t) = (unsafe { str_checked(target_ptr, target_len) }) else {
            return 0;
        };
        Some(t)
    } else {
        None
    };
    unsafe { *out_buf = vec_to_buf(ac_to_working_colour(s, target).into_bytes()) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_indexed_rewrite(
    text_ptr: *const u8,
    text_len: usize,
    ident_ptr: *const u8,
    ident_len: usize,
    call_ptr: *const u8,
    call_len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(text) = (unsafe { str_checked(text_ptr, text_len) }) else {
        return 0;
    };
    let Some(ident) = (unsafe { str_checked(ident_ptr, ident_len) }) else {
        return 0;
    };
    let Some(call) = (unsafe { str_checked(call_ptr, call_len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_indexed_rewrite(text, ident, call).into_bytes()) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_own_copies(
    text_ptr: *const u8,
    text_len: usize,
    ahead_ptr: *const u8,
    ahead_len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(text) = (unsafe { str_checked(text_ptr, text_len) }) else {
        return 0;
    };
    let Some(ahead) = (unsafe { str_checked(ahead_ptr, ahead_len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_own_copies(text, ahead).into_bytes()) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_split_main(
    ptr: *const u8,
    len: usize,
    reads_lights: u8,
    writes_depth: u8,
    out_meta: *mut P17AcSplitMeta,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_meta) || !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    let r = ac_split_main(s, reads_lights != 0, writes_depth != 0);
    let mut payload = Vec::with_capacity(r.text.len() + 64);
    push_len_prefixed(&mut payload, r.text.as_bytes());
    let has_refused = match &r.refused {
        Some(msg) => {
            push_len_prefixed(&mut payload, msg.as_bytes());
            1u8
        }
        None => 0u8,
    };
    for note in &r.notes {
        push_len_prefixed(&mut payload, note.as_bytes());
    }
    unsafe {
        *out_meta = P17AcSplitMeta {
            post: u8::from(r.post),
            alpha_post: u8::from(r.alpha_post),
            unlit_post: u8::from(r.unlit_post),
            sets_alpha: u8::from(r.sets_alpha),
            cuts: u8::from(r.cuts),
            has_refused,
            self_illum: u8::from(r.self_illum),
            _pad0: 0,
            note_count: r.notes.len().min(u32::MAX as usize) as u32,
        };
        *out_buf = vec_to_buf(payload);
    }
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_ac_include_allowed(
    depth: usize,
    count: usize,
    is_cycle: u8,
    max_depth: usize,
    max_includes: usize,
) -> u8 {
    u8::from(ac_include_allowed(
        depth,
        count,
        is_cycle != 0,
        max_depth,
        max_includes,
    ))
}

// ===========================================================================
// 2. VanillaShader
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_has_splice(ptr: *const u8, len: usize) -> u8 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    u8::from(ac_has_splice(bytes))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_has_main_out(ptr: *const u8, len: usize) -> u8 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    u8::from(ac_has_main_out(bytes))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_parse_include_line(
    ptr: *const u8,
    len: usize,
    out: *mut IncludeSpan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = ac_parse_include_line(bytes) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_parse_splice_marker(
    ptr: *const u8,
    len: usize,
    from: usize,
    out: *mut SpliceMarkerSpan,
) -> u8 {
    if !mut_ptr_ok(out) || len > u32::MAX as usize || from > len {
        return 0;
    }
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out = ac_parse_splice_marker(bytes, from) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_gl_depth(
    ptr: *const u8,
    len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 0;
    }
    let Some(s) = (unsafe { str_checked(ptr, len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_gl_depth(s).into_bytes()) };
    1
}

/// Returns `1` if valid, `0` if a required stub function is missing (written to `out_missing`),
/// or `2` on invalid pointer/UTF-8 arguments.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_validate_stub(
    text_ptr: *const u8,
    text_len: usize,
    stub_ptr: *const u8,
    stub_len: usize,
    out_missing: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_missing) {
        return 2;
    }
    let Some(text) = (unsafe { str_checked(text_ptr, text_len) }) else {
        return 2;
    };
    let Some(stub) = (unsafe { str_checked(stub_ptr, stub_len) }) else {
        return 2;
    };
    match ac_validate_stub(text, stub) {
        None => {
            unsafe { *out_missing = P17AcBuf::default() };
            1
        }
        Some(missing) => {
            unsafe { *out_missing = vec_to_buf(missing.into_bytes()) };
            0
        }
    }
}

/// Returns `1` on success (transformed body in `out_buf`), `0` if `text` has no `main()`,
/// or `2` on invalid pointers/UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_main_text_transform(
    text_ptr: *const u8,
    text_len: usize,
    stock_ptr: *const u8,
    stock_len: usize,
    env_ptr: *const u8,
    env_len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) {
        return 2;
    }
    let Some(text) = (unsafe { str_checked(text_ptr, text_len) }) else {
        return 2;
    };
    let Some(stock) = (unsafe { str_checked(stock_ptr, stock_len) }) else {
        return 2;
    };
    let Some(env) = (unsafe { str_checked(env_ptr, env_len) }) else {
        return 2;
    };
    match ac_main_text_transform(text, stock, env) {
        Some(res) => {
            unsafe { *out_buf = vec_to_buf(res.into_bytes()) };
            1
        }
        None => {
            unsafe { *out_buf = P17AcBuf::default() };
            0
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_ac_edge_cache_should_clear(cur_edge: i64, req_edge: i64) -> u8 {
    u8::from(ac_edge_cache_should_clear(cur_edge, req_edge))
}

// ===========================================================================
// 3. ContentPrograms
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_content_pair_hash(
    vs_ptr: *const u8,
    vs_len: usize,
    fs_ptr: *const u8,
    fs_len: usize,
) -> u64 {
    let Some(vs) = (unsafe { bytes_checked(vs_ptr, vs_len) }) else {
        return 0;
    };
    let Some(fs) = (unsafe { bytes_checked(fs_ptr, fs_len) }) else {
        return 0;
    };
    ac_content_pair_hash(vs, fs)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_ac_content_grow_cap(cur_cap: usize, max_content: usize) -> usize {
    if max_content == 0 {
        return 0;
    }
    ac_content_grow_cap(cur_cap, max_content)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_ac_content_slot_of_feat(
    feat: i32,
    content0: i32,
    max_content: usize,
    count: usize,
    cap: usize,
) -> i32 {
    if content0 < 0 || max_content > (i32::MAX as usize) - (content0 as usize) {
        return -1;
    }
    ac_content_slot_of_feat(feat, content0, max_content, count, cap)
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_ac_epoch_bump(epoch: i32) -> i32 {
    ac_epoch_bump(epoch)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_content_pair_verdict(
    flags: *const ContentPairFlags,
    out: *mut ContentPairVerdict,
) -> u8 {
    if !ptr_ok(flags) || !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = ac_content_pair_verdict(*flags) };
    1
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_ac_content_twin_mask(
    forward_only: u8,
    own_depth: u8,
    lit_deferred: u8,
) -> u8 {
    ac_content_twin_mask(forward_only != 0, own_depth != 0, lit_deferred != 0)
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_content_settle_plan(
    vs_stock: u8,
    cuts: u8,
    sets_alpha: u8,
    plain: u8,
    failed: u8,
    writes_depth: u8,
    forward_only: u8,
    out: *mut ContentSettlePlan,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe {
        *out = ac_content_settle_plan(
            vs_stock != 0,
            cuts != 0,
            sets_alpha != 0,
            plain != 0,
            failed != 0,
            writes_depth != 0,
            forward_only != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_find_lib_region(
    lit_ptr: *const u8,
    lit_len: usize,
    open_ptr: *const u8,
    open_len: usize,
    close_ptr: *const u8,
    close_len: usize,
    out: *mut LibRegionSpan,
) -> u8 {
    if !mut_ptr_ok(out) || lit_len > u32::MAX as usize {
        return 0;
    }
    let Some(lit) = (unsafe { bytes_checked(lit_ptr, lit_len) }) else {
        return 0;
    };
    let Some(open) = (unsafe { bytes_checked(open_ptr, open_len) }) else {
        return 0;
    };
    let Some(close) = (unsafe { bytes_checked(close_ptr, close_len) }) else {
        return 0;
    };
    unsafe { *out = ac_find_lib_region(lit, open, close) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_is_stock_pair(
    has_nat_vs: u8,
    has_nat_fs: u8,
    has_vs: u8,
    vs_ptr: *const u8,
    vs_len: usize,
    has_fs: u8,
    fs_ptr: *const u8,
    fs_len: usize,
) -> u8 {
    let vs = if has_vs != 0 {
        let Some(s) = (unsafe { str_checked(vs_ptr, vs_len) }) else {
            return 0;
        };
        Some(s)
    } else {
        None
    };
    let fs = if has_fs != 0 {
        let Some(s) = (unsafe { str_checked(fs_ptr, fs_len) }) else {
            return 0;
        };
        Some(s)
    } else {
        None
    };
    u8::from(ac_is_stock_pair(has_nat_vs != 0, has_nat_fs != 0, vs, fs))
}

// ===========================================================================
// 4. WorldImpulses
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_init(core: *mut WorldImpulsesCore) -> u8 {
    if !mut_ptr_ok(core) {
        return 0;
    }
    unsafe { *core = WorldImpulsesCore::new() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_clear_active(core: *mut WorldImpulsesCore) -> u8 {
    if !mut_ptr_ok(core) {
        return 0;
    }
    unsafe { (*core).clear_active() };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_frame_step(
    core: *mut WorldImpulsesCore,
    enabled: u8,
    scene: u32,
    frame: i32,
    dt: f32,
) -> u8 {
    if !mut_ptr_ok(core) {
        return 0;
    }
    unsafe { (*core).frame_step(enabled != 0, scene, frame, dt) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_step(
    core: *mut WorldImpulsesCore,
    enabled: u8,
    dt: f32,
) -> u8 {
    if !mut_ptr_ok(core) {
        return 0;
    }
    unsafe { (*core).step(enabled != 0, dt) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_blast(
    core: *mut WorldImpulsesCore,
    enabled: u8,
    ax: f32,
    ay: f32,
    az: f32,
    floor_z: f32,
    radius: f32,
    tr: f32,
    tg: f32,
    tb: f32,
    glow_scale: f32,
    strength: f32,
    source_obj: u32,
    source_model: u32,
    out: *mut BlastOutcome,
) -> u8 {
    if !mut_ptr_ok(core) || !mut_ptr_ok(out) {
        return 0;
    }
    let res = unsafe {
        (*core).blast(
            enabled != 0,
            [ax, ay, az],
            floor_z,
            radius,
            [tr, tg, tb],
            glow_scale,
            strength,
            source_obj,
            source_model,
        )
    };
    unsafe { *out = res };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_set_wave_reach(
    core: *mut WorldImpulsesCore,
    slot: usize,
    reach_a: *const [f32; 4],
    reach_b: *const [f32; 4],
) -> u8 {
    if !mut_ptr_ok(core) || !ptr_ok(reach_a) || !ptr_ok(reach_b) || slot >= IMP_MAX_SLOTS {
        return 0;
    }
    unsafe { (*core).set_wave_reach(slot, *reach_a, *reach_b) };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_add_wake(
    core: *mut WorldImpulsesCore,
    enabled: u8,
    wx: f32,
    wy: f32,
    wz: f32,
    nx: f32,
    ny: f32,
    nz: f32,
    radius: f32,
    life: f32,
    tr: f32,
    tg: f32,
    tb: f32,
    crest_boost: f32,
    strength: f32,
    kind: u8,
    max_jump: f32,
) -> u8 {
    if !mut_ptr_ok(core) {
        return 0;
    }
    u8::from(unsafe {
        (*core).add_wake(
            enabled != 0,
            [wx, wy, wz],
            [nx, ny, nz],
            radius,
            life,
            [tr, tg, tb],
            crest_boost,
            strength,
            kind,
            max_jump,
        )
    })
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_combat_hit(
    core: *mut WorldImpulsesCore,
    enabled: u8,
    combat_on: u8,
    ax: f32,
    ay: f32,
    az: f32,
    px: f32,
    py: f32,
    mag: f32,
    max_jump: f32,
    out_heavy: *mut HeavyWaveReq,
) -> u8 {
    if !mut_ptr_ok(core) || !mut_ptr_ok(out_heavy) {
        return 0;
    }
    let req = unsafe {
        (*core).combat_hit(
            enabled != 0,
            combat_on != 0,
            [ax, ay, az],
            [px, py],
            mag,
            max_jump,
        )
    };
    unsafe { *out_heavy = req };
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_weapon_swing(
    core: *mut WorldImpulsesCore,
    enabled: u8,
    combat_on: u8,
    ox: f32,
    oy: f32,
    oz: f32,
    fx: f32,
    fy: f32,
    reach: f32,
    max_jump: f32,
) -> u8 {
    if !mut_ptr_ok(core) {
        return 0;
    }
    u8::from(unsafe {
        (*core).weapon_swing(
            enabled != 0,
            combat_on != 0,
            [ox, oy, oz],
            [fx, fy],
            reach,
            max_jump,
        )
    })
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_wave_envelope(
    elapsed: f32,
    target_r: f32,
    out: *mut WaveEnvelopeOut,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    unsafe { *out = ac_imp_wave_envelope(elapsed, target_r) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_model_hash(ptr: *const u8, len: usize) -> u32 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return 0;
    };
    ac_imp_model_hash(bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_count_live(
    core: *const WorldImpulsesCore,
    wakes: u8,
) -> i32 {
    if !ptr_ok(core) {
        return 0;
    }
    let c = unsafe { &*core };
    if wakes != 0 {
        if c.any_wakes == 0 {
            0
        } else {
            ac_imp_count_live(&c.wake_live) as i32
        }
    } else if c.any_waves == 0 {
        0
    } else {
        ac_imp_count_live(&c.live) as i32
    }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_pack_block(
    core: *const WorldImpulsesCore,
    enabled: u8,
    master: f32,
    grass: f32,
    water: f32,
    weather: f32,
    air_waves_on: u8,
    out_block: *mut ImpulseBlockRaw,
) -> u8 {
    if !ptr_ok(core) || !mut_ptr_ok(out_block) {
        return 0;
    }
    unsafe {
        *out_block = (*core).pack_block(
            enabled != 0,
            master,
            grass,
            water,
            weather,
            air_waves_on != 0,
        );
    }
    1
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_pack_waves(
    core: *const WorldImpulsesCore,
    enabled: u8,
    cap: usize,
    pos: *mut [f32; 4],
    param: *mut [f32; 4],
    tint: *mut [f32; 4],
    reach_a: *mut [f32; 4],
    reach_b: *mut [f32; 4],
) -> i32 {
    if !ptr_ok(core) {
        return 0;
    }
    let cap = cap.min(IMP_MAX_SLOTS);
    let outs = [pos, param, tint, reach_a, reach_b];
    for i in 0..outs.len() {
        if !crate::ranges_disjoint(core, 1, outs[i], cap) {
            return 0;
        }
        for j in (i + 1)..outs.len() {
            if !crate::ranges_disjoint(outs[i], cap, outs[j], cap) {
                return 0;
            }
        }
    }
    let Some(s_pos) = (unsafe { slice_from_raw_mut(pos, cap) }) else {
        return 0;
    };
    let Some(s_param) = (unsafe { slice_from_raw_mut(param, cap) }) else {
        return 0;
    };
    let Some(s_tint) = (unsafe { slice_from_raw_mut(tint, cap) }) else {
        return 0;
    };
    let Some(s_ra) = (unsafe { slice_from_raw_mut(reach_a, cap) }) else {
        return 0;
    };
    let Some(s_rb) = (unsafe { slice_from_raw_mut(reach_b, cap) }) else {
        return 0;
    };
    unsafe { (*core).pack_waves(enabled != 0, s_pos, s_param, s_tint, s_ra, s_rb) as i32 }
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_pack_wakes(
    core: *const WorldImpulsesCore,
    enabled: u8,
    cap: usize,
    start: *mut [f32; 4],
    end: *mut [f32; 4],
    tint: *mut [f32; 4],
) -> i32 {
    if !ptr_ok(core) {
        return 0;
    }
    let cap = cap.min(IMP_MAX_SLOTS);
    let outs = [start, end, tint];
    for i in 0..outs.len() {
        if !crate::ranges_disjoint(core, 1, outs[i], cap) {
            return 0;
        }
        for j in (i + 1)..outs.len() {
            if !crate::ranges_disjoint(outs[i], cap, outs[j], cap) {
                return 0;
            }
        }
    }
    let Some(s_start) = (unsafe { slice_from_raw_mut(start, cap) }) else {
        return 0;
    };
    let Some(s_end) = (unsafe { slice_from_raw_mut(end, cap) }) else {
        return 0;
    };
    let Some(s_tint) = (unsafe { slice_from_raw_mut(tint, cap) }) else {
        return 0;
    };
    unsafe { (*core).pack_wakes(enabled != 0, s_start, s_end, s_tint) as i32 }
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_sample_field(
    core: *const WorldImpulsesCore,
    ax: f32,
    ay: f32,
    az: f32,
    wave_speed: f32,
    wake_speed: f32,
    include_walkers: u8,
    exclude_obj: u32,
    exclude_model: u32,
    out_vec3: *mut [f32; 3],
) -> u8 {
    if !ptr_ok(core) || !mut_ptr_ok(out_vec3) {
        return 0;
    }
    unsafe {
        *out_vec3 = (*core).sample_field(
            [ax, ay, az],
            wave_speed,
            wake_speed,
            include_walkers != 0,
            exclude_obj,
            exclude_model,
        );
    }
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_imp_gust_mask_at(
    core: *const WorldImpulsesCore,
    enabled: u8,
    master: f32,
    x: f32,
    y: f32,
) -> f32 {
    if !ptr_ok(core) {
        return 1.0;
    }
    unsafe { (*core).gust_mask_at(enabled != 0, master, [x, y]) }
}

// ===========================================================================
// 5. RendererContract & RenderPasses
// ===========================================================================

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_depth_safe(
    vs_ptr: *const u8,
    vs_len: usize,
    clip_ptr: *const u8,
    clip_len: usize,
) -> u8 {
    let Some(vs) = (unsafe { bytes_checked(vs_ptr, vs_len) }) else {
        return 0;
    };
    let Some(clip) = (unsafe { bytes_checked(clip_ptr, clip_len) }) else {
        return 0;
    };
    u8::from(ac_depth_safe(vs, clip))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_record_safe(
    src_ptr: *const u8,
    src_len: usize,
    name_ptr: *const u8,
    name_len: usize,
    expected_floats: i32,
) -> u8 {
    let Some(src) = (unsafe { bytes_checked(src_ptr, src_len) }) else {
        return 0;
    };
    let Some(name) = (unsafe { bytes_checked(name_ptr, name_len) }) else {
        return 0;
    };
    u8::from(ac_record_safe(src, name, expected_floats))
}

/// `packed_names` is `\n`-separated required sampler names (empty -> vacuously true).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_slot_safe(
    fs_ptr: *const u8,
    fs_len: usize,
    packed_names_ptr: *const u8,
    packed_names_len: usize,
) -> u8 {
    let Some(fs) = (unsafe { bytes_checked(fs_ptr, fs_len) }) else {
        return 0;
    };
    let Some(packed) = (unsafe { bytes_checked(packed_names_ptr, packed_names_len) }) else {
        return 0;
    };
    if packed.is_empty() {
        return 1;
    }
    let reqs: Vec<&[u8]> = packed
        .split(|&b| b == b'\n')
        .filter(|s| !s.is_empty())
        .collect();
    u8::from(ac_slot_safe(fs, &reqs))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_flare_safe(
    vs_ptr: *const u8,
    vs_len: usize,
    fs_ptr: *const u8,
    fs_len: usize,
) -> u8 {
    let Some(vs) = (unsafe { bytes_checked(vs_ptr, vs_len) }) else {
        return 0;
    };
    let Some(fs) = (unsafe { bytes_checked(fs_ptr, fs_len) }) else {
        return 0;
    };
    u8::from(ac_flare_safe(vs, fs))
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_pass_safe(
    src_ptr: *const u8,
    src_len: usize,
    ref_ptr: *const u8,
    ref_len: usize,
) -> u8 {
    let Some(src) = (unsafe { str_checked(src_ptr, src_len) }) else {
        return 0;
    };
    let Some(ref_src) = (unsafe { str_checked(ref_ptr, ref_len) }) else {
        return 0;
    };
    u8::from(ac_pass_safe(src, ref_src))
}

#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn cxrs_p17_ac_block_safe(
    emb_ptr: *const u8,
    emb_len: usize,
    src_ptr: *const u8,
    src_len: usize,
    blk_ptr: *const u8,
    blk_len: usize,
    ref_ptr: *const u8,
    ref_len: usize,
) -> u8 {
    let Some(emb) = (unsafe { str_checked(emb_ptr, emb_len) }) else {
        return 0;
    };
    let Some(src) = (unsafe { str_checked(src_ptr, src_len) }) else {
        return 0;
    };
    let Some(blk) = (unsafe { str_checked(blk_ptr, blk_len) }) else {
        return 0;
    };
    let Some(ref_lib) = (unsafe { str_checked(ref_ptr, ref_len) }) else {
        return 0;
    };
    u8::from(ac_block_safe(emb, src, blk, ref_lib))
}

#[unsafe(no_mangle)]
pub extern "C" fn cxrs_p17_ac_pinned_end_step(cur_end: i32, offset: i32, size: i32) -> i32 {
    if cur_end < 0 {
        return 0;
    }
    ac_pinned_end_step(cur_end, offset, size)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_pass_id_of_name(ptr: *const u8, len: usize) -> i32 {
    let Some(bytes) = (unsafe { bytes_checked(ptr, len) }) else {
        return -1;
    };
    ac_pass_id_of_name(bytes)
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_validate_pass_order(
    ids_ptr: *const u8,
    rev_ptr: *const u8,
    len: usize,
    area_epoch: u64,
    out: *mut PassOrderResult,
) -> u8 {
    if !mut_ptr_ok(out) {
        return 0;
    }
    let Some(ids) = (unsafe { bytes_checked(ids_ptr, len) }) else {
        return 0;
    };
    let Some(rev) = (unsafe { bytes_checked(rev_ptr, len) }) else {
        return 0;
    };
    unsafe { *out = ac_validate_pass_order(ids, rev, area_epoch) };
    1
}

#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_p17_ac_join_clauses(
    a_ptr: *const u8,
    a_len: usize,
    b_ptr: *const u8,
    b_len: usize,
    out_buf: *mut P17AcBuf,
) -> u8 {
    if !mut_ptr_ok(out_buf) || a_len > usize::MAX / 2 || b_len > usize::MAX / 2 - 2 {
        return 0;
    }
    let Some(a) = (unsafe { bytes_checked(a_ptr, a_len) }) else {
        return 0;
    };
    let Some(b) = (unsafe { bytes_checked(b_ptr, b_len) }) else {
        return 0;
    };
    unsafe { *out_buf = vec_to_buf(ac_join_clauses(a, b)) };
    1
}

// ===========================================================================
// Miri-Safe FFI & Alignment-Guard Tests
// ===========================================================================

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_util::MisalignedBuf;
    use cx_core::alloy::core::{
        PASS_EMITSIM, PASS_ORDER_OK, PASS_PARTICLES, PASS_REVOKE_EXPLICIT, SPLICE_KIND_CONTENT,
    };

    unsafe fn take_buf_string(buf: P17AcBuf) -> alloc::string::String {
        if buf.ptr.is_null() || buf.len == 0 {
            unsafe { cxrs_p17_ac_buf_free(buf.ptr, buf.len, buf.cap) };
            return alloc::string::String::new();
        }
        let s = alloc::string::String::from_utf8(
            unsafe { core::slice::from_raw_parts(buf.ptr, buf.len) }.to_vec(),
        )
        .unwrap();
        unsafe { cxrs_p17_ac_buf_free(buf.ptr, buf.len, buf.cap) };
        s
    }

    #[test]
    fn null_misaligned_and_overflow_guards_reject_cleanly() {
        let mut mis = MisalignedBuf::<4096>::zeroed();
        let sample = b"8193.37-17";

        unsafe {
            // Null & misaligned out pointers
            assert_eq!(
                cxrs_p17_ac_parse_build_version(sample.as_ptr(), sample.len(), core::ptr::null_mut()),
                0
            );
            assert_eq!(
                cxrs_p17_ac_parse_build_version(
                    sample.as_ptr(),
                    sample.len(),
                    mis.mut_ptr::<BuildVersion>()
                ),
                0
            );
            // Null src with non-zero len
            let mut bv = BuildVersion::default();
            assert_eq!(
                cxrs_p17_ac_parse_build_version(core::ptr::null(), 5, &mut bv),
                0
            );
            // Overflowing len
            assert_eq!(
                cxrs_p17_ac_parse_build_version(sample.as_ptr(), usize::MAX, &mut bv),
                0
            );

            // Misaligned P17AcBuf / SplitMeta / StageFacts / SpliceMarkerSpan / PassOrderResult
            assert_eq!(
                cxrs_p17_ac_blank_comments(sample.as_ptr(), sample.len(), mis.mut_ptr::<P17AcBuf>()),
                0
            );
            assert_eq!(
                cxrs_p17_ac_stage_facts(
                    sample.as_ptr(),
                    sample.len(),
                    sample.as_ptr(),
                    sample.len(),
                    1,
                    0,
                    mis.mut_ptr::<StageFacts>()
                ),
                0
            );
            assert_eq!(
                cxrs_p17_ac_parse_splice_marker(
                    sample.as_ptr(),
                    sample.len(),
                    0,
                    mis.mut_ptr::<SpliceMarkerSpan>()
                ),
                0
            );
            // Alignment & null guards for ContentPairFlags (align 4) and ContentPairVerdict (align 1)
            let flags = ContentPairFlags::default();
            let mut verdict = ContentPairVerdict::default();
            assert_eq!(
                cxrs_p17_ac_content_pair_verdict(mis.ptr::<ContentPairFlags>(), &mut verdict),
                0
            );
            assert_eq!(
                cxrs_p17_ac_content_pair_verdict(core::ptr::null(), &mut verdict),
                0
            );
            assert_eq!(
                cxrs_p17_ac_content_pair_verdict(&flags, core::ptr::null_mut()),
                0
            );
            // cxrs_p17_ac_buf_free rejects null / cap==0 / len>cap cleanly without UB.
            cxrs_p17_ac_buf_free(core::ptr::null_mut(), 0, 0);
            cxrs_p17_ac_buf_free(core::ptr::null_mut(), 16, 16);
            let mut dummy = [0u8; 8];
            cxrs_p17_ac_buf_free(dummy.as_mut_ptr(), 4, 0);
            cxrs_p17_ac_buf_free(dummy.as_mut_ptr(), 8, 4);
            // WorldImpulsesCore pack_waves/pack_wakes aliasing & misaligned guards.
            let mut core_ok = WorldImpulsesCore::new();
            let mut v4_a = [[0.0f32; 4]; IMP_MAX_SLOTS];
            let mut v4_b = [[0.0f32; 4]; IMP_MAX_SLOTS];
            let mut v4_c = [[0.0f32; 4]; IMP_MAX_SLOTS];
            let mut v4_d = [[0.0f32; 4]; IMP_MAX_SLOTS];
            assert_eq!(
                cxrs_p17_ac_imp_pack_waves(
                    &core_ok,
                    1,
                    IMP_MAX_SLOTS,
                    v4_a.as_mut_ptr(),
                    v4_a.as_mut_ptr(), // aliased!
                    v4_b.as_mut_ptr(),
                    v4_c.as_mut_ptr(),
                    v4_d.as_mut_ptr(),
                ),
                0
            );
            assert_eq!(
                cxrs_p17_ac_imp_pack_wakes(
                    &core_ok,
                    1,
                    IMP_MAX_SLOTS,
                    v4_a.as_mut_ptr(),
                    v4_a.as_mut_ptr(), // aliased!
                    v4_b.as_mut_ptr(),
                ),
                0
            );
            assert_eq!(cxrs_p17_ac_imp_clear_active(mis.mut_ptr::<WorldImpulsesCore>()), 0);
            assert_eq!(cxrs_p17_ac_imp_step(mis.mut_ptr::<WorldImpulsesCore>(), 1, 0.1), 0);
            assert_eq!(
                cxrs_p17_ac_imp_combat_hit(
                    &mut core_ok,
                    1,
                    1,
                    0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0,
                    mis.mut_ptr::<HeavyWaveReq>(),
                ),
                0
            );
            assert_eq!(
                cxrs_p17_ac_imp_weapon_swing(mis.mut_ptr::<WorldImpulsesCore>(), 1, 1, 0.0, 0.0, 0.0, 1.0, 0.0, 1.0, 1.0),
                0
            );
            assert_eq!(cxrs_p17_ac_imp_count_live(mis.ptr::<WorldImpulsesCore>(), 0), 0);
            assert_eq!(cxrs_p17_ac_imp_gust_mask_at(mis.ptr::<WorldImpulsesCore>(), 1, 0.0, 0.0, 0.0), 1.0);
            assert_eq!(
                cxrs_p17_ac_validate_pass_order(
                    sample.as_ptr(),
                    sample.as_ptr(),
                    2,
                    1,
                    mis.mut_ptr::<PassOrderResult>()
                ),
                0
            );

            // Misaligned WorldImpulsesCore & ImpulseBlockRaw
            assert_eq!(cxrs_p17_ac_imp_init(mis.mut_ptr::<WorldImpulsesCore>()), 0);
            assert_eq!(
                cxrs_p17_ac_imp_wave_envelope(0.1, 5.0, mis.mut_ptr::<WaveEnvelopeOut>()),
                0
            );
            let mut core = WorldImpulsesCore::new();
            assert_eq!(
                cxrs_p17_ac_imp_pack_block(
                    &core,
                    1,
                    1.0,
                    1.0,
                    1.0,
                    1.0,
                    0,
                    mis.mut_ptr::<ImpulseBlockRaw>()
                ),
                0
            );
            assert_eq!(
                cxrs_p17_ac_imp_sample_field(
                    &core,
                    0.0,
                    0.0,
                    0.0,
                    10.0,
                    5.0,
                    1,
                    0,
                    0,
                    mis.mut_ptr::<[f32; 3]>()
                ),
                0
            );
            // OOB slot in set_wave_reach
            let r = [5.0f32; 4];
            assert_eq!(cxrs_p17_ac_imp_set_wave_reach(&mut core, IMP_MAX_SLOTS, &r, &r), 0);
        }
    }

    #[test]
    fn roundtrip_stage_split_splice_impulses_and_passes_under_miri() {
        unsafe {
            // 1. Build version
            let mut bv = BuildVersion::default();
            let s = b"8193.37-17";
            assert_eq!(cxrs_p17_ac_parse_build_version(s.as_ptr(), s.len(), &mut bv), 1);
            assert_eq!(bv.version, 8193);
            assert_eq!(bv.revision, 37);

            // 2. Unshadow + SplitMain roundtrip
            let src = b"void CxContentMain()\n{\n    float g = 0.5;\n    ApplyStandardShader();\n    FragmentColor.rgb += vec3(g);\n}\n";
            let mut meta = P17AcSplitMeta::default();
            let mut buf = P17AcBuf::default();
            assert_eq!(
                cxrs_p17_ac_split_main(src.as_ptr(), src.len(), 0, 0, &mut meta, &mut buf),
                1
            );
            assert_eq!(meta.post, 1);
            assert_eq!(meta.has_refused, 0);
            assert!(!buf.ptr.is_null() && buf.len >= 4);
            let payload = core::slice::from_raw_parts(buf.ptr, buf.len);
            let text_len = u32::from_le_bytes([payload[0], payload[1], payload[2], payload[3]]) as usize;
            let text = core::str::from_utf8(&payload[4..4 + text_len]).unwrap();
            assert!(text.contains("float cxHoist_g;"));
            assert!(text.contains("void CxContentPost()"));
            cxrs_p17_ac_buf_free(buf.ptr, buf.len, buf.cap);

            // 3. Splice marker
            let sp_src = b"// $VANILLA-CONTENT fs_a vs_b\nstub\n// $VANILLA-END\n";
            let mut sp = SpliceMarkerSpan::default();
            assert_eq!(cxrs_p17_ac_parse_splice_marker(sp_src.as_ptr(), sp_src.len(), 0, &mut sp), 1);
            assert_eq!(sp.kind, SPLICE_KIND_CONTENT);
            assert_eq!(sp.has_end, 1);

            // 4. WorldImpulses roundtrip
            let mut imp = WorldImpulsesCore::new();
            assert_eq!(cxrs_p17_ac_imp_init(&mut imp), 1);
            let mut blast = BlastOutcome::default();
            assert_eq!(
                cxrs_p17_ac_imp_blast(&mut imp, 1, 0.0, 0.0, 0.0, f32::NAN, 6.0, 1.0, 0.5, 0.1, 1.0, 1.0, 0, 0, &mut blast),
                1
            );
            assert_eq!(cxrs_p17_ac_imp_count_live(&imp, 0), 1);
            assert_eq!(cxrs_p17_ac_imp_step(&mut imp, 1, 0.1), 1);
            let mut blk = ImpulseBlockRaw::default();
            assert_eq!(cxrs_p17_ac_imp_pack_block(&imp, 1, 1.0, 1.0, 1.0, 1.0, 1, &mut blk), 1);
            assert_eq!(blk.counts[0], 1);
            assert_eq!(blk.counts[2], 1);
            assert_eq!(blk.counts[3], 1);

            // 5. RenderPasses order + join
            let ids = [PASS_EMITSIM, PASS_PARTICLES];
            let revs = [PASS_REVOKE_EXPLICIT, PASS_REVOKE_EXPLICIT];
            let mut pres = PassOrderResult::default();
            assert_eq!(
                cxrs_p17_ac_validate_pass_order(ids.as_ptr(), revs.as_ptr(), 2, 1, &mut pres),
                1
            );
            assert_eq!(pres.code, PASS_ORDER_OK);

            let mut jbuf = P17AcBuf::default();
            assert_eq!(
                cxrs_p17_ac_join_clauses(b"alpha".as_ptr(), 5, b"beta".as_ptr(), 4, &mut jbuf),
                1
            );
            assert_eq!(take_buf_string(jbuf), "alpha, beta");
        }
    }
}
