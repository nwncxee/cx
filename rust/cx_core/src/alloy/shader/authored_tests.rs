use alloc::vec::Vec;

use super::authored::*;
use crate::graphics::vk::glsl::translator::GlslOpaqueOut;
use crate::graphics::vk::glsl::types::{BIND_SAMPLED, BIND_STORAGE_BLOCK, VK_STORAGE_BASE};

/// A minimal compute module whose every word is written by hand from the SPIR-V specification's binary layout and opcode
/// tables, so it knows nothing of the check or of the compiler. Its ids are 1 to 4.
const FIXTURE: [u32; 35] = [
    0x0723_0203, 1 << 16 | 3 << 8, 0, 5, 0, // magic, SPIR-V 1.3, generator, id bound, schema
    2 << 16 | 17, 1, // OpCapability Shader
    3 << 16 | 14, 0, 1, // OpMemoryModel Logical GLSL450
    5 << 16 | 15, 5, 1, 0x6E69_616D, 0, // OpEntryPoint GLCompute %1 "main"
    6 << 16 | 16, 1, 17, 1, 1, 1, // OpExecutionMode %1 LocalSize 1 1 1
    2 << 16 | 19, 2, // %2 = OpTypeVoid
    3 << 16 | 33, 3, 2, // %3 = OpTypeFunction %2
    5 << 16 | 54, 2, 1, 0, 3, // %1 = OpFunction %2 None %3
    2 << 16 | 248, 4, // %4 = OpLabel
    1 << 16 | 253, // OpReturn
    1 << 16 | 56, // OpFunctionEnd
];

fn bytes(words: &[u32]) -> Vec<u8> {
    words.iter().flat_map(|w| w.to_le_bytes()).collect()
}

/// The fixture with `decorations` after it.
fn decorated(decorations: &[[u32; 4]]) -> Vec<u8> {
    bytes(&[&FIXTURE[..], &decorations.concat()].concat())
}

const DECORATE: u32 = 4 << 16 | 71;

fn opaque(set: u32, binding: u32, kind: u8) -> GlslOpaqueOut {
    GlslOpaqueOut { name: "CxFixture".into(), ty: "CxFixture".into(), set, binding, kind }
}

#[test]
fn a_sound_module_is_taken_for_its_own_stage_alone() {
    let good = bytes(&FIXTURE);
    assert_eq!(refusal(&good, Kind::Compute, &[]), None);
    let why = refusal(&good, Kind::Fragment, &[]).unwrap();
    assert_eq!(why, "its entry point is execution model 5, not the Fragment stage's 4");
}

#[test]
fn one_wrong_word_is_refused() {
    for (what, at, word) in [
        ("its magic word", 0, 0x0723_0204),
        ("its version word", 1, 2 << 16),
        ("its id bound", 3, 0),
        ("its schema word", 4, 1),
        ("an instruction's word count", 5, 17),
        ("its entry point's name", 13, 0x6E69_616E),
    ] {
        let mut w = FIXTURE;
        w[at] = word;
        assert!(refusal(&bytes(&w), Kind::Compute, &[]).is_some(), "a module with {what} wrong");
    }
    let good = bytes(&FIXTURE);
    assert!(refusal(&good[..good.len() - 1], Kind::Compute, &[]).is_some(), "a part-word length");
    let glsl = b"#version 450\nlayout(local_size_x = 1) in;\nvoid main() { }\n";
    assert!(!crate::alloy::tails::spirv_is_module(glsl), "source is not read as a module");
    assert!(refusal(glsl, Kind::Compute, &[]).is_some());
}

#[test]
fn a_binding_the_host_does_not_name_is_refused() {
    let bound = decorated(&[[DECORATE, 4, 33, VK_STORAGE_BASE], [DECORATE, 4, 34, 0]]);
    assert_eq!(
        refusal(&bound, Kind::Compute, &[]).unwrap(),
        "it decorates set 0 binding 64, which no opaque the host binds names"
    );
    assert_eq!(refusal(&bound, Kind::Compute, &[opaque(0, 0, BIND_STORAGE_BLOCK)]), None);
    for wrong in [opaque(1, 0, BIND_STORAGE_BLOCK), opaque(0, 0, BIND_SAMPLED), opaque(0, 1, BIND_STORAGE_BLOCK)] {
        assert!(refusal(&bound, Kind::Compute, &[wrong]).is_some());
    }
}

#[test]
fn bindings_are_read_in_order_from_set_0() {
    let m = decorated(&[
        [DECORATE, 9, 33, 7],
        [DECORATE, 4, 34, 1],
        [DECORATE, 4, 33, 3],
        [DECORATE, 8, 33, 2],
        [DECORATE, 8, 34, 0],
    ]);
    assert_eq!(bindings(&m), [7, 2]);
    assert_eq!(bindings(&[]), [0u32; 0]);
    assert_eq!(bindings(&m[..m.len() - 6]), [7, 2], "a cut instruction ends the walk");
}
