//! Which spot of a wet body the next drop of water leaves from (`managed/Alloy/Db/DbAnim.Surface.cs`).

use super::spill::drops::Dice;

/// The part drop `nth` of `frame` leaves body `who` from, picked by how large each part is, and how far along that
/// part's vertices, in 0..1. `None` for a body of no size.
#[must_use]
pub fn drip_spot(sizes: &[f32], who: u32, frame: u32, nth: u32) -> Option<(usize, f32)> {
    let sound = |s: &f32| if s.is_finite() && *s > 0.0 { *s } else { 0.0 };
    let all: f32 = sizes.iter().map(sound).sum();
    if !(all > 0.0 && all.is_finite()) {
        return None;
    }
    let mut dice = Dice(who.wrapping_mul(0x85EB_CA6B) ^ frame.wrapping_mul(0xC2B2_AE35) ^ nth.wrapping_mul(0x27D4_EB2F));
    let mut left = dice.roll() * all;
    let along = dice.roll();
    let mut spot = None;
    for (i, s) in sizes.iter().map(sound).enumerate() {
        if s <= 0.0 {
            continue;
        }
        spot = Some((i, along));
        left -= s;
        if left < 0.0 {
            break;
        }
    }
    spot
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn large_parts_give_more_drops_and_sizeless_ones_none() {
        let sizes = [0.0, 1.0, f32::NAN, 3.0, f32::INFINITY, -2.0];
        let mut hits = [0u32; 6];
        for frame in 0..4_000 {
            let (part, along) = drip_spot(&sizes, 77, frame, 0).unwrap();
            assert!((0.0..1.0).contains(&along));
            hits[part] += 1;
        }
        assert_eq!([hits[0], hits[2], hits[4], hits[5]], [0; 4]);
        assert!((800..1_200).contains(&hits[1]), "a quarter of the body's size gave {} of 4000", hits[1]);
    }

    #[test]
    fn tries_frames_and_bodies_differ() {
        let spot = |who, frame, nth| drip_spot(&[1.0], who, frame, nth).unwrap().1;
        assert_eq!(spot(5, 9, 0), spot(5, 9, 0));
        assert!(spot(5, 9, 0) != spot(5, 9, 1) && spot(5, 9, 0) != spot(5, 10, 0) && spot(5, 9, 0) != spot(6, 9, 0));
    }

    #[test]
    fn a_body_of_no_size_gives_none() {
        assert_eq!(drip_spot(&[], 1, 1, 0), None);
        assert_eq!(drip_spot(&[0.0, f32::NAN], 1, 1, 0), None);
    }
}
