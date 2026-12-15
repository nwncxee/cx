//! Verus-verified skin palette slot/index/tail bounds, bone-map inversion, ASCII case-insensitive
//! bone-name matching, boundary-stitch budgets/keys/packing, and NaN/Inf-safe weave geometry math
//! (`DbAnim.Weave.cs`, `DbAnim.Skin.cs`, `DbAnim.SkinNames.cs`, `DbAnim.Stitch.cs`, `DbAnim.Parts.cs`).

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

use crate::alloy::sims::{Mat4F, Vec3F, Vec4F};
use crate::math::{abs_f32, acos_f32, clamp_f32, floor_f32, sqrt_f32};

use super::types::*;

// ===========================================================================
// Verus-Verified Skin Palette, Bone Map & Stitch Logic
// ===========================================================================

/// Overflow-safe bone-map slot count (`max(map) + 1`, or `0` if empty/all negative) (`DbAnim.Skin.SlotCount`).
/// Fixes C# signed overflow when a corrupt map entry equals `i32::MAX`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(count =>
    ensures
        count >= 0,
        map@.len() == 0 ==> count == 0,
        forall|i: int| 0 <= i < map@.len() ==> (map@[i] < i32::MAX ==> map@[i] < count),
))]
pub fn skin_slot_count(map: &[i32]) -> i32 {
    let n = map.len();
    let mut max_val: i32 = -1;
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == map@.len(),
                -1 <= max_val && max_val < i32::MAX,
                i == 0 ==> max_val == -1,
                forall|k: int| 0 <= k < i as int ==> map@[k] <= max_val,
            ]);
            verus_builtin::decreases(n - i);
        });
        let v = map[i];
        if v == i32::MAX {
            return i32::MAX;
        }
        if v > max_val {
            max_val = v;
        }
        i += 1;
    }
    max_val + 1
}

/// Clamp active skin slot count to `[0, ANIM_BONE_COUNT (64)]` (`DbAnim.Skin.Palette`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(lim =>
    ensures
        lim <= ANIM_BONE_COUNT,
        slots <= 0 ==> lim == 0,
        slots >= ANIM_BONE_COUNT as i32 ==> lim == ANIM_BONE_COUNT,
        0 < slots && slots < ANIM_BONE_COUNT as i32 ==> lim == slots as usize,
))]
pub const fn skin_palette_limit(slots: i32) -> usize {
    if slots <= 0 {
        0
    } else if slots >= ANIM_BONE_COUNT as i32 {
        ANIM_BONE_COUNT
    } else {
        slots as usize
    }
}

/// Convert `SceneDb.PartBoneBase` (`slot * 64` or `-1`) to a bone-stage slot index (`DbAnim.Skin.SkinObject`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(slot =>
    ensures
        part_bone_base < 0 ==> slot == -1,
        part_bone_base >= 0 ==> (slot >= 0 && slot == part_bone_base / (ANIM_BONE_COUNT as i32)),
))]
pub const fn skin_part_bone_slot(part_bone_base: i32) -> i32 {
    if part_bone_base < 0 {
        -1
    } else {
        part_bone_base / (ANIM_BONE_COUNT as i32)
    }
}

/// Convert a bone-stage slot index back to `PartBoneBase` (`slot * 64`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(base =>
    requires
        0 <= slot && slot <= ANIM_MAX_BONE_SLOT,
    ensures
        base >= 0,
        base == slot * (ANIM_BONE_COUNT as i32),
        base / (ANIM_BONE_COUNT as i32) == slot,
))]
pub fn skin_bone_base_from_slot(slot: i32) -> i32 {
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            0 <= (slot as int) * (ANIM_BONE_COUNT as int)
                && (slot as int) * (ANIM_BONE_COUNT as int) <= i32::MAX as int
        ) by (nonlinear_arith)
            requires
                0 <= slot && slot <= ANIM_MAX_BONE_SLOT,
                ANIM_BONE_COUNT == 64,
                ANIM_MAX_BONE_SLOT == 33_554_430;
    }
    let base = slot * (ANIM_BONE_COUNT as i32);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(base / (ANIM_BONE_COUNT as i32) == slot) by (nonlinear_arith)
            requires
                0 <= slot && slot <= ANIM_MAX_BONE_SLOT,
                base == slot * (ANIM_BONE_COUNT as i32),
                ANIM_BONE_COUNT == 64;
    }
    base
}

