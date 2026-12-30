//! How the game's own text draws a glyph: its contrast and outline filter, and its whole-pixel pen.
//!
//! The engine filters a font's atlas once, then draws every glyph in one quad whose texel holds a mix of the letter's
//! colour and a darker outline. Drawn as two layers, black under and the letter over it, the mix comes out the same,
//! and two layers are what the UI's glyph batch already draws for the game's bitmap fonts.

use crate::math::scalar::floor_f32;

/// GUI px in one of a `.txi`'s units.
const PX_PER_UNIT: f32 = 100.0;
/// Weight of a diagonal neighbour in the outline's sum.
const DIAGONAL: f32 = 0.707_106_77;
/// Largest contrast a `.txi` may ask for: past it every texel the letter touches is solid.
const MAX_CONTRAST: f32 = 16.0;

/// The extra advance after each glyph, in px, of a font whose `.txi` says `spacing` and that draws `px` high where the
/// game's text is `nominal` high at GUI scale 1.
#[must_use]
pub fn pen_gap(spacing: f32, px: f32, nominal: f32) -> f32 {
    let gap = spacing * PX_PER_UNIT * px / nominal;
    if gap.is_finite() { gap } else { 0.0 }
}

/// How far the pen moves over a glyph `advance` px wide: the game rounds the pen to a whole pixel after each one. A
/// glyph with no width moves it nowhere.
#[must_use]
pub fn pen_step(advance: f32, gap: f32) -> f32 {
    if advance <= 0.0 || !advance.is_finite() {
        return 0.0;
    }
    floor_f32(advance + gap + 0.5)
}

/// Two boxes of one size on a square coverage plane: the letter's, and the black layer's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Layers {
    pub body: (usize, usize),
    pub under: (usize, usize),
    pub w: usize,
    pub h: usize,
}

/// Fills the black layer from the letter's raw coverage, then applies the contrast to the letter. False, with the plane
/// untouched, when a box does not lie on it or the two overlap.
pub fn filter(plane: &mut [u8], side: usize, at: Layers, contrast: f32, opacity: f32) -> bool {
    let Layers { body, under, w, h } = at;
    let on = |(x, y): (usize, usize)| {
        x.checked_add(w).is_some_and(|r| r <= side) && y.checked_add(h).is_some_and(|b| b <= side)
    };
    let apart = body.0 + w <= under.0
        || under.0 + w <= body.0
        || body.1 + h <= under.1
        || under.1 + h <= body.1;
    if side.checked_mul(side).is_none_or(|n| n > plane.len()) || !on(body) || !on(under) || !apart {
        return false;
    }
    let contrast = if contrast.is_finite() { contrast.clamp(0.0, MAX_CONTRAST) } else { 1.0 };
    let opacity = if opacity.is_finite() { opacity.clamp(0.0, 1.0) } else { 0.0 };
    for y in 0..h {
        for x in 0..w {
            let raw = |dx: usize, dy: usize| -> f32 {
                // dx and dy are 0, 1 or 2 for a step of -1, 0 or 1, so nothing goes below zero
                let (px, py) = (x + dx, y + dy);
                if px == 0 || py == 0 || px > w || py > h {
                    return 0.0;
                }
                f32::from(plane[(body.1 + py - 1) * side + body.0 + px - 1])
            };
            let sides = raw(1, 1) + raw(0, 1) + raw(2, 1) + raw(1, 0) + raw(1, 2);
            let corners = raw(0, 0) + raw(2, 0) + raw(0, 2) + raw(2, 2);
            let blur = ((sides + corners * DIAGONAL) * contrast).min(255.0);
            plane[(under.1 + y) * side + under.0 + x] = (blur * opacity + 0.5) as u8;
        }
    }
    for y in 0..h {
        for texel in &mut plane[(body.1 + y) * side + body.0..][..w] {
            *texel = (f32::from(*texel) * contrast + 0.5).min(255.0) as u8;
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alloy::assets::tables::text_fonts::text_enhance_pixel;
    use alloc::vec;
    use alloc::vec::Vec;

    /// Steps read off a picture of the game's chat: its large font, 16 high at GUI scale 1, whose `.txi` says 0.003.
    #[test]
    fn steps_as_the_games_chat_does() {
        let gap = pen_gap(0.003, 16.0, 16.0);
        for (advance, step) in [(8.21, 9.0), (8.01, 8.0), (12.13, 12.0), (7.79, 8.0), (3.84, 4.0)] {
            assert_eq!(pen_step(advance, gap), step, "{advance}");
        }
        assert_eq!(pen_step(16.42, pen_gap(0.003, 32.0, 16.0)), 17.0, "at GUI scale 2 the gap doubles");
        assert_eq!(pen_step(0.0, 0.6), 0.0, "a glyph with no width");
        assert_eq!(pen_step(8.4, 0.0), 8.0, "a font with no spacing rounds");
    }

    #[test]
    fn a_broken_spacing_is_none() {
        assert_eq!(pen_gap(f32::NAN, 16.0, 16.0), 0.0);
        assert_eq!(pen_gap(0.003, 16.0, 0.0), 0.0);
    }

    /// A letter's box with a clear margin, as the sheet pads one, and an empty box beside it.
    fn plane() -> (Vec<u8>, Layers) {
        let mut p = vec![0u8; 32 * 32];
        let mut n = 7u32;
        for y in 2..12 {
            for x in 2..10 {
                n = n.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                p[y * 32 + x] = match (n >> 16) % 4 {
                    0 => 0,
                    1 => 255,
                    _ => (n >> 20) as u8,
                };
            }
        }
        (p, Layers { body: (0, 0), under: (14, 16), w: 12, h: 14 })
    }

    /// The oracle is the filter the game's own text goes through: its one texel over a ground is the two layers over it.
    #[test]
    fn two_layers_look_like_the_games_one() {
        let (mut p, at) = plane();
        let raw: Vec<u8> = (0..at.h).flat_map(|y| p[y * 32..y * 32 + at.w].to_vec()).collect();
        assert!(filter(&mut p, 32, at, 1.3, 0.35));
        for y in 0..at.h {
            for x in 0..at.w {
                let one = text_enhance_pixel(&raw, at.w, y * at.w + x, 1.3, 0.0, 0.35);
                let (lum, alpha) = (f32::from(one.lum) / 255.0, f32::from(one.alpha) / 255.0);
                let over = f32::from(p[y * 32 + x]) / 255.0;
                let under = f32::from(p[(at.under.1 + y) * 32 + at.under.0 + x]) / 255.0;
                for ground in [0.0, 0.5, 1.0] {
                    let game = ground * (1.0 - alpha) + lum * alpha;
                    let ours = ground * (1.0 - under) * (1.0 - over) + over;
                    assert!((game - ours).abs() < 0.012, "{x},{y} on {ground}: {game} against {ours}");
                }
            }
        }
    }

    #[test]
    fn a_box_off_the_plane_or_over_the_other_changes_nothing() {
        let (p, at) = plane();
        for bad in [
            Layers { under: (21, 16), ..at },
            Layers { under: (14, 19), ..at },
            Layers { under: (4, 4), ..at },
            Layers { w: 40, ..at },
        ] {
            let mut q = p.clone();
            assert!(!filter(&mut q, 32, bad, 1.3, 0.35), "{bad:?}");
            assert_eq!(q, p);
        }
        assert!(!filter(&mut p.clone(), 64, at, 1.3, 0.35), "a plane smaller than its side");
    }
}
