//! The bodies of a text model's arrays. After its keyword an array states a count and that many lines follow; a count
//! and any second word, and the elements follow as raw bytes; or no count, and lines follow up to one that starts
//! `endlist`. What a file declares is believed only as far as the rest of it could hold.

use super::ascii::Reader;
use super::lex::{self, skip, starts, Scan};
use super::list::List;
use super::{Name, RawFace, Skin, Stop, Track, Vec2, Vec3, Vec4};
use crate::alloy::assets::{mdl_axis_angle_to_quat, mdl_track_fits};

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
    ) -> Result<List<T>, Stop> {
        match self.form(args, stride) {
            Form::Blob(b) => List::of(b.chunks_exact(stride.max(1)).map(bytes), self.b),
            Form::Lines(n) => {
                let mut v = List::room(n, self.b)?;
                while v.len() < n {
                    let Some(l) = self.array_line() else { break };
                    v.push(line(l), self.b)?;
                }
                v.fill_to(n, T::default(), self.b)?;
                Ok(v)
            }
            Form::EndList => {
                let mut v = List::default();
                while let Some(l) = self.list_line() {
                    v.push(line(l), self.b)?;
                }
                Ok(v)
            }
        }
    }

    pub fn vec3s(&mut self, args: &[u8]) -> Result<List<Vec3>, Stop> {
        self.array(args, 12, |l| lex::vec3(l, [0.0; 3]), floats)
    }

    /// Texture coordinates: a line holds three floats and the third is not kept.
    pub fn vec2s(&mut self, args: &[u8]) -> Result<List<Vec2>, Stop> {
        let two = |[u, v, _]: Vec3| [u, v];
        self.array(args, 12, |l| two(lex::vec3(l, [0.0; 3])), |b| two(floats(b)))
    }

    pub fn vec4s(&mut self, args: &[u8]) -> Result<List<Vec4>, Stop> {
        self.array(args, 16, |l| lex::vec4(l, [0.0; 4]), floats)
    }

    pub fn floats(&mut self, args: &[u8]) -> Result<List<f32>, Stop> {
        self.array(args, 4, |l| lex::float(l, 0.0), |b| f32::from_bits(word(b, 0) as u32))
    }

    pub fn ints(&mut self, args: &[u8]) -> Result<List<i32>, Stop> {
        self.array(args, 4, |l| lex::int(l, 0), |b| word(b, 0))
    }

    pub fn uints(&mut self, args: &[u8]) -> Result<List<u32>, Stop> {
        self.array(args, 4, |l| lex::int(l, 0) as u32, |b| word(b, 0) as u32)
    }

    /// Faces, eight whole numbers each: corners, smoothing group, texture corners, surface.
    pub fn faces(&mut self, args: &[u8]) -> Result<List<RawFace>, Stop> {
        let face = |[a, b, c, smooth_group, s, t, u, surface]: [i32; 8]| RawFace {
            v: [a, b, c],
            smooth_group,
            t: [s, t, u],
            surface,
        };
        self.array(args, 32, |l| face(Scan::new(l).ints()), |r| face(core::array::from_fn(|i| word(r, i))))
    }

    /// Lists of whole numbers, each behind a line that states its length. There is no raw form.
    pub fn nested(&mut self, args: &[u8]) -> Result<List<List<u32>>, Stop> {
        let Form::Lines(n) = self.form(args, 8) else { return Ok(List::default()) };
        let mut v = List::room(n, self.b)?;
        for _ in 0..n {
            let Some(head) = self.array_line() else { break };
            let m = self.cap(lex::int(head, 0), 4, false);
            let mut inner = List::room(m, self.b)?;
            while inner.len() < m {
                let Some(l) = self.array_line() else { break };
                inner.push(lex::int(l, 0) as u32, self.b)?;
            }
            inner.fill_to(m, 0, self.b)?;
            v.push(inner, self.b)?;
        }
        while v.len() < n {
            v.push(List::default(), self.b)?;
        }
        Ok(v)
    }

    /// Names, one a line. There is no raw form, so a second word behind the count says nothing.
    pub fn names(&mut self, args: &[u8]) -> Result<List<Name>, Stop> {
        let mut sc = Scan::new(args);
        let declared = sc.int(0);
        if sc.matched == 0 {
            let mut v = List::default();
            while let Some(l) = self.list_line() {
                v.push(lex::string(l, self.b)?, self.b)?;
            }
            return Ok(v);
        }
        let n = self.cap(declared, 8, false);
        let mut v = List::room(n, self.b)?;
        while v.len() < n {
            let Some(l) = self.array_line() else { break };
            v.push(lex::string(l, self.b)?, self.b)?;
        }
        while v.len() < n {
            v.push(Name::default(), self.b)?;
        }
        Ok(v)
    }

    /// Up to four bones and weights a vertex. A bone gets its slot at its first mention; which node it is waits for
    /// the tree. The last block of a node stands alone.
    pub fn weights(&mut self, skin: &mut Skin, args: &[u8]) -> Result<(), Stop> {
        let b = self.b;
        let mut slots = super::ascii_tree::Names::default();
        skin.named = true;
        skin.weights.truncate(0);
        skin.bones.truncate(0);
        skin.slots.truncate(0);
        skin.influences.truncate(0);
        skin.bone_names.truncate(0);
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
                let (at, new) = slots.add(bone, b)?;
                if new {
                    skin.bone_names.push(lex::lower(bone, b)?, b)?;
                }
                (*s, *w) = (at, v);
            }
            skin.weights.push(weight, b)?;
            skin.bones.push(u32::from_le_bytes(slot.map(|s| s as u8)), b)?;
            skin.slots.push(slot.map(|s| s as u16), b)?;
            skin.influences.push(n as i32, b)?;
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
        self.tracks.push(t, self.b)
    }

    /// One key at time 0. Four values are an axis and an angle: the count says so, not the keyword.
    pub fn single(&mut self, id: i32, args: &[u8]) -> Result<(), Stop> {
        let mut k = Key::read(args);
        if k.n == 4 {
            k.turn(0);
        }
        let floats = &mut self.model.floats;
        let at = floats.len();
        floats.push(0.0, self.b)?;
        for v in k.v.into_iter().take(k.n) {
            floats.push(v, self.b)?;
        }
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
        let Some(k0) = keys.get(0) else { return Ok(()) };
        let row = k0.n.saturating_sub(1);
        let columns = if bezier { row / 3 } else { row };
        let per = if bezier { columns * 3 } else { columns };
        if keys.len() * per > i32::MAX as usize {
            self.clamped += 1;
            return Ok(());
        }
        let (floats, b) = (&mut self.model.floats, self.b);
        let (at, all) = (floats.len(), keys.len() * (per + 1));
        floats.room_for(all, b)?;
        floats.extend(keys.all(b)?.iter().map(|k| k.v[0]), b)?;
        // the values of all keys in a row, so a key of another length shifts what follows it
        for k in keys.all(b)? {
            for v in k.v.iter().take(k.n).skip(1).take(at + all - floats.len()) {
                floats.push(*v, b)?;
            }
        }
        floats.fill_to(at + all, 0.0, b)?;
        self.keep(Track { id, columns: columns as i32, bezier, empty_single: false, at, keys: keys.len(), values: keys.len() * per })
    }
}
