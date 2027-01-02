use alloc::string::String;

use cx_vk::types::BufferId;

use super::*;
use crate::frame::arena::{ARENAS, ArenaHead, Why};
use crate::frame::feat::has;
use crate::frame::fill::FillState;
use crate::reflect::{LooseField, Span};

/// The arena's key here: no device's, and no other test's.
const KEY: usize = 0xEFFE;

/// A program of `members`, each a name, its words and whether GLSL declares it of an integer kind.
fn program<'a>(members: impl IntoIterator<Item = (&'a str, i32, bool)>) -> Loose {
    let (mut names, mut fields, mut at) = (String::new(), Vec::new(), 0);
    for (n, words, ints) in members {
        let name = Span { at: names.len() as u32, len: n.len() as u32 };
        names.push_str(n);
        fields.push(LooseField { name, offset: at, bytes: words * 4, stride: 0, ints: u32::from(ints) });
        at += words * 4;
    }
    Loose::of_shim("test", &names, &fields, (at as usize).next_multiple_of(16)).unwrap()
}

/// `k`'s own members, each with room for any type and the splash's array for all of its footfalls.
fn every(k: &Kind) -> Loose {
    let mut names = String::new();
    let mut fields = Vec::new();
    (k.names)(&mut |n| {
        let name = Span { at: names.len() as u32, len: n.len() as u32 };
        names.push_str(n);
        let lists = matches!(n, "uFoot" | "uPlanes" | "uAirHidden" | "uSheetGrid" | "uSheetWaterBox" | "uSheetItem" | "uSheetItemZ");
        let stride = if lists { 16 } else { 0 };
        fields.push(LooseField { name, offset: fields.len() as i32 * ROOM, bytes: ROOM, stride, ints: 0 });
    });
    Loose::of_shim("test", &names, &fields, fields.len() * ROOM as usize).unwrap()
}

/// The bytes [`every`] gives a member: room for the longest list, which is `uSheetItem`.
const ROOM: i32 = 16 * 64;

/// Terms whose every word is a number of its own, as a float and as an int, with every bit low enough to be a presence bit
/// set, and every lane of a sky's in use.
fn terms_of(k: &Kind) -> Vec<u32> {
    let mut t: Vec<u32> = (0..k.bytes / 4).map(|i| 0x3F80_00FF + ((i as u32) << 8)).collect();
    if k.id == kind::SKY {
        t[core::mem::offset_of!(SkyTerms, lanes_used) / 4..][..2].fill(u32::MAX);
    }
    t
}

fn filled(k: &Kind, p: &mut Loose, words: &[u32], feat: &FeatTerms) -> Vec<u8> {
    let r = Resolved::of(k.id, p).unwrap();
    let c = Call { kind: k.id, terms: bytemuck::cast_slice(words), feat: Some(feat), native: None };
    assert!(r.takes(&c));
    p.write(|b| r.write(b, &c)).to_vec()
}

fn lanes(b: &[u8]) -> Vec<f32> {
    b.chunks_exact(4).map(bytemuck::pod_read_unaligned).collect()
}

/// Every word of every kind's struct reaches its block: a term added to a struct and named nowhere fails here.
/// The change is past what an int loses as a float.
#[test]
#[cfg_attr(miri, ignore = "safe code, and a minute or two of it interpreted")]
fn every_term_reaches_the_block() {
    for (i, k) in KINDS.iter().enumerate() {
        assert_eq!(k.id as usize, i, "the kinds are numbered in their order");
        assert_eq!(bytes_of(k.id), k.bytes);
        let (mut p, feat) = (every(k), FeatTerms::default());
        let was = filled(k, &mut p, &terms_of(k), &feat);
        for w in 0..k.bytes / 4 {
            let mut t = terms_of(k);
            t[w] ^= 0x81;
            assert!(filled(k, &mut p, &t, &feat) != was, "word {w} of kind {} is written nowhere", k.id);
        }
        assert_eq!(p.stats().dropped, 0, "kind {}", k.id);
    }
    assert_eq!(bytes_of(KINDS.len() as u32), 0);
}

