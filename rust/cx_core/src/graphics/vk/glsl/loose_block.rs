#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 2. Loose uniform blocks: their size and their members' kinds
// ===========================================================================

/// Round a loose uniform block size up to 16-byte UBO alignment (`-1` on negative or overflow).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        bytes < 0 ==> r == -1,
        r >= 0 ==> (r >= bytes && r % 16 == 0 && r - bytes < 16),
))]
pub fn loose_block_align_bytes(bytes: i32) -> i32 {
    if bytes < 0 || bytes > i32::MAX - 15 {
        return -1;
    }
    ((bytes + 15) / 16) * 16
}

/// Per-element array stride: `size / count` when `count > 1`, else `0`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0,
        (count <= 1 || size < 0) ==> r == 0,
        (count > 1 && size >= 0) ==> r == size / count,
))]
pub const fn loose_array_stride(size: i32, count: i32) -> i32 {
    if size < 0 || count <= 1 {
        0
    } else {
        size / count
    }
}

/// True iff GLSL type `ty` is integer-stored (`int`, `uint`, `bool`, `ivec*`, `uvec*`, `bvec*`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        ty@.len() < 3 ==> !r,
))]
pub fn loose_is_int_kind(ty: &[u8]) -> bool {
    let n = ty.len();
    if n == 3 && ty[0] == b'i' && ty[1] == b'n' && ty[2] == b't' {
        return true;
    }
    if n == 4 && ty[0] == b'u' && ty[1] == b'i' && ty[2] == b'n' && ty[3] == b't' {
        return true;
    }
    if n == 4 && ty[0] == b'b' && ty[1] == b'o' && ty[2] == b'o' && ty[3] == b'l' {
        return true;
    }
    if n >= 4
        && (ty[0] == b'i' || ty[0] == b'u' || ty[0] == b'b')
        && ty[1] == b'v'
        && ty[2] == b'e'
        && ty[3] == b'c'
    {
        return true;
    }
    false
}
