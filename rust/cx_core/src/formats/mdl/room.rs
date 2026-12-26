//! How far the surface of each mesh may move before it meets the one it lies on.
//!
//! Bark is a mesh of its own a few millimetres off the wood, a poster one off its wall, a boot one off the leg. A
//! coarser level of such a mesh moves its surface, and the one below comes through. A mesh says nothing of its
//! neighbours, so it is found here, where the whole model is at hand: for each vertex half the way to the nearest surface
//! of another material that faces the same way, for the other one may move as well. Surfaces that cross or stand back
//! to back hide nothing of each other and do not count.
//!
//! The model is taken at rest. What this may cost is bounded, and a model that would take more goes without.

use core::ops::Range;

use super::list::List;
use super::{Budget, Mesh, Model, Node, Stop, Vec3};
use crate::alloy::assets::levels::LEVELS;
use crate::alloy::db::arena::layout::sqrt;

/// Some 50 ms of a worker's time, and more than the largest tile of a hundred tilesets takes.
const MOST_STEPS: u64 = 1 << 26;
const MOST_BYTES: u64 = 64 << 20;

/// The least cosine between two surfaces that face the same way.
const SAME_WAY: f32 = 0.5;
/// What a vertex may always move: nearer surfaces fight over the depth of a pixel as they are.
const LEAST: f32 = 0.001;

/// Where on a triangle the way to its neighbours is taken: just inside its corners and its edges, and in its middle.
const LOOKS: [Vec3; 7] = [
    [0.96, 0.02, 0.02], [0.02, 0.96, 0.02], [0.02, 0.02, 0.96],
    [0.49, 0.49, 0.02], [0.02, 0.49, 0.49], [0.49, 0.02, 0.49],
    [0.334, 0.333, 0.333],
];

/// Steps to hold a box against a node of the tree, or a triangle against a point's way to it.
const LOOK: u64 = 8;
/// Steps to sort one triangle into its half, each time.
const SPLIT: u64 = 8;

/// Writes [`Mesh::room`] for the meshes that have a neighbour that near, in each mesh's own units.
pub(super) fn run(m: &mut Model, b: &Budget) -> Result<(), Stop> {
    let materials = m.nodes.all(b)?.iter().filter_map(|n| n.mesh.as_deref()).map(material);
    let alone = materials.clone().zip(materials.skip(1)).all(|(a, b)| a == b);
    if alone || b.fits(1, MOST_BYTES as usize).is_err() {
        return Ok(());
    }
    // a budget of its own ends the search and not the parse; what it took is the file's all the same
    let own = Budget::new(MOST_BYTES, MOST_STEPS);
    let found = Rooms::find(m, &own);
    let (bytes, steps) = own.left();
    let bytes = MOST_BYTES - bytes;
    b.bytes(bytes as usize, 1)?;
    b.steps((MOST_STEPS - steps).saturating_sub(bytes / 4))?;
    match found {
        Ok(Some(rooms)) => rooms.write(m, b),
        Err(Stop::NoRoom) => Err(Stop::NoRoom),
        Ok(None) | Err(_) => Ok(()),
    }
}

/// From a node's own space to the model's: its axes, its origin and its scale.
#[derive(Clone, Copy)]
struct Place {
    axes: [Vec3; 3],
    at: Vec3,
    scale: f32,
}

