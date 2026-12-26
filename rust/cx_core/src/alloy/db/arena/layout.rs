//! How a mesh is laid out in the arena: the four vertex formats, the packed words, the interleave and the content key.

/// Vertex formats, one vertex store each.
pub const FORMATS: usize = 4;
/// Floats per vertex, by format: position 3, normal 3, UV 2, chart UV 2, then for the skinned pair a word of four bone
/// slots and four weights, then for the pair with UV sets 1 to 3 two floats each, and last a packed tangent and a packed paint.
pub const STRIDE: [usize; FORMATS] = [12, 17, 18, 23];
/// The paint word of a mesh without colours: opaque black, what a disabled attribute reads.
pub const PAINT_DEFAULT: u32 = 0xFF00_0000;

/// The layout a range lives in.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Fmt {
    #[default]
    Static = 0,
    Skinned = 1,
    StaticUv = 2,
    SkinnedUv = 3,
}

impl Fmt {
    pub const ALL: [Self; FORMATS] = [Self::Static, Self::Skinned, Self::StaticUv, Self::SkinnedUv];

    /// The format numbered `n`; the first for a number that is none.
    pub fn of(n: u8) -> Self {
        Self::ALL.get(n as usize).copied().unwrap_or_default()
    }
    pub fn new(skinned: bool, uv_sets: bool) -> Self {
        Self::ALL[usize::from(skinned) + 2 * usize::from(uv_sets)]
    }
    pub fn skinned(self) -> bool {
        matches!(self, Self::Skinned | Self::SkinnedUv)
    }
    pub fn uv_sets(self) -> bool {
        matches!(self, Self::StaticUv | Self::SkinnedUv)
    }
    /// Floats per vertex.
    pub fn stride(self) -> usize {
        STRIDE[self as usize]
    }
    /// Where in a vertex the tangent word is; the paint word follows it.
    pub fn tangent(self) -> usize {
        self.stride() - 2
    }
    /// Where in a vertex UV set 1 is, for a format that has the sets.
    pub fn uv_set(self) -> Option<usize> {
        self.uv_sets().then(|| self.stride() - 8)
    }
}

/// A mesh as its model holds it: one entry per vertex in each list, or fewer, or none.
#[derive(Clone, Copy, Default)]
pub struct Mesh<'a> {
    pub positions: &'a [[f32; 3]],
    pub normals: &'a [[f32; 3]],
    pub tangents: &'a [[f32; 4]],
    pub uv: [&'a [[f32; 2]]; 4],
    pub colors: &'a [u32],
    /// How far the surface may move at each vertex before it meets a neighbour's, for its coarser levels alone; as many
    /// as the positions, or none.
    pub room: &'a [f32],
    pub indices: &'a [u32],
    pub skin: Option<Skin<'a>>,
}

/// Four bone slots in a word and four weights, for each vertex.
#[derive(Clone, Copy)]
pub struct Skin<'a> {
    pub bones: &'a [u32],
    pub weights: &'a [[f32; 4]],
}

impl Mesh<'_> {
    pub fn has_uv_sets(&self) -> bool {
        self.uv[1..].iter().any(|s| !s.is_empty())
    }
    /// The room, where there is one for each vertex.
    pub fn whole_room(&self) -> &[f32] {
        if self.room.len() == self.positions.len() { self.room } else { &[] }
    }
    pub fn fmt(&self) -> Fmt {
        Fmt::new(self.skin.is_some(), self.has_uv_sets())
    }

    /// Writes vertex `i` into `out`, one vertex of [`Self::fmt`].
    pub fn write_vertex(&self, i: usize, fmt: Fmt, out: &mut [f32]) {
        out[..3].copy_from_slice(&self.positions[i]);
        out[3..6].copy_from_slice(&at(self.normals, i));
        out[6..8].copy_from_slice(&at(self.uv[0], i));
        out[8..10].fill(0.0);
        if let Some(skin) = self.skin.filter(|_| fmt.skinned()) {
            out[10] = f32::from_bits(at(skin.bones, i));
            out[11..15].copy_from_slice(&at(skin.weights, i));
        }
        if let Some(set) = fmt.uv_set() {
            for (k, uv) in self.uv[1..].iter().enumerate() {
                out[set + 2 * k..set + 2 * k + 2].copy_from_slice(&at(uv, i));
            }
        }
        let t = fmt.tangent();
        // the zero word tells the lit stage to build a frame from derivatives
        out[t] = f32::from_bits(self.tangents.get(i).map_or(0, |v| pack_tangent(*v)));
        out[t + 1] = f32::from_bits(self.colors.get(i).copied().unwrap_or(PAINT_DEFAULT));
    }
}

