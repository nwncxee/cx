use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;

use cx_vk::types::{BufferId, ImageId};

use super::*;
use crate::colour::plan::{PlanEntry, class};
use crate::reflect::{LooseField, Span};

/// The arenas' keys here: no device's, and no other test's.
const KEY: usize = 0xD151;
const OTHER: usize = 0xD152;

/// Every member a dispatch's fill knows, its elements' words and count, and whether it holds ints: vec3 and smaller packed as
/// the scalar layout packs them.
const EVERY: [(&str, i32, i32, bool); 80] = [
    ("uLocalCubes", 1, 1, true), ("uMaterial", 4, 1, false), ("uLightOcc", 2, 1, false), ("uLmMovers", 1, 1, true),
    ("uBinCap", 1, 1, true), ("uLightVolMap", 4, 1, false), ("uLightVolLive", 1, 1, true), ("uWalkCount", 1, 1, true),
    ("uMoverOccOn", 1, 1, true), ("uSlotLight", 1, 64, false), ("uSunMedia", 1, 1, false), ("uDisplayBlend", 1, 1, true),
    ("uRect", 4, 1, true), ("uInvVp", 16, 1, false), ("uProj", 16, 1, false), ("uView", 16, 1, false), ("uShSize", 2, 1, true),
    ("uShRes", 1, 1, true), ("uLightCount", 1, 1, true), ("uTiles", 1, 1, true), ("uFogParams", 4, 1, false),
    ("uFogColor", 4, 1, false), ("uEyePos", 3, 1, false), ("uFogOrigin", 4, 1, false), ("uFogSky", 3, 1, false),
    ("uFogSkyColor", 3, 1, false), ("uFogSun", 4, 1, false), ("uFogSunColor", 3, 1, false), ("uVFog", 4, 1, false),
    ("uVFogVp", 16, 1, false), ("uSkyVp", 16, 1, false), ("uSkyTerm", 4, 1, false), ("uWeather", 4, 1, false),
    ("uWeatherLook", 4, 1, false), ("uCoverVp", 16, 1, false), ("uCoverLayer", 4, 1, false), ("uWxEdge", 4, 1, false),
    ("uWxMapXf", 4, 1, false), ("uWxMapP", 4, 1, false), ("uLvMap", 4, 1, false), ("uLvRange", 2, 1, true), ("uGrid", 3, 1, true),
    ("uProjXY", 2, 1, false), ("uZ", 2, 1, false), ("uReach", 1, 1, false), ("uLightFloor", 2, 1, false), ("uLightFar", 1, 1, false),
    ("uVolLive", 1, 1, true), ("uAtten", 2, 1, false), ("uHot", 2, 1, false), ("uRel", 2, 1, false), ("uPad", 2, 1, false),
    ("uTally", 1, 1, true), ("uDynPage", 1, 64, false), ("uVfGrid", 3, 1, true), ("uVfZ", 3, 1, false), ("uVfInvVp", 16, 1, false),
    ("uVfEye", 3, 1, false), ("uVfFwd", 3, 1, false), ("uVfMed", 4, 1, false), ("uVfOrigin", 3, 1, false), ("uVfBank", 4, 1, false),
    ("uVfAerial", 1, 1, false), ("uVfHeight", 2, 1, false), ("uVfNoise", 2, 1, false), ("uVfDrift", 3, 1, false),
    ("uVfAmbient", 3, 1, false), ("uVfSky", 4, 1, false), ("uVfSun", 4, 1, false), ("uVfLocal", 3, 1, false), ("uVfPhase", 1, 1, false),
    ("uVfJitter", 3, 1, false), ("uVfPrevVp", 16, 1, false), ("uVfPrevZ", 4, 1, false), ("uVfRain", 2, 1, false),
    ("uVfCoverVp", 16, 1, false), ("uVfCoverLayer", 1, 1, false), ("uVfHidden", 1, 32, true), ("uVfTiles", 3, 1, true),
    ("uLocalMedia", 1, 1, false),
];

const SHADED: [&str; 11] = [
    "uLocalCubes", "uMaterial", "uLightOcc", "uLmMovers", "uBinCap", "uLightVolMap", "uWalkCount", "uMoverOccOn", "uSlotLight",
    "uSunMedia", "uFog",
];
const RECORDS: [&str; 8] = ["uRect", "uInvVp", "uProj", "uView", "uShSize", "uShRes", "uLightCount", "uTiles"];
const FOGGED: [&str; 10] =
    ["uFogParams", "uFogColor", "uEyePos", "uFogOrigin", "uFogSky", "uFogSkyColor", "uFogSun", "uFogSunColor", "uVFog", "uVFogVp"];

