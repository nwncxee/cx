//! How high the player's head stands, measured in the model they wear: `appearance.2da` HEIGHT is no guide, as custom
//! races often leave it at 1. The rules that fit the camera to it are `cx_core::camera::stature`.
//!
//! The first key of the standing animation is read, not the rest pose, which stands a stock dwarf as tall as a human.
//! With Alloy on the models are the scene database's and C# measures them; otherwise the engine's own are walked here.

use cx_core::camera::stature::{NodeName, RigNode, head_height, text};
use cx_core::formats::mdl_binary::engine_controller_id;

use crate::engine::engine_gen::views::{Animation, CNWCCreature, Gob, MdlNode, Model, NewController};
use crate::engine::engine_gen::{SymId, fns};
use crate::platform::sync::SpinMutex;
use crate::runtime::service::HostContext;
use crate::services::anim::rig_map;
use crate::services::camera::bridge;

const REQUIRED_CLASSES: [&str; 6] =
    ["CNWCCreature", "CPathfindInformation", "Gob", "Model", "MdlNode", "NewController"];

/// A model's or an animation's name is `char[64]`.
const NAME_BYTES: usize = 64;
/// Bytes from one of a node's controllers to the next.
const CONTROLLER_STRIDE: isize = 0xc;
/// The controllers that place a node, as a model file numbers them.
const POSITION: i32 = 8;
const ORIENTATION: i32 = 20;
const SCALE: i32 = 36;
/// The most controllers and children a node is believed to have.
const MAX_CONTROLLERS: i32 = 256;
const MAX_CHILDREN: i32 = 4096;
/// Both bits of a node's kind that make it a mesh, and the one that makes the mesh a skin.
const KIND_MESH: u32 = 0x21;
const KIND_SKIN: u32 = 0x40;
/// A player body's standing animation, and a monster body's.
const STANDING: [&[u8]; 2] = [b"pause1\0", b"cpause1\0"];

/// The body a height was measured on.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Body {
    model: isize,
    name: [u8; NAME_BYTES],
    appearance: i32,
}

struct StatureState {
    ready: bool,
    body: Option<Body>,
    head: f32,
}

static STATE: SpinMutex<StatureState> = SpinMutex::new(StatureState { ready: false, body: None, head: 0.0 });

/// How a creature stands now.
#[derive(Clone, Copy)]
pub struct Stature {
    /// Metres from the floor to its head, its visual scale included; 0 when no head could be measured.
    pub head: f32,
    /// Its `appearance.2da` HEIGHT, which the engine sets the camera by.
    pub height: f32,
}

pub fn init(ctx: &mut HostContext<'_>) {
    let ready = ctx.builds.require_classes(&REQUIRED_CLASSES)
        && ctx.symbols.resolve(ctx.builds, SymId::FindAnimation) > 0
        && ctx.symbols.resolve(ctx.builds, SymId::FindAnimScale) > 0;
    if !ready {
        ctx.log.info("CameraService: the character's height cannot be read -- offsets are not fitted to it");
    }
    rig_map::init();
    STATE.lock().ready = ready;
}

/// The stature of `creature`, or None while it has no body. A body is measured once, then only its scale is read.
///
/// # Safety
/// `creature` must be 0 or a live `CNWCCreature`, on the game thread.
pub unsafe fn of(creature: isize) -> Option<Stature> {
    if creature == 0 || !STATE.lock().ready {
        return None;
    }
    let cre = CNWCCreature::new(creature);
    let pathfind = unsafe { cre.pathfind() };
    if pathfind.is_null() || unsafe { *(creature as *const isize) } == 0 {
        return None;
    }
    let height = unsafe { *pathfind.space_args_ptr().add(1) };
    let appearance = unsafe { pathfind.appearance() as i32 };
    let gob = unsafe { cre.get_model(0xff, 1) };
    if gob == 0 {
        return None;
    }
    let head = if bridge::alloy_on() {
        bridge::db_standing_head(gob, appearance)
    } else {
        let gob = Gob::new(gob);
        let model = unsafe { gob.node() };
        if model.is_null() {
            return None;
        }
        unsafe { measured(model, appearance) * gob.gob_get_adjusted_scale().unwrap_or(1.0) }
    };
    Some(Stature { head, height })
}

