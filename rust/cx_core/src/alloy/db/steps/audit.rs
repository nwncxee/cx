//! Looks for an animation that never ends or never goes on, and for one that nobody can let go of any more: a share of the rows every few frames, at
//! the frame's end. It counts and changes nothing, and in a sound session every count is 0.

use super::{MAX_RUNS, Steps, World, looks};

/// Frames one walk takes: what is wrong stays wrong.
pub const FRAMES: usize = if cfg!(miri) { 64 } else { 4096 };
/// It goes on in every so many of them, and with the same rows as the audit of the transforms, which has them at hand.
const EVERY: usize = 8;

#[derive(Clone, Copy)]
enum Kind {
    Gone,
    Forgotten,
    Listed,
    Blocks,
    Unheld,
    Looks,
    Holds,
}

pub const KINDS: usize = 7;

/// What a report calls each count, in the order of [`Kind`].
pub const NAMES: [&str; KINDS] = [
    "objects that are gone and still play or look",
    "objects with something to do that nobody steps",
    "objects listed as stepped where they are not",
    "objects whose animations lie where another's may",
    "animations that run and that nobody holds",
    "heads that are turned and are another's",
    "animations held by more or by fewer than play them",
];

#[derive(Default)]
pub(super) struct Audit {
    turn: usize,
    found: [i32; KINDS],
    last: [i32; KINDS],
}

impl Steps {
    /// Another frame: walks one share when it is time for that, and closes the walk after its last.
    pub(super) fn audit(&mut self, w: &World) {
        self.audit.turn += 1;
        let turn = self.audit.turn;
        if !turn.is_multiple_of(EVERY) {
            return;
        }
        let n = w.x.objects().head().high.max(0) as usize;
        let found = self.audit_share(w, n * (turn - EVERY) / FRAMES..n * turn / FRAMES);
        let a = &mut self.audit;
        a.found.iter_mut().zip(found).for_each(|(to, n)| *to += n);
        if turn == FRAMES {
            let last = self.audit_held(self.audit.found);
            self.audit = Audit { last, ..Audit::default() };
        }
    }

    /// Walks all rows at once, for a check.
    pub fn audit_all(&mut self, w: &World) {
        let n = w.x.objects().head().high.max(0) as usize;
        let last = self.audit_held(self.audit_share(w, 0..n));
        self.audit = Audit { last, ..Audit::default() };
    }

    /// With how many too many or too few hold an animation, while nothing is under way that holds one for as long as it takes.
    fn audit_held(&self, mut found: [i32; KINDS]) -> [i32; KINDS] {
        if self.wait == super::Wait::Own && self.jobs.iter().all(|j| matches!(j, super::job::Job::Call(_))) {
            found[Kind::Holds as usize] = (self.clips.held() as i32 - self.playing as i32).abs();
        }
        found
    }

    fn audit_share(&self, w: &World, rows: core::ops::Range<usize>) -> [i32; KINDS] {
        let mut found = [0; KINDS];
        for i in rows.start.max(1)..rows.end.min(w.x.object_count) {
            self.audit_row(w, i, |kind, is| found[kind as usize] += i32::from(is));
        }
        found
    }

    fn audit_row(&self, w: &World, i: usize, mut wrong: impl FnMut(Kind, bool)) {
        let r = &self.rows[i];
        let n = usize::from(r.run_n);
        if r.active_at != 0 {
            wrong(Kind::Listed, self.active.get(r.active_at as usize - 1) != Some(&(i as u32)));
        }
        let whole = n <= MAX_RUNS && (n == 0) == (r.block_at == 0) && self.pool.block_of[i] == r.block_at as i32 - 1 && self.pool.run_n[i] == r.run_n;
        wrong(Kind::Blocks, !whole);
        if !w.x.objects().live_at(i) {
            wrong(Kind::Gone, n != 0 || r.block_at != 0 || r.look != 0 || r.active_at != 0);
            return;
        }
        // Who does nothing else turns the head only once something moves them, so a look that has only begun waits with nobody at fault.
        let waits = r.look == looks::ACTIVE && !self.works_besides_looking(i);
        wrong(Kind::Forgotten, r.active_at == 0 && self.has_work(i) && !waits);
        if whole {
            for k in 0..n {
                wrong(Kind::Unheld, self.clips.get(self.runs[self.slot(i, k)].clip).is_none_or(|c| c.users == 0));
            }
        }
        if r.look & looks::ACTIVE != 0 {
            wrong(Kind::Looks, w.x.part_of_id(self.looks[i].head).is_some_and(|p| w.x.part_obj(p) != w.x.objects().id_at(i)));
        }
    }

    /// What the last whole walk found of the `k`th kind, and what that is called; `None` past the last.
    pub fn audited(&self, k: usize) -> Option<(&'static str, i32)> {
        Some((*NAMES.get(k)?, self.audit.last[k]))
    }
}
