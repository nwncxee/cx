//! The weld: corners that agree in everything a vertex holds become one vertex. The engine compares floats, so 0 and -0
//! are one and a NaN is like nothing, not even itself.

use super::edges::meet;
use super::list::List;
use super::table::{hash, Table};
use super::{Budget, Ctx, Face, Raw, RawFace, Skin, Stop, Vec3};

/// Where a welded vertex comes from: what it holds is what the authored lists hold there.
#[derive(Clone, Copy, PartialEq)]
pub(super) struct Key {
    pub vert: i32,
    pub tvert: i32,
    pub normal: i32,
    mirror: i32,
}

pub(super) struct Weld {
    pub keys: List<Key>,
    pub faces: List<Face>,
}

pub(super) struct Welder<'a, 'c, 'h> {
    pub raw: &'a Raw,
    pub normals: &'a List<Vec3>,
    pub constraints: Option<&'a List<f32>>,
    pub skin: Option<&'a Skin>,
    /// A morphing mesh, whose vertices must also agree in every frame: they do when they come from one place.
    pub frames: bool,
    pub ctx: &'c mut Ctx<'h>,
    pub b: &'h Budget,
}

/// The most words a vertex holds.
const WORDS: usize = 40;

/// Everything one vertex holds, as words that are equal where the values are.
struct Held {
    words: [u32; WORDS],
    len: usize,
    nan: bool,
}

impl Held {
    fn new() -> Held {
        Held { words: [0; WORDS], len: 0, nan: false }
    }
    fn word(&mut self, w: u32) {
        if let Some(to) = self.words.get_mut(self.len) {
            *to = w;
            self.len += 1;
        }
    }
    fn floats(&mut self, all: &[f32]) {
        for f in all {
            self.nan |= f.is_nan();
            // adding 0 makes a 0 of -0
            self.word((f + 0.0).to_bits());
        }
    }
    fn held(&self) -> &[u32] {
        self.words.get(..self.len).unwrap_or_default()
    }
}

/// Steps to look up the vertices of the face a face of a walkmesh is welded to.
const LIKE: u64 = 24;

/// Steps it takes to gather what one vertex holds, each of it from a list of its own.
const HOLD: u64 = 16;