impl Place {
    fn of(n: &Node) -> Place {
        let q = n.orientation;
        let l = sqrt(q.iter().map(|v| v * v).sum());
        let [x, y, z, w] = if l > 1e-6 { q.map(|v| v / l) } else { [0.0, 0.0, 0.0, 1.0] };
        let scale = if n.scale.is_finite() && n.scale > 0.0 { n.scale } else { 1.0 };
        let axes = [
            [1.0 - 2.0 * (y * y + z * z), 2.0 * (x * y + z * w), 2.0 * (x * z - y * w)],
            [2.0 * (x * y - z * w), 1.0 - 2.0 * (x * x + z * z), 2.0 * (y * z + x * w)],
            [2.0 * (x * z + y * w), 2.0 * (y * z - x * w), 1.0 - 2.0 * (x * x + y * y)],
        ];
        Place { axes, at: n.position, scale }
    }
    fn turned(&self, v: Vec3) -> Vec3 {
        core::array::from_fn(|k| (self.axes[0][k] * v[0] + self.axes[1][k] * v[1] + self.axes[2][k] * v[2]) * self.scale)
    }
    fn point(&self, v: Vec3) -> Vec3 {
        let v = self.turned(v);
        core::array::from_fn(|k| v[k] + self.at[k])
    }
    fn under(&self, parent: &Place) -> Place {
        let one = Place { scale: 1.0, ..*parent };
        Place { axes: self.axes.map(|a| one.turned(a)), at: parent.point(self.at), scale: self.scale * parent.scale }
    }
}

#[derive(Clone, Copy)]
struct Span {
    min: Vec3,
    max: Vec3,
}

impl Span {
    const NONE: Span = Span { min: [f32::MAX; 3], max: [f32::MIN; 3] };

    fn of(points: impl Iterator<Item = Vec3>) -> Span {
        points.fold(Span::NONE, |s, p| s.and(&Span { min: p, max: p }))
    }
    fn and(&self, o: &Span) -> Span {
        Span { min: core::array::from_fn(|k| self.min[k].min(o.min[k])), max: core::array::from_fn(|k| self.max[k].max(o.max[k])) }
    }
    /// Whether the two are within `reach` of each other.
    fn near(&self, o: &Span, reach: f32) -> bool {
        (0..3).all(|k| self.min[k] - reach <= o.max[k] && o.min[k] - reach <= self.max[k])
    }
}

/// A mesh that is drawn.
struct Part {
    node: usize,
    material: u64,
    span: Span,
    scale: f32,
    /// Its first vertex among those of all parts.
    first: usize,
}

struct Face {
    corners: [Vec3; 3],
    normal: Vec3,
    /// Twice its area.
    size: f32,
    material: u64,
    /// Its corners among the vertices of all parts.
    verts: [u32; 3],
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    core::array::from_fn(|k| a[k] - b[k])
}
fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: Vec3, b: Vec3) -> Vec3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

impl Face {
    /// `None` for one that has no size, or is nowhere.
    fn new(corners: [Vec3; 3], material: u64, verts: [u32; 3]) -> Option<Face> {
        let [a, b, c] = corners;
        let n = cross(sub(b, a), sub(c, a));
        let size = sqrt(dot(n, n));
        (size > 1e-10 && size.is_finite()).then(|| Face { corners, normal: n.map(|v| v / size), size, material, verts })
    }
    fn span(&self) -> Span {
        Span::of(self.corners.into_iter())
    }
    /// All that is within `reach` of it, straight up or down.
    fn swept(&self, reach: f32) -> Span {
        let up = |c: Vec3, by: f32| core::array::from_fn(|k| c[k] + self.normal[k] * by);
        Span::of(self.corners.into_iter().flat_map(|c| [up(c, reach), up(c, -reach)]))
    }
    /// Whether it hides the other one, or is hidden by it, where the two are close.
    fn covers(&self, o: &Face) -> bool {
        self.material != o.material && dot(self.normal, o.normal) >= SAME_WAY
    }
    fn point(&self, look: Vec3) -> Vec3 {
        let [a, b, c] = self.corners;
        core::array::from_fn(|k| a[k] * look[0] + b[k] * look[1] + c[k] * look[2])
    }
    /// How far from `o` along `d` it is met, below 0 behind.
    fn met(&self, o: Vec3, d: Vec3) -> Option<f32> {
        let toward = dot(d, self.normal);
        if toward.abs() < 1e-6 {
            return None;
        }
        let far = dot(sub(self.corners[0], o), self.normal) / toward;
        let p = core::array::from_fn(|k| o[k] + d[k] * far);
        let [a, b, c] = self.corners;
        let slack = -0.5e-4 * self.size.max(2e-9);
        let inside = |a, b| dot(cross(sub(b, a), sub(p, a)), self.normal) >= slack;
        (inside(a, b) && inside(b, c) && inside(c, a)).then_some(far)
    }
}

