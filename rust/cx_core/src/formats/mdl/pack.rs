//! A parsed model as one block of bytes: every field in a fixed order, little-endian, a list behind its length. The
//! block is sized before it is written and the model let go of list by list, so a large one is not in memory twice for
//! long. The values of a list start at a multiple of [`ALIGN`], so a reader can lend them out where they lie. A name lies in
//! the block once: behind its length where it comes first, and as [`AGAIN`] and its number wherever it comes again. The
//! reader on the C# side (`MdlBlock.cs`) reads the same order.

use super::list::List;
use super::plain::{self, Plain};
use super::table::{self, Table};
use super::tangents::Tangents;
use super::{
    Anim, AnimMesh, Budget, Dangly, Emitter, Light, Mesh, Model, Name, Node, Raw, Reference, Skin, Stop, Tally, Track,
};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt::{self, Write};

/// Where the values of a list start, counted from the start of the block: enough for every number a list is made of.
pub const ALIGN: usize = 4;

/// In place of a name's length: the name is the one of the number in the other bits, counted from 0 in the order the names
/// first come. A name of no letters has no number and is never again.
pub const AGAIN: u32 = 1 << 31;

/// Letters compared, or taken into a hash, for one step.
const LETTERS_PER_STEP: usize = 4;

/// The names of a model, each kept once. They are taken out of the model as the block is counted, and what is written follows
/// the list of who had which.
#[derive(Default)]
struct Names {
    table: Table,
    each: List<Name>,
    /// What stands in the place of each name of the block, in that order: a letter, and behind [`Names::OLD`] the number. A
    /// model has several names a node, most of them empty, so this is kept short.
    had: List<u8>,
    /// How much of [`Self::had`] is written, and how many of [`Self::each`].
    at: usize,
    told: usize,
}

/// What is written in a name's place.
enum Told {
    Empty,
    First(Name),
    Again(u32),
}

impl Names {
    const EMPTY: u8 = 0;
    const NEW: u8 = 1;
    const OLD: u8 = 2;

    /// Takes `name`, and says whether it is a new one.
    fn take(&mut self, name: &mut Name, b: &Budget) -> Result<bool, Stop> {
        let name = core::mem::take(name);
        if name.is_empty() {
            self.had.push(Self::EMPTY, b)?;
            return Ok(false);
        }
        b.steps((name.len() / LETTERS_PER_STEP) as u64)?;
        let words = name.chunks(4).map(|w| w.iter().fold(0, |n, &c| n << 8 | u32::from(c)));
        let hash = table::hash(words.chain([name.len() as u32]));
        let each = &self.each;
        let found = self.table.find(hash, b, |n| {
            let Some(its) = each.get(n).filter(|its| its.len() == name.len()) else { return Ok(false) };
            b.steps((name.len() / LETTERS_PER_STEP) as u64)?;
            Ok(**its == *name)
        })?;
        match found {
            Ok(n) => {
                self.had.push(Self::OLD, b)?;
                self.had.extend((n as u32).to_le_bytes().into_iter(), b)?;
                Ok(false)
            }
            Err(seat) => {
                self.table.add(hash, seat, b)?;
                self.each.push(name, b)?;
                self.had.push(Self::NEW, b)?;
                Ok(true)
            }
        }
    }

    /// What the next place gets.
    fn next(&mut self) -> Told {
        let what = self.had.get(self.at).copied().unwrap_or(Self::EMPTY);
        self.at += 1;
        match what {
            Self::NEW => {
                self.told += 1;
                Told::First(self.each.get_mut(self.told - 1).map(core::mem::take).unwrap_or_default())
            }
            Self::OLD => {
                let n = core::array::from_fn(|i| self.had.get(self.at + i).copied().unwrap_or_default());
                self.at += 4;
                Told::Again(u32::from_le_bytes(n))
            }
            _ => Told::Empty,
        }
    }
}

/// The block. What writes it goes over the model twice: to count the bytes, and to write them where there is room.
struct Out<'b> {
    to: Vec<u8>,
    /// The bytes the block takes; counted as long as `counting` says so, and nothing written.
    size: usize,
    counting: bool,
    /// Why there is no block, if there is a reason.
    stop: Option<Stop>,
    /// The floats of the model's tracks.
    floats: List<f32>,
    names: Names,
    b: &'b Budget,
}

/// How long a text is.
struct Letters(usize);

impl fmt::Write for Letters {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.0 += s.len();
        Ok(())
    }
}

impl fmt::Write for Out<'_> {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        self.put(s.as_bytes());
        Ok(())
    }
}