/// No two terms of a kind share a name: the second would hide the first.
#[test]
fn a_name_is_one_terms() {
    for k in KINDS {
        let mut names = Vec::new();
        (k.names)(&mut |n| names.push(String::from(n)));
        let n = names.len();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), n, "kind {}", k.id);
    }
}

#[test]
fn a_kind_takes_the_engines_state_it_says() {
    let feat = FeatTerms { fog: [1.0; 4], pixel: [2.0; 3], has: has::RUNTIME, wind: [3.0; 3], ..FeatTerms::default() };
    for (kind, want) in [(kind::SKY, [1.0, 2.0, 3.0]), (kind::PARTICLE, [1.0, 0.0, 0.0]), (kind::BEAM, [0.0; 3])] {
        let k = &KINDS[kind as usize];
        let mut p = program([("uFogParams", 4, false), ("uPixel", 4, false), ("uAreaWind", 4, false)]);
        let b = lanes(&filled(k, &mut p, &alloc::vec![0; k.bytes / 4], &feat));
        assert_eq!([b[0], b[4], b[8]], want, "kind {kind}");
    }
}

/// What only some of a struct's stages read is written under its bit, and left at zero without it.
#[test]
fn a_term_marked_with_a_bit_waits_for_it() {
    let bits = |kind: u32, members: &[(&str, i32, bool)], fill: &dyn Fn(u32) -> Vec<u8>| -> Vec<Vec<bool>> {
        let k = &KINDS[kind as usize];
        [0, 1, 2, 4, 8]
            .map(|has| {
                let mut p = program(members.iter().copied());
                let words: Vec<u32> = fill(has).chunks_exact(4).map(bytemuck::pod_read_unaligned).collect();
                let b = filled(k, &mut p, &words, &FeatTerms::default());
                let mut at = 0;
                members
                    .iter()
                    .map(|&(_, w, _)| {
                        at += w as usize * 4;
                        b[at - w as usize * 4..at].iter().any(|&x| x != 0)
                    })
                    .collect()
            })
            .into()
    };
    let one = |n: usize| alloc::vec![1u32; n / 4];
    let weather = |has: u32| {
        let t = WeatherTerms { has, ..bytemuck::pod_read_unaligned(bytemuck::cast_slice(&one(size_of::<WeatherTerms>()))) };
        bytemuck::bytes_of(&t).to_vec()
    };
    let got = bits(kind::WEATHER, &[("uBlur", 1, false), ("uScreen", 2, false), ("uCount", 1, true), ("uVp", 16, false), ("uLocalCubes", 1, true)], &weather);
    for (i, row) in got.iter().enumerate() {
        assert_eq!(*row, (0..5).map(|j| j == 0 || j == i).collect::<Vec<_>>(), "weather {i}");
    }
    let splash = |has: u32| {
        let t = SplashTerms { has, ..bytemuck::pod_read_unaligned(bytemuck::cast_slice(&one(size_of::<SplashTerms>()))) };
        bytemuck::bytes_of(&t).to_vec()
    };
    let got = bits(kind::SPLASH, &[("uSplashP", 4, false), ("uFootW", 2, false), ("uSplashPre", 1, true), ("uSplashCrowns", 1, true)], &splash);
    for (i, row) in got.iter().take(4).enumerate() {
        assert_eq!(*row, (0..4).map(|j| j == 0 || j == i).collect::<Vec<_>>(), "splash {i}");
    }
}