/// A node of a tree over faces: two more from `left` on, or a few faces of the tree's order.
struct Branch {
    span: Span,
    left: Option<usize>,
    faces: Range<usize>,
}

struct Tree {
    branches: List<Branch>,
    order: List<u32>,
}

/// Halving keeps the tree this shallow, and a way through it leaves one node behind at each level.
const DEEPEST: usize = 64;

impl Tree {
    fn over(faces: &[Face], b: &Budget) -> Result<Tree, Stop> {
        const FEW: usize = 4;
        let mut order = List::of(0..faces.len() as u32, b)?;
        let mut branches = List::room(faces.len() + 1, b)?;
        branches.push(Branch { span: Span::NONE, left: None, faces: 0..faces.len() }, b)?;
        let mut at = 0;
        while let Some(faces_here) = branches.get(at).map(|n: &Branch| n.faces.clone()) {
            b.steps(faces_here.len() as u64 * SPLIT)?;
            let some = order.part_mut(faces_here.clone());
            let face = |i: u32| faces.get(i as usize);
            let span = some.iter().filter_map(|i| face(*i)).fold(Span::NONE, |s, f| s.and(&f.span()));
            let mut left = None;
            if some.len() > FEW {
                let size = sub(span.max, span.min);
                let axis = (0..3).fold(0, |w, k| if size[k] > size[w] { k } else { w });
                let middle = |i: &u32| face(*i).map_or(0.0, |f| f.corners[0][axis] + f.corners[1][axis] + f.corners[2][axis]);
                let half = some.len() / 2;
                some.select_nth_unstable_by(half, |a, b| middle(a).total_cmp(&middle(b)));
                left = Some(branches.len());
                let split = faces_here.start + half;
                for faces in [faces_here.start..split, split..faces_here.end] {
                    branches.push(Branch { span: Span::NONE, left: None, faces }, b)?;
                }
            }
            if let Some(n) = branches.get_mut(at) {
                (n.span, n.left) = (span, left);
            }
            at += 1;
        }
        Ok(Tree { branches, order })
    }

    /// Hands `with` every face whose box meets `span`.
    fn within(&self, faces: &[Face], span: &Span, b: &Budget, mut with: impl FnMut(u32, &Face) -> Result<(), Stop>) -> Result<(), Stop> {
        let (mut wait, mut n) = ([0usize; DEEPEST], 1usize);
        while let Some(at) = n.checked_sub(1) {
            n = at;
            b.steps(LOOK)?;
            let Some(branch) = wait.get(at).and_then(|i| self.branches.get(*i)) else { continue };
            if !branch.span.near(span, 0.0) {
                continue;
            }
            if let Some(left) = branch.left {
                for child in [left, left + 1] {
                    if let Some(to) = wait.get_mut(n) {
                        *to = child;
                        n += 1;
                    }
                }
                continue;
            }
            b.steps(branch.faces.len() as u64 * LOOK)?;
            for i in self.order.run(branch.faces.start, branch.faces.len(), b)? {
                if let Some(f) = faces.get(*i as usize) {
                    with(*i, f)?;
                }
            }
        }
        Ok(())
    }
}

struct Rooms {
    parts: List<Part>,
    /// For each vertex of each part, in the model's units.
    each: List<f32>,
}

