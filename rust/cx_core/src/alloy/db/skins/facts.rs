//! What a model says of its bones and of what hangs on them, as C# states it once.

use alloc::boxed::Box;
use alloc::vec;
use alloc::vec::Vec;

use super::math::{ONE, bind, inverse, local};
use super::boxes::{self, BoneBox};
use super::ROOT;
use crate::alloy::db::anim::{skin_build_slot_nodes, skin_slot_count};
use crate::alloy::db::transforms::{Mat, Quat, V3, times};

/// A name, which C# has the text of: another number for another spelling, and the one that all have in common who differ in case alone. Both
/// are 0 for no name at all.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(C)]
pub struct Name {
    pub spelt: u32,
    pub same: u32,
}

/// A node as its file has it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct NodeIn {
    pub parent: i32,
    pub name: Name,
    pub scale: f32,
    pub turn: Quat,
    pub place: V3,
}

/// Which node is found by a name.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Found {
    pub same: u32,
    pub node: i32,
}

/// So many of something, which whoever hands it over says lie there.
#[derive(Debug)]
#[repr(C)]
pub struct Many<T> {
    pub at: *const T,
    pub n: i32,
}

impl<T> Clone for Many<T> {
    fn clone(&self) -> Self {
        *self
    }
}

impl<T> Copy for Many<T> {}

impl<T> Many<T> {
    pub const NONE: Self = Self { at: core::ptr::null(), n: 0 };

    pub fn of(v: &[T]) -> Self {
        Self { at: v.as_ptr(), n: v.len() as i32 }
    }

    /// # Safety
    /// They lie there for as long as what this answers is used.
    pub unsafe fn all<'a>(self) -> &'a [T] {
        let n = if self.at.is_null() { 0 } else { usize::try_from(self.n).unwrap_or(0) };
        // SAFETY: the caller's.
        if n == 0 { &[] } else { unsafe { core::slice::from_raw_parts(self.at, n) } }
    }
}

/// The vertices of a mesh, and what each hangs on. They are the model's own, and lie there for as long as anything in the scene is of it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Mesh {
    pub places: Many<V3>,
    pub normals: Many<V3>,
    pub tangents: Many<[f32; 4]>,
    pub weights: Many<[f32; 4]>,
    /// Four to a vertex.
    pub bones: Many<u16>,
}

/// A bind that a file may leave out.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Stated {
    pub there: i32,
    pub bind: Mat,
}

/// The skin of a node.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct SkinIn {
    pub node: i32,
    /// [`Self::nodes`] has by node the slot it is bone of, and not by slot the node.
    pub by_node: i32,
    pub nodes: Many<i32>,
    pub names: Many<Name>,
    /// By node.
    pub turns: Many<Quat>,
    pub places: Many<V3>,
    /// By slot.
    pub binds: Many<Stated>,
    /// The node has a mesh: [`Self::mesh`].
    pub drawn: i32,
    pub mesh: Mesh,
}

pub(super) struct Node {
    pub parent: i32,
    pub name: Name,
    /// Where its file puts it under its parent.
    pub local: Mat,
}

/// How the bones of a skin are told.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum By {
    /// There are none, or what was stated of them cannot be.
    Nothing,
    Name,
    Number,
}

/// A bone told by its number.
#[derive(Clone, Copy)]
pub(super) struct Bone {
    pub node: i32,
    /// The file states binds and none for this one.
    pub dead: bool,
    /// As the file states it, or else from where the two lie at rest.
    pub bind: Mat,
}

pub(super) struct Skin {
    pub by: By,
    /// The slots it speaks of, of which a palette has [`super::BONES`].
    pub slots: usize,
    pub by_node: bool,
    /// By slot; none when they are told by name.
    pub bones: Box<[Bone]>,
    /// Their binds are the file's.
    pub stated: bool,
    /// Those told by name are all here.
    pub names: Box<[Name]>,
    pub binds: Box<[Option<Mat>]>,
    pub mesh: Option<Mesh>,
    /// What its vertices take up, by bone.
    pub boxes: Box<[BoneBox]>,
}

pub(super) struct Model {
    pub id: u32,
    pub nodes: Box<[Node]>,
    found: Box<[Found]>,
    /// By node its place in `skins` and 1, 0 for one that has none.
    skin_at: Box<[u16]>,
    skins: Box<[Skin]>,
}

