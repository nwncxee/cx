use core::ptr::{null, null_mut};

use super::*;
use crate::graphics::vk_glsl::cxrs_p16_glsl_buf_free;

const PLAIN: u32 = 0xff;
const POST_STACK: u8 = cx_alloy::PASS_STACK;
const NONE: Text = Text { ptr: null(), len: 0 };
const BAD_TEXT: Text = Text { ptr: null(), len: 1 };

fn text(s: &str) -> Text {
    Text { ptr: s.as_ptr(), len: s.len() }
}

fn taken(b: P16GlslBuf) -> Vec<u8> {
    let v = if b.ptr.is_null() { Vec::new() } else { unsafe { core::slice::from_raw_parts(b.ptr, b.len) }.to_vec() };
    unsafe { cxrs_p16_glsl_buf_free(b.ptr, b.len, b.cap) };
    v
}

#[test]
fn bad_arguments_are_refused() {
    let mut two = ProgOut::default();
    let mut pass = StagePassOut::default();
    let mut out = P16GlslBuf::default();
    let bad = HostedIn { fs: BAD_TEXT, images: NONE, native: 0 };
    let odd = null::<HostedIn>().wrapping_byte_add(1);
    unsafe {
        assert_eq!(cxrs_prog_load(null(), POST_STACK, 0, PLAIN, null(), 0, null_mut()), BAD);
        assert_eq!(cxrs_prog_load(null(), POST_STACK, 0, PLAIN, null(), 0, &mut two), BAD, "no device");
        assert_eq!(cxrs_prog_load(null(), POST_STACK, 0, 0, null(), 0, &mut two), BAD, "no such form");
        let (sided, owned) = (0x0008_00ff, 0x3ff);
        assert_eq!(cxrs_prog_load(null(), POST_STACK, 0, sided, null(), 0, &mut two), BAD, "only a dispatch takes a side");
        assert_eq!(cxrs_prog_load(null(), POST_STACK, 0, owned, null(), 0, &mut two), BAD, "only a dispatch is owned");
        assert_eq!(cxrs_prog_load(null(), cx_alloy::PASS_CULL, 0, PLAIN, &bad, 0, &mut two), BAD, "a dispatch hosts nothing");
        assert_eq!(cxrs_prog_load(null(), POST_STACK, 4, PLAIN, &bad, 0, &mut two), BAD);
        assert_eq!(cxrs_prog_load(null(), POST_STACK, 4, PLAIN, odd, 0, &mut two), BAD);
        assert_eq!(cxrs_prog_load_interface(null(), 9, null(), null(), 0, 0), BAD);
        assert_eq!(cxrs_prog_load_interface(null(), 9, &[NONE, BAD_TEXT, NONE], null(), 0, 0), BAD);
        assert_eq!(cxrs_prog_load_interface(null(), 9, &[NONE; 3], null(), 4, 0), BAD);
        assert_eq!(cxrs_prog_load_interface(null(), 9, &[NONE; 3], null(), 0, 0), BAD, "no device");
        assert_eq!(cxrs_prog_slot_text(POST_STACK, 0, PLAIN, null(), 0, null_mut()), 0);
        assert_eq!(cxrs_prog_slot_text(POST_STACK, 99, PLAIN, null(), 0, &mut out), 0);
        assert_eq!(cxrs_prog_slot_text(POST_STACK, 4, PLAIN, &bad, 0, &mut out), 0);
        assert_eq!(cxrs_prog_stage_units(null(), null(), 0, 6, &mut out), 0);
        assert_eq!(cxrs_prog_stage_units(&[BAD_TEXT, NONE], null(), 0, 6, &mut out), 0);
        assert_eq!(cxrs_prog_stage_units(&[NONE, NONE], null(), 0, 6, null_mut()), 0);
        assert_eq!(cxrs_prog_shared_unit(null(), 1, &mut out), 0);
        assert_eq!(cxrs_prog_shared_unit(null(), 0, null_mut()), 0);
        assert_eq!(cxrs_prog_weighted(null(), 1, 0, &mut out), 0);
        assert_eq!(cxrs_prog_weighted(&[NONE, BAD_TEXT], 1, 0, &mut out), 0);
        assert_eq!(cxrs_prog_weighted(&[NONE, NONE], 1, 0, null_mut()), 0);
        assert_eq!(cxrs_prog_load_stage_pass(null(), &[NONE; 3], 0, null_mut()), 0);
        assert_eq!(cxrs_prog_load_stage_pass(null(), &[NONE; 3], 0, &mut pass), 0, "no device");
        assert_eq!(cxrs_prog_load_stage_pass(null(), null(), 0, &mut pass), 0);
        assert_eq!(cxrs_prog_stage_pass_text(&[NONE, BAD_TEXT, NONE], 0, &mut out), 0);
        assert_eq!(cxrs_prog_stage_pass_text(&[NONE; 3], 0, null_mut()), 0);
        assert_eq!(cxrs_prog_stage_module(POST_STACK, 0, null(), 1, &mut out), 0);
        assert_eq!(cxrs_prog_stage_module(POST_STACK, 0, null(), 0, &mut out), 0, "no dispatch");
        assert_eq!(cxrs_prog_stage_module(POST_STACK, 0, null(), 0, null_mut()), 0);
        assert_eq!(cxrs_prog_module_refusal(null(), 0, 0, null(), 0, null_mut()), 0);
    }
    assert!(out.ptr.is_null() && [two.lost, two.declared, two.layout, pass.made.declared].iter().all(|b| b.ptr.is_null()));
}

