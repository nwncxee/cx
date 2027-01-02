//! How far what hangs on each bone of a skin reaches, for whoever is not to come through it (docs/spec/dangly-motions.md, section 5c).

use alloc::boxed::Box;
use alloc::vec;

use super::facts::Mesh;
use super::math::{least, most};
use super::{Need, Skins, bone};
use crate::alloy::db::steps::{World, index};
use crate::alloy::db::transforms::{Mat, V3, times};

/// The vertices that one bone moves more than any other does, how many there are, and the box they lie in at rest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct BoneBox {
    pub slot: usize,
    pub n: u32,
    pub lo: V3,
    pub hi: V3,
}

/// By bone, what `mesh` has on it.
///
/// # Safety
/// The mesh lies there.
pub(super) unsafe fn of(mesh: &Mesh, slots: usize) -> Box<[BoneBox]> {
    // SAFETY: the caller's.
    let (places, weights, bones) = unsafe { (mesh.places.all(), mesh.weights.all(), mesh.bones.all()) };
    let mut all = vec![BoneBox { slot: 0, n: 0, lo: [f32::INFINITY; 3], hi: [f32::NEG_INFINITY; 3] }; slots];
    for ((&at, shares), on) in places.iter().zip(weights).zip(bones.chunks_exact(4)) {
        let k = (1..4).fold(0, |k, c| if shares[c] > shares[k] { c } else { k });
        if let Some(b) = all.get_mut(usize::from(on[k])).filter(|_| shares[k] > 0.0 && at.iter().all(|c| c.is_finite())) {
            *b = BoneBox { slot: usize::from(on[k]), n: b.n + 1, lo: least(b.lo, at), hi: most(b.hi, at) };
        }
    }
    all.into_iter().filter(|b| b.n > 0).collect()
}

/// The bones of a cloak, which is never in anybody's way.
fn of_cloak(name: u32) -> bool {
    (bone::CLOAK..bone::PELVIS).contains(&name)
}

impl Skins {
    /// The name that part `p` has among the bones of a body and of a cloak, 0 for none of them.
    fn bone_is(&self, w: &World, p: usize) -> Result<u32, Need> {
        let name = self.part_model(w, p)?.and_then(|m| m.node(w.p.part_node(p))).map_or(0, |n| n.name.same);
        Ok(if (bone::CLOAK..=bone::HEAD).contains(&name) { name } else { 0 })
    }

    /// The bone of a body or of a cloak that part `p` is or hangs on, the nearest one above it; 0 for none.
    pub(in crate::alloy::db) fn bone_over(&self, w: &World, mut p: usize) -> Result<u32, Need> {
        /// How deep a part may lie under a bone.
        const DEEP: usize = 64;
        for _ in 0..DEEP {
            if p >= w.p.part_count || !w.p.part_lives(p) {
                break;
            }
            let name = self.bone_is(w, p)?;
            if name != 0 {
                return Ok(name);
            }
            let (up, obj) = (w.x.part_parent(p), w.p.part_obj(p));
            let up = if up >= 0 {
                up
            } else if w.x.lives(obj) && w.x.lives(w.x.obj_attach_to(index(obj))) {
                w.x.obj_attach_part(index(obj))
            } else {
                -1
            };
            let Ok(up) = usize::try_from(up) else { break };
            p = up;
        }
        Ok(0)
    }

    /// What part `p` has on each bone: its name, the box, and what takes that to where the bone is now. Nothing for a cloak, and not the cape of a robe.
    /// Whether there was any.
    pub(in crate::alloy::db) fn boxes(&mut self, w: &World, p: usize, mut to: impl FnMut(u32, V3, V3, &Mat)) -> Result<bool, Need> {
        if p >= w.p.part_count || !w.p.part_lives(p) || self.seek(w, p)?.is_none() {
            return Ok(false);
        }
        let (Some(skin), Some(table)) = (self.own_skin(w, p)?, &self.tables[p]) else { return Ok(false) };
        // (a piece that was sewn has the bones of its file first, in the order of that)
        let bone = |b: &BoneBox| table.bone(b.slot).and_then(|(at, bind)| Some((usize::try_from(at).ok().filter(|&at| w.p.part_lives(at))?, bind)));
        let (mut whole, mut cloak) = (0, 0);
        for b in &skin.boxes {
            if let Some((at, _)) = bone(b) {
                whole += b.n;
                cloak += if of_cloak(self.bone_is(w, at)?) { b.n } else { 0 };
            }
        }
        if cloak * 2 > whole || whole == cloak {
            return Ok(false);
        }
        for b in &skin.boxes {
            if let Some((at, bind)) = bone(b) {
                let name = self.bone_is(w, at)?;
                if !of_cloak(name) {
                    to(name, b.lo, b.hi, &times(&bind, &w.x.part_world(at)));
                }
            }
        }
        Ok(true)
    }
}