fn at<T: Copy + Default>(list: &[T], i: usize) -> T {
    list.get(i).copied().unwrap_or_default()
}

/// The square root, rounded as the CPU does.
#[inline]
pub fn sqrt(x: f32) -> f32 {
    #[cfg(target_arch = "x86_64")]
    {
        use core::arch::x86_64::{_mm_cvtss_f32, _mm_set_ss, _mm_sqrt_ss};
        // SAFETY: SSE2 is part of the x86-64 baseline.
        unsafe { _mm_cvtss_f32(_mm_sqrt_ss(_mm_set_ss(x))) }
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        crate::math::scalar::sqrt_f32(x)
    }
}

/// `v` in a signed 10-bit lane of 511 steps, half to even.
#[inline]
fn lane(v: f32) -> u32 {
    let x = v.clamp(-1.0, 1.0) * 511.0;
    // adding and taking away 1.5 * 2^23 leaves a float this small rounded to the nearest integer, half to even
    const SHIFT: f32 = 12_582_912.0;
    ((x + SHIFT) - SHIFT) as i32 as u32 & 0x3FF
}

/// A tangent frame in one word: the unit tangent in three signed 10-bit lanes and the handedness in the top two bits,
/// 1 or 3. Zero is a mesh without one.
pub fn pack_tangent(t: [f32; 4]) -> u32 {
    let len2 = t[0] * t[0] + t[1] * t[1] + t[2] * t[2];
    if !(len2 > 1e-16) {
        return 0;
    }
    let s = 1.0 / sqrt(len2);
    lane(t[0] * s) | lane(t[1] * s) << 10 | lane(t[2] * s) << 20 | (if t[3] < 0.0 { 3 } else { 1 }) << 30
}

struct Mix {
    h: u64,
    g: u64,
}

impl Mix {
    const PRIME: u64 = 0x100_0000_01B3;

    #[inline]
    fn word(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.h = (self.h ^ u64::from(b)).wrapping_mul(Self::PRIME);
            self.g = self.g.wrapping_add(u64::from(b)).wrapping_mul(Self::PRIME) ^ (self.g >> 23);
        }
    }
    #[inline]
    fn floats<const N: usize>(&mut self, list: &[[f32; N]]) {
        for v in list {
            for f in v {
                self.word(f.to_bits());
            }
        }
    }
}

/// FNV-1a over all of a mesh the GPU gets and what its levels are cut by, and a second hash over the same bytes that a
/// hit is checked with.
pub fn content_key(m: &Mesh<'_>) -> (u64, u64) {
    let mut x = Mix { h: 14_695_981_039_346_656_037, g: 1_469_598_103_934_665_603 };
    x.word(m.positions.len() as u32);
    x.word(m.indices.len() as u32);
    x.word(
        u32::from(!m.normals.is_empty())
            | u32::from(!m.uv[0].is_empty()) << 1
            | u32::from(m.skin.is_some()) << 2
            | u32::from(!m.tangents.is_empty()) << 3
            | u32::from(!m.colors.is_empty()) << 4
            | u32::from(m.has_uv_sets()) << 5,
    );
    x.floats(m.positions);
    x.floats(m.normals);
    for uv in m.uv {
        x.word(uv.len() as u32);
        x.floats(uv);
    }
    // as uploaded: meshes that differ in their frames or their paint alone share no range
    for t in m.tangents {
        x.word(pack_tangent(*t));
    }
    for v in m.colors.iter().chain(m.indices) {
        x.word(*v);
    }
    if let Some(skin) = m.skin {
        for (bones, weights) in skin.bones.iter().zip(skin.weights).take(m.positions.len()) {
            x.word(*bones);
            x.floats(&[*weights]);
        }
    }
    // the same bark on another log has levels of its own
    for r in m.whole_room() {
        x.word(r.to_bits());
    }
    (x.h, x.g)
}