impl Out<'_> {
    #[inline]
    fn put(&mut self, bytes: &[u8]) {
        if self.counting {
            self.size = self.size.saturating_add(bytes.len());
        } else if self.to.capacity() - self.to.len() >= bytes.len() {
            self.to.extend_from_slice(bytes);
        }
    }

    #[inline]
    fn item<T: Plain>(&mut self, v: &T) {
        self.put(plain::bytes(core::slice::from_ref(v)));
    }

    fn flag(&mut self, v: bool) {
        self.item(&u8::from(v));
    }

    fn len(&mut self, n: usize) {
        self.item(&(n as u32));
    }

    /// A name, which is gone from the model once it is counted.
    fn name(&mut self, v: &mut Name) {
        if self.counting {
            let letters = v.len();
            let taken = self.names.take(v, self.b);
            let new = self.granted(taken);
            self.len(letters);
            self.size = self.size.saturating_add(if new { letters } else { 0 });
            return;
        }
        match self.names.next() {
            Told::First(name) => {
                self.len(name.len());
                self.put(&name);
            }
            Told::Again(n) => self.item(&(AGAIN | n)),
            Told::Empty => self.len(0),
        }
    }

    /// Text of our own, made where it is written.
    fn words(&mut self, v: &dyn fmt::Display) {
        let mut len = Letters(0);
        // neither writer fails
        _ = write!(len, "{v}");
        self.len(len.0);
        _ = write!(self, "{v}");
    }

    /// What the budget gives, or nothing from then on.
    fn granted<T: Default>(&mut self, v: Result<T, Stop>) -> T {
        v.unwrap_or_else(|stop| {
            self.stop.get_or_insert(stop);
            T::default()
        })
    }

    /// A list, which is gone once it is written.
    fn list<T: Plain>(&mut self, v: &mut List<T>) {
        self.each_of(v, |o, all| o.values(all));
    }

    /// The values of a list, behind its length and what brings them to a multiple of [`ALIGN`]; nothing for an empty one.
    fn values<T: Plain>(&mut self, all: &[T]) {
        if all.is_empty() {
            return;
        }
        let at = if self.counting { self.size } else { self.to.len() };
        self.put(&[0; ALIGN][..at.wrapping_neg() % ALIGN]);
        self.put(plain::bytes(all));
    }

    fn each<T>(&mut self, v: &mut List<T>, mut one: impl FnMut(&mut Self, &mut T)) {
        self.each_of(v, |o, all| all.iter_mut().for_each(|x| one(o, x)));
    }

    fn each_of<T>(&mut self, v: &mut List<T>, write: impl FnOnce(&mut Self, &mut [T])) {
        self.len(v.len());
        let all = self.granted(v.all_mut(self.b));
        write(self, all);
        if !self.counting {
            *v = List::default();
        }
    }

    fn maybe<T>(&mut self, v: &mut Option<T>, one: impl FnOnce(&mut Self, &mut T)) {
        self.flag(v.is_some());
        if let Some(x) = v {
            one(self, x);
        }
    }

    fn model(&mut self, m: &mut Model) {
        self.floats = core::mem::take(&mut m.floats);
        if self.counting {
            // a node has a name of its own, and most of the others are had by many
            let room = self.names.each.reserve(m.nodes.len() + 8, self.b);
            self.granted(room);
        }
        self.name(&mut m.stated_name);
        self.name(&mut m.super_name);
        self.item(&m.classification);
        self.flag(m.fog);
        self.flag(m.from_ascii);
        self.item(&m.anim_scale);
        self.item(&m.bmin);
        self.item(&m.bmax);
        self.item(&m.radius);
        self.item(&m.content_hash);
        self.item(&m.node_id_next);
        self.item(&m.refusals);
        self.words(&m.refusal_note);
        self.each(&mut m.nodes, Self::node);
        self.each(&mut m.anims, Self::anim);
        m.floats = core::mem::take(&mut self.floats);
    }

    fn node(&mut self, n: &mut Node) {
        self.name(&mut n.name);
        self.item(&(n.kind as u8));
        self.flag(n.inherit_color);
        self.item(&n.parent);
        self.item(&n.part_number);
        self.item(&n.file_index);
        self.item(&n.content_flags);
        self.item(&n.position);
        self.item(&n.orientation);
        self.item(&n.scale);
        self.list(&mut n.children);
        self.each(&mut n.tracks, Self::track);
        self.maybe(&mut n.mesh, |o, m| o.mesh(m));
        self.maybe(&mut n.skin, |o, s| o.skin(s));
        self.maybe(&mut n.dangly, |o, d| o.dangly(d));
        self.maybe(&mut n.anim_mesh, |o, a| o.anim_mesh(a));
        self.maybe(&mut n.aabb, |o, t| o.list(t));
        self.maybe(&mut n.light, |o, l| o.light(l));
        self.maybe(&mut n.emitter, |o, e| o.emitter(e));
        self.maybe(&mut n.reference, |o, r: &mut Box<Reference>| {
            o.name(&mut r.model);
            o.flag(r.reattachable);
        });
    }

    fn track(&mut self, t: &mut Track) {
        self.item(&[t.id, t.columns]);
        self.item(&[u8::from(t.bezier), u8::from(t.empty_single)]);
        let floats = core::mem::take(&mut self.floats);
        for part in [t.times(&floats, self.b), t.values(&floats, self.b)] {
            let part = self.granted(part);
            self.len(part.len());
            self.values(part);
        }
        self.floats = floats;
    }

    fn mesh(&mut self, m: &mut Mesh) {
        self.list(&mut m.positions);
        self.list(&mut m.normals);
        self.list(&mut m.tangents);
        m.uv.iter_mut().for_each(|s| self.list(s));
        self.list(&mut m.colors);
        self.list(m.room.as_deref_mut().unwrap_or(&mut List::default()));
        self.list(&mut m.indices);
        self.list(&mut m.faces);
        m.textures.iter_mut().for_each(|t| self.name(t));
        self.name(&mut m.material);
        self.name(&mut m.render_hint);
        self.item(&m.render_hint_id);
        self.item(&m.diffuse);
        self.item(&m.ambient);
        self.item(&m.specular);
        self.item(&m.shininess);
        self.item(&m.transparency_hint);
        self.item(&m.tile_fade);
        let flags = [m.render, m.shadow, m.beaming, m.lightmapped, m.rotate_texture, m.walk_mesh, m.indices_are_group0];
        flags.iter().for_each(|f| self.flag(*f));
        self.item(&m.bmin);
        self.item(&m.bmax);
        self.item(&m.average);
        self.item(&m.radius);
        self.item(&m.surface_area);
        self.item(&m.uv_set_count);
        self.list(&mut m.group_counts);
        self.each(&mut m.groups, Self::list);
        self.list(&mut m.leftover_faces);
        self.maybe(&mut m.raw, |o, r| o.raw(r));
    }

    fn raw(&mut self, r: &mut Raw) {
        self.list(&mut r.verts);
        r.tverts.iter_mut().for_each(|s| self.list(s));
        r.tex_indices.iter_mut().for_each(|s| self.list(s));
        self.list(&mut r.colors);
        self.list(&mut r.normals);
        self.list(&mut r.tangents);
        self.list(&mut r.faces);
        self.list(&mut r.mirror);
    }

    fn skin(&mut self, s: &mut Skin) {
        self.list(&mut s.weights);
        self.list(&mut s.bones);
        self.list(&mut s.slots);
        self.list(&mut s.influences);
        self.list(&mut s.bone_nodes);
        self.flag(s.bone_nodes_are_map);
        self.each(&mut s.bone_names, Self::name);
        self.list(&mut s.bone_constants);
        self.list(&mut s.bind_rotation);
        self.list(&mut s.bind_translation);
    }

    fn dangly(&mut self, d: &mut Dangly) {
        self.list(&mut d.constraints);
        self.item(&d.displacement);
        self.item(&d.tightness);
        self.item(&d.period);
    }

    fn anim_mesh(&mut self, a: &mut AnimMesh) {
        self.item(&a.sample_period);
        self.each(&mut a.positions, Self::list);
        self.each(&mut a.uvs, Self::list);
        self.each(&mut a.normals, Self::list);
    }

    fn light(&mut self, l: &mut Light) {
        self.item(&l.flare_radius);
        self.item(&l.priority);
        let flags = [l.ambient_only, l.dynamic, l.affect_dynamic, l.shadow, l.generate_flare, l.fading];
        flags.iter().for_each(|f| self.flag(*f));
        self.each(&mut l.flare_textures, Self::name);
        self.list(&mut l.flare_sizes);
        self.list(&mut l.flare_positions);
        self.list(&mut l.flare_colors);
    }

    fn emitter(&mut self, e: &mut Emitter) {
        [&mut e.update, &mut e.render, &mut e.blend, &mut e.texture, &mut e.chunk].into_iter().for_each(|n| self.name(n));
        self.item(&[e.xgrid, e.ygrid, e.spawn_type, e.render_order]);
        self.item(&e.flags);
        self.item(&[e.dead_space, e.blast_radius, e.blast_length]);
        self.flag(e.two_sided);
        self.flag(e.looping);
    }

    fn anim(&mut self, a: &mut Anim) {
        self.name(&mut a.name);
        self.item(&a.length);
        self.item(&a.trans_time);
        self.name(&mut a.root);
        self.item(&a.raw_node_count);
        self.each(&mut a.events, |o, e| {
            o.item(&e.time);
            o.name(&mut e.name);
        });
        self.each(&mut a.nodes, |o, n| {
            o.name(&mut n.name);
            o.item(&(n.kind as u8));
            o.item(&n.declared_index);
            o.item(&n.part_number);
            o.item(&n.parent);
            o.each(&mut n.tracks, Self::track);
            o.maybe(&mut n.anim_mesh, |o, a| o.anim_mesh(a));
        });
    }
}

