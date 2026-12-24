//! A parsed model as one block of bytes: every field in a fixed order, little-endian, a list behind its length. The
//! model is let go of list by list as it is written, so a large one is not in memory twice for long. The reader on the C#
//! side (`MdlBlock.cs`) reads the same order.

use super::plain::{self, Plain};
use super::tangents::Tangents;
use super::{
    Anim, AnimMesh, Dangly, Emitter, Light, Mesh, Model, Node, Raw, Reference, Skin, Stop, Tally, Track,
};
use alloc::boxed::Box;
use alloc::vec::Vec;

/// The block as it grows.
#[derive(Default)]
struct Out {
    to: Vec<u8>,
    /// There was no memory for all of it.
    short: bool,
    /// The floats of the model's tracks.
    floats: Vec<f32>,
}

impl Out {
    #[inline]
    fn put(&mut self, bytes: &[u8]) {
        if self.to.capacity() - self.to.len() < bytes.len() && self.to.try_reserve(bytes.len()).is_err() {
            self.short = true;
            return;
        }
        self.to.extend_from_slice(bytes);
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

    /// A list, which is gone once it is written.
    fn list<T: Plain>(&mut self, v: &mut Vec<T>) {
        self.len(v.len());
        self.put(plain::bytes(v));
        *v = Vec::new();
    }

    fn each<T>(&mut self, v: &mut Vec<T>, mut one: impl FnMut(&mut Self, &mut T)) {
        self.len(v.len());
        v.iter_mut().for_each(|x| one(self, x));
        *v = Vec::new();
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
        self.bytes(m.refusal_note.as_bytes());
        self.each(&mut m.nodes, Self::node);
        self.each(&mut m.anims, Self::anim);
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
        for part in [t.times(&floats), t.values(&floats)] {
            self.len(part.len());
            self.put(plain::bytes(part));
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

/// Whether there is an answer, the two counters, then what `write` writes. `about` is a guess at the size.
fn block(answered: bool, tally: Tally, about: usize, write: impl FnOnce(&mut Out)) -> Result<Vec<u8>, Stop> {
    let mut out = Out { to: super::room(about)?, ..Out::default() };
    out.flag(answered);
    out.item(&[tally.out_of_range, tally.hint_misses]);
    write(&mut out);
    if out.short { Err(Stop::NoRoom) } else { Ok(out.to) }
}

fn refusal(stop: &Stop, tally: Tally) -> Vec<u8> {
    block(false, tally, 0, |out| out.bytes(stop.words().as_bytes())).unwrap_or_default()
}

/// One parse's answer as a block: the counters, then the model or the words of the refusal. `file_bytes` is the file's
/// size, which a compiled model's block comes near.
pub fn pack(answer: Result<Model, Stop>, tally: Tally, file_bytes: usize) -> Vec<u8> {
    let block = answer.and_then(|mut m| block(true, tally, file_bytes, |out| out.model(&mut m)));
    block.unwrap_or_else(|stop| refusal(&stop, tally))
}

/// A tangent pass's answer as a block: the counters, then the three lists, empty for a mesh that takes no tangents, or
/// the words of a refusal.
pub fn pack_tangents(answer: Result<Option<Tangents>, Stop>, tally: Tally) -> Vec<u8> {
    let block = answer.map(Option::unwrap_or_default).and_then(|mut t| {
        block(true, tally, 0, |out| {
            out.list(&mut t.tangents);
            out.list(&mut t.copies);
            out.list(&mut t.moved);
        })
    });
    block.unwrap_or_else(|stop| refusal(&stop, tally))
}
