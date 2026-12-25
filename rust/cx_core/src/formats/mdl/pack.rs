//! A parsed model as one block of bytes: every field in a fixed order, little-endian, a list behind its length. The
//! block is sized before it is written and the model let go of list by list, so a large one is not in memory twice for
//! long. The values of a list start at a multiple of [`ALIGN`], so a reader can lend them out where they lie. The reader on
//! the C# side (`MdlBlock.cs`) reads the same order.

use super::list::List;
use super::plain::{self, Plain};
use super::tangents::Tangents;
use super::{
    Anim, AnimMesh, Budget, Dangly, Emitter, Light, Mesh, Model, Node, Raw, Reference, Skin, Stop, Tally, Track,
};
use alloc::boxed::Box;
use alloc::vec::Vec;
use core::fmt::{self, Write};

/// Where the values of a list start, counted from the start of the block: enough for every number a list is made of.
pub const ALIGN: usize = 4;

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

    fn bytes(&mut self, v: &[u8]) {
        self.len(v.len());
        self.put(v);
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
        self.bytes(&m.stated_name);
        self.bytes(&m.super_name);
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
        self.bytes(&n.name);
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
            o.bytes(&r.model);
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
        self.list(&mut m.indices);
        self.list(&mut m.faces);
        m.textures.iter().for_each(|t| self.bytes(t));
        self.bytes(&m.material);
        self.bytes(&m.render_hint);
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
        self.each(&mut s.bone_names, |o, n| o.bytes(n));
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
        self.each(&mut l.flare_textures, |o, n| o.bytes(n));
        self.list(&mut l.flare_sizes);
        self.list(&mut l.flare_positions);
        self.list(&mut l.flare_colors);
    }

    fn emitter(&mut self, e: &mut Emitter) {
        [&e.update, &e.render, &e.blend, &e.texture, &e.chunk].iter().for_each(|n| self.bytes(n));
        self.item(&[e.xgrid, e.ygrid, e.spawn_type, e.render_order]);
        self.item(&e.flags);
        self.item(&[e.dead_space, e.blast_radius, e.blast_length]);
        self.flag(e.two_sided);
        self.flag(e.looping);
    }

    fn anim(&mut self, a: &mut Anim) {
        self.bytes(&a.name);
        self.item(&a.length);
        self.item(&a.trans_time);
        self.bytes(&a.root);
        self.item(&a.raw_node_count);
        self.each(&mut a.events, |o, e| {
            o.item(&e.time);
            o.bytes(&e.name);
        });
        self.each(&mut a.nodes, |o, n| {
            o.bytes(&n.name);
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
    let mut out = Out { to: Vec::new(), size: 0, counting: true, stop: None, floats: List::default(), b };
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
                out.bytes(&[7; 9][..odd]);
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
}