/// The members a kind writes.
fn written(k: u32) -> Vec<&'static str> {
    let shaded = SHADED.iter().filter(|n| **n != "uFog").chain(&FOGGED).copied();
    match k {
        kind::SHADE => shaded.collect(),
        kind::RECORD => shaded.chain(RECORDS).collect(),
        kind::FOLIAGE => [
            "uLocalCubes", "uMaterial", "uLightOcc", "uLightVolMap", "uLightVolLive", "uSunMedia", "uDisplayBlend", "uSkyVp", "uSkyTerm",
            "uWeather", "uWeatherLook", "uCoverVp", "uCoverLayer", "uWxEdge", "uWxMapXf", "uWxMapP",
        ]
        .into_iter()
        .chain(FOGGED)
        .collect(),
        kind::VOLUME => vec!["uLocalCubes", "uLvMap", "uLvRange"],
        kind::TABLE => vec![
            "uView", "uGrid", "uProjXY", "uZ", "uLightCount", "uReach", "uLightFloor", "uLightFar", "uBinCap", "uVolLive", "uAtten", "uHot",
            "uRel", "uPad", "uTally", "uDynPage",
        ],
        kind::FOG_LIGHT => {
            EVERY.iter().map(|m| m.0).filter(|n| n.starts_with("uVf") || ["uLocalCubes", "uSunMedia", "uLocalMedia"].contains(n)).collect()
        }
        _ => vec!["uVfGrid", "uVfZ", "uVfInvVp", "uVfEye", "uVfFwd", "uVfMed", "uVfOrigin", "uVfBank", "uVfAerial"],
    }
}

fn stage_of(members: &[(&str, i32, i32, bool)]) -> (Loose, Vec<i32>) {
    let (mut names, mut fields, mut offsets, mut at) = (String::new(), Vec::new(), Vec::new(), 0);
    for (n, words, count, ints) in members {
        let name = Span { at: names.len() as u32, len: n.len() as u32 };
        names.push_str(n);
        let stride = if *count > 1 { words * 4 } else { 0 };
        fields.push(LooseField { name, offset: at, bytes: words * count * 4, stride, ints: u32::from(*ints) });
        offsets.push(at);
        at += words * count * 4;
    }
    (Loose::of_shim("test", &names, &fields, (at as usize).next_multiple_of(16)).unwrap(), offsets)
}

/// A block's bytes as words of `T`, wherever the allocator put them.
fn lanes<T: Pod>(b: &[u8]) -> Vec<T> {
    b.chunks_exact(4).map(bytemuck::pod_read_unaligned).collect()
}

/// Terms with every word its own: a small number that is one as an int and as a float.
fn counted<T: Pod>(ints: bool, from: i32) -> T {
    let words: Vec<[u8; 4]> = (0..size_of::<T>() / 4)
        .map(|i| {
            let v = from + i as i32;
            if ints { v.to_ne_bytes() } else { (v as f32).to_ne_bytes() }
        })
        .collect();
    bytemuck::pod_read_unaligned(bytemuck::cast_slice(&words))
}

/// Which members of a stage that declares them all are not zero after a fill of `k` with no word of its terms zero.
fn touched(k: u32) -> Vec<&'static str> {
    let (mut loose, offsets) = stage_of(&EVERY);
    let locs = Locs::of(&loose);
    let of = DispatchTerms { kind: k, ..counted(false, 1) };
    let (feat, lit, table) = (counted(false, 1), counted(false, 1), counted(false, 1));
    let fog = FogTerms { veil: 0, ..counted(false, 1) };
    let t = Terms { of: &of, feat: Some(&feat), lit: Some(&lit), table: Some(&table), fog: Some(&fog), slots: &[3.0; 64], dark: &[5; 32] };
    let mut whole = None;
    let block = loose.write(|b| whole = locs.write(b, &t)).to_vec();
    assert_eq!(whole, Some(()));
    let words: Vec<u32> = lanes(&block);
    EVERY
        .iter()
        .zip(offsets)
        .filter(|((_, w, n, _), at)| {
            let of = &words[(*at / 4) as usize..][..(w * n) as usize];
            let set = of.iter().filter(|&&v| v != 0).count();
            assert!(set == 0 || set == of.len(), "a member is written whole or not at all");
            set != 0
        })
        .map(|((n, ..), _)| *n)
        .collect()
}

