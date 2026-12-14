use alloc::vec::Vec;
use cx_core::alloy::db::mesh_bvh::{
    build_bvh, f32_bits_to_ord, ord_to_f32_bits, overlap_raw_bits, FaceOrdBounds, OrdVec3,
    MAX_FACES,
};

#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct Vec3F32 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

#[inline]
fn min_f32(a: f32, b: f32) -> f32 {
    if a < b { a } else { b }
}

#[inline]
fn max_f32(a: f32, b: f32) -> f32 {
    if a > b { a } else { b }
}

#[inline]
fn to_ord(v: Vec3F32) -> OrdVec3 {
    OrdVec3 {
        x: f32_bits_to_ord(v.x.to_bits()),
        y: f32_bits_to_ord(v.y.to_bits()),
        z: f32_bits_to_ord(v.z.to_bits()),
    }
}

#[inline]
fn from_ord(v: OrdVec3) -> Vec3F32 {
    Vec3F32 {
        x: f32::from_bits(ord_to_f32_bits(v.x)),
        y: f32::from_bits(ord_to_f32_bits(v.y)),
        z: f32::from_bits(ord_to_f32_bits(v.z)),
    }
}

/// Build a Verus-verified model-space BVH into caller-owned flat arrays.
///
/// `face_verts` is `3 * face_count` vertex indices (`v0, v1, v2` per face).
/// Returns the built node count (`0` when empty or `face_count > MAX_FACES`, `-1` if any face references a vertex out of range).
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mesh_bvh_build(
    positions: *const Vec3F32,
    pos_count: usize,
    face_verts: *const i32,
    face_count: usize,
    out_bmin: *mut Vec3F32,
    out_bmax: *mut Vec3F32,
    out_left: *mut i32,
    out_start: *mut i32,
    out_count: *mut i32,
    out_order: *mut i32,
    node_cap: usize,
    out_degraded: *mut u64,
) -> i32 {
    if !out_degraded.is_null() {
        unsafe { *out_degraded = 0; }
    }
    if face_count == 0
        || face_count > MAX_FACES
        || face_verts.is_null()
        || out_bmin.is_null()
        || out_bmax.is_null()
        || out_left.is_null()
        || out_start.is_null()
        || out_count.is_null()
        || out_order.is_null()
    {
        return 0;
    }
    if pos_count == 0 || positions.is_null() {
        return -1;
    }

    let pos = unsafe { core::slice::from_raw_parts(positions, pos_count) };
    let fv = unsafe { core::slice::from_raw_parts(face_verts, face_count * 3) };

    let mut faces = Vec::with_capacity(face_count);
    for i in 0..face_count {
        let i0 = fv[i * 3];
        let i1 = fv[i * 3 + 1];
        let i2 = fv[i * 3 + 2];
        if i0 < 0 || i1 < 0 || i2 < 0 {
            return -1;
        }
        let (u0, u1, u2) = (i0 as usize, i1 as usize, i2 as usize);
        if u0 >= pos_count || u1 >= pos_count || u2 >= pos_count {
            return -1;
        }
        let a = pos[u0];
        let b = pos[u1];
        let c = pos[u2];
        let lo = Vec3F32 {
            x: min_f32(a.x, min_f32(b.x, c.x)),
            y: min_f32(a.y, min_f32(b.y, c.y)),
            z: min_f32(a.z, min_f32(b.z, c.z)),
        };
        let hi = Vec3F32 {
            x: max_f32(a.x, max_f32(b.x, c.x)),
            y: max_f32(a.y, max_f32(b.y, c.y)),
            z: max_f32(a.z, max_f32(b.z, c.z)),
        };
        let cx = Vec3F32 {
            x: (a.x + b.x + c.x) * (1.0f32 / 3.0f32),
            y: (a.y + b.y + c.y) * (1.0f32 / 3.0f32),
            z: (a.z + b.z + c.z) * (1.0f32 / 3.0f32),
        };
        faces.push(FaceOrdBounds {
            bmin: to_ord(lo),
            bmax: to_ord(hi),
            centroid: to_ord(cx),
        });
    }

    let tree = build_bvh(&faces);
    if tree.nodes == 0 || tree.nodes > node_cap {
        return 0;
    }

    let bmin_dst = unsafe { core::slice::from_raw_parts_mut(out_bmin, tree.nodes) };
    let bmax_dst = unsafe { core::slice::from_raw_parts_mut(out_bmax, tree.nodes) };
    let left_dst = unsafe { core::slice::from_raw_parts_mut(out_left, tree.nodes) };
    let start_dst = unsafe { core::slice::from_raw_parts_mut(out_start, tree.nodes) };
    let count_dst = unsafe { core::slice::from_raw_parts_mut(out_count, tree.nodes) };
    let order_dst = unsafe { core::slice::from_raw_parts_mut(out_order, face_count) };

    for u in 0..tree.nodes {
        bmin_dst[u] = from_ord(tree.bmin[u]);
        bmax_dst[u] = from_ord(tree.bmax[u]);
        left_dst[u] = tree.left[u];
        start_dst[u] = tree.start[u] as i32;
        count_dst[u] = tree.count[u] as i32;
    }
    for k in 0..face_count {
        order_dst[k] = tree.order[k] as i32;
    }
    if !out_degraded.is_null() {
        unsafe { *out_degraded = tree.degraded; }
    }
    tree.nodes as i32
}

