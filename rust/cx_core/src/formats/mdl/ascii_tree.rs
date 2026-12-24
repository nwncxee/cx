//! What closes a text model's trees: who is whose parent, an animation cut down to its root, and the nodes put in the
//! order a compiled file stores them.

use super::ascii::{Parent, Reader};
use super::{gather, lex, post, room, zeroed, Anim, AnimNode, Ctx, Kind, Name, Node, Skin, Stop};
use crate::alloy::assets::{mdl_prune_to_anim_root, mdl_reorder_children};
use crate::formats::mdl_binary::MAX_DEPTH;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// Names compared without case, numbered as they come.
#[derive(Default)]
pub(super) struct Names {
    seat: BTreeMap<Vec<u8>, usize>,
}

impl Names {
    /// The number of `name`, and whether it is new.
    pub fn add(&mut self, name: &[u8]) -> Result<(usize, bool), Stop> {
        let (key, next) = (lex::fold(name)?, self.seat.len());
        Ok(match self.seat.get(&key) {
            Some(at) => (*at, false),
            None => {
                self.seat.insert(key, next);
                (next, true)
            }
        })
    }

    pub fn find(&self, name: &[u8]) -> Result<Option<usize>, Stop> {
        Ok(self.seat.get(&lex::fold(name)?).copied())
    }
}

type Kids = Vec<Vec<i32>>;

/// Who is whose parent, as the engine finds it while it reads: a node told `parent NULL` is the root from then on, and
/// a name is looked for from the root down, first child first, among the nodes read so far. While no name has come
/// twice and there is one root, that is the first node of the name. So a parent always comes before its children, and
/// no loop can form.
fn resolve(names: &[Name], parents: &[Parent], ctx: &mut Ctx) -> Result<(Vec<i32>, Kids), Stop> {
    let mut seen = Names::default();
    let mut id = room(names.len())?;
    // the first node of each name, by the name's number, while it is the answer
    let mut first = room(names.len())?;
    let mut search = false;
    let mut root = None;
    let mut of = room(names.len())?;
    let mut kids: Kids = room(names.len())?;
    let mut stack = Vec::new();
    for (i, (name, parent)) in names.iter().zip(parents).enumerate() {
        let mut found = -1;
        match parent {
            Parent::Unsaid => {}
            Parent::Null => {
                search |= root.is_some();
                root = Some(i as i32);
            }
            Parent::Named(p) => {
                let wanted = seen.find(p)?;
                if !search {
                    found = wanted.and_then(|w| first.get(w)).copied().unwrap_or(-1);
                } else if let (Some(w), Some(r)) = (wanted, root) {
                    stack.clear();
                    super::push(&mut stack, r)?;
                    while let Some(at) = stack.pop() {
                        ctx.step(1)?;
                        if id.get(at as usize) == Some(&w) {
                            found = at;
                            break;
                        }
                        for k in kids.get(at as usize).into_iter().flatten().rev() {
                            super::push(&mut stack, *k)?;
                        }
                    }
                }
            }
        }
        of.push(found);
        kids.push(Vec::new());
        if let Some(k) = usize::try_from(found).ok().and_then(|f| kids.get_mut(f)) {
            super::push(k, i as i32)?;
        }
        let (n, new) = seen.add(name)?;
        id.push(n);
        if new {
            first.push(i as i32);
        }
        search |= !new;
    }
    Ok((of, kids))
}

