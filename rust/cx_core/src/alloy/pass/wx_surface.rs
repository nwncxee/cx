//! The weather surface maps' decisions (`cx_alloy::wx_surface` records them; this is what it decides with): the
//! stages' workgroup side, the most dispatches one frame records, and when the ripple tile is due again. The print
//! field's row spans are `env::weather_surface::track_row_spans`. Verus-specified, bar the float.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Texels one workgroup covers along each side (`local_size_x` and `local_size_y` of every `cx_wx_*_c` stage).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP: i32 = 8;

/// The program slots: the wetness map's scatter and integrate, the shelter cache, the noise and ripple tiles, the
/// snow field's downsample and blur, and the snow's lump tile.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SLOTS: u8 = 8;

/// The most dispatches one frame records: the snow field's three, the wetness map's two, the shelter's, the noise
/// tile's, the ripple tile's and the lump tile's.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_STEPS: u32 = 9;

/// Seconds between two ripple tiles (about 40 Hz): a faster frame skips the tile until this much has gathered.
pub const RIPPLE_PERIOD: f32 = 0.025;

/// The slots still to load, one bit each, from which of the [`SLOTS`] are ready.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (r == 0) == (ready[0] && ready[1] && ready[2] && ready[3] && ready[4] && ready[5] && ready[6] && ready[7]),
))]
pub fn need_mask(ready: [bool; 8]) -> u8 {
    let b0: u8 = if ready[0] { 0 } else { 1 };
    let b1: u8 = if ready[1] { 0 } else { 2 };
    let b2: u8 = if ready[2] { 0 } else { 4 };
    let b3: u8 = if ready[3] { 0 } else { 8 };
    let b4: u8 = if ready[4] { 0 } else { 16 };
    let b5: u8 = if ready[5] { 0 } else { 32 };
    let b6: u8 = if ready[6] { 0 } else { 64 };
    let b7: u8 = if ready[7] { 0 } else { 128 };
    b0 + b1 + b2 + b3 + b4 + b5 + b6 + b7
}

/// What [`ripple_pace`] decides: whether this frame writes the tile, and the clock it leaves.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RipplePace {
    pub due: bool,
    /// The timestamp the next frame measures from (0: none yet).
    pub last: i64,
    /// Seconds gathered toward [`RIPPLE_PERIOD`] since the last tile.
    pub accum: f32,
}

/// Whether the ripple tile is due at timestamp `now` (`freq` ticks a second): always when no tile stands (`valid`
/// false) or no frame was timed yet; otherwise once [`RIPPLE_PERIOD`] has gathered, a frame at least that long (or a
/// clock that ran backwards or cannot be read) writing at once.
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn ripple_pace(valid: bool, last: i64, now: i64, freq: i64, accum: f32) -> RipplePace {
    if !valid || last == 0 {
        return RipplePace { due: true, last: now, accum: 0.0 };
    }
    let dt = if freq > 0 { (now.wrapping_sub(last)) as f32 / freq as f32 } else { f32::NAN };
    if dt >= 0.0 && dt < RIPPLE_PERIOD {
        let a = accum + dt;
        if a < RIPPLE_PERIOD {
            return RipplePace { due: false, last: now, accum: a };
        }
    }
    RipplePace { due: true, last: now, accum: 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mask_names_every_slot_not_ready() {
        assert_eq!(need_mask([false; 8]), 0xFF);
        assert_eq!(need_mask([true; 8]), 0);
        assert_eq!(need_mask([true, false, true, true, true, true, false, true]), 2 | 64);
        assert_eq!(need_mask([true, true, true, true, true, true, true, false]), 128);
    }

    #[test]
    fn a_first_tile_is_due_at_once() {
        assert_eq!(ripple_pace(false, 500, 1000, 1000, 0.01), RipplePace { due: true, last: 1000, accum: 0.0 });
        assert_eq!(ripple_pace(true, 0, 1000, 1000, 0.01), RipplePace { due: true, last: 1000, accum: 0.0 });
    }

    #[test]
    fn short_frames_gather_until_the_period() {
        // 10 ms a frame at a 1 kHz clock: due on the third
        let p = ripple_pace(true, 1000, 1010, 1000, 0.0);
        assert!(!p.due && p.last == 1010 && (p.accum - 0.01).abs() < 1e-6);
        let p = ripple_pace(true, p.last, 1020, 1000, p.accum);
        assert!(!p.due && (p.accum - 0.02).abs() < 1e-6);
        let p = ripple_pace(true, p.last, 1030, 1000, p.accum);
        assert_eq!(p, RipplePace { due: true, last: 1030, accum: 0.0 });
    }

    #[test]
    fn a_long_frame_or_a_bad_clock_writes_at_once() {
        assert_eq!(ripple_pace(true, 1000, 1030, 1000, 0.0), RipplePace { due: true, last: 1030, accum: 0.0 });
        assert_eq!(ripple_pace(true, 1000, 990, 1000, 0.02), RipplePace { due: true, last: 990, accum: 0.0 });
        assert_eq!(ripple_pace(true, 1000, 1001, 0, 0.0), RipplePace { due: true, last: 1001, accum: 0.0 });
    }
}
