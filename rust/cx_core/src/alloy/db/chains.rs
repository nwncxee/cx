//! Rows found by a key: chains through the rows themselves, so linking one needs no memory.

use alloc::vec::Vec;

/// Doubly linked lists of rows, one to a bucket; a row is in one of them or in none.
#[derive(Default)]
pub struct Chains {
    heads: Vec<i32>,
    next: Vec<i32>,
    prev: Vec<i32>,
}

/// The bucket of `key` among `buckets`, a power of two. Spreads keys that count up.
pub fn bucket(key: u64, buckets: usize) -> usize {
    (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 32) as usize & (buckets - 1)
}

impl Chains {
    /// Empty chains for `rows` rows; None when there is no memory for them.
    pub fn sized(buckets: usize, rows: usize) -> Option<Self> {
        let mut c = Chains::default();
        c.reserve(buckets, rows).then(|| c.resize(buckets, rows))?;
        Some(c)
    }

    /// Room for [`Self::resize`], which then cannot fail.
    pub fn reserve(&mut self, buckets: usize, rows: usize) -> bool {
        [(&mut self.heads, buckets), (&mut self.next, rows), (&mut self.prev, rows)]
            .into_iter()
            .all(|(v, n)| v.try_reserve_exact(n.saturating_sub(v.len())).is_ok())
    }

    /// Takes in more rows and forgets every chain: the caller links again what was in one.
    pub fn resize(&mut self, buckets: usize, rows: usize) {
        self.next.resize(rows, -1);
        self.prev.resize(rows, -1);
        self.heads.clear();
        self.heads.resize(buckets, -1);
    }

    pub fn buckets(&self) -> usize {
        self.heads.len()
    }

    pub fn link(&mut self, b: usize, row: usize) {
        let mut head = self.heads[b];
        self.link_at(&mut head, row);
        self.heads[b] = head;
    }

    pub fn unlink(&mut self, b: usize, row: usize) {
        let mut head = self.heads[b];
        self.unlink_at(&mut head, row);
        self.heads[b] = head;
    }

    /// Links `row` into the chain whose first row the caller keeps in `head`, -1 for an empty one.
    pub fn link_at(&mut self, head: &mut i32, row: usize) {
        (self.prev[row], self.next[row]) = (-1, *head);
        if *head >= 0 {
            self.prev[*head as usize] = row as i32;
        }
        *head = row as i32;
    }

    pub fn unlink_at(&mut self, head: &mut i32, row: usize) {
        let (p, n) = (self.prev[row], self.next[row]);
        if p >= 0 {
            self.next[p as usize] = n;
        } else {
            *head = n;
        }
        if n >= 0 {
            self.prev[n as usize] = p;
        }
        (self.prev[row], self.next[row]) = (-1, -1);
    }

    /// The first row of bucket `b`, and the row behind `row`; -1 for none.
    pub fn head(&self, b: usize) -> i32 {
        self.heads[b]
    }

    pub fn after(&self, row: usize) -> i32 {
        self.next[row]
    }

    /// The rows of bucket `b`, the last linked first.
    pub fn walk(&self, b: usize) -> impl Iterator<Item = usize> + '_ {
        self.walk_from(self.heads[b])
    }

    /// The rows from `row` on.
    pub fn walk_from(&self, row: i32) -> impl Iterator<Item = usize> + '_ {
        let from = |r: i32| usize::try_from(r).ok();
        core::iter::successors(from(row), move |&r| from(self.next[r]))
    }

    /// Uses the link of a row that is in no chain for a list of the caller's own: what stood there, and `to` stands there now.
    pub fn swap_next(&mut self, row: usize, to: i32) -> i32 {
        core::mem::replace(&mut self.next[row], to)
    }
}
