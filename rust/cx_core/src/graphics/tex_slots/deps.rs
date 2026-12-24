//! The parts that wait for a texture: per slot a list of part numbers in one pool, so an arrival walks its own list.

use alloc::vec::Vec;

/// Edges the pool starts with and may grow to.
pub const FIRST_EDGES: usize = 1 << 16;
pub const MAX_EDGES: usize = 1 << 20;

/// Pairs already in a list. Open addressing over a power of two at least twice the count; an entry leaves by moving
/// the ones behind it up, so no marker of a removed one is ever left.
#[derive(Default)]
struct Pairs {
    at: Vec<u64>,
    n: usize,
}

impl Pairs {
    fn home(&self, key: u64) -> usize {
        ((key ^ (key >> 29)).wrapping_mul(0x9E37_79B9_7F4A_7C15) >> 32) as usize & (self.at.len() - 1)
    }

    /// False when it was there. A pair is never 0: slot 0 is no slot.
    fn add(&mut self, key: u64) -> bool {
        if (self.n + 1) * 2 > self.at.len() {
            let grown = (self.at.len() * 2).max(1024);
            let was = core::mem::replace(&mut self.at, alloc::vec![0; grown]);
            for k in was.into_iter().filter(|k| *k != 0) {
                let b = self.find(k);
                self.at[b] = k;
            }
        }
        let b = self.find(key);
        if self.at[b] == key {
            return false;
        }
        self.at[b] = key;
        self.n += 1;
        true
    }

    /// Where `key` is, or the empty place it would take.
    fn find(&self, key: u64) -> usize {
        let mut b = self.home(key);
        while self.at[b] != 0 && self.at[b] != key {
            b = (b + 1) & (self.at.len() - 1);
        }
        b
    }

    fn remove(&mut self, key: u64) {
        if self.n == 0 {
            return;
        }
        let (mut hole, mask) = (self.find(key), self.at.len() - 1);
        if self.at[hole] == 0 {
            return;
        }
        self.n -= 1;
        let mut b = hole;
        loop {
            b = (b + 1) & mask;
            if self.at[b] == 0 {
                break;
            }
            let from_home = b.wrapping_sub(self.home(self.at[b])) & mask;
            if from_home >= (b.wrapping_sub(hole) & mask) {
                self.at[hole] = self.at[b];
                hole = b;
            }
        }
        self.at[hole] = 0;
    }
}

/// The lists. `head` holds an edge plus one, so a zeroed table is one with no edges.
pub struct Deps {
    head: Vec<u32>,
    part: Vec<u32>,
    next: Vec<u32>,
    free: u32,
    seen: Pairs,
}

impl Deps {
    pub fn new(slots: usize) -> Self {
        Self { head: alloc::vec![0; slots], part: Vec::new(), next: Vec::new(), free: 0, seen: Pairs::default() }
    }

    fn key(slot: usize, part: u32) -> u64 {
        (slot as u64) << 32 | u64::from(part)
    }

    /// Notes that `part` waits for `slot`, once. False when the pool is full.
    pub fn add(&mut self, slot: usize, part: u32) -> bool {
        if self.part.capacity() == 0 {
            self.part.reserve_exact(FIRST_EDGES);
            self.next.reserve_exact(FIRST_EDGES);
        }
        if !self.seen.add(Self::key(slot, part)) {
            return true;
        }
        let e = if self.free != 0 {
            let e = self.free;
            self.free = self.next[e as usize - 1];
            self.part[e as usize - 1] = part;
            self.next[e as usize - 1] = self.head[slot];
            e
        } else {
            if self.part.len() >= MAX_EDGES {
                self.seen.remove(Self::key(slot, part));
                return false;
            }
            self.part.push(part);
            self.next.push(self.head[slot]);
            self.part.len() as u32
        };
        self.head[slot] = e;
        true
    }

    /// Ends `slot`'s list, handing out each part, the last one noted first.
    pub fn take(&mut self, slot: usize, mut told: impl FnMut(u32)) {
        let mut e = core::mem::take(&mut self.head[slot]);
        while e != 0 {
            let k = e as usize - 1;
            let (next, part) = (self.next[k], self.part[k]);
            self.seen.remove(Self::key(slot, part));
            told(part);
            self.next[k] = self.free;
            self.free = e;
            e = next;
        }
    }

    /// The parts that wait for `slot`, the last one noted first.
    pub fn of(&self, slot: usize) -> impl Iterator<Item = u32> + '_ {
        let mut e = self.head[slot];
        core::iter::from_fn(move || {
            let k = (e as usize).checked_sub(1)?;
            e = self.next[k];
            Some(self.part[k])
        })
    }

    /// Edges in some list.
    pub fn edges(&self) -> usize {
        self.seen.n
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::collections::BTreeMap;

    #[test]
    fn lists_match_a_model_through_adds_and_ends() {
        let (mut deps, mut model) = (Deps::new(8), BTreeMap::<usize, Vec<u32>>::new());
        let mut seed = 7u32;
        for step in 0..if cfg!(miri) { 600 } else { 40_000 } {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let (slot, part) = (1 + (seed >> 8) as usize % 7, (seed >> 16) % 97);
            let list = model.entry(slot).or_default();
            if seed >> 28 == 0 {
                let mut told = Vec::new();
                deps.take(slot, |p| told.push(p));
                list.reverse();
                assert_eq!(told, core::mem::take(list), "step {step}");
            } else {
                assert!(deps.add(slot, part));
                if !list.contains(&part) {
                    list.push(part);
                }
            }
        }
        assert_eq!(deps.edges(), model.values().map(Vec::len).sum::<usize>());
        for (slot, list) in &model {
            assert!(deps.of(*slot).eq(list.iter().rev().copied()));
        }
        assert!(deps.part.len() <= 7 * 97, "ended lists gave no edge back");
    }

    #[test]
    #[cfg_attr(miri, ignore = "a million edges")]
    fn a_full_pool_refuses_and_takes_again_once_a_list_ends() {
        let mut deps = Deps::new(3);
        for p in 0..MAX_EDGES as u32 {
            assert!(deps.add(1, p));
        }
        assert!(!deps.add(2, 5) && !deps.add(2, 5) && deps.of(2).next().is_none());
        deps.take(1, |_| {});
        assert!(deps.add(2, 5) && deps.edges() == 1);
    }
}
