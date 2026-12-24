//! The bodies of a text model's arrays. After its keyword an array states a count and that many lines follow; a count
//! and any second word, and the elements follow as raw bytes; or no count, and lines follow up to one that starts
//! `endlist`. What a file declares is believed only as far as the rest of it could hold.

use super::ascii::Reader;
use super::lex::{self, skip, starts, Scan};
use super::{push, room, Name, RawFace, Skin, Stop, Track, Vec2, Vec3, Vec4};
use crate::alloy::assets::{mdl_axis_angle_to_quat, mdl_track_fits};
use alloc::vec::Vec;

enum Form<'a> {
    Lines(usize),
    Blob(&'a [u8]),
    EndList,
}

/// One key: up to ten floats, the first of a keyed one its time, and how many the line held.
#[derive(Clone, Copy, Default)]
struct Key {
    v: [f32; 10],
    n: usize,
}

impl Key {
    fn read(line: &[u8]) -> Key {
        let mut sc = Scan::new(line);
        let mut v = [0.0; 10];
        for f in &mut v {
            *f = sc.float(0.0);
        }
        Key { v, n: sc.matched }
    }

    /// Makes the axis and angle in the four floats from `at` on a quaternion.
    fn turn(&mut self, at: usize) {
        if let Some([x, y, z, w]) = self.v.get_mut(at..at + 4) {
            [*x, *y, *z, *w] = mdl_axis_angle_to_quat(*x, *y, *z, *w);
        }
    }

    fn timed(line: &[u8]) -> Key {
        let mut k = Key::read(line);
        if k.n == 5 {
            k.turn(1);
        }
        k
    }

    fn of_bytes(b: &[u8]) -> Key {
        // a larger count than a key has floats would size a track past them
        Key { v: floats(b), n: word(b, 10).clamp(0, 10) as usize }
    }
}

/// Word `i` of a raw element.
fn word(b: &[u8], i: usize) -> i32 {
    b.as_chunks::<4>().0.get(i).map_or(0, |w| i32::from_le_bytes(*w))
}

fn floats<const N: usize>(b: &[u8]) -> [f32; N] {
    core::array::from_fn(|i| f32::from_bits(word(b, i) as u32))
}

