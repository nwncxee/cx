//! Oracle: plans written by hand from the slot tables and the names the shipped stages declare.

use std::format;
use std::vec;
use std::vec::Vec;

use super::*;
use crate::colour::plan::usable;

fn o(name: &str, ty: &str, binding: u32, kind: u8) -> GlslOpaqueOut {
    GlslOpaqueOut { name: name.into(), ty: ty.into(), set: 0, binding, kind }
}

fn sampler(name: &str, ty: &str, binding: u32) -> GlslOpaqueOut {
    o(name, ty, binding, BIND_SAMPLED)
}

#[test]
fn blocks_go_by_slot_and_images_by_name() {
    let plan = build(&[
        sampler("uSunShadow", "sampler2DArrayShadow", 1),
        o("CxPass", "CxPass", 0, BIND_UNIFORM_BLOCK),
        o("uDecalNrm", "image2D", 2, BIND_STORAGE_IMAGE),
        o("CxDraw", "CxDraw", 0, BIND_STORAGE_BLOCK),
        o("CxMine", "CxMine", 9, BIND_UNIFORM_BLOCK),
        o("uDecalLayer", "image2D", 0, BIND_STORAGE_IMAGE),
        sampler("texUnit3", "sampler2D", 5),
        o("CxLoose", "CxLoose", 4, BIND_UNIFORM_BLOCK),
    ]);
    let got: Vec<_> = plan.iter().map(|e| (e.class, e.binding, e.kind, e.decl)).collect();
    assert_eq!(got, vec![
        (class::UBO, 0, ubo::PASS, 1),
        (class::UBO, 9, ubo::ZERO, 4),
        (class::UBO, 4, ubo::LOOSE, 7),
        (class::SSBO, 0, ssbo::DRAW, 3),
        (class::STORAGE_IMAGE, 2, decal::NORMAL, 2),
        (class::STORAGE_IMAGE, 0, decal::ALBEDO, 5),
        (class::SAMPLED, 1, sampled::SUN_SHADOW, 0),
        (class::SAMPLED, 5, sampled::TEX_UNIT, 6),
    ]);
    assert_eq!((plan[6].flags, plan[6].stand_in), (FLAG_SHADOW, stand_in::DEPTH_2D_ARRAY_SHADOW));
    assert_eq!((plan[7].unit, plan[7].flags, plan[7].stand_in), (3, 0, stand_in::TEX_2D));
}

#[test]
fn an_engine_unit_is_a_whole_number_past_the_diffuse() {
    let of = |n: &str| sampled_named(n);
    assert_eq!(of("texUnit1"), (sampled::TEX_UNIT, 1));
    assert_eq!(of("texUnit010"), (sampled::TEX_UNIT, 10));
    assert_eq!(of("texUnit0"), (sampled::STAND_IN, 0));
    assert_eq!(of("texUnit70000"), (sampled::TEX_UNIT, u16::MAX));
    assert_eq!(of("texUnitNoise"), (sampled::TEX_UNIT_NOISE, 0));
    for name in ["texUnit", "texUnit3x", "texUnit99999999999", "uLmA", ""] {
        assert_eq!(of(name), (sampled::CUSTOM_NAME, 0), "{name}");
    }
}

#[test]
fn a_second_sampler_on_a_binding_is_passed_over() {
    let plan = build(&[
        sampler("uSsao", "sampler2D", 13),
        sampler("uFbColor", "sampler2D", 13),
        sampler("uProbe", "samplerCube", 12),
        // past the bindings a word of seen bits covers
        sampler("uFirst", "sampler2D", 70),
        sampler("uSecond", "sampler2D", 70),
    ]);
    let got: Vec<_> = plan.iter().map(|e| (e.binding, e.kind, e.decl)).collect();
    assert_eq!(got, vec![(13, sampled::SSAO, 0), (12, sampled::PROBE, 2), (70, sampled::CUSTOM_NAME, 3)]);
}

#[test]
fn what_an_author_overdoes_is_left_out_and_never_refused() {
    let mut many: Vec<_> = (0..60).map(|k| sampler(&format!("uMine{k}"), "sampler2D", k)).collect();
    many.extend((0..20).map(|k| o("B", "B", k, BIND_UNIFORM_BLOCK)));
    many.extend((0..20).map(|k| o("S", "S", k, BIND_STORAGE_BLOCK)));
    many.extend((0..20).map(|k| o("I", "I", k, BIND_STORAGE_IMAGE)));
    many.push(GlslOpaqueOut { set: 1, ..sampler("cxTex", "sampler2D", 0) });
    let plan = build(&many);
    let n = |c| plan.iter().filter(|e| e.class == c).count() as u32;
    assert_eq!([n(class::UBO), n(class::SSBO), n(class::STORAGE_IMAGE), n(class::SAMPLED)],
        [UNIFORM_SLOTS, STORAGE_SLOTS, IMAGE_SLOTS, SAMPLED_SLOTS]);
    assert!(usable(&plan));
}

#[test]
fn what_a_plan_reads_is_a_bit_a_kind() {
    let r = Reads::of(&build(&[
        o("CxEngine", "CxEngine", 2, BIND_UNIFORM_BLOCK),
        o("CxContent", "CxContent", 15, BIND_STORAGE_BLOCK),
        sampler("uWxMap", "sampler2D", 18),
        sampler("uTex", "sampler2D", 0),
    ]));
    assert_eq!((r.ubo, r.ssbo, r.images), (1 << ubo::ENGINE, 1 << ssbo::CONTENT, 0));
    assert_eq!(r.sampled, 1 << sampled::CUSTOM_NAME | 1 << sampled::DIFFUSE);
    assert_eq!(Reads::of(&build(&[o("uDecalPbr", "image2D", 3, BIND_STORAGE_IMAGE)])).images, 1);
    assert_eq!(Reads::of(&[]), Reads::default());
}
