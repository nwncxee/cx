//! The content rows' owner: a [`ContentTable`] behind a lock, and beside it the few words a frame asks for.
//!
//! **Threads:** a row is made where its recipe is or its record staged, and read where the block goes to the GPU, which are not
//! the same thread. Each call holds the lock for itself alone, and nothing is asked of C# meanwhile. [`Head`] is read without
//! it: a frame in which no row moved takes no lock.

use core::sync::atomic::{AtomicI32, AtomicI64, Ordering};

use cx_core::alloy::db::content_table::ContentTable;

use crate::platform::thread::OsMutex;

/// What C# reads of the table without its lock.
#[repr(C)]
pub struct Head {
    /// Moves with every edit of a row.
    pub version: AtomicI64,
    /// Moves with what has the rows looked over again though none was edited.
    pub epoch: AtomicI64,
    /// Rows given back since the start.
    pub freed: AtomicI64,
    pub used: AtomicI32,
    pub cap: AtomicI32,
    pub parked: AtomicI32,
}

pub struct Table {
    rows: OsMutex<ContentTable>,
    pub head: Head,
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

impl Table {
    pub fn new() -> Self {
        let rows = ContentTable::new();
        let head = Head {
            version: AtomicI64::new(0),
            epoch: AtomicI64::new(0),
            freed: AtomicI64::new(0),
            used: AtomicI32::new(0),
            cap: AtomicI32::new(rows.cap()),
            parked: AtomicI32::new(0),
        };
        Table { rows: OsMutex::new(rows), head }
    }

    /// Runs `f` on the rows and says in the head what it left.
    pub fn with<R>(&self, f: impl FnOnce(&mut ContentTable) -> R) -> R {
        let mut rows = self.rows.lock();
        let r = f(&mut rows);
        let h = &self.head;
        h.freed.store(rows.freed(), Ordering::Relaxed);
        h.cap.store(rows.cap(), Ordering::Relaxed);
        h.parked.store(rows.parked(), Ordering::Relaxed);
        h.used.store(rows.used(), Ordering::Release);
        h.version.store(rows.version(), Ordering::Release);
        r
    }

    /// Runs `f` on the rows unless another thread is at them, when it gets `None`: it never waits.
    pub fn glance<R>(&self, f: impl FnOnce(Option<&ContentTable>) -> R) -> R {
        f(self.rows.try_lock().as_deref())
    }

    /// The rows are to be looked over again.
    pub fn stir(&self) {
        self.head.epoch.fetch_add(1, Ordering::AcqRel);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One thread makes and frees rows while another copies the block: the copy is whole, and at the end the head says what
    /// there is.
    #[test]
    fn a_copy_is_whole_while_rows_come_and_go() {
        let laps = if cfg!(miri) { 20 } else { 20_000 };
        let t = Table::new();
        std::thread::scope(|s| {
            s.spawn(|| {
                for i in 0..laps {
                    let row = t.with(|r| r.alloc(i % 7, 1)).unwrap();
                    t.with(|r| r.set_palettes(row, i % 7, &[9; 4], 1));
                    t.with(|r| r.free(row, i % 7));
                    t.stir();
                }
            });
            for _ in 0..laps {
                let block = t.with(|r| {
                    let (bytes, rows) = r.snapshot_size();
                    let mut block = vec![0; bytes];
                    r.snapshot(&mut block);
                    assert_eq!(block[0] as usize, rows);
                    block
                });
                let pal = block.get(16..48).filter(|_| block.len() > 32).unwrap_or(&[0; 32]);
                assert!(pal.iter().all(|&b| b == 0) || pal.chunks(8).all(|h| h[0] == 9), "a row half written");
            }
        });
        let h = &t.head;
        assert_eq!((h.used.load(Ordering::Relaxed), h.freed.load(Ordering::Relaxed), h.epoch.load(Ordering::Relaxed)), (0, laps as i64, laps as i64));
    }
}
