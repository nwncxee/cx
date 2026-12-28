//! What a `.mtr` says of glass: the ranges its words are held to, whether a material is glass at all, and how a glass draw's
//! record carries them. A material without `CxTransmission` is none, whatever else it says; of its look, [`Look`], one word
//! counts for any other material too: the mask that says where a clear coat lies.

use crate::alloy::pass::env::types::log2_f32;
use crate::math::scalar::{exp_f32, floor_f32};

/// The least and the most a `CxIor` can be, and what a material that states none is made of: window glass.
pub const IOR: [f32; 2] = [1.0, 3.0];
pub const IOR_GLASS: f32 = 1.5;
/// The most metres of a `CxThickness` or `CxAttenuationDistance`.
pub const METRES: f32 = 100.0;

/// The words of a material, as its row keeps them: transmission, index of refraction, thickness and attenuation distance, then the
/// attenuation colour and 1 where one is stated, for black is a colour. Any other word that is 0 is not stated.
pub type Glass = [[f32; 4]; 2];

pub fn ior(x: f32) -> f32 {
    if x.is_finite() { x.clamp(IOR[0], IOR[1]) } else { 0.0 }
}

pub fn metres(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0.0, METRES) } else { 0.0 }
}

/// Does a material that lets `transmission` of the light through draw as glass?
pub fn is(transmission: f32) -> bool {
    transmission > 0.0
}

/// The brightest a `CxBackingGlow` can be, and the most any colour of the record can.
pub const GLOW: f32 = 16.0;
/// The albedo of a room behind a pane that states none: plaster in the shade.
pub const BACKING: [f32; 3] = [0.35, 0.32, 0.28];

/// The words of a material's look, as its row keeps them, all 0 where none is stated: the pane mask's mode, low and high end and the
/// diffuse transmission; the backing's colour and its depth in metres; the backing's glow and 1 where its colour is stated, for
/// black is a colour; the kind of solid body it is ([`solid`]), and its dispersion.
pub type Look = [[f32; 4]; 4];

/// The mode whose measure can be below 0.
const BLUENESS: f32 = 4.0;

/// The words of a `CxPaneMask`: its mode, which is 1 the texture's alpha, 2 its luminance, 3 its saturation, 4 its blue less its red,
/// 5 the alpha of `texture11`, and 0 for anything else, which masks nothing; then its ends, held to what the mode can measure.
pub fn pane_mask(mode: f32, lo: f32, hi: f32) -> [f32; 3] {
    let mode = if (0.5..5.5).contains(&mode) { (mode + 0.5) as u32 as f32 } else { 0.0 };
    let least = if mode == BLUENESS { -1.0 } else { 0.0 };
    let end = |x: f32| if x.is_finite() { x.clamp(least, 1.0) } else { 0.0 };
    if mode > 0.0 { [mode, end(lo), end(hi)] } else { [0.0; 3] }
}

/// The kind of body a `CxSolid` asks for: 0 none, 1 a rounded one, 2 a cut stone.
pub fn solid(x: f32) -> f32 {
    if x >= 1.5 { 2.0 } else { f32::from(x >= 0.5) }
}

pub fn glow(x: f32) -> f32 {
    if x.is_finite() { x.clamp(0.0, GLOW) } else { 0.0 }
}

/// `x` of 0..1 in `steps` steps.
fn steps(x: f32, steps: u32) -> u32 {
    (x.clamp(0.0, 1.0) * steps as f32 + 0.5) as u32
}

/// A mask in 19 bits, 0 for none: three of mode, then the ends in 255ths, those of [`BLUENESS`] halved to start at -1.
fn mask([mode, lo, hi, _]: [f32; 4]) -> u32 {
    let end = |x: f32| steps(if mode == BLUENESS { 0.5 * x + 0.5 } else { x }, 255);
    if mode > 0.0 { mode as u32 | end(lo) << 3 | end(hi) << 11 } else { 0 }
}
/// The bits of a mask, and the most that the five above them count to in a float's whole numbers.
const MASK_BITS: u32 = 19;
const SHARE: u32 = 31;

