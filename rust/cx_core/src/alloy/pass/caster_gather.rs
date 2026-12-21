//! The caster cull's pure rules on Vulkan (`cx_alloy::caster_gather`): its workgroups, its count buffer's size,
//! and the coalescing of changed records into the few uploads a frame sends.

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Casters one workgroup tests (the stages' `local_size_x`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GROUP_SIZE: i32 = 64;

/// Count-buffer words past the per-batch counts: the receiver tally, then triangles at each of three detail levels
/// (`super::lighting::caster_pass::caster_gather_tri_word`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const COUNT_EXTRA: i32 = 4;

/// The most batches a bake can name: beyond it the count buffer's size is refused rather than wrapped.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_GROUPS: i32 = 1_000_000;

/// Records between two changed ones that still ride in one upload: a source record is 44 bytes, so four is
/// at most 176 bytes sent twice; a bound is 16, so eight is at most 128.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const SRC_GAP: i32 = 4;
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const CAST_GAP: i32 = 8;

/// Bake-outs between two lines about the want of bounds: ten seconds of a 60 Hz session.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const NO_BOUNDS_EVERY: i64 = 600;

/// The largest buffer a held stream grows to: far past any frame's records, and far from `i64` overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const HELD_MAX: i64 = 1_099_511_627_776;

/// Whether the `n`-th bake that sat out for want of bounds is said, the last said being the `said`-th: the
/// first, then one every [`NO_BOUNDS_EVERY`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= said && said <= n,
    ensures
        r == (n == 1 || n - said >= 600),
))]
pub const fn say_no_bounds(n: i64, said: i64) -> bool {
    n == 1 || n - said >= NO_BOUNDS_EVERY
}

/// The size a held buffer of `cap` bytes is remade at to hold `bytes`: as it is when it already holds them,
/// else half as big again (at least `bytes`), rounded up to 16. A stream that creeps up a few records a frame
/// is then remade, its contents sent whole and its outputs zeroed, a handful of times rather than every frame.
/// None past [`HELD_MAX`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 <= cap,
    ensures
        r.is_some() <==> 0 <= bytes && bytes <= 1_099_511_627_776 && cap <= 1_099_511_627_776,
        r.is_some() ==> r.unwrap() >= bytes && r.unwrap() >= 16,
        r.is_some() && bytes <= cap ==> r.unwrap() == if cap < 16 { 16 } else { cap },
))]
pub const fn held_cap(cap: i64, bytes: i64) -> Option<i64> {
    if bytes < 0 || bytes > HELD_MAX || cap > HELD_MAX {
        return None;
    }
    if bytes <= cap {
        return Some(if cap < 16 { 16 } else { cap });
    }
    let half = cap + cap / 2;
    let want = if half > bytes { half } else { bytes };
    let r = (want + 15) / 16 * 16;
    Some(if r < 16 { 16 } else { r })
}

/// Workgroups covering `n` casters; 0 for none.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        n >= 0,
    ensures
        r >= 0,
        r * 64 >= n,
        r * 64 < n + 64,
))]
pub const fn groups(n: i32) -> i32 {
    n / GROUP_SIZE + if n % GROUP_SIZE == 0 { 0 } else { 1 }
}

/// Bytes of a count buffer for `batches` batches: one word per batch and the four tallies past them. None for a
/// negative count or one past [`MAX_GROUPS`].
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r.is_some() <==> 0 <= batches && batches <= 1_000_000,
        r.is_some() ==> r.unwrap() as int == (batches as int + 4) * 4,
))]
pub const fn count_bytes(batches: i32) -> Option<i64> {
    if batches < 0 || batches > MAX_GROUPS {
        None
    } else {
        Some((batches as i64 + COUNT_EXTRA as i64) * 4)
    }
}

/// The next upload out of sorted changed indices `idx`, from `from`: the first index inside `0..limit`, grown
/// over repeats and over the indices that follow within `gap` records. `(start, end, next)` with
/// `start < end` for a span, where `next` is where the following call starts; `(0, 0, idx.len())` when no
/// index from `from` on falls inside.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        from <= idx.len(),
        0 <= gap && gap <= 64,
    ensures
        r.2 <= idx.len(),
        r.0 < r.1 ==> 0 <= r.0 && r.1 <= limit && from < r.2,
        r.0 >= r.1 ==> r.0 == 0 && r.1 == 0 && r.2 == idx.len(),
))]
pub fn next_span(idx: &[i32], from: usize, limit: i32, gap: i32) -> (i32, i32, usize) {
    let mut k = from;
    while k < idx.len() {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([from <= k, k <= idx.len(), 0 <= gap, gap <= 64]);
            verus_builtin::decreases(idx.len() - k);
        });
        let start = idx[k];
        k += 1;
        if start >= 0 && start < limit {
            let mut end = start + 1;
            while k < idx.len() && (idx[k] < end || (idx[k] < limit && idx[k] - end <= gap)) {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([from < k, k <= idx.len(), 0 <= start, start < end, end <= limit, 0 <= gap]);
                    verus_builtin::decreases(idx.len() - k);
                });
                if idx[k] >= end {
                    end = idx[k] + 1;
                }
                k += 1;
            }
            return (start, end, k);
        }
    }
    (0, 0, idx.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    fn spans(idx: &[i32], limit: i32, gap: i32) -> Vec<(i32, i32)> {
        let mut out = Vec::new();
        let mut k = 0;
        loop {
            let (s, e, n) = next_span(idx, k, limit, gap);
            if s >= e {
                return out;
            }
            out.push((s, e));
            k = n;
        }
    }

    #[test]
    fn a_workgroup_takes_64_casters() {
        assert_eq!((groups(0), groups(1), groups(64), groups(65)), (0, 1, 1, 2));
    }

    #[test]
    fn the_count_buffer_carries_four_tallies_past_the_batches() {
        assert_eq!(count_bytes(2), Some(24));
        assert_eq!(count_bytes(-1), None);
        assert_eq!(count_bytes(MAX_GROUPS + 1), None);
    }

    #[test]
    fn a_held_stream_grows_by_half_and_keeps_what_it_holds() {
        assert_eq!(held_cap(0, 44), Some(48));
        assert_eq!(held_cap(480, 488), Some(720));
        assert_eq!(held_cap(480, 2000), Some(2000));
        assert_eq!(held_cap(480, 100), Some(480));
        assert_eq!(held_cap(0, HELD_MAX + 1), None);
    }

    #[test]
    fn the_want_of_bounds_is_said_first_and_then_every_600() {
        assert!(say_no_bounds(1, 0));
        assert!(!say_no_bounds(2, 1));
        assert!(say_no_bounds(601, 1));
    }

    #[test]
    fn near_changes_ride_one_upload_and_far_ones_two() {
        assert_eq!(spans(&[2, 2, 3, 7], 100, 4), [(2, 8)]);
        assert_eq!(spans(&[2, 8], 100, 4), [(2, 3), (8, 9)]);
        assert_eq!(spans(&[], 100, 4), []);
    }

    #[test]
    fn an_index_outside_the_uploaded_records_is_skipped_and_ends_a_span() {
        assert_eq!(spans(&[-1, 3, 5, 10, 12], 10, 4), [(3, 6)]);
        assert_eq!(spans(&[10, 11], 10, 4), []);
    }
}