/// A box and a sphere around it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Bound {
    pub min: [f32; 3],
    pub max: [f32; 3],
    pub center: [f32; 3],
    pub radius: f32,
}

/// `(b - a)` squared.
#[inline]
pub fn dist2(a: [f32; 3], b: [f32; 3]) -> f32 {
    let d = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
    d[0] * d[0] + d[1] * d[1] + d[2] * d[2]
}

impl Bound {
    /// The box from `min` to `max`, its middle, and no radius yet.
    pub fn of_box(min: [f32; 3], max: [f32; 3]) -> Self {
        let center = core::array::from_fn(|k| (min[k] + max[k]) * 0.5);
        Self { min, max, center, radius: 0.0 }
    }

    /// The box of `points` and the sphere about its middle that holds them.
    pub fn of_points(points: &[[f32; 3]]) -> Self {
        let (mut min, mut max) = extent(points);
        // a mesh with a coordinate that is no number has no bound on that axis, as no comparison may hide it
        for k in 0..3 {
            if points.iter().any(|p| p[k].is_nan()) {
                (min[k], max[k]) = (f32::NAN, f32::NAN);
            }
        }
        let b = Self::of_box(min, max);
        let r2 = points.iter().fold(0.0, |r2, p| {
            let d = dist2(b.center, *p);
            if d > r2 { d } else { r2 }
        });
        Self { radius: sqrt(r2), ..b }
    }
}

/// The least and the greatest of each axis; no point leaves them the wrong way round.
pub fn extent(points: &[[f32; 3]]) -> ([f32; 3], [f32; 3]) {
    let (mut min, mut max) = ([f32::MAX; 3], [f32::MIN; 3]);
    for p in points {
        for k in 0..3 {
            if p[k] < min[k] {
                min[k] = p[k];
            }
            if p[k] > max[k] {
                max[k] = p[k];
            }
        }
    }
    (min, max)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tangent_packs_into_signed_lanes() {
        assert_eq!(pack_tangent([0.0; 4]), 0);
        assert_eq!(pack_tangent([3.0, 0.0, 0.0, 1.0]), 511 | 1 << 30);
        assert_eq!(pack_tangent([0.0, -2.0, 0.0, -1.0]), (-511i32 as u32 & 0x3FF) << 10 | 3 << 30);
        assert_eq!(pack_tangent([f32::NAN, 0.0, 0.0, 1.0]), 0);
    }

    #[test]
    fn a_lane_rounds_half_to_even() {
        assert_eq!([0.5, 1.5, 2.5, -0.5, -1.5].map(|x: f32| lane(x / 511.0) as i32), [0, 2, 2, 0, 0x3FE]);
    }

    #[test]
    fn a_mesh_closer_to_its_neighbour_is_another_mesh() {
        let alone = Mesh { positions: &[[0.0; 3]; 3], indices: &[0, 1, 2], ..Mesh::default() };
        let near = Mesh { room: &[0.002; 3], ..alone };
        assert_ne!(content_key(&alone), content_key(&near));
        assert_ne!(content_key(&near), content_key(&Mesh { room: &[0.003; 3], ..alone }));
        assert_eq!(content_key(&alone), content_key(&Mesh { room: &[0.002; 2], ..alone }), "a list too short is no room");
    }

    /// Worked out by hand: FNV-1a over the bytes 1 to 4.
    #[test]
    fn a_word_is_mixed_byte_by_byte() {
        let mut x = Mix { h: 0xcbf2_9ce4_8422_2325, g: 0 };
        x.word(0x0403_0201);
        let want = [1u64, 2, 3, 4].iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b).wrapping_mul(0x100_0000_01B3));
        assert_eq!(x.h, want);
    }
}