#[test]
#[cfg_attr(miri, ignore = "safe code, and a minute or two of it interpreted")]
fn a_kind_writes_its_own_members_whole_and_no_other() {
    for k in [kind::SHADE, kind::RECORD, kind::FOLIAGE, kind::VOLUME, kind::TABLE, kind::FOG_LIGHT, kind::FOG_SUM] {
        let (mut got, mut want) = (touched(k), written(k));
        got.sort_unstable();
        want.sort_unstable();
        assert_eq!(got, want, "kind {k}");
    }
}

/// The value of member `name` after a fill, as floats.
fn value(members: &[(&str, i32, i32, bool)], t: &Terms<'_>, name: &str) -> Vec<f32> {
    let (mut loose, offsets) = stage_of(members);
    let locs = Locs::of(&loose);
    let block = loose.write(|b| _ = locs.write(b, t)).to_vec();
    let i = members.iter().position(|m| m.0 == name).unwrap();
    let (_, w, n, ints) = members[i];
    block[offsets[i] as usize..][..(w * n * 4) as usize]
        .chunks_exact(4)
        .map(|c| {
            let c = c.try_into().unwrap();
            if ints { i32::from_ne_bytes(c) as f32 } else { f32::from_ne_bytes(c) }
        })
        .collect()
}

fn bare(of: &DispatchTerms) -> Terms<'_> {
    Terms { of, feat: None, lit: None, table: None, fog: None, slots: &[], dark: &[] }
}

#[test]
#[cfg_attr(miri, ignore = "safe code, and a minute or two of it interpreted")]
fn values_land_in_their_lanes() {
    let of = DispatchTerms {
        kind: kind::RECORD,
        rect: [3, 4, 640, 480],
        sh_size: [320, 240],
        sh_res: 2,
        light_count: 37,
        tiles: 2,
        bin_cap: 48,
        ..Zeroable::zeroed()
    };
    let mut slots = [0.0; 64];
    slots[63] = 9.0;
    let t = Terms { slots: &slots, ..bare(&of) };
    let unfogged: Vec<_> = EVERY.iter().filter(|m| m.0 != "uFogParams").copied().collect();
    assert_eq!(value(&unfogged, &t, "uRect"), [3.0, 4.0, 640.0, 480.0]);
    assert_eq!(value(&unfogged, &t, "uShSize"), [320.0, 240.0]);
    assert_eq!((value(&unfogged, &t, "uShRes"), value(&unfogged, &t, "uLightCount")), (vec![2.0], vec![37.0]));
    assert_eq!((value(&unfogged, &t, "uTiles"), value(&unfogged, &t, "uBinCap")), (vec![2.0], vec![48.0]));
    assert_eq!(value(&unfogged, &t, "uSlotLight")[62..], [0.0, 9.0]);

    let fog = FogTerms { rain: 0.8, veil: 1, tiles_w: 12, tiles_h: 8, outside_dark: 7, ..FogTerms::default() };
    let mut lit: LitTerms = Zeroable::zeroed();
    lit.cover_layer = [6.0, 1.0, 1.0, 1.0];
    let of = DispatchTerms { kind: kind::FOG_LIGHT, sun_media: 1.0, ..Zeroable::zeroed() };
    let t = Terms { fog: Some(&fog), lit: Some(&lit), dark: &[7, 8], ..bare(&of) };
    assert_eq!(value(&EVERY, &t, "uVfRain"), [0.8, 0.0], "under the veil the rain is the whole fog");
    assert_eq!(value(&EVERY, &t, "uVfTiles"), [12.0, 8.0, 1.0]);
    assert_eq!((value(&EVERY, &t, "uVfCoverLayer"), value(&EVERY, &t, "uLocalMedia")), (vec![6.0], vec![1.0]));
    assert_eq!(value(&EVERY, &t, "uVfHidden")[..3], [7.0, 8.0, 0.0]);
}

