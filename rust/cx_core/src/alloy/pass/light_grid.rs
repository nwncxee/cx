//! The light grid's integer decisions (`cx_alloy::light_grid` records it; this is what it decides with): the
//! froxel build's workgroups and table sizes, and when the baked tile-light volume is released, kept, remade or left
//! refused, and when its texels are written again. Verus-specified.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Invocations per workgroup along each axis of the volume's fill (`local_size` of `cx_lightvol_c`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VOLUME_SIDE: i32 = 8;

/// The volume holds no baked light: its image goes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VOLUME_RELEASE: u8 = 0;
/// The image held is this grid's.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VOLUME_KEEP: u8 = 1;
/// No image of this grid's size: make one.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VOLUME_MAKE: u8 = 2;
/// The device refused this size before: not asked again until the size changes; every light is walked.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const VOLUME_REFUSED: u8 = 3;

/// Workgroups covering `n` items at `per` to a group; 0 for an empty count or group. Written
/// without `n + per - 1`, so a count near `i32::MAX` cannot overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (n <= 0 || per <= 0) ==> r == 0,
        (n > 0 && per > 0) ==> (r > 0 && r * per >= n && (r - 1) * per < n),
))]
pub fn groups(n: i32, per: i32) -> i32 {
    if n <= 0 || per <= 0 {
        return 0;
    }
    let q = n / per;
    let m = n % per;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= m && m < per && q >= 0 && (n as int) == (q as int) * (per as int) + (m as int)) by (nonlinear_arith)
            requires n > 0, per > 0, q == n / per, m == n % per;
        assert(m != 0 ==> (q as int) < (i32::MAX as int)) by (nonlinear_arith)
            requires n > 0, per > 0, 0 <= m, m < per, q >= 0, (n as int) == (q as int) * (per as int) + (m as int),
                (n as int) <= (i32::MAX as int);
        assert(m == 0 ==> (q > 0 && (q as int) * (per as int) >= n && ((q as int) - 1) * (per as int) < n)) by (nonlinear_arith)
            requires n > 0, per > 0, 0 <= m, m < per, q >= 0, (n as int) == (q as int) * (per as int) + (m as int);
        assert(m != 0 ==> (((q as int) + 1) * (per as int) >= n && (q as int) * (per as int) < n)) by (nonlinear_arith)
            requires n > 0, per > 0, 0 <= m, m < per, q >= 0, (n as int) == (q as int) * (per as int) + (m as int);
    }
    if m == 0 { q } else { q + 1 }
}

/// The bytes of a table of `n` entries of `words` 32-bit words each (the froxel heads, the index
/// pool); 0 for an empty one, and saturated rather than wrapped.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        (n <= 0 || words <= 0) ==> r == 0,
        (n > 0 && words > 0 && (n as int) * (words as int) * 4 <= i64::MAX as int) ==> r == (n as int) * (words as int) * 4,
        (n > 0 && words > 0 && (n as int) * (words as int) * 4 > i64::MAX as int) ==> r == i64::MAX,
))]
pub fn table_bytes(n: i32, words: i32) -> i64 {
    if n <= 0 || words <= 0 {
        return 0;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((n as int) * (words as int) <= (i32::MAX as int) * (i32::MAX as int)) by (nonlinear_arith)
            requires 0 < n, n <= i32::MAX, 0 < words, words <= i32::MAX;
        assert((i32::MAX as int) * (i32::MAX as int) <= (i64::MAX as int));
    }
    let x = (n as i64) * (words as i64);
    if x > i64::MAX / 4 { i64::MAX } else { x * 4 }
}

/// What the volume does this frame: released with nothing baked; kept where an image of this size stands; left
/// refused where the device refused this size; otherwise made.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        baked <= 0 ==> r == VOLUME_RELEASE,
        (baked > 0 && have && same_size) ==> r == VOLUME_KEEP,
        (baked > 0 && !(have && same_size) && refused_size) ==> r == VOLUME_REFUSED,
        (baked > 0 && !(have && same_size) && !refused_size) ==> r == VOLUME_MAKE,
))]
pub fn volume_step(baked: i32, have: bool, same_size: bool, refused_size: bool) -> u8 {
    if baked <= 0 {
        VOLUME_RELEASE
    } else if have && same_size {
        VOLUME_KEEP
    } else if refused_size {
        VOLUME_REFUSED
    } else {
        VOLUME_MAKE
    }
}

/// The texels are written again: never written on this image (new, or moved back to device memory empty), or written
/// for another baked set or light curve.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures r == (!filled || !same_terms),
))]
pub fn volume_fill_due(filled: bool, same_terms: bool) -> bool {
    !filled || !same_terms
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_cover_every_item_once() {
        assert_eq!(groups(0, 64), 0);
        assert_eq!(groups(-5, 64), 0);
        assert_eq!(groups(5, 0), 0);
        assert_eq!(groups(1, 64), 1);
        assert_eq!(groups(64, 64), 1);
        assert_eq!(groups(65, 64), 2);
        assert_eq!(groups(9, VOLUME_SIDE), 2);
        assert_eq!(groups(i32::MAX, 8), i32::MAX / 8 + 1);
    }

    #[test]
    fn table_bytes_saturates() {
        assert_eq!(table_bytes(0, 3), 0);
        assert_eq!(table_bytes(3, -1), 0);
        assert_eq!(table_bytes(16 * 9 * 24, 3), 16 * 9 * 24 * 3 * 4);
        assert_eq!(table_bytes(i32::MAX, i32::MAX), i64::MAX);
    }

    #[test]
    fn the_volume_is_kept_made_refused_or_released() {
        assert_eq!(volume_step(0, true, true, false), VOLUME_RELEASE);
        assert_eq!(volume_step(-1, false, false, true), VOLUME_RELEASE);
        assert_eq!(volume_step(3, true, true, true), VOLUME_KEEP);
        assert_eq!(volume_step(3, true, false, false), VOLUME_MAKE);
        assert_eq!(volume_step(3, false, true, false), VOLUME_MAKE);
        assert_eq!(volume_step(3, false, false, true), VOLUME_REFUSED);
    }

    #[test]
    fn a_fill_follows_new_texels_or_new_terms() {
        assert!(volume_fill_due(false, true));
        assert!(volume_fill_due(true, false));
        assert!(!volume_fill_due(true, true));
    }
}