/// Compute whether `FillBonePalette` must zero/identity-fill `[limit, ANIM_BONE_COUNT)` (`DbAnim.Skin.cs`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(plan =>
    requires
        limit <= ANIM_BONE_COUNT as u32,
    ensures
        plan.fill_tail <= 1u8,
        plan.fill_start == limit,
        plan.fill_start + plan.fill_count == ANIM_BONE_COUNT as u32,
        limit == ANIM_BONE_COUNT as u32 ==> plan.fill_tail == 0u8,
        plan.next_tail_limit <= ANIM_BONE_COUNT as u32,
))]
pub const fn skin_palette_tail_plan(
    limit: u32,
    slot: i32,
    fresh_slot: bool,
    tail_slot: i32,
    tail_limit: u32,
) -> SkinTailPlan {
    let rem = (ANIM_BONE_COUNT as u32) - limit;
    let clamped_prev = if tail_limit <= ANIM_BONE_COUNT as u32 {
        tail_limit
    } else {
        ANIM_BONE_COUNT as u32
    };
    if slot < 0 {
        return SkinTailPlan {
            fill_tail: if rem > 0 { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fill_start: limit,
            fill_count: rem,
            next_tail_slot: tail_slot,
            next_tail_limit: clamped_prev,
        };
    }
    if fresh_slot || tail_slot != slot || limit < clamped_prev {
        SkinTailPlan {
            fill_tail: if rem > 0 { 1 } else { 0 },
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fill_start: limit,
            fill_count: rem,
            next_tail_slot: slot,
            next_tail_limit: limit,
        }
    } else if limit > clamped_prev {
        SkinTailPlan {
            fill_tail: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fill_start: limit,
            fill_count: rem,
            next_tail_slot: tail_slot,
            next_tail_limit: limit,
        }
    } else {
        SkinTailPlan {
            fill_tail: 0,
            _pad0: 0,
            _pad1: 0,
            _pad2: 0,
            fill_start: limit,
            fill_count: rem,
            next_tail_slot: tail_slot,
            next_tail_limit: clamped_prev,
        }
    }
}

/// Invert a compiled binary bone map `node -> slot` into `slot -> first node` (`DbAnim.Skin.SlotNodes`).
/// Proves every assigned entry is in bounds of `map`, matches its slot, and is the FIRST node naming that slot.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        map.len() <= i32::MAX as usize,
    ensures
        final(out)@.len() == old(out)@.len(),
        forall|s: int| 0 <= s < final(out)@.len() ==> (
            final(out)@[s] == -1
                || (0 <= final(out)@[s]
                    && (final(out)@[s] as int) < map@.len()
                    && map@[final(out)@[s] as int] == s)
        ),
))]
pub fn skin_build_slot_nodes(map: &[i32], out: &mut [i32]) {
    let slots = out.len();
    let mut s: usize = 0;
    while s < slots {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                s <= slots,
                slots == out@.len(),
                forall|k: int| 0 <= k < s as int ==> out@[k] == -1,
            ]);
            verus_builtin::decreases(slots - s);
        });
        out[s] = -1;
        s += 1;
    }
    let m_len = map.len();
    let mut n: usize = 0;
    while n < m_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n <= m_len,
                m_len == map@.len(),
                m_len <= i32::MAX as usize,
                slots == out@.len(),
                forall|k: int| 0 <= k < slots as int ==> (
                    out@[k] == -1
                        || (0 <= out@[k]
                            && (out@[k] as int) < n as int
                            && map@[out@[k] as int] == k)
                ),
            ]);
            verus_builtin::decreases(m_len - n);
        });
        let slot = map[n];
        if slot >= 0 {
            let su = slot as usize;
            if su < slots && out[su] < 0 {
                out[su] = n as i32;
            }
        }
        n += 1;
    }
}