#[test]
#[cfg_attr(miri, ignore = "safe code, and a minute or two of it interpreted")]
fn a_foliage_override_without_the_weather_takes_none_of_it() {
    let of = DispatchTerms { kind: kind::FOLIAGE, ..Zeroable::zeroed() };
    let lit: LitTerms = counted(false, 1);
    let t = Terms { lit: Some(&lit), ..bare(&of) };
    let old: Vec<_> = EVERY.iter().filter(|m| !["uWeather", "uFogParams"].contains(&m.0)).copied().collect();
    for n in ["uWeatherLook", "uCoverVp", "uCoverLayer", "uWxEdge"] {
        assert!(value(&old, &t, n).iter().all(|&v| v == 0.0), "{n}");
    }
    assert!(value(&old, &t, "uSkyTerm").iter().all(|&v| v != 0.0) && value(&old, &t, "uWxMapP").iter().all(|&v| v != 0.0));
}

fn open(key: usize) {
    assert!(!ARENAS.lock().open(key, BufferId(77), 256).is_null());
}

fn used(key: usize) -> i32 {
    ARENAS.lock().head(key, |a| a.used).unwrap()
}

#[test]
fn a_fill_that_lacks_what_its_kind_reads_stages_nothing() {
    open(KEY);
    let mut d = DispatchState::new();
    let h = d.add(KEY, stage_of(&EVERY).0, DispatchPlan::of(&[], |_| "").unwrap());
    let staged = used(KEY);
    for k in [kind::SHADE, kind::RECORD, kind::FOLIAGE, kind::TABLE, kind::FOG_LIGHT, kind::FOG_SUM, 7] {
        let of = DispatchTerms { kind: k, ..Zeroable::zeroed() };
        assert_eq!(d.stage(KEY, h, &bare(&of), None, None), None, "kind {k}");
    }
    let of = DispatchTerms { kind: kind::VOLUME, ..Zeroable::zeroed() };
    assert_eq!(d.stage(KEY, h, &Terms { slots: &[0.0; 65], ..bare(&of) }, None, None), None);
    assert_eq!(d.stage(KEY, h, &Terms { dark: &[0; 33], ..bare(&of) }, None, None), None);
    assert_eq!(used(KEY), staged);
    assert!(d.stage(KEY, h, &bare(&of), None, None).is_some());
    ARENAS.lock().forget(KEY);
}

#[test]
fn a_stage_goes_with_the_shims_reflection_or_its_device() {
    open(OTHER);
    let mut d = DispatchState::new();
    let make = |d: &mut DispatchState, key| d.add(key, stage_of(&EVERY[..4]).0, DispatchPlan::of(&[], |_| "").unwrap());
    let of = DispatchTerms { kind: kind::VOLUME, ..Zeroable::zeroed() };
    let a = make(&mut d, OTHER);
    assert!(d.stage(OTHER, a, &bare(&of), None, None).is_some());
    assert_eq!(d.stage(KEY + 9, a, &bare(&of), None, None), None, "another device's");
    assert!(!d.remove(KEY + 9, a) && d.remove(OTHER, a) && !d.remove(OTHER, a));
    let b = make(&mut d, OTHER);
    assert_eq!((d.stage(OTHER, a, &bare(&of), None, None), a == b), (None, false), "its slot is another stage's now");
    d.forget(OTHER);
    assert_eq!(d.stage(OTHER, b, &bare(&of), None, None), None);
    ARENAS.lock().forget(OTHER);
}

