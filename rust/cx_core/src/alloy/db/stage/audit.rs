//! Looks for a seat whose staged words speak of somebody else: a share of the seats a frame, and of the parts that are drawn, after the
//! frame's first pass, when poses, records and casters have been told of the same scene. It counts and changes nothing. In a sound session every count is 0;
//! one that is not is a surface bent by another's bones, or one that is drawn for a part that is gone, or casts for nobody. A settled part whose words went
//! stale is found by its own full stage, one frame in 64.

use core::sync::atomic::Ordering::Relaxed;

use super::{Pass, STAGED, Stage};
use crate::alloy::db::poses::Poses;

/// Calls one walk of the seats takes.
pub const SHARES: usize = 64;
/// Matrices of a pose slot.
const BONES: i32 = 64;

/// What is counted, in the order of [`NAMES`].
#[derive(Clone, Copy)]
enum Kind {
    Row,
    Nobodys,
    Bones,
    Casts,
    Posed,
    Drawn,
    Another,
}

pub const KINDS: usize = 7;

/// What a report calls each count.
pub const NAMES: [&str; KINDS] = [
    "seats settled with another part's row",
    "seats in a pose slot nobody holds",
    "records that read another's bones",
    "empty seats that cast",
    "empty seats that are posed",
    "empty seats that are drawn",
    "draws with another seat's or part's row",
];

#[derive(Default)]
pub struct StageAudit {
    frame: i32,
    turn: usize,
    found: [i32; KINDS],
    last: [i32; KINDS],
    walks: i64,
}

impl StageAudit {
    /// What the last finished walk found of the `k`th kind, and what that is called; `None` past the last.
    pub fn found(&self, k: usize) -> Option<(&'static str, i32)> {
        Some((*NAMES.get(k)?, self.last[k]))
    }
}

impl Stage {
    /// Walks one share after the first pass of a frame, and closes the walk after the last; answers the walks finished.
    ///
    /// # Safety
    /// `p` is the pass that was just staged, on the thread that staged it, and none is under way.
    pub unsafe fn audit(&mut self, p: &Pass, poses: &Poses) -> i64 {
        let a = &mut self.audit;
        if core::mem::replace(&mut a.frame, p.frame) == p.frame {
            return a.walks;
        }
        let n = self.settled.len().min(usize::try_from(p.slots).unwrap_or(0));
        // SAFETY: the books live as long as the seats.
        let high = unsafe { (*self.seats.books).high.load(Relaxed) };
        let n = n.min(usize::try_from(high).unwrap_or(0));
        for i in n * a.turn / SHARES..n * (a.turn + 1) / SHARES {
            let mut wrong = |kind: Kind, is: bool| a.found[kind as usize] += i32::from(is);
            // SAFETY: a slot every table has, and nobody writes them now.
            unsafe {
                let part = (*self.seats.part.add(i)).load(Relaxed);
                let gate = &*self.seats.gate.add(i);
                let (bone, casts) = (p.bone.add(i).read(), (*p.columns).cast_ok.add(i).read() != 0);
                if part < 0 {
                    wrong(Kind::Casts, casts);
                    wrong(Kind::Posed, bone >= 0);
                    continue;
                }
                let s = self.settled[i].get_mut();
                wrong(Kind::Row, s.valid != 0 && s.enroll == gate.enroll.load(Relaxed) && s.part != part);
                wrong(Kind::Nobodys, bone >= 0 && !poses.holds((bone / BONES) as usize));
            }
        }
        // Only who is drawn: a record is written before its part is posed, and says so once the part is staged, which one the camera
        // does not see is not.
        let ranks = usize::try_from(p.routed).unwrap_or(0);
        for rank in ranks * a.turn / SHARES..ranks * (a.turn + 1) / SHARES {
            // SAFETY: a rank of the pass, whose slot is compared with the tables before it is used, and nobody writes them now.
            unsafe {
                let Some(i) = usize::try_from(p.slot.add(rank).read()).ok().filter(|&i| i < n) else { continue };
                if p.verdict.add(rank).read() != STAGED {
                    continue;
                }
                let (part, row) = ((*self.seats.part.add(i)).load(Relaxed), &*p.row.add(rank));
                a.found[Kind::Drawn as usize] += i32::from(part < 0);
                a.found[Kind::Another as usize] += i32::from(row.slot as usize != i || row.item != part);
                let bone = p.bone.add(i).read();
                let reads = if bone >= 0 { bone as f32 } else { (*(*p.columns).feat.add(i))[1] };
                a.found[Kind::Bones as usize] += i32::from((*p.record.add(i)).feat[1] != reads);
            }
        }
        a.turn += 1;
        if a.turn == SHARES {
            a.turn = 0;
            a.walks += 1;
            a.last = core::mem::take(&mut a.found);
        }
        a.walks
    }

    /// See [`StageAudit::found`].
    pub fn audited(&self, k: usize) -> Option<(&'static str, i32)> {
        self.audit.found(k)
    }
}

#[cfg(test)]
mod tests {
    use alloc::vec::Vec;

    use super::*;
    use crate::alloy::db::stage::Row;
    use crate::alloy::db::stage::tests::World;

