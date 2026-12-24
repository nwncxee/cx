//! The compiled reader. Which offsets hold, how the node tree hangs together and which tracks fit is decided by the
//! proved walkers of [`crate::formats::mdl_binary`]; here their plans become a model.

use super::list::List;
use super::table::{hash, Table};
use super::{binary_payload, lex, plain, Anim, AnimNode, Budget, Event, Kind, Model, Name, Node, Stop, Track, Vec3};
use crate::alloy::assets::mdl_track_fits;
use crate::formats::mdl_binary::{
    parse_mdl_wrapper, validate_anim, validate_controllers, walk_node_tree, MdlControllerPlan, MdlNodePlan, SeenOffsets,
    EVENT_BYTES, M_WRAPPER, WRAP_BAD_GEOM, WRAP_BAD_ROOT, WRAP_BAD_SIZE,
};
use alloc::vec::Vec;

// Where the file states what, from the start of the model block, of an animation (which begins like one) or a node.
const NAME: usize = 0x08;
const NODE_COUNT: usize = 0x4c;
const CLASSIFICATION: usize = 0x72;
const FOG: usize = 0x73;
const BMIN: usize = 0x88;
const BMAX: usize = 0x94;
const RADIUS: usize = 0xa0;
const ANIM_SCALE: usize = 0xa4;
const SUPER: usize = 0xa8;
const ANIM_LENGTH: usize = 0x70;
const ANIM_TRANS_TIME: usize = 0x74;
const ANIM_ROOT: usize = 0x78;
const NODE_INHERIT_COLOR: usize = 0x18;
const NODE_PART_NUMBER: usize = 0x1c;
const NODE_NAME: usize = 0x20;

/// Nodes all the trees of one file may hold together.
const MAX_SEEN: usize = 131_072;

/// Steps to look an animation up by its offset and read its header, which lies anywhere in the file.
const ANIM_STEPS: u64 = 32;

/// The file's blocks and what is left of the budgets its model and animations share.
pub(super) struct File<'a> {
    pub model: &'a [u8],
    pub raw: &'a [u8],
    pub b: &'a Budget,
    cycles: i32,
    pub clamped: i32,
    floats_left: usize,
    /// Track records left to read. Nodes may all point at one array of them.
    records_left: usize,
    events_left: usize,
    seen: SeenOffsets,
    /// The room of the last node's controller plans.
    plans: Vec<MdlControllerPlan>,
    floats: List<f32>,
}

pub(super) fn read(data: &[u8], b: &Budget) -> Result<Model, Stop> {
    let w = parse_mdl_wrapper(data);
    let refused = |why| Err(Stop::Refused(why));
    match w.err {
        WRAP_BAD_SIZE => {
            return refused(alloc::format!("wrapper claims {}+{} of {}", w.model_size, w.raw_size, data.len() - M_WRAPPER));
        }
        WRAP_BAD_GEOM => return refused(alloc::format!("geometry type {} is not a model", w.geom_type)),
        WRAP_BAD_ROOT => return refused(alloc::format!("root node offset {} outside the model block", w.root_off)),
        _ => {}
    }
    let body = data.get(M_WRAPPER..).unwrap_or_default();
    let (model, raw) = body.split_at_checked(w.model_size.max(0) as usize).unwrap_or_default();
    let mut f = File {
        model,
        raw: raw.get(..w.raw_size.max(0) as usize).unwrap_or_default(),
        b,
        cycles: 0,
        clamped: w.clamped,
        floats_left: model.len().max(4096),
        records_left: (model.len() / 3).max(4096),
        events_left: (model.len() / EVENT_BYTES).max(1024),
        seen: SeenOffsets::new(MAX_SEEN),
        plans: Vec::new(),
        floats: List::default(),
    };
    let super_name = resref(model, SUPER, 64, b)?;
    let mut m = Model {
        stated_name: text(model, NAME, 64, b)?,
        super_name: if lex::is_null(&super_name) { Name::default() } else { super_name },
        classification: byte(model, CLASSIFICATION),
        fog: byte(model, FOG) != 0,
        anim_scale: float(model, ANIM_SCALE),
        bmin: vec3(model, BMIN),
        bmax: vec3(model, BMAX),
        radius: float(model, RADIUS),
        node_id_next: int(model, NODE_COUNT),
        ..Model::default()
    };
    m.nodes = f
        .tree(w.root_off, File::node)?
        .map_err(|bad| Stop::Refused(alloc::format!("node offset {bad} outside the model block")))?;
    let (mut seen, mut read) = (Table::default(), List::default());
    for i in 0..w.anim_count.max(0) as usize {
        b.steps(ANIM_STEPS)?;
        let at = int(model, w.anim_at.max(0) as usize + i * 4);
        let hash = hash([at as u32].into_iter());
        match seen.find(hash, b, |n| Ok(read.get(n) == Some(&at)))? {
            Ok(_) => f.cycles = f.cycles.wrapping_add(1),
            Err(seat) => {
                seen.add(hash, seat, b)?;
                read.push(at, b)?;
                let anim = f.anim(at)?;
                m.anims.push(anim, b)?;
            }
        }
    }
    m.floats = f.floats;
    m.refusals = f.cycles.wrapping_add(f.clamped);
    if m.refusals != 0 {
        m.refusal_note = alloc::format!(
            "{} cyclic/out-of-range node link(s), {} count(s) the file cannot supply",
            f.cycles, f.clamped
        );
    }
    Ok(m)
}

