//! Pure-Rust skin weight and bone-index validator and repairer for parsed `.mdl` skin nodes.
//!
//! Compiled binary `.mdl` files can contain uninitialized stack garbage in skin weight and
//! bone-index pools for vertices past the authored `weights` array length: non-finite, negative,
//! sub-epsilon, or huge floats alongside bogus/negative bone slots (such as `-1` / `0xFFFF`).
//! In Alloy's homogeneous projection, perspective divide cancels any positive weight scalar,
//! snapping corrupted vertices at 100% weight onto the bogus bone instead of collapsing them.
//!
//! Pass 1 validates every vertex in O(n) with zero heap allocations on clean meshes.
//! Pass 2 (invoked only when at least one vertex is corrupt) heals corrupt vertices via
//! wave-front CSR breadth-first search over undirected triangle edges, copying the nearest
//! valid neighbor's skinning (with deterministic index tie-breaking), falling back to bone
//! slot `0` with weight `1.0` for vertices in disconnected components with no valid vertices.

extern crate alloc;

use alloc::vec::Vec;

use super::budget::{Budget, Short};

/// Maximum bone palette slots per skinned draw (`ANIM_BONE_COUNT` / `AlloyRenderer.BoneCount`).
pub const MAX_SKIN_BONES: usize = 64;

const WEIGHT_NEG_TOL: f32 = -1e-4;
const WEIGHT_MAX_TOL: f32 = 1.05;
const MIN_TOTAL_WEIGHT: f32 = 1e-3;
const SINGLE_BONE_TOL: f32 = 0.02;
const NORM_TOL: f32 = 1e-4;
const UNUSED_BONE_SLOT: u16 = 0xFFFF;

/// Summary counts produced by [`sanitize_skin_vertices`].
#[repr(C)]
#[derive(Copy, Clone, Debug, Default, Eq, PartialEq)]
pub struct MdlSkinSanitizeStats {
    pub repaired: u32,
    pub normalized: u32,
    pub fallback: u32,
}

/// Resolve the exclusive upper bound on valid bone-slot indices from a skin's `bone_nodes`.
///
/// - Empty `bone_nodes`: returns [`MAX_SKIN_BONES`] (standalone/synthetic skins without a table).
/// - `bone_nodes_are_map == true` (compiled binary `node -> slot` map): returns
///   `(max_entry + 1).min(MAX_SKIN_BONES)`, or `0` if every entry is negative.
/// - `bone_nodes_are_map == false` (ASCII `slot -> node` list): returns
///   `bone_nodes.len().min(MAX_SKIN_BONES)`.
pub fn resolve_skin_max_slot(bone_nodes: &[i32], bone_nodes_are_map: bool) -> usize {
    if bone_nodes.is_empty() {
        return MAX_SKIN_BONES;
    }
    if !bone_nodes_are_map {
        return bone_nodes.len().min(MAX_SKIN_BONES);
    }
    let mut max_slot: i32 = -1;
    for &entry in bone_nodes {
        if entry >= 0 && entry > max_slot {
            max_slot = entry;
        }
    }
    if max_slot < 0 {
        return 0;
    }
    let slots = (max_slot as i64).saturating_add(1);
    if slots >= MAX_SKIN_BONES as i64 {
        MAX_SKIN_BONES
    } else {
        slots as usize
    }
}

/// Pack four bone slots into a single `u32` (one byte per lane).
///
/// Any inactive lane (`weight <= 0.0`) or out-of-palette slot (`>= MAX_SKIN_BONES`) packs as `0`
/// so signed `-1` (`0xFFFF`) never wraps via `& 0xFF` to byte `255`.
#[inline]
pub fn pack_bone_word(weights: [f32; 4], bone_indices: [u16; 4]) -> u32 {
    let mut word = 0u32;
    let mut k = 0usize;
    while k < 4 {
        let slot = bone_indices[k] as usize;
        if weights[k] > 0.0 && slot < MAX_SKIN_BONES {
            word |= (slot as u32) << (k * 8);
        }
        k += 1;
    }
    word
}