/// Whether there is an answer, the two counters, then what `write` writes.
fn block(answered: bool, tally: Tally, b: &Budget, mut write: impl FnMut(&mut Out)) -> Result<Vec<u8>, Stop> {
    let mut out = Out { to: Vec::new(), size: 0, counting: true, stop: None, floats: List::default(), names: Names::default(), b };
    for counting in [true, false] {
        out.counting = counting;
        if !counting {
            b.reserve(&mut out.to, out.size)?;
        }
        out.flag(answered);
        out.item(&[tally.out_of_range, tally.hint_misses]);
        write(&mut out);
        if let Some(stop) = out.stop.take() {
            return Err(stop);
        }
    }
    Ok(out.to)
}

fn refusal(stop: &Stop, tally: Tally) -> Vec<u8> {
    // a budget that is used up still has the words to say so; without memory even for them the block is empty
    block(false, tally, &Budget::endless(), |out| out.words(stop)).unwrap_or_default()
}

/// One parse's answer as a block out of the same budget: the counters, then the model or the words of the refusal.
pub fn pack(answer: Result<Model, Stop>, tally: Tally, b: &Budget) -> Vec<u8> {
    let block = answer.and_then(|mut m| block(true, tally, b, |out| out.model(&mut m)));
    block.unwrap_or_else(|stop| refusal(&stop, tally))
}