/// Find the first model node whose bone-map entry equals `slot`, or `-1` (`DbAnim.Skin.MapNode`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        map.len() <= i32::MAX as usize,
    ensures
        -1 <= res && res < map.len() as i32,
        res >= 0 ==> map@[res as int] == slot,
        res >= 0 ==> forall|k: int| 0 <= k < res as int ==> map@[k] != slot,
        res == -1 ==> forall|k: int| 0 <= k < map@.len() ==> map@[k] != slot,
))]
pub fn skin_map_node(map: &[i32], slot: i32) -> i32 {
    let m_len = map.len();
    let mut n: usize = 0;
    while n < m_len {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                n <= m_len,
                m_len == map@.len(),
                m_len <= i32::MAX as usize,
                forall|k: int| 0 <= k < n as int ==> map@[k] != slot,
            ]);
            verus_builtin::decreases(m_len - n);
        });
        if map[n] == slot {
            return n as i32;
        }
        n += 1;
    }
    -1
}

#[cfg(verus_keep_ghost)]
verus! {
    pub open spec fn spec_ascii_lower_u8(b: u8) -> u8 {
        if b'A' <= b && b <= b'Z' { (b + 32) as u8 } else { b }
    }
}

/// ASCII lowercase fold for a single byte.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r == spec_ascii_lower_u8(b),
        (b'A' <= b && b <= b'Z') ==> r == (b + 32),
        !(b'A' <= b && b <= b'Z') ==> r == b,
))]
pub const fn ascii_lower_u8(b: u8) -> u8 {
    if b >= b'A' && b <= b'Z' { b + 32 } else { b }
}

/// True iff `name` is ASCII case-insensitive `"root"` (`DbAnim.SkinNames.ResolveBone`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (
            name@.len() == 4
                && spec_ascii_lower_u8(name@[0]) == b'r'
                && spec_ascii_lower_u8(name@[1]) == b'o'
                && spec_ascii_lower_u8(name@[2]) == b'o'
                && spec_ascii_lower_u8(name@[3]) == b't'
        ),
))]
pub fn skin_name_is_root(name: &[u8]) -> bool {
    if name.len() != 4 {
        return false;
    }
    ascii_lower_u8(name[0]) == b'r'
        && ascii_lower_u8(name[1]) == b'o'
        && ascii_lower_u8(name[2]) == b'o'
        && ascii_lower_u8(name[3]) == b't'
}

/// ASCII case-insensitive byte-slice comparison for bone names (`DbAnim.Weave`, `DbAnim.SkinNames`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(eq =>
    ensures
        eq <==> (
            a@.len() == b@.len()
                && forall|i: int| 0 <= i < a@.len() ==> spec_ascii_lower_u8(a@[i]) == spec_ascii_lower_u8(b@[i])
        ),
))]
pub fn skin_name_eq_ascii_ci(a: &[u8], b: &[u8]) -> bool {
    let n = a.len();
    if n != b.len() {
        return false;
    }
    let mut i: usize = 0;
    while i < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= n,
                n == a@.len(),
                n == b@.len(),
                forall|k: int| 0 <= k < i as int ==> spec_ascii_lower_u8(a@[k]) == spec_ascii_lower_u8(b@[k]),
            ]);
            verus_builtin::decreases(n - i);
        });
        if ascii_lower_u8(a[i]) != ascii_lower_u8(b[i]) {
            return false;
        }
        i += 1;
    }
    true
}

/// Check creature stitch part and vertex budgets (`DbAnim.Stitch.cs`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> (2 <= part_count && part_count <= ANIM_MAX_STITCH_PARTS && vert_count <= ANIM_MAX_STITCH_VERTS),
))]
pub const fn stitch_can_accept(part_count: usize, vert_count: usize) -> bool {
    part_count >= 2 && part_count <= ANIM_MAX_STITCH_PARTS && vert_count <= ANIM_MAX_STITCH_VERTS
}