/// Steps the repair takes for a vertex or an edge, which it finds anywhere in the lists.
const REPAIR_STEPS: u64 = 16;

/// Validate, normalize, pack, and repair per-vertex skin weights and bone slots in place.
///
/// Clean meshes exit after pass 1 with zero heap allocations. Corrupted vertices are repaired
/// in O(n + F) time via wave-front BFS over `tri_indices` undirected edges; disconnected
/// corrupt vertices fall back to bone slot `0` with weight `1.0`.
#[allow(clippy::too_many_arguments)]
pub fn sanitize_skin_vertices(
    weights: &mut [[f32; 4]],
    bone_indices: &mut [[u16; 4]],
    packed_bones: &mut [u32],
    positions: Option<&[[f32; 3]]>,
    tri_indices: &[u32],
    mut influences: Option<&mut [i32]>,
    bone_nodes: &[i32],
    bone_nodes_are_map: bool,
    b: &Budget,
) -> Result<MdlSkinSanitizeStats, Short> {
    let mut stats = MdlSkinSanitizeStats::default();
    let n = weights.len().min(bone_indices.len()).min(packed_bones.len());
    if n == 0 {
        return Ok(stats);
    }

    let max_slot = resolve_skin_max_slot(bone_nodes, bone_nodes_are_map);
    if max_slot == 0 {
        for pb in &mut packed_bones[..n] {
            *pb = 0;
        }
        return Ok(stats);
    }

    // Pass 1: validate and normalize in O(n), zero heap allocations on clean meshes.
    let mut corrupt_count: usize = 0;
    for v in 0..n {
        let w = weights[v];
        let b = bone_indices[v];
        let mut corrupt = false;
        let mut active: u32 = 0;
        let mut w_sum: f32 = 0.0;

        for k in 0..4 {
            let wk = w[k];
            let slot = b[k] as i16;
            if !wk.is_finite() || wk < WEIGHT_NEG_TOL || wk > WEIGHT_MAX_TOL {
                corrupt = true;
                break;
            }
            if wk > 0.0 {
                if slot < 0 || (slot as usize) >= max_slot {
                    corrupt = true;
                    break;
                }
                active += 1;
                w_sum += wk;
            } else if slot != -1 && (slot < 0 || (slot as usize) >= max_slot) {
                corrupt = true;
                break;
            }
        }

        if !corrupt && (active == 0 || !w_sum.is_finite() || w_sum < MIN_TOTAL_WEIGHT) {
            corrupt = true;
        }
        if !corrupt && active == 1 && (w_sum - 1.0).abs() > SINGLE_BONE_TOL {
            corrupt = true;
        }

        if corrupt {
            weights[v] = [0.0; 4];
            packed_bones[v] = 0;
            corrupt_count += 1;
            continue;
        }

        let mut cleaned = w;
        for wk in &mut cleaned {
            if *wk < 0.0 {
                *wk = 0.0;
            }
        }
        if (w_sum - 1.0).abs() > NORM_TOL {
            let inv = 1.0 / w_sum;
            for wk in &mut cleaned {
                if *wk > 0.0 {
                    *wk *= inv;
                }
            }
            stats.normalized = stats.normalized.saturating_add(1);
        }
        weights[v] = cleaned;
        packed_bones[v] = pack_bone_word(cleaned, b);
    }

    if corrupt_count == 0 {
        return Ok(stats);
    }

    // Pass 2: wave-front BFS neighbor healing in O(n + F) using CSR undirected adjacency.
    let mut valid = b.filled(n, false)?;
    for v in 0..n {
        let w = weights[v];
        valid[v] = (w[0] + w[1] + w[2] + w[3]) > 0.0;
    }

    let mut degrees = b.filled(n, 0usize)?;
    for tri in tri_indices.chunks_exact(3) {
        let a = tri[0] as usize;
        let b = tri[1] as usize;
        let c = tri[2] as usize;
        if a < n && b < n && c < n {
            if a != b {
                degrees[a] += 1;
                degrees[b] += 1;
            }
            if b != c {
                degrees[b] += 1;
                degrees[c] += 1;
            }
            if c != a {
                degrees[c] += 1;
                degrees[a] += 1;
            }
        }
    }

    let mut offsets = b.filled(n + 1, 0usize)?;
    for v in 0..n {
        offsets[v + 1] = offsets[v] + degrees[v];
    }
    let total_edges = offsets[n];
    let mut neighbors = b.filled(total_edges, 0u32)?;
    let mut cursor = Vec::new();
    b.append(&mut cursor, &offsets[..n])?;
    // each vertex joins one wave, and its neighbours are looked at three times
    b.steps((n as u64 + total_edges as u64) * REPAIR_STEPS)?;

    for tri in tri_indices.chunks_exact(3) {
        let a = tri[0] as usize;
        let b = tri[1] as usize;
        let c = tri[2] as usize;
        if a < n && b < n && c < n {
            if a != b {
                neighbors[cursor[a]] = b as u32;
                cursor[a] += 1;
                neighbors[cursor[b]] = a as u32;
                cursor[b] += 1;
            }
            if b != c {
                neighbors[cursor[b]] = c as u32;
                cursor[b] += 1;
                neighbors[cursor[c]] = b as u32;
                cursor[c] += 1;
            }
            if c != a {
                neighbors[cursor[c]] = a as u32;
                cursor[c] += 1;
                neighbors[cursor[a]] = c as u32;
                cursor[a] += 1;
            }
        }
    }

    let mut in_wave = b.filled(n, false)?;
    let mut cur_wave: Vec<u32> = Vec::new();
    b.reserve(&mut cur_wave, corrupt_count)?;
    let mut next_wave: Vec<u32> = Vec::new();
    let mut resolved: Vec<(usize, usize)> = Vec::new();

    for v in 0..n {
        if valid[v] {
            continue;
        }
        let start = offsets[v];
        let end = offsets[v + 1];
        if neighbors[start..end].iter().any(|&nb| valid[nb as usize]) {
            in_wave[v] = true;
            b.push(&mut cur_wave, v as u32)?;
        }
    }

    while !cur_wave.is_empty() {
        resolved.clear();
        for &vu in &cur_wave {
            let v = vu as usize;
            let start = offsets[v];
            let end = offsets[v + 1];
            let mut best_nb = usize::MAX;
            let mut best_d2 = f32::INFINITY;
            for &nbu in &neighbors[start..end] {
                let nb = nbu as usize;
                if !valid[nb] {
                    continue;
                }
                let d2 = match positions {
                    Some(pos) if v < pos.len() && nb < pos.len() => {
                        let dx = pos[nb][0] - pos[v][0];
                        let dy = pos[nb][1] - pos[v][1];
                        let dz = pos[nb][2] - pos[v][2];
                        let sum = dx * dx + dy * dy + dz * dz;
                        if sum.is_finite() { sum } else { f32::INFINITY }
                    }
                    _ => 0.0,
                };
                if best_nb == usize::MAX || d2 < best_d2 || (d2 == best_d2 && nb < best_nb) {
                    best_d2 = d2;
                    best_nb = nb;
                }
            }
            if best_nb != usize::MAX {
                b.push(&mut resolved, (v, best_nb))?;
            }
        }

        if resolved.is_empty() {
            break;
        }

        for &(v, nb) in &resolved {
            weights[v] = weights[nb];
            bone_indices[v] = bone_indices[nb];
            packed_bones[v] = packed_bones[nb];
            if let Some(inf) = influences.as_deref_mut()
                && v < inf.len()
                && nb < inf.len()
            {
                inf[v] = inf[nb];
            }
            valid[v] = true;
            stats.repaired = stats.repaired.saturating_add(1);
        }

        for &(v, _) in &resolved {
            let start = offsets[v];
            let end = offsets[v + 1];
            for &nbu in &neighbors[start..end] {
                let nb = nbu as usize;
                if !valid[nb] && !in_wave[nb] {
                    in_wave[nb] = true;
                    b.push(&mut next_wave, nbu)?;
                }
            }
        }

        core::mem::swap(&mut cur_wave, &mut next_wave);
        next_wave.clear();
    }

    // Disconnected components with no valid neighbor fall back to bone slot 0 with weight 1.0.
    for v in 0..n {
        if valid[v] {
            continue;
        }
        weights[v] = [1.0, 0.0, 0.0, 0.0];
        bone_indices[v] = [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT];
        packed_bones[v] = 0;
        if let Some(inf) = influences.as_deref_mut()
            && v < inf.len()
        {
            inf[v] = 1;
        }
        stats.repaired = stats.repaired.saturating_add(1);
        stats.fallback = stats.fallback.saturating_add(1);
    }

    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[allow(clippy::too_many_arguments)]
    fn sanitize_skin_vertices(
        weights: &mut [[f32; 4]],
        bone_indices: &mut [[u16; 4]],
        packed_bones: &mut [u32],
        positions: Option<&[[f32; 3]]>,
        tri_indices: &[u32],
        influences: Option<&mut [i32]>,
        bone_nodes: &[i32],
        are_map: bool,
    ) -> MdlSkinSanitizeStats {
        let b = Budget::endless();
        super::sanitize_skin_vertices(
            weights, bone_indices, packed_bones, positions, tri_indices, influences, bone_nodes, are_map, &b,
        )
        .unwrap()
    }

    fn approx(a: f32, b: f32) -> bool {
        (a - b).abs() < 1e-5
    }

    fn all_packed_bytes_in_range(packed: &[u32]) -> bool {
        packed.iter().all(|&w| {
            ((w & 0xFF) as usize) < MAX_SKIN_BONES
                && (((w >> 8) & 0xFF) as usize) < MAX_SKIN_BONES
                && (((w >> 16) & 0xFF) as usize) < MAX_SKIN_BONES
                && (((w >> 24) & 0xFF) as usize) < MAX_SKIN_BONES
        })
    }

    #[test]
    fn clean_single_and_multibone_untouched_and_unused_packed_zero() {
        let mut w = [[1.0, 0.0, 0.0, 0.0], [0.75, 0.25, 0.0, 0.0]];
        let mut b = [
            [2, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            [0, 3, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
        ];
        let mut p = [0xFFFF_FFFFu32; 2];
        let bone_map = [-1, -1, 0, -1, 1, 2, 3];
        let stats = sanitize_skin_vertices(&mut w, &mut b, &mut p, None, &[0, 1, 0], None, &bone_map, true);
        assert_eq!(stats, MdlSkinSanitizeStats::default());
        assert_eq!(p[0], 2);
        assert_eq!(p[1], 0 | (3 << 8));
        assert!(all_packed_bytes_in_range(&p));
    }

    #[test]
    fn valid_non_unit_multibone_and_mild_single_bone_normalized_not_repaired() {
        let mut w = [
            [0.3844, 0.1686, 0.0077, 0.0],
            [1.001, 0.0, 0.0, 0.0],
            [0.5, 0.5, -1e-5, 0.0],
        ];
        let mut b = [
            [0, 1, 2, UNUSED_BONE_SLOT],
            [2, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            [1, 3, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
        ];
        let mut p = [0u32; 3];
        let bone_list = [10, 11, 12, 13];
        let stats = sanitize_skin_vertices(&mut w, &mut b, &mut p, None, &[0, 1, 2], None, &bone_list, false);
        assert_eq!(stats.repaired, 0);
        assert_eq!(stats.fallback, 0);
        assert_eq!(stats.normalized, 2);
        let s0: f32 = w[0].iter().sum();
        assert!(approx(s0, 1.0));
        assert!(w[0][0] > w[0][1] && w[0][1] > w[0][2] && w[0][3] == 0.0);
        assert!(approx(w[1][0], 1.0));
        assert_eq!(w[2][2], 0.0);
        assert!(all_packed_bytes_in_range(&p));
    }

    #[test]
    fn all_corruption_classes_repaired_from_neighbor() {
        let bad_cases: [([f32; 4], [u16; 4]); 10] = [
            ([1.98e29, 0.0, 0.0, 0.0], [1, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]),
            ([7.7e34, 0.0, 0.0, 0.0], [1, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]),
            ([1.86, 0.0, 0.0, 0.0], [1, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]),
            ([f32::NAN, 0.0, 0.0, 0.0], [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]),
            ([f32::INFINITY, 0.0, 0.0, 0.0], [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]),
            ([-0.979, 0.0, 0.0, 0.0], [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]),
            ([4e-11, 0.0, 0.0, 0.0], [1, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]),
            ([0.0, 0.0, 0.0, 0.0], [UNUSED_BONE_SLOT; 4]),
            ([0.5, 0.5, 0.0, 0.0], [UNUSED_BONE_SLOT, 0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]),
            ([0.43, 0.0, 0.0, 0.0], [1, 16012u16, (-16753i16) as u16, UNUSED_BONE_SLOT]),
        ];

        for (idx, (bad_w, bad_b)) in bad_cases.into_iter().enumerate() {
            let mut w = [[1.0, 0.0, 0.0, 0.0], bad_w, [1.0, 0.0, 0.0, 0.0]];
            let mut b = [
                [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
                bad_b,
                [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            ];
            let mut p = [0u32; 3];
            let mut inf = [1, 4, 1];
            let bone_map = [0, 1, 2, 3];
            let stats = sanitize_skin_vertices(
                &mut w,
                &mut b,
                &mut p,
                None,
                &[0, 1, 2],
                Some(&mut inf),
                &bone_map,
                true,
            );
            assert_eq!(stats.repaired, 1, "case {idx}");
            assert_eq!(stats.fallback, 0, "case {idx}");
            assert_eq!(w[1], [1.0, 0.0, 0.0, 0.0], "case {idx}");
            assert_eq!(b[1], [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT], "case {idx}");
            assert_eq!(p[1], 0, "case {idx}");
            assert_eq!(inf[1], 1, "case {idx}");
            assert!(all_packed_bytes_in_range(&p), "case {idx}");
        }

        // Active slot out of range for bone table / palette cap.
        let mut w = [[1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0], [1.0, 0.0, 0.0, 0.0]];
        let mut b = [
            [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            [2, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            [64, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
        ];
        let mut p = [0u32; 3];
        let bone_map = [0, 1]; // max_slot == 2
        let stats = sanitize_skin_vertices(&mut w, &mut b, &mut p, None, &[0, 1, 2], None, &bone_map, true);
        assert_eq!(stats.repaired, 2);
        assert_eq!(stats.fallback, 0);
        assert_eq!(b[1][0], 0);
        assert_eq!(b[2][0], 0);
    }

    #[test]
    fn nearest_neighbor_and_tie_break_and_nan_position_safety() {
        // Vertex 1 (corrupt) connects to vertex 0 (bone 0, dist=10) and vertex 2 (bone 1, dist=0.5).
        let mut w = [
            [1.0, 0.0, 0.0, 0.0],
            [1e20, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
        ];
        let mut b = [
            [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            [1, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            [1, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
        ];
        let mut p = [0u32; 3];
        let pos = [[10.0, 0.0, 0.0], [0.0, 0.0, 0.0], [0.5, 0.0, 0.0]];
        let stats = sanitize_skin_vertices(&mut w, &mut b, &mut p, Some(&pos), &[0, 1, 2], None, &[], false);
        assert_eq!(stats.repaired, 1);
        assert_eq!(b[1][0], 1);
        assert_eq!(p[1], 1);

        // Equal distance / NaN positions deterministically tie-break to smallest index (0).
        let mut w2 = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
        ];
        let mut b2 = [
            [2, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            [UNUSED_BONE_SLOT; 4],
            [3, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
        ];
        let mut p2 = [0u32; 3];
        let nan_pos = [[f32::NAN, 0.0, 0.0], [0.0, 0.0, 0.0], [f32::NAN, 0.0, 0.0]];
        let stats2 = sanitize_skin_vertices(&mut w2, &mut b2, &mut p2, Some(&nan_pos), &[0, 1, 2], None, &[], false);
        assert_eq!(stats2.repaired, 1);
        assert_eq!(b2[1][0], 2);
        assert_eq!(p2[1], 2);
    }

    #[test]
    fn multi_hop_wave_bfs_and_disconnected_fallback() {
        // Chain: 0 (valid bone 3) - 1 (bad) - 2 (bad) - 3 (bad); plus isolated 4 (bad).
        let mut w = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 0.0],
            [1e30, 0.0, 0.0, 0.0],
        ];
        let mut b = [
            [3, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
            [UNUSED_BONE_SLOT; 4],
            [UNUSED_BONE_SLOT; 4],
            [UNUSED_BONE_SLOT; 4],
            [1, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT],
        ];
        let mut p = [0u32; 5];
        let mut inf = [1, 0, 0, 0, 3];
        let tris = [0, 1, 1, 1, 2, 2, 2, 3, 3];
        let stats = sanitize_skin_vertices(&mut w, &mut b, &mut p, None, &tris, Some(&mut inf), &[], false);
        assert_eq!(stats.repaired, 4);
        assert_eq!(stats.fallback, 1);
        for v in 1..4 {
            assert_eq!(w[v], [1.0, 0.0, 0.0, 0.0]);
            assert_eq!(b[v][0], 3);
            assert_eq!(p[v], 3);
            assert_eq!(inf[v], 1);
        }
        assert_eq!(w[4], [1.0, 0.0, 0.0, 0.0]);
        assert_eq!(b[4], [0, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT, UNUSED_BONE_SLOT]);
        assert_eq!(p[4], 0);
        assert_eq!(inf[4], 1);
    }

    /// What compiled files carry behind their weights, each next to a good vertex on bone 0 and one of three bones.
    #[test]
    fn garbage_beside_good_vertices_takes_their_bone() {
        const U: u16 = UNUSED_BONE_SLOT;
        let x = |w: f32| [w, 0.0, 0.0, 0.0];
        let mut w = [x(1.0), [0.3844, 0.1686, 0.0077, 0.0], x(1.98e29), x(4e-11), x(-0.979), x(0.0), x(1.0), x(0.43)];
        let mut b = [[0, U, U, U], [0, 1, 2, U], [1, U, U, U], [1, U, U, U], [0, U, U, U], [U; 4], [U; 4], [1, U, U, U]];
        let mut p = [0u32; 8];
        let y = |y: f32| [0.1, y, 0.0];
        let pos = [[0.0; 3], [1.0, 0.0, 0.0], y(0.0), y(0.1), y(0.2), y(0.3), y(0.4), y(0.5)];
        let tris = [0, 2, 1, 0, 3, 1, 0, 4, 1, 0, 5, 1, 0, 6, 1, 0, 7, 1];
        let stats = sanitize_skin_vertices(&mut w, &mut b, &mut p, Some(&pos), &tris, None, &[0, 1, 2], true);
        assert_eq!((stats.repaired, stats.normalized, stats.fallback), (6, 1, 0));
        for v in 2..8 {
            assert_eq!((w[v], b[v][0], p[v]), (x(1.0), 0, 0), "vertex {v}");
        }
        assert!((w[1].iter().sum::<f32>() - 1.0).abs() < 1e-4 && w[1][0] > w[1][1] && w[1][1] > w[1][2]);
        assert!(all_packed_bytes_in_range(&p));

        let (mut w, mut b, mut p) = ([[0.0; 4]], [[U; 4]], [u32::MAX]);
        let stats = sanitize_skin_vertices(&mut w, &mut b, &mut p, Some(&[[0.0; 3]]), &[], None, &[0, 1], true);
        assert_eq!((stats.repaired, stats.fallback), (1, 1));
        assert_eq!((w[0], b[0][0], p[0]), (x(1.0), 0, 0), "a vertex beside no good one hangs on the first bone");
    }

    #[test]
    fn all_negative_bone_map_only_zeroes_packed_bones() {
        let mut w = [[0.0; 4]; 2];
        let mut b = [[UNUSED_BONE_SLOT; 4]; 2];
        let mut p = [0xFFFF_FFFFu32; 2];
        let bone_map = [-1, -1, -1];
        let stats = sanitize_skin_vertices(&mut w, &mut b, &mut p, None, &[], None, &bone_map, true);
        assert_eq!(stats, MdlSkinSanitizeStats::default());
        assert_eq!(p, [0, 0]);
    }
}