impl<'a> Reader<'a, '_, '_> {
    fn form(&mut self, args: &[u8], stride: usize) -> Form<'a> {
        let mut sc = Scan::new(args);
        let declared = sc.int(0);
        if sc.matched == 0 {
            return Form::EndList;
        }
        let raw = !sc.word().is_empty();
        let n = self.cap(declared, stride as i32, raw);
        if raw { Form::Blob(self.blob(n.saturating_mul(stride))) } else { Form::Lines(n) }
    }

    /// The next line of a list that ends at `endlist` or with the file.
    fn list_line(&mut self) -> Option<&'a [u8]> {
        self.array_line().filter(|l| !starts(skip(l), "endlist"))
    }

    /// One array of `stride` bytes an element, each made from its line or its bytes. A line the file is short of
    /// leaves the default.
    fn array<T: Copy + Default>(
        &mut self,
        args: &[u8],
        stride: usize,
        line: impl Fn(&[u8]) -> T,
        bytes: impl Fn(&[u8]) -> T,
    ) -> Result<Vec<T>, Stop> {
        match self.form(args, stride) {
            Form::Blob(b) => super::gather(b.chunks_exact(stride.max(1)).map(bytes)),
            Form::Lines(n) => {
                let mut v = room(n)?;
                while v.len() < n {
                    let Some(l) = self.array_line() else { break };
                    v.push(line(l));
                }
                v.resize(n, T::default());
                Ok(v)
            }
            Form::EndList => {
                let mut v = Vec::new();
                while let Some(l) = self.list_line() {
                    push(&mut v, line(l))?;
                }
                Ok(v)
            }
        }
    }

    pub fn vec3s(&mut self, args: &[u8]) -> Result<Vec<Vec3>, Stop> {
        self.array(args, 12, |l| lex::vec3(l, [0.0; 3]), floats)
    }

    /// Texture coordinates: a line holds three floats and the third is not kept.
    pub fn vec2s(&mut self, args: &[u8]) -> Result<Vec<Vec2>, Stop> {
        let two = |[u, v, _]: Vec3| [u, v];
        self.array(args, 12, |l| two(lex::vec3(l, [0.0; 3])), |b| two(floats(b)))
    }

    pub fn vec4s(&mut self, args: &[u8]) -> Result<Vec<Vec4>, Stop> {
        self.array(args, 16, |l| lex::vec4(l, [0.0; 4]), floats)
    }

    pub fn floats(&mut self, args: &[u8]) -> Result<Vec<f32>, Stop> {
        self.array(args, 4, |l| lex::float(l, 0.0), |b| f32::from_bits(word(b, 0) as u32))
    }

    pub fn ints(&mut self, args: &[u8]) -> Result<Vec<i32>, Stop> {
        self.array(args, 4, |l| lex::int(l, 0), |b| word(b, 0))
    }

    pub fn uints(&mut self, args: &[u8]) -> Result<Vec<u32>, Stop> {
        self.array(args, 4, |l| lex::int(l, 0) as u32, |b| word(b, 0) as u32)
    }

    /// Faces, eight whole numbers each: corners, smoothing group, texture corners, surface.
    pub fn faces(&mut self, args: &[u8]) -> Result<Vec<RawFace>, Stop> {
        let face = |[a, b, c, smooth_group, s, t, u, surface]: [i32; 8]| RawFace {
            v: [a, b, c],
            smooth_group,
            t: [s, t, u],
            surface,
        };
        self.array(args, 32, |l| face(Scan::new(l).ints()), |r| face(core::array::from_fn(|i| word(r, i))))
    }

    /// Lists of whole numbers, each behind a line that states its length. There is no raw form.
    pub fn nested(&mut self, args: &[u8]) -> Result<Vec<Vec<u32>>, Stop> {
        let Form::Lines(n) = self.form(args, 8) else { return Ok(Vec::new()) };
        let mut v = room(n)?;
        for _ in 0..n {
            let Some(head) = self.array_line() else { break };
            let m = self.cap(lex::int(head, 0), 4, false);
            let mut inner = room(m)?;
            while inner.len() < m {
                let Some(l) = self.array_line() else { break };
                inner.push(lex::int(l, 0) as u32);
            }
            inner.resize(m, 0);
            v.push(inner);
        }
        v.resize_with(n, Vec::new);
        Ok(v)
    }

    /// Names, one a line. There is no raw form, so a second word behind the count says nothing.
    pub fn names(&mut self, args: &[u8]) -> Result<Vec<Name>, Stop> {
        let mut sc = Scan::new(args);
        let declared = sc.int(0);
        if sc.matched == 0 {
            let mut v = Vec::new();
            while let Some(l) = self.list_line() {
                push(&mut v, lex::string(l)?)?;
            }
            return Ok(v);
        }
        let n = self.cap(declared, 8, false);
        let mut v = room(n)?;
        while v.len() < n {
            let Some(l) = self.array_line() else { break };
            v.push(lex::string(l)?);
        }
        v.resize_with(n, Name::default);
        Ok(v)
    }

    /// Up to four bones and weights a vertex. A bone gets its slot at its first mention; which node it is waits for
    /// the tree. The last block of a node stands alone.
    pub fn weights(&mut self, skin: &mut Skin, args: &[u8]) -> Result<(), Stop> {
        let mut slots = super::ascii_tree::Names::default();
        skin.named = true;
        skin.weights.clear();
        skin.bones.clear();
        skin.slots.clear();
        skin.influences.clear();
        skin.bone_names.clear();
        let mut left = match self.form(args, 0x48) {
            Form::Blob(_) => 0,
            Form::Lines(n) => n,
            Form::EndList => usize::MAX,
        };
        let listed = left == usize::MAX;
        while left > 0 {
            let line = if listed { self.list_line() } else { self.array_line() };
            let Some(line) = line else { break };
            left -= 1;
            let mut pairs = [(&[][..], 0.0f32); 4];
            let mut sc = Scan::new(line);
            for p in &mut pairs {
                *p = (sc.word(), sc.float(0.0));
            }
            let n = sc.matched / 2;
            let mut slot = [0usize; 4];
            let mut weight = [0.0f32; 4];
            for ((s, w), (bone, v)) in slot.iter_mut().zip(&mut weight).zip(pairs).take(n) {
                let (at, new) = slots.add(bone)?;
                if new {
                    push(&mut skin.bone_names, lex::lower(bone)?)?;
                }
                (*s, *w) = (at, v);
            }
            push(&mut skin.weights, weight)?;
            push(&mut skin.bones, u32::from_le_bytes(slot.map(|s| s as u8)))?;
            push(&mut skin.slots, slot.map(|s| s as u16))?;
            push(&mut skin.influences, n as i32)?;
        }
        Ok(())
    }

    /// Keeps a track, whose floats are the last of the model's, unless it is shorter or narrower than what reads it.
    fn keep(&mut self, t: Track) -> Result<(), Stop> {
        if !mdl_track_fits(t.id, t.columns, t.bezier, t.keys, t.values) {
            self.model.floats.truncate(t.at);
            self.clamped += 1;
            return Ok(());
        }
        push(&mut self.tracks, t)
    }

    /// One key at time 0. Four values are an axis and an angle: the count says so, not the keyword.
    pub fn single(&mut self, id: i32, args: &[u8]) -> Result<(), Stop> {
        let mut k = Key::read(args);
        if k.n == 4 {
            k.turn(0);
        }
        let floats = &mut self.model.floats;
        let at = floats.len();
        floats.try_reserve(k.n + 1).map_err(|_| Stop::NoRoom)?;
        floats.push(0.0);
        floats.extend(k.v.into_iter().take(k.n));
        let values = floats.len() - at - 1;
        self.keep(Track {
            id,
            columns: k.n as i32,
            bezier: false,
            empty_single: k.n == 0,
            at,
            keys: 1,
            values,
        })
    }

    /// Keys whose first value is their time. The first key says how many columns the track has.
    pub fn keyed(&mut self, id: i32, args: &[u8], bezier: bool) -> Result<(), Stop> {
        let keys = self.array(args, 0x2c, Key::timed, Key::of_bytes)?;
        let Some(k0) = keys.first() else { return Ok(()) };
        let row = k0.n.saturating_sub(1);
        let columns = if bezier { row / 3 } else { row };
        let per = if bezier { columns * 3 } else { columns };
        if keys.len() * per > i32::MAX as usize {
            self.clamped += 1;
            return Ok(());
        }
        self.ctx.charge(keys.len() as u64 * (per as u64 + 1), 4)?;
        let floats = &mut self.model.floats;
        let at = floats.len();
        floats.try_reserve(keys.len() * (per + 1)).map_err(|_| Stop::NoRoom)?;
        floats.resize(at + keys.len() * (per + 1), 0.0);
        let (times, values) = floats.get_mut(at..).and_then(|f| f.split_at_mut_checked(keys.len())).unwrap_or_default();
        times.iter_mut().zip(&keys).for_each(|(to, k)| *to = k.v[0]);
        // the values of all keys in a row, so a key of another length shifts what follows it
        let given = keys.iter().flat_map(|k| k.v.iter().take(k.n).skip(1));
        values.iter_mut().zip(given).for_each(|(to, v)| *to = *v);
        self.keep(Track { id, columns: columns as i32, bezier, empty_single: false, at, keys: keys.len(), values: keys.len() * per })
    }
}