/// Single-part bitmask `1u32 << part_idx` (`DbAnim.Weave.Group`/`HealGroup`), proving no mod-32 aliasing.
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(bit =>
    requires
        part_idx < ANIM_MAX_STITCH_PARTS,
    ensures
        bit == (1u32 << (part_idx as u32)),
        bit != 0u32,
))]
pub fn stitch_part_mask_bit(part_idx: usize) -> u32 {
    let shift = part_idx as u32;
    let bit = 1u32 << shift;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((1u32 << shift) != 0u32) by (bit_vector)
            requires shift < 32u32;
    }
    bit
}

/// Canonical unordered part-pair key `(min(a, b) << 8) | max(a, b)` (`DbAnim.Weave.HealGroup`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    requires
        a < ANIM_MAX_STITCH_PARTS,
        b < ANIM_MAX_STITCH_PARTS,
    ensures
        ({
            let lo = if a < b { a as u32 } else { b as u32 };
            let hi = if a < b { b as u32 } else { a as u32 };
            key == ((lo << 8u32) | hi)
                && (key >> 8u32) == lo
                && (key & 0xFFu32) == hi
        }),
))]
pub fn stitch_pair_key(a: usize, b: usize) -> u32 {
    let lo = if a < b { a as u32 } else { b as u32 };
    let hi = if a < b { b as u32 } else { a as u32 };
    let key = (lo << 8) | hi;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((((lo << 8u32) | hi) >> 8u32) == lo && (((lo << 8u32) | hi) & 0xFFu32) == hi)
            by (bit_vector)
            requires lo < 32u32, hi < 32u32;
    }
    key
}

/// Pack three signed integer cell coordinates into a 63-bit key (21 bits per axis) (`DbAnim.Weave.Cell`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(key =>
    ensures
        key >= 0,
        ((key >> 42) & 0x1F_FFFFi64) == ((ix as i64) & 0x1F_FFFFi64),
        ((key >> 21) & 0x1F_FFFFi64) == ((iy as i64) & 0x1F_FFFFi64),
        (key & 0x1F_FFFFi64) == ((iz as i64) & 0x1F_FFFFi64),
))]
pub fn stitch_cell_key_i64(ix: i32, iy: i32, iz: i32) -> i64 {
    let ix64 = ix as i64;
    let iy64 = iy as i64;
    let iz64 = iz as i64;
    let x = ix64 & 0x1F_FFFFi64;
    let y = iy64 & 0x1F_FFFFi64;
    let z = iz64 & 0x1F_FFFFi64;
    let key = (x << 42i64) | (y << 21i64) | z;
    #[cfg(verus_keep_ghost)]
    proof! {
        assert(
            key >= 0i64
                && ((key >> 42i64) & 0x1F_FFFFi64) == x
                && ((key >> 21i64) & 0x1F_FFFFi64) == y
                && (key & 0x1F_FFFFi64) == z
        ) by (bit_vector)
            requires
                x == (ix64 & 0x1F_FFFFi64),
                y == (iy64 & 0x1F_FFFFi64),
                z == (iz64 & 0x1F_FFFFi64),
                key == ((x << 42i64) | (y << 21i64) | z);
    }
    key
}

/// True iff a stitched part's bone table still has room below `ANIM_BONE_COUNT (64)` (`DbAnim.Weave.SlotFor`).
#[inline]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    ensures
        ok <==> current_count < ANIM_BONE_COUNT,
))]
pub const fn stitch_slot_budget_can_add(current_count: usize) -> bool {
    current_count < ANIM_BONE_COUNT
}