impl File<'_> {
    fn anim(&mut self, at: i32) -> Result<Anim, Stop> {
        let plan = validate_anim(self.model, at);
        self.clamped = self.clamped.wrapping_add(plan.clamped);
        if plan.ok == 0 {
            return Ok(Anim::default());
        }
        let (s, at, b) = (self.model, at.max(0) as usize, self.b);
        let mut a = Anim {
            name: resref(s, at + NAME, 64, b)?,
            length: float(s, at + ANIM_LENGTH),
            trans_time: float(s, at + ANIM_TRANS_TIME),
            root: text(s, at + ANIM_ROOT, 64, b)?,
            raw_node_count: int(s, at + NODE_COUNT),
            ..Anim::default()
        };
        let stated = plan.event_count.max(0) as usize;
        let take = stated.min(self.events_left);
        self.clamped += i32::from(take < stated);
        self.events_left -= take;
        a.events = List::room(take, b)?;
        for i in 0..take {
            let r = plan.event_off.max(0) as usize + i * EVENT_BYTES;
            a.events.push(Event { time: float(s, r), name: resref(s, r + 4, EVENT_BYTES - 4, b)? }, b)?;
        }
        if plan.root_at > 0 {
            match self.tree(plan.root_at, Self::anim_node)? {
                Err(_) => self.clamped += 1,
                Ok(nodes) => a.nodes = nodes,
            }
        }
        Ok(a)
    }

    /// What `make` makes of each node under `root`, in pre-order; or the offset in the tree that is none.
    fn tree<T>(
        &mut self,
        root: i32,
        make: impl Fn(&mut Self, usize, &MdlNodePlan, &[i32]) -> Result<T, Stop>,
    ) -> Result<Result<List<T>, i32>, Stop> {
        let walk = walk_node_tree(self.model, root, &mut self.seen, &mut self.cycles, &mut self.clamped, self.b)?;
        if walk.has_error {
            return Ok(Err(walk.bad_offset));
        }
        let mut nodes = List::room(walk.nodes.len(), self.b)?;
        for (i, p) in walk.nodes.iter().enumerate() {
            let kids = walk.children.get(p.child_start.max(0) as usize..).unwrap_or_default();
            let node = make(self, i, p, kids.get(..p.child_count.max(0) as usize).unwrap_or(kids))?;
            nodes.push(node, self.b)?;
        }
        Ok(Ok(nodes))
    }

    fn node(&mut self, i: usize, p: &MdlNodePlan, kids: &[i32]) -> Result<Node, Stop> {
        let (s, at, b) = (self.model, p.at.max(0) as usize, self.b);
        let mut n = Node {
            name: text(s, at + NODE_NAME, 32, b)?,
            kind: Kind::of_flags(p.node_type),
            parent: p.parent,
            part_number: int(s, at + NODE_PART_NUMBER),
            file_index: i as i32,
            content_flags: p.node_type,
            inherit_color: int(s, at + NODE_INHERIT_COLOR) != 0,
            children: List::of(kids.iter().copied(), b)?,
            tracks: self.tracks(at)?,
            ..Node::default()
        };
        binary_payload::read(self, at, p.payload_mask, &mut n)?;
        Ok(n)
    }

    /// The little an animation keeps of a node. Its payload is read all the same: what is wrong there is counted, and the
    /// budget it takes is the file's.
    fn anim_node(&mut self, i: usize, p: &MdlNodePlan, _: &[i32]) -> Result<AnimNode, Stop> {
        let (s, at, b) = (self.model, p.at.max(0) as usize, self.b);
        let mut n = AnimNode {
            name: text(s, at + NODE_NAME, 32, b)?,
            kind: Kind::of_flags(p.node_type),
            declared_index: i as i32,
            part_number: int(s, at + NODE_PART_NUMBER),
            parent: p.parent,
            tracks: self.tracks(at)?,
            anim_mesh: None,
        };
        if p.payload_mask != 0 {
            let mut whole = Node::default();
            binary_payload::read(self, at, p.payload_mask, &mut whole)?;
            n.anim_mesh = whole.anim_mesh;
        }
        Ok(n)
    }

    fn tracks(&mut self, at: usize) -> Result<List<Track>, Stop> {
        if self.records_left == 0 {
            self.clamped += 1;
            return Ok(List::default());
        }
        let plans = validate_controllers(self.model, at, &mut self.clamped, core::mem::take(&mut self.plans), self.b)?;
        let take = plans.len().min(self.records_left);
        self.clamped += i32::from(take < plans.len());
        self.records_left -= take;
        let mut tracks = List::room(take, self.b)?;
        for p in plans.iter().take(take) {
            let at = self.floats.len();
            let mut t = Track { id: p.ctl_type, columns: p.columns, bezier: p.bezier != 0, at, ..Track::default() };
            if p.has_data != 0 {
                let (keys, values) = (p.keys.max(0) as usize, p.keys.max(0) as usize * p.per.max(0) as usize);
                if let Some(left) = self.floats_left.checked_sub(keys + values) {
                    self.floats_left = left;
                    plain::append(&mut self.floats, self.model, p.time_byte_off.max(0) as usize, keys, self.b)?;
                    t.keys = self.floats.len() - t.at;
                    plain::append(&mut self.floats, self.model, p.val_byte_off.max(0) as usize, values, self.b)?;
                    t.values = self.floats.len() - t.at - t.keys;
                } else {
                    self.clamped += 1;
                }
            }
            if mdl_track_fits(t.id, t.columns, t.bezier, t.keys, t.values) {
                tracks.push(t, self.b)?;
            } else {
                self.floats.truncate(at);
                self.clamped += 1;
            }
        }
        self.plans = plans;
        Ok(tracks)
    }
}