#[test]
fn the_set_names_the_blocks_it_was_staged_with() {
    const K: usize = 0xD153;
    open(K);
    let plan = [0, 4].map(|binding| PlanEntry { binding, class: class::UBO, ..PlanEntry::default() });
    let mut d = DispatchState::new();
    let h = d.add(K, stage_of(&EVERY[..4]).0, DispatchPlan::of(&plan, |_| "").unwrap());
    let of = DispatchTerms { kind: kind::VOLUME, cubes: 5, ..Zeroable::zeroed() };
    let (frame, images) = (DispatchFrame::zeroed(), DispatchImages { first: ImageId(1), ..DispatchImages::default() });
    let set = SetIn { frame: &frame, images: &images, named: &[], now: 0 };
    let block = [1u8; 400];
    let pass = PassIn { block: &block, stamp: 8, mips: 0.0, since: 0 };
    let mut out = SetScratch::default();
    let at = d.stage(K, h, &bare(&of), Some(&pass), Some((&set, &mut out))).unwrap();
    assert_eq!(at, Staged { loose: 0, pass: 256 }, "the stage's block, then the pass's");
    let b = out.bindings();
    let of_slot = |s: u32| b.uniforms.iter().find(|b| b.slot == s).map(|b| (b.buffer, b.offset, b.bytes));
    assert_eq!((of_slot(0), of_slot(4)), (Some((BufferId(77), 256, 400)), Some((BufferId(77), 0, 32))));
    let next = d.stage(K, h, &bare(&of), Some(&pass), None).unwrap();
    assert_eq!((next.pass, next.loose > 256), (256, true), "the pass block is shared, a dispatch's own never");
    let queued = d.stage(K, h, &bare(&of), Some(&PassIn { since: next.loose, ..pass }), None).unwrap();
    assert!(queued.pass > queued.loose, "a list on another queue uploads its own copy");
    ARENAS.lock().forget(K);
}

/// An effect's stage binds as a draw does: its own by slot, then the frame's, then the stand-ins.
#[test]
fn an_effects_set_is_a_draws_over_the_callers_own() {
    use crate::colour::plan::{sampled, ssbo, ubo};
    use crate::frame::effect::{MaskTerms, SnowBlurTerms, kind as effects};
    const K: usize = 0xD154;
    open(K);
    let entry = |binding, class, kind| PlanEntry { binding, class, kind, ..PlanEntry::default() };
    let plan = [
        entry(5, class::UBO, ubo::LOOSE),
        entry(0, class::UBO, ubo::PASS),
        entry(1, class::SSBO, ssbo::ZERO),
        entry(2, class::SSBO, ssbo::ZERO),
        entry(0, class::STORAGE_IMAGE, 0),
        entry(3, class::SAMPLED, sampled::STAND_IN),
        entry(4, class::SAMPLED, sampled::STAND_IN),
    ];
    let mut d = DispatchState::new();
    let members = [("uSize", 2, 1, true), ("uParams", 4, 1, false), ("uMine", 4, 1, false)];
    let h = d.add(K, stage_of(&members).0, DispatchPlan::of(&plan, |_| "").unwrap());
    let mut fb = FrameBinds::default();
    fb.ubo[ubo::ZERO as usize].buffer = BufferId(800);
    fb.ssbo[ssbo::ZERO as usize].buffer = BufferId(801);
    fb.stand_in[0].image = ImageId(500);
    let own = Own {
        sampled: &[ImageBinding { slot: 4, image: ImageId(44), ..ImageBinding::default() }],
        images: &[ImageBinding { slot: 0, image: ImageId(40), ..ImageBinding::default() }],
        storage: &[BufferBinding { slot: 2, buffer: BufferId(22), ..BufferBinding::default() }],
        ..Own::default()
    };
    let t = SnowBlurTerms { size: [3, 4], params: [0.5; 4], ..SnowBlurTerms::zeroed() };
    let c = Call { kind: effects::SNOW_BLUR, terms: bytemuck::bytes_of(&t), feat: None, native: None };
    let mut out = SetScratch::default();
    let at = d.effect(K, h, &c, None, Some((&fb, &own, &mut out))).unwrap();
    assert_eq!(at, Staged { loose: 0, pass: -1 });
    let b = out.bindings();
    let block = |s: u32| b.uniforms.iter().find(|b| b.slot == s).map(|b| (b.buffer, b.offset, b.bytes)).unwrap();
    assert_eq!((block(5), block(0).0), ((BufferId(77), 0, 48), BufferId(800)), "with no pass block, the zero buffer");
    assert_eq!(b.storage.iter().map(|b| (b.slot, b.buffer)).collect::<Vec<_>>(), [(1, BufferId(801)), (2, BufferId(22))]);
    assert_eq!(b.storage_images.iter().map(|b| (b.slot, b.image)).collect::<Vec<_>>(), [(0, ImageId(40))]);
    assert_eq!(b.sampled.iter().map(|b| (b.slot, b.image)).collect::<Vec<_>>(), [(3, ImageId(500)), (4, ImageId(44))]);
    let words = ARENAS.lock().head(K, |a| lanes::<f32>(&a.bytes_mut()[..48])).unwrap();
    assert_eq!((words[0].to_bits(), words[1].to_bits(), words[4], words[8]), (3, 4, 0.5, 0.0), "a member it adds is zero");
    // the terms it is handed next are the ones it stages, and the pass block goes beside them
    let block_of = [1u8; 400];
    let pass = PassIn { block: &block_of, stamp: 8, mips: 0.0, since: 0 };
    let t = SnowBlurTerms { size: [5, 6], ..t };
    let next = d.effect(K, h, &Call { terms: bytemuck::bytes_of(&t), ..c }, Some(&pass), Some((&fb, &own, &mut out))).unwrap();
    assert_eq!(next, Staged { loose: 256, pass: 512 });
    let b = out.bindings();
    let at = |s: u32| b.uniforms.iter().find(|b| b.slot == s).map(|b| (b.offset, b.bytes)).unwrap();
    assert_eq!((at(5), at(0)), ((256, 48), (512, 400)));
    assert_eq!(ARENAS.lock().head(K, |a| lanes::<i32>(&a.bytes_mut()[256..264])).unwrap(), [5, 6]);
    // another kind's terms on the same stage are resolved anew; what cannot be filled or bound is refused, staging nothing
    let mask = MaskTerms::zeroed();
    let c2 = Call { kind: effects::MASK, terms: bytemuck::bytes_of(&mask), ..c };
    assert!(d.effect(K, h, &c2, None, Some((&fb, &own, &mut out))).is_some() && d.effect(K, h, &c, None, Some((&fb, &own, &mut out))).is_some());
    let was = used(K);
    assert_eq!(d.effect(K, h, &Call { kind: effects::MASK, ..c }, None, Some((&fb, &own, &mut out))), None, "another kind's bytes");
    assert_eq!(d.effect(K, h + 1, &c, None, Some((&fb, &own, &mut out))), None);
    assert_eq!(d.effect(K + 9, h, &c, None, Some((&fb, &own, &mut out))), None);
    assert_eq!(used(K), was);
    fb.ubo[ubo::ZERO as usize].buffer = BufferId::NULL;
    assert_eq!(d.effect(K, h, &c, None, Some((&fb, &own, &mut out))), None, "a declared block with nothing to read");
    ARENAS.lock().forget(K);
}