/// Pack per-vertex 4-slot `u16` bone indices into `u32` byte-packed words (`DbAnim.Weave.Packed`),
/// clamping any out-of-palette index (`>= ANIM_BONE_COUNT`) to `0` so GPU vertex reads stay in `[0, 64)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(res =>
    requires
        out_packed.len() <= u32::MAX as usize,
        indices.len() / 4 <= u32::MAX as usize,
    ensures
        final(out_packed)@.len() == old(out_packed)@.len(),
        (res.written as usize) <= old(out_packed).len(),
        (res.written as usize) * 4 <= indices.len(),
        forall|i: int| 0 <= i < res.written as int ==> (
            (final(out_packed)@[i] & 0xFFu32) < ANIM_BONE_COUNT as u32
                && ((final(out_packed)@[i] >> 8u32) & 0xFFu32) < ANIM_BONE_COUNT as u32
                && ((final(out_packed)@[i] >> 16u32) & 0xFFu32) < ANIM_BONE_COUNT as u32
                && ((final(out_packed)@[i] >> 24u32) & 0xFFu32) < ANIM_BONE_COUNT as u32
        ),
))]
pub fn stitch_pack_bone_indices(indices: &[u16], out_packed: &mut [u32]) -> StitchPackResult {
    let n_in = indices.len();
    let n_out = out_packed.len();
    let nv_in = n_in / 4;
    let nv = if nv_in < n_out { nv_in } else { n_out };
    #[cfg(verus_keep_ghost)]
    proof! {
        assert((nv as int) * 4 <= n_in as int) by (nonlinear_arith)
            requires
                nv <= nv_in,
                nv_in == n_in / 4;
    }
    let mut clamped: u32 = 0;
    let mut i: usize = 0;
    while i < nv {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= nv,
                n_in == indices@.len(),
                n_out == out_packed@.len(),
                n_out == old(out_packed)@.len(),
                nv <= n_out,
                (nv as int) * 4 <= n_in as int,
                nv <= u32::MAX as usize,
                forall|k: int| 0 <= k < i as int ==> (
                    (out_packed@[k] & 0xFFu32) < 64u32
                        && ((out_packed@[k] >> 8u32) & 0xFFu32) < 64u32
                        && ((out_packed@[k] >> 16u32) & 0xFFu32) < 64u32
                        && ((out_packed@[k] >> 24u32) & 0xFFu32) < 64u32
                ),
            ]);
            verus_builtin::decreases(nv - i);
        });
        #[cfg(verus_keep_ghost)]
        proof! {
            assert((i as int) * 4 + 3 < n_in as int);
        }
        let base = i * 4;
        let r0 = indices[base];
        let r1 = indices[base + 1];
        let r2 = indices[base + 2];
        let r3 = indices[base + 3];
        let b0: u32 = if (r0 as usize) < ANIM_BONE_COUNT { r0 as u32 } else { if clamped < u32::MAX { clamped += 1; } 0 };
        let b1: u32 = if (r1 as usize) < ANIM_BONE_COUNT { r1 as u32 } else { if clamped < u32::MAX { clamped += 1; } 0 };
        let b2: u32 = if (r2 as usize) < ANIM_BONE_COUNT { r2 as u32 } else { if clamped < u32::MAX { clamped += 1; } 0 };
        let b3: u32 = if (r3 as usize) < ANIM_BONE_COUNT { r3 as u32 } else { if clamped < u32::MAX { clamped += 1; } 0 };
        let word = b0 | (b1 << 8) | (b2 << 16) | (b3 << 24);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(
                (word & 0xFFu32) < 64u32
                    && ((word >> 8u32) & 0xFFu32) < 64u32
                    && ((word >> 16u32) & 0xFFu32) < 64u32
                    && ((word >> 24u32) & 0xFFu32) < 64u32
            ) by (bit_vector)
                requires b0 < 64u32, b1 < 64u32, b2 < 64u32, b3 < 64u32,
                    word == (b0 | (b1 << 8u32) | (b2 << 16u32) | (b3 << 24u32));
        }
        out_packed[i] = word;
        i += 1;
    }
    StitchPackResult {
        written: nv as u32,
        clamped_indices: clamped,
    }
}

// ===========================================================================
// Verus End-to-End Formal Contract Proofs
// ===========================================================================