/// A colour in 24 bits. The eye judges light by its ratios and so do these: 16 steps to a doubling below [`GLOW`], 0 for none.
fn colour(c: [f32; 3]) -> u32 {
    let byte = |x: f32| if x > 0.0 { (255.5 + 16.0 * log2_f32(x / GLOW)).clamp(1.0, 255.0) as u32 } else { 0 };
    byte(c[0]) | byte(c[1]) << 8 | byte(c[2]) << 16
}

/// The look of a glass draw in the four floats its record has for a specular colour, which glass takes from its index. Each is a
/// whole number a float holds exactly (`cx_glass.glsl` reads them): the mask under five bits of diffuse transmission; the backing's
/// colour; its glow; its depth in centimetres, 0 for none. A solid body has no room behind it and says where it is there instead
/// ([`body`]).
pub fn look(l: &Look) -> [f32; 4] {
    let [pane, [r, g, b, depth], [gr, gg, gb, coloured], _] = *l;
    let cm = if depth > 0.0 { (depth.min(METRES) * 100.0 + 0.5).max(1.0) as u32 } else { 0 };
    let room = if cm == 0 { [0.0; 3] } else if coloured > 0.0 { [r, g, b] } else { BACKING };
    let lit = if cm == 0 { [0.0; 3] } else { [gr, gg, gb] };
    [mask(pane) | steps(pane[3], SHARE) << MASK_BITS, colour(room), colour(lit), cm].map(|w| w as f32)
}

/// Half a side of a body's box in 10 bits: so many steps to a doubling, from 2 to the power of minus [`HALF_LEAST`] metres.
const HALF_STEPS: f32 = 60.0;
const HALF_LEAST: f32 = 10.0;
/// The middle of the box in 18 bits an axis: so many steps to half a side, from this many below 0.
const MIDDLE_STEPS: f32 = 128.0;
const MIDDLE_BIAS: f32 = 131_072.0;
/// The thinnest a body is taken for, by its longest side: a flat one bends light by no angle worth having.
const THIN: f32 = 1.0 / 32.0;

/// Where the solid body of a material with look `l` is, in whole numbers a float holds: the ellipsoid that fits `bounds`, the box
/// of the mesh. An axis each in the first three, the middle over the low six bits of half its side; the fourth has the high four
/// bits of those, then two of the kind of body at 14 and eight of dispersion at 16. None is 0. None for a material that is no
/// solid, for a box that is none, and for one that lies over a thousand times its own half side from the mesh's own middle.
pub fn body(l: &Look, bounds: &[f32; 6]) -> Option<[f32; 4]> {
    let [kind, dispersion, ..] = l[3];
    let side = |k: usize| 0.5 * (bounds[3 + k] - bounds[k]);
    let most = side(0).max(side(1)).max(side(2));
    if !(kind > 0.0 && most > 0.0 && most.is_finite() && (0..3).all(|k| side(k) >= 0.0)) {
        return None;
    }
    let mut word = [0, 0, 0, (kind as u32).min(2) << 14 | steps(dispersion, 255) << 16];
    for k in 0..3 {
        let half = (HALF_STEPS * (log2_f32(side(k).max(most * THIN)) + HALF_LEAST) + 0.5).clamp(0.0, 1023.0) as u32;
        let step = exp_f32((half as f32 / HALF_STEPS - HALF_LEAST) * core::f32::consts::LN_2) / MIDDLE_STEPS;
        let middle = floor_f32(0.5 * (bounds[k] + bounds[3 + k]) / step + 0.5) + MIDDLE_BIAS;
        if !(1.0..2.0 * MIDDLE_BIAS).contains(&middle) {
            return None;
        }
        word[k] = (middle as u32) << 6 | half & 63;
        word[3] |= (half >> 6) << (4 * k);
    }
    Some(word.map(|w| w as f32))
}

