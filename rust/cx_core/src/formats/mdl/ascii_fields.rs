//! The fields of a text model's nodes, handed down the class chain the engine hands them down: what the kind knows,
//! then what every mesh knows, then what every node knows.

use super::ascii::{Parent, Reader};
use super::lex::{self, first, is, skip, starts, Scan};
use super::list::List;
use super::{ctl, AabbNode, AnimMesh, Budget, Dangly, Emitter, Kind, Light, Mesh, Node, Raw, Reference, Skin, Stop};
use crate::alloy::assets::{mdl_classify_render_hint, mdl_derive_aabb_plane};
use alloc::boxed::Box;

/// A balanced tree over 65,536 faces is 17 deep, and no engine mesh holds more.
const MAX_AABB_DEPTH: usize = 128;
const MAX_AABB_NODES: usize = 1 << 18;

const LIGHT_TRACKS: [(&str, i32); 5] =
    [("color", 76), ("radius", 88), ("shadowradius", 96), ("verticaldisplacement", 100), ("multiplier", 140)];

const EMITTER_TRACKS: [(&str, i32); 39] = [
    ("blurlength", 204), ("detonate", 228), ("velocity", 192), ("randvel", 164), ("birthrate", 88),
    ("colorstart", 108), ("colormid", 452), ("colorend", 96), ("percentstart", 464), ("percentmid", 465),
    ("percentend", 466), ("alphastart", 84), ("alphamid", 448), ("alphaend", 80), ("sizestart", 168),
    ("sizemid", 468), ("sizeend", 172), ("sizestart_y", 176), ("sizemid_y", 472), ("sizeend_y", 180),
    ("framestart", 136), ("frameend", 132), ("lifeexp", 144), ("mass", 148), ("spread", 184),
    ("particlerot", 160), ("lightningscale", 216), ("fps", 128), ("xsize", 196), ("ysize", 200),
    ("bounce_co", 92), ("lightningdelay", 208), ("lightningradius", 212), ("p2p_bezier2", 152),
    ("p2p_bezier3", 156), ("combinetime", 120), ("drag", 124), ("grav", 140), ("threshold", 188),
];

const MESH_TRACKS: [(&str, i32); 2] = [("selfillumcolor", 100), ("alpha", 128)];
const NODE_TRACKS: [(&str, i32); 3] =
    [("position", ctl::POSITION), ("orientation", ctl::ORIENTATION), ("scale", ctl::SCALE)];

/// The emitter flags that are on for `true` or `1`. A line that says no leaves a flag already on.
const EMITTER_FLAGS: [(&str, u32); 10] = [
    ("p2p", 0x001), ("affectedbywind", 0x004), ("m_istinted", 0x008), ("bounce", 0x010), ("random", 0x020),
    ("inherit", 0x040), ("inheritvel", 0x080), ("inherit_local", 0x100), ("splat", 0x200), ("inherit_part", 0x400),
];

impl Node {
    /// What a node of its kind holds before any field, as the engine's constructors leave it. The boxes `spare` has are
    /// used again.
    pub(super) fn payload(&mut self, spare: &mut Node, b: &Budget) -> Result<(), Stop> {
        fn new<T>(spare: Option<Box<T>>, x: T, b: &Budget) -> Result<Option<Box<T>>, Stop> {
            Ok(Some(match spare {
                Some(mut again) => {
                    *again = x;
                    again
                }
                None => b.boxed(x)?,
            }))
        }
        if self.kind.is_mesh() {
            // a walkmesh is only ever drawn as a debug view
            let walk_mesh = self.kind == Kind::Aabb;
            let mut again = spare.mesh.take();
            let raw = new(again.as_mut().and_then(|m| m.raw.take()), Raw::default(), b)?;
            self.mesh = new(again, Mesh {
                raw,
                shininess: 1.0,
                render: !walk_mesh,
                shadow: !walk_mesh,
                walk_mesh,
                ..Mesh::default()
            }, b)?;
        }
        match self.kind {
            Kind::Skin => self.skin = new(spare.skin.take(), Skin::default(), b)?,
            Kind::Dangly => self.dangly = new(spare.dangly.take(), Dangly::default(), b)?,
            Kind::AnimMesh => self.anim_mesh = new(None, AnimMesh::default(), b)?,
            Kind::Aabb => self.aabb = Some(List::default()),
            Kind::Light => self.light = new(spare.light.take(), Light::default(), b)?,
            Kind::Emitter => self.emitter = new(spare.emitter.take(), Emitter::default(), b)?,
            Kind::Reference => self.reference = new(spare.reference.take(), Reference::default(), b)?,
            Kind::Dummy | Kind::Camera | Kind::TriMesh | Kind::Trigger => {}
        }
        Ok(())
    }

