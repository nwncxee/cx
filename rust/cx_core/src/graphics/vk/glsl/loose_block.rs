#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

// ===========================================================================
// 2. LooseBlock — std140 alignment, ring capacity & uniform staging bounds
// ===========================================================================

/// Round `offset` up to a multiple of `align` (`align > 0`), or `None` on zero align or overflow.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        align == 0 ==> res.is_none(),
        res.is_some() ==> (
            align > 0
            && res.unwrap() >= offset
            && res.unwrap() - offset < align
            && res.unwrap() % align == 0
        ),
))]
pub fn loose_align_up(offset: usize, align: usize) -> Option<usize> {
    if align == 0 {
        return None;
    }
    let rem = offset % align;
    if rem == 0 {
        return Some(offset);
    }
    let add = align - rem;
    if offset > usize::MAX - add {
        return None;
    }
    let aligned = offset + add;
    #[cfg(verus_keep_ghost)]
    proof! {
        let q = (offset as int) / (align as int);
        assert((offset as int) == q * (align as int) + (rem as int)) by (nonlinear_arith)
            requires
                align > 0,
                rem == (offset as int) % (align as int),
                q == (offset as int) / (align as int);
        assert((aligned as int) == (q + 1) * (align as int)) by (nonlinear_arith)
            requires
                (offset as int) == q * (align as int) + (rem as int),
                add == (align as int) - (rem as int),
                aligned == (offset as int) + add;
        vstd::arithmetic::div_mod::lemma_mod_multiples_basic(q + 1, align as int);
    }
    Some(aligned)
}

/// Compute grown ring/staging capacity `>= max(current, needed)` via doubling, capped at `usize::MAX / 2`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        needed > usize::MAX / 2 ==> res.is_none(),
        res.is_some() ==> (res.unwrap() >= needed && res.unwrap() >= current),
))]
pub fn loose_ring_capacity(current: usize, needed: usize) -> Option<usize> {
    let limit = usize::MAX / 2;
    if needed > limit {
        return None;
    }
    if needed <= current {
        return Some(current);
    }
    let mut cap: usize = if current == 0 { 16 } else { current };
    let half_limit = usize::MAX / 4;
    while cap < needed {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                cap >= 1,
                cap >= current,
                needed <= limit,
                limit == usize::MAX / 2,
                half_limit == usize::MAX / 4,
            ]);
            verus_builtin::decreases(if needed > cap { needed - cap } else { 0 });
        });
        if cap <= half_limit {
            cap = cap + cap;
        } else {
            cap = needed;
        }
    }
    Some(cap)
}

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

/// Compute element write offset inside a loose uniform block, or `-1` on OOB / strideless array / overflow.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r >= 0 ==> (
            elem >= 0
            && write_bytes > 0
            && offset >= 0
            && r >= offset
            && (r as int) + (write_bytes as int) <= (block_len as int)
            && (elem == 0 || stride > 0)
        ),
))]
pub fn loose_member_write_offset(
    offset: i32,
    bytes: i32,
    stride: i32,
    elem: i32,
    write_bytes: i32,
    block_len: i32,
) -> i32 {
    if elem < 0 || write_bytes <= 0 || block_len < 0 || offset < 0 || bytes < 0 || stride < 0 {
        return -1;
    }
    if elem > 0 && stride == 0 {
        return -1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(0 <= (elem as i64) * (stride as i64) <= (i32::MAX as i64) * (i32::MAX as i64)) by (nonlinear_arith)
            requires
                0 <= elem <= i32::MAX,
                0 <= stride <= i32::MAX;
    }
    let delta: i64 = (elem as i64) * (stride as i64);
    let off: i64 = (offset as i64) + delta;
    let limit: i64 = if bytes > write_bytes { bytes as i64 } else { write_bytes as i64 };
    if delta + (write_bytes as i64) > limit {
        return -1;
    }
    if off + (write_bytes as i64) > (block_len as i64) {
        return -1;
    }
    if off > (i32::MAX as i64) {
        return -1;
    }
    off as i32
}

/// Per-element array stride matching `LooseBlock.Members`: `size / count` when `count > 1`, else `0`.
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