impl Model {
    /// # Safety
    /// Everything of `skins` lies there, the meshes for as long as anything is of the model.
    pub unsafe fn new(id: u32, nodes: &[NodeIn], found: &[Found], skins: &[SkinIn]) -> Self {
        let nodes: Box<[Node]> = nodes.iter().map(|n| Node { parent: n.parent, name: n.name, local: local(n.scale, n.turn, n.place) }).collect();
        let mut found: Box<[Found]> = found.into();
        found.sort_unstable_by_key(|f| f.same);
        let mut skin_at: Box<[u16]> = nodes.iter().map(|_| 0).collect();
        let mut kept = Vec::with_capacity(skins.len());
        for s in skins.iter().take(usize::from(u16::MAX)) {
            if let Some(at) = usize::try_from(s.node).ok().and_then(|n| skin_at.get_mut(n)) {
                // SAFETY: the caller's.
                kept.push(unsafe { Skin::new(&nodes, s) });
                *at = kept.len() as u16;
            }
        }
        Self { id, nodes, found, skin_at, skins: kept.into() }
    }

    /// The node found by a name.
    pub fn find(&self, same: u32) -> Option<i32> {
        self.found.binary_search_by_key(&same, |f| f.same).ok().map(|k| self.found[k].node)
    }

    /// Node `node`, if there is such a one.
    #[inline]
    pub fn node(&self, node: i32) -> Option<&Node> {
        self.nodes.get(usize::try_from(node).ok()?)
    }

    #[inline]
    pub fn skin(&self, node: i32) -> Option<&Skin> {
        let at = usize::from(*self.skin_at.get(usize::try_from(node).ok()?)?);
        self.skins.get(at.checked_sub(1)?)
    }
}

/// Slots a skin may speak of: what the indices of its vertices reach.
const MOST: usize = 1 << 16;

/// How deep under its model's root a node is looked for.
const DEEP: usize = 64;

/// Where node `node` lies in its model at rest.
fn rest(nodes: &[Node], node: i32) -> Mat {
    let (mut m, mut at) = (ONE, node);
    for _ in 0..DEEP {
        let Some(n) = usize::try_from(at).ok().and_then(|at| nodes.get(at)) else { break };
        m = times(&m, &n.local);
        at = n.parent;
    }
    m
}

impl Skin {
    /// # Safety
    /// See [`Model::new`].
    unsafe fn new(nodes: &[Node], s: &SkinIn) -> Self {
        // SAFETY: the caller's.
        let (listed, names, turns, places, binds) = unsafe { (s.nodes.all(), s.names.all(), s.turns.all(), s.places.all(), s.binds.all()) };
        let by_node = s.by_node != 0;
        let slots = if by_node { usize::try_from(skin_slot_count(listed)).unwrap_or(0).min(MOST) } else { listed.len() };
        let by = match (slots, by_node || names.is_empty()) {
            (0, _) => By::Nothing,
            (_, false) => By::Name,
            _ if places.len() < turns.len() => By::Nothing,
            _ => By::Number,
        };
        let mut skin = Self {
            by,
            slots,
            by_node,
            bones: Box::default(),
            stated: !turns.is_empty() && places.len() >= turns.len(),
            names: names.into(),
            binds: binds.iter().map(|b| (b.there != 0).then_some(b.bind)).collect(),
            mesh: (s.drawn != 0).then_some(s.mesh),
            boxes: Box::default(),
        };
        if by_node || names.is_empty() {
            let mut by_slot = vec![-1; if by_node { slots } else { 0 }];
            skin_build_slot_nodes(listed, &mut by_slot);
            let mesh = rest(nodes, s.node);
            skin.bones = if by_node { &by_slot[..] } else { listed }.iter().map(|&node| {
                let at = usize::try_from(node).unwrap_or(usize::MAX);
                let of = |turn: &Quat| bind(*turn, places.get(at).copied().unwrap_or_default());
                let derived = || if at < nodes.len() { inverse(&rest(nodes, node)).map_or(ONE, |i| times(&mesh, &i)) } else { ONE };
                Bone { node, dead: !turns.is_empty() && at >= turns.len(), bind: if turns.is_empty() { derived() } else { turns.get(at).map_or(ONE, of) } }
            }).collect();
        }
        if let Some(mesh) = &skin.mesh {
            // SAFETY: the caller's.
            skin.boxes = unsafe { boxes::of(mesh, slots) };
        }
        skin
    }
}

impl Name {
    /// "root", however it is spelt: the topmost part, whatever that is called.
    #[inline]
    pub(super) fn is_root(self) -> bool {
        self.same == ROOT
    }

    #[inline]
    pub(super) fn is_none(self) -> bool {
        self.spelt == 0
    }
}