impl Welder<'_, '_, '_> {
    /// Writes the vertex a corner makes to `h`. A list that has no such element gives a default, counted; a constraint or
    /// a bone count before the start of its list ends the parse.
    fn hold(&mut self, k: &Key, h: &mut Held) -> Result<(), Stop> {
        self.b.steps(HOLD)?;
        let raw = self.raw;
        (h.len, h.nan) = (0, false);
        let at = |i: i32| usize::try_from(i).ok();
        h.word(k.mirror as u32);
        let position: Vec3 = self.ctx.at(&raw.verts, k.vert);
        h.floats(&position);
        h.floats(&at(k.normal).and_then(|i| self.normals.get(i)).copied().unwrap_or_default());
        if !raw.colors.is_empty() {
            let colour: Vec3 = self.ctx.at(&raw.colors, k.vert);
            h.floats(&colour);
        }
        let tvert = if raw.tverts[0].is_empty() { 0 } else { k.tvert };
        for set in raw.tverts.iter().filter(|s| !s.is_empty()) {
            // the third float is compared too, though it is not kept
            let uvw: Vec3 = self.ctx.at(set, tvert);
            h.floats(&uvw);
        }
        if !raw.tangents.is_empty() {
            h.floats(&at(k.normal).and_then(|i| raw.tangents.get(i)).copied().unwrap_or_default());
        }
        if let Some(c) = self.constraints {
            h.floats(&[c.get(at(k.vert).ok_or(Stop::Index)?).copied().unwrap_or(0.0)]);
        }
        if let Some(s) = self.skin {
            let v = at(k.vert);
            let slots = v.and_then(|v| s.slots.get(v)).copied().unwrap_or_default();
            slots.iter().for_each(|b| h.word(u32::from(*b)));
            h.floats(&v.and_then(|v| s.weights.get(v)).copied().unwrap_or_default());
            h.word(s.influences.get(v.ok_or(Stop::Index)?).copied().unwrap_or(0) as u32);
        }
        if self.frames {
            [k.vert, tvert, k.normal].iter().for_each(|i| h.word(*i as u32));
        }
        Ok(())
    }

    /// The number of the vertex `k` makes. `of` holds each number's key; `h` and `other` are room for what two hold.
    fn number(&mut self, table: &mut Table, of: &mut List<Key>, k: Key, [h, other]: &mut [Held; 2]) -> Result<i32, Stop> {
        self.hold(&k, h)?;
        let b = self.b;
        let n = if h.nan {
            // like none before it and none to come
            table.add_unlike()
        } else {
            let hash = hash(h.held().iter().copied());
            // the counter has counted this corner's reads; looking again must not count
            let counted = self.ctx.tally;
            let found = table.find(hash, b, |n| {
                let Some(key) = of.get(n) else { return Ok(false) };
                if *key == k {
                    return Ok(true);
                }
                self.hold(key, other)?;
                self.ctx.tally = counted;
                Ok(!other.nan && other.held() == h.held())
            })?;
            match found {
                Ok(n) => return Ok(n as i32),
                Err(seat) => table.add(hash, seat, b)?,
            }
        };
        of.push(k, b)?;
        Ok(n as i32)
    }

    fn corners(&self, i: usize, f: &RawFace, normals: &[i32; 3]) -> [Key; 3] {
        let mirror = self.raw.mirror.get(i).map_or(0, |m| m & 0xFF);
        core::array::from_fn(|c| Key { vert: f.v[c], tvert: f.t[c], normal: normals[c], mirror })
    }

    pub fn weld(&mut self, normals: &List<[i32; 3]>, walkmesh: bool) -> Result<Weld, Stop> {
        let (from, b) = (&self.raw.faces, self.b);
        let (mut table, mut keys) = (Table::default(), List::default());
        let mut held = [Held::new(), Held::new()];
        let mut faces = List::room(from.len(), b)?;
        for (i, (f, normal)) in from.all(b)?.iter().zip(normals.all(b)?).enumerate() {
            let mut v = [0; 3];
            for (v, k) in v.iter_mut().zip(self.corners(i, f, normal)) {
                *v = self.number(&mut table, &mut keys, k, &mut held)?;
            }
            faces.push(Face {
                v,
                smooth_group: f.smooth_group,
                surface: f.surface,
                adjacent: [-1; 3],
                ..Face::default()
            }, b)?;
        }
        if walkmesh {
            keys = self.part(&mut faces, keys.len(), normals)?;
        }
        Ok(Weld { keys, faces })
    }

    /// A walkmesh is welded a face at a time: against the first earlier face that has two of its corners, and no other,
    /// so that its triangles stay apart. Every other corner is a vertex of its own. Answers the vertices' keys.
    fn part(&self, faces: &mut List<Face>, vertices: usize, normals: &List<[i32; 3]>) -> Result<List<Key>, Stop> {
        const NONE: u32 = u32::MAX;
        let b = self.b;
        // each face's vertices while like corners were one
        let one = List::of(faces.all(b)?.iter().map(|f| f.v), b)?;
        let mut like = List::filled(one.len(), NONE, b)?;
        // the first face at two corners is the first one along one of the edges
        meet(&one, |v| *v, vertices, b, |face, _, other| {
            if let Some(l) = like.get_mut(face).filter(|_| other < face) {
                *l = (*l).min(other as u32);
            }
        })?;
        // or, for a face with a vertex twice, the first one at that vertex
        let twice = |[a, b, c]: [i32; 3]| if a == b || a == c { Some(a) } else { Some(b).filter(|b| *b == c) };
        if one.all(b)?.iter().any(|v| twice(*v).is_some()) {
            let mut first = List::filled(vertices, NONE, b)?;
            b.steps(one.len() as u64 * LIKE)?;
            for (i, (v, like)) in one.all(b)?.iter().zip(like.all_mut(b)?).enumerate() {
                if let Some(first) = twice(*v).and_then(|v| first.get(v as usize)) {
                    *like = (*like).min(*first);
                }
                for v in v {
                    if let Some(first) = first.get_mut(*v as usize).filter(|f| **f == NONE) {
                        *first = i as u32;
                    }
                }
            }
        }
        let mut keys = List::default();
        b.steps(one.len() as u64 * LIKE)?;
        let from = self.raw.faces.all(b)?.iter().zip(normals.all(b)?);
        for (i, ((v, like), (f, normal))) in one.all(b)?.iter().zip(like.all(b)?).zip(from).enumerate() {
            let theirs = one.get(*like as usize).zip(faces.get(*like as usize).map(|f| f.v));
            let mut mine = [0; 3];
            for ((mine, v), k) in mine.iter_mut().zip(v).zip(self.corners(i, f, normal)) {
                *mine = match theirs.and_then(|(one, at)| Some(at[one.iter().position(|t| t == v)?])) {
                    Some(at) => at,
                    None => {
                        keys.push(k, b)?;
                        (keys.len() - 1) as i32
                    }
                };
            }
            if let Some(f) = faces.get_mut(i) {
                f.v = mine;
            }
        }
        Ok(keys)
    }
}
