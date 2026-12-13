//! Verus-verified 2D uniform spatial grid, `.wok` parser kernel, and stack-bounded
//! iterative AABB traversal for tile walkmeshes (`CNWTileSurfaceMesh`).
//!
//! Replaces O(T) linear scans in `FindTriangle` / `ComputeHeight` with a 16x16
//! uniform CSR grid over the canonical `[0, 10] x [0, 10]` tile footprint plus an
//! overflow bucket for geometry extending outside the canonical tile bounds.
//! Triangles are inserted in ascending original index order so every cell query
//! preserves exact first-hit tie-breaking semantics.

extern crate alloc;

use alloc::vec;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Grid cells per tile axis (`16 x 16 = 256` cells over `10.0m x 10.0m`, `0.625m` per cell).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRID_N: usize = 16;

/// Total cells in the 2D uniform tile grid (`GRID_N * GRID_N`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const GRID_CELLS: usize = 256;

/// Canonical NWN tile width and depth in meters.
pub const TILE_EXTENT: f32 = 10.0;

/// Maximum vertices accepted per tile walkmesh.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_VERTS: usize = 65_536;

/// Maximum triangles accepted per tile walkmesh (walkable or denied).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_TRIS: usize = 65_536;

/// Maximum AABB nodes accepted per tile walkmesh.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_AABB_NODES: usize = 131_072;

/// Fixed stack depth for iterative AABB traversal.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_AABB_STACK: usize = 128;

/// Maximum combined parsed allocation footprint for a single `.wok` resource (16 MiB).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_WOK_BYTES: usize = 16 * 1024 * 1024;

/// Maximum total CSR cell references across one tile grid.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec)]
pub const MAX_CELL_REFS: usize = 1_048_576;

/// Validated allocation sizes for a `.wok` walkmesh resource.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WokAllocPlan {
    pub verts: usize,
    pub vert_floats: usize,
    pub faces: usize,
    pub face_indices: usize,
    pub aabb_nodes: usize,
    pub total_bytes: usize,
}

/// Inclusive cell footprint of a triangle on the `GRID_N x GRID_N` tile grid.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellRect {
    pub x0: usize,
    pub y0: usize,
    pub x1: usize,
    pub y1: usize,
    pub in_grid: bool,
    pub in_overflow: bool,
}

/// Verified CSR index backing a 2D tile triangle grid.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CsrGridIndex {
    pub offsets: Vec<u32>,
    pub refs: Vec<u32>,
    pub overflow: Vec<u32>,
    pub ok: bool,
}

/// Topology of one node in a flat AABB tree (mirroring `CNWTileSurfaceMeshAABBNode`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FlatAabbTopo {
    /// Non-negative triangle index for a leaf node, or `-1` for an interior node.
    pub leaf_face: i32,
    /// Triangle list selector for a leaf node (`0` = walkable array, non-zero = denied array).
    pub leaf_list: i32,
    /// Bitmask selecting child visit order against the query direction mask.
    pub split_plane_bits: u32,
    /// Left child node index, or `-1` if absent.
    pub left: i32,
    /// Right child node index, or `-1` if absent.
    pub right: i32,
}

/// 3D vector stored as raw IEEE-754 `u32` bit patterns for Verus-checked AABB interfaces.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitsVec3 {
    pub x: u32,
    pub y: u32,
    pub z: u32,
}

impl BitsVec3 {
    #[inline]
    pub fn from_f32(v: [f32; 3]) -> Self {
        Self {
            x: v[0].to_bits(),
            y: v[1].to_bits(),
            z: v[2].to_bits(),
        }
    }

    #[inline]
    pub fn to_f32(self) -> [f32; 3] {
        [
            f32::from_bits(self.x),
            f32::from_bits(self.y),
            f32::from_bits(self.z),
        ]
    }
}

/// Outcome of a stack-bounded iterative AABB leaf collection pass.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AabbVisitResult {
    pub leaf_count: usize,
    pub visited_nodes: usize,
    pub stack_overflowed: u8,
    pub budget_exhausted: u8,
}

impl AabbVisitResult {
    /// Returns `true` iff traversal was truncated by stack overflow or visit budget exhaustion.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r <==> (self.stack_overflowed != 0 || self.budget_exhausted != 0),
    ))]
    pub fn is_truncated(&self) -> bool {
        self.stack_overflowed != 0 || self.budget_exhausted != 0
    }
}

/// Outcome of a stack-bounded one-way AABB ray traversal including truncation flags.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AabbRayResult {
    pub hits: i32,
    pub visited_nodes: usize,
    pub stack_overflowed: u8,
    pub budget_exhausted: u8,
    pub truncated: u8,
}

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExWokAllocPlan(WokAllocPlan);

    #[verifier::external_type_specification]
    pub struct ExCellRect(CellRect);

    #[verifier::external_type_specification]
    pub struct ExCsrGridIndex(CsrGridIndex);

    #[verifier::external_type_specification]
    pub struct ExFlatAabbTopo(FlatAabbTopo);

    #[verifier::external_type_specification]
    pub struct ExBitsVec3(BitsVec3);

    #[verifier::external_type_specification]
    pub struct ExAabbVisitResult(AabbVisitResult);

    #[verifier::external_type_specification]
    pub struct ExAabbRayResult(AabbRayResult);

    #[verifier::opaque]
    pub open spec fn csr_offsets_monotone(offsets: Seq<u32>) -> bool {
        forall|i: int| 0 <= i < GRID_CELLS as int ==> #[trigger] offsets[i] <= offsets[i + 1]
    }

    pub open spec fn csr_wf(offsets: Seq<u32>, total_refs: usize) -> bool {
        offsets.len() == GRID_CELLS + 1
            && offsets[0] == 0
            && (offsets[GRID_CELLS as int] as usize) == total_refs
            && csr_offsets_monotone(offsets)
    }

    pub proof fn lemma_csr_monotone(offsets: Seq<u32>, i: int, j: int)
        requires
            offsets.len() == GRID_CELLS + 1,
            0 <= i <= j <= GRID_CELLS as int,
            csr_offsets_monotone(offsets),
        ensures
            offsets[i] <= offsets[j],
        decreases j - i,
    {
        reveal(csr_offsets_monotone);
        if i < j {
            lemma_csr_monotone(offsets, i, j - 1);
        }
    }

    pub proof fn lemma_csr_buckets_disjoint(
        offsets: Seq<u32>,
        c1: int,
        c2: int,
        k1: int,
        k2: int,
    )
        requires
            offsets.len() == GRID_CELLS + 1,
            csr_offsets_monotone(offsets),
            0 <= c1 < GRID_CELLS as int,
            0 <= c2 < GRID_CELLS as int,
            c1 != c2,
            (offsets[c1] as int) <= k1 && k1 < (offsets[c1 + 1] as int),
            (offsets[c2] as int) <= k2 && k2 < (offsets[c2 + 1] as int),
        ensures
            k1 != k2,
    {
        if c1 < c2 {
            lemma_csr_monotone(offsets, c1 + 1, c2);
        } else {
            lemma_csr_monotone(offsets, c2 + 1, c1);
        }
    }

    pub open spec fn spec_sum_counts(counts: Seq<u32>, n: int) -> int
        decreases n,
    {
        if n <= 0 {
            0
        } else {
            spec_sum_counts(counts, n - 1) + (counts[n - 1] as int)
        }
    }

    pub proof fn lemma_sum_counts_monotone(counts: Seq<u32>, i: int, j: int)
        requires
            0 <= i <= j <= counts.len(),
        ensures
            spec_sum_counts(counts, i) <= spec_sum_counts(counts, j),
        decreases j - i,
    {
        if i < j {
            lemma_sum_counts_monotone(counts, i, j - 1);
        }
    }

    /// True iff `rect` is a valid in-grid cell rectangle covering 2D cell `(cx, cy)`.
    pub open spec fn spec_rect_covers(rect: CellRect, cx: int, cy: int) -> bool {
        rect.in_grid
            && rect.x0 <= rect.x1
            && rect.x1 < GRID_N
            && rect.y0 <= rect.y1
            && rect.y1 < GRID_N
            && (rect.x0 as int) <= cx && cx <= (rect.x1 as int)
            && (rect.y0 as int) <= cy && cy <= (rect.y1 as int)
    }

    /// True iff `rect` covers flat cell `cell` (`0 <= cell < GRID_CELLS`).
    #[verifier::opaque]
    pub open spec fn spec_rect_covers_cell(rect: CellRect, cell: int) -> bool {
        0 <= cell < GRID_CELLS as int
            && spec_rect_covers(rect, cell % (GRID_N as int), cell / (GRID_N as int))
    }

    proof fn lemma_rect_row_cell_equiv(rect: CellRect, cy: int, c: int)
        requires
            rect.in_grid,
            rect.x0 <= rect.x1,
            rect.x1 < GRID_N,
            rect.y0 <= cy,
            cy <= rect.y1,
            rect.y1 < GRID_N,
            0 <= c < GRID_CELLS as int,
        ensures
            (spec_rect_covers_cell(rect, c)
                && cy * (GRID_N as int) <= c && c < (cy + 1) * (GRID_N as int))
                <==> (cy * (GRID_N as int) + (rect.x0 as int) <= c
                    && c <= cy * (GRID_N as int) + (rect.x1 as int)),
    {
        reveal(spec_rect_covers_cell);
        vstd::arithmetic::div_mod::lemma_fundamental_div_mod(c, GRID_N as int);
    }

    proof fn lemma_rect_not_in_grid_false(rect: CellRect, c: int)
        requires
            !(rect.in_grid && rect.x0 <= rect.x1 && rect.x1 < GRID_N && rect.y0 <= rect.y1 && rect.y1 < GRID_N),
        ensures
            !spec_rect_covers_cell(rect, c),
    {
        reveal(spec_rect_covers_cell);
    }

    proof fn lemma_rect_y_bounds(rect: CellRect, c: int)
        requires
            spec_rect_covers_cell(rect, c),
        ensures
            (rect.y0 as int) * (GRID_N as int) <= c,
            c < ((rect.y1 as int) + 1) * (GRID_N as int),
    {
        reveal(spec_rect_covers_cell);
        vstd::arithmetic::div_mod::lemma_fundamental_div_mod(c, GRID_N as int);
    }

    /// Exact number of triangles in `tri_rects[0..n]` whose cell rectangle covers flat cell `cell`.
    pub open spec fn spec_cell_tri_count(tri_rects: Seq<CellRect>, n: int, cell: int) -> int
        decreases n,
    {
        if n <= 0 {
            0
        } else {
            spec_cell_tri_count(tri_rects, n - 1, cell)
                + (if spec_rect_covers_cell(tri_rects[n - 1], cell) { 1int } else { 0int })
        }
    }

    /// True iff `val` appears in `s[lo..hi]`.
    pub open spec fn spec_bucket_contains(s: Seq<u32>, lo: int, hi: int, val: u32) -> bool {
        exists|k: int| lo <= k < hi && s[k] == val
    }

    /// True iff every entry in `s[lo..hi]` is strictly below `bound`.
    pub open spec fn spec_bucket_lt(s: Seq<u32>, lo: int, hi: int, bound: int) -> bool {
        forall|k: int| lo <= k < hi ==> (s[k] as int) < bound
    }

    /// True iff `s[lo..hi]` is strictly ascending.
    pub open spec fn spec_strictly_ascending(s: Seq<u32>, lo: int, hi: int) -> bool {
        forall|a: int, b: int| #![trigger s[a], s[b]]
            lo <= a < b < hi ==> s[a] < s[b]
    }

    /// True iff `child` is a valid AABB node index in `0..nodes`.
    pub open spec fn spec_valid_aabb_child(child: i32, nodes: usize) -> bool {
        child >= 0 && (child as usize) < nodes
    }

    pub proof fn lemma_flat_cell_div_mod(cx: int, cy: int)
        requires
            0 <= cx < GRID_N as int,
            0 <= cy < GRID_N as int,
        ensures
            0 <= cy * (GRID_N as int) + cx < GRID_CELLS as int,
            (cy * (GRID_N as int) + cx) % (GRID_N as int) == cx,
            (cy * (GRID_N as int) + cx) / (GRID_N as int) == cy,
    {
        let cell = cy * (GRID_N as int) + cx;
        vstd::arithmetic::div_mod::lemma_fundamental_div_mod_converse(cell, GRID_N as int, cy, cx);
    }

    pub proof fn lemma_cell_tri_count_monotone(tri_rects: Seq<CellRect>, i: int, j: int, cell: int)
        requires
            0 <= i <= j <= tri_rects.len(),
        ensures
            spec_cell_tri_count(tri_rects, i, cell) <= spec_cell_tri_count(tri_rects, j, cell),
        decreases j - i,
    {
        if i < j {
            lemma_cell_tri_count_monotone(tri_rects, i, j - 1, cell);
        }
    }

    proof fn lemma_seq_push_bucket_contains(s: Seq<u32>, x: u32, val: u32)
        ensures
            spec_bucket_contains(s.push(x), 0, s.push(x).len() as int, val)
                <==> (spec_bucket_contains(s, 0, s.len() as int, val) || val == x),
    {
        if spec_bucket_contains(s.push(x), 0, s.push(x).len() as int, val) {
            let k = choose|k: int| 0 <= k < s.push(x).len() as int && s.push(x)[k] == val;
            if k < s.len() as int {
                assert(s[k] == val);
            } else {
                assert(val == x);
            }
        }
        if spec_bucket_contains(s, 0, s.len() as int, val) {
            let k = choose|k: int| 0 <= k < s.len() as int && s[k] == val;
            assert(s.push(x)[k] == val);
        }
        if val == x {
            assert(s.push(x)[s.len() as int] == x);
        }
    }
}

/// Clamp an integer cell coordinate into `0..GRID_N`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        r < GRID_N,
        c <= 0 ==> r == 0,
        c >= GRID_N as i32 ==> r == GRID_N - 1,
        0 <= c && c < GRID_N as i32 ==> r == c as usize,
))]
#[inline]
pub fn clamp_cell(c: i32) -> usize {
    if c <= 0 {
        0
    } else if c >= GRID_N as i32 {
        GRID_N - 1
    } else {
        c as usize
    }
}

/// Map a validated 2D cell coordinate `(cx, cy)` to its flat index `cy * GRID_N + cx`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        cx < GRID_N,
        cy < GRID_N,
    ensures
        r == cy * GRID_N + cx,
        r < GRID_CELLS,
))]
#[inline]
pub fn cell_flat_index(cx: usize, cy: usize) -> usize {
    cy * GRID_N + cx
}

/// Validate that all three vertex indices of a triangle lie within `0..num_verts`
/// and that flat `x, y, z` float indexing (`v * 3 + 2`) is strictly in bounds and overflow-free.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        num_verts <= MAX_VERTS,
    ensures
        r <==> (
            v0 >= 0 && v1 >= 0 && v2 >= 0
            && (v0 as usize) < num_verts
            && (v1 as usize) < num_verts
            && (v2 as usize) < num_verts
        ),
        r ==> (
            (v0 as usize) * 3 + 2 < num_verts * 3
            && (v1 as usize) * 3 + 2 < num_verts * 3
            && (v2 as usize) * 3 + 2 < num_verts * 3
            && num_verts * 3 <= MAX_VERTS * 3
        ),
))]
#[inline]
pub fn validate_tri_indices(v0: i32, v1: i32, v2: i32, num_verts: usize) -> bool {
    if v0 < 0 || v1 < 0 || v2 < 0 {
        return false;
    }
    let u0 = v0 as usize;
    let u1 = v1 as usize;
    let u2 = v2 as usize;
    u0 < num_verts && u1 < num_verts && u2 < num_verts
}

/// Validate `.wok` vertex, face, and AABB node counts and compute overflow-free allocation sizes.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        match r {
            Some(p) =>
                num_verts >= 0 && num_faces >= 0 && num_aabb >= 0
                && p.verts == num_verts as usize
                && p.verts <= MAX_VERTS
                && p.vert_floats == p.verts * 3
                && p.faces == num_faces as usize
                && p.faces <= MAX_TRIS
                && p.face_indices == p.faces * 3
                && p.aabb_nodes == num_aabb as usize
                && p.aabb_nodes <= MAX_AABB_NODES
                && p.total_bytes
                    == p.vert_floats * 4
                        + p.face_indices * 4
                        + p.faces * 4
                        + p.aabb_nodes * 56
                && p.total_bytes <= MAX_WOK_BYTES,
            None =>
                num_verts < 0
                || num_faces < 0
                || num_aabb < 0
                || (num_verts as int) > MAX_VERTS as int
                || (num_faces as int) > MAX_TRIS as int
                || (num_aabb as int) > MAX_AABB_NODES as int
                || (num_verts as int) * 12 + (num_faces as int) * 16 + (num_aabb as int) * 56
                    > MAX_WOK_BYTES as int,
        },
))]
pub fn validate_wok_counts(num_verts: i32, num_faces: i32, num_aabb: i32) -> Option<WokAllocPlan> {
    if num_verts < 0 || num_faces < 0 || num_aabb < 0 {
        return None;
    }
    let verts = num_verts as usize;
    let faces = num_faces as usize;
    let aabb_nodes = num_aabb as usize;
    if verts > MAX_VERTS || faces > MAX_TRIS || aabb_nodes > MAX_AABB_NODES {
        return None;
    }
    let vert_floats = verts * 3;
    let face_indices = faces * 3;
    let total_bytes = vert_floats * 4 + face_indices * 4 + faces * 4 + aabb_nodes * 56;
    if total_bytes > MAX_WOK_BYTES {
        return None;
    }
    Some(WokAllocPlan {
        verts,
        vert_floats,
        faces,
        face_indices,
        aabb_nodes,
        total_bytes,
    })
}

/// Compute exclusive CSR prefix-sum offsets from per-cell counts, proving monotonicity,
/// exact prefix sums, and bounded total reference count.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        counts.len() == GRID_CELLS,
        old(out_offsets).len() == GRID_CELLS + 1,
    ensures
        final(out_offsets).len() == GRID_CELLS + 1,
        match r {
            Some(total) =>
                total <= MAX_CELL_REFS
                && (total as int) == spec_sum_counts(counts@, GRID_CELLS as int)
                && csr_wf(final(out_offsets)@, total)
                && (forall|k: int| 0 <= k <= GRID_CELLS as int
                    ==> (final(out_offsets)[k] as int) == spec_sum_counts(counts@, k)),
            None => spec_sum_counts(counts@, GRID_CELLS as int) > MAX_CELL_REFS as int,
        },
))]
pub fn build_csr_offsets(counts: &[u32], out_offsets: &mut [u32]) -> Option<usize> {
    out_offsets[0] = 0;
    let mut acc: usize = 0;
    let mut i: usize = 0;
    while i < GRID_CELLS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                i <= GRID_CELLS,
                counts.len() == GRID_CELLS,
                out_offsets.len() == GRID_CELLS + 1,
                acc <= MAX_CELL_REFS,
                (acc as int) == spec_sum_counts(counts@, i as int),
                out_offsets[0] == 0,
                (out_offsets[i as int] as usize) == acc,
                forall|k: int| 0 <= k <= i as int
                    ==> (out_offsets[k] as int) == spec_sum_counts(counts@, k),
                forall|k: int| 0 <= k < i as int ==> #[trigger] out_offsets[k] <= out_offsets[k + 1],
            ]);
            verus_builtin::decreases(GRID_CELLS - i);
        });
        let c = counts[i] as usize;
        if c > MAX_CELL_REFS - acc {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(spec_sum_counts(counts@, (i + 1) as int) == (acc as int) + (c as int));
                lemma_sum_counts_monotone(counts@, (i + 1) as int, GRID_CELLS as int);
            }
            return None;
        }
        acc = acc + c;
        out_offsets[i + 1] = acc as u32;
        i = i + 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(csr_offsets_monotone);
    }
    Some(acc)
}