#[test]
fn a_skys_unused_lane_is_left_alone() {
    let mut t = SkyTerms::zeroed();
    (t.lanes_used, t.lanes_on) = ([0b10, 1], [0, 1]);
    (t.lanes[0], t.lanes[1], t.lanes[32]) = ([1.0; 4], [2.0; 4], [3.0; 4]);
    let mut p = program([("cxSkyP0", 4, false), ("cxSkyP1", 4, false), ("cxSkyP32", 4, false), ("cxSkyOn1", 1, false), ("cxSkyOn32", 1, false)]);
    let b = lanes(&filled(&KINDS[0], &mut p, bytemuck::cast_slice(bytemuck::bytes_of(&t)), &FeatTerms::default()));
    assert_eq!([b[0], b[4], b[8], b[12], b[13]], [0.0, 2.0, 3.0, 0.0, 1.0]);
}

/// A program an author changed: a renamed term takes nothing, a retyped one the number converted, one a draw has of its own
/// too.
#[test]
fn an_authors_program_is_filled_with_what_it_declares() {
    let _g = crate::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(!ARENAS.lock().open(KEY, BufferId(1), 256).is_null());
    let mut s = FillState::new();
    let h = s.add(KEY, program([("uEmissive", 1, true), ("uAdditive", 1, false), ("uMyEye", 3, false)]));
    let t = ParticleTerms { additive: 1, eye: [9.0; 3], ..ParticleTerms::zeroed() };
    let feat = FeatTerms::default();
    let c = Call { kind: kind::PARTICLE, terms: bytemuck::bytes_of(&t), feat: Some(&feat), native: None };
    let mut at = [-1; 2];
    assert!(s.effect_each(KEY, h, &c, &[2.9, 3.9], &mut at));
    let ints = |at: i32| ARENAS.lock().head(KEY, |a| bytemuck::pod_read_unaligned::<[i32; 4]>(&a.bytes_mut()[at as usize..][..16])).unwrap();
    let one = 1f32.to_bits() as i32;
    assert_eq!([ints(at[0]), ints(at[1])], [[2, one, 0, 0], [3, one, 0, 0]]);
    ARENAS.lock().forget(KEY);
}

#[test]
fn a_run_of_draws_shares_the_slices_that_are_alike() {
    let _g = crate::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(!ARENAS.lock().open(KEY, BufferId(1), 256).is_null());
    let mut s = FillState::new();
    let h = s.add(KEY, program([("uEmissive", 1, false), ("uViz", 1, true)]));
    let t = ParticleTerms { viz: 5, emissive: 7.0, ..ParticleTerms::zeroed() };
    let feat = FeatTerms::default();
    let c = Call { kind: kind::PARTICLE, terms: bytemuck::bytes_of(&t), feat: Some(&feat), native: None };
    let mut at = [-1; 6];
    assert!(s.effect_each(KEY, h, &c, &[0.5, 0.5, 1.0, 2.0, 1.0, 0.5], &mut at));
    assert_eq!((at[0], at[1] == at[0], at[4] == at[2]), (0, true, true), "{at:?}");
    assert!(at[2] > at[0] && at[3] > at[2] && at[5] > at[3], "only the draw before and the plain one are looked back at: {at:?}");
    let block = |at: i32| ARENAS.lock().head(KEY, |a| lanes(&a.bytes_mut()[at as usize..][..8])).unwrap();
    assert_eq!([block(at[0])[0], block(at[2])[0], block(at[3])[0], block(at[5])[0]], [0.5, 1.0, 2.0, 0.5]);
    assert_eq!(block(at[3])[1].to_bits(), 5, "what the draws share is in every slice");
    // refused whole: a count that does not fit, a kind whose draws have nothing of their own, an arena with no room
    assert!(!s.effect_each(KEY, h, &c, &[1.0], &mut at));
    let mask = MaskTerms::zeroed();
    assert!(!s.effect_each(KEY, h, &Call { kind: kind::MASK, terms: bytemuck::bytes_of(&mask), feat: None, native: None }, &[], &mut []));
    ARENAS.lock().head(KEY, |a| a.used = a.cap - 1024);
    let many: Vec<f32> = (0..64).map(|i| i as f32 + 2.0).collect();
    assert!(!s.effect_each(KEY, h, &c, &many, &mut [0; 64]));
    ARENAS.lock().forget(KEY);
}

