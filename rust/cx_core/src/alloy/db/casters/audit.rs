//! Looks for a caster, or a shadow map, that speaks of somebody who is gone: a share of the list a frame, as it is once it was brought up to
//! date. It counts and changes nothing. In a sound session every count is 0; one that is not is a shadow of nobody, a shadow in the shape
//! of another mesh, or one that is read for another light.

use super::{Casters, Lies, Pass};

/// Frames one walk takes: each row asked about is several jumps out of the cache, and what is wrong stays wrong.
pub const SHARES: usize = 1024;

/// What is counted, in the order of [`NAMES`].
#[derive(Clone, Copy)]
enum Kind {
    Seat,
    Off,
    Owner,
    Gone,
    Torn,
    Texture,
    Page,
    Light,
}

pub const KINDS: usize = 8;

/// What a report calls each count.
pub const NAMES: [&str; KINDS] = [
    "casters in another's seat",
    "casters that may not cast",
    "casters whose object is gone",
    "casters of a mesh nobody has",
    "casters from another mesh's place",
    "casters cut by another's texture",
    "pages of what moves that are not their cube's",
    "cubes read for another light",
];

#[derive(Default)]
pub(super) struct Audit {
    turn: usize,
    found: [i32; KINDS],
    last: [i32; KINDS],
}

impl Casters {
    /// Walks one share, and closes the walk after its last.
    pub(super) fn audit(&mut self, p: &Pass) {
        let (n, turn) = (self.count(), self.audit.turn);
        let found = self.audit_share(p, n * turn / SHARES..n * (turn + 1) / SHARES, turn == 0);
        let a = &mut self.audit;
        a.found.iter_mut().zip(found).for_each(|(to, n)| *to += n);
        a.turn += 1;
        if a.turn == SHARES {
            *a = Audit { last: a.found, ..Audit::default() };
        }
    }

    /// Walks all of the list at once, for a check.
    ///
    /// # Safety
    /// As [`Self::refresh`], for the pass the list was brought up to date with last.
    pub unsafe fn audit_all(&mut self, p: &Pass) {
        self.audit = Audit { last: self.audit_share(p, 0..self.count(), true), ..Audit::default() };
    }

    fn audit_share(&self, p: &Pass, rows: core::ops::Range<usize>, maps: bool) -> [i32; KINDS] {
        let mut found = [0; KINDS];
        for i in rows {
            self.audit_row(p, i, |kind, is| found[kind as usize] += i32::from(is));
        }
        if maps {
            self.audit_maps(|kind, is| found[kind as usize] += i32::from(is));
        }
        found
    }

    fn audit_row(&self, p: &Pass, i: usize, mut wrong: impl FnMut(Kind, bool)) {
        let row = &self.rows[i];
        let slot = row.slot as usize;
        if row.off != 0 || slot >= self.slots {
            return;
        }
        let part = self.part(slot).filter(|_| row.enroll == self.enroll(slot));
        let Some(part) = part else { return wrong(Kind::Seat, true) };
        wrong(Kind::Off, !Self::casts(p, slot));
        // SAFETY: a part there is.
        wrong(Kind::Owner, unsafe { !(*self.of.scene.objects).valid(self.of.scene.part_obj.add(part).read()) });
        let recipe = self.recipe(slot);
        match self.lies(recipe) {
            None => wrong(Kind::Gone, true),
            Some(l) => wrong(Kind::Torn, l != Lies { mesh: l.mesh, format: row.format, count: row.count, first: row.first, base: row.base }),
        }
        wrong(Kind::Texture, row.texture != 0 && row.texture as u32 != self.diffuse(part, recipe));
    }

    fn audit_maps(&self, mut wrong: impl FnMut(Kind, bool)) {
        let b = &self.bakes;
        for (k, p) in b.page.iter().enumerate() {
            wrong(Kind::Page, p.cube >= 0 && b.cube.get(p.cube as usize).is_none_or(|c| c.page != k as i32));
        }
        for (j, c) in b.cube.iter().enumerate() {
            wrong(Kind::Page, c.page >= 0 && b.page.get(c.page as usize).is_none_or(|p| p.cube != j as i32));
            wrong(Kind::Light, (j as i32) < b.shown.cubes && b.lit.cube_id[j] != 0 && b.lit.cube_id[j] != c.id);
        }
    }

    /// What the last whole walk found of the `k`th kind, and what that is called; `None` past the last.
    pub fn audited(&self, k: usize) -> Option<(&'static str, i32)> {
        Some((*NAMES.get(k)?, self.audit.last[k]))
    }
}
