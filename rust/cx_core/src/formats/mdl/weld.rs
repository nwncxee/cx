//! The weld: corners that agree in everything a vertex holds become one vertex. The engine compares floats, so 0 and -0
//! are one and a NaN is like nothing, not even itself.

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

/// Steps from one face at three vertices to the next.
const NEAR: u64 = 8;

/// Steps it takes to gather what one vertex holds, each of it from a list of its own.
const HOLD: u64 = 16;

impl Welder<'_, '_, '_> {
    /// The vertex a corner makes. A list that has no such element gives a default, counted; a constraint or a bone
    /// count before the start of its list ends the parse.
    fn hold(&mut self, k: &Key) -> Result<Held, Stop> {
        self.b.steps(HOLD)?;
        let raw = self.raw;
        let mut h = Held::new();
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
        Ok(h)
    }

    /// The number of the vertex `k` makes, and whether it is a new one. `of` holds each number's key.
    fn number(&mut self, table: &mut Table, of: &mut List<Key>, k: Key) -> Result<(usize, bool), Stop> {
        let (h, b) = (self.hold(&k)?, self.b);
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
                let other = self.hold(key)?;
                self.ctx.tally = counted;
                Ok(!other.nan && other.held() == h.held())
            })?;
            match found {
                Ok(n) => return Ok((n, false)),
                Err(seat) => table.add(hash, seat, b)?,
            }
        };
        of.push(k, b)?;
        Ok((n, true))
    }

    fn corners(&self, i: usize, f: &RawFace, normals: &[i32; 3]) -> [Key; 3] {
        let mirror = self.raw.mirror.get(i).map_or(0, |m| m & 0xFF);
        core::array::from_fn(|c| Key { vert: f.v[c], tvert: f.t[c], normal: normals[c], mirror })
    }

    pub fn weld(&mut self, normals: &List<[i32; 3]>, walkmesh: bool) -> Result<Weld, Stop> {
        let (faces, b) = (&self.raw.faces, self.b);
        let (mut table, mut of) = (Table::default(), List::default());
        let mut out = Weld { keys: List::default(), faces: List::room(faces.len(), b)? };
        let mut near = walkmesh.then(Near::default);
        for (i, (f, normal)) in faces.all(b)?.iter().zip(normals.all(b)?).enumerate() {
            let keys = self.corners(i, f, normal);
            let mut ids = [0; 3];
            for (id, k) in ids.iter_mut().zip(keys) {
                let (n, new) = self.number(&mut table, &mut of, k)?;
                *id = n;
                if let Some(near) = near.as_mut().filter(|_| new) {
                    near.vertex(b)?;
                }
            }
            let v = match near.as_mut() {
                None => ids.map(|n| n as i32),
                Some(near) => {
                    let like = near.first_like(ids, b)?.and_then(|p| Some((near.ids.get(p)?, out.faces.get(p)?.v)));
                    let mut v = [0; 3];
                    for ((v, id), k) in v.iter_mut().zip(ids).zip(keys) {
                        *v = match like.and_then(|(theirs, at)| Some(at[theirs.iter().position(|t| *t == id)?])) {
                            Some(at) => at,
                            None => {
                                out.keys.push(k, b)?;
                                (out.keys.len() - 1) as i32
                            }
                        };
                    }
                    near.face(ids, b)?;
                    v
                }
            };
            out.faces.push(Face {
                v,
                smooth_group: f.smooth_group,
                surface: f.surface,
                adjacent: [-1; 3],
                ..Face::default()
            }, b)?;
        }
        if !walkmesh {
            out.keys = of;
        }
        Ok(out)
    }
}

/// A walkmesh is welded a face at a time: against the first earlier face that has two of its corners, and no other, so
/// that its triangles stay apart. This knows the faces at each different vertex.
#[derive(Default)]
struct Near {
    /// Each face's three vertices, by number.
    ids: List<[usize; 3]>,
    /// The first and the last face at each vertex, one past it in number; 0 for none.
    ends: List<(u32, u32)>,
    /// For each corner of each face the next face at its vertex, likewise.
    next: List<[u32; 3]>,
}

impl Near {
    fn vertex(&mut self, b: &Budget) -> Result<(), Stop> {
        self.ends.push((0, 0), b)
    }

    /// Lists the face at each of its vertices, once at each.
    fn face(&mut self, ids: [usize; 3], b: &Budget) -> Result<(), Stop> {
        let me = self.ids.len() as u32 + 1;
        self.ids.push(ids, b)?;
        self.next.push([0; 3], b)?;
        for (c, id) in ids.iter().enumerate() {
            if ids.iter().take(c).any(|before| before == id) {
                continue;
            }
            let Some((first, last)) = self.ends.get_mut(*id) else { continue };
            let before = core::mem::replace(last, me);
            if before == 0 {
                *first = me;
            } else if let Some(n) = self.link(before, *id) {
                *n = me;
            }
        }
        Ok(())
    }

    /// The place that holds which face comes after `face` at vertex `id`.
    fn link(&mut self, face: u32, id: usize) -> Option<&mut u32> {
        let at = (face as usize).checked_sub(1)?;
        let c = self.ids.get(at)?.iter().position(|i| *i == id)?;
        self.next.get_mut(at)?.get_mut(c)
    }

    /// The first face at two of the three corners. The three lists ascend, so they are walked side by side.
    fn first_like(&mut self, ids: [usize; 3], b: &Budget) -> Result<Option<usize>, Stop> {
        let mut at = ids.map(|id| self.ends.get(id).map_or(0, |e| e.0));
        loop {
            b.steps(NEAR)?;
            let Some(least) = at.iter().copied().filter(|f| *f != 0).min() else { return Ok(None) };
            if at.iter().filter(|f| **f == least).count() >= 2 {
                return Ok(Some(least as usize - 1));
            }
            for (f, id) in at.iter_mut().zip(ids).filter(|(f, _)| **f == least) {
                *f = self.link(least, id).map_or(0, |n| *n);
            }
        }
    }
}
