//! Looks for an object that is drawn where it is not any more, or that hangs on somebody who is gone: a share of the rows every few frames, when that was
//! settled. It counts and changes nothing. In a sound session every count is 0 but that of the objects somebody wrote to without a mark.

use super::math::{abs, build, times};
use super::world::{World, index};
use super::{Xforms, flag, mark};

/// Frames one walk takes: what is wrong stays wrong.
pub const FRAMES: usize = if cfg!(miri) { 64 } else { 4096 };
/// It goes on in every so many of them. The first row is a jump out of the cache, and those beside it are not: a row a frame costs more than twice.
const EVERY: usize = 8;

/// How far a matrix may be off, of its size: a small move of what lies still is not written.
const OFF: f32 = 1e-3;

#[derive(Clone, Copy)]
enum Kind {
    Carrier,
    Listed,
    Waits,
    Owed,
    Moved,
    Posed,
    Scale,
    Levels,
}

pub const KINDS: usize = 8;

/// What a report calls each count, in the order of [`Kind`].
pub const NAMES: [&str; KINDS] = [
    "objects carried by one that is gone",
    "objects not among what their carrier carries",
    "objects that wait for their carrier for ever",
    "objects whose carried ones were not placed",
    "objects not drawn where they are",
    "objects not drawn as they are posed",
    "objects of another scale than their carriers give them",
    "objects with levels that nobody chooses among",
];

#[derive(Default)]
pub(super) struct Audit {
    turn: usize,
    pub(super) walk: usize,
    found: [i32; KINDS],
    pub(super) last: [i32; KINDS],
}

/// Whether `a` is not what `b` is. What is no number equals nothing, and is still what was written.
fn other(a: &[f32], b: &[f32]) -> bool {
    a.iter().zip(b).any(|(a, b)| a != b && !(a.is_nan() && b.is_nan()))
}

impl Xforms {
    /// Another frame: walks one share when it is time for that, and closes the walk after its last.
    pub(super) fn audit(&mut self, w: &World) {
        self.audit.turn += 1;
        let turn = self.audit.turn;
        if !turn.is_multiple_of(EVERY) {
            return;
        }
        let n = w.objects().head().high.max(0) as usize;
        let found = self.audit_share(w, n * (turn - EVERY) / FRAMES..n * turn / FRAMES);
        let a = &mut self.audit;
        a.found.iter_mut().zip(found).for_each(|(to, n)| *to += n);
        if turn == FRAMES {
            *a = Audit { last: a.found, walk: a.walk.wrapping_add(1), ..Audit::default() };
        }
    }

    /// Walks all rows at once, for a check.
    pub fn audit_all(&mut self, w: &World) {
        let n = w.objects().head().high.max(0) as usize;
        self.audit = Audit { last: self.audit_share(w, 0..n), walk: self.audit.walk.wrapping_add(1), ..Audit::default() };
    }

    fn audit_share(&self, w: &World, rows: core::ops::Range<usize>) -> [i32; KINDS] {
        let mut found = [0; KINDS];
        for i in rows.start.max(1)..rows.end.min(self.rows.n) {
            self.audit_row(w, i, |kind, is| found[kind as usize] += i32::from(is));
        }
        found
    }

    fn audit_row(&self, w: &World, i: usize, mut wrong: impl FnMut(Kind, bool)) {
        let r = &self.rows[i];
        let live = w.objects().live_at(i);
        if r.kid_of != 0 {
            let on = r.kid_of as usize;
            wrong(Kind::Carrier, !live || !w.objects().live_at(on));
            wrong(Kind::Listed, !self.carries(on, i));
        }
        if !live {
            return;
        }
        wrong(Kind::Waits, r.marks & mark::WAITS != 0);
        wrong(Kind::Owed, r.flags & flag::CHILDREN_DUE != 0);
        wrong(Kind::Moved, r.flags & flag::MOVED != 0 || r.composed_at != self.head.pose_gen || other(&w.obj_pos(i), &r.from_pos) || other(&w.obj_rot(i), &r.from_rot) || other(&[w.obj_scale(i)], &[r.from_scale]));
        // one part a walk, another one each time
        let parts = w.parts_of(i);
        let p = parts.start + self.audit.walk % parts.len().max(1);
        wrong(Kind::Posed, !parts.is_empty() && w.parts().live_at(p) && !self.drawn_as_posed(w, i, p));
        wrong(Kind::Scale, self.scale_said(w, i).is_some_and(|s| other(&[s], &[r.from_attach])));
        let l = self.levels[i];
        wrong(Kind::Levels, (l.levels >= 2) != (l.at != 0) || l.at != 0 && self.lod_list[l.at as usize - 1] as usize != i);
    }

    /// Whether part `p` of object `i` has the matrix its pose makes; what is no number is not held against it.
    fn drawn_as_posed(&self, w: &World, i: usize, p: usize) -> bool {
        let up = usize::try_from(w.part_parent(p)).ok().filter(|&up| up < w.part_count).map_or_else(|| w.obj_world(i), |up| w.part_world(up));
        let m = times(&build(w.part_scale(p), w.part_rot(p), w.part_pos(p)), &up);
        !m.iter().zip(w.part_world(p)).any(|(a, b)| abs(a - b) > OFF * (1.0 + abs(b)))
    }

    fn carries(&self, on: usize, i: usize) -> bool {
        let mut at = self.rows[on].kid_head as usize;
        // no list is longer than there are rows
        for _ in 0..self.rows.n {
            if at == 0 || at == i {
                break;
            }
            at = self.rows[at].kid_next as usize;
        }
        at == i
    }

    /// The scale object `i` gets from whoever carries it, when nobody has to be asked for it.
    fn scale_said(&self, w: &World, i: usize) -> Option<f32> {
        if w.is_piece(i) {
            return Some(self.of_part(w, i));
        }
        let (mut up, mut s) = (w.obj_attach_to(i), 1.0);
        for _ in 0..super::attach::MAX_SCALED {
            if !w.lives(up) {
                break;
            }
            let r = &self.rows[index(up)];
            if r.marks & mark::ADJUSTED != 0 {
                return None;
            }
            s *= r.vis_scale;
            up = w.obj_attach_to(index(up));
        }
        Some(s)
    }

    /// What the last whole walk found of the `k`th kind, and what that is called; `None` past the last.
    pub fn audited(&self, k: usize) -> Option<(&'static str, i32)> {
        Some((*NAMES.get(k)?, self.audit.last[k]))
    }
}
