use alloc::vec;

use cx_vk::pipeline::layout::SAMPLED_SLOTS;

use super::*;
use crate::colour::plan::stand_in;

fn entry(class: u8, binding: u32) -> PlanEntry {
    PlanEntry { binding, class, ..PlanEntry::default() }
}

/// The set of a stage that declares `(class, binding, name)` each, against `f` and `i`.
fn bound(declared: &[(u8, u32, &str)], f: &DispatchFrame, i: &DispatchImages, named: &[ImageBinding]) -> SetScratch {
    let plan: Vec<_> = declared.iter().map(|d| entry(d.0, d.1)).collect();
    let mut out = SetScratch::default();
    let own = BufferBinding { slot: 0, buffer: BufferId(9), offset: 512, bytes: 64 };
    let pass = BufferBinding { offset: 1024, bytes: 128, ..own };
    let p = DispatchPlan::of(&plan, |k| declared[k].2).unwrap();
    p.resolve(&SetIn { frame: f, images: i, named, now: 0 }, own, Some(pass), &mut out);
    out
}

fn frame() -> DispatchFrame {
    let mut f = DispatchFrame::zeroed();
    let of = |id: u32| BufferBinding { buffer: BufferId(id), ..BufferBinding::default() };
    f.binds.ubo[ubo::ZERO as usize] = of(100);
    f.binds.ssbo[ssbo::ZERO as usize] = of(200);
    for k in [ssbo::DRAW, ssbo::DRAW_IDX, ssbo::LIGHTS, ssbo::CLUSTER_COUNT, ssbo::CLUSTER_IDX, ssbo::MOVERS, ssbo::CHART] {
        f.binds.ssbo[k as usize] = of(200 + u32::from(k));
    }
    f.binds.stand_in[stand_in::TEX_2D as usize].image = ImageId(300);
    (f.deferred, f.stats) = (BufferId(103), BufferId(214));
    (f.g0, f.g1, f.g2, f.g3) = (ImageId(40), ImageId(41), ImageId(42), ImageId(43));
    (f.raw, f.linear) = (SamplerId(1), SamplerId(2));
    f
}

#[test]
fn a_declaration_is_known_by_its_slot_or_its_name() {
    let plan: Vec<_> = [3, 4, 5, 6, 7, 8, 9, 28, 28, 14, 3, 40, 12, 23].map(|b| entry(class::SAMPLED, b)).into();
    let names = [
        "uGb0", "uGb1", "uGb2", "uMoverOcc", "uGbDepth", "uVis", "uKey", "uLightVol", "uOther", "uVfHist", "uFolAlbedo", "uFolNormal", "uProbe",
        "uGb3",
    ];
    // the slot a second declaration sits on is another stage's: a real plan has each binding once
    let p = DispatchPlan::of(&plan, |i| names[i]).unwrap();
    assert_eq!(p.kinds(), [2, 3, 4, 1, 5, 6, 7, 9, 0, 8, 10, 11, 0, 12]);
    let blocks: Vec<_> = (0..16).map(|b| entry(class::SSBO, b)).collect();
    assert_eq!(DispatchPlan::of(&blocks, |_| "").unwrap().kinds(), [1, 2, 0, 0, 0, 0, 0, 0, 3, 5, 6, 7, 0, 8, 4, 0]);
    let uniforms: Vec<_> = (0..8).map(|b| entry(class::UBO, b)).collect();
    assert_eq!(DispatchPlan::of(&uniforms, |_| "").unwrap().kinds(), [2, 5, 0, 3, 1, 4, 0, 0]);
    let too_many: Vec<_> = (0..=SAMPLED_SLOTS).map(|b| entry(class::SAMPLED, b)).collect();
    assert_eq!(DispatchPlan::of(&too_many, |_| ""), None);
}