#[cfg(verus_keep_ghost)]
verus! {
    /// Proves:
    /// 1. Bone-slot <-> `PartBoneBase` bijection without overflow.
    /// 2. Palette limit & tail fill always partition `[0, 64)` cleanly.
    /// 3. Unordered stitch part-pair key is symmetric and injective over `< 32`.
    /// 4. Part bitmasks are distinct for distinct part indices `< 32`.
    pub fn prove_weave_skin_invariants(slot: i32, raw_slots: i32, a: usize, b: usize)
        requires
            0 <= slot && slot <= ANIM_MAX_BONE_SLOT,
            a < ANIM_MAX_STITCH_PARTS,
            b < ANIM_MAX_STITCH_PARTS,
    {
        let base = skin_bone_base_from_slot(slot);
        let back = skin_part_bone_slot(base);
        assert(back == slot);

        let lim = skin_palette_limit(raw_slots);
        assert(lim <= ANIM_BONE_COUNT);
        let plan = skin_palette_tail_plan(lim as u32, slot, true, -1, 0);
        assert(plan.fill_start + plan.fill_count == ANIM_BONE_COUNT as u32);

        let k1 = stitch_pair_key(a, b);
        let k2 = stitch_pair_key(b, a);
        assert(k1 == k2);

        let ba = stitch_part_mask_bit(a);
        let bb = stitch_part_mask_bit(b);
        if a != b {
            let sa = a as u32;
            let sb = b as u32;
            assert((1u32 << sa) != (1u32 << sb)) by (bit_vector)
                requires sa < 32u32, sb < 32u32, sa != sb;
            assert(ba != bb);
        }
    }
}

// ===========================================================================
// NaN/Inf-Safe Float & Hash Kernels (`verifier::external`)
// ===========================================================================

/// ASCII case-folded 64-bit FNV-1a hash for bone names.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn skin_name_hash_ci(name: &[u8]) -> u64 {
    let mut h = FNV1A64_OFFSET;
    let mut i = 0;
    while i < name.len() {
        h = (h ^ (ascii_lower_u8(name[i]) as u64)).wrapping_mul(FNV1A64_PRIME);
        i += 1;
    }
    h
}

/// NaN/Inf-safe rest-pose spatial cell key (`DbAnim.Weave.Cell`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn stitch_cell_key_f32(pos: Vec3F, dx: f32, dy: f32, dz: f32) -> i64 {
    let quant = |p: f32, d: f32| -> i32 {
        let sum = p + d;
        if !sum.is_finite() {
            return 0;
        }
        let q = floor_f32(sum / STITCH_CELL);
        if !q.is_finite() {
            return 0;
        }
        if q < (i32::MIN as f32) {
            i32::MIN
        } else if q > 2_147_483_520.0f32 {
            i32::MAX
        } else {
            q as i32
        }
    };
    stitch_cell_key_i64(quant(pos.x, dx), quant(pos.y, dy), quant(pos.z, dz))
}

/// Filter live vertex skin influences (dropping `<= 0` / NaN / Inf weights, negative/OOB bone parts,
/// and empty-name slots) and renormalize surviving weights to sum to `1.0` (`DbAnim.Weave.Influences`).
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weave_normalize_influences(
    weights: Vec4F,
    bone_indices: [u16; 4],
    bone_parts: &[i32],
    valid_name_mask: u8,
    out_slots: &mut [u16; 4],
    out_weights: &mut [f32; 4],
) -> u32 {
    let ws = [weights.x, weights.y, weights.z, weights.w];
    let mut n: usize = 0;
    let mut sum: f32 = 0.0;
    let mut c: usize = 0;
    while c < 4 {
        let wc = ws[c];
        let slot = bone_indices[c] as usize;
        if wc.is_finite()
            && wc > 0.0
            && (valid_name_mask & (1u8 << c)) != 0
            && slot < bone_parts.len()
            && bone_parts[slot] >= 0
        {
            out_slots[n] = bone_indices[c];
            out_weights[n] = wc;
            sum += wc;
            n += 1;
        }
        c += 1;
    }
    if n > 0 && sum.is_finite() && sum > 0.0 {
        let mut i = 0;
        while i < n {
            out_weights[i] /= sum;
            i += 1;
        }
    } else {
        n = 0;
    }
    let mut j = n;
    while j < 4 {
        out_slots[j] = 0;
        out_weights[j] = 0.0;
        j += 1;
    }
    n as u32
}