/// Puts a [`body`] in a glass draw's record: over the room of its `look` and over the thickness in its first `lane`, neither of
/// which a body has a use for.
pub fn stand(body: [f32; 4], look: &mut [f32; 4], lane: &mut [f32; 4]) {
    ([look[1], look[2], look[3]], lane[3]) = ([body[0], body[1], body[3]], body[2]);
}

/// The clear coat of a draw that is no glass. With a mask it is a whole number above 1, the mask under five bits of coat; without one
/// it is the coat itself, at most all of it: a script can ask for more, which the shader would take for a mask.
pub fn coat(coat: f32, l: &Look) -> f32 {
    let (m, c) = (mask(l[0]), steps(coat, SHARE));
    if m == 0 || coat <= 0.0 { coat.min(1.0) } else { (m | c.max(1) << MASK_BITS) as f32 }
}

/// The first two extension vectors of a glass draw's record, which has no metal, clearcoat or sheen to say there: transmission,
/// `roughness` as the material's own row has it, index of refraction and thickness; the attenuation colour and its distance.
pub fn lanes(g: &Glass, roughness: f32) -> Glass {
    let [[transmission, ior, thickness, distance], [r, green, b, coloured]] = *g;
    let [r, green, b] = if coloured > 0.0 { [r, green, b] } else { [1.0; 3] };
    [[transmission, roughness, if ior > 0.0 { ior } else { IOR_GLASS }, thickness], [r, green, b, distance]]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_word_out_of_range_reads_as_the_nearest_that_is_in_it() {
        assert_eq!([ior(0.2), ior(1.33), ior(9.0), ior(f32::NAN)], [1.0, 1.33, 3.0, 0.0]);
        assert_eq!([metres(-1.0), metres(0.04), metres(1e9), metres(f32::INFINITY)], [0.0, 0.04, 100.0, 0.0]);
    }

    #[test]
    fn glass_that_states_no_index_is_window_glass() {
        let g = [[0.9, 0.0, 0.1, 2.0], [0.1, 0.2, 0.3, 1.0]];
        assert_eq!(lanes(&g, -1.0), [[0.9, -1.0, 1.5, 0.1], [0.1, 0.2, 0.3, 2.0]]);
        assert_eq!(lanes(&[[0.9, 2.4, 0.1, 2.0], [0.0; 4]], 0.5)[0], [0.9, 0.5, 2.4, 0.1]);
        assert_eq!(lanes(&[[0.9, 0.0, 0.0, 2.0], [0.0; 4]], 0.5)[1], [1.0, 1.0, 1.0, 2.0], "a distance with no colour takes nothing");
        assert_eq!(lanes(&[[0.9, 0.0, 0.0, 2.0], [0.0, 0.0, 0.0, 1.0]], 0.5)[1], [0.0, 0.0, 0.0, 2.0], "black is a colour");
        assert!(is(0.01) && !is(0.0));
    }

    #[test]
    fn a_look_is_whole_numbers_that_a_float_holds() {
        assert_eq!(look(&[[0.0; 4]; 4]), [0.0; 4], "nothing stated");
        let most = look(&[[5.0, 1.0, 1.0, 1.0], [1.0, 1.0, 1.0, 100.0], [16.0, 16.0, 16.0, 1.0], [1.0; 4]]);
        assert_eq!(most[0] as u32, (1 << 24) - 1 - 2);
        assert_eq!(most[2] as u32, (1 << 24) - 1);
        assert_eq!(most[3] as u32, 10_000, "what is solid is another's to say");
        assert!(most.iter().all(|&x| x < 16_777_216.0 && (x as u32) as f32 == x));
        assert_eq!(look(&[[1.0, 1.0, 0.0, 0.5], [0.0; 4], [0.0; 4], [0.0; 4]])[0] as u32, 1 | 255 << 3 | 16 << 19);
        assert_eq!(look(&[[4.0, -1.0, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4]])[0] as u32, 4 | 128 << 11, "an end below 0");
    }

    /// What `cx_glass.glsl` reads of a body: its kind, dispersion, middle and half sides.
    fn read(w: [f32; 4]) -> (u32, f32, [f32; 3], [f32; 3]) {
        let w = w.map(|x| {
            assert!((64.0..16_777_216.0).contains(&x) && x.fract() == 0.0, "{x}");
            x as u32
        });
        let half: [f32; 3] = core::array::from_fn(|k| (((w[k] & 63 | (w[3] >> (4 * k) & 15) << 6) as f32) / 60.0 - 10.0).exp2());
        let at = core::array::from_fn(|k| ((w[k] >> 6) as f32 - 131_072.0) / 128.0 * half[k]);
        (w[3] >> 14 & 3, (w[3] >> 16) as f32 / 255.0, at, half)
    }

    fn cut(kind: f32, dispersion: f32) -> Look {
        [[0.0; 4], [0.0; 4], [0.0; 4], [kind, dispersion, 0.0, 0.0]]
    }

    #[test]
    fn a_body_is_the_box_of_its_mesh() {
        for (lo, hi) in [([-1.0, -1.0, -1.0], [1.0, 1.0, 1.0]), ([2.0, -0.1, 0.95], [2.1, 0.0, 1.05]), ([-90.0, 0.0, 3.0], [90.0, 200.0, 13.0])] {
            let of = |k: usize| (0.5f32 * (lo[k] + hi[k]), 0.5f32 * (hi[k] - lo[k]));
            for kind in [1.0, 2.0] {
                let (is, spread, at, half) = read(body(&cut(kind, 0.6), &[lo[0], lo[1], lo[2], hi[0], hi[1], hi[2]]).unwrap());
                assert_eq!((is, spread), (kind as u32, 0.6));
                for k in 0..3 {
                    assert!((half[k] / of(k).1 - 1.0).abs() < 0.007, "{k}: {} for {}", half[k], of(k).1);
                    assert!((at[k] - of(k).0).abs() < 0.005 * of(k).1, "{k}: {} for {}", at[k], of(k).0);
                }
            }
        }
        let (.., half) = read(body(&cut(1.0, 0.0), &[0.0, 0.0, 1.0, 0.64, 0.32, 1.0]).unwrap());
        assert!((half[2] / 0.01 - 1.0).abs() < 0.007, "a flat box has some depth: {}", half[2]);
    }

    #[test]
    fn what_has_no_box_is_no_body() {
        let unit = [-1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
        assert!(body(&cut(0.0, 1.0), &unit).is_none());
        for b in [[0.0; 6], [1.0, 1.0, 1.0, -1.0, -1.0, -1.0], [-1.0, 1.0, -1.0, 1.0, -1.0, 1.0], [f32::NAN; 6]] {
            assert!(body(&cut(1.0, 0.0), &b).is_none(), "{b:?}");
        }
        assert!(body(&cut(1.0, 0.0), &[-1.0, -1.0, -1.0, f32::INFINITY, 1.0, 1.0]).is_none());
        assert!(body(&cut(1.0, 0.0), &[2000.0, 0.0, 0.0, 2001.0, 1.0, 1.0]).is_none(), "too far off to say where");
        assert_eq!([f32::NAN, -1.0, 0.4, 1.0, 1.4, 2.0, 9.0].map(solid), [0.0, 0.0, 0.0, 1.0, 1.0, 2.0, 2.0]);
        let (mut look, mut lane) = ([1.0, 2.0, 3.0, 4.0], [5.0, 6.0, 7.0, 8.0]);
        stand([10.0, 20.0, 30.0, 40.0], &mut look, &mut lane);
        assert_eq!((look, lane), ([1.0, 10.0, 20.0, 40.0], [5.0, 6.0, 7.0, 30.0]));
    }

    type V = [f32; 3];
    fn dot(a: V, b: V) -> f32 {
        a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
    }
    fn on(a: V, k: f32, b: V) -> V {
        core::array::from_fn(|i| a[i] + k * b[i])
    }
    fn unit(a: V) -> V {
        a.map(|x| x / dot(a, a).sqrt())
    }
    fn over(a: V, b: V) -> V {
        core::array::from_fn(|i| a[i] / b[i])
    }
    /// GLSL's own.
    fn refract(i: V, n: V, eta: f32) -> V {
        let c = dot(n, i);
        let k = 1.0 - eta * eta * (1.0 - c * c);
        if k < 0.0 { [0.0; 3] } else { on(i.map(|x| eta * x), -(eta * c + k.sqrt()), n) }
    }

    /// `CxGlassThrough` of `cx_glass.glsl`, line for line, for a body that is not turned: where the light leaves, which way, and how
    /// far it went inside. Change both or neither.
    fn through(kind: u32, at: V, size: V, p: V, v: V, n: V, ior: f32) -> (V, V, f32) {
        let mut s = over(on(p, -1.0, at), size);
        let l2 = dot(s, s);
        s = if l2 > 1e-8 { s.map(|x| x / l2.sqrt()) } else { [0.0, 0.0, 1.0] };
        let mut d = refract(v.map(|x| -x), n, 1.0 / ior);
        if dot(d, d) < 0.5 {
            d = v.map(|x| -x);
        }
        let (mut went, mut k) = (0.0, 0);
        loop {
            let ds = over(d, size);
            let t = (-2.0 * dot(s, ds) / dot(ds, ds).max(1e-12)).max(0.0);
            s = unit(on(s, t, ds));
            went += t;
            let mut face = unit(over(s, size));
            if kind == 2 {
                let f = unit(over(unit(s.map(|x| (2.0 * x + 0.5).floor())), size));
                face = if dot(d, f) > 0.05 { f } else { face };
            }
            let back = face.map(|x| -x);
            let out = refract(d, back, ior);
            let left = dot(out, out) > 0.0;
            if left || k == 2 {
                return (core::array::from_fn(|i| at[i] + s[i] * size[i]), if left { out } else { d }, went);
            }
            d = on(d, -2.0 * dot(d, back), back);
            k += 1;
        }
    }

    #[test]
    fn light_through_a_ball_bends_as_snell_says() {
        let (at, r) = ([3.0, -2.0, 1.0], 0.4);
        for b in [0.0f32, 0.1, 0.5, 0.9, 0.99] {
            // along x, `b` radii above the middle
            let n = [-(1.0 - b * b).sqrt(), 0.0, b];
            let (from, out, went) = through(1, at, [r; 3], on(at, r, n), [-1.0, 0.0, 0.0], n, 1.5);
            let (i, inside) = (b.asin(), (b / 1.5).asin());
            // it turns by the same angle going in and coming out, towards the middle, and stays in its plane
            let turn = 2.0 * (i - inside);
            assert!((out[0] - turn.cos()).abs() < 1e-3 && (out[2] + turn.sin()).abs() < 1e-3 && out[1].abs() < 1e-6, "{b}: {out:?}");
            assert!((went - 2.0 * r * inside.cos()).abs() < 1e-3, "{b}: {went}");
            assert!((dot(on(from, -1.0, at), on(from, -1.0, at)).sqrt() - r).abs() < 1e-3, "{b}: leaves on the surface");
        }
        let (from, out, went) = through(1, at, [r, 0.2, 0.1], on(at, -r, [1.0, 0.0, 0.0]), [-1.0, 0.0, 0.0], [-1.0, 0.0, 0.0], 2.4);
        assert!((out[0] - 1.0).abs() < 1e-6 && (went - 0.8).abs() < 1e-5 && (from[0] - 3.4).abs() < 1e-5, "straight through the middle");
        let (_, out, _) = through(1, at, [r; 3], on(at, r, [0.0, 0.6, 0.8]), [0.0, -0.6, 0.8], [0.0, 0.6, 0.8], 1.0);
        assert!(dot(out, [0.0, 0.6, -0.8]) > 0.9999, "what bends nothing");
    }

    #[test]
    fn light_leaves_every_body_whichever_way_it_came() {
        let (mut seed, mut bounced) = (7u32, 0);
        let mut next = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / 8_388_608.0 - 1.0
        };
        for k in 0..20_000 {
            let (at, size) = ([5.0, 5.0, 5.0], [[0.3; 3], [0.32, 0.32, 0.01], [0.05, 0.4, 0.2]][k % 3]);
            let mut way = || unit([next(), next(), next() + 1e-3]);
            let (s, v, mut n) = (way(), way(), way());
            match k % 4 {
                0 => n = unit(over(s, size)),
                // edge on, and away from the eye altogether
                1 => n = unit(on(n, -dot(n, v), v)),
                _ => (),
            }
            // a corner of the mesh stands out of the body, and its middle may be in it
            let p = core::array::from_fn(|i| at[i] + s[i] * size[i] * [1.0, 1.7, 0.0][k % 7 % 3]);
            for (kind, ior) in [(1, 1.0), (1, 1.5), (2, 1.5), (2, 2.4), (1, 3.0), (2, 3.0)] {
                let (from, out, went) = through(kind, at, size, p, v, n, ior);
                assert!((dot(out, out) - 1.0).abs() < 1e-2, "{k} {kind} {ior}: {out:?}");
                assert!(from.iter().all(|x| x.is_finite()) && (0.0..=3.0 * 2.0 * 0.41).contains(&went), "{k} {kind} {ior}: {from:?} {went}");
                bounced += usize::from(went > 0.0);
            }
        }
        assert!(bounced > 60_000, "{bounced} went through anything");
    }

    #[test]
    fn a_room_has_a_colour_and_only_a_room_does() {
        let shade = |w: f32, at: u32| {
            let q = (w as u32 >> at & 255) as f32;
            if q > 0.0 { GLOW * ((q - 255.0) / 16.0).exp2() } else { 0.0 }
        };
        let plain = look(&[[0.0; 4], [0.0, 0.0, 0.0, 2.5], [0.0; 4], [0.0; 4]]);
        (0..3).for_each(|k| assert!((shade(plain[1], 8 * k) / BACKING[k as usize] - 1.0).abs() < 0.03));
        assert_eq!((plain[2], plain[3]), (0.0, 250.0));
        assert_eq!(look(&[[0.0; 4], [0.0, 0.0, 0.0, 0.001], [0.0, 0.0, 0.0, 1.0], [0.0; 4]])[1..], [0.0, 0.0, 1.0], "black is a colour");
        assert_eq!(look(&[[0.0; 4], [0.5, 0.5, 0.5, 0.0], [1.0; 4], [0.0; 4]]), [0.0; 4], "a colour without a depth is no room");
    }

    #[test]
    fn a_coat_without_a_mask_stays_the_number_it_was() {
        let masked = [[2.0, 0.25, 0.75, 1.0], [0.0; 4], [0.0; 4], [0.0; 4]];
        assert_eq!([coat(0.3, &[[0.0; 4]; 4]), coat(1.0, &[[0.0; 4]; 4]), coat(0.0, &masked)], [0.3, 1.0, 0.0]);
        assert_eq!([coat(2.0, &[[0.0; 4]; 4]), coat(1e9, &[[0.0; 4]; 4])], [1.0; 2], "a script's coat is no mask");
        assert_eq!(coat(1.0, &masked) as u32, 2 | 64 << 3 | 191 << 11 | 31 << 19);
        assert!(coat(0.001, &masked) > 1.0, "however thin");
        assert_eq!([0.0, 1.2, 5.0, 6.0, -1.0, f32::NAN].map(|m| pane_mask(m, 0.0, 1.0)[0]), [0.0, 1.0, 5.0, 0.0, 0.0, 0.0]);
        assert_eq!([pane_mask(3.0, -0.5, 9.0), pane_mask(4.0, -0.5, -9.0)], [[3.0, 0.0, 1.0], [4.0, -0.5, -1.0]]);
        assert_eq!([glow(-1.0), glow(4.0), glow(1e9), glow(f32::NAN)], [0.0, 4.0, 16.0, 0.0]);
    }
}
