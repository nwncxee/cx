//! What closes a text model's trees: who is whose parent, an animation cut down to its root, and the nodes put in the
//! order a compiled file stores them.

use super::ascii::{Parent, Reader};
use super::list::List;
use super::table::{hash, Table};
use super::{lex, post, Anim, AnimNode, Budget, Kind, Name, Node, Note, Skin, Stop, Why};
use crate::alloy::assets::{mdl_prune_to_anim_root, mdl_reorder_children};
use crate::formats::mdl_binary::MAX_DEPTH;

/// Names compared without case, numbered as they come.
#[derive(Default)]
pub(super) struct Names {
    table: Table,
    /// Each number's name, as it is compared.
    folded: List<Name>,
}

impl Names {
    /// The number of `name`, or the hash and the seat a new one gets.
    fn look(&self, name: &[u8], b: &Budget) -> Result<Result<usize, (u32, usize)>, Stop> {
        let folded = || name.iter().map(|c| lex::upper(*c));
        let long = name.len() as u64;
        b.steps(long)?;
        let hash = hash(folded().map(u32::from));
        let found = self.table.find(hash, b, |n| {
            b.steps(long)?;
            Ok(self.folded.get(n).is_some_and(|f| f.iter().copied().eq(folded())))
        })?;
        Ok(found.map_err(|seat| (hash, seat)))
    }

    /// The number of `name`, and whether it is new.
    pub fn add(&mut self, name: &[u8], b: &Budget) -> Result<(usize, bool), Stop> {
        Ok(match self.look(name, b)? {
            Ok(n) => (n, false),
            Err((hash, seat)) => {
                self.folded.push(lex::fold(name, b)?, b)?;
                (self.table.add(hash, seat, b)?, true)
            }
        })
    }

    pub fn find(&self, name: &[u8], b: &Budget) -> Result<Option<usize>, Stop> {
        Ok(self.look(name, b)?.ok())
    }
}

type Kids = List<List<i32>>;

/// Steps to go from one node of the tree to another, which lies anywhere among them.
const VISIT: u64 = 8;

/// Where a node hangs. Besides its parent it knows an ancestor further up, such that the way up to any depth takes few
/// steps: a file can chain its nodes tens of thousands deep.
#[derive(Clone, Copy)]
struct Place {
    up: usize,
    far: usize,
    depth: usize,
    top: usize,
}

/// The nodes read so far, each below the parent it found.
struct Tree(List<Place>);

impl Tree {
    fn at(&self, i: usize) -> Place {
        self.0.get(i).copied().unwrap_or(Place { up: i, far: i, depth: 0, top: i })
    }

    /// Hangs the next node below `parent`, or makes it a top.
    fn add(&mut self, parent: Option<usize>, b: &Budget) -> Result<(), Stop> {
        let me = self.0.len();
        let place = match parent {
            None => Place { up: me, far: me, depth: 0, top: me },
            Some(up) => {
                b.steps(VISIT)?;
                let p = self.at(up);
                let far = self.at(p.far);
                // two ways of one length become one of both, as when 1 is added to a number with its digits
                let even = p.depth - far.depth == far.depth - self.at(far.far).depth;
                Place { up, far: if even { far.far } else { up }, depth: p.depth + 1, top: p.top }
            }
        };
        self.0.push(place, b)
    }

    /// The node at `depth` on the way from `i` to its top.
    fn above(&self, mut i: usize, depth: usize, b: &Budget) -> Result<usize, Stop> {
        loop {
            let p = self.at(i);
            if p.depth <= depth {
                return Ok(i);
            }
            b.steps(VISIT)?;
            i = if self.at(p.far).depth < depth { p.up } else { p.far };
        }
    }

    /// Whether a walk down the tree that holds both comes to `x` before `y`: to a node before its children, and to these
    /// in the order of the file.
    fn before(&self, x: usize, y: usize, b: &Budget) -> Result<bool, Stop> {
        let (dx, dy) = (self.at(x).depth, self.at(y).depth);
        let (mut p, mut q) = (self.above(x, dy, b)?, self.above(y, dx, b)?);
        if p == q {
            // one is above the other
            return Ok(dx < dy);
        }
        loop {
            b.steps(VISIT)?;
            let (at, other) = (self.at(p), self.at(q));
            if at.up == other.up || at.depth == 0 {
                return Ok(p < q);
            }
            (p, q) = if at.far == other.far { (at.up, other.up) } else { (at.far, other.far) };
        }
    }
}

