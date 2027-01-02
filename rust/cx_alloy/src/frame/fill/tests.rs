use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use cx_vk::types::BufferId;

use super::*;
use crate::frame::feat::{SCRIPTABLES, has};
use crate::reflect::{LooseField, Span};

/// The arenas' keys here: no device's, and no other test's.
const KEY: usize = 0xF111;
const OTHER: usize = 0xF112;

/// Every member a fill knows and the words it has, vec3 and smaller packed as the scalar layout packs them.
fn every() -> Vec<(String, i32, bool)> {
    let floats = [
        ("uVP", 16), ("uTint", 3), ("uAoCutout", 1), ("uAoMapOff", 1), ("uMirrorZ", 1), ("uLightVolMap", 4), ("uDecalZ", 2),
        ("uLightOcc", 2), ("uMaterial", 4), ("uWeather", 4), ("uWeatherLook", 4), ("uSnowLook", 4), ("uSnowLight", 4),
        ("uSnowPom", 4), ("uSnowArea", 4), ("uSnowMapXf", 4), ("uSnowForm", 4),
        ("uCoverVp", 16), ("uCoverLayer", 4), ("uWxEdge", 4), ("uWxCache", 1), ("uWxRun", 4),
        ("uTrackBounds", 4), ("uCoverEsmP", 4), ("uWxMapXf", 4), ("uWxMapP", 4), ("uSkyVp", 16), ("uSkyTerm", 4),
        ("uHlColor", 4), ("uPixel", 3), ("uLodBias", 1), ("uNow", 1), ("uFogParams", 4), ("uFogColor", 4), ("uEyePos", 3),
        ("uFogOrigin", 4), ("uFogSky", 3), ("uFogSkyColor", 3), ("uFogSun", 4), ("uFogSunColor", 3), ("uVFog", 4),
        ("uVFogVp", 16), ("uKeyholeDia", 3), ("targetShapeSizeX", 1), ("targetShapeSizeY", 1), ("targetShapeSpellRange", 1),
        ("targetShapeColour", 4), ("targetWorldCoords", 3), ("uAreaWind", 3), ("uCamPos", 3), ("uCamFocus", 3),
        ("uPlayerPos", 3), ("uKeyholeCam", 2), ("cxInvVp", 16), ("cxPrevVp", 16), ("cxEye", 3),
    ];
    let ints = [
        "uViz", "uSsaoHalf", "uLightRecOn", "uLightVolLive", "uDisplayBlend", "uFbBound", "uOit", "uCapture", "uLocalCubes",
        "uLmPages", "uLmMovers", "uLmMoverOff", "uCastDither", "uShaderQuality", "uTimeOfDay", "uAreaFlags", "targetShape",
        "targetShapeHarmsEnemies", "targetShapeHarmsAllies", "targetShapeHelpsAllies", "targetShapeIgnoresSelf",
        "targetShapeOriginOnSelf", "targetShapeSpellId", "targetShapeFeatId", "targetObjectType", "cxFrame", "cxMain",
        "cxFresh", "cxOverlay",
    ];
    let mut v: Vec<_> = floats.map(|(n, w)| (String::from(n), w, false)).into();
    v.extend(ints.map(|n| (String::from(n), 1, true)));
    v.push((String::from("cxView"), 2, true));
    for i in 1..=SCRIPTABLES {
        v.extend([
            (format!("scriptableInt{i}"), 1, true),
            (format!("scriptableFloat{i}"), 1, false),
            (format!("scriptableVec{i}"), 4, false),
        ]);
    }
    v
}

fn program(members: &[(String, i32, bool)]) -> Loose {
    let (mut names, mut fields, mut at) = (String::new(), Vec::new(), 0);
    for (n, words, ints) in members {
        let name = Span { at: names.len() as u32, len: n.len() as u32 };
        names.push_str(n);
        fields.push(LooseField { name, offset: at, bytes: words * 4, stride: 0, ints: u32::from(*ints) });
        at += words * 4;
    }
    Loose::of_shim("test", &names, &fields, (at as usize).next_multiple_of(16)).unwrap()
}

