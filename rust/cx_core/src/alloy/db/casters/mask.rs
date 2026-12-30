//! What a caster's texture says of its shadow.

use super::{Casters, Cell, ENV_SLOT, INDEX_MASK, Pass, Relaxed, slot_of};
use crate::alloy::assets::tables::TXI_BLEND_PUNCHTHROUGH as PUNCHTHROUGH;
use crate::alloy::db::stand_in::{StandIn, stand_in};
use crate::graphics::tex_coverage::{COV_BLENDED, COV_OPAQUE, COV_UNKNOWN};
use crate::graphics::tex_table::STATE_LOADING;

/// A texture as the masked depth stage needs it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Mask {
    pub name: u32,
    /// Shares of its texels that are holes, and that are neither hole nor whole.
    pub holes: f32,
    pub graded: f32,
}

impl Casters {
    /// The diffuse of `part` drawn by recipe `r`, 0 for none.
    pub(super) fn diffuse(&self, part: usize, r: i32) -> u32 {
        // SAFETY: a part there is.
        let own = unsafe { (*self.of.part_textures.add(part))[0] };
        if own != 0 {
            return own;
        }
        if (0..self.of.seats.recipes).contains(&r) {
            // SAFETY: a recipe there can be.
            unsafe { (*self.of.recipes.textures.add(r as usize))[0].get() }
        } else {
            0
        }
    }

    /// The mask of who sits in `slot`; `None` when there is nothing to cut it by yet, and it casts solid. A texture that is still on
    /// its way is watched, for `any` image that comes and not only one with holes.
    pub(super) fn mask(&self, p: &Pass, slot: usize, part: usize, any: bool) -> Option<Mask> {
        // SAFETY: `over`'s caller vouches for it.
        let t = unsafe { &*self.of.textures };
        let id = self.diffuse(part, self.recipe(slot));
        if id == 0 || !t.names(id) {
            return None;
        }
        let i = slot_of(id);
        let name = t.name[i].get();
        if name == 0 || t.preview[i].get() != 0 {
            let how = if any { 2 } else { 1 };
            if t.stream_watch[i].get() < how {
                t.stream_watch[i].set(how);
            }
        }
        if name == 0 {
            return None;
        }
        let whole = Mask { name, holes: 0.0, graded: 0.0 };
        // SAFETY: a slot there is; whoever calls with `p` vouches for its columns.
        if unsafe { p.slots.add(slot).read() } & ENV_SLOT != 0 || self.env_mapped(p, part) || t.env_map[i].get() != 0 {
            return Some(whole);
        }
        let share = |v: u8| f32::from(v) * (1.0 / 255.0);
        let (holes, graded) = (share(t.holes[i].get()), share(t.graded[i].get()));
        Some(match t.coverage[i].get() {
            COV_OPAQUE => whole,
            // Not known yet: cut rather than cast as a slab.
            COV_UNKNOWN => Mask { holes: 1.0, ..whole },
            COV_BLENDED if t.txi_blend[i].get() == PUNCHTHROUGH => Mask { holes, ..whole },
            COV_BLENDED => Mask { holes, graded, ..whole },
            // It has holes, however few.
            _ if holes == 0.0 => Mask { holes: 1.0 / 255.0, ..whole },
            _ => Mask { holes, ..whole },
        })
    }

    /// Does one that stands still wait for the first image of its texture? Until that is there it casts solid, or nothing.
    pub fn uncut(&self) -> bool {
        // SAFETY: `over`'s caller vouches for it.
        let t = unsafe { &*self.of.textures };
        self.rows[..self.count()].iter().filter(|r| r.off == 0 && r.moves == 0).any(|r| {
            let (id, i) = (r.texture as u32, slot_of(r.texture as u32));
            id != 0 && t.names(id) && t.state[i].get() == STATE_LOADING && t.name[i].get() == 0
        })
    }

    /// Does `part`, of class `cls` in `slot`, draw nothing yet because its diffuse loads ([`stand_in`])? Then it casts nothing either.
    pub(super) fn unseen(&self, p: &Pass, slot: usize, part: usize, cls: u8) -> bool {
        // SAFETY: `over`'s caller vouches for it.
        let t = unsafe { &*self.of.textures };
        let r = self.recipe(slot);
        let id = self.diffuse(part, r);
        let i = slot_of(id);
        if id == 0 || !t.names(id) || t.state[i].get() != STATE_LOADING || t.name[i].get() != 0 {
            return false;
        }
        // SAFETY: a recipe there can be.
        let flags = if (0..self.of.seats.recipes).contains(&r) { unsafe { (*self.of.recipes.flags.add(r as usize)).get() } } else { 0 };
        // SAFETY: a slot there is; whoever calls with `p` vouches for its columns.
        let env = unsafe { p.slots.add(slot).read() } & ENV_SLOT != 0 || self.env_mapped(p, part);
        stand_in(true, cls, flags, env) == StandIn::Clear
    }

    /// Did the game name an environment map for the object of `part`?
    fn env_mapped(&self, p: &Pass, part: usize) -> bool {
        // SAFETY: a part there is, and a row for each object there can be.
        unsafe {
            let o = (self.of.scene.part_obj.add(part).read() & INDEX_MASK) as usize;
            o < self.of.scene.object_count && (*p.env_map.add(o)).load(Relaxed) != 0
        }
    }
}