impl Rooms {
    /// `None` for a model without two surfaces that near.
    fn find(m: &Model, b: &Budget) -> Result<Option<Rooms>, Stop> {
        let nodes = m.nodes.all(b)?;
        let mut places = List::room(nodes.len(), b)?;
        let mut parts: List<Part> = List::default();
        let (mut whole, mut verts) = (Span::NONE, 0);
        for (node, n) in nodes.iter().enumerate() {
            let own = Place::of(n);
            let parent = usize::try_from(n.parent).ok().and_then(|p| places.get(p));
            let place = parent.map_or(own, |p| own.under(p));
            places.push(place, b)?;
            let Some(md) = n.mesh.as_deref().filter(|md| md.render && md.indices.len() >= 3 && !md.positions.is_empty()) else { continue };
            let span = Span::of(md.positions.all(b)?.iter().map(|p| place.point(*p)));
            whole = whole.and(&span);
            parts.push(Part { node, material: material(md), span, scale: place.scale, first: verts }, b)?;
            verts += md.positions.len();
        }
        let all = parts.all(b)?;
        // both surfaces may move, and parts of the model may be drawn as one mesh as large as it
        let far = sub(whole.max, whole.min);
        let reach = 2.0 * LEVELS.iter().map(|l| l.shift(f64::from(sqrt(dot(far, far)))) as f32).fold(0.0, f32::max);
        if !(reach > 0.0 && reach.is_finite()) || u32::try_from(verts).is_err() {
            return Ok(None);
        }

        let mut faces: List<Face> = List::default();
        for p in all {
            let mut near = List::default();
            for o in parts.all(b)? {
                if o.material != p.material && o.span.near(&p.span, reach) {
                    near.push(o.span, b)?;
                }
            }
            let (Some(place), Some(md)) = (places.get(p.node), nodes.get(p.node).and_then(|n| n.mesh.as_deref())) else { continue };
            if near.is_empty() {
                continue;
            }
            for t in md.indices.all(b)?.as_chunks::<3>().0 {
                let corner = |i: u32| md.positions.get(i as usize).map(|v| place.point(*v));
                let [Some(x), Some(y), Some(z)] = t.map(corner) else { continue };
                let Some(face) = Face::new([x, y, z], p.material, t.map(|i| i + p.first as u32)) else { continue };
                let span = face.span();
                if near.all(b)?.iter().any(|o| o.near(&span, reach)) {
                    faces.push(face, b)?;
                }
            }
        }
        if faces.is_empty() {
            return Ok(None);
        }

        let mut each = List::filled(verts, f32::INFINITY, b)?;
        let mut any = false;
        let faces = faces.all(b)?;
        let mut close: List<u32> = List::default();
        let tree = Tree::over(faces, b)?;
        for face in faces {
            close.truncate(0);
            tree.within(faces, &face.swept(reach), b, |i, other| if face.covers(other) { close.push(i, b) } else { Ok(()) })?;
            b.steps((close.len() * LOOKS.len()) as u64 * LOOK)?;
            for other in close.all(b)?.iter().filter_map(|i| faces.get(*i as usize)) {
                let ways = LOOKS.into_iter().filter_map(|look| other.met(face.point(look), face.normal));
                let way = ways.map(f32::abs).fold(f32::INFINITY, f32::min);
                if !(way <= reach) {
                    continue;
                }
                any = true;
                for v in face.verts.into_iter().chain(other.verts) {
                    if let Some(r) = each.get_mut(v as usize) {
                        *r = r.min((way * 0.5).max(LEAST));
                    }
                }
            }
        }
        Ok(any.then_some(Rooms { parts, each }))
    }

    fn write(self, m: &mut Model, b: &Budget) -> Result<(), Stop> {
        for p in self.parts.all(b)? {
            let Some(md) = m.nodes.get_mut(p.node).and_then(|n| n.mesh.as_deref_mut()) else { continue };
            let own = self.each.run(p.first, md.positions.len(), b)?;
            if own.iter().any(|r| r.is_finite()) {
                md.room = Some(b.boxed(List::of(own.iter().map(|r| r / p.scale), b)?)?);
            }
        }
        Ok(())
    }
}

/// What a surface is drawn with: two of one material may show through each other and nobody sees it.
fn material(md: &Mesh) -> u64 {
    let names = [&md.textures[0], &md.material];
    names.iter().flat_map(|n| n.iter().chain(&[0])).fold(0xcbf2_9ce4_8422_2325, |h, c| {
        (h ^ u64::from(c.to_ascii_lowercase())).wrapping_mul(0x100_0000_01B3)
    })
}