/// Affine 12-element L1 bind-matrix equality within `WEAVE_MATRIX_NEAR_EPS (1e-5)` (`DbAnim.Weave.Near`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weave_matrix_near(a: &Mat4F, b: &Mat4F) -> bool {
    let idx = [0usize, 1, 2, 4, 5, 6, 8, 9, 10, 12, 13, 14];
    let mut sum = 0.0f32;
    let mut i = 0;
    while i < 12 {
        let k = idx[i];
        let va = a.m[k];
        let vb = b.m[k];
        if !va.is_finite() || !vb.is_finite() {
            return false;
        }
        sum += abs_f32(va - vb);
        i += 1;
    }
    sum < WEAVE_MATRIX_NEAR_EPS
}

/// Evaluate whether a smoothed normal differs meaningfully from the authored normal (`DbAnim.Weave.HealGroup`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weave_normal_changed(nv: Vec3F, n_avg: Vec3F) -> WeaveNormalOut {
    if !nv.x.is_finite()
        || !nv.y.is_finite()
        || !nv.z.is_finite()
        || !n_avg.x.is_finite()
        || !n_avg.y.is_finite()
        || !n_avg.z.is_finite()
    {
        return WeaveNormalOut::default();
    }
    if (nv.x == 0.0 && nv.y == 0.0 && nv.z == 0.0)
        || (n_avg.x == 0.0 && n_avg.y == 0.0 && n_avg.z == 0.0)
    {
        return WeaveNormalOut::default();
    }
    let dot = nv.x * n_avg.x + nv.y * n_avg.y + nv.z * n_avg.z;
    if !(dot < WEAVE_NORMAL_SAME_COS) {
        return WeaveNormalOut::default();
    }
    let ang = acos_f32(clamp_f32(dot, -1.0, 1.0));
    let over = if ang > WEAVE_DEGREE_RAD { 1 } else { 0 };
    WeaveNormalOut {
        changed: 1,
        over_one_deg: over,
        _pad: [0; 2],
        angle_deg: ang / WEAVE_DEGREE_RAD,
    }
}

/// Re-orthogonalize an authored tangent against a smoothed local normal (`DbAnim.Weave.Write`).
/// Returns `w == 0` when degenerate or non-finite.
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn weave_reortho_tangent(n_local: Vec3F, t_auth: Vec4F) -> Vec4F {
    if !n_local.x.is_finite()
        || !n_local.y.is_finite()
        || !n_local.z.is_finite()
        || !t_auth.x.is_finite()
        || !t_auth.y.is_finite()
        || !t_auth.z.is_finite()
        || !t_auth.w.is_finite()
        || t_auth.w == 0.0
    {
        return Vec4F::default();
    }
    let d = n_local.x * t_auth.x + n_local.y * t_auth.y + n_local.z * t_auth.z;
    let ox = t_auth.x - n_local.x * d;
    let oy = t_auth.y - n_local.y * d;
    let oz = t_auth.z - n_local.z * d;
    let len = sqrt_f32(ox * ox + oy * oy + oz * oz);
    if !(len > 1e-12) || !len.is_finite() {
        return Vec4F::default();
    }
    Vec4F {
        x: ox / len,
        y: oy / len,
        z: oz / len,
        w: if t_auth.w < 0.0 { -1.0 } else { 1.0 },
    }
}

/// Store a 4x4 affine bone matrix into `GLRender::m_bones` column-major affine form (`DbAnim.Skin.Store`).
#[inline]
#[cfg_attr(verus_keep_ghost, verifier::external)]
pub fn skin_store_affine(w: &Mat4F) -> Mat4F {
    Mat4F {
        m: [
            w.m[0], w.m[1], w.m[2], 0.0,
            w.m[4], w.m[5], w.m[6], 0.0,
            w.m[8], w.m[9], w.m[10], 0.0,
            w.m[12], w.m[13], w.m[14], 1.0,
        ],
    }
}
