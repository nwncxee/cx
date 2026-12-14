#[cfg(verus_keep_ghost)]
#[allow(unused_imports)]
use vstd::prelude::*;

// ===========================================================================
// 1. Rhi/Bounds — overflow-free range & word-alignment checks
// ===========================================================================

/// True iff `[at, at + n)` lies inside `[0, size)` without unsigned wrap.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (at <= size && n <= size - at),
))]
pub const fn bounds_inside(at: u64, n: u64, size: u64) -> bool {
    at <= size && n <= size - at
}

/// Signed counterpart matching `CX.Rhi.Bounds.Inside(long, long, long)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (at >= 0 && n >= 0 && at <= size && n <= size - at),
))]
pub const fn bounds_inside_i64(at: i64, n: i64, size: i64) -> bool {
    at >= 0 && n >= 0 && at <= size && n <= size - at
}

/// True iff `[at, at + n)` lies inside `[0, size)` and starts & ends on a 4-byte word boundary.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (at <= size && n <= size - at && (at & 3u64) == 0 && (n & 3u64) == 0),
))]
pub const fn bounds_in_words(at: u64, n: u64, size: u64) -> bool {
    bounds_inside(at, n, size) && (at & 3u64) == 0 && (n & 3u64) == 0
}

/// Signed word-aligned range check matching `CX.Rhi.Bounds.InWords(long, long, long)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res <==> (at >= 0 && n >= 0 && at <= size && n <= size - at && (at & 3i64) == 0 && (n & 3i64) == 0),
))]
pub const fn bounds_in_words_i64(at: i64, n: i64, size: i64) -> bool {
    bounds_inside_i64(at, n, size) && (at & 3i64) == 0 && (n & 3i64) == 0
}