/// Zero-allocation stack-bounded AABB overlap query over raw IEEE-754 `u32` coordinate triplets.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn cxrs_mesh_bvh_overlap(
    bmin_raw: *const u32,
    bmax_raw: *const u32,
    left: *const i32,
    start: *const i32,
    count: *const i32,
    order: *const i32,
    nodes: usize,
    face_count: usize,
    qlo_x: f32,
    qlo_y: f32,
    qlo_z: f32,
    qhi_x: f32,
    qhi_y: f32,
    qhi_z: f32,
    out_faces: *mut i32,
    out_cap: usize,
    out_full: *mut u8,
    out_stack_full: *mut u64,
) -> i32 {
    if !out_full.is_null() {
        unsafe { *out_full = 0; }
    }
    if !out_stack_full.is_null() {
        unsafe { *out_stack_full = 0; }
    }
    if nodes == 0
        || face_count == 0
        || nodes > (usize::MAX / 3)
        || bmin_raw.is_null()
        || bmax_raw.is_null()
        || left.is_null()
        || start.is_null()
        || count.is_null()
        || order.is_null()
        || qlo_x.is_nan()
        || qlo_y.is_nan()
        || qlo_z.is_nan()
        || qhi_x.is_nan()
        || qhi_y.is_nan()
        || qhi_z.is_nan()
    {
        return 0;
    }
    let out_slice = if out_faces.is_null() || out_cap == 0 {
        &mut []
    } else {
        unsafe { core::slice::from_raw_parts_mut(out_faces, out_cap) }
    };
    let bmin_s = unsafe { core::slice::from_raw_parts(bmin_raw, nodes * 3) };
    let bmax_s = unsafe { core::slice::from_raw_parts(bmax_raw, nodes * 3) };
    let left_s = unsafe { core::slice::from_raw_parts(left, nodes) };
    let start_s = unsafe { core::slice::from_raw_parts(start, nodes) };
    let count_s = unsafe { core::slice::from_raw_parts(count, nodes) };
    let order_s = unsafe { core::slice::from_raw_parts(order, face_count) };

    let qlo = to_ord(Vec3F32 { x: qlo_x, y: qlo_y, z: qlo_z });
    let qhi = to_ord(Vec3F32 { x: qhi_x, y: qhi_y, z: qhi_z });
    let res = overlap_raw_bits(bmin_s, bmax_s, left_s, start_s, count_s, order_s, nodes, qlo, qhi, out_slice);
    if !out_full.is_null() {
        unsafe { *out_full = res.full; }
    }
    if !out_stack_full.is_null() {
        unsafe { *out_stack_full = res.stack_full; }
    }
    res.count as i32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miri_bvh_build_and_overlap() {
        let mut positions = Vec::new();
        let mut face_verts = Vec::new();
        for i in 0..16 {
            let x = i as f32;
            let base = (i * 3) as i32;
            positions.push(Vec3F32 { x, y: 0.0, z: 0.0 });
            positions.push(Vec3F32 { x: x + 1.0, y: 0.0, z: 0.0 });
            positions.push(Vec3F32 { x: x + 0.5, y: 1.0, z: 0.0 });
            face_verts.extend_from_slice(&[base, base + 1, base + 2]);
        }
        let cap = 2 * 16 + 2;
        let mut bmin = alloc::vec![Vec3F32 { x: 0.0, y: 0.0, z: 0.0 }; cap];
        let mut bmax = alloc::vec![Vec3F32 { x: 0.0, y: 0.0, z: 0.0 }; cap];
        let mut left = alloc::vec![0i32; cap];
        let mut start = alloc::vec![0i32; cap];
        let mut count = alloc::vec![0i32; cap];
        let mut order = alloc::vec![0i32; 16];
        let mut degraded = 0u64;

        let nodes = unsafe {
            cxrs_mesh_bvh_build(
                positions.as_ptr(),
                positions.len(),
                face_verts.as_ptr(),
                16,
                bmin.as_mut_ptr(),
                bmax.as_mut_ptr(),
                left.as_mut_ptr(),
                start.as_mut_ptr(),
                count.as_mut_ptr(),
                order.as_mut_ptr(),
                cap,
                &mut degraded,
            )
        };
        assert!(nodes >= 1);
        assert_eq!(degraded, 0);

        let mut bmin_raw = Vec::with_capacity((nodes as usize) * 3);
        let mut bmax_raw = Vec::with_capacity((nodes as usize) * 3);
        for u in 0..(nodes as usize) {
            bmin_raw.extend_from_slice(&[bmin[u].x.to_bits(), bmin[u].y.to_bits(), bmin[u].z.to_bits()]);
            bmax_raw.extend_from_slice(&[bmax[u].x.to_bits(), bmax[u].y.to_bits(), bmax[u].z.to_bits()]);
        }

        let mut hits = [0i32; 32];
        let mut full = 0u8;
        let mut stack_full = 0u64;
        let n = unsafe {
            cxrs_mesh_bvh_overlap(
                bmin_raw.as_ptr(),
                bmax_raw.as_ptr(),
                left.as_ptr(),
                start.as_ptr(),
                count.as_ptr(),
                order.as_ptr(),
                nodes as usize,
                16,
                4.2,
                0.0,
                -1.0,
                6.8,
                1.0,
                1.0,
                hits.as_mut_ptr(),
                hits.len(),
                &mut full,
                &mut stack_full,
            )
        };
        assert_eq!(full, 0);
        assert_eq!(stack_full, 0);
        let slice = &hits[..(n as usize)];
        assert!(slice.contains(&4) && slice.contains(&5) && slice.contains(&6));
    }
}