/// Compute `(base_align, total_bytes, array_stride)` for a GLSL built-in type under std140 layout.
/// `array_len == 0` or `1` denotes a non-array scalar/vector/matrix (`stride == 0`); `array_len > 1`
/// applies std140 16-byte array element stride rounding.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        res.is_some() ==> (
            res.unwrap().0 > 0
            && (res.unwrap().0 == 4 || res.unwrap().0 == 8 || res.unwrap().0 == 16 || res.unwrap().0 == 32)
            && res.unwrap().1 > 0
        ),
))]
pub fn loose_std140_type_layout(ty: &[u8], array_len: u32) -> Option<(u32, u32, u32)> {
    let n = ty.len();
    #[allow(unused_assignments)]
    let (mut base_align, mut elem_size): (u32, u32) = (0, 0);

    if (n == 4 && ty[0] == b'b' && ty[1] == b'o' && ty[2] == b'o' && ty[3] == b'l')
        || (n == 3 && ty[0] == b'i' && ty[1] == b'n' && ty[2] == b't')
        || (n == 4 && ty[0] == b'u' && ty[1] == b'i' && ty[2] == b'n' && ty[3] == b't')
        || (n == 5 && ty[0] == b'f' && ty[1] == b'l' && ty[2] == b'o' && ty[3] == b'a' && ty[4] == b't')
    {
        base_align = 4;
        elem_size = 4;
    } else if n == 6
        && ty[0] == b'd'
        && ty[1] == b'o'
        && ty[2] == b'u'
        && ty[3] == b'b'
        && ty[4] == b'l'
        && ty[5] == b'e'
    {
        base_align = 8;
        elem_size = 8;
    } else if (n == 4 || n == 5)
        && ((n == 4 && ty[0] == b'v' && ty[1] == b'e' && ty[2] == b'c')
            || (n == 5
                && (ty[0] == b'b' || ty[0] == b'i' || ty[0] == b'u' || ty[0] == b'd')
                && ty[1] == b'v'
                && ty[2] == b'e'
                && ty[3] == b'c'))
    {
        let comp_b = ty[n - 1];
        if comp_b < b'2' || comp_b > b'4' {
            return None;
        }
        let comps: u32 = (comp_b - b'0') as u32;
        let is_d = n == 5 && ty[0] == b'd';
        let lane: u32 = if is_d { 8 } else { 4 };
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(2u32 <= comps && comps <= 4u32);
            assert(lane == 4u32 || lane == 8u32);
            assert(comps * lane >= 8u32 && comps * lane <= 32u32) by (nonlinear_arith)
                requires 2u32 <= comps && comps <= 4u32 && (lane == 4u32 || lane == 8u32);
        }
        elem_size = comps * lane;
        base_align = if comps == 2 {
            2 * lane
        } else {
            4 * lane
        };
    } else if n >= 4 && n <= 7 {
        let is_d = ty[0] == b'd';
        let m0: usize = if is_d { 1 } else { 0 };
        if n >= m0 + 4 && ty[m0] == b'm' && ty[m0 + 1] == b'a' && ty[m0 + 2] == b't' {
            let c_b = ty[m0 + 3];
            if c_b < b'2' || c_b > b'4' {
                return None;
            }
            let cols: u32 = (c_b - b'0') as u32;
            let rows: u32 = if n == m0 + 4 {
                cols
            } else if n == m0 + 6 && ty[m0 + 4] == b'x' && ty[m0 + 5] >= b'2' && ty[m0 + 5] <= b'4' {
                (ty[m0 + 5] - b'0') as u32
            } else {
                return None;
            };
            let lane: u32 = if is_d { 8 } else { 4 };
            let col_align: u32 = if is_d && rows > 2 { 32 } else { 16 };
            let col_stride: u32 = if is_d && rows > 2 { 32 } else { 16 };
            let _ = lane;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(2u32 <= cols && cols <= 4u32);
                assert(col_stride == 16u32 || col_stride == 32u32);
                assert(cols * col_stride >= 32u32 && cols * col_stride <= 128u32) by (nonlinear_arith)
                    requires 2u32 <= cols && cols <= 4u32 && (col_stride == 16u32 || col_stride == 32u32);
            }
            base_align = col_align;
            elem_size = cols * col_stride;
        } else {
            return None;
        }
    } else {
        return None;
    }

    if array_len <= 1 {
        return Some((base_align, elem_size, 0));
    }
    let arr_align: u32 = if base_align < 16 { 16 } else { base_align };
    let rem = elem_size % arr_align;
    let stride: u32 = if rem == 0 {
        elem_size
    } else {
        elem_size + (arr_align - rem)
    };
    if stride == 0 || stride > 256 {
        return None;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((array_len as u64) * (stride as u64) <= (u32::MAX as u64) * 256u64) by (nonlinear_arith)
            requires
                array_len <= u32::MAX,
                stride <= 256;
    }
    let total = (array_len as u64) * (stride as u64);
    if total == 0 || total > (i32::MAX as u64) {
        return None;
    }
    Some((arr_align, total as u32, stride))
}

/// Advance a std140 block cursor by one member, returning `(aligned_offset, next_offset)`.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    ensures
        base_align == 0 ==> res.is_none(),
        res.is_some() ==> (
            base_align > 0
            && res.unwrap().0 >= cur_offset
            && res.unwrap().0 % base_align == 0
            && res.unwrap().1 == res.unwrap().0 + byte_size
        ),
))]
pub fn loose_std140_pack_member(
    cur_offset: usize,
    base_align: usize,
    byte_size: usize,
) -> Option<(usize, usize)> {
    let aligned = match loose_align_up(cur_offset, base_align) {
        Some(v) => v,
        None => return None,
    };
    if aligned > usize::MAX - byte_size {
        return None;
    }
    Some((aligned, aligned + byte_size))
}