#[test]
fn a_native_stages_images_cross_as_lines() {
    let list = images("0uA\n1uB\n2uC\n3uD\n");
    let bits: Vec<(&str, bool, bool)> = list.iter().map(|i| (i.name, i.history, i.volume)).collect();
    assert_eq!(bits, [("uA", false, false), ("uB", true, false), ("uC", false, true), ("uD", true, true)]);
    let mut out = P16GlslBuf::default();
    let fs = "uniform sampler2D uA;\nuniform sampler2D uB_prev;\n";
    assert_eq!(unsafe { cxrs_prog_stage_units(&[text(fs), text("0uA\n1uB\n")], null(), 0, 6, &mut out) }, 1);
    let units = unpack_units(&taken(out)).into_iter().collect::<Vec<_>>();
    assert_eq!(units, [("uA".into(), 36), ("uB_prev".into(), 37)]);
    assert_eq!(unsafe { cxrs_prog_stage_units(&[text(fs), text("0uA\n0uB\n")], null(), 0, 6, &mut out) }, 0);
    assert_eq!(taken(out), b"the program reads `uB_prev`, but `uB` is not declared `history`");
}

#[test]
fn a_modules_refusal_crosses() {
    let mut out = P16GlslBuf::default();
    let not = b"#version 460\n";
    assert_eq!(unsafe { cxrs_prog_module_refusal(not.as_ptr(), not.len(), 0, null(), 0, &mut out) }, 1);
    assert_eq!(taken(out), b"it does not open with SPIR-V's magic word");
    assert_eq!(unsafe { cxrs_prog_module_refusal(null(), 4, 0, null(), 0, &mut out) }, 1);
    assert_eq!(taken(out), b"a bad argument");
}

#[test]
fn texts_cross_by_slot() {
    let mut out = P16GlslBuf::default();
    // a slot with a short text: Miri interprets the building of it
    assert_eq!(unsafe { cxrs_prog_slot_text(cx_alloy::PASS_SSR, 3, PLAIN, null(), 0, &mut out) }, 1);
    assert!(taken(out).len() > 500);
    let clash = "uniform sampler2D uSrc;\nuniform sampler2D uHdr;\n";
    assert_eq!(unsafe { cxrs_prog_shared_unit(clash.as_ptr(), clash.len(), &mut out) }, 1);
    assert_eq!(taken(out), b"uSrc and uHdr on unit 10");
}