/// Who is whose parent, as the engine finds it while it reads: a node told `parent NULL` is the root from then on, and
/// a name is looked for from the root down, first child first, among the nodes read so far. While no name has come
/// twice and there is one root, that is the first node of the name. So a parent always comes before its children, and
/// no loop can form.
fn resolve<'n>(nodes: impl ExactSizeIterator<Item = (&'n Name, &'n Parent)>, b: &Budget) -> Result<List<i32>, Stop> {
    let n = nodes.len();
    let mut seen = Names::default();
    // the node of each name that is found, by the name's number
    let mut found = List::room(n, b)?;
    // false while that is the first one there is, wherever it hangs
    let mut below = false;
    let mut root = None;
    let mut of = List::room(n, b)?;
    let mut tree = Tree(List::room(n, b)?);
    for (i, (name, parent)) in nodes.enumerate() {
        let mut up = None;
        match parent {
            Parent::Unsaid => {}
            Parent::Null => {
                below |= root.is_some();
                root = Some(i);
            }
            Parent::Named(p) => {
                up = seen.find(p, b)?.and_then(|n| found.get(n)).copied();
                if below {
                    b.steps(VISIT)?;
                    up = up.filter(|u| Some(tree.at(*u).top) == root);
                }
            }
        }
        of.push(up.map_or(-1, |u| u as i32), b)?;
        tree.add(up, b)?;
        let (n, new) = seen.add(name, b)?;
        if new {
            found.push(i, b)?;
            continue;
        }
        below = true;
        // a node that hangs below no root now never will: a later root is a new node
        let Some(first) = found.get_mut(n).filter(|_| Some(tree.at(i).top) == root) else { continue };
        if tree.at(*first).top != tree.at(i).top || tree.before(i, *first, b)? {
            *first = i;
        }
    }
    Ok(of)
}

/// Each node's children, in the order of the file.
fn children(of: &List<i32>, b: &Budget) -> Result<Kids, Stop> {
    let mut kids: Kids = List::room(of.len(), b)?;
    for (i, up) in of.all(b)?.iter().enumerate() {
        kids.push(List::default(), b)?;
        if let Some(k) = usize::try_from(*up).ok().and_then(|u| kids.get_mut(u)) {
            k.push(i as i32, b)?;
        }
    }
    Ok(kids)
}

impl Reader<'_, '_, '_> {
    /// Moves the nodes read since `first_node` into the animation, which keeps of each its name, tracks and frames.
    pub(super) fn close_anim(&mut self, mut anim: Anim, first_node: usize) -> Result<(), Stop> {
        let b = self.b;
        anim.events = self.take_events();
        let mut nodes = self.file.split_off(first_node, b)?;
        let parents = self.parents.split_off(first_node, b)?;
        for n in nodes.all_mut(b)?.iter_mut().filter(|n| n.kind == Kind::AnimMesh) {
            post::anim_frames(n, self.ctx)?;
        }
        let names = List::of(nodes.all_mut(b)?.iter_mut().map(|n| core::mem::take(&mut n.name)), b)?;
        let of = resolve(names.all(b)?.iter().zip(parents.all(b)?), b)?;
        // the count is the one before the animation is cut down
        anim.raw_node_count = nodes.len() as i32;
        let cut = cut_to_root(&anim.root, &names, &of, b)?;
        anim.nodes = List::room(nodes.len(), b)?;
        for (i, ((n, name), parent)) in nodes.drain(b)?.zip(names.drain(b)?).zip(of.drain(b)?).enumerate() {
            let (keep, clear, parent) = match &cut {
                None => (true, false, parent),
                Some(c) => (
                    c.keep.get(i) != Some(&0),
                    c.clear.get(i).is_some_and(|c| *c != 0),
                    usize::try_from(parent).ok().and_then(|p| c.remap.get(p)).copied().unwrap_or(-1),
                ),
            };
            if keep {
                anim.nodes.push(AnimNode {
                    name,
                    kind: n.kind,
                    declared_index: i as i32,
                    part_number: i32::MIN,
                    parent,
                    tracks: if clear { List::default() } else { n.tracks },
                    anim_mesh: n.anim_mesh,
                }, b)?;
            }
        }
        self.model.anims.push(anim, b)
    }

    /// Resolves the parents and puts the nodes in pre-order.
    pub(super) fn finish(&mut self) -> Result<(), Stop> {
        let b = self.b;
        let mut file = core::mem::take(&mut self.file);
        self.model.node_id_next = self.counter;
        if file.is_empty() {
            return if self.walkmesh { Ok(()) } else { Err(Stop::Refused(Why::NoNodes)) };
        }
        let n = file.len();
        let of = resolve(file.all(b)?.iter().map(|n| &n.name).zip(self.parents.all(b)?), b)?;
        let mut kids = children(&of, b)?;

        // the engine sorts each node's children once the block closes, and a compiled file stores that order
        let is_mesh = List::of(file.all(b)?.iter().map(|n| u8::from(n.mesh.is_some())), b)?;
        let hint = List::of(file.all(b)?.iter().map(|n| n.mesh.as_ref().map_or(0, |m| m.transparency_hint)), b)?;
        let (is_mesh, hint) = (is_mesh.all(b)?, hint.all(b)?);
        for k in kids.all_mut(b)?.iter_mut().filter(|k| k.len() > 1) {
            mdl_reorder_children(k.all_mut(b)?, is_mesh, hint, b)?;
        }

        let mut walk = Walk { kids: &kids, order: List::room(n, b)?, seat: List::filled(n, -1, b)?, work: List::default() };
        walk.from(self.root.unwrap_or(0), b)?;
        for (i, parent) in of.all(b)?.iter().enumerate() {
            if *parent < 0 && walk.seat.get(i) == Some(&-1) {
                self.orphans += 1;
                walk.from(i, b)?;
            }
        }
        let Walk { order, seat, .. } = walk;
        // what is still not reached lies too deep
        self.clamped += (n - order.len()) as i32;

        let new_seat = |old: i32| usize::try_from(old).ok().and_then(|o| seat.get(o)).copied().unwrap_or(-1);
        self.model.nodes = List::room(order.len(), b)?;
        for at in order.drain(b)? {
            // each once, for no node has two seats
            let Some(mut node) = file.get_mut(at).map(core::mem::take) else { continue };
            node.parent = of.get(at).map_or(-1, |p| new_seat(*p));
            let reached = |k: &&i32| new_seat(**k) >= 0;
            if let Some(below) = kids.get(at).filter(|k| !k.is_empty()) {
                node.children = List::room(below.len(), b)?;
                for k in below.all(b)?.iter().filter(reached) {
                    node.children.push(new_seat(*k), b)?;
                }
            }
            self.model.nodes.push(node, b)?;
        }
        self.model.refusals = self.clamped.wrapping_add(self.orphans);
        if self.model.refusals != 0 {
            self.model.refusal_note = Note::Text { clamped: self.clamped, orphans: self.orphans };
        }
        self.find_bones()
    }

    /// Turns the bones the `weights` blocks named into nodes of this file, -1 for one it does not have: a piece worn on
    /// a skeleton names bones no node of its own file carries.
    fn find_bones(&mut self) -> Result<(), Stop> {
        let b = self.b;
        let named = |n: &Node| n.skin.as_ref().is_some_and(|s| s.named);
        if !self.model.nodes.all(b)?.iter().any(named) {
            return Ok(());
        }
        let mut seen = Names::default();
        let mut first = List::default();
        for (i, n) in self.model.nodes.all(b)?.iter().enumerate() {
            if seen.add(&n.name, b)?.1 {
                first.push(i as i32, b)?;
            }
        }
        for s in self.model.nodes.all_mut(b)?.iter_mut().filter_map(|n| n.skin.as_deref_mut()).filter(|s| s.named) {
            let Skin { bone_nodes, bone_names, .. } = s;
            *bone_nodes = List::room(bone_names.len(), b)?;
            for bone in bone_names.all(b)? {
                bone_nodes.push(seen.find(bone, b)?.and_then(|s| first.get(s)).copied().unwrap_or(-1), b)?;
            }
        }
        Ok(())
    }
}

