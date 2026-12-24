//! Looks for ids that outlived their record: a share of the live rows a frame, over every column that holds ids
//! ([`Column::names`]), so the whole database is walked about once a second. It counts and changes nothing. A dead id
//! is no fault by itself, since whoever reads one asks first; a count that grows is somebody never letting go.
//!
//! [`Column::names`]: cx_core::alloy::db::scene_columns::Column::names

extern crate alloc;

use alloc::vec::Vec;

use cx_core::alloy::db::scene_columns::{COLUMNS, SceneTable};

use super::scene::SceneState;
use super::scene_tables::SceneRows;

/// Calls one pass over the database takes.
pub const AUDIT_SHARE: usize = 64;

struct Named {
    at: *const u32,
    of: SceneTable,
    names: SceneTable,
}

/// Dead ids by column, of the last finished pass and of the one under way.
pub struct SceneAudit {
    named: Vec<Named>,
    turn: usize,
    found: Vec<i32>,
    last: Vec<i32>,
    passes: i64,
}

impl SceneAudit {
    pub(super) fn new(columns: &[*mut u8]) -> Self {
        let named: Vec<Named> = COLUMNS
            .iter()
            .zip(columns)
            .filter_map(|(c, &at)| Some(Named { at: at.cast_const().cast(), of: c.table, names: c.names? }))
            .collect();
        let none = alloc::vec![0; named.len()];
        Self { turn: 0, found: none.clone(), last: none, passes: 0, named }
    }

    /// Walks one share of the rows, and closes the pass after the last.
    ///
    /// # Safety
    /// On the game thread; `tables` are live.
    unsafe fn step(&mut self, tables: &[*mut SceneRows; 6]) {
        let share = |high: usize, k: usize| high * k / AUDIT_SHARE;
        for (c, found) in self.named.iter().zip(&mut self.found) {
            // SAFETY: the caller's; nothing below changes a table.
            let (rows, names) = unsafe { (&*tables[c.of as usize], &*tables[c.names as usize]) };
            for i in share(rows.high(), self.turn).max(1)..share(rows.high(), self.turn + 1) {
                if rows.live_at(i) {
                    // SAFETY: a column of one id a row, and `i` is a row.
                    let id = unsafe { c.at.add(i).read() };
                    *found += i32::from(id != 0 && !names.valid(id));
                }
            }
        }
        self.turn += 1;
        if self.turn == AUDIT_SHARE {
            self.turn = 0;
            self.passes += 1;
            core::mem::swap(&mut self.last, &mut self.found);
            self.found.fill(0);
        }
    }
}

impl SceneState {
    /// One share of the audit; returns the passes finished so far.
    ///
    /// # Safety
    /// On the game thread, in no other call on the scene.
    pub unsafe fn audit(&self) -> i64 {
        // SAFETY: the caller's; the audit lives as long as the process.
        let all = unsafe { &mut *self.audit };
        // SAFETY: the caller's.
        unsafe { all.step(&self.tables) };
        all.passes
    }

    /// Dead ids the last finished pass found in the `k`th column that holds ids, and that column's place in the list;
    /// `None` past the last.
    ///
    /// # Safety
    /// As [`Self::audit`].
    pub unsafe fn audited(&self, k: usize) -> Option<(usize, i32)> {
        // SAFETY: as in `audit`.
        let found = *unsafe { &*self.audit }.last.get(k)?;
        let at = COLUMNS.iter().enumerate().filter(|(_, c)| c.names.is_some()).nth(k)?.0;
        Some((at, found))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pass_finds_every_dead_id_of_a_live_row_once() {
        let tables: [*mut SceneRows; 6] = core::array::from_fn(|_| SceneRows::loose(300));
        let mut scene_of = alloc::vec![0u32; 300];
        // SAFETY: the tables and the column live to the end of the test, which is one thread.
        unsafe {
            let (scenes, objects) = (tables[SceneTable::Scenes as usize], tables[SceneTable::Objects as usize]);
            let (gone, stays) = ((*scenes).alloc(), (*scenes).alloc());
            (*scenes).free(gone);
            let ids: Vec<u32> = (1..200).map(|_| (*objects).alloc()).collect();
            for i in 1..200 {
                scene_of[i] = [gone, stays, 0][i % 3];
                if i % 6 == 0 {
                    (*objects).free(ids[i - 1]);
                }
            }
            scene_of[250] = gone;
            let named = alloc::vec![Named { at: scene_of.as_ptr(), of: SceneTable::Objects, names: SceneTable::Scenes }];
            let mut audit = SceneAudit { named, turn: 0, found: alloc::vec![0], last: alloc::vec![0], passes: 0 };
            for pass in 1..=2 {
                for k in 0..AUDIT_SHARE {
                    assert_eq!(audit.passes, pass - 1, "closed early, at share {k}");
                    audit.step(&tables);
                }
                // 66 rows hold it and every other one of those is dead itself; the one past the bound is not asked
                assert_eq!((audit.passes, audit.last[0], audit.found[0]), (pass, 33, 0));
            }
            for t in tables {
                SceneRows::drop_loose(t);
            }
        }
    }
}