fn named(names: &[(&str, i32, bool)]) -> Loose {
    program(&names.iter().map(|&(n, w, i)| (String::from(n), w, i)).collect::<Vec<_>>())
}

/// Terms whose every word is a small number of its own, as a float and as an int not zero.
struct All {
    bind: BindTerms,
    feat: FeatTerms,
    lit: LitTerms,
    native: NativeTerms,
}

impl All {
    fn new(kind: u32) -> Self {
        fn filled<T: Pod>(seed: u32) -> T {
            let mut t = T::zeroed();
            for (i, w) in bytemuck::cast_slice_mut::<_, u32>(bytemuck::bytes_of_mut(&mut t)).iter_mut().enumerate() {
                *w = (seed + i as u32) as f32 as u32 | 0x3F80_0000;
            }
            t
        }
        let mut a = Self { bind: filled(1), feat: filled(100), lit: filled(500), native: filled(900) };
        (a.bind.kind, a.bind.has_hl) = (kind, 1);
        a.feat.has = has::RUNTIME | has::KEYHOLE | has::TARGET | has::SCRIPT;
        a
    }

    fn terms(&self) -> Terms<'_> {
        Terms { bind: &self.bind, feat: &self.feat, lit: Some(&self.lit), native: Some(&self.native) }
    }
}

fn filled(p: &mut Loose, t: &Terms<'_>) -> Vec<u8> {
    let l = Locs::of(p);
    p.write(|b| l.write(b, t)).to_vec()
}

fn words_of<T: Pod>(t: &mut T) -> &mut [u32] {
    bytemuck::cast_slice_mut(bytemuck::bytes_of_mut(t))
}

/// A block's bytes as words of `T`, wherever the allocator put them.
fn lanes<T: Pod>(b: &[u8]) -> Vec<T> {
    b.chunks_exact(4).map(bytemuck::pod_read_unaligned).collect()
}

/// Every word of every struct a lit or a caster fill is handed reaches the block, but the ones named: what a term's reader
/// needs to say so, or padding. A term added to a struct and forgotten in the fill fails here.
#[test]
#[cfg_attr(miri, ignore = "safe code, and a minute or two of it interpreted")]
fn every_term_reaches_the_block() {
    let mut p = program(&every());
    let base = [kind::LIT, kind::CASTER].map(|k| filled(&mut p, &All::new(k).terms()));
    let mut moved = |edit: &dyn Fn(&mut All)| {
        [kind::LIT, kind::CASTER].iter().zip(&base).any(|(&k, was)| {
            let mut a = All::new(k);
            edit(&mut a);
            filled(&mut p, &a.terms()) != *was
        })
    };
    let word = |f: usize| f / 4;
    let quiet_bind = [word(core::mem::offset_of!(BindTerms, kind))];
    for i in (0..size_of::<BindTerms>() / 4).filter(|i| !quiet_bind.contains(i)) {
        assert!(moved(&|a| words_of(&mut a.bind)[i] ^= 1), "word {i} of BindTerms is written nowhere");
    }
    for i in (0..size_of::<FeatTerms>() / 4).filter(|&i| i < word(core::mem::offset_of!(FeatTerms, has))) {
        assert!(moved(&|a| words_of(&mut a.feat)[i] ^= 1), "word {i} of FeatTerms is written nowhere");
    }
    for bit in [has::RUNTIME, has::KEYHOLE, has::TARGET, has::SCRIPT] {
        assert!(moved(&|a| a.feat.has ^= bit), "presence bit {bit} gates nothing");
    }
    for i in (0..size_of::<LitTerms>() / 4).filter(|&i| i < word(core::mem::offset_of!(LitTerms, _pad))) {
        assert!(moved(&|a| words_of(&mut a.lit)[i] ^= 1), "word {i} of LitTerms is written nowhere");
    }
    for i in 0..size_of::<NativeTerms>() / 4 {
        assert!(moved(&|a| words_of(&mut a.native)[i] ^= 1), "word {i} of NativeTerms is written nowhere");
    }
}