#[test]
fn blocks_are_the_dispatchs_own_or_the_zero_buffer() {
    let mut f = frame();
    let uniforms = [0, 1, 2, 3, 4, 5].map(|b| (class::UBO, b, ""));
    let storage = [0, 1, 2, 8, 9, 10, 11, 13, 14].map(|b| (class::SSBO, b, ""));
    let all: Vec<_> = uniforms.into_iter().chain(storage).collect();
    let ids = |s: &SetScratch| {
        let b = s.bindings();
        (b.uniforms.iter().map(|b| b.buffer.0).collect::<Vec<_>>(), b.storage.iter().map(|b| b.buffer.0).collect::<Vec<_>>())
    };
    let s = bound(&all, &f, &DispatchImages::default(), &[]);
    assert_eq!(ids(&s), (vec![9, 100, 100, 103, 9, 100], vec![206, 207, 200, 201, 202, 203, 204, 211, 214]));
    assert_eq!((s.bindings().uniforms[0].offset, s.bindings().uniforms[4].offset), (1024, 512));
    f.binds.ubo[ubo::PROBE_SH as usize] = BufferBinding { slot: 0, buffer: BufferId(5), offset: 0, bytes: 144 };
    f.binds.ubo[ubo::IMPULSES as usize].buffer = BufferId(6);
    f.binds.ssbo[ssbo::LIGHTS as usize].buffer = BufferId::NULL;
    f.stats = BufferId::NULL;
    let s = bound(&all, &f, &DispatchImages::default(), &[]);
    assert_eq!(ids(&s), (vec![9, 5, 100, 103, 9, 6], vec![206, 207, 200, 200, 202, 203, 204, 211, 200]));
    assert_eq!(s.bindings().uniforms[1].bytes, 144);
}

/// The pixels' own layers are bound on a frame that wrote them, and read as none on any other.
#[test]
fn the_layer_target_is_bound_only_where_it_was_written() {
    let mut f = frame();
    let id = |f: &DispatchFrame| bound(&[(class::SAMPLED, 23, "uGb3")], f, &DispatchImages::default(), &[]).bindings().sampled[0];
    assert_eq!((id(&f).slot, id(&f).image, id(&f).sampler), (23, ImageId(43), SamplerId::default()));
    f.g3 = ImageId::NULL;
    assert_eq!(id(&f).image, ImageId(300), "the stand-in, which is zero");
}

#[test]
fn an_image_that_is_not_there_falls_back_to_what_a_draw_reads() {
    let f = frame();
    let slots = [
        (3, "uGb0"), (6, "uMoverOcc"), (7, "uGbDepth"), (8, "uVis"), (9, "uKey"), (14, "uVfHist"), (28, "uLightVol"), (30, "uFolAlbedo"),
        (31, "uFolNormal"),
    ];
    let mut all: Vec<_> = slots.map(|(b, n)| (class::SAMPLED, b, n)).into();
    all.extend([(class::STORAGE_IMAGE, 0, ""), (class::STORAGE_IMAGE, 1, "")]);
    let none = bound(&all, &f, &DispatchImages::default(), &[ImageBinding { slot: 8, image: ImageId(77), ..ImageBinding::default() }]);
    let got: Vec<_> = none.bindings().sampled.iter().map(|b| b.image.0).collect();
    assert_eq!(got, [40, 300, 300, 77, 300, 300, 300, 300, 300], "by name first, then the stand-in");
    let id = |n: u32| ImageId(n);
    let i = DispatchImages {
        first: id(1), second: id(2), hist: id(3), depth: id(4), shadow_vis: id(5), shadow_key: id(6), mover_occ: id(7), light_vol: id(8),
        fol_albedo: id(9), fol_normal: id(10),
    };
    let s = bound(&all, &f, &i, &[]);
    let got: Vec<_> = s.bindings().sampled.iter().map(|b| (b.image.0, b.sampler.0)).collect();
    assert_eq!(got, [(40, 0), (7, 1), (4, 0), (5, 0), (6, 0), (3, 2), (8, 2), (9, 1), (10, 1)]);
    let stores: Vec<_> = s.bindings().storage_images.iter().map(|b| (b.slot, b.image.0)).collect();
    assert_eq!(stores, [(0, 1), (1, 2)]);
}