/// Resolve the `[start, end)` slice bounds into `refs` for cell `(cx, cy)`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        csr_wf(offsets@, total_refs),
        cx < GRID_N,
        cy < GRID_N,
    ensures
        r.0 == offsets@[(cy * GRID_N + cx) as int] as usize,
        r.1 == offsets@[(cy * GRID_N + cx + 1) as int] as usize,
        r.0 <= r.1,
        r.1 <= total_refs,
))]
#[inline]
pub fn csr_cell_range(offsets: &[u32], total_refs: usize, cx: usize, cy: usize) -> (usize, usize) {
    let _ = total_refs;
    let cell = cell_flat_index(cx, cy);
    let start = offsets[cell] as usize;
    let end = offsets[cell + 1] as usize;
    #[cfg(verus_keep_ghost)]
    proof! {
        lemma_csr_monotone(offsets@, cell as int, (cell + 1) as int);
        lemma_csr_monotone(offsets@, (cell + 1) as int, GRID_CELLS as int);
    }
    (start, end)
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(ok =>
    requires
        old(counts).len() == GRID_CELLS,
        *old(total_cells) <= MAX_CELL_REFS,
        forall|c: int| 0 <= c < GRID_CELLS as int ==> (old(counts)[c] as usize) <= *old(total_cells),
    ensures
        final(counts).len() == GRID_CELLS,
        *final(total_cells) <= MAX_CELL_REFS,
        forall|c: int| 0 <= c < GRID_CELLS as int ==> (final(counts)[c] as usize) <= *final(total_cells),
        ok ==> forall|c: int| 0 <= c < GRID_CELLS as int ==> (
            (final(counts)[c] as int) == (old(counts)[c] as int)
                + (if spec_rect_covers_cell(rect, c) { 1int } else { 0int })
        ),
))]
fn csr_count_one_rect(rect: CellRect, counts: &mut Vec<u32>, total_cells: &mut usize) -> bool {
    #[cfg(verus_keep_ghost)]
    proof! {
        reveal(spec_rect_covers_cell);
    }
    if rect.in_grid && rect.x0 <= rect.x1 && rect.x1 < GRID_N && rect.y0 <= rect.y1 && rect.y1 < GRID_N {
        let mut cy = rect.y0;
        while cy <= rect.y1 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    rect.in_grid,
                    rect.y0 <= cy,
                    cy <= rect.y1 + 1,
                    rect.y1 < GRID_N,
                    rect.x0 <= rect.x1,
                    rect.x1 < GRID_N,
                    old(counts).len() == GRID_CELLS,
                    counts.len() == GRID_CELLS,
                    *total_cells <= MAX_CELL_REFS,
                    forall|c: int| 0 <= c < GRID_CELLS as int ==> (counts[c] as usize) <= *total_cells,
                    forall|c: int| 0 <= c < GRID_CELLS as int ==> (
                        (counts[c] as int) == (old(counts)@[c] as int)
                            + (if spec_rect_covers_cell(rect, c) && (c / (GRID_N as int)) < cy as int { 1int } else { 0int })
                    ),
                ]);
                verus_builtin::decreases(rect.y1 + 1 - cy);
            });
            let mut cx = rect.x0;
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(spec_rect_covers_cell);
                assert forall|c: int| 0 <= c < GRID_CELLS as int implies (
                    (counts[c] as int) == (old(counts)@[c] as int)
                        + (if spec_rect_covers_cell(rect, c)
                            && ((c / (GRID_N as int)) < cy as int
                                || ((c / (GRID_N as int)) == cy as int && (c % (GRID_N as int)) < cx as int))
                        { 1int } else { 0int })
                ) by {
                    if spec_rect_covers_cell(rect, c) {
                        assert((c % (GRID_N as int)) >= (rect.x0 as int));
                    }
                }
            }
            while cx <= rect.x1 {
                #[cfg(verus_keep_ghost)]
                verus_builtin_macros::verus_proof_expr!({
                    verus_builtin::invariant([
                        rect.in_grid,
                        rect.y0 <= cy,
                        cy <= rect.y1,
                        rect.y1 < GRID_N,
                        rect.x0 <= cx,
                        cx <= rect.x1 + 1,
                        rect.x1 < GRID_N,
                        old(counts).len() == GRID_CELLS,
                        counts.len() == GRID_CELLS,
                        *total_cells <= MAX_CELL_REFS,
                        forall|c: int| 0 <= c < GRID_CELLS as int ==> (counts[c] as usize) <= *total_cells,
                        forall|c: int| 0 <= c < GRID_CELLS as int ==> (
                            (counts[c] as int) == (old(counts)@[c] as int)
                                + (if spec_rect_covers_cell(rect, c)
                                    && ((c / (GRID_N as int)) < cy as int
                                        || ((c / (GRID_N as int)) == cy as int && (c % (GRID_N as int)) < cx as int))
                                { 1int } else { 0int })
                        ),
                    ]);
                    verus_builtin::decreases(rect.x1 + 1 - cx);
                });
                if *total_cells >= MAX_CELL_REFS {
                    return false;
                }
                let cell = cell_flat_index(cx, cy);
                #[cfg(verus_keep_ghost)]
                proof! {
                    lemma_flat_cell_div_mod(cx as int, cy as int);
                }
                let prev_cnt = counts[cell];
                counts[cell] = prev_cnt + 1;
                *total_cells = *total_cells + 1;
                #[cfg(verus_keep_ghost)]
                proof! {
                    reveal(spec_rect_covers_cell);
                    assert forall|c: int| 0 <= c < GRID_CELLS as int implies (
                        (counts[c] as int) == (old(counts)@[c] as int)
                            + (if spec_rect_covers_cell(rect, c)
                                && ((c / (GRID_N as int)) < cy as int
                                    || ((c / (GRID_N as int)) == cy as int && (c % (GRID_N as int)) < (cx + 1) as int))
                            { 1int } else { 0int })
                    ) by {
                        vstd::arithmetic::div_mod::lemma_fundamental_div_mod(c, GRID_N as int);
                    }
                }
                cx = cx + 1;
            }
            #[cfg(verus_keep_ghost)]
            proof! {
                reveal(spec_rect_covers_cell);
                assert forall|c: int| 0 <= c < GRID_CELLS as int implies (
                    (counts[c] as int) == (old(counts)@[c] as int)
                        + (if spec_rect_covers_cell(rect, c) && (c / (GRID_N as int)) < (cy + 1) as int { 1int } else { 0int })
                ) by {
                    if spec_rect_covers_cell(rect, c) {
                        assert((c % (GRID_N as int)) <= (rect.x1 as int));
                        assert((c % (GRID_N as int)) < (cx as int));
                    }
                }
            }
            cy = cy + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            reveal(spec_rect_covers_cell);
        }
    }
    true
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tri_rects.len() <= MAX_TRIS,
    ensures
        match r {
            Some(counts) =>
                counts.len() == GRID_CELLS
                && (forall|c: int| 0 <= c < GRID_CELLS as int ==>
                    (counts[c] as int) == spec_cell_tri_count(tri_rects@, tri_rects.len() as int, c)),
            None => true,
        },
))]
fn csr_count_cells(tri_rects: &[CellRect]) -> Option<Vec<u32>> {
    let n = tri_rects.len();
    let mut counts: Vec<u32> = vec![0u32; GRID_CELLS];
    let mut total_cells: usize = 0;
    let mut t: usize = 0;
    while t < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t <= n,
                n == tri_rects.len(),
                n <= MAX_TRIS,
                counts.len() == GRID_CELLS,
                total_cells <= MAX_CELL_REFS,
                forall|c: int| 0 <= c < GRID_CELLS as int ==> (counts[c] as usize) <= total_cells,
                forall|c: int| 0 <= c < GRID_CELLS as int ==>
                    (counts[c] as int) == spec_cell_tri_count(tri_rects@, t as int, c),
            ]);
            verus_builtin::decreases(n - t);
        });
        if !csr_count_one_rect(tri_rects[t], &mut counts, &mut total_cells) {
            return None;
        }
        t = t + 1;
    }
    Some(counts)
}

#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        t2 < n,
        n <= MAX_TRIS,
        total_refs <= MAX_CELL_REFS,
        rect.in_grid,
        rect.x0 <= rect.x1,
        rect.x1 < GRID_N,
        rect.y0 <= cy,
        cy <= rect.y1,
        rect.y1 < GRID_N,
        csr_wf(offsets@, total_refs),
        old(cursors).len() == GRID_CELLS,
        old(refs).len() == total_refs,
        forall|k: int| #![trigger old(cursors)@[k]] 0 <= k < GRID_CELLS as int ==> (
            offsets@[k] <= old(cursors)@[k] && old(cursors)@[k] <= offsets@[k + 1]
        ),
        forall|k: int| #![trigger old(cursors)@[k]] 0 <= k < GRID_CELLS as int
            && (cy as int) * (GRID_N as int) + (rect.x0 as int) <= k
            && k <= (cy as int) * (GRID_N as int) + (rect.x1 as int)
            ==> old(cursors)@[k] < offsets@[k + 1],
        forall|k: int| 0 <= k < old(refs).len() as int ==> (old(refs)@[k] as usize) < n,
    ensures
        final(cursors).len() == GRID_CELLS,
        final(refs).len() == total_refs,
        forall|k: int| #![trigger final(cursors)@[k]] 0 <= k < GRID_CELLS as int ==> (
            offsets@[k] <= final(cursors)@[k] && final(cursors)@[k] <= offsets@[k + 1]
        ),
        forall|c: int| #![trigger final(cursors)@[c]] #![trigger old(cursors)@[c]]
            0 <= c < GRID_CELLS as int ==> (
                (final(cursors)@[c] as int) == (old(cursors)@[c] as int)
                    + (if (cy as int) * (GRID_N as int) + (rect.x0 as int) <= c
                        && c <= (cy as int) * (GRID_N as int) + (rect.x1 as int)
                    { 1int } else { 0int })
            ),
        forall|c: int| #![trigger old(cursors)@[c]] #![trigger final(cursors)@[c]]
            0 <= c < GRID_CELLS as int
                && (cy as int) * (GRID_N as int) + (rect.x0 as int) <= c
                && c <= (cy as int) * (GRID_N as int) + (rect.x1 as int)
            ==> final(refs)@[old(cursors)@[c] as int] == t2 as u32,
        forall|c: int, k: int| #![trigger final(refs)@[k], old(cursors)@[c]]
            0 <= c < GRID_CELLS as int
                && (offsets@[c] as int) <= k && k < (old(cursors)@[c] as int)
            ==> final(refs)@[k] == old(refs)@[k],
        forall|k: int| 0 <= k < final(refs).len() as int ==> (final(refs)@[k] as usize) < n,
))]
fn csr_scatter_one_row(
    t2: usize,
    n: usize,
    total_refs: usize,
    rect: CellRect,
    cy: usize,
    offsets: &[u32],
    cursors: &mut Vec<u32>,
    refs: &mut Vec<u32>,
) {
    let _ = (n, total_refs);
    let mut cx = rect.x0;
    while cx <= rect.x1 {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                rect.in_grid,
                rect.y0 <= cy,
                cy <= rect.y1,
                rect.y1 < GRID_N,
                rect.x0 <= cx,
                cx <= rect.x1 + 1,
                rect.x1 < GRID_N,
                t2 < n,
                n <= MAX_TRIS,
                total_refs <= MAX_CELL_REFS,
                old(cursors).len() == GRID_CELLS,
                old(refs).len() == total_refs,
                cursors.len() == GRID_CELLS,
                refs.len() == total_refs,
                csr_wf(offsets@, total_refs),
                forall|k: int| #![trigger old(cursors)@[k]] 0 <= k < GRID_CELLS as int ==> (
                    offsets@[k] <= old(cursors)@[k] && old(cursors)@[k] <= offsets@[k + 1]
                ),
                forall|k: int| #![trigger old(cursors)@[k]] 0 <= k < GRID_CELLS as int
                    && (cy as int) * (GRID_N as int) + (rect.x0 as int) <= k
                    && k <= (cy as int) * (GRID_N as int) + (rect.x1 as int)
                    ==> old(cursors)@[k] < offsets@[k + 1],
                forall|k: int| #![trigger cursors@[k]] 0 <= k < GRID_CELLS as int ==> (
                    offsets@[k] <= cursors@[k] && cursors@[k] <= offsets@[k + 1]
                ),
                forall|c: int| #![trigger cursors@[c]] #![trigger old(cursors)@[c]]
                    0 <= c < GRID_CELLS as int ==> (
                        (cursors@[c] as int) == (old(cursors)@[c] as int)
                            + (if (cy as int) * (GRID_N as int) + (rect.x0 as int) <= c
                                && c < (cy as int) * (GRID_N as int) + (cx as int)
                            { 1int } else { 0int })
                    ),
                forall|c: int| #![trigger old(cursors)@[c]] #![trigger cursors@[c]]
                    0 <= c < GRID_CELLS as int
                        && (cy as int) * (GRID_N as int) + (rect.x0 as int) <= c
                        && c < (cy as int) * (GRID_N as int) + (cx as int)
                    ==> refs@[old(cursors)@[c] as int] == t2 as u32,
                forall|c: int, k: int| #![trigger refs@[k], old(cursors)@[c]]
                    0 <= c < GRID_CELLS as int
                        && (offsets@[c] as int) <= k && k < (old(cursors)@[c] as int)
                    ==> refs@[k] == old(refs)@[k],
                forall|k: int| 0 <= k < refs.len() as int ==> (refs@[k] as usize) < n,
            ]);
            verus_builtin::decreases(rect.x1 + 1 - cx);
        });
        let cell = cell_flat_index(cx, cy);
        let cur = cursors[cell];
        let limit = offsets[cell + 1];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(cur == old(cursors)@[cell as int]);
            assert(cur < limit);
            lemma_csr_monotone(offsets@, (cell + 1) as int, GRID_CELLS as int);
        }
        if cur < limit {
            let pos = cur as usize;
            refs[pos] = t2 as u32;
            cursors[cell] = cur + 1;
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|c: int, k: int| #![trigger refs@[k], old(cursors)@[c]]
                    0 <= c < GRID_CELLS as int
                        && (offsets@[c] as int) <= k && k < (old(cursors)@[c] as int)
                    implies refs@[k] == old(refs)@[k]
                by {
                    if c != cell as int {
                        lemma_csr_buckets_disjoint(offsets@, c, cell as int, k, pos as int);
                    }
                    assert(k != pos as int);
                }
                assert forall|c: int| #![trigger old(cursors)@[c]] #![trigger cursors@[c]]
                    0 <= c < GRID_CELLS as int
                        && (cy as int) * (GRID_N as int) + (rect.x0 as int) <= c
                        && c < (cy as int) * (GRID_N as int) + ((cx + 1) as int)
                    implies refs@[old(cursors)@[c] as int] == t2 as u32
                by {
                    if c == cell as int {
                        assert(old(cursors)@[c] as int == pos as int);
                    } else {
                        lemma_csr_buckets_disjoint(
                            offsets@,
                            c,
                            cell as int,
                            old(cursors)@[c] as int,
                            pos as int,
                        );
                        assert(old(cursors)@[c] as int != pos as int);
                    }
                }
            }
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(false);
            }
        }
        cx = cx + 1;
    }
}

#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(
    requires
        t2 < n,
        n <= MAX_TRIS,
        total_refs <= MAX_CELL_REFS,
        csr_wf(offsets@, total_refs),
        old(cursors).len() == GRID_CELLS,
        old(refs).len() == total_refs,
        forall|k: int| #![trigger old(cursors)@[k]] 0 <= k < GRID_CELLS as int ==> (
            offsets@[k] <= old(cursors)@[k] && old(cursors)@[k] <= offsets@[k + 1]
        ),
        forall|k: int| #![trigger old(cursors)@[k]] 0 <= k < GRID_CELLS as int && spec_rect_covers_cell(rect, k) ==> (
            old(cursors)@[k] < offsets@[k + 1]
        ),
        forall|k: int| 0 <= k < old(refs).len() as int ==> (old(refs)@[k] as usize) < n,
    ensures
        final(cursors).len() == GRID_CELLS,
        final(refs).len() == total_refs,
        forall|k: int| #![trigger final(cursors)@[k]] 0 <= k < GRID_CELLS as int ==> (
            offsets@[k] <= final(cursors)@[k] && final(cursors)@[k] <= offsets@[k + 1]
        ),
        forall|k: int| #![trigger final(cursors)@[k]] #![trigger old(cursors)@[k]]
            0 <= k < GRID_CELLS as int ==> (
                (final(cursors)@[k] as int) == (old(cursors)@[k] as int)
                    + (if spec_rect_covers_cell(rect, k) { 1int } else { 0int })
            ),
        forall|k: int| #![trigger old(cursors)@[k]] #![trigger final(cursors)@[k]]
            0 <= k < GRID_CELLS as int && spec_rect_covers_cell(rect, k) ==> (
                final(refs)@[old(cursors)@[k] as int] == t2 as u32
            ),
        forall|c: int, k: int| #![trigger final(refs)@[k], old(cursors)@[c]]
            0 <= c < GRID_CELLS as int
                && (offsets@[c] as int) <= k && k < (old(cursors)@[c] as int)
            ==> final(refs)@[k] == old(refs)@[k],
        forall|c: int, val: u32|
            #![trigger spec_bucket_contains(old(refs)@, offsets@[c] as int, old(cursors)@[c] as int, val)]
            0 <= c < GRID_CELLS as int
                && spec_bucket_contains(old(refs)@, offsets@[c] as int, old(cursors)@[c] as int, val)
            ==> spec_bucket_contains(final(refs)@, offsets@[c] as int, final(cursors)@[c] as int, val),
        forall|c: int|
            #![trigger final(cursors)@[c]] #![trigger old(cursors)@[c]]
            0 <= c < GRID_CELLS as int
                && spec_strictly_ascending(old(refs)@, offsets@[c] as int, old(cursors)@[c] as int)
                && spec_bucket_lt(old(refs)@, offsets@[c] as int, old(cursors)@[c] as int, t2 as int)
            ==> spec_strictly_ascending(final(refs)@, offsets@[c] as int, final(cursors)@[c] as int),
        forall|k: int| 0 <= k < final(refs).len() as int ==> (final(refs)@[k] as usize) < n,
))]
fn csr_scatter_one_rect(
    t2: usize,
    n: usize,
    total_refs: usize,
    rect: CellRect,
    offsets: &[u32],
    cursors: &mut Vec<u32>,
    refs: &mut Vec<u32>,
) {
    if rect.in_grid && rect.x0 <= rect.x1 && rect.x1 < GRID_N && rect.y0 <= rect.y1 && rect.y1 < GRID_N {
        let mut cy = rect.y0;
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|c: int| #![trigger cursors@[c]] #![trigger old(cursors)@[c]]
                0 <= c < GRID_CELLS as int implies (
                    (cursors@[c] as int) == (old(cursors)@[c] as int)
                        + (if spec_rect_covers_cell(rect, c) && c < (cy as int) * (GRID_N as int) { 1int } else { 0int })
                ) by {
                if spec_rect_covers_cell(rect, c) {
                    lemma_rect_y_bounds(rect, c);
                }
            }
        }
        while cy <= rect.y1 {
            #[cfg(verus_keep_ghost)]
            verus_builtin_macros::verus_proof_expr!({
                verus_builtin::invariant([
                    rect.in_grid,
                    rect.y0 <= cy,
                    cy <= rect.y1 + 1,
                    rect.y1 < GRID_N,
                    rect.x0 <= rect.x1,
                    rect.x1 < GRID_N,
                    t2 < n,
                    n <= MAX_TRIS,
                    total_refs <= MAX_CELL_REFS,
                    old(cursors).len() == GRID_CELLS,
                    old(refs).len() == total_refs,
                    cursors.len() == GRID_CELLS,
                    refs.len() == total_refs,
                    csr_wf(offsets@, total_refs),
                    forall|k: int| #![trigger old(cursors)@[k]] 0 <= k < GRID_CELLS as int ==> (
                        offsets@[k] <= old(cursors)@[k] && old(cursors)@[k] <= offsets@[k + 1]
                    ),
                    forall|k: int| #![trigger old(cursors)@[k]] 0 <= k < GRID_CELLS as int && spec_rect_covers_cell(rect, k) ==> (
                        old(cursors)@[k] < offsets@[k + 1]
                    ),
                    forall|k: int| #![trigger cursors@[k]] 0 <= k < GRID_CELLS as int ==> (
                        offsets@[k] <= cursors@[k] && cursors@[k] <= offsets@[k + 1]
                    ),
                    forall|c: int| #![trigger cursors@[c]] #![trigger old(cursors)@[c]]
                        0 <= c < GRID_CELLS as int ==> (
                            (cursors@[c] as int) == (old(cursors)@[c] as int)
                                + (if spec_rect_covers_cell(rect, c) && c < (cy as int) * (GRID_N as int) { 1int } else { 0int })
                        ),
                    forall|c: int| #![trigger old(cursors)@[c]] #![trigger cursors@[c]]
                        0 <= c < GRID_CELLS as int
                            && spec_rect_covers_cell(rect, c)
                            && c < (cy as int) * (GRID_N as int)
                        ==> refs@[old(cursors)@[c] as int] == t2 as u32,
                    forall|c: int, k: int| #![trigger refs@[k], old(cursors)@[c]]
                        0 <= c < GRID_CELLS as int
                            && (offsets@[c] as int) <= k && k < (old(cursors)@[c] as int)
                        ==> refs@[k] == old(refs)@[k],
                    forall|k: int| 0 <= k < refs.len() as int ==> (refs@[k] as usize) < n,
                ]);
                verus_builtin::decreases(rect.y1 + 1 - cy);
            });
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|k: int| #![trigger cursors@[k]] 0 <= k < GRID_CELLS as int
                    && (cy as int) * (GRID_N as int) + (rect.x0 as int) <= k
                    && k <= (cy as int) * (GRID_N as int) + (rect.x1 as int)
                    implies cursors@[k] < offsets@[k + 1]
                by {
                    lemma_rect_row_cell_equiv(rect, cy as int, k);
                    assert(cursors@[k] == old(cursors)@[k]);
                }
            }
            csr_scatter_one_row(t2, n, total_refs, rect, cy, offsets, cursors, refs);
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|c: int| #![trigger cursors@[c]] #![trigger old(cursors)@[c]]
                    0 <= c < GRID_CELLS as int implies (
                        (cursors@[c] as int) == (old(cursors)@[c] as int)
                            + (if spec_rect_covers_cell(rect, c) && c < ((cy + 1) as int) * (GRID_N as int) { 1int } else { 0int })
                    ) by {
                    lemma_rect_row_cell_equiv(rect, cy as int, c);
                }
                assert forall|c: int| #![trigger old(cursors)@[c]] #![trigger cursors@[c]]
                    0 <= c < GRID_CELLS as int
                        && spec_rect_covers_cell(rect, c)
                        && c < ((cy + 1) as int) * (GRID_N as int)
                    implies refs@[old(cursors)@[c] as int] == t2 as u32
                by {
                    lemma_rect_row_cell_equiv(rect, cy as int, c);
                    let _ = cursors@[c];
                    if c < (cy as int) * (GRID_N as int) {
                        assert((old(cursors)@[c] as int) < (cursors@[c] as int));
                    }
                }
                assert forall|c: int, k: int| #![trigger refs@[k], old(cursors)@[c]]
                    0 <= c < GRID_CELLS as int
                        && (offsets@[c] as int) <= k && k < (old(cursors)@[c] as int)
                    implies refs@[k] == old(refs)@[k]
                by {
                    let _ = cursors@[c];
                }
            }
            cy = cy + 1;
        }
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|c: int| #![trigger cursors@[c]] #![trigger old(cursors)@[c]]
                0 <= c < GRID_CELLS as int implies (
                    (cursors@[c] as int) == (old(cursors)@[c] as int)
                        + (if spec_rect_covers_cell(rect, c) { 1int } else { 0int })
                ) by {
                if spec_rect_covers_cell(rect, c) {
                    lemma_rect_y_bounds(rect, c);
                }
            }
            assert forall|c: int| #![trigger old(cursors)@[c]] #![trigger cursors@[c]]
                0 <= c < GRID_CELLS as int && spec_rect_covers_cell(rect, c)
                implies refs@[old(cursors)@[c] as int] == t2 as u32
            by {
                lemma_rect_y_bounds(rect, c);
            }
        }
    } else {
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|c: int| #![trigger cursors@[c]] #![trigger old(cursors)@[c]]
                0 <= c < GRID_CELLS as int implies !spec_rect_covers_cell(rect, c) by {
                lemma_rect_not_in_grid_false(rect, c);
            }
        }
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|c: int, val: u32|
            #![trigger spec_bucket_contains(old(refs)@, offsets@[c] as int, old(cursors)@[c] as int, val)]
            0 <= c < GRID_CELLS as int
                && spec_bucket_contains(old(refs)@, offsets@[c] as int, old(cursors)@[c] as int, val)
            implies spec_bucket_contains(refs@, offsets@[c] as int, cursors@[c] as int, val)
        by {
            let k = choose|k: int|
                (offsets@[c] as int) <= k && k < (old(cursors)@[c] as int) && old(refs)@[k] == val;
            assert(refs@[k] == old(refs)@[k]);
            assert((old(cursors)@[c] as int) <= (cursors@[c] as int));
            assert((offsets@[c] as int) <= k && k < (cursors@[c] as int) && refs@[k] == val);
        }
        assert forall|c: int|
            #![trigger cursors@[c]] #![trigger old(cursors)@[c]]
            0 <= c < GRID_CELLS as int
                && spec_strictly_ascending(old(refs)@, offsets@[c] as int, old(cursors)@[c] as int)
                && spec_bucket_lt(old(refs)@, offsets@[c] as int, old(cursors)@[c] as int, t2 as int)
            implies spec_strictly_ascending(refs@, offsets@[c] as int, cursors@[c] as int)
        by {
            assert forall|a: int, b: int| #![trigger refs@[a], refs@[b]]
                (offsets@[c] as int) <= a && a < b && b < (cursors@[c] as int)
                implies refs@[a] < refs@[b]
            by {
                assert((cursors@[c] as int) <= (old(cursors)@[c] as int) + 1);
                assert(a < old(cursors)@[c] as int);
                assert(refs@[a] == old(refs)@[a]);
                if b < (old(cursors)@[c] as int) {
                    assert(refs@[b] == old(refs)@[b]);
                } else {
                    assert(spec_rect_covers_cell(rect, c));
                    assert(b == old(cursors)@[c] as int);
                    assert(refs@[b] == t2 as u32);
                }
            }
        }
    }
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        offsets.len() == GRID_CELLS + 1,
    ensures
        r.len() == GRID_CELLS,
        forall|k: int| 0 <= k < GRID_CELLS as int ==> r[k] == offsets[k],
))]
fn copy_offsets_to_cursors(offsets: &[u32]) -> Vec<u32> {
    let mut cursors: Vec<u32> = vec![0u32; GRID_CELLS];
    let mut c_init: usize = 0;
    while c_init < GRID_CELLS {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                c_init <= GRID_CELLS,
                cursors.len() == GRID_CELLS,
                offsets.len() == GRID_CELLS + 1,
                forall|k: int| 0 <= k < c_init as int ==> cursors[k] == offsets[k],
            ]);
            verus_builtin::decreases(GRID_CELLS - c_init);
        });
        cursors[c_init] = offsets[c_init];
        c_init = c_init + 1;
    }
    cursors
}

