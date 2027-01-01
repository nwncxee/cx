use alloc::vec::Vec;
use cx_core::alloy::db::mesh_bvh::{
    build_bvh, f32_bits_to_ord, ord_to_f32_bits, FaceOrdBounds, OrdVec3, MAX_FACES,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn miri_bvh_build() {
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

        let (mut of_leaves, mut near) = (Vec::new(), Vec::new());
        for u in (0..nodes as usize).filter(|&u| left[u] < 0) {
            let leaf = &order[start[u] as usize..][..count[u] as usize];
            for &f in leaf {
                let x = f as f32;
                assert!(bmin[u].x <= x && bmax[u].x >= x + 1.0 && bmin[u].y <= 0.0 && bmax[u].y >= 1.0);
            }
            of_leaves.extend_from_slice(leaf);
            if bmin[u].x <= 6.8 && bmax[u].x >= 4.2 {
                near.extend_from_slice(leaf);
            }
        }
        assert!(near.contains(&4) && near.contains(&5) && near.contains(&6));
        of_leaves.sort_unstable();
        assert!(of_leaves.iter().copied().eq(0..16));
    }
}
