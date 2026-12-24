//! What closes a text model's trees: who is whose parent, an animation cut down to its root, and the nodes put in the
//! order a compiled file stores them.

use super::ascii::{Parent, Reader};
use super::list::List;
use super::table::{hash, Table};
use super::{lex, post, Anim, AnimNode, Budget, Kind, Name, Node, Skin, Stop};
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

/// Steps to go to a node of the tree, which lies anywhere among them, and to leave it again.
const VISIT: u64 = 8;

type Kids = List<List<i32>>;

/// Who is whose parent, as the engine finds it while it reads: a node told `parent NULL` is the root from then on, and
/// a name is looked for from the root down, first child first, among the nodes read so far. While no name has come
/// twice and there is one root, that is the first node of the name. So a parent always comes before its children, and
/// no loop can form.
fn resolve(names: &List<Name>, parents: &List<Parent>, b: &Budget) -> Result<(List<i32>, Kids), Stop> {
    let mut seen = Names::default();
    let mut id = List::room(names.len(), b)?;
    // the first node of each name, by the name's number, while it is the answer
    let mut first = List::room(names.len(), b)?;
    let mut search = false;
    let mut root = None;
    let mut of = List::room(names.len(), b)?;
    let mut kids: Kids = List::room(names.len(), b)?;
    let mut stack = List::default();
    for (i, (name, parent)) in names.all(b)?.iter().zip(parents.all(b)?).enumerate() {
        let mut found = -1;
        match parent {
            Parent::Unsaid => {}
            Parent::Null => {
                search |= root.is_some();
                root = Some(i as i32);
            }
            Parent::Named(p) => {
                let wanted = seen.find(p, b)?;
                if !search {
                    found = wanted.and_then(|w| first.get(w)).copied().unwrap_or(-1);
                } else if let (Some(w), Some(r)) = (wanted, root) {
                    found = first_below(r, w, &id, &kids, &mut stack, b)?;
                }
            }
        }
        of.push(found, b)?;
        kids.push(List::default(), b)?;
        if let Some(k) = usize::try_from(found).ok().and_then(|f| kids.get_mut(f)) {
            k.push(i as i32, b)?;
        }
        let (n, new) = seen.add(name, b)?;
        id.push(n, b)?;
        if new {
            first.push(i as i32, b)?;
        }
        search |= !new;
    }
    Ok((of, kids))
}

/// The first node of the name `wanted` at `root` or below it. No child is looked at before the walk is at it: a node may
/// have tens of thousands.
fn first_below(
    root: i32,
    wanted: usize,
    names: &List<usize>,
    kids: &Kids,
    stack: &mut List<(usize, usize)>,
    b: &Budget,
) -> Result<i32, Stop> {
    let mut at = root;
    stack.truncate(0);
    loop {
        b.steps(VISIT)?;
        if names.get(at as usize) == Some(&wanted) {
            return Ok(at);
        }
        stack.push((at as usize, 0), b)?;
        at = loop {
            let Some((parent, next)) = stack.last_mut() else { return Ok(-1) };
            if let Some(kid) = kids.get(*parent).and_then(|k| k.get(*next)) {
                *next += 1;
                break *kid;
            }
            stack.pop();
        };
    }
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
        let (of, _) = resolve(&names, &parents, b)?;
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
            return if self.walkmesh { Ok(()) } else { Err(Stop::Refused("no nodes".into())) };
        }
        let n = file.len();
        let names = List::of(file.all_mut(b)?.iter_mut().map(|n| core::mem::take(&mut n.name)), b)?;
        let (of, mut kids) = resolve(&names, &self.parents, b)?;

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

        let mut taken: List<(Option<Node>, Name)> = List::of(file.drain(b)?.map(Some).zip(names.drain(b)?), b)?;
        let new_seat = |old: i32| usize::try_from(old).ok().and_then(|o| seat.get(o)).copied().unwrap_or(-1);
        self.model.nodes = List::room(order.len(), b)?;
        for at in order.drain(b)? {
            let Some((Some(mut node), name)) = taken.get_mut(at).map(core::mem::take) else { continue };
            node.name = name;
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
            self.model.refusal_note = alloc::format!(
                "{} count(s)/depth(s) the file cannot supply, {} node(s) with an unresolvable parent",
                self.clamped, self.orphans
            );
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
