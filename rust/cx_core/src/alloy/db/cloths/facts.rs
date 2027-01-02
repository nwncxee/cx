//! What a model says of the cloth in it, as C# states it once.

use alloc::boxed::Box;
use alloc::vec::Vec;

use crate::alloy::db::skins::Many;
use crate::alloy::db::transforms::{Quat, V3};
use crate::alloy::sims::sheet::Shape;
use crate::alloy::sims::{DANGLY_CLASS_STATIC, Vec3F};

/// A node as its file has it, and its mesh, whose numbers are the model's own and lie there for as long as anything in the scene is of it.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct NodeIn {
    pub turn: Quat,
    pub place: V3,
    /// It is one that swings; it is drawn, so that a mesh of its own gets a recipe.
    pub swings: u8,
    pub drawn: u8,
    pub pad: [u8; 2],
    pub places: Many<V3>,
    pub uv: Many<[f32; 2]>,
}

/// A node that swings and has a mesh to do it with, and the joints that were laid into that. What [`RigIn`] names is read while it is stated, but
/// for the weights and the bones.
#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct HangIn {
    pub node: i32,
    pub displacement: f32,
    pub tightness: f32,
    pub period: f32,
    /// By vertex how little it swings; the model's own.
    pub constraints: Many<f32>,
    /// It has [`Self::rig`].
    pub rigged: i32,
    pub rig: RigIn,
}

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct RigIn {
    pub class: u8,
    pub shear: u8,
    pub strand: u8,
    /// Its vertices hang on bones.
    pub skinned: u8,
    pub columns: i32,
    pub segments: i32,
    pub omega: f32,
    pub zeta: f32,
    pub air: f32,
    pub cone: f32,
    pub arm: f32,
    pub rest_down: V3,
    pub hang: V3,
    pub rest: Many<V3>,
    pub parent: Many<i32>,
    pub cap: Many<f32>,
    pub drag_diag: Many<V3>,
    pub drag_off: Many<V3>,
    pub bone_joint: Many<i32>,
    pub weights: Many<[f32; 4]>,
    /// Four to a vertex.
    pub bones: Many<u16>,
    /// The numbers of a [`Shape`], for a strand as wide as a cloak.
    pub sheet: Many<f32>,
}

pub struct Rig {
    pub class: u8,
    pub shear: bool,
    pub strand: bool,
    pub skinned: bool,
    pub columns: u32,
    pub segments: u32,
    pub omega: f32,
    pub zeta: f32,
    pub air: f32,
    pub cone: f32,
    pub arm: f32,
    pub rest_down: V3,
    pub hang: V3,
    pub rest: Box<[V3]>,
    pub parent: Box<[i32]>,
    pub cap: Box<[f32]>,
    pub drag_diag: Box<[V3]>,
    pub drag_off: Box<[V3]>,
    pub bone_joint: Box<[i32]>,
    pub weights: Many<[f32; 4]>,
    pub bones: Many<u16>,
    /// How its cloth lies about its joints, when it is a strand as wide as a cloak.
    pub sheet: Option<Box<Shape>>,
}

pub struct Hang {
    pub displacement: f32,
    pub tightness: f32,
    pub period: f32,
    pub constraints: Many<f32>,
    pub places: Many<V3>,
    pub drawn: bool,
    pub rig: Option<Rig>,
}

impl Hang {
    pub fn class(&self) -> u8 {
        self.rig.as_ref().map_or(DANGLY_CLASS_STATIC, |r| r.class)
    }
}

pub struct Node {
    pub turn: Quat,
    pub place: V3,
    pub swings: bool,
    pub drawn: bool,
    /// Its place among those that hang and one, 0 when it does not.
    hang: u16,
    pub places: Many<V3>,
    pub uv: Many<[f32; 2]>,
}

pub struct Model {
    pub id: u32,
    nodes: Box<[Node]>,
    hangs: Box<[Hang]>,
}

/// Places and turns as the solver has them.
pub fn vecs(v: &[V3]) -> &[Vec3F] {
    const { assert!(size_of::<V3>() == size_of::<Vec3F>() && align_of::<V3>() == align_of::<Vec3F>()) };
    // SAFETY: three floats each.
    unsafe { core::slice::from_raw_parts(v.as_ptr().cast(), v.len()) }
}

pub fn places(v: &[Vec3F]) -> &[V3] {
    // SAFETY: as above.
    unsafe { core::slice::from_raw_parts(v.as_ptr().cast(), v.len()) }
}

pub fn places_mut(v: &mut [Vec3F]) -> &mut [V3] {
    // SAFETY: as above.
    unsafe { core::slice::from_raw_parts_mut(v.as_mut_ptr().cast(), v.len()) }
}

impl Model {
    /// # Safety
    /// Everything that is handed over lies there, and what is the model's own for as long as anything in the scene is of it.
    pub unsafe fn new(id: u32, nodes: &[NodeIn], hangs: &[HangIn]) -> Self {
        let mut nodes: Box<[Node]> = nodes.iter().map(|n| Node { turn: n.turn, place: n.place, swings: n.swings != 0, drawn: n.drawn != 0, hang: 0, places: n.places, uv: n.uv }).collect();
        let mut kept = Vec::with_capacity(hangs.len());
        for h in hangs.iter().take(usize::from(u16::MAX)) {
            let Some(n) = usize::try_from(h.node).ok().and_then(|n| nodes.get_mut(n)) else { continue };
            // SAFETY: the caller's.
            let rig = (h.rigged != 0).then(|| unsafe { Rig::new(&h.rig) });
            kept.push(Hang { displacement: h.displacement, tightness: h.tightness, period: h.period, constraints: h.constraints, places: n.places, drawn: n.drawn, rig });
            n.hang = kept.len() as u16;
        }
        Self { id, nodes, hangs: kept.into() }
    }

    #[inline]
    pub fn node(&self, node: i32) -> Option<&Node> {
        self.nodes.get(usize::try_from(node).ok()?)
    }

    /// How node `node` hangs, when it does.
    #[inline]
    pub fn hang(&self, node: i32) -> Option<&Hang> {
        self.hangs.get(usize::from(self.node(node)?.hang).checked_sub(1)?)
    }
}

impl Rig {
    /// # Safety
    /// See [`Model::new`].
    unsafe fn new(r: &RigIn) -> Self {
        // SAFETY: the caller's.
        unsafe {
            Self {
                class: r.class,
                shear: r.shear != 0,
                strand: r.strand != 0,
                skinned: r.skinned != 0,
                columns: u32::try_from(r.columns).unwrap_or(0),
                segments: u32::try_from(r.segments).unwrap_or(0),
                omega: r.omega,
                zeta: r.zeta,
                air: r.air,
                cone: r.cone,
                arm: r.arm,
                rest_down: r.rest_down,
                hang: r.hang,
                rest: r.rest.all().into(),
                parent: r.parent.all().into(),
                cap: r.cap.all().into(),
                drag_diag: r.drag_diag.all().into(),
                drag_off: r.drag_off.all().into(),
                bone_joint: r.bone_joint.all().into(),
                weights: r.weights,
                bones: r.bones,
                sheet: Shape::of(r.sheet.all()).map(Box::new),
            }
        }
    }
}