/// A handle nothing answers to and terms that are missing answer as a full arena does; the pass that sits out is told
/// which it was.
#[test]
fn a_refused_block_is_told_from_a_full_arena() {
    let _g = crate::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(!ARENAS.lock().open(KEY, BufferId(1), 256).is_null());
    let sits = |pass: u8| ARENAS.lock().head(KEY, |a| a.sits(pass)).flatten();
    let mut s = FillState::new();
    let h = s.add(KEY, program([("uEmissive", 1, false), ("uViz", 1, true)]));
    let t = ParticleTerms::zeroed();
    let feat = FeatTerms::default();
    let c = Call { kind: kind::PARTICLE, terms: bytemuck::bytes_of(&t), feat: Some(&feat), native: None };
    let bare = Call { terms: &[], ..c };
    assert_eq!((s.effect(KEY, 0, &c, -1), sits(0)), (-1, Some(Why::Refused)), "no program answers");
    assert_eq!((s.effect(KEY, h, &bare, -1), sits(1)), (-1, Some(Why::Refused)), "its terms are missing");
    assert_eq!((s.effect_each(KEY, h, &c, &[1.0], &mut [0; 2]), sits(2)), (false, Some(Why::Refused)), "a count that does not fit");
    ARENAS.lock().head(KEY, |a| a.used = a.cap);
    assert_eq!((s.effect(KEY, h, &c, -1), sits(3)), (-1, Some(Why::Full)));
    assert_eq!((s.effect_each(KEY, h, &c, &[0.5, 2.0], &mut [0; 2]), sits(4)), (false, Some(Why::Full)));
    // full, but that is not why this one was refused
    assert_eq!((s.effect(KEY, 0, &c, -1), sits(3)), (-1, Some(Why::Refused)));
    ARENAS.lock().forget(KEY);
}

/// The fluid's draws: a flow, its tuning and its matter each, over one block; and the stock stage, which has none of them.
#[test]
fn a_waters_draws_flow_each_their_own_way() {
    let _g = crate::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(!ARENAS.lock().open(KEY, BufferId(1), 256).is_null());
    let mut s = FillState::new();
    let h = s.add(KEY, program([("uFlFlow", 4, false), ("uFlFlowTune", 4, false), ("uFlMatter", 4, false), ("uSplash", 1, false)]));
    let mut t = WaterTerms { flow: [9.0; 4], splash: 0.5, has: 1, ..WaterTerms::zeroed() };
    let feat = FeatTerms::default();
    let c = |t: &WaterTerms| bytemuck::bytes_of(t).to_vec();
    let terms = c(&t);
    let call = Call { kind: kind::WATER, terms: &terms, feat: Some(&feat), native: None };
    let own: [f32; 24] = core::array::from_fn(|i| i as f32);
    let mut at = [-1; 3];
    assert!(s.effect_each(KEY, h, &call, &[own.as_slice(), &own[12..]].concat(), &mut at));
    let block = |at: i32| ARENAS.lock().head(KEY, |a| lanes(&a.bytes_mut()[at as usize..][..52])).unwrap();
    assert_eq!((&block(at[0])[..12], &block(at[1])[..12]), (&own[..12], &own[12..]));
    assert_eq!([block(at[0])[12], block(at[1])[12]], [0.5; 2], "what the draws share");
    assert_eq!(at[2], at[1]);
    // the stock stage: the slice it staged last while the bytes there are the same
    t.has = 0;
    let terms = c(&t);
    let call = Call { terms: &terms, ..call };
    let first = s.effect(KEY, h, &call, at[0]);
    assert!(first > at[1], "other bytes are staged anew");
    assert_eq!(block(first)[..12], [0.0; 12]);
    assert_eq!(s.effect(KEY, h, &call, first), first);
    assert!(s.effect(KEY, h, &call, -1) > first);
    ARENAS.lock().forget(KEY);
}