/// The unscaled head height of `model`, walked the first time the body is seen.
unsafe fn measured(model: Model<'_>, appearance: i32) -> f32 {
    let mut name = [0u8; NAME_BYTES];
    unsafe { core::ptr::copy_nonoverlapping(model.name_ptr(), name.as_mut_ptr(), NAME_BYTES) };
    let body = Body { model: model.ptr, name, appearance };
    {
        let s = STATE.lock();
        if s.body == Some(body) {
            return s.head;
        }
    }
    let ((bone, _), known) = rig_map::head_resolved(appearance);
    let head = unsafe { walk(model, text(&bone)) };
    if known {
        let mut s = STATE.lock();
        s.body = Some(body);
        s.head = head;
        drop(s);
        crate::runtime::log::global_info(&alloc::format!(
            "CameraService: '{}' stands with its head at {head:.2} m",
            core::str::from_utf8(text(&name)).unwrap_or("?")
        ));
    }
    head
}

unsafe fn walk(model: Model<'_>, bone: &[u8]) -> f32 {
    let root = unsafe { model.root().ptr };
    if root == 0 { 0.0 } else { head_height(Node(root), unsafe { standing(model) }, bone) }
}

/// The root of the standing animation `model` plays, and the scale its positions play at. The engine answers a name it
/// does not know with the model's default animation, which is no stand.
unsafe fn standing(model: Model<'_>) -> Option<(Node, f32)> {
    let (find, scale_of) = (fns::find_animation()?, fns::find_anim_scale()?);
    for name in STANDING {
        let anim = unsafe { find(model.ptr, name.as_ptr().cast_mut()) };
        if anim == 0 {
            continue;
        }
        let got = unsafe { *(Animation::new(anim).name_ptr() as *const [u8; NAME_BYTES]) };
        if !text(&got).eq_ignore_ascii_case(text(name)) {
            continue;
        }
        // An Animation is a MaxTree, as a Model is: the same root field.
        let root = unsafe { Model::new(anim).root().ptr };
        if root != 0 {
            return Some((Node(root), unsafe { scale_of(model.ptr, anim) }));
        }
    }
    None
}

/// A live engine `MdlNode`, of a model or of an animation.
#[derive(Clone, Copy)]
struct Node(isize);

impl Node {
    /// The first key of the controller a model file numbers `file_id`.
    fn first_key<const N: usize>(self, file_id: i32) -> Option<[f32; N]> {
        let node = MdlNode::new(self.0);
        let (list, count, pool) =
            unsafe { (node.controllers(), node.controller_count(), node.controller_data() as *const f32) };
        if list == 0 || pool.is_null() || !(0..=MAX_CONTROLLERS).contains(&count) {
            return None;
        }
        let id = engine_controller_id(file_id, 0);
        for i in 0..count as isize {
            let c = NewController::new(list + i * CONTROLLER_STRIDE);
            let writes = unsafe { core::ptr::read_unaligned(c.ptr as *const i32) };
            // the low bits are the value's width, the rest says how it is eased between keys
            if writes != id || unsafe { c.key_count() } <= 0 || usize::from(unsafe { c.format() } & 0xf) != N {
                continue;
            }
            let at = unsafe { pool.add(usize::from(c.value_key())) };
            return Some(core::array::from_fn(|k| unsafe { core::ptr::read_unaligned(at.add(k)) }));
        }
        None
    }
}

impl RigNode for Node {
    fn name(self) -> NodeName {
        unsafe { *(MdlNode::new(self.0).name_ptr() as *const NodeName) }
    }

    fn is_rigid_mesh(self) -> bool {
        let kind = unsafe { MdlNode::new(self.0).kind() };
        kind & (KIND_MESH | KIND_SKIN) == KIND_MESH
    }

    fn child_count(self) -> usize {
        let node = MdlNode::new(self.0);
        let n = unsafe { node.child_count() };
        if unsafe { node.children() } == 0 || !(0..=MAX_CHILDREN).contains(&n) { 0 } else { n as usize }
    }

    fn child(self, i: usize) -> Option<Self> {
        let kid = unsafe { *(MdlNode::new(self.0).children() as *const isize).add(i) };
        (kid != 0).then_some(Node(kid))
    }

    fn position(self) -> Option<[f32; 3]> {
        self.first_key(POSITION)
    }

    fn rotation(self) -> Option<[f32; 4]> {
        self.first_key(ORIENTATION)
    }

    fn scale(self) -> Option<f32> {
        self.first_key::<1>(SCALE).map(|[s]| s)
    }
}

pub fn reset_for_test() {
    *STATE.lock() = StatureState { ready: false, body: None, head: 0.0 };
}