    /// Takes the boxes `done` has, for the next node.
    pub(super) fn keep_payload(&mut self, done: Node) {
        fn keep<T>(to: &mut Option<Box<T>>, from: Option<Box<T>>) {
            if from.is_some() {
                *to = from;
            }
        }
        keep(&mut self.mesh, done.mesh);
        keep(&mut self.skin, done.skin);
        keep(&mut self.dangly, done.dangly);
        keep(&mut self.light, done.light);
        keep(&mut self.emitter, done.emitter);
        keep(&mut self.reference, done.reference);
    }
}

/// One line of a node: its first word and what follows it.
#[derive(Clone, Copy)]
struct Field<'l> {
    word: &'l [u8],
    args: &'l [u8],
}

impl Reader<'_, '_, '_> {
    pub(super) fn node_field(&mut self, n: &mut Node, me: usize, parent: &mut Parent, line: &[u8]) -> Result<(), Stop> {
        let word = first(line);
        let f = Field { word, args: lex::from(line, word.len()) };
        let known = if let Some(s) = n.skin.as_deref_mut() {
            self.skin_field(s, f)?
        } else if let Some(d) = n.dangly.as_deref_mut() {
            self.dangly_field(d, f)?
        } else if let Some(a) = n.anim_mesh.as_deref_mut() {
            self.anim_mesh_field(a, f)?
        } else if let Some(tree) = n.aabb.as_mut() {
            self.aabb_field(tree, f)?
        } else if let Some(l) = n.light.as_deref_mut() {
            self.light_field(l, f)?
        } else if let Some(e) = n.emitter.as_deref_mut() {
            self.emitter_field(e, f)?
        } else if let Some(r) = n.reference.as_deref_mut() {
            reference_field(r, f, self.b)?
        } else {
            false
        };
        if known {
            return Ok(());
        }
        if let Some(m) = n.mesh.as_deref_mut()
            && self.mesh_field(m, f)?
        {
            return Ok(());
        }
        if self.track(&NODE_TRACKS, f)? {
        } else if is(f.word, "inheritcolor") {
            n.inherit_color = lex::flag(f.args, n.inherit_color);
        } else if starts(line, "parent") {
            let name = Scan::new(lex::from(line, 6)).word();
            *parent = if lex::is_null(name) {
                self.root = Some(me);
                Parent::Null
            } else if name.is_empty() {
                Parent::Unsaid
            } else {
                Parent::Named(lex::lower(name, self.b)?)
            };
        }
        Ok(())
    }

    /// A controller's line, if the word is one of `known` in any of its three spellings: plain, `key`, `bezierkey`.
    fn track(&mut self, known: &[(&str, i32)], f: Field) -> Result<bool, Stop> {
        for (key, id) in known {
            let Some((_, form)) = f.word.split_at_checked(key.len()).filter(|(n, _)| is(n, key)) else { continue };
            if form.is_empty() {
                self.single(*id, f.args)?;
            } else if is(form, "key") {
                self.keyed(*id, f.args, false)?;
            } else if is(form, "bezierkey") {
                self.keyed(*id, f.args, true)?;
            } else {
                continue;
            }
            return Ok(true);
        }
        Ok(false)
    }

    fn skin_field(&mut self, s: &mut Skin, Field { word: w, args }: Field) -> Result<bool, Stop> {
        if is(w, "weights") {
            self.weights(s, args)?;
        } else if is(w, "qbone_ref_inv") {
            s.bind_rotation = self.vec4s(args)?;
        } else if is(w, "tbone_ref_inv") {
            s.bind_translation = self.vec3s(args)?;
        } else if is(w, "boneconstantindices") {
            s.bone_nodes = self.ints(args)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn dangly_field(&mut self, d: &mut Dangly, Field { word: w, args }: Field) -> Result<bool, Stop> {
        if is(w, "displacement") {
            d.displacement = lex::float(args, d.displacement);
        } else if is(w, "period") {
            d.period = lex::float(args, d.period);
        } else if is(w, "tightness") {
            d.tightness = lex::float(args, d.tightness);
        } else if is(w, "constraints") {
            d.constraints = self.floats(args)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn anim_mesh_field(&mut self, a: &mut AnimMesh, Field { word: w, args }: Field) -> Result<bool, Stop> {
        if is(w, "sampleperiod") {
            a.sample_period = lex::float(args, a.sample_period);
        } else if is(w, "animverts") {
            a.positions = List::of([self.vec3s(args)?].into_iter(), self.b)?;
        } else if is(w, "animtverts") {
            a.uvs = List::of([self.vec2s(args)?].into_iter(), self.b)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn aabb_field(&mut self, tree: &mut List<AabbNode>, f: Field) -> Result<bool, Stop> {
        if !is(f.word, "aabb") {
            return Ok(false);
        }
        tree.truncate(0);
        self.aabb_line(f.args, tree, 0)?;
        Ok(true)
    }

    /// One node of the tree and, where its leaf index is -1, the two its next lines hold. Answers where it was put, or
    /// -1 past a bound: the engine follows such lines until its stack ends.
    fn aabb_line(&mut self, args: &[u8], tree: &mut List<AabbNode>, depth: usize) -> Result<i32, Stop> {
        let me = tree.len();
        if depth > MAX_AABB_DEPTH || me >= MAX_AABB_NODES {
            self.clamped += 1;
            return Ok(-1);
        }
        let mut sc = Scan::new(args);
        let (bmin, bmax) = (sc.vec3([0.0; 3]), sc.vec3([0.0; 3]));
        let [face, plane] = sc.ints();
        let stated = sc.matched >= 8;
        let mut n = AabbNode { bmin, bmax, left: -1, right: -1, face, plane: if stated { plane } else { 0 } };
        tree.push(n, self.b)?;
        if face == -1 {
            for side in [&mut n.left, &mut n.right] {
                if let Some(l) = self.array_line() {
                    *side = self.aabb_line(skip(l), tree, depth + 1)?;
                }
            }
            if !stated {
                // the engine takes the axis along which the children's centres lie furthest apart
                let child = |i: i32| usize::try_from(i).ok().and_then(|i| tree.get(i)).copied().unwrap_or_default();
                let (a, b) = (child(n.left), child(n.right));
                n.plane = mdl_derive_aabb_plane(a.bmin, a.bmax, b.bmin, b.bmax);
            }
            if let Some(slot) = tree.get_mut(me) {
                *slot = n;
            }
        }
        Ok(me as i32)
    }

    fn mesh_field(&mut self, m: &mut Mesh, f: Field) -> Result<bool, Stop> {
        let Field { word: w, args } = f;
        if let Some(raw) = m.raw.as_deref_mut()
            && self.raw_field(raw, f)?
        {
            return Ok(true);
        }
        if is(w, "texture0") {
            m.textures[0] = lex::string(args, self.b)?;
        } else if is(w, "texture1") {
            m.textures[1] = lex::string(args, self.b)?;
        } else if is(w, "texture2") {
            m.textures[2] = lex::string(args, self.b)?;
        } else if is(w, "bitmap") {
            let name = lex::string(args, self.b)?;
            if !name.is_empty() {
                m.textures[0] = name;
            }
        } else if is(w, "diffuse") {
            m.diffuse = lex::vec3(args, m.diffuse);
        } else if is(w, "ambient") {
            m.ambient = lex::vec3(args, m.ambient);
        } else if is(w, "specular") {
            m.specular = lex::vec3(args, m.specular);
        } else if is(w, "shininess") {
            m.shininess = lex::float(args, m.shininess);
        } else if is(w, "shadow") {
            m.shadow = !m.walk_mesh && lex::flag(args, m.shadow);
        } else if is(w, "beaming") {
            m.beaming = lex::flag(args, m.beaming);
        } else if is(w, "render") {
            m.render = !m.walk_mesh && lex::flag(args, m.render);
        } else if is(w, "transparencyhint") {
            m.transparency_hint = lex::int(args, m.transparency_hint);
        } else if is(w, "renderhint") {
            let hint = Scan::new(args).word();
            m.render_hint = lex::lower(hint, self.b)?;
            m.render_hint_id = mdl_classify_render_hint(hint);
        } else if is(w, "rotatetexture") {
            m.rotate_texture = lex::yes(args, m.rotate_texture);
        } else if is(w, "tilefade") {
            m.tile_fade = lex::int(args, m.tile_fade);
        } else if is(w, "bmin") {
            m.bmin = lex::vec3(args, m.bmin);
        } else if is(w, "bmax") {
            m.bmax = lex::vec3(args, m.bmax);
        } else if is(w, "vertexindicescount") {
            m.group_counts = self.ints(args)?;
        } else if is(w, "leftoverfaces") {
            m.leftover_faces = self.uints(args)?;
        } else if is(w, "vertexindices") {
            m.groups = self.nested(args)?;
        } else if is(w, "materialname") {
            m.material = lex::string(args, self.b)?;
        } else {
            return self.track(&MESH_TRACKS, f);
        }
        Ok(true)
    }

    /// The arrays a mesh authors.
    fn raw_field(&mut self, raw: &mut Raw, Field { word: w, args }: Field) -> Result<bool, Stop> {
        if is(w, "verts") {
            raw.verts = self.vec3s(args)?;
        } else if is(w, "tverts") {
            raw.tverts[0] = self.vec3s(args)?;
        } else if is(w, "tverts1") {
            raw.tverts[1] = self.vec3s(args)?;
        } else if is(w, "tverts2") {
            raw.tverts[2] = self.vec3s(args)?;
        } else if is(w, "tverts3") {
            raw.tverts[3] = self.vec3s(args)?;
        } else if is(w, "colors") {
            raw.colors = self.vec3s(args)?;
        } else if is(w, "tangents") {
            raw.tangents = self.vec4s(args)?;
        } else if is(w, "normals") {
            raw.normals = self.vec3s(args)?;
        } else if is(w, "faces") {
            // the first block that holds a face stands
            let faces = self.faces(args)?;
            if raw.faces.is_empty() {
                raw.faces = faces;
            }
        } else if is(w, "texindices1") {
            raw.tex_indices[0] = self.vec3s(args)?;
        } else if is(w, "texindices2") {
            raw.tex_indices[1] = self.vec3s(args)?;
        } else if is(w, "texindices3") {
            raw.tex_indices[2] = self.vec3s(args)?;
        } else if is(w, "mirrorlist") {
            raw.mirror = self.ints(args)?;
        } else {
            return Ok(false);
        }
        Ok(true)
    }

    fn light_field(&mut self, l: &mut Light, f: Field) -> Result<bool, Stop> {
        let Field { word: w, args } = f;
        if is(w, "ambientonly") {
            l.ambient_only = lex::flag(args, l.ambient_only);
        } else if is(w, "shadow") {
            l.shadow = lex::flag(args, l.shadow);
        } else if is(w, "isdynamic") || is(w, "ndynamictype") {
            l.dynamic = lex::flag(args, l.dynamic);
        } else if is(w, "affectdynamic") {
            l.affect_dynamic = lex::flag(args, l.affect_dynamic);
        } else if is(w, "lightpriority") {
            l.priority = lex::int(args, l.priority);
        } else if is(w, "generateflare") {
            l.generate_flare = lex::flag(args, l.generate_flare);
        } else if is(w, "fadinglight") {
            l.fading = lex::flag(args, l.fading);
        } else if is(w, "flareradius") {
            l.flare_radius = lex::float(args, l.flare_radius);
        } else if is(w, "texturenames") {
            l.flare_textures = self.names(args)?;
        } else if is(w, "flaresizes") {
            l.flare_sizes = self.floats(args)?;
        } else if is(w, "flarepositions") {
            l.flare_positions = self.floats(args)?;
        } else if is(w, "flarecolorshifts") {
            l.flare_colors = self.vec3s(args)?;
        } else {
            return self.track(&LIGHT_TRACKS, f);
        }
        Ok(true)
    }

    fn emitter_field(&mut self, e: &mut Emitter, f: Field) -> Result<bool, Stop> {
        let Field { word: w, args } = f;
        if let Some((_, bit)) = EMITTER_FLAGS.iter().find(|(key, _)| is(w, key)) {
            if lex::yes(args, false) {
                e.flags |= bit;
            }
        } else if is(w, "p2p_sel") {
            if lex::int(args, 0) == 1 {
                e.flags |= 0x002;
            }
        } else if is(w, "renderorder") {
            e.render_order = i32::from(lex::int(args, e.render_order) as i16);
        } else if is(w, "spawntype") {
            e.spawn_type = lex::int(args, e.spawn_type);
        } else if is(w, "update") {
            e.update = lex::string(args, self.b)?;
        } else if is(w, "render") {
            e.render = lex::string(args, self.b)?;
        } else if is(w, "blend") {
            e.blend = lex::string(args, self.b)?;
        } else if is(w, "texture") {
            e.texture = lex::string(args, self.b)?;
        } else if is(w, "chunkname") {
            e.chunk = lex::string(args, self.b)?;
        } else if is(w, "xgrid") {
            e.xgrid = lex::int(args, e.xgrid);
        } else if is(w, "ygrid") {
            e.ygrid = lex::int(args, e.ygrid);
        } else if is(w, "loop") {
            e.looping = lex::flag(args, e.looping);
        } else if is(w, "deadspace") {
            e.dead_space = lex::float(args, e.dead_space);
        } else if is(w, "twosidedtex") {
            e.two_sided = lex::flag(args, e.two_sided);
        } else if is(w, "blastradius") {
            e.blast_radius = lex::float(args, e.blast_radius);
        } else if is(w, "blastlength") {
            e.blast_length = lex::float(args, e.blast_length);
        } else {
            return self.track(&EMITTER_TRACKS, f);
        }
        Ok(true)
    }
}

fn reference_field(r: &mut Reference, Field { word: w, args }: Field, b: &Budget) -> Result<bool, Stop> {
    if is(w, "refmodel") {
        r.model = lex::string(args, b)?;
    } else if is(w, "reattachable") {
        r.reattachable = lex::flag(args, false);
    } else {
        return Ok(false);
    }
    Ok(true)
}