// Reads at places a plan or a check has found inside the block; one past its end reads as zero.

fn word<const N: usize>(s: &[u8], at: usize) -> [u8; N] {
    s.get(at..).and_then(|r| r.first_chunk()).copied().unwrap_or([0; N])
}

pub(super) fn byte(s: &[u8], at: usize) -> u8 {
    s.get(at).copied().unwrap_or(0)
}

pub(super) fn half(s: &[u8], at: usize) -> u16 {
    u16::from_le_bytes(word(s, at))
}

pub(super) fn int(s: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(word(s, at))
}

pub(super) fn uint(s: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(word(s, at))
}

pub(super) fn float(s: &[u8], at: usize) -> f32 {
    f32::from_bits(uint(s, at))
}

pub(super) fn vec3(s: &[u8], at: usize) -> Vec3 {
    core::array::from_fn(|i| float(s, at + i * 4))
}

/// A field of `len` letters up to its first NUL.
pub(super) fn letters(s: &[u8], at: usize, len: usize) -> &[u8] {
    let field = s.get(at..).unwrap_or_default();
    let field = field.get(..len).unwrap_or(field);
    field.split(|c| *c == 0).next().unwrap_or_default()
}

/// A name with its case kept, as nodes are stored.
fn text(s: &[u8], at: usize, len: usize, b: &Budget) -> Result<Name, Stop> {
    lex::verbatim(letters(s, at, len), b)
}

/// A name in lower case, as resources are.
pub(super) fn resref(s: &[u8], at: usize, len: usize, b: &Budget) -> Result<Name, Stop> {
    lex::lower(letters(s, at, len), b)
}