#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tri_rects.len() <= MAX_TRIS,
    ensures
        forall|k: int| 0 <= k < r.len() as int ==> (r@[k] as usize) < tri_rects.len(),
        forall|k: int| 0 <= k < r.len() as int ==> tri_rects@[r@[k] as int].in_overflow,
        forall|t: int| 0 <= t && t < tri_rects.len() as int ==> (
            tri_rects@[t].in_overflow <==> spec_bucket_contains(r@, 0, r.len() as int, t as u32)
        ),
        spec_strictly_ascending(r@, 0, r.len() as int),
))]
fn collect_overflow_tris(tri_rects: &[CellRect]) -> Vec<u32> {
    let n = tri_rects.len();
    let mut overflow: Vec<u32> = Vec::new();
    let mut t: usize = 0;
    while t < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t <= n,
                n == tri_rects.len(),
                n <= MAX_TRIS,
                forall|k: int| 0 <= k < overflow.len() as int ==> (
                    (overflow@[k] as int) < t as int
                    && tri_rects@[overflow@[k] as int].in_overflow
                ),
                forall|i: int| 0 <= i && i < t as int ==> (
                    tri_rects@[i].in_overflow <==> spec_bucket_contains(overflow@, 0, overflow.len() as int, i as u32)
                ),
                spec_strictly_ascending(overflow@, 0, overflow.len() as int),
            ]);
            verus_builtin::decreases(n - t);
        });
        if tri_rects[t].in_overflow {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert forall|i: int| 0 <= i && i < (t + 1) as int implies (
                    tri_rects@[i].in_overflow
                        <==> spec_bucket_contains(overflow@.push(t as u32), 0, (overflow.len() + 1) as int, i as u32)
                ) by {
                    lemma_seq_push_bucket_contains(overflow@, t as u32, i as u32);
                }
            }
            overflow.push(t as u32);
        } else {
            #[cfg(verus_keep_ghost)]
            proof! {
                assert(!spec_bucket_contains(overflow@, 0, overflow.len() as int, t as u32));
            }
        }
        t = t + 1;
    }
    overflow
}

#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verifier::rlimit(40))]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        0 < tri_rects.len(),
        tri_rects.len() <= MAX_TRIS,
        total_refs <= MAX_CELL_REFS,
        csr_wf(offsets@, total_refs),
        forall|c: int| #![trigger spec_cell_tri_count(tri_rects@, tri_rects.len() as int, c)]
            0 <= c < GRID_CELLS as int ==>
                (offsets@[c + 1] as int) - (offsets@[c] as int)
                    == spec_cell_tri_count(tri_rects@, tri_rects.len() as int, c),
    ensures
        r.len() == total_refs,
        forall|k: int| 0 <= k < r.len() as int ==> (r@[k] as usize) < tri_rects.len(),
        forall|c: int, k: int| #![trigger r@[k], offsets@[c]]
            0 <= c < GRID_CELLS as int && (offsets@[c] as int) <= k && k < (offsets@[c + 1] as int) ==> (
                (r@[k] as usize) < tri_rects.len()
                && spec_rect_covers_cell(tri_rects@[r@[k] as int], c)
            ),
        forall|c: int, t: int| #![trigger spec_rect_covers_cell(tri_rects@[t], c)]
            0 <= c < GRID_CELLS as int && 0 <= t && t < tri_rects.len() as int
                && spec_rect_covers_cell(tri_rects@[t], c) ==>
                spec_bucket_contains(r@, offsets@[c] as int, offsets@[c + 1] as int, t as u32),
        forall|c: int| #![trigger offsets@[c]]
            0 <= c < GRID_CELLS as int ==>
                spec_strictly_ascending(r@, offsets@[c] as int, offsets@[c + 1] as int),
))]
fn csr_scatter_rects(
    tri_rects: &[CellRect],
    offsets: &[u32],
    total_refs: usize,
) -> Vec<u32> {
    let n = tri_rects.len();
    let mut cursors: Vec<u32> = copy_offsets_to_cursors(offsets);

    let mut refs: Vec<u32> = vec![0u32; total_refs];
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|k: int| #![trigger cursors@[k]] 0 <= k < GRID_CELLS as int implies (
            offsets@[k] <= cursors@[k] && cursors@[k] <= offsets@[k + 1]
        ) by {
            lemma_csr_monotone(offsets@, k, k + 1);
        }
    }
    let mut t2: usize = 0;
    while t2 < n {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                t2 <= n,
                n == tri_rects.len(),
                0 < n,
                n <= MAX_TRIS,
                total_refs <= MAX_CELL_REFS,
                cursors.len() == GRID_CELLS,
                refs.len() == total_refs,
                csr_wf(offsets@, total_refs),
                forall|c: int| #![trigger spec_cell_tri_count(tri_rects@, n as int, c)]
                    0 <= c < GRID_CELLS as int ==>
                        (offsets@[c + 1] as int) - (offsets@[c] as int)
                            == spec_cell_tri_count(tri_rects@, n as int, c),
                forall|k: int| #![trigger cursors@[k]] 0 <= k < GRID_CELLS as int ==> (
                    offsets@[k] <= cursors@[k] && cursors@[k] <= offsets@[k + 1]
                ),
                forall|c: int| #![trigger cursors@[c]] 0 <= c < GRID_CELLS as int ==>
                    (cursors@[c] as int) - (offsets@[c] as int)
                        == spec_cell_tri_count(tri_rects@, t2 as int, c),
                forall|k: int| 0 <= k < refs.len() as int ==> (refs@[k] as usize) < n,
                forall|c: int, k: int| #![trigger refs@[k], cursors@[c]]
                    0 <= c < GRID_CELLS as int && (offsets@[c] as int) <= k && k < (cursors@[c] as int) ==> (
                        (refs@[k] as int) < t2 as int
                        && spec_rect_covers_cell(tri_rects@[refs@[k] as int], c)
                    ),
                forall|c: int| #![trigger cursors@[c]] 0 <= c < GRID_CELLS as int ==>
                    spec_bucket_lt(refs@, offsets@[c] as int, cursors@[c] as int, t2 as int),
                forall|c: int, t: int| #![trigger spec_rect_covers_cell(tri_rects@[t], c)]
                    0 <= c < GRID_CELLS as int && 0 <= t && t < t2 as int
                        && spec_rect_covers_cell(tri_rects@[t], c) ==>
                        spec_bucket_contains(refs@, offsets@[c] as int, cursors@[c] as int, t as u32),
                forall|c: int| #![trigger cursors@[c]] 0 <= c < GRID_CELLS as int ==>
                    spec_strictly_ascending(refs@, offsets@[c] as int, cursors@[c] as int),
            ]);
            verus_builtin::decreases(n - t2);
        });
        let rect = tri_rects[t2];
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|c: int| #![trigger cursors@[c]] 0 <= c < GRID_CELLS as int && spec_rect_covers_cell(rect, c)
                implies cursors@[c] < offsets@[c + 1]
            by {
                assert(tri_rects@[(t2 + 1) as int - 1] == rect);
                assert(spec_cell_tri_count(tri_rects@, (t2 + 1) as int, c)
                    == spec_cell_tri_count(tri_rects@, t2 as int, c) + 1);
                lemma_cell_tri_count_monotone(tri_rects@, (t2 + 1) as int, n as int, c);
                assert((offsets@[c + 1] as int) - (offsets@[c] as int)
                    == spec_cell_tri_count(tri_rects@, n as int, c));
            }
        }
        csr_scatter_one_rect(t2, n, total_refs, rect, offsets, &mut cursors, &mut refs);
        #[cfg(verus_keep_ghost)]
        proof! {
            assert forall|c: int| #![trigger cursors@[c]] 0 <= c < GRID_CELLS as int implies
                (cursors@[c] as int) - (offsets@[c] as int)
                    == spec_cell_tri_count(tri_rects@, (t2 + 1) as int, c)
            by {
                assert(tri_rects@[(t2 + 1) as int - 1] == rect);
                assert(spec_cell_tri_count(tri_rects@, (t2 + 1) as int, c)
                    == spec_cell_tri_count(tri_rects@, t2 as int, c)
                        + (if spec_rect_covers_cell(rect, c) { 1int } else { 0int }));
            }
            assert forall|c: int, k: int| #![trigger refs@[k], cursors@[c]]
                0 <= c < GRID_CELLS as int && (offsets@[c] as int) <= k && k < (cursors@[c] as int)
                implies ((refs@[k] as int) < (t2 + 1) as int
                    && spec_rect_covers_cell(tri_rects@[refs@[k] as int], c))
            by {
                if spec_rect_covers_cell(rect, c) && k == (cursors@[c] as int) - 1 {
                    assert(refs@[k] == t2 as u32);
                }
            }
            assert forall|c: int| #![trigger cursors@[c]] 0 <= c < GRID_CELLS as int
                implies spec_bucket_lt(refs@, offsets@[c] as int, cursors@[c] as int, (t2 + 1) as int)
            by {
                assert forall|k: int| (offsets@[c] as int) <= k && k < (cursors@[c] as int)
                    implies (refs@[k] as int) < (t2 + 1) as int
                by {
                    let _ = cursors@[c];
                    let _ = refs@[k];
                }
            }
            assert forall|c: int, t: int| #![trigger spec_rect_covers_cell(tri_rects@[t], c)]
                0 <= c < GRID_CELLS as int && 0 <= t && t < (t2 + 1) as int
                    && spec_rect_covers_cell(tri_rects@[t], c)
                implies spec_bucket_contains(refs@, offsets@[c] as int, cursors@[c] as int, t as u32)
            by {
                let _ = cursors@[c];
                if t == t2 as int {
                    let k = (cursors@[c] as int) - 1;
                    assert((offsets@[c] as int) <= k && k < (cursors@[c] as int) && refs@[k] == t2 as u32);
                }
            }
            assert forall|c: int| #![trigger cursors@[c]] 0 <= c < GRID_CELLS as int
                implies spec_strictly_ascending(refs@, offsets@[c] as int, cursors@[c] as int)
            by {
                let _ = cursors@[c];
            }
        }
        t2 = t2 + 1;
    }
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|c: int| #![trigger offsets@[c]] #![trigger cursors@[c]]
            0 <= c < GRID_CELLS as int implies cursors@[c] == offsets@[c + 1]
        by {
            assert((cursors@[c] as int) - (offsets@[c] as int)
                == spec_cell_tri_count(tri_rects@, n as int, c));
            assert((offsets@[c + 1] as int) - (offsets@[c] as int)
                == spec_cell_tri_count(tri_rects@, n as int, c));
        }
        assert forall|c: int, k: int| #![trigger refs@[k], offsets@[c]]
            0 <= c < GRID_CELLS as int && (offsets@[c] as int) <= k && k < (offsets@[c + 1] as int)
            implies ((refs@[k] as usize) < tri_rects.len()
                && spec_rect_covers_cell(tri_rects@[refs@[k] as int], c))
        by {
            assert(cursors@[c] == offsets@[c + 1]);
        }
        assert forall|c: int, t: int| #![trigger spec_rect_covers_cell(tri_rects@[t], c)]
            0 <= c < GRID_CELLS as int && 0 <= t && t < tri_rects.len() as int
                && spec_rect_covers_cell(tri_rects@[t], c)
            implies spec_bucket_contains(refs@, offsets@[c] as int, offsets@[c + 1] as int, t as u32)
        by {
            assert(cursors@[c] == offsets@[c + 1]);
        }
        assert forall|c: int| #![trigger offsets@[c]]
            0 <= c < GRID_CELLS as int
            implies spec_strictly_ascending(refs@, offsets@[c] as int, offsets@[c + 1] as int)
        by {
            assert(cursors@[c] == offsets@[c + 1]);
        }
    }
    refs
}