/// A tangent pass's answer as a block: the counters, then the three lists, empty for a mesh that takes no tangents, or
/// the words of a refusal.
pub fn pack_tangents(answer: Result<Option<Tangents>, Stop>, tally: Tally, b: &Budget) -> Vec<u8> {
    let block = answer.map(Option::unwrap_or_default).and_then(|mut t| {
        block(true, tally, b, |out| {
            out.list(&mut t.tangents);
            out.list(&mut t.copies);
            out.list(&mut t.moved);
        })
    });
    block.unwrap_or_else(|stop| refusal(&stop, tally))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The size is counted before the block is written, so what brings a list to its place has to come out the same twice.
    #[test]
    fn the_values_of_a_list_start_where_they_can_be_lent() {
        let b = Budget::endless();
        for odd in 0..9usize {
            let block = block(true, Tally::default(), &b, |out| {
                out.len(odd);
                out.put(&[7; 9][..odd]);
                out.values::<u32>(&[]);
                out.values(&[0x0403_0201u32, 5]);
                out.flag(true);
                out.values(&[0x0605u16]);
            })
            .unwrap();
            let first = (13 + odd).next_multiple_of(ALIGN);
            let second = (first + 9).next_multiple_of(ALIGN);
            assert_eq!(block[first..first + 9], [1, 2, 3, 4, 5, 0, 0, 0, 1]);
            assert_eq!((&block[second..], block.capacity()), (&[5, 6][..], block.len()));
        }
    }

    /// A name is in the block once, whoever has it, and its number stands wherever it comes again: also where another name of
    /// the same length lies between, and where names have no letters.
    #[test]
    fn a_name_lies_in_the_block_once() {
        let b = Budget::endless();
        let mut names: [Name; 7] = [&b"wall"[..], b"", b"wall", b"Wall", b"", b"wall", b"Wall"].map(|n| n.to_vec().into_boxed_slice());
        let block = block(true, Tally::default(), &b, |out| names.iter_mut().for_each(|n| out.name(n))).unwrap();
        let (wall, upper) = ([4, 0, 0, 0, b'w', b'a', b'l', b'l'], [4, 0, 0, 0, b'W', b'a', b'l', b'l']);
        let (none, first, second) = ([0; 4], [0, 0, 0, 0x80], [1, 0, 0, 0x80]);
        assert_eq!(block[9..], [&wall[..], &none, &first, &upper, &none, &first, &second].concat());
        assert_eq!(block.capacity(), block.len());
    }
}