#[test]
fn an_unlit_fill_takes_its_own_terms_alone() {
    let mut p = program(&every());
    let mut a = All::new(kind::UNLIT);
    let was = filled(&mut p, &a.terms());
    words_of(&mut a.lit).fill(0);
    (a.bind.mirror_z, a.bind.light_rec, a.bind.capture, a.bind.lm_mover_off, a.bind.cast_dither) = (0.0, 0, 0, 0, 0);
    let no_lit = Terms { lit: None, ..a.terms() };
    assert_eq!(filled(&mut p, &no_lit), was, "nothing lit is read");
    let mut p = named(&[("uTint", 3, false), ("uWeather", 4, false)]);
    let b = filled(&mut p, &a.terms());
    assert_eq!(lanes::<f32>(&b)[..4], [1.0, 1.0, 1.0, 0.0]);
}

/// A program an author changed: a renamed term takes nothing, a retyped one the number converted, and one without
/// `uWeather` no weather term.
#[test]
fn an_authors_program_is_filled_with_what_it_declares() {
    let mut a = All::new(kind::LIT);
    (a.bind.viz, a.lit.ao_map_off, a.lit.cover_layer) = (52, 7.9, [1.0; 4]);
    let mut p = named(&[("uViz", 1, false), ("uAoMapOff", 1, true), ("uMyBias", 1, false), ("uCoverLayer", 4, false)]);
    let b = filled(&mut p, &a.terms());
    assert_eq!(lanes::<f32>(&b)[0], 52.0);
    assert_eq!(lanes::<i32>(&b)[1..7], [7, 0, 0, 0, 0, 0]);
    assert_eq!((p.stats().mismatched, p.stats().dropped), (2, 0));
}

#[test]
fn a_block_that_comes_out_the_same_keeps_its_slice() {
    let _g = crate::TEST_SERIAL.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    assert!(!ARENAS.lock().open(KEY, BufferId(1), 64).is_null());
    let mut s = FillState::new();
    let h = s.add(KEY, program(&every()));
    let mut a = All::new(kind::LIT);
    let first = s.stage(KEY, h, &a.terms(), -1);
    assert_eq!(first, 0);
    assert_eq!(s.stage(KEY, h, &a.terms(), first), first);
    a.bind.oit ^= 1;
    let second = s.stage(KEY, h, &a.terms(), first);
    assert!(second > first, "a flag that moved is another slice");
    assert_eq!(s.stage(KEY, h, &a.terms(), i32::MAX), s.stage(KEY, h, &a.terms(), -1) - (second - first), "an offset past the arena is no slice");
    ARENAS.lock().head(KEY, ArenaHead::rewind);
    assert_eq!(s.stage(KEY, h, &a.terms(), second), 0, "a slice of the arena before its rewind is not one of this");
    let no_lit = Terms { lit: None, ..a.terms() };
    assert_eq!(s.stage(KEY, h, &no_lit, -1), -1, "a lit program without the lit terms sits out");
    ARENAS.lock().forget(KEY);
    assert_eq!(s.stage(KEY, h, &a.terms(), -1), -1, "a closed arena takes nothing");
}

#[test]
fn a_handle_goes_with_its_program_and_with_its_device() {
    let mut s = FillState::new();
    let one = |s: &mut FillState, key| s.add(key, named(&[("uVP", 16, false)]));
    let (a, b) = (one(&mut s, KEY), one(&mut s, OTHER));
    assert!(s.fills.get(OTHER, a).is_none() && s.fills.get(KEY, a).is_some());
    assert!(!s.remove(OTHER, a) && s.remove(KEY, a) && !s.remove(KEY, a));
    let c = one(&mut s, KEY);
    assert_eq!((c & 0xFFFF_FFFF, a == c), (a & 0xFFFF_FFFF, false), "the slot is taken again under another serial");
    assert!(s.fills.get(KEY, a).is_none());
    s.forget(KEY);
    assert!(s.fills.get(KEY, c).is_none() && s.fills.get(OTHER, b).is_some());
}

#[test]
fn a_mismatched_name_is_said_once() {
    assert!(crate::reflect::mismatch_first_said("uOnlyInThisTest"));
    assert!(!crate::reflect::mismatch_first_said("uOnlyInThisTest"));
}
