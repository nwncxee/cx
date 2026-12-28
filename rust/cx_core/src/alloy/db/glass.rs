//! What a `.mtr` says of glass: the ranges its words are held to, whether a material is glass at all, and how a glass draw's
//! record carries them. A material without `CxTransmission` is none, whatever else it says; of its look, [`Look`], one word
//! counts for any other material too: the mask that says where a clear coat lies.

use crate::alloy::pass::env::types::log2_f32;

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
/// black is a colour; whether the glass is solid, and its dispersion.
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
/// colour; its glow; its depth in centimetres, 0 for none, under the solid bit and eight bits of dispersion.
pub fn look(l: &Look) -> [f32; 4] {
    let [pane, [r, g, b, depth], [gr, gg, gb, coloured], [solid, dispersion, ..]] = *l;
    let cm = if depth > 0.0 { (depth.min(METRES) * 100.0 + 0.5).max(1.0) as u32 } else { 0 };
    let room = if cm == 0 { [0.0; 3] } else if coloured > 0.0 { [r, g, b] } else { BACKING };
    let lit = if cm == 0 { [0.0; 3] } else { [gr, gg, gb] };
    let body = cm | u32::from(solid > 0.0) << 14 | steps(dispersion, 255) << 15;
    [mask(pane) | steps(pane[3], SHARE) << MASK_BITS, colour(room), colour(lit), body].map(|w| w as f32)
}

/// The clear coat of a draw that is no glass. With a mask it is a whole number above 1, the mask under five bits of coat; without one
/// it is the coat itself, as it always was.
pub fn coat(coat: f32, l: &Look) -> f32 {
    let (m, c) = (mask(l[0]), steps(coat, SHARE));
    if m == 0 || coat <= 0.0 { coat } else { (m | c.max(1) << MASK_BITS) as f32 }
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
        assert_eq!(most[3] as u32, 10_000 | 1 << 14 | 255 << 15);
        assert!(most.iter().all(|&x| x < 16_777_216.0 && (x as u32) as f32 == x));
        assert_eq!(look(&[[1.0, 1.0, 0.0, 0.5], [0.0; 4], [0.0; 4], [0.0; 4]])[0] as u32, 1 | 255 << 3 | 16 << 19);
        assert_eq!(look(&[[4.0, -1.0, 0.0, 0.0], [0.0; 4], [0.0; 4], [0.0; 4]])[0] as u32, 4 | 128 << 11, "an end below 0");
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
        assert_eq!(coat(1.0, &masked) as u32, 2 | 64 << 3 | 191 << 11 | 31 << 19);
        assert!(coat(0.001, &masked) > 1.0, "however thin");
        assert_eq!([0.0, 1.2, 5.0, 6.0, -1.0, f32::NAN].map(|m| pane_mask(m, 0.0, 1.0)[0]), [0.0, 1.0, 5.0, 0.0, 0.0, 0.0]);
        assert_eq!([pane_mask(3.0, -0.5, 9.0), pane_mask(4.0, -0.5, -9.0)], [[3.0, 0.0, 1.0], [4.0, -0.5, -1.0]]);
        assert_eq!([glow(-1.0), glow(4.0), glow(1e9), glow(f32::NAN)], [0.0, 4.0, 16.0, 0.0]);
    }
}