/// Every word of every struct a fill is handed reaches some kind's block, but [`DispatchTerms::kind`]: a term added to a
/// struct and forgotten in the fill fails here.
#[test]
#[cfg_attr(miri, ignore = "safe code, and a minute or two of it interpreted")]
fn every_term_reaches_a_block() {
    let (mut loose, _) = stage_of(&EVERY);
    let locs = Locs::of(&loose);
    let mut fill = |of: &DispatchTerms, table: &TableTerms, fog: &FogTerms| -> Vec<Vec<u8>> {
        let (feat, lit) = (counted(false, 1), counted(false, 1));
        (0..=kind::FOG_SUM)
            .map(|kind| {
                let of = DispatchTerms { kind, ..*of };
                let t = Terms { feat: Some(&feat), lit: Some(&lit), table: Some(table), fog: Some(fog), ..bare(&of) };
                loose.write(|b| _ = locs.write(b, &t)).to_vec()
            })
            .collect()
    };
    let (of, table, fog): (DispatchTerms, TableTerms, FogTerms) = (counted(false, 1), counted(false, 1), counted(false, 1));
    let fog = FogTerms { veil: 0, outside_dark: 0, ..fog };
    let was = fill(&of, &table, &fog);
    fn at<T: Pod>(t: &T, i: usize) -> T {
        let mut t = *t;
        bytemuck::cast_slice_mut::<u8, u32>(bytemuck::bytes_of_mut(&mut t))[i] ^= 1;
        t
    }
    for i in (0..size_of::<DispatchTerms>() / 4).filter(|&i| i != core::mem::offset_of!(DispatchTerms, kind) / 4) {
        assert_ne!(fill(&at(&of, i), &table, &fog), was, "word {i} of DispatchTerms is written nowhere");
    }
    for i in 0..size_of::<TableTerms>() / 4 {
        assert_ne!(fill(&of, &at(&table, i), &fog), was, "word {i} of TableTerms is written nowhere");
    }
    for i in 0..size_of::<FogTerms>() / 4 {
        assert_ne!(fill(&of, &table, &at(&fog, i)), was, "word {i} of FogTerms is written nowhere");
    }
}
