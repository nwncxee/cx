//! Looks for a light that speaks of a part or a tile that does not know of it: a share of the filed parts and of the light table a frame,
//! before its walk. It counts and changes nothing. In a sound session every count is 0; one that is not is a lamp that lights as somebody
//! else's, is driven by another's animation, or stays when its tile or its own row is gone. Ids of objects and tiles that are gone are the
//! [scene's](crate::alloy::db::scene_columns) to find.

use super::admit::at;
use super::{Rig, TILE_LIGHTS};
use crate::alloy::db::db_table::INDEX_MASK;

/// Frames one walk takes.
pub const SHARES: usize = 256;

/// What is counted, in the order of [`NAMES`].
#[derive(Clone, Copy)]
enum Kind {
    Gone,
    Misfiled,
    Part,
    Tile,
    Untied,
}

pub const KINDS: usize = 5;

/// What a report calls each count.
pub const NAMES: [&str; KINDS] = [
    "filed parts that are gone",
    "parts filed in another's place",
    "lights whose part is another's",
    "lights their tile has not",
    "filed parts whose light is gone",
];

#[derive(Default)]
pub(super) struct Audit {
    turn: usize,
    found: [i32; KINDS],
    last: [i32; KINDS],
}

impl Rig {
    /// Walks one share, and closes the walk after its last.
    ///
    /// # Safety
    /// As [`Rig::walk`], and so for all here.
    pub(super) unsafe fn audit(&mut self) {
        let turn = self.audit.turn;
        // SAFETY: as said.
        let found = unsafe { self.audit_share(|n| n * turn / SHARES..n * (turn + 1) / SHARES) };
        let a = &mut self.audit;
        a.found.iter_mut().zip(found).for_each(|(to, n)| *to += n);
        a.turn += 1;
        if a.turn == SHARES {
            *a = Audit { last: a.found, ..Audit::default() };
        }
    }

    /// Walks all at once, for a check.
    ///
    /// # Safety
    /// As [`Rig::walk`].
    pub unsafe fn audit_all(&mut self) {
        // SAFETY: as said.
        self.audit = Audit { last: unsafe { self.audit_share(|n| 0..n) }, ..Audit::default() };
    }

    unsafe fn audit_share(&self, share: impl Fn(usize) -> core::ops::Range<usize>) -> [i32; KINDS] {
        let mut found = [0; KINDS];
        let mut wrong = |kind: Kind, is: bool| found[kind as usize] += i32::from(is);
        let of = &self.of;
        // SAFETY: as said; a row of a table is one of its columns'.
        unsafe {
            for k in share(self.rest.len()) {
                let part = self.part[k] as usize;
                wrong(Kind::Gone, !(*of.parts).live_at(part) || (*of.parts).gen_word(part) != self.whose[k]);
                // a lamp of the light table that was let go without its part, which lights on where the part is: at nought in most tiles
                wrong(Kind::Untied, self.tied[k] && of.part_lives(self.part[k]).is_some() && of.lit_of(part).is_none());
                wrong(Kind::Misfiled, self.index_of[part] != k as i32 + 1);
            }
            for lit in share(usize::try_from((*of.lights).head.high).unwrap_or(0).min(of.light_count)) {
                if !(*of.lights).live_at(lit) {
                    continue;
                }
                wrong(Kind::Part, at(of.lit_part, lit) >= 0 && of.part_of(lit).is_none());
                let tile = at(of.lit_tile, lit);
                if (*of.tiles).valid(tile) {
                    let own = (0..TILE_LIGHTS).map(|c| at(of.tile_light_ids, (tile & INDEX_MASK) as usize * TILE_LIGHTS + c));
                    let mut own = own.filter(|id| (id & INDEX_MASK) as usize == lit);
                    wrong(Kind::Tile, !own.any(|id| (*of.lights).valid(id)));
                }
            }
        }
        found
    }

    /// What the last whole walk found of the `k`th kind, and what that is called; `None` past the last.
    pub fn audited(&self, k: usize) -> Option<(&'static str, i32)> {
        Some((*NAMES.get(k)?, self.audit.last[k]))
    }
}