/// Build a verified CSR triangle index from per-triangle cell footprints.
///
/// Every cell bucket receives triangle indices in strictly ascending order `0..tri_rects.len()`,
/// with exact per-cell count correspondence, per-cell soundness & completeness, and exact
/// overflow bucket completeness.
#[cfg_attr(verus_keep_ghost, verifier::spinoff_prover)]
#[cfg_attr(verus_keep_ghost, verifier::rlimit(40))]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        tri_rects.len() <= MAX_TRIS,
    ensures
        r.ok ==> (
            csr_wf(r.offsets@, r.refs.len())
            && r.refs.len() <= MAX_CELL_REFS
            && (forall|k: int| 0 <= k < r.refs.len() as int ==> (r.refs[k] as usize) < tri_rects.len())
            && (forall|k: int| 0 <= k < r.overflow.len() as int ==> (r.overflow[k] as usize) < tri_rects.len())
            && (forall|c: int| 0 <= c < GRID_CELLS as int ==>
                (r.offsets@[c + 1] as int) - (r.offsets@[c] as int)
                    == spec_cell_tri_count(tri_rects@, tri_rects.len() as int, c))
            && (forall|c: int, k: int| #![trigger r.refs@[k], r.offsets@[c]]
                0 <= c < GRID_CELLS as int
                    && (r.offsets@[c] as int) <= k && k < (r.offsets@[c + 1] as int) ==> (
                    (r.refs@[k] as usize) < tri_rects.len()
                    && spec_rect_covers_cell(tri_rects@[r.refs@[k] as int], c)
                ))
            && (forall|c: int, t: int| #![trigger spec_rect_covers_cell(tri_rects@[t], c)]
                0 <= c < GRID_CELLS as int && 0 <= t && t < tri_rects.len() as int
                    && spec_rect_covers_cell(tri_rects@[t], c) ==>
                    spec_bucket_contains(r.refs@, r.offsets@[c] as int, r.offsets@[c + 1] as int, t as u32))
            && (forall|cx: int, cy: int, t: int| #![trigger spec_rect_covers(tri_rects@[t], cx, cy)]
                0 <= cx && cx < GRID_N as int && 0 <= cy && cy < GRID_N as int
                    && 0 <= t && t < tri_rects.len() as int
                    && spec_rect_covers(tri_rects@[t], cx, cy) ==>
                    spec_bucket_contains(
                        r.refs@,
                        r.offsets@[cy * (GRID_N as int) + cx] as int,
                        r.offsets@[cy * (GRID_N as int) + cx + 1] as int,
                        t as u32,
                    ))
            && (forall|c: int| #![trigger r.offsets@[c]]
                0 <= c < GRID_CELLS as int ==>
                    spec_strictly_ascending(r.refs@, r.offsets@[c] as int, r.offsets@[c + 1] as int))
            && (forall|k: int| 0 <= k < r.overflow.len() as int ==>
                tri_rects@[r.overflow@[k] as int].in_overflow)
            && (forall|t: int| 0 <= t && t < tri_rects.len() as int ==> (
                tri_rects@[t].in_overflow <==> spec_bucket_contains(r.overflow@, 0, r.overflow.len() as int, t as u32)
            ))
            && spec_strictly_ascending(r.overflow@, 0, r.overflow.len() as int)
        ),
))]
pub fn build_csr_from_rects(tri_rects: &[CellRect]) -> CsrGridIndex {
    let counts = match csr_count_cells(tri_rects) {
        Some(c) => c,
        None => {
            return CsrGridIndex {
                offsets: vec![0u32; GRID_CELLS + 1],
                refs: Vec::new(),
                overflow: Vec::new(),
                ok: false,
            };
        }
    };

    let mut offsets: Vec<u32> = vec![0u32; GRID_CELLS + 1];
    let total_refs = match build_csr_offsets(counts.as_slice(), offsets.as_mut_slice()) {
        Some(t) => t,
        None => {
            return CsrGridIndex {
                offsets: vec![0u32; GRID_CELLS + 1],
                refs: Vec::new(),
                overflow: Vec::new(),
                ok: false,
            };
        }
    };

    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|c: int| 0 <= c < GRID_CELLS as int implies
            (offsets@[c + 1] as int) - (offsets@[c] as int)
                == spec_cell_tri_count(tri_rects@, tri_rects.len() as int, c)
        by {
            assert((offsets@[c + 1] as int) == spec_sum_counts(counts@, c + 1));
            assert((offsets@[c] as int) == spec_sum_counts(counts@, c));
            assert(spec_sum_counts(counts@, c + 1) == spec_sum_counts(counts@, c) + (counts@[c] as int));
        }
    }

    if tri_rects.len() == 0 {
        if total_refs != 0 {
            return CsrGridIndex {
                offsets: vec![0u32; GRID_CELLS + 1],
                refs: Vec::new(),
                overflow: Vec::new(),
                ok: false,
            };
        }
        let empty_refs: Vec<u32> = Vec::new();
        let empty_overflow: Vec<u32> = Vec::new();
        #[cfg(verus_keep_ghost)]
        proof! {
            assert(csr_wf(offsets@, empty_refs.len()));
            assert forall|c: int| #![trigger offsets@[c]]
                0 <= c < GRID_CELLS as int
                implies (
                    offsets@[c] == offsets@[c + 1]
                    && spec_strictly_ascending(empty_refs@, offsets@[c] as int, offsets@[c + 1] as int)
                )
            by {
                assert((offsets@[c + 1] as int) - (offsets@[c] as int)
                    == spec_cell_tri_count(tri_rects@, 0, c));
                assert(offsets@[c] == offsets@[c + 1]);
            }
            assert(spec_strictly_ascending(empty_overflow@, 0, 0));
        }
        return CsrGridIndex {
            offsets,
            refs: empty_refs,
            overflow: empty_overflow,
            ok: true,
        };
    }

    let refs = csr_scatter_rects(tri_rects, offsets.as_slice(), total_refs);
    let overflow = collect_overflow_tris(tri_rects);
    #[cfg(verus_keep_ghost)]
    proof! {
        assert forall|cx: int, cy: int, t: int| #![trigger spec_rect_covers(tri_rects@[t], cx, cy)]
            0 <= cx && cx < GRID_N as int && 0 <= cy && cy < GRID_N as int
                && 0 <= t && t < tri_rects.len() as int
                && spec_rect_covers(tri_rects@[t], cx, cy)
            implies spec_bucket_contains(
                refs@,
                offsets@[cy * (GRID_N as int) + cx] as int,
                offsets@[cy * (GRID_N as int) + cx + 1] as int,
                t as u32,
            )
        by {
            reveal(spec_rect_covers_cell);
            lemma_flat_cell_div_mod(cx, cy);
            let cell = cy * (GRID_N as int) + cx;
            assert(spec_rect_covers_cell(tri_rects@[t], cell));
        }
    }
    CsrGridIndex {
        offsets,
        refs,
        overflow,
        ok: true,
    }
}

/// Push up to two child indices onto a fixed LIFO AABB traversal stack in directional order.
///
/// When `(split_plane_bits & dir_mask) != 0`, pushes `right` then `left` so `left` pops first;
/// otherwise pushes `left` then `right` so `right` pops first (matching `CheckAABBNodeOneWay`).
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        old(stack).len() == MAX_AABB_STACK,
        sp <= MAX_AABB_STACK,
        forall|s: int| 0 <= s < sp as int ==> old(stack)[s] < nodes,
    ensures
        final(stack).len() == MAX_AABB_STACK,
        r.0 <= MAX_AABB_STACK,
        sp <= r.0,
        forall|s: int| 0 <= s < r.0 as int ==> final(stack)[s] < nodes,
        forall|s: int| 0 <= s < sp as int ==> final(stack)[s] == old(stack)[s],
        ({
            let left_first = (split_plane_bits & dir_mask) != 0u32;
            let first = if left_first { left } else { right };
            let second = if left_first { right } else { left };
            let has_first = spec_valid_aabb_child(first, nodes);
            let has_second = spec_valid_aabb_child(second, nodes);
            let want: int = (if has_first { 1int } else { 0int }) + (if has_second { 1int } else { 0int });
            (r.1 <==> ((sp as int) + want > MAX_AABB_STACK as int))
                && ((r.0 as int) == if (sp as int) + want <= MAX_AABB_STACK as int {
                    (sp as int) + want
                } else {
                    MAX_AABB_STACK as int
                })
                && ((has_second && sp < MAX_AABB_STACK) ==> final(stack)[sp as int] == second as usize)
                && ((has_second && has_first && (sp as int) + 1 < MAX_AABB_STACK as int) ==> (
                    final(stack)[sp as int] == second as usize
                        && final(stack)[(sp as int) + 1] == first as usize
                ))
                && ((!has_second && has_first && sp < MAX_AABB_STACK) ==> final(stack)[sp as int] == first as usize)
        }),
))]
#[inline]
pub fn aabb_push_children(
    sp: usize,
    left: i32,
    right: i32,
    split_plane_bits: u32,
    dir_mask: u32,
    nodes: usize,
    stack: &mut [usize],
) -> (usize, bool) {
    let left_first = (split_plane_bits & dir_mask) != 0;
    let first = if left_first { left } else { right };
    let second = if left_first { right } else { left };

    let mut top = sp;
    let mut overflowed = false;

    if second >= 0 && (second as usize) < nodes {
        if top < MAX_AABB_STACK {
            stack[top] = second as usize;
            top = top + 1;
        } else {
            overflowed = true;
        }
    }
    if first >= 0 && (first as usize) < nodes {
        if top < MAX_AABB_STACK {
            stack[top] = first as usize;
            top = top + 1;
        } else {
            overflowed = true;
        }
    }
    (top, overflowed)
}

/// Bit-encoded segment-AABB intersection test isolated from pure integer verification.
#[cfg_attr(verus_keep_ghost, verifier::external_body)]
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    ensures
        true,
))]
#[inline]
pub fn segment_hits_box_bits(
    start_bits: BitsVec3,
    end_bits: BitsVec3,
    bmin_bits: BitsVec3,
    bmax_bits: BitsVec3,
) -> bool {
    box_intersect_segment(
        start_bits.to_f32(),
        end_bits.to_f32(),
        bmin_bits.to_f32(),
        bmax_bits.to_f32(),
    )
}

/// Stack-bounded iterative AABB leaf collector over flat node arrays.
///
/// Proves fixed-stack safety (`sp <= MAX_AABB_STACK`), unconditional termination even on
/// cyclic graphs (`visits <= topo.len() * 2`), and valid triangle indices in `out_leaves`.
#[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
    requires
        topo.len() <= MAX_AABB_NODES,
        bmin_bits.len() == topo.len(),
        bmax_bits.len() == topo.len(),
        num_tris <= MAX_TRIS,
    ensures
        final(out_leaves).len() == old(out_leaves).len(),
        r.leaf_count <= old(out_leaves).len(),
        r.visited_nodes <= topo.len() * 2,
        r.stack_overflowed <= 1,
        r.budget_exhausted <= 1,
        forall|k: int| 0 <= k < r.leaf_count as int ==> (final(out_leaves)[k] as usize) < num_tris,
))]
pub fn collect_aabb_leaves_ordered(
    topo: &[FlatAabbTopo],
    bmin_bits: &[BitsVec3],
    bmax_bits: &[BitsVec3],
    root: usize,
    dir_mask: u32,
    ray_start_bits: BitsVec3,
    ray_end_bits: BitsVec3,
    num_tris: usize,
    out_leaves: &mut [u32],
) -> AabbVisitResult {
    let nodes = topo.len();
    if nodes == 0 || root >= nodes || num_tris == 0 {
        return AabbVisitResult {
            leaf_count: 0,
            visited_nodes: 0,
            stack_overflowed: 0,
            budget_exhausted: 0,
        };
    }

    let limit: usize = nodes * 2;
    let mut stack = [0usize; MAX_AABB_STACK];
    stack[0] = root;
    let mut sp: usize = 1;
    let mut visits: usize = 0;
    let mut leaf_count: usize = 0;
    let mut stack_overflowed: u8 = 0;

    while sp > 0 && visits < limit {
        #[cfg(verus_keep_ghost)]
        verus_builtin_macros::verus_proof_expr!({
            verus_builtin::invariant([
                nodes == topo.len(),
                nodes <= MAX_AABB_NODES,
                bmin_bits.len() == nodes,
                bmax_bits.len() == nodes,
                num_tris <= MAX_TRIS,
                limit == nodes * 2,
                out_leaves.len() == old(out_leaves).len(),
                sp <= MAX_AABB_STACK,
                visits <= limit,
                leaf_count <= out_leaves.len(),
                stack_overflowed <= 1,
                forall|s: int| 0 <= s < sp as int ==> stack[s] < nodes,
                forall|k: int| 0 <= k < leaf_count as int ==> (out_leaves[k] as usize) < num_tris,
            ]);
            verus_builtin::decreases(limit - visits);
        });
        visits = visits + 1;
        sp = sp - 1;
        let idx = stack[sp];
        if !segment_hits_box_bits(ray_start_bits, ray_end_bits, bmin_bits[idx], bmax_bits[idx]) {
            continue;
        }
        let node = topo[idx];
        if node.leaf_face >= 0 {
            if node.leaf_list == 0 {
                let face = node.leaf_face as usize;
                if face < num_tris && leaf_count < out_leaves.len() {
                    out_leaves[leaf_count] = face as u32;
                    leaf_count = leaf_count + 1;
                }
            }
        } else {
            let left_first = (node.split_plane_bits & dir_mask) != 0;
            let first = if left_first { node.left } else { node.right };
            let second = if left_first { node.right } else { node.left };
            if second >= 0 && (second as usize) < nodes {
                if sp < MAX_AABB_STACK {
                    stack[sp] = second as usize;
                    sp = sp + 1;
                } else {
                    stack_overflowed = 1;
                }
            }
            if first >= 0 && (first as usize) < nodes {
                if sp < MAX_AABB_STACK {
                    stack[sp] = first as usize;
                    sp = sp + 1;
                } else {
                    stack_overflowed = 1;
                }
            }
        }
    }

    let budget_exhausted = if sp > 0 && visits >= limit { 1 } else { 0 };
    AabbVisitResult {
        leaf_count,
        visited_nodes: visits,
        stack_overflowed,
        budget_exhausted,
    }
}

// ---------------------------------------------------------------------------
// Floating-point geometry, cache-friendly 2D walkmesh grid, and `.wok` parser
// ---------------------------------------------------------------------------

#[inline]
fn min_f32(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline]
fn max_f32(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

/// Map a finite coordinate in meters to a grid cell in `0..GRID_N`.
///
/// Monotonically non-decreasing over finite `f32` values.
#[inline]
pub fn coord_to_cell(v: f32) -> usize {
    if !v.is_finite() || v <= 0.0 {
        return 0;
    }
    if v >= TILE_EXTENT {
        return GRID_N - 1;
    }
    let scaled = v * (GRID_N as f32 / TILE_EXTENT);
    if scaled >= GRID_N as f32 {
        GRID_N - 1
    } else {
        clamp_cell(scaled as i32)
    }
}

/// Evaluate triangle plane height at `(px, py)` matching `PlaneHeightAtPoint`.
///
/// Guards against zero, non-finite, or subnormal `nz` causing non-finite division output.
#[inline]
pub fn plane_height_at_point(nx: f32, ny: f32, nz: f32, d: f32, px: f32, py: f32) -> f32 {
    if nz != 0.0 && nz.is_finite() {
        let z = -(nx * px + d + ny * py) / nz;
        if z.is_finite() { z } else { 0.0 }
    } else {
        0.0
    }
}

/// Exact 64-byte cache-line-aligned 2D triangle hit-test record.
///
/// Stores the 2D AABB and precomputed edge equations matching
/// `CNWTileSurfaceMesh::FindTriangle` and `CNWTileSurfaceMesh::ComputeHeight`.
#[repr(C, align(64))]
#[derive(Clone, Copy, Debug)]
pub struct WalkTri2D {
    pub min_x: f32,
    pub max_x: f32,
    pub min_y: f32,
    pub max_y: f32,
    pub x0: f32,
    pub y0: f32,
    /// `y0 - y1`
    pub e0_a: f32,
    /// `x1 - x0`
    pub e0_b: f32,
    pub x1: f32,
    pub y1: f32,
    /// `y1 - y2`
    pub e1_a: f32,
    /// `x2 - x1`
    pub e1_b: f32,
    pub x2: f32,
    pub y2: f32,
    /// `y2 - y0`
    pub e2_a: f32,
    /// `x0 - x2`
    pub e2_b: f32,
}

impl WalkTri2D {
    #[inline]
    pub fn from_xy(x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32) -> Option<Self> {
        if !(x0.is_finite()
            && y0.is_finite()
            && x1.is_finite()
            && y1.is_finite()
            && x2.is_finite()
            && y2.is_finite())
        {
            return None;
        }
        let e0_a = y0 - y1;
        let e0_b = x1 - x0;
        let e1_a = y1 - y2;
        let e1_b = x2 - x1;
        let e2_a = y2 - y0;
        let e2_b = x0 - x2;
        if !(e0_a.is_finite()
            && e0_b.is_finite()
            && e1_a.is_finite()
            && e1_b.is_finite()
            && e2_a.is_finite()
            && e2_b.is_finite())
        {
            return None;
        }
        let min_x = min_f32(x0, min_f32(x1, x2));
        let max_x = max_f32(x0, max_f32(x1, x2));
        let min_y = min_f32(y0, min_f32(y1, y2));
        let max_y = max_f32(y0, max_f32(y1, y2));
        Some(Self {
            min_x,
            max_x,
            min_y,
            max_y,
            x0,
            y0,
            e0_a,
            e0_b,
            x1,
            y1,
            e1_a,
            e1_b,
            x2,
            y2,
            e2_a,
            e2_b,
        })
    }

    /// Exact 2D edge test matching `CNWTileSurfaceMesh::FindTriangle` sign convention.
    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        if px < self.min_x || px > self.max_x || py < self.min_y || py > self.max_y {
            return false;
        }
        let e0 = self.e0_a * (px - self.x0) + (py - self.y0) * self.e0_b;
        let e1 = self.e1_a * (px - self.x1) + self.e1_b * (py - self.y1);
        let e2 = self.e2_b * (py - self.y2) + self.e2_a * (px - self.x2);
        e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0
    }
}

/// Cold per-triangle plane equation + original engine triangle index.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct WalkTriPlane {
    pub nx: f32,
    pub ny: f32,
    pub nz: f32,
    pub d: f32,
    pub orig_index: u32,
}

impl WalkTriPlane {
    #[inline]
    pub fn height_at(&self, px: f32, py: f32) -> f32 {
        plane_height_at_point(self.nx, self.ny, self.nz, self.d, px, py)
    }
}

/// Uniform 16x16 2D CSR spatial grid over one triangle layer (walkable or denied).
#[derive(Clone, Debug)]
pub struct TriGrid2D {
    pub tris: Vec<WalkTri2D>,
    pub planes: Vec<WalkTriPlane>,
    pub csr: CsrGridIndex,
}

impl TriGrid2D {
    pub fn empty() -> Self {
        Self {
            tris: Vec::new(),
            planes: Vec::new(),
            csr: CsrGridIndex {
                offsets: vec![0u32; GRID_CELLS + 1],
                refs: Vec::new(),
                overflow: Vec::new(),
                ok: true,
            },
        }
    }

    /// Build from flat engine vertex (`3 * num_verts`), triangle index (`3 * num_tris`),
    /// normal (`3 * num_tris`), and plane distance (`num_tris`) slices.
    pub fn build_from_arrays(
        verts: &[f32],
        tri_indices: &[i32],
        normals: &[f32],
        distances: &[f32],
    ) -> Option<Self> {
        let num_verts = verts.len() / 3;
        let num_tris = distances.len();
        if num_verts > MAX_VERTS
            || num_tris > MAX_TRIS
            || tri_indices.len() < num_tris.saturating_mul(3)
            || normals.len() < num_tris.saturating_mul(3)
        {
            return None;
        }
        if num_tris == 0 {
            return Some(Self::empty());
        }

        let mut tris = Vec::with_capacity(num_tris);
        let mut planes = Vec::with_capacity(num_tris);
        let mut rects = Vec::with_capacity(num_tris);

        const CELL_PAD: f32 = 1e-5;
        for idx in 0..num_tris {
            let base = idx * 3;
            let v0 = tri_indices[base];
            let v1 = tri_indices[base + 1];
            let v2 = tri_indices[base + 2];
            if !validate_tri_indices(v0, v1, v2, num_verts) {
                continue;
            }
            let p0 = (v0 as usize) * 3;
            let p1 = (v1 as usize) * 3;
            let p2 = (v2 as usize) * 3;
            let Some(tri2d) = WalkTri2D::from_xy(
                verts[p0],
                verts[p0 + 1],
                verts[p1],
                verts[p1 + 1],
                verts[p2],
                verts[p2 + 1],
            ) else {
                continue;
            };
            let raw_nx = normals[base];
            let raw_ny = normals[base + 1];
            let raw_nz = normals[base + 2];
            let raw_d = distances[idx];
            // Keep valid XY triangles for `FindTriangle` even if plane coefficients are non-finite;
            // sanitize non-finite planes to `nz = 0.0` so `height_at` yields finite `0.0`.
            let (nx, ny, nz, d) =
                if raw_nx.is_finite() && raw_ny.is_finite() && raw_nz.is_finite() && raw_d.is_finite()
                {
                    (raw_nx, raw_ny, raw_nz, raw_d)
                } else {
                    (0.0, 0.0, 0.0, 0.0)
                };

            let outside = tri2d.min_x < 0.0
                || tri2d.max_x > TILE_EXTENT
                || tri2d.min_y < 0.0
                || tri2d.max_y > TILE_EXTENT;
            let overlaps_tile = tri2d.max_x >= 0.0
                && tri2d.min_x <= TILE_EXTENT
                && tri2d.max_y >= 0.0
                && tri2d.min_y <= TILE_EXTENT;

            let rect = if overlaps_tile {
                let x0 = coord_to_cell(tri2d.min_x - CELL_PAD);
                let x1 = coord_to_cell(tri2d.max_x + CELL_PAD);
                let y0 = coord_to_cell(tri2d.min_y - CELL_PAD);
                let y1 = coord_to_cell(tri2d.max_y + CELL_PAD);
                CellRect {
                    x0,
                    y0,
                    x1: if x1 >= x0 { x1 } else { x0 },
                    y1: if y1 >= y0 { y1 } else { y0 },
                    in_grid: true,
                    in_overflow: outside,
                }
            } else {
                CellRect {
                    x0: 0,
                    y0: 0,
                    x1: 0,
                    y1: 0,
                    in_grid: false,
                    in_overflow: true,
                }
            };

            tris.push(tri2d);
            planes.push(WalkTriPlane {
                nx,
                ny,
                nz,
                d,
                orig_index: idx as u32,
            });
            rects.push(rect);
        }

        let csr = build_csr_from_rects(&rects);
        if !csr.ok {
            return None;
        }
        Some(Self { tris, planes, csr })
    }

    /// Heap bytes held by this layer (allocated capacity of every vector).
    pub fn heap_bytes(&self) -> usize {
        self.tris.capacity() * core::mem::size_of::<WalkTri2D>()
            + self.planes.capacity() * core::mem::size_of::<WalkTriPlane>()
            + (self.csr.offsets.capacity() + self.csr.refs.capacity() + self.csr.overflow.capacity())
                * core::mem::size_of::<u32>()
    }