impl Reader<'_, '_, '_> {
    /// Moves the nodes read since `first_node` into the animation, which keeps of each its name, tracks and frames.
    pub(super) fn close_anim(&mut self, mut anim: Anim, first_node: usize) -> Result<(), Stop> {
        anim.events = self.take_events();
        let mut nodes = self.file.split_off(first_node);
        let parents = self.parents.split_off(first_node);
        for n in nodes.iter_mut().filter(|n| n.kind == Kind::AnimMesh) {
            post::anim_frames(n, self.ctx)?;
        }
        let names = gather(nodes.iter_mut().map(|n| core::mem::take(&mut n.name)))?;
        let (of, _) = resolve(&names, &parents, self.ctx)?;
        // the count is the one before the animation is cut down
        anim.raw_node_count = nodes.len() as i32;
        let cut = cut_to_root(&anim.root, &names, &of)?;
        anim.nodes = room(nodes.len())?;
        for (i, ((n, name), parent)) in nodes.into_iter().zip(names).zip(of).enumerate() {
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
                    tracks: if clear { Vec::new() } else { n.tracks },
                    anim_mesh: n.anim_mesh,
                });
            }
        }
        super::push(&mut self.model.anims, anim)
    }

    /// Resolves the parents and puts the nodes in pre-order.
    pub(super) fn finish(&mut self) -> Result<(), Stop> {
        let mut file = core::mem::take(&mut self.file);
        self.model.node_id_next = self.counter;
        if file.is_empty() {
            return if self.walkmesh { Ok(()) } else { Err(Stop::Refused("no nodes".into())) };
        }
        let n = file.len();
        let names = gather(file.iter_mut().map(|n| core::mem::take(&mut n.name)))?;
        let (of, mut kids) = resolve(&names, &self.parents, self.ctx)?;

        // the engine sorts each node's children once the block closes, and a compiled file stores that order
        let is_mesh = gather(file.iter().map(|n| u8::from(n.mesh.is_some())))?;
        let hint = gather(file.iter().map(|n| n.mesh.as_ref().map_or(0, |m| m.transparency_hint)))?;
        for k in kids.iter_mut().filter(|k| k.len() > 1) {
            mdl_reorder_children(k, &is_mesh, &hint);
        }

        let mut walk = Walk { kids: &kids, order: room(n)?, seat: zeroed(n)?, work: Vec::new() };
        walk.seat.fill(-1);
        walk.from(self.root.unwrap_or(0))?;
        for (i, parent) in of.iter().enumerate() {
            if *parent < 0 && walk.seat.get(i) == Some(&-1) {
                self.orphans += 1;
                walk.from(i)?;
            }
        }
        let Walk { order, seat, .. } = walk;
        // what is still not reached lies too deep
        self.clamped += (n - order.len()) as i32;

        let mut taken: Vec<(Option<Node>, Name)> = gather(file.into_iter().map(Some).zip(names))?;
        let new_seat = |old: i32| usize::try_from(old).ok().and_then(|o| seat.get(o)).copied().unwrap_or(-1);
        self.model.nodes = room(order.len())?;
        for at in order {
            let Some((Some(mut node), name)) = taken.get_mut(at).map(core::mem::take) else { continue };
            node.name = name;
            node.parent = of.get(at).map_or(-1, |p| new_seat(*p));
            let reached = |k: &&i32| new_seat(**k) >= 0;
            let below = kids.get(at).map_or(&[][..], |k| k);
            node.children = room(below.iter().filter(reached).count())?;
            node.children.extend(below.iter().filter(reached).map(|k| new_seat(*k)));
            self.model.nodes.push(node);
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
        let named = |n: &Node| n.skin.as_ref().is_some_and(|s| s.named);
        if !self.model.nodes.iter().any(named) {
            return Ok(());
        }
        let mut seen = Names::default();
        let mut first = Vec::new();
        for (i, n) in self.model.nodes.iter().enumerate() {
            if seen.add(&n.name)?.1 {
                super::push(&mut first, i as i32)?;
            }
        }
        for s in self.model.nodes.iter_mut().filter_map(|n| n.skin.as_deref_mut()).filter(|s| s.named) {
            let Skin { bone_nodes, bone_names, .. } = s;
            *bone_nodes = room(bone_names.len())?;
            for b in bone_names.iter() {
                bone_nodes.push(seen.find(b)?.and_then(|s| first.get(s)).copied().unwrap_or(-1));
            }
        }
        Ok(())
    }
}

/// Which of an animation's nodes stay when it is cut down to the tree under its root.
struct Cut {
    keep: Vec<u8>,
    /// The ancestors of the root stay in their place and lose their tracks.
    clear: Vec<u8>,
    remap: Vec<i32>,
}

/// None where the animation stays whole: no root is stated, or no node has exactly its name.
fn cut_to_root(root: &[u8], names: &[Name], parents: &[i32]) -> Result<Option<Cut>, Stop> {
    if root.is_empty() || lex::is_null(root) {
        return Ok(None);
    }
    let Some(r) = names.iter().position(|n| **n == *root) else { return Ok(None) };
    let n = parents.len();
    let mut cut = Cut { keep: zeroed(n)?, clear: zeroed(n)?, remap: zeroed(n)? };
    mdl_prune_to_anim_root(parents, r as i32, &mut cut.keep, &mut cut.clear, &mut cut.remap);
    Ok(Some(cut))
}

/// A walk down the tree that needs no stack of its own: a file can chain parents tens of thousands deep. Nothing below
/// [`MAX_DEPTH`] is taken, so whatever walks the tree later stays shallow.
struct Walk<'k> {
    kids: &'k Kids,
    order: Vec<usize>,
    /// Each node's place in `order`, -1 before it has one.
    seat: Vec<i32>,
    work: Vec<(usize, usize)>,
}

impl Walk<'_> {
    fn from(&mut self, top: usize) -> Result<(), Stop> {
        super::push(&mut self.work, (top, 0))?;
        while let Some((at, depth)) = self.work.pop() {
            let Some(seat) = self.seat.get_mut(at).filter(|s| **s < 0) else { continue };
            *seat = self.order.len() as i32;
            super::push(&mut self.order, at)?;
            if depth < MAX_DEPTH {
                for k in self.kids.get(at).into_iter().flatten().rev() {
                    super::push(&mut self.work, (*k as usize, depth + 1))?;
                }
            }
        }
        Ok(())
    }
}