/// Which of an animation's nodes stay when it is cut down to the tree under its root.
struct Cut {
    keep: List<u8>,
    /// The ancestors of the root stay in their place and lose their tracks.
    clear: List<u8>,
    remap: List<i32>,
}

/// None where the animation stays whole: no root is stated, or no node has exactly its name.
fn cut_to_root(root: &[u8], names: &List<Name>, parents: &List<i32>, b: &Budget) -> Result<Option<Cut>, Stop> {
    if root.is_empty() || lex::is_null(root) {
        return Ok(None);
    }
    let Some(r) = names.all(b)?.iter().position(|n| **n == *root) else { return Ok(None) };
    let n = parents.len();
    let mut cut = Cut { keep: List::zeroed(n, b)?, clear: List::zeroed(n, b)?, remap: List::zeroed(n, b)? };
    let Cut { keep, clear, remap } = &mut cut;
    mdl_prune_to_anim_root(parents.all(b)?, r as i32, keep.all_mut(b)?, clear.all_mut(b)?, remap.all_mut(b)?);
    Ok(Some(cut))
}

/// A walk down the tree that needs no stack of its own: a file can chain parents tens of thousands deep. Nothing below
/// [`MAX_DEPTH`] is taken, so whatever walks the tree later stays shallow.
struct Walk<'k> {
    kids: &'k Kids,
    order: List<usize>,
    /// Each node's place in `order`, -1 before it has one.
    seat: List<i32>,
    work: List<(usize, usize)>,
}

impl Walk<'_> {
    fn from(&mut self, top: usize, b: &Budget) -> Result<(), Stop> {
        self.work.push((top, 0), b)?;
        while let Some((at, depth)) = self.work.pop() {
            let Some(seat) = self.seat.get_mut(at).filter(|s| **s < 0) else { continue };
            *seat = self.order.len() as i32;
            self.order.push(at, b)?;
            if let Some(below) = self.kids.get(at).filter(|_| depth < MAX_DEPTH) {
                self.work.extend(below.all(b)?.iter().rev().map(|k| (*k as usize, depth + 1)), b)?;
            }
        }
        Ok(())
    }
}