    /// Find the lowest-index triangle containing `(px, py)`, returning its dense local slot.
    #[inline]
    pub fn find_local(&self, px: f32, py: f32) -> Option<usize> {
        if !px.is_finite() || !py.is_finite() || self.tris.is_empty() || !self.csr.ok {
            return None;
        }
        let candidates: &[u32] =
            if px >= 0.0 && px <= TILE_EXTENT && py >= 0.0 && py <= TILE_EXTENT {
                let cx = coord_to_cell(px);
                let cy = coord_to_cell(py);
                let (start, end) = csr_cell_range(&self.csr.offsets, self.csr.refs.len(), cx, cy);
                &self.csr.refs[start..end]
            } else {
                &self.csr.overflow
            };

        for &tri_slot in candidates {
            let idx = tri_slot as usize;
            if idx < self.tris.len() && self.tris[idx].contains(px, py) {
                return Some(idx);
            }
        }
        None
    }

    /// Find the lowest original engine triangle index containing `(px, py)`, or `-1`.
    #[inline]
    pub fn find_triangle(&self, px: f32, py: f32) -> i32 {
        match self.find_local(px, py) {
            Some(local) => self.planes[local].orig_index as i32,
            None => -1,
        }
    }

    /// Compute plane height at `(px, py)` if any triangle in this layer contains the point.
    #[inline]
    pub fn height_at(&self, px: f32, py: f32) -> Option<f32> {
        let local = self.find_local(px, py)?;
        Some(self.planes[local].height_at(px, py))
    }
}

/// Complete per-tile walkmesh spatial grid indexing both walkable and denied triangle sets.
#[derive(Clone, Debug)]
pub struct TileWalkGrid {
    pub walkable: TriGrid2D,
    pub denied: TriGrid2D,
}

impl TileWalkGrid {
    /// Construct a `TileWalkGrid` from validated walkable and denied triangle layers.
    pub fn new(walkable: TriGrid2D, denied: TriGrid2D) -> Self {
        Self { walkable, denied }
    }

    /// Heap bytes held by both layers, for byte-budgeted caches.
    pub fn heap_bytes(&self) -> usize {
        self.walkable.heap_bytes() + self.denied.heap_bytes()
    }

    /// Find the lowest-index walkable triangle containing `(px, py)`, or `-1`
    /// (matches `CNWTileSurfaceMesh::FindTriangle(0, 0, px, py, -1)`).
    #[inline]
    pub fn find_walkable_triangle(&self, px: f32, py: f32) -> i32 {
        self.walkable.find_triangle(px, py)
    }

    /// Compute surface height at `(px, py)` matching `CNWTileSurfaceMesh::ComputeHeight`:
    /// searches walkable triangles first, then denied triangles, else returns `0.0`.
    #[inline]
    pub fn compute_height(&self, px: f32, py: f32) -> f32 {
        if let Some(h) = self.walkable.height_at(px, py) {
            return h;
        }
        if let Some(h) = self.denied.height_at(px, py) {
            return h;
        }
        0.0
    }
}

// ---------------------------------------------------------------------------
// Segment-AABB intersection, stack-local `polyhit_tri`, and flat AABB tree
// ---------------------------------------------------------------------------

/// Segment-AABB intersection over `t in [0, 1]` handling axis-aligned segments,
/// flat AABBs (`bmin == bmax`), inverted bounds, extreme coordinates, subnormal
/// deltas, and non-finite inputs cleanly in `f64` precision.
#[inline]
pub fn box_intersect_segment(
    start: [f32; 3],
    end: [f32; 3],
    bmin: [f32; 3],
    bmax: [f32; 3],
) -> bool {
    let mut tmin: f64 = 0.0;
    let mut tmax: f64 = 1.0;
    let mut axis = 0usize;
    while axis < 3 {
        let sf = start[axis];
        let ef = end[axis];
        let lof = bmin[axis];
        let hif = bmax[axis];
        if !sf.is_finite() || !ef.is_finite() || !lof.is_finite() || !hif.is_finite() || lof > hif {
            return false;
        }
        let s = sf as f64;
        let e = ef as f64;
        let lo = lof as f64;
        let hi = hif as f64;
        let d = e - s;
        if d == 0.0 {
            if s < lo || s > hi {
                return false;
            }
        } else {
            let mut t0 = (lo - s) / d;
            let mut t1 = (hi - s) / d;
            if !t0.is_finite() || !t1.is_finite() {
                return false;
            }
            if t0 > t1 {
                let tmp = t0;
                t0 = t1;
                t1 = tmp;
            }
            if t0 > tmin {
                tmin = t0;
            }
            if t1 < tmax {
                tmax = t1;
            }
            if tmin > tmax {
                return false;
            }
        }
        axis += 1;
    }
    true
}

#[inline]
fn sub3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

#[inline]
fn dot3(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

#[inline]
fn cross3(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

/// One-way triangle-segment intersection matching `polyhit` with purely stack-local state.
///
/// Requires `start` on the positive normal side (`>= 0`) and `end` on the non-positive side
/// (`<= 0`). On hit, overwrites `*end` with the hit point so closer intersections cull later
/// tests identically to `CNWTileSurfaceMesh::CheckAABBNodeOneWay`.
#[inline]
pub fn polyhit_tri(
    v0: [f32; 3],
    v1: [f32; 3],
    v2: [f32; 3],
    start: [f32; 3],
    end: &mut [f32; 3],
) -> bool {
    let e01 = sub3(v1, v0);
    let e12 = sub3(v2, v1);
    let n = cross3(e01, e12);
    let len_sq = dot3(n, n);
    if !len_sq.is_finite() || len_sq < 1e-16 {
        return false;
    }

    let plane_d = dot3(v0, n);
    let d_start = dot3(start, n) - plane_d;
    let d_end = dot3(*end, n) - plane_d;
    let crosses_one_way = d_start >= 0.0 && d_end <= 0.0;
    if !crosses_one_way {
        return false;
    }

    let denom = d_start - d_end;
    if !denom.is_finite() || denom == 0.0 {
        return false;
    }

    let t = d_start / denom;
    let one_minus_t = 1.0 - t;
    let hit = [
        start[0] * one_minus_t + end[0] * t,
        start[1] * one_minus_t + end[1] * t,
        start[2] * one_minus_t + end[2] * t,
    ];
    if !(hit[0].is_finite() && hit[1].is_finite() && hit[2].is_finite()) {
        return false;
    }

    let e20 = sub3(v0, v2);
    let inside = dot3(cross3(e01, sub3(hit, v0)), n) >= 0.0
        && dot3(cross3(e12, sub3(hit, v1)), n) >= 0.0
        && dot3(cross3(e20, sub3(hit, v2)), n) >= 0.0;
    if !inside {
        return false;
    }

    *end = hit;
    true
}

/// Complete flat AABB node combining bounds and topology.
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FlatAabbNode {
    pub bmin: [f32; 3],
    pub bmax: [f32; 3],
    pub topo: FlatAabbTopo,
}

/// Stack-bounded iterative one-way LOS traversal over both walkable (`leaf_list == 0`)
/// and denied (`leaf_list != 0`) flat walkmesh layers, returning hit count alongside
/// explicit stack-overflow and visit-budget truncation flags.
#[allow(clippy::too_many_arguments)]
pub fn traverse_aabb_one_way_layers_checked(
    nodes: &[FlatAabbNode],
    root: usize,
    walk_verts: &[f32],
    walk_indices: &[i32],
    walk_materials: &[i32],
    denied_verts: &[f32],
    denied_indices: &[i32],
    denied_materials: &[i32],
    dir_mask: u32,
    los_mask: u32,
    start: [f32; 3],
    end: &mut [f32; 3],
) -> AabbRayResult {
    let node_count = nodes.len();
    let num_walk_verts = walk_verts.len() / 3;
    let num_walk_tris = walk_materials.len();
    let num_denied_verts = denied_verts.len() / 3;
    let num_denied_tris = denied_materials.len();
    if node_count == 0
        || node_count > MAX_AABB_NODES
        || root >= node_count
        || num_walk_verts > MAX_VERTS
        || num_walk_tris > MAX_TRIS
        || num_denied_verts > MAX_VERTS
        || num_denied_tris > MAX_TRIS
        || (num_walk_tris == 0 && num_denied_tris == 0)
        || walk_indices.len() < num_walk_tris.saturating_mul(3)
        || denied_indices.len() < num_denied_tris.saturating_mul(3)
    {
        return AabbRayResult {
            hits: 0,
            visited_nodes: 0,
            stack_overflowed: 0,
            budget_exhausted: 0,
            truncated: 0,
        };
    }

    let limit = node_count * 2;
    let mut stack = [0usize; MAX_AABB_STACK];
    stack[0] = root;
    let mut sp: usize = 1;
    let mut visits: usize = 0;
    let mut hits: i32 = 0;
    let mut stack_overflowed: u8 = 0;

    while sp > 0 && visits < limit {
        visits += 1;
        sp -= 1;
        let idx = stack[sp];
        let node = nodes[idx];
        if !box_intersect_segment(start, *end, node.bmin, node.bmax) {
            continue;
        }
        if node.topo.leaf_face >= 0 {
            let face = node.topo.leaf_face as usize;
            let (verts, tri_indices, tri_materials, num_verts, num_tris) =
                if node.topo.leaf_list == 0 {
                    (walk_verts, walk_indices, walk_materials, num_walk_verts, num_walk_tris)
                } else {
                    (
                        denied_verts,
                        denied_indices,
                        denied_materials,
                        num_denied_verts,
                        num_denied_tris,
                    )
                };
            if face >= num_tris {
                continue;
            }
            let mat = tri_materials[face] as u32;
            let bit = 1u32 << (mat & 31);
            if (bit & los_mask) == 0 {
                continue;
            }
            let base = face * 3;
            let i0 = tri_indices[base];
            let i1 = tri_indices[base + 1];
            let i2 = tri_indices[base + 2];
            if !validate_tri_indices(i0, i1, i2, num_verts) {
                continue;
            }
            let p0 = (i0 as usize) * 3;
            let p1 = (i1 as usize) * 3;
            let p2 = (i2 as usize) * 3;
            let v0 = [verts[p0], verts[p0 + 1], verts[p0 + 2]];
            let v1 = [verts[p1], verts[p1 + 1], verts[p1 + 2]];
            let v2 = [verts[p2], verts[p2 + 1], verts[p2 + 2]];
            if polyhit_tri(v0, v1, v2, start, end) {
                hits = hits.saturating_add(1);
            }
        } else {
            let (next_sp, ovf) = aabb_push_children(
                sp,
                node.topo.left,
                node.topo.right,
                node.topo.split_plane_bits,
                dir_mask,
                node_count,
                &mut stack,
            );
            sp = next_sp;
            if ovf {
                stack_overflowed = 1;
            }
        }
    }

    let budget_exhausted = if sp > 0 && visits >= limit { 1 } else { 0 };
    let truncated = if stack_overflowed != 0 || budget_exhausted != 0 { 1 } else { 0 };
    AabbRayResult {
        hits,
        visited_nodes: visits,
        stack_overflowed,
        budget_exhausted,
        truncated,
    }
}

/// Stack-bounded iterative one-way LOS traversal over both walkable (`leaf_list == 0`)
/// and denied (`leaf_list != 0`) flat walkmesh layers.
///
/// Mirrors `CNWTileSurfaceMesh::CheckAABBNodeOneWay`: visits children in directional
/// split order, dynamically tests each node box against the shrinking segment `[start, *end]`,
/// selects walkable or denied arrays per leaf `leaf_list`, filters leaves by `los_mask`,
/// shrinks `*end` on every hit, and returns total hit count.
#[allow(clippy::too_many_arguments)]
pub fn traverse_aabb_one_way_layers(
    nodes: &[FlatAabbNode],
    root: usize,
    walk_verts: &[f32],
    walk_indices: &[i32],
    walk_materials: &[i32],
    denied_verts: &[f32],
    denied_indices: &[i32],
    denied_materials: &[i32],
    dir_mask: u32,
    los_mask: u32,
    start: [f32; 3],
    end: &mut [f32; 3],
) -> i32 {
    traverse_aabb_one_way_layers_checked(
        nodes,
        root,
        walk_verts,
        walk_indices,
        walk_materials,
        denied_verts,
        denied_indices,
        denied_materials,
        dir_mask,
        los_mask,
        start,
        end,
    )
    .hits
}

/// Single-layer convenience wrapper for [`traverse_aabb_one_way_layers`] with walkable triangles only.
#[allow(clippy::too_many_arguments)]
pub fn traverse_aabb_one_way(
    nodes: &[FlatAabbNode],
    root: usize,
    verts: &[f32],
    tri_indices: &[i32],
    tri_materials: &[i32],
    dir_mask: u32,
    los_mask: u32,
    start: [f32; 3],
    end: &mut [f32; 3],
) -> i32 {
    traverse_aabb_one_way_layers(
        nodes,
        root,
        verts,
        tri_indices,
        tri_materials,
        &[],
        &[],
        &[],
        dir_mask,
        los_mask,
        start,
        end,
    )
}

// ---------------------------------------------------------------------------
// Safe ASCII `.wok` parser kernel
// ---------------------------------------------------------------------------

/// Error returned by [`parse_wok_ascii`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WokParseError {
    InputTooLarge,
    InvalidCount,
    TruncatedSection,
    InvalidFloat,
    InvalidVertexIndex,
    InvalidMaterial,
    InvalidAabbLeaf,
}

/// Parsed ASCII `.wok` geometry validated against count, index, and finiteness invariants.
#[derive(Clone, Debug, PartialEq)]
pub struct ParsedWok {
    /// Flat vertex coordinates `[x0, y0, z0, ...]`.
    pub verts: Vec<f32>,
    /// Flat face vertex indices `[v0, v1, v2, ...]`.
    pub face_indices: Vec<i32>,
    /// Per-face material IDs.
    pub face_materials: Vec<i32>,
    /// Parsed AABB entries (`bmin`, `bmax`, `leaf_face`, `split_plane_bits`).
    pub aabb: Vec<FlatAabbNode>,
}

fn next_trimmed_line<'a>(input: &'a [u8], cursor: &mut usize) -> Option<&'a [u8]> {
    while *cursor < input.len() {
        let start = *cursor;
        let mut end = start;
        while end < input.len() && input[end] != b'\n' {
            end += 1;
        }
        *cursor = if end < input.len() { end + 1 } else { end };
        let mut line = &input[start..end];
        if let Some(&b'\r') = line.last() {
            line = &line[..line.len() - 1];
        }
        // Strip leading and trailing ASCII whitespace.
        while let Some(&b) = line.first() {
            if b == b' ' || b == b'\t' {
                line = &line[1..];
            } else {
                break;
            }
        }
        while let Some(&b) = line.last() {
            if b == b' ' || b == b'\t' || b == b'\r' {
                line = &line[..line.len() - 1];
            } else {
                break;
            }
        }
        if !line.is_empty() && line[0] != b'#' {
            return Some(line);
        }
    }
    None
}

fn split_ascii_tokens<'a>(line: &'a [u8], out: &mut [&'a [u8]]) -> usize {
    let mut count = 0usize;
    let mut i = 0usize;
    while i < line.len() && count < out.len() {
        while i < line.len() && (line[i] == b' ' || line[i] == b'\t') {
            i += 1;
        }
        if i >= line.len() {
            break;
        }
        let start = i;
        while i < line.len() && line[i] != b' ' && line[i] != b'\t' {
            i += 1;
        }
        out[count] = &line[start..i];
        count += 1;
    }
    count
}

fn eq_ignore_ascii_case(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    for i in 0..a.len() {
        let ca = if a[i] >= b'A' && a[i] <= b'Z' { a[i] + 32 } else { a[i] };
        let cb = if b[i] >= b'A' && b[i] <= b'Z' { b[i] + 32 } else { b[i] };
        if ca != cb {
            return false;
        }
    }
    true
}

fn parse_i32_token(tok: &[u8]) -> Option<i32> {
    let s = core::str::from_utf8(tok).ok()?;
    s.parse::<i32>().ok()
}

fn parse_f32_token(tok: &[u8]) -> Option<f32> {
    let s = core::str::from_utf8(tok).ok()?;
    let v = s.parse::<f32>().ok()?;
    if v.is_finite() { Some(v) } else { None }
}

/// Returns `true` when `tok` looks like a numeric (or IEEE special float `nan`/`inf`) AABB
/// field rather than the next ASCII `.wok` section keyword.
fn looks_like_numeric_token(tok: &[u8]) -> bool {
    if tok.is_empty() {
        return false;
    }
    if matches!(tok[0], b'0'..=b'9' | b'-' | b'+' | b'.') {
        return true;
    }
    core::str::from_utf8(tok)
        .ok()
        .and_then(|s| s.parse::<f32>().ok())
        .is_some()
}

/// Parse an ASCII `.wok` stream with verified count, allocation, and index bounds checks.
pub fn parse_wok_ascii(input: &[u8]) -> Result<ParsedWok, WokParseError> {
    if input.len() > MAX_WOK_BYTES {
        return Err(WokParseError::InputTooLarge);
    }

    let mut verts = Vec::new();
    let mut face_indices = Vec::new();
    let mut face_materials = Vec::new();
    let mut aabb = Vec::new();

    let mut num_verts: usize = 0;
    let mut num_faces: usize = 0;
    let mut cursor: usize = 0;
    let mut toks = [&b""[..]; 10];

    while let Some(line) = next_trimmed_line(input, &mut cursor) {
        let ntok = split_ascii_tokens(line, &mut toks);
        if ntok == 0 {
            continue;
        }

        if eq_ignore_ascii_case(toks[0], b"verts") {
            if ntok < 2 {
                return Err(WokParseError::InvalidCount);
            }
            let count = parse_i32_token(toks[1]).ok_or(WokParseError::InvalidCount)?;
            let plan = validate_wok_counts(count, 0, 0).ok_or(WokParseError::InvalidCount)?;
            verts.clear();
            face_indices.clear();
            face_materials.clear();
            aabb.clear();
            num_faces = 0;
            verts.reserve(plan.vert_floats);
            for _ in 0..plan.verts {
                let vline =
                    next_trimmed_line(input, &mut cursor).ok_or(WokParseError::TruncatedSection)?;
                let vn = split_ascii_tokens(vline, &mut toks);
                if vn < 3 {
                    return Err(WokParseError::InvalidFloat);
                }
                let x = parse_f32_token(toks[0]).ok_or(WokParseError::InvalidFloat)?;
                let y = parse_f32_token(toks[1]).ok_or(WokParseError::InvalidFloat)?;
                let z = parse_f32_token(toks[2]).ok_or(WokParseError::InvalidFloat)?;
                verts.push(x);
                verts.push(y);
                verts.push(z);
            }
            num_verts = plan.verts;
        } else if eq_ignore_ascii_case(toks[0], b"faces") {
            if ntok < 2 {
                return Err(WokParseError::InvalidCount);
            }
            let count = parse_i32_token(toks[1]).ok_or(WokParseError::InvalidCount)?;
            let plan = validate_wok_counts(num_verts as i32, count, 0)
                .ok_or(WokParseError::InvalidCount)?;
            face_indices.clear();
            face_materials.clear();
            aabb.clear();
            face_indices.reserve(plan.face_indices);
            face_materials.reserve(plan.faces);
            for _ in 0..plan.faces {
                let fline =
                    next_trimmed_line(input, &mut cursor).ok_or(WokParseError::TruncatedSection)?;
                let fn_tok = split_ascii_tokens(fline, &mut toks);
                if fn_tok < 8 {
                    return Err(WokParseError::TruncatedSection);
                }
                let v0 = parse_i32_token(toks[0]).ok_or(WokParseError::InvalidVertexIndex)?;
                let v1 = parse_i32_token(toks[1]).ok_or(WokParseError::InvalidVertexIndex)?;
                let v2 = parse_i32_token(toks[2]).ok_or(WokParseError::InvalidVertexIndex)?;
                if !validate_tri_indices(v0, v1, v2, num_verts) {
                    return Err(WokParseError::InvalidVertexIndex);
                }
                let mat = parse_i32_token(toks[7]).ok_or(WokParseError::InvalidMaterial)?;
                if mat < 0 {
                    return Err(WokParseError::InvalidMaterial);
                }
                face_indices.push(v0);
                face_indices.push(v1);
                face_indices.push(v2);
                face_materials.push(mat);
            }
            num_faces = plan.faces;
        } else if eq_ignore_ascii_case(toks[0], b"aabb") {
            // Optional inline first AABB entry on the `aabb` keyword line itself (`aabb x0 y0 z0 x1 y1 z1 leaf split`).
            if ntok > 1 && ntok < 9 {
                return Err(WokParseError::TruncatedSection);
            }
            if ntok >= 9 {
                let node = parse_aabb_tokens(&toks[1..9], num_faces)?;
                if aabb.len() >= MAX_AABB_NODES
                    || validate_wok_counts(num_verts as i32, num_faces as i32, (aabb.len() + 1) as i32)
                        .is_none()
                {
                    return Err(WokParseError::InvalidCount);
                }
                aabb.push(node);
            }
            loop {
                let saved = cursor;
                let Some(aline) = next_trimmed_line(input, &mut cursor) else {
                    break;
                };
                let an = split_ascii_tokens(aline, &mut toks);
                if an == 0 {
                    continue;
                }
                if !looks_like_numeric_token(toks[0]) {
                    cursor = saved;
                    break;
                }
                if an < 8 {
                    return Err(WokParseError::TruncatedSection);
                }
                let node = parse_aabb_tokens(&toks[0..8], num_faces)?;
                if aabb.len() >= MAX_AABB_NODES
                    || validate_wok_counts(num_verts as i32, num_faces as i32, (aabb.len() + 1) as i32)
                        .is_none()
                {
                    return Err(WokParseError::InvalidCount);
                }
                aabb.push(node);
            }
        }
    }

    Ok(ParsedWok {
        verts,
        face_indices,
        face_materials,
        aabb,
    })
}