    /// Walks every seat once, a frame a share, and says what was found.
    fn walked(w: &mut World, stage: &mut Stage, poses: &Poses) -> Vec<i32> {
        w.rest.frame += SHARES as i32;
        let last = w.rest.frame;
        let mut p = w.pass();
        w.lend(stage);
        for k in 1..=SHARES as i32 {
            p.frame = last - SHARES as i32 + k;
            // SAFETY: a pass of this world, and nobody stages it.
            unsafe { stage.audit(&p, poses) };
        }
        (0..KINDS).map(|k| stage.audited(k).expect("a kind").1).collect()
    }

    #[test]
    fn each_word_that_speaks_of_somebody_else_is_counted_and_no_other() {
        let mut w = World::new();
        let mut poses = Poses::default();
        assert_eq!((poses.take(-2), poses.take(-2)), (Some(0), Some(1)));
        w.seats.books().high.store(4, Relaxed);
        let mut stage = w.over();
        // SAFETY: a slot of the stage, on the one thread there is.
        let settled = |stage: &Stage, i: usize, part: i32, enroll: i32| unsafe {
            let s = &mut *stage.settled().add(i);
            (s.valid, s.part, s.enroll) = (1, part, enroll);
        };
        for i in 0..4 {
            settled(&stage, i, w.seats.tenant(i).0, 0);
            w.bone[i] = -1;
        }
        w.bone[1] = 64;
        for (rank, &i) in w.slot.iter().enumerate() {
            w.row[rank] = Row { slot: i, item: w.seats.tenant(i as usize).0, ..Row::default() };
        }
        assert_eq!(walked(&mut w, &mut stage, &poses), [0; KINDS]);

        settled(&stage, 0, 7, 0);
        assert_eq!(walked(&mut w, &mut stage, &poses), [1, 0, 0, 0, 0, 0, 0], "a row of another part");
        settled(&stage, 0, 7, -1);
        assert_eq!(walked(&mut w, &mut stage, &poses), [0; KINDS], "nobody asks for the last tenant's");
        // SAFETY: as in `settled`.
        unsafe {
            let s = &mut *stage.settled().add(3);
            (s.valid, s.part) = (0, 7);
        }
        assert_eq!(walked(&mut w, &mut stage, &poses), [0; KINDS], "nobody settled there");
        w.bone[1] = 128;
        assert_eq!(walked(&mut w, &mut stage, &poses), [0, 1, 0, 0, 0, 0, 0]);
        poses.give(1);
        w.bone[1] = 64 + 5;
        assert_eq!(walked(&mut w, &mut stage, &poses), [0, 1, 0, 0, 0, 0, 0], "a page inside a slot that was given back");
        w.bone[1] = 5;
        w.seats.name(2, -1, -1);
        (w.full.cast_ok[2], w.bone[2]) = (1, 0);
        assert_eq!(walked(&mut w, &mut stage, &poses), [0, 0, 0, 1, 1, 0, 0], "an empty seat, posed and casting");

        // who is drawn reads the bones the seat has
        (w.full.cast_ok[2], w.bone[2]) = (0, -1);
        w.verdict.fill(0);
        w.record[1].feat[1] = 5.0;
        assert_eq!(walked(&mut w, &mut stage, &poses), [0; KINDS], "posed since its record was written, and not drawn");
        w.verdict[1] = STAGED;
        for (says, found) in [(5.0, 0), (64.0, 1), (0.0, 1)] {
            w.record[1].feat[1] = says;
            assert_eq!(walked(&mut w, &mut stage, &poses), [0, 0, found, 0, 0, 0, 0], "a record that says bone {says}");
        }
        // one that nobody poses says what its column does
        w.bone[1] = -1;
        w.full.feat[1][1] = 7.0;
        for (says, found) in [(7.0, 0), (0.0, 1)] {
            w.record[1].feat[1] = says;
            assert_eq!(walked(&mut w, &mut stage, &poses), [0, 0, found, 0, 0, 0, 0], "{says} for 7");
        }
        w.verdict[1] = 0;
        poses.give(0);
        assert_eq!(walked(&mut w, &mut stage, &poses), [0; KINDS], "who is not posed asks for no slot");
        w.bone[1] = 5;
        assert_eq!(poses.take(-2), Some(0));
        assert_eq!(walked(&mut w, &mut stage, &poses), [0; KINDS], "a slot another holds, and a part that is not drawn");
        assert_eq!(stage.audited(KINDS), None);

        // who is drawn is somebody, with the row that was made for that one
        w.verdict[3] = STAGED;
        let held = w.row[3];
        w.record[3].feat[1] = w.full.feat[3][1];
        assert_eq!(walked(&mut w, &mut stage, &poses), [0; KINDS]);
        for row in [Row { slot: 2, ..held }, Row { item: 9, ..held }] {
            w.row[3] = row;
            assert_eq!(walked(&mut w, &mut stage, &poses), [0, 0, 0, 0, 0, 0, 1]);
        }
        w.row[3] = held;
        w.seats.name(3, -1, -1);
        assert_eq!(walked(&mut w, &mut stage, &poses), [0, 0, 0, 0, 0, 1, 1], "its part is gone, and the pass draws it");
        w.verdict[3] = 0;
        assert_eq!(walked(&mut w, &mut stage, &poses), [0; KINDS]);

        // a second pass of a frame takes no turn
        let (p, turn) = (w.pass(), stage.audit.turn);
        w.lend(&mut stage);
        // SAFETY: as above.
        unsafe { stage.audit(&p, &poses) };
        assert_eq!(stage.audit.turn, turn);
    }
}