/// A field's cards: their slots' two colours over one block.
#[test]
fn a_grass_cards_colours_are_its_slots() {
    let _g = crate::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(!ARENAS.lock().open(KEY, BufferId(1), 256).is_null());
    let mut s = FillState::new();
    let h = s.add(KEY, program([("uMatDiffuse", 4, false), ("uMatAmbient", 4, false), ("uTuft", 1, false), ("uLit", 1, true)]));
    let t = GrassTerms { tuft: 3.0, lit: 1, has: 1, ..GrassTerms::zeroed() };
    let feat = FeatTerms::default();
    let call = Call { kind: kind::GRASS, terms: bytemuck::bytes_of(&t), feat: Some(&feat), native: None };
    let own: [f32; 12] = core::array::from_fn(|i| i as f32 + 1.0);
    let mut at = [-1; 2];
    assert!(s.effect_each(KEY, h, &call, &own, &mut at));
    let block = |at: i32| ARENAS.lock().head(KEY, |a| lanes(&a.bytes_mut()[at as usize..][..40])).unwrap();
    for (k, at) in at.into_iter().enumerate() {
        let (b, own) = (block(at), &own[k * 6..][..6]);
        assert_eq!((&b[..3], b[3], &b[4..7], b[7]), (&own[..3], 0.0, &own[3..], 0.0), "slot {k}");
        assert_eq!((b[8], b[9].to_bits()), (3.0, 1), "what the slots share");
    }
    ARENAS.lock().forget(KEY);
}

/// The fog is asked only of a stage that declares it.
#[test]
fn a_stage_without_fog_goes_without() {
    let k = &KINDS[kind::AIR_DUST as usize];
    let terms = alloc::vec![0u8; k.bytes];
    let c = Call { kind: k.id, terms: &terms, feat: None, native: None };
    let takes = |name| Resolved::of(k.id, &program([(name, 4, false)])).unwrap().takes(&c);
    assert!(takes("uMaterial") && !takes("uFogParams"));
}

#[test]
fn a_call_that_lacks_what_its_kind_reads_is_refused() {
    let _g = crate::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(!ARENAS.lock().open(KEY, BufferId(1), 256).is_null());
    let mut s = FillState::new();
    let h = s.add(KEY, program([("uVP", 16, false)]));
    let t = MaskTerms { vp: [4.0; 16], ..MaskTerms::zeroed() };
    let good = Call { kind: kind::MASK, terms: bytemuck::bytes_of(&t), feat: None, native: None };
    assert_eq!(s.effect(KEY, h, &good, -1), 0);
    assert_eq!(s.effect(KEY, h, &Call { kind: kind::BEAM, ..good }, -1), -1, "another kind's bytes");
    assert_eq!(s.effect(KEY, h, &Call { kind: u32::MAX, ..good }, -1), -1, "no kind");
    assert_eq!(s.effect(KEY + 1, h, &good, -1), -1, "another device's program");
    let sky = SkyTerms::zeroed();
    assert_eq!(s.effect(KEY, h, &Call { kind: kind::SKY, terms: bytemuck::bytes_of(&sky), ..good }, -1), -1, "a sky without the engine's state");
    let mut out = [0; 64];
    assert!(s.effect_into(KEY, h, &good, &mut out) && out == *bytemuck::bytes_of(&[4f32; 16]));
    assert!(!s.effect_into(KEY, h, &good, &mut [0; 32]), "a block of another length");
    ARENAS.lock().head(KEY, ArenaHead::rewind);
    assert_eq!(s.effect(KEY, h, &good, -1), 0);
    ARENAS.lock().forget(KEY);
    assert_eq!(s.effect(KEY, h, &good, -1), -1, "a closed arena takes nothing");
}