fn parse_aabb_tokens(toks: &[&[u8]], num_faces: usize) -> Result<FlatAabbNode, WokParseError> {
    let min_x = parse_f32_token(toks[0]).ok_or(WokParseError::InvalidFloat)?;
    let min_y = parse_f32_token(toks[1]).ok_or(WokParseError::InvalidFloat)?;
    let min_z = parse_f32_token(toks[2]).ok_or(WokParseError::InvalidFloat)?;
    let max_x = parse_f32_token(toks[3]).ok_or(WokParseError::InvalidFloat)?;
    let max_y = parse_f32_token(toks[4]).ok_or(WokParseError::InvalidFloat)?;
    let max_z = parse_f32_token(toks[5]).ok_or(WokParseError::InvalidFloat)?;
    if min_x > max_x || min_y > max_y || min_z > max_z {
        return Err(WokParseError::InvalidFloat);
    }
    let leaf = parse_i32_token(toks[6]).ok_or(WokParseError::InvalidAabbLeaf)?;
    let split = parse_i32_token(toks[7]).ok_or(WokParseError::InvalidAabbLeaf)?;
    if leaf < -1 || (leaf >= 0 && (leaf as usize) >= num_faces) {
        return Err(WokParseError::InvalidAabbLeaf);
    }
    Ok(FlatAabbNode {
        bmin: [min_x, min_y, min_z],
        bmax: [max_x, max_y, max_z],
        topo: FlatAabbTopo {
            leaf_face: leaf,
            leaf_list: 0,
            split_plane_bits: split as u32,
            left: -1,
            right: -1,
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Independent linear brute-force oracle matching `CNWTileSurfaceMesh::FindTriangle`
    /// and `CNWTileSurfaceMesh::ComputeHeight` directly on raw engine arrays.
    fn brute_find_triangle(verts: &[f32], tris: &[i32], px: f32, py: f32) -> i32 {
        let num_verts = verts.len() / 3;
        let num_tris = tris.len() / 3;
        for t in 0..num_tris {
            let i0 = tris[t * 3];
            let i1 = tris[t * 3 + 1];
            let i2 = tris[t * 3 + 2];
            if !validate_tri_indices(i0, i1, i2, num_verts) {
                continue;
            }
            let x0 = verts[(i0 as usize) * 3];
            let y0 = verts[(i0 as usize) * 3 + 1];
            let x1 = verts[(i1 as usize) * 3];
            let y1 = verts[(i1 as usize) * 3 + 1];
            let x2 = verts[(i2 as usize) * 3];
            let y2 = verts[(i2 as usize) * 3 + 1];
            let e0 = (y0 - y1) * (px - x0) + (py - y0) * (x1 - x0);
            let e1 = (y1 - y2) * (px - x1) + (x2 - x1) * (py - y1);
            let e2 = (x0 - x2) * (py - y2) + (y2 - y0) * (px - x2);
            if e0 >= 0.0 && e1 >= 0.0 && e2 >= 0.0 {
                return t as i32;
            }
        }
        -1
    }

    fn tri_plane_from_verts(verts: &[f32], i0: usize, i1: usize, i2: usize) -> ([f32; 3], f32) {
        let v0 = [verts[i0 * 3], verts[i0 * 3 + 1], verts[i0 * 3 + 2]];
        let v1 = [verts[i1 * 3], verts[i1 * 3 + 1], verts[i1 * 3 + 2]];
        let v2 = [verts[i2 * 3], verts[i2 * 3 + 1], verts[i2 * 3 + 2]];
        let n = cross3(sub3(v1, v0), sub3(v2, v0));
        let len = (dot3(n, n)).sqrt();
        let n = if len > 0.0 {
            [n[0] / len, n[1] / len, n[2] / len]
        } else {
            [0.0, 0.0, 0.0]
        };
        let d = -dot3(n, v0);
        (n, d)
    }

    fn build_layer(verts: &[f32], tris: &[i32]) -> (Vec<f32>, Vec<f32>, TriGrid2D) {
        let num_tris = tris.len() / 3;
        let mut normals = Vec::with_capacity(num_tris * 3);
        let mut dists = Vec::with_capacity(num_tris);
        for t in 0..num_tris {
            let (n, d) = tri_plane_from_verts(
                verts,
                tris[t * 3] as usize,
                tris[t * 3 + 1] as usize,
                tris[t * 3 + 2] as usize,
            );
            normals.extend_from_slice(&n);
            dists.push(d);
        }
        let grid = TriGrid2D::build_from_arrays(verts, tris, &normals, &dists).unwrap();
        (normals, dists, grid)
    }

    #[test]
    fn grid_matches_linear_oracle_across_tilted_tile_and_shared_edges() {
        // 4x4 quad mesh (32 CCW triangles) with sloped terrain `z = 0.25*x + 0.5*y + 1.0`.
        let mut verts = Vec::new();
        for iy in 0..=4 {
            for ix in 0..=4 {
                let x = ix as f32 * 2.5;
                let y = iy as f32 * 2.5;
                let z = 0.25 * x + 0.5 * y + 1.0;
                verts.extend_from_slice(&[x, y, z]);
            }
        }
        let mut tris = Vec::new();
        for iy in 0..4 {
            for ix in 0..4 {
                let a = (iy * 5 + ix) as i32;
                let b = a + 1;
                let c = a + 5;
                let d = c + 1;
                // CCW winding in XY.
                tris.extend_from_slice(&[a, b, d]);
                tris.extend_from_slice(&[a, d, c]);
            }
        }
        let (normals, dists, walk) = build_layer(&verts, &tris);
        let grid = TileWalkGrid::new(walk, TriGrid2D::empty());

        // Dense sample grid including exact shared edges, vertices, cell borders, and outside points.
        for sy in -2..=42 {
            for sx in -2..=42 {
                let px = sx as f32 * 0.25;
                let py = sy as f32 * 0.25;
                let expected_tri = brute_find_triangle(&verts, &tris, px, py);
                let got_tri = grid.find_walkable_triangle(px, py);
                assert_eq!(got_tri, expected_tri, "mismatch at ({px}, {py})");

                let got_h = grid.compute_height(px, py);
                if expected_tri >= 0 {
                    let idx = expected_tri as usize;
                    let expected_h = plane_height_at_point(
                        normals[idx * 3],
                        normals[idx * 3 + 1],
                        normals[idx * 3 + 2],
                        dists[idx],
                        px,
                        py,
                    );
                    assert!(
                        (got_h - expected_h).abs() < 1e-5,
                        "height mismatch at ({px}, {py}): got {got_h}, expected {expected_h}"
                    );
                    let analytical = 0.25 * px + 0.5 * py + 1.0;
                    assert!((got_h - analytical).abs() < 1e-4);
                } else {
                    assert_eq!(got_h, 0.0);
                }
            }
        }
    }

    #[test]
    fn walkable_takes_priority_over_denied_and_denied_fallback_works() {
        // Walkable triangle on left half x in [0, 5], z = 2.0.
        let w_verts = [0.0, 0.0, 2.0, 5.0, 0.0, 2.0, 0.0, 5.0, 2.0];
        let w_tris = [0, 1, 2];
        let (_, _, walk) = build_layer(&w_verts, &w_tris);

        // Denied triangle covering full square [0, 10] x [0, 10] at z = 7.5.
        let d_verts = [
            0.0, 0.0, 7.5, 10.0, 0.0, 7.5, 10.0, 10.0, 7.5, 0.0, 10.0, 7.5,
        ];
        let d_tris = [0, 1, 2, 0, 2, 3];
        let (_, _, denied) = build_layer(&d_verts, &d_tris);

        let grid = TileWalkGrid::new(walk, denied);
        // Inside both -> walkable wins.
        assert_eq!(grid.find_walkable_triangle(1.0, 1.0), 0);
        assert!((grid.compute_height(1.0, 1.0) - 2.0).abs() < 1e-5);

        // Outside walkable, inside denied -> denied height returned, find_walkable returns -1.
        assert_eq!(grid.find_walkable_triangle(8.0, 8.0), -1);
        assert!((grid.compute_height(8.0, 8.0) - 7.5).abs() < 1e-5);

        // Outside both -> 0.0.
        assert_eq!(grid.compute_height(12.0, 12.0), 0.0);
    }

    #[test]
    fn overflow_straddling_and_degenerate_triangles_and_nan_inputs() {
        // Triangle 0: degenerate zero-area collinear line along y = 1.0 (nz = 0 -> height 0).
        // Triangle 1: straddles tile border x in [-2.0, 3.0], y in [-1.0, 4.0], z = 3.5.
        // Triangle 2: entirely outside [0, 10], x in [12.0, 15.0], y in [12.0, 15.0], z = 9.0.
        let verts = [
            0.0, 1.0, 1.0, 2.0, 1.0, 1.0, 4.0, 1.0, 1.0, // 0, 1, 2 degenerate
            -2.0, -1.0, 3.5, 3.0, -1.0, 3.5, -2.0, 4.0, 3.5, // 3, 4, 5 straddling
            12.0, 12.0, 9.0, 15.0, 12.0, 9.0, 12.0, 15.0, 9.0, // 6, 7, 8 outside
        ];
        let tris = [0, 1, 2, 3, 4, 5, 6, 7, 8];
        let (_, _, walk) = build_layer(&verts, &tris);
        let grid = TileWalkGrid::new(walk, TriGrid2D::empty());

        // Inside straddling triangle, both inside [0, 10] and outside [0, 10].
        assert_eq!(grid.find_walkable_triangle(0.5, 0.5), 1);
        assert!((grid.compute_height(0.5, 0.5) - 3.5).abs() < 1e-5);
        assert_eq!(grid.find_walkable_triangle(-1.0, -0.5), 1);
        assert!((grid.compute_height(-1.0, -0.5) - 3.5).abs() < 1e-5);

        // Inside wholly-outside triangle.
        assert_eq!(grid.find_walkable_triangle(12.5, 12.5), 2);
        assert!((grid.compute_height(12.5, 12.5) - 9.0).abs() < 1e-5);

        // NaN and Inf queries safely miss without panicking.
        assert_eq!(grid.find_walkable_triangle(f32::NAN, 1.0), -1);
        assert_eq!(grid.find_walkable_triangle(1.0, f32::NAN), -1);
        assert_eq!(grid.compute_height(f32::INFINITY, 0.0), 0.0);
        assert_eq!(grid.compute_height(f32::NEG_INFINITY, f32::NAN), 0.0);
    }

    #[test]
    fn oob_vertex_indices_are_skipped_without_panic() {
        let verts = [0.0, 0.0, 4.0, 2.0, 0.0, 4.0, 0.0, 2.0, 4.0];
        // Tri 0 has OOB index 99, Tri 1 has negative index -1, Tri 2 is valid (index 2!).
        let tris = [0, 99, 2, -1, 1, 2, 0, 1, 2];
        let normals = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
        let dists = [-4.0, -4.0, -4.0];
        let walk = TriGrid2D::build_from_arrays(&verts, &tris, &normals, &dists).unwrap();
        // Original engine triangle index 2 must be preserved!
        assert_eq!(walk.find_triangle(0.5, 0.5), 2);
        assert!((walk.height_at(0.5, 0.5).unwrap() - 4.0).abs() < 1e-5);
    }

    #[test]
    fn iterative_aabb_matches_recursive_one_way_and_handles_cycles() {
        // Two stacked horizontal triangles at z = 5.0 (tri 0) and z = 2.0 (tri 1).
        let verts = [
            0.0, 0.0, 5.0, 10.0, 0.0, 5.0, 0.0, 10.0, 5.0, // tri 0 (z = 5)
            0.0, 0.0, 2.0, 10.0, 0.0, 2.0, 0.0, 10.0, 2.0, // tri 1 (z = 2)
        ];
        let tris = [0, 1, 2, 3, 4, 5];
        let mats = [1, 1]; // bit 1

        let nodes = [
            FlatAabbNode {
                bmin: [0.0, 0.0, 2.0],
                bmax: [10.0, 10.0, 5.0],
                topo: FlatAabbTopo {
                    leaf_face: -1,
                    leaf_list: 0,
                    split_plane_bits: 0x04,
                    left: 1,
                    right: 2,
                },
            },
            FlatAabbNode {
                bmin: [0.0, 0.0, 5.0],
                bmax: [10.0, 10.0, 5.0],
                topo: FlatAabbTopo {
                    leaf_face: 0,
                    leaf_list: 0,
                    split_plane_bits: 0,
                    left: -1,
                    right: -1,
                },
            },
            FlatAabbNode {
                bmin: [0.0, 0.0, 2.0],
                bmax: [10.0, 10.0, 2.0],
                topo: FlatAabbTopo {
                    leaf_face: 1,
                    leaf_list: 0,
                    split_plane_bits: 0,
                    left: -1,
                    right: -1,
                },
            },
        ];

        // Ray going down from z = 10 to z = 0: hits front face of tri 0 (z = 5), shrinks end to z = 5,
        // so tri 1 (z = 2) is then culled by the shrunk segment!
        let mut end = [1.0, 1.0, 0.0];
        let hits = traverse_aabb_one_way(&nodes, 0, &verts, &tris, &mats, 0x04, 1 << 1, [1.0, 1.0, 10.0], &mut end);
        assert_eq!(hits, 1);
        assert!((end[2] - 5.0).abs() < 1e-5);

        // Ray going UP from z = 0 to z = 10: back-face culled by one-way polyhit!
        let mut end_up = [1.0, 1.0, 10.0];
        let hits_up = traverse_aabb_one_way(&nodes, 0, &verts, &tris, &mats, 0x04, 1 << 1, [1.0, 1.0, 0.0], &mut end_up);
        assert_eq!(hits_up, 0);

        // Cyclic AABB tree terminates cleanly without stack overflow or infinite loop!
        let cyclic = [
            FlatAabbNode {
                bmin: [0.0, 0.0, 0.0],
                bmax: [10.0, 10.0, 10.0],
                topo: FlatAabbTopo {
                    leaf_face: -1,
                    leaf_list: 0,
                    split_plane_bits: 1,
                    left: 1,
                    right: 0,
                },
            },
            FlatAabbNode {
                bmin: [0.0, 0.0, 0.0],
                bmax: [10.0, 10.0, 10.0],
                topo: FlatAabbTopo {
                    leaf_face: -1,
                    leaf_list: 0,
                    split_plane_bits: 1,
                    left: 0,
                    right: 1,
                },
            },
        ];
        let mut end_cyc = [1.0, 1.0, 0.0];
        let hits_cyc = traverse_aabb_one_way(&cyclic, 0, &verts, &tris, &mats, 1, 1 << 1, [1.0, 1.0, 10.0], &mut end_cyc);
        assert_eq!(hits_cyc, 0);
    }

    #[test]
    fn wok_parser_validates_counts_indices_and_crlf() {
        let valid_wok = b"beginwalkmeshgeom ttr01_a01_01\r\n\
            verts 3\r\n\
            0.0 0.0 1.0\r\n\
            10.0 0.0 1.0\r\n\
            0.0 10.0 1.0\r\n\
            faces 1\r\n\
            0 1 2 -1 -1 -1 0 1\r\n\
            aabb 0.0 0.0 1.0 10.0 10.0 1.0 0 0\r\n\
            endwalkmeshgeom\r";
        let parsed = parse_wok_ascii(valid_wok).unwrap();
        assert_eq!(parsed.verts.len(), 9);
        assert_eq!(parsed.face_indices, [0, 1, 2]);
        assert_eq!(parsed.face_materials, [1]);
        assert_eq!(parsed.aabb.len(), 1);

        // Negative vertex count rejected.
        assert_eq!(parse_wok_ascii(b"verts -5\n"), Err(WokParseError::InvalidCount));
        // Huge vertex count rejected (overflow prevention).
        assert_eq!(parse_wok_ascii(b"verts 999999999\n"), Err(WokParseError::InvalidCount));
        // OOB vertex index in face rejected.
        let bad_face = b"verts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 5 -1 -1 -1 0 1\n";
        assert_eq!(parse_wok_ascii(bad_face), Err(WokParseError::InvalidVertexIndex));
        // OOB leaf face index in AABB rejected.
        let bad_aabb = b"verts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 -1 -1 -1 0 1\naabb 0 0 0 1 1 1 5 0\n";
        assert_eq!(parse_wok_ascii(bad_aabb), Err(WokParseError::InvalidAabbLeaf));
        // Trailing bare `\r` handled without underflow or OOB read.
        assert!(parse_wok_ascii(b"\r").is_ok());
    }

    #[test]
    fn collect_aabb_leaves_respects_split_direction_and_caps_budget() {
        let topo = [
            FlatAabbTopo {
                leaf_face: -1,
                leaf_list: 0,
                split_plane_bits: 0x02,
                left: 1,
                right: 2,
            },
            FlatAabbTopo {
                leaf_face: 3,
                leaf_list: 0,
                split_plane_bits: 0,
                left: -1,
                right: -1,
            },
            FlatAabbTopo {
                leaf_face: 7,
                leaf_list: 0,
                split_plane_bits: 0,
                left: -1,
                right: -1,
            },
        ];
        let bmin = [BitsVec3::from_f32([0.0, 0.0, 0.0]); 3];
        let bmax = [BitsVec3::from_f32([10.0, 10.0, 10.0]); 3];
        let start = BitsVec3::from_f32([5.0, 5.0, 9.0]);
        let end = BitsVec3::from_f32([5.0, 5.0, 1.0]);

        // Matching split bit -> left leaf (3) before right leaf (7).
        let mut out = [0u32; 4];
        let r1 = collect_aabb_leaves_ordered(&topo, &bmin, &bmax, 0, 0x02, start, end, 10, &mut out);
        assert_eq!(r1.leaf_count, 2);
        assert_eq!(&out[..2], &[3, 7]);

        // Non-matching split bit -> right leaf (7) before left leaf (3).
        let r2 = collect_aabb_leaves_ordered(&topo, &bmin, &bmax, 0, 0x01, start, end, 10, &mut out);
        assert_eq!(r2.leaf_count, 2);
        assert_eq!(&out[..2], &[7, 3]);
    }

    /// Independent recursive oracle mirroring `CNWTileSurfaceMesh::CheckAABBNodeOneWay`.
    #[allow(clippy::too_many_arguments)]
    fn recursive_aabb_oracle(
        nodes: &[FlatAabbNode],
        idx: i32,
        walk_verts: &[f32],
        walk_indices: &[i32],
        walk_materials: &[i32],
        denied_verts: &[f32],
        denied_indices: &[i32],
        denied_materials: &[i32],
        dir_mask: u32,
        los_mask: u32,
        start: [f32; 3],
        end: &mut [f32; 3],
        depth: usize,
    ) -> i32 {
        if idx < 0 || (idx as usize) >= nodes.len() || depth > 64 {
            return 0;
        }
        let node = nodes[idx as usize];
        if !box_intersect_segment(start, *end, node.bmin, node.bmax) {
            return 0;
        }
        if node.topo.leaf_face >= 0 {
            let face = node.topo.leaf_face as usize;
            let (verts, tris, mats) = if node.topo.leaf_list == 0 {
                (walk_verts, walk_indices, walk_materials)
            } else {
                (denied_verts, denied_indices, denied_materials)
            };
            if face >= mats.len() || face * 3 + 2 >= tris.len() {
                return 0;
            }
            let bit = 1u32 << ((mats[face] as u32) & 31);
            if (bit & los_mask) == 0 {
                return 0;
            }
            let i0 = tris[face * 3] as usize;
            let i1 = tris[face * 3 + 1] as usize;
            let i2 = tris[face * 3 + 2] as usize;
            let v0 = [verts[i0 * 3], verts[i0 * 3 + 1], verts[i0 * 3 + 2]];
            let v1 = [verts[i1 * 3], verts[i1 * 3 + 1], verts[i1 * 3 + 2]];
            let v2 = [verts[i2 * 3], verts[i2 * 3 + 1], verts[i2 * 3 + 2]];
            return i32::from(polyhit_tri(v0, v1, v2, start, end));
        }
        let (first, second) = if (node.topo.split_plane_bits & dir_mask) != 0 {
            (node.topo.left, node.topo.right)
        } else {
            (node.topo.right, node.topo.left)
        };
        let h1 = recursive_aabb_oracle(
            nodes,
            first,
            walk_verts,
            walk_indices,
            walk_materials,
            denied_verts,
            denied_indices,
            denied_materials,
            dir_mask,
            los_mask,
            start,
            end,
            depth + 1,
        );
        let h2 = recursive_aabb_oracle(
            nodes,
            second,
            walk_verts,
            walk_indices,
            walk_materials,
            denied_verts,
            denied_indices,
            denied_materials,
            dir_mask,
            los_mask,
            start,
            end,
            depth + 1,
        );
        h1 + h2
    }

    #[test]
    fn dual_layer_and_denied_only_aabb_match_recursive_oracle() {
        // Walkable triangle at z = 2.0 (material bit 3), denied wall triangle at z = 6.0 (material bit 5).
        let w_verts = [0.0, 0.0, 2.0, 10.0, 0.0, 2.0, 0.0, 10.0, 2.0];
        let w_tris = [0, 1, 2];
        let w_mats = [3];

        let d_verts = [0.0, 0.0, 6.0, 10.0, 0.0, 6.0, 0.0, 10.0, 6.0];
        let d_tris = [0, 1, 2];
        let d_mats = [5];

        let nodes = [
            FlatAabbNode {
                bmin: [0.0, 0.0, 2.0],
                bmax: [10.0, 10.0, 6.0],
                topo: FlatAabbTopo {
                    leaf_face: -1,
                    leaf_list: 0,
                    split_plane_bits: 0x01,
                    left: 1,
                    right: 2,
                },
            },
            // Left child: walkable triangle at z = 2.0 (farther from start z = 10)
            FlatAabbNode {
                bmin: [0.0, 0.0, 2.0],
                bmax: [10.0, 10.0, 2.0],
                topo: FlatAabbTopo {
                    leaf_face: 0,
                    leaf_list: 0,
                    split_plane_bits: 0,
                    left: -1,
                    right: -1,
                },
            },
            // Right child: denied triangle at z = 6.0 (closer to start z = 10)
            FlatAabbNode {
                bmin: [0.0, 0.0, 6.0],
                bmax: [10.0, 10.0, 6.0],
                topo: FlatAabbTopo {
                    leaf_face: 0,
                    leaf_list: 1,
                    split_plane_bits: 0,
                    left: -1,
                    right: -1,
                },
            },
        ];

        let los_both = (1u32 << 3) | (1u32 << 5);
        // Visit walkable (z=2) first then denied (z=6): BOTH hit, final end shrinks to z = 6.0!
        let mut end_iter = [1.0, 1.0, 0.0];
        let mut end_rec = end_iter;
        let h_iter = traverse_aabb_one_way_layers(
            &nodes,
            0,
            &w_verts,
            &w_tris,
            &w_mats,
            &d_verts,
            &d_tris,
            &d_mats,
            0x01,
            los_both,
            [1.0, 1.0, 10.0],
            &mut end_iter,
        );
        let h_rec = recursive_aabb_oracle(
            &nodes,
            0,
            &w_verts,
            &w_tris,
            &w_mats,
            &d_verts,
            &d_tris,
            &d_mats,
            0x01,
            los_both,
            [1.0, 1.0, 10.0],
            &mut end_rec,
            0,
        );
        assert_eq!(h_iter, 2);
        assert_eq!(h_iter, h_rec);
        assert!((end_iter[2] - 6.0).abs() < 1e-5);
        assert!((end_iter[2] - end_rec[2]).abs() < 1e-6);

        // Visit denied (z=6) first then walkable (z=2): denied shrinks segment to [10, 6], culling z=2 -> 1 hit!
        let mut end_iter2 = [1.0, 1.0, 0.0];
        let mut end_rec2 = end_iter2;
        let h_iter2 = traverse_aabb_one_way_layers(
            &nodes,
            0,
            &w_verts,
            &w_tris,
            &w_mats,
            &d_verts,
            &d_tris,
            &d_mats,
            0x00,
            los_both,
            [1.0, 1.0, 10.0],
            &mut end_iter2,
        );
        let h_rec2 = recursive_aabb_oracle(
            &nodes,
            0,
            &w_verts,
            &w_tris,
            &w_mats,
            &d_verts,
            &d_tris,
            &d_mats,
            0x00,
            los_both,
            [1.0, 1.0, 10.0],
            &mut end_rec2,
            0,
        );
        assert_eq!(h_iter2, 1);
        assert_eq!(h_iter2, h_rec2);
        assert!((end_iter2[2] - 6.0).abs() < 1e-5);

        // Denied-only mesh (zero walkable triangles) still hits denied leaf!
        let mut end_denied_only = [1.0, 1.0, 0.0];
        let h_denied_only = traverse_aabb_one_way_layers(
            &nodes,
            0,
            &[],
            &[],
            &[],
            &d_verts,
            &d_tris,
            &d_mats,
            0x01,
            1u32 << 5,
            [1.0, 1.0, 10.0],
            &mut end_denied_only,
        );
        assert_eq!(h_denied_only, 1);
        assert!((end_denied_only[2] - 6.0).abs() < 1e-5);
    }

    #[test]
    fn edge_cases_nonfinite_planes_overlapping_tiebreak_and_boundaries() {
        // Overlapping triangles: tri 0 has NaN normal (must STILL be found by FindTriangle, with 0.0 height!),
        // tri 1 covers same area with z = 5.0.
        let verts = [
            0.0, 0.0, 1.0, 4.0, 0.0, 1.0, 0.0, 4.0, 1.0,
            0.0, 0.0, 5.0, 4.0, 0.0, 5.0, 0.0, 4.0, 5.0,
        ];
        let tris = [0, 1, 2, 3, 4, 5];
        let normals = [f32::NAN, 0.0, 1.0, 0.0, 0.0, 1.0];
        let dists = [-1.0, -5.0];
        let walk = TriGrid2D::build_from_arrays(&verts, &tris, &normals, &dists).unwrap();
        assert_eq!(walk.find_triangle(1.0, 1.0), 0);
        assert_eq!(walk.height_at(1.0, 1.0), Some(0.0));
        // Negative zero query maps identically to +0.0.
        assert_eq!(walk.find_triangle(-0.0, -0.0), 0);

        // Huge finite vertex coordinates whose edge differences overflow to Inf are safely rejected.
        assert!(WalkTri2D::from_xy(-3e38, 0.0, 3e38, 0.0, 0.0, 3e38).is_none());

        // Box intersection edge cases: start == end inside/outside, zero-thickness box, inverted box, NaN.
        assert!(box_intersect_segment([1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]));
        assert!(!box_intersect_segment([2.0, 1.0, 1.0], [2.0, 1.0, 1.0], [1.0, 1.0, 1.0], [1.0, 1.0, 1.0]));
        assert!(!box_intersect_segment([0.0, 0.0, 0.0], [1.0, 1.0, 1.0], [2.0, 0.0, 0.0], [1.0, 1.0, 1.0]));
        assert!(!box_intersect_segment([f32::NAN, 0.0, 0.0], [1.0, 1.0, 1.0], [0.0, 0.0, 0.0], [1.0, 1.0, 1.0]));

        // validate_wok_counts integer boundaries.
        assert!(validate_wok_counts(0, 0, 0).is_some());
        assert!(validate_wok_counts(i32::MIN, 0, 0).is_none());
        assert!(validate_wok_counts(0, i32::MAX, 0).is_none());
        assert!(validate_wok_counts(MAX_VERTS as i32, MAX_TRIS as i32, MAX_AABB_NODES as i32).is_some());
        assert!(validate_wok_counts(MAX_VERTS as i32 + 1, 0, 0).is_none());
        assert!(validate_wok_counts(0, MAX_TRIS as i32 + 1, 0).is_none());
        assert!(validate_wok_counts(0, 0, MAX_AABB_NODES as i32 + 1).is_none());

        // build_csr_offsets exact boundary at MAX_CELL_REFS and overflow at MAX_CELL_REFS + 1.
        let mut counts = [0u32; GRID_CELLS];
        counts[0] = MAX_CELL_REFS as u32;
        let mut offsets = [0u32; GRID_CELLS + 1];
        assert_eq!(build_csr_offsets(&counts, &mut offsets), Some(MAX_CELL_REFS));
        assert_eq!(offsets[GRID_CELLS], MAX_CELL_REFS as u32);
        counts[1] = 1;
        assert_eq!(build_csr_offsets(&counts, &mut offsets), None);

        // Duplicate `verts` section shrinking vertex count resets stale faces cleanly.
        let dup_verts = b"verts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 -1 -1 -1 0 1\nverts 1\n0 0 0\n";
        let parsed = parse_wok_ascii(dup_verts).unwrap();
        assert_eq!(parsed.verts.len(), 3);
        assert!(parsed.face_indices.is_empty());
        assert!(parsed.aabb.is_empty());
    }

    #[test]
    fn randomized_tri_grid_differential_vs_bruteforce_oracle() {
        let mut rng: u64 = 0x51A7_9C23_4411_7733;
        let mut next_u64 = || {
            rng = rng
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            rng
        };
        let mut rand_f32 = |lo: f32, hi: f32| -> f32 {
            let u = ((next_u64() >> 40) as f32) / ((1u32 << 24) as f32);
            lo + u * (hi - lo)
        };

        let mut verts: Vec<f32> = Vec::new();
        let mut tris: Vec<i32> = Vec::new();
        let mut push_tri = |p0: [f32; 3], p1: [f32; 3], p2: [f32; 3]| {
            let base = (verts.len() / 3) as i32;
            verts.extend_from_slice(&p0);
            verts.extend_from_slice(&p1);
            verts.extend_from_slice(&p2);
            tris.extend_from_slice(&[base, base + 1, base + 2]);
        };

        // Tri 0: zero-area collinear triangle along y = 1.25 (x in [1.0, 5.0]) — queried ON the line!
        push_tri([1.0, 1.25, 2.0], [3.0, 1.25, 2.0], [5.0, 1.25, 2.0]);
        // Tri 1 & 2: exact overlapping CCW triangles (tri 1 must win tie-break over tri 2).
        push_tri([2.0, 2.0, 1.0], [6.0, 2.0, 1.0], [2.0, 6.0, 1.0]);
        push_tri([2.0, 2.0, 5.0], [6.0, 2.0, 5.0], [2.0, 6.0, 5.0]);
        // Tri 3: CW wound triangle (must never match interior points in either oracle or grid).
        push_tri([7.0, 7.0, 3.0], [7.0, 9.0, 3.0], [9.0, 7.0, 3.0]);
        // Tri 4: straddling negative border.
        push_tri([-2.5, -1.5, 4.0], [2.5, -1.5, 4.0], [-2.5, 3.5, 4.0]);
        // Tri 5: wholly outside [0, 10] in negative quadrant.
        push_tri([-8.0, -8.0, 6.0], [-4.0, -8.0, 6.0], [-8.0, -4.0, 6.0]);
        // Tri 6: straddling high tile border (x > 10, y > 10).
        push_tri([8.5, 8.5, 2.5], [12.5, 8.5, 2.5], [8.5, 12.5, 2.5]);

        // Add randomized overlapping, straddling, negative, CCW, and CW triangles.
        let n_rand = if cfg!(miri) { 18usize } else { 70usize };
        for i in 0..n_rand {
            let (cx, cy) = match i % 5 {
                0 => (rand_f32(-3.0, 1.0), rand_f32(-3.0, 11.0)),
                1 => (rand_f32(9.0, 13.0), rand_f32(-2.0, 13.0)),
                _ => (rand_f32(0.0, 10.0), rand_f32(0.0, 10.0)),
            };
            let s = rand_f32(0.2, 2.5);
            let z = rand_f32(-2.0, 8.0);
            if i % 4 == 0 {
                // CW triangle
                push_tri([cx, cy, z], [cx, cy + s, z], [cx + s, cy, z]);
            } else {
                // CCW triangle
                push_tri([cx, cy, z], [cx + s, cy, z], [cx + 0.3 * s, cy + s, z]);
            }
        }

        let (_normals, _dists, grid) = build_layer(&verts, &tris);

        // Query directly ON the zero-area collinear triangle (tri 0): BOTH oracle and grid return 0!
        for px in [1.0f32, 2.5, 3.0, 4.999, 5.0] {
            let exp = brute_find_triangle(&verts, &tris, px, 1.25);
            let got = grid.find_triangle(px, 1.25);
            assert_eq!(got, 0, "collinear on-segment point ({px}, 1.25) expected tri 0");
            assert_eq!(got, exp);
            assert_eq!(grid.height_at(px, 1.25), Some(0.0));
        }

        // Exact cell-boundary queries: k * 0.625 and k * 0.625 +/- 1e-6 for all k in 0..=16.
        let cell_step = TILE_EXTENT / (GRID_N as f32);
        for ky in 0..=GRID_N {
            let base_y = ky as f32 * cell_step;
            for dy in [-1e-6f32, 0.0, 1e-6] {
                let py = base_y + dy;
                // Avoid exact y == 1.25 outside [1, 5] where brute edge test has no AABB guard.
                if (py - 1.25).abs() < 1e-7 {
                    continue;
                }
                for kx in 0..=GRID_N {
                    let base_x = kx as f32 * cell_step;
                    for dx in [-1e-6f32, 0.0, 1e-6] {
                        let px = base_x + dx;
                        let exp = brute_find_triangle(&verts, &tris, px, py);
                        let got = grid.find_triangle(px, py);
                        assert_eq!(got, exp, "cell boundary mismatch at ({px}, {py})");
                    }
                }
            }
        }

        // Randomized query points covering negative, interior, straddling, and outside regions.
        let n_queries = if cfg!(miri) { 80usize } else { 400usize };
        for q in 0..n_queries {
            let px = rand_f32(-9.0, 14.0);
            let py = rand_f32(-9.0, 14.0);
            if (py - 1.25).abs() < 1e-7 {
                continue;
            }
            let exp = brute_find_triangle(&verts, &tris, px, py);
            let got = grid.find_triangle(px, py);
            assert_eq!(got, exp, "random query {q} mismatch at ({px}, {py})");
        }
    }

    #[test]
    fn randomized_deep_dual_layer_aabb_matches_recursive_oracle() {
        let mut rng: u64 = 0xAABB_CCDD_1029_3847;
        fn next_u64_fn(state: &mut u64) -> u64 {
            *state = state
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            *state
        }
        fn rand_f32_fn(state: &mut u64, lo: f32, hi: f32) -> f32 {
            let u = ((next_u64_fn(state) >> 40) as f32) / ((1u32 << 24) as f32);
            lo + u * (hi - lo)
        }

        #[derive(Clone, Copy)]
        struct LeafSpec {
            bmin: [f32; 3],
            bmax: [f32; 3],
            face: i32,
            list: i32,
        }

        fn build_tree(
            leaves: &mut [LeafSpec],
            nodes: &mut Vec<FlatAabbNode>,
            depth: usize,
            max_skew_depth: usize,
            next_u64: &mut impl FnMut() -> u64,
        ) -> usize {
            if leaves.len() == 1 {
                let lf = leaves[0];
                let idx = nodes.len();
                nodes.push(FlatAabbNode {
                    bmin: lf.bmin,
                    bmax: lf.bmax,
                    topo: FlatAabbTopo {
                        leaf_face: lf.face,
                        leaf_list: lf.list,
                        split_plane_bits: 0,
                        left: -1,
                        right: -1,
                    },
                });
                return idx;
            }
            let axis = (next_u64() % 3) as usize;
            leaves.sort_by(|a, b| {
                let ca = a.bmin[axis] + a.bmax[axis];
                let cb = b.bmin[axis] + b.bmax[axis];
                ca.total_cmp(&cb)
            });
            // Skew splits along the first branch to exercise genuine tree depths up to 16.
            let mid = if depth < max_skew_depth && leaves.len() > 2 && (next_u64() & 1) == 0 {
                1
            } else {
                leaves.len() / 2
            };
            let idx = nodes.len();
            nodes.push(FlatAabbNode {
                bmin: [0.0; 3],
                bmax: [0.0; 3],
                topo: FlatAabbTopo {
                    leaf_face: -1,
                    leaf_list: 0,
                    split_plane_bits: 1u32 << axis,
                    left: -1,
                    right: -1,
                },
            });
            let (left_slice, right_slice) = leaves.split_at_mut(mid);
            let l_idx = build_tree(left_slice, nodes, depth + 1, max_skew_depth, next_u64);
            let r_idx = build_tree(right_slice, nodes, depth + 1, max_skew_depth, next_u64);
            let lb = nodes[l_idx];
            let rb = nodes[r_idx];
            nodes[idx].bmin = [
                min_f32(lb.bmin[0], rb.bmin[0]),
                min_f32(lb.bmin[1], rb.bmin[1]),
                min_f32(lb.bmin[2], rb.bmin[2]),
            ];
            nodes[idx].bmax = [
                max_f32(lb.bmax[0], rb.bmax[0]),
                max_f32(lb.bmax[1], rb.bmax[1]),
                max_f32(lb.bmax[2], rb.bmax[2]),
            ];
            nodes[idx].topo.left = l_idx as i32;
            nodes[idx].topo.right = r_idx as i32;
            idx
        }

        fn tree_depth(nodes: &[FlatAabbNode], idx: i32) -> usize {
            if idx < 0 || (idx as usize) >= nodes.len() {
                return 0;
            }
            let n = nodes[idx as usize];
            if n.topo.leaf_face >= 0 {
                return 1;
            }
            let dl = tree_depth(nodes, n.topo.left);
            let dr = tree_depth(nodes, n.topo.right);
            1 + if dl > dr { dl } else { dr }
        }

        let cases = if cfg!(miri) { 4usize } else { 10usize };
        for case_idx in 0..cases {
            let n_leaves = if cfg!(miri) {
                12 + (case_idx % 6)
            } else {
                18 + case_idx * 4
            };
            let mut w_verts = Vec::new();
            let mut w_tris = Vec::new();
            let mut w_mats = Vec::new();
            let mut d_verts = Vec::new();
            let mut d_tris = Vec::new();
            let mut d_mats = Vec::new();
            let mut leaves = Vec::with_capacity(n_leaves);

            for i in 0..n_leaves {
                let cx = rand_f32_fn(&mut rng, 0.0, 10.0);
                let cy = rand_f32_fn(&mut rng, 0.0, 10.0);
                let cz = rand_f32_fn(&mut rng, 0.0, 10.0);
                let sz = rand_f32_fn(&mut rng, 0.5, 3.0);
                // Mix zero-thickness horizontal, zero-thickness vertical, and sloped triangles.
                let (v0, v1, v2) = match i % 3 {
                    0 => ([cx, cy, cz], [cx + sz, cy, cz], [cx, cy + sz, cz]),
                    1 => ([cx, cy, cz], [cx, cy + sz, cz], [cx, cy, cz + sz]),
                    _ => ([cx, cy, cz], [cx + sz, cy, cz + 0.5 * sz], [cx, cy + sz, cz - 0.3 * sz]),
                };
                let bmin = [
                    min_f32(v0[0], min_f32(v1[0], v2[0])),
                    min_f32(v0[1], min_f32(v1[1], v2[1])),
                    min_f32(v0[2], min_f32(v1[2], v2[2])),
                ];
                let bmax = [
                    max_f32(v0[0], max_f32(v1[0], v2[0])),
                    max_f32(v0[1], max_f32(v1[1], v2[1])),
                    max_f32(v0[2], max_f32(v1[2], v2[2])),
                ];
                let mat = (next_u64_fn(&mut rng) % 8) as i32;
                if (i & 1) == 0 {
                    let face = w_mats.len() as i32;
                    let vb = (w_verts.len() / 3) as i32;
                    w_verts.extend_from_slice(&v0);
                    w_verts.extend_from_slice(&v1);
                    w_verts.extend_from_slice(&v2);
                    w_tris.extend_from_slice(&[vb, vb + 1, vb + 2]);
                    w_mats.push(mat);
                    leaves.push(LeafSpec { bmin, bmax, face, list: 0 });
                } else {
                    let face = d_mats.len() as i32;
                    let vb = (d_verts.len() / 3) as i32;
                    d_verts.extend_from_slice(&v0);
                    d_verts.extend_from_slice(&v1);
                    d_verts.extend_from_slice(&v2);
                    d_tris.extend_from_slice(&[vb, vb + 1, vb + 2]);
                    d_mats.push(mat);
                    leaves.push(LeafSpec { bmin, bmax, face, list: 1 });
                }
            }

            let mut nodes = Vec::new();
            let root = {
                let mut next_u64 = || next_u64_fn(&mut rng);
                build_tree(&mut leaves, &mut nodes, 0, 15, &mut next_u64)
            };
            let d = tree_depth(&nodes, root as i32);
            assert!(d >= 4 && d <= 32, "unexpected tree depth {d}");

            let n_rays = if cfg!(miri) { 12usize } else { 40usize };
            for r in 0..n_rays {
                let (start, end_init) = match r % 4 {
                    0 => {
                        // Axis-parallel Z ray downward
                        let x = rand_f32_fn(&mut rng, 0.0, 10.0);
                        let y = rand_f32_fn(&mut rng, 0.0, 10.0);
                        ([x, y, 12.0], [x, y, -2.0])
                    }
                    1 => {
                        // Axis-parallel X ray
                        let y = rand_f32_fn(&mut rng, 0.0, 10.0);
                        let z = rand_f32_fn(&mut rng, 0.0, 10.0);
                        ([-2.0, y, z], [12.0, y, z])
                    }
                    2 => {
                        // Axis-parallel Y ray
                        let x = rand_f32_fn(&mut rng, 0.0, 10.0);
                        let z = rand_f32_fn(&mut rng, 0.0, 10.0);
                        ([x, -2.0, z], [x, 12.0, z])
                    }
                    _ => (
                        [
                            rand_f32_fn(&mut rng, -1.0, 11.0),
                            rand_f32_fn(&mut rng, -1.0, 11.0),
                            rand_f32_fn(&mut rng, -1.0, 11.0),
                        ],
                        [
                            rand_f32_fn(&mut rng, -1.0, 11.0),
                            rand_f32_fn(&mut rng, -1.0, 11.0),
                            rand_f32_fn(&mut rng, -1.0, 11.0),
                        ],
                    ),
                };
                let dir_mask = (next_u64_fn(&mut rng) & 0x7) as u32;
                let los_mask = (next_u64_fn(&mut rng) as u32) | 0x01;

                let mut end_rec = end_init;
                let mut end_iter = end_init;
                let mut end_chk = end_init;

                let h_rec = recursive_aabb_oracle(
                    &nodes,
                    root as i32,
                    &w_verts,
                    &w_tris,
                    &w_mats,
                    &d_verts,
                    &d_tris,
                    &d_mats,
                    dir_mask,
                    los_mask,
                    start,
                    &mut end_rec,
                    0,
                );
                let h_iter = traverse_aabb_one_way_layers(
                    &nodes,
                    root,
                    &w_verts,
                    &w_tris,
                    &w_mats,
                    &d_verts,
                    &d_tris,
                    &d_mats,
                    dir_mask,
                    los_mask,
                    start,
                    &mut end_iter,
                );
                let res_chk = traverse_aabb_one_way_layers_checked(
                    &nodes,
                    root,
                    &w_verts,
                    &w_tris,
                    &w_mats,
                    &d_verts,
                    &d_tris,
                    &d_mats,
                    dir_mask,
                    los_mask,
                    start,
                    &mut end_chk,
                );
                assert_eq!(res_chk.truncated, 0);
                assert_eq!(res_chk.stack_overflowed, 0);
                assert_eq!(res_chk.budget_exhausted, 0);
                assert_eq!(h_iter, h_rec, "case={case_idx} ray={r} hit count mismatch");
                assert_eq!(res_chk.hits, h_rec);
                for axis in 0..3 {
                    assert!(
                        (end_iter[axis] - end_rec[axis]).abs() < 1e-6,
                        "case={case_idx} ray={r} axis={axis} end mismatch: {:?} vs {:?}",
                        end_iter,
                        end_rec
                    );
                    assert_eq!(end_chk[axis].to_bits(), end_iter[axis].to_bits());
                }
            }
        }
    }

    #[test]
    fn adversarial_box_intersect_segment_extreme_subnormal_and_axis_parallel() {
        // Extreme segment whose f32 delta (-6e38) overflows to -Inf and used to yield 0.0 * Inf = NaN false hit!
        assert!(!box_intersect_segment(
            [3e38, 0.0, 0.0],
            [-3e38, 0.0, 0.0],
            [-3.2e38, -1.0, -1.0],
            [-3.1e38, 1.0, 1.0],
        ));
        assert!(!box_intersect_segment(
            [3e38, 0.0, 0.0],
            [-3e38, 0.0, 0.0],
            [3.1e38, -1.0, -1.0],
            [3.2e38, 1.0, 1.0],
        ));
        assert!(box_intersect_segment(
            [3e38, 0.0, 0.0],
            [-3e38, 0.0, 0.0],
            [-1.0, -1.0, -1.0],
            [1.0, 1.0, 1.0],
        ));

        // Subnormal delta d = 1e-40 with s == lo (used to cause 0.0 / 1e-40 or 0.0 * Inf = NaN in f32!)
        assert!(box_intersect_segment(
            [0.0, 0.5, 0.5],
            [1e-40, 0.5, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ));
        assert!(!box_intersect_segment(
            [0.0, 0.5, 0.5],
            [1e-40, 0.5, 0.5],
            [1.0, 0.0, 0.0],
            [2.0, 1.0, 1.0],
        ));
        // Negative subnormal delta starting on upper face hi
        assert!(box_intersect_segment(
            [1.0, 0.5, 0.5],
            [1.0 - f32::from_bits(1), 0.5, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ));
        assert!(box_intersect_segment(
            [0.0, 0.5, 0.5],
            [f32::from_bits(1), 0.5, 0.5],
            [0.0, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ));
        assert!(!box_intersect_segment(
            [0.0, 0.5, 0.5],
            [f32::from_bits(1), 0.5, 0.5],
            [0.5, 0.0, 0.0],
            [1.0, 1.0, 1.0],
        ));

        // Axis-parallel rays along all 3 axes: strictly inside, on min/max boundary faces, and strictly outside.
        let bmin = [1.0, 2.0, 3.0];
        let bmax = [4.0, 5.0, 6.0];
        // X-parallel
        assert!(box_intersect_segment([0.0, 3.5, 4.5], [10.0, 3.5, 4.5], bmin, bmax));
        assert!(box_intersect_segment([0.0, 2.0, 3.0], [10.0, 2.0, 3.0], bmin, bmax));
        assert!(box_intersect_segment([0.0, 5.0, 6.0], [10.0, 5.0, 6.0], bmin, bmax));
        assert!(!box_intersect_segment([0.0, 1.999999, 4.5], [10.0, 1.999999, 4.5], bmin, bmax));
        assert!(!box_intersect_segment([0.0, 5.000001, 4.5], [10.0, 5.000001, 4.5], bmin, bmax));
        // Y-parallel
        assert!(box_intersect_segment([2.5, 0.0, 4.5], [2.5, 10.0, 4.5], bmin, bmax));
        assert!(box_intersect_segment([1.0, 0.0, 6.0], [1.0, 10.0, 6.0], bmin, bmax));
        assert!(!box_intersect_segment([0.999999, 0.0, 4.5], [0.999999, 10.0, 4.5], bmin, bmax));
        assert!(!box_intersect_segment([4.000001, 0.0, 4.5], [4.000001, 10.0, 4.5], bmin, bmax));
        // Z-parallel
        assert!(box_intersect_segment([2.5, 3.5, 0.0], [2.5, 3.5, 10.0], bmin, bmax));
        assert!(box_intersect_segment([4.0, 5.0, 0.0], [4.0, 5.0, 10.0], bmin, bmax));
        assert!(!box_intersect_segment([2.5, 3.5, 0.0], [2.5, 3.5, 2.999999], bmin, bmax));
        assert!(!box_intersect_segment([2.5, 3.5, 6.000001], [2.5, 3.5, 10.0], bmin, bmax));
    }

    #[test]
    fn aabb_traversal_exercises_budget_exhaustion_stack_overflow_and_leaf_saturation() {
        // 1. Cyclic graph -> budget_exhausted == 1 on BOTH leaf collector and checked ray traversal.
        let cyc_topo = [
            FlatAabbTopo { leaf_face: -1, leaf_list: 0, split_plane_bits: 1, left: 1, right: 0 },
            FlatAabbTopo { leaf_face: -1, leaf_list: 0, split_plane_bits: 1, left: 0, right: 1 },
        ];
        let cyc_bmin = [BitsVec3::from_f32([0.0, 0.0, 0.0]); 2];
        let cyc_bmax = [BitsVec3::from_f32([10.0, 10.0, 10.0]); 2];
        let mut out = [0u32; 8];
        let r_cyc = collect_aabb_leaves_ordered(
            &cyc_topo,
            &cyc_bmin,
            &cyc_bmax,
            0,
            1,
            BitsVec3::from_f32([5.0, 5.0, 9.0]),
            BitsVec3::from_f32([5.0, 5.0, 1.0]),
            4,
            &mut out,
        );
        assert_eq!(r_cyc.budget_exhausted, 1);
        assert_eq!(r_cyc.visited_nodes, 4);
        assert!(r_cyc.is_truncated());

        let cyc_nodes = [
            FlatAabbNode { bmin: [0.0; 3], bmax: [10.0; 3], topo: cyc_topo[0] },
            FlatAabbNode { bmin: [0.0; 3], bmax: [10.0; 3], topo: cyc_topo[1] },
        ];
        let dummy_v = [0.0, 0.0, 5.0, 10.0, 0.0, 5.0, 0.0, 10.0, 5.0];
        let dummy_i = [0, 1, 2];
        let dummy_m = [0];
        let mut end = [1.0, 1.0, 0.0];
        let ray_cyc = traverse_aabb_one_way_layers_checked(
            &cyc_nodes,
            0,
            &dummy_v,
            &dummy_i,
            &dummy_m,
            &[],
            &[],
            &[],
            1,
            1,
            [1.0, 1.0, 10.0],
            &mut end,
        );
        assert_eq!(ray_cyc.budget_exhausted, 1);
        assert_eq!(ray_cyc.truncated, 1);
        assert_eq!(ray_cyc.visited_nodes, 4);

        // 2. Deep binary spine (depth MAX_AABB_STACK + 8 = 136): each internal node pushes right
        //    leaf sibling then left spine child, overflowing the 128-slot stack!
        let spine_depth = MAX_AABB_STACK + 8;
        let mut deep_topo = Vec::with_capacity(spine_depth * 2 + 1);
        let mut deep_nodes = Vec::with_capacity(spine_depth * 2 + 1);
        for level in 0..spine_depth {
            let next_spine = (level + 1) as i32;
            let leaf_node = (spine_depth + 1 + level) as i32;
            let topo = FlatAabbTopo {
                leaf_face: -1,
                leaf_list: 0,
                split_plane_bits: 1,
                left: next_spine,
                right: leaf_node,
            };
            deep_topo.push(topo);
            deep_nodes.push(FlatAabbNode { bmin: [0.0; 3], bmax: [10.0; 3], topo });
        }
        // Terminal leaf at end of spine (index spine_depth) + sibling leaves
        for f in 0..(spine_depth + 1) {
            let topo = FlatAabbTopo {
                leaf_face: (f % 4) as i32,
                leaf_list: 0,
                split_plane_bits: 0,
                left: -1,
                right: -1,
            };
            deep_topo.push(topo);
            deep_nodes.push(FlatAabbNode { bmin: [0.0; 3], bmax: [10.0; 3], topo });
        }
        let deep_bmin = vec![BitsVec3::from_f32([0.0; 3]); deep_topo.len()];
        let deep_bmax = vec![BitsVec3::from_f32([10.0; 3]); deep_topo.len()];
        let mut deep_out = [0u32; 16];
        let r_ovf = collect_aabb_leaves_ordered(
            &deep_topo,
            &deep_bmin,
            &deep_bmax,
            0,
            1, // left_first -> pushes right sibling (accumulates >128 on stack) then left spine
            BitsVec3::from_f32([5.0, 5.0, 9.0]),
            BitsVec3::from_f32([5.0, 5.0, 1.0]),
            4,
            &mut deep_out,
        );
        assert_eq!(r_ovf.stack_overflowed, 1);
        assert!(r_ovf.is_truncated());

        let mut end_ovf = [1.0, 1.0, 0.0];
        let ray_ovf = traverse_aabb_one_way_layers_checked(
            &deep_nodes,
            0,
            &dummy_v,
            &dummy_i,
            &dummy_m,
            &[],
            &[],
            &[],
            1,
            0, // mask 0 so leaves don't shrink ray
            [1.0, 1.0, 10.0],
            &mut end_ovf,
        );
        assert_eq!(ray_ovf.stack_overflowed, 1);
        assert_eq!(ray_ovf.truncated, 1);

        // 3. `out_leaves` saturation on a balanced 8-leaf tree into a 3-slot output buffer.
        let mut sat_topo = Vec::with_capacity(15);
        for i in 0..7 {
            sat_topo.push(FlatAabbTopo {
                leaf_face: -1,
                leaf_list: 0,
                split_plane_bits: 1,
                left: (2 * i + 1) as i32,
                right: (2 * i + 2) as i32,
            });
        }
        for f in 0..8 {
            sat_topo.push(FlatAabbTopo {
                leaf_face: f as i32,
                leaf_list: 0,
                split_plane_bits: 0,
                left: -1,
                right: -1,
            });
        }
        let sat_bmin = vec![BitsVec3::from_f32([0.0; 3]); 15];
        let sat_bmax = vec![BitsVec3::from_f32([10.0; 3]); 15];
        let mut small_out = [99u32; 3];
        let r_sat = collect_aabb_leaves_ordered(
            &sat_topo,
            &sat_bmin,
            &sat_bmax,
            0,
            1,
            BitsVec3::from_f32([5.0, 5.0, 9.0]),
            BitsVec3::from_f32([5.0, 5.0, 1.0]),
            8,
            &mut small_out,
        );
        assert_eq!(r_sat.leaf_count, 3);
        assert_eq!(small_out, [0, 1, 2]);
        assert_eq!(r_sat.stack_overflowed, 0);
        assert_eq!(r_sat.budget_exhausted, 0);
        assert!(!r_sat.is_truncated());
    }

    #[test]
    fn adversarial_wok_parser_and_subnormal_plane_height() {
        let header = "verts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 -1 -1 -1 0 1\n";

        // 1. Valid multi-line AABB section followed by `endwalkmeshgeom`.
        let multi_ok = alloc::format!(
            "{header}aabb\n0 0 0 1 1 1 -1 1\n0 0 0 1 1 1 0 0\nendwalkmeshgeom\n"
        );
        let parsed = parse_wok_ascii(multi_ok.as_bytes()).unwrap();
        assert_eq!(parsed.aabb.len(), 2);

        // 2. Non-finite floats in AABB continuation block MUST return Err (never silently dropped!).
        for bad_tok in ["nan", "NaN", "-nan", "inf", "-inf", "Infinity"] {
            let doc = alloc::format!(
                "{header}aabb\n0 0 0 1 1 1 0 0\n{bad_tok} 0 0 1 1 1 0 0\n"
            );
            assert_eq!(
                parse_wok_ascii(doc.as_bytes()),
                Err(WokParseError::InvalidFloat),
                "continuation token {bad_tok} must fail"
            );
            let inline_doc = alloc::format!("{header}aabb {bad_tok} 0 0 1 1 1 0 0\n");
            assert_eq!(
                parse_wok_ascii(inline_doc.as_bytes()),
                Err(WokParseError::InvalidFloat),
                "inline token {bad_tok} must fail"
            );
        }

        // 3. Truncated inline `aabb` for EVERY token count 2..=8 MUST return TruncatedSection!
        let inline_cases = [
            "aabb 0\n",
            "aabb 0 0\n",
            "aabb 0 0 0\n",
            "aabb 0 0 0 1\n",
            "aabb 0 0 0 1 1\n",
            "aabb 0 0 0 1 1 1\n",
            "aabb 0 0 0 1 1 1 0\n",
        ];
        for line in inline_cases {
            let doc = alloc::format!("{header}{line}");
            assert_eq!(
                parse_wok_ascii(doc.as_bytes()),
                Err(WokParseError::TruncatedSection),
                "truncated inline `{}` must fail",
                line.trim()
            );
        }

        // 4. Truncated continuation AABB line MUST return TruncatedSection!
        for cont in ["0\n", "0 0 0 1 1\n", "-1.0 0 0 1 1 1 0\n"] {
            let doc = alloc::format!("{header}aabb\n{cont}");
            assert_eq!(
                parse_wok_ascii(doc.as_bytes()),
                Err(WokParseError::TruncatedSection),
                "truncated continuation `{}` must fail",
                cont.trim()
            );
        }

        // 5. Inverted AABB boxes (`min > max`) rejected on every axis (inline & continuation).
        for inv in [
            "2 0 0 1 1 1 0 0", // min_x > max_x
            "0 2 0 1 1 1 0 0", // min_y > max_y
            "0 0 2 1 1 1 0 0", // min_z > max_z
        ] {
            let doc_inline = alloc::format!("{header}aabb {inv}\n");
            assert_eq!(parse_wok_ascii(doc_inline.as_bytes()), Err(WokParseError::InvalidFloat));
            let doc_cont = alloc::format!("{header}aabb\n{inv}\n");
            assert_eq!(parse_wok_ascii(doc_cont.as_bytes()), Err(WokParseError::InvalidFloat));
        }

        // 6. Truncated `verts` and `faces` sections rejected cleanly.
        assert_eq!(
            parse_wok_ascii(b"verts 3\n0 0 0\n1 0 0\n"),
            Err(WokParseError::TruncatedSection)
        );
        assert_eq!(
            parse_wok_ascii(b"verts 1\n0 0\n"),
            Err(WokParseError::InvalidFloat)
        );
        assert_eq!(
            parse_wok_ascii(b"verts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 2\n0 1 2 -1 -1 -1 0 1\n"),
            Err(WokParseError::TruncatedSection)
        );
        assert_eq!(
            parse_wok_ascii(b"verts 3\n0 0 0\n1 0 0\n0 1 0\nfaces 1\n0 1 2 -1 -1 -1\n"),
            Err(WokParseError::TruncatedSection)
        );

        // 7. Subnormal / non-finite `nz` in `plane_height_at_point` never returns Inf/NaN.
        for bad_nz in [0.0f32, -0.0, 1e-40, -1e-40, f32::from_bits(1), f32::NAN, f32::INFINITY] {
            let z = plane_height_at_point(0.0, 0.0, bad_nz, -1.0, 5.0, 5.0);
            assert!(z.is_finite(), "nz={bad_nz:?} yielded non-finite z={z:?}");
            assert_eq!(z, 0.0);
        }
        // Normal finite plane still returns exact height.
        let normal_z = plane_height_at_point(0.0, 0.0, 1.0, -3.5, 2.0, 4.0);
        assert!((normal_z - 3.5).abs() < 1e-6);
    }

    #[test]
    fn heap_bytes_counts_every_vector_of_both_layers() {
        let empty = TriGrid2D::empty();
        assert_eq!(empty.heap_bytes(), empty.csr.offsets.capacity() * 4);
        assert!(empty.heap_bytes() >= (GRID_CELLS + 1) * 4);

        // Two triangles covering the whole tile: one ref per cell each.
        let verts: [f32; 12] = [0.0, 0.0, 0.0, 10.0, 0.0, 0.0, 10.0, 10.0, 0.0, 0.0, 10.0, 0.0];
        let tris: [i32; 6] = [0, 1, 2, 0, 2, 3];
        let normals: [f32; 6] = [0.0, 0.0, 1.0, 0.0, 0.0, 1.0];
        let layer = TriGrid2D::build_from_arrays(&verts, &tris, &normals, &[0.0, 0.0]).unwrap();
        let expect = layer.tris.capacity() * core::mem::size_of::<WalkTri2D>()
            + layer.planes.capacity() * core::mem::size_of::<WalkTriPlane>()
            + (layer.csr.offsets.capacity() + layer.csr.refs.capacity() + layer.csr.overflow.capacity()) * 4;
        assert_eq!(layer.heap_bytes(), expect);
        assert!(layer.heap_bytes() >= 2 * (64 + 20) + (GRID_CELLS + 1) * 4 + layer.csr.refs.len() * 4);
        assert!(layer.csr.refs.len() >= GRID_CELLS);

        let grid = TileWalkGrid::new(layer.clone(), empty.clone());
        assert_eq!(grid.heap_bytes(), layer.heap_bytes() + empty.heap_bytes());
    }
}
