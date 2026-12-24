//! The texels of textures that wait for room on the device: an upload refused for want of it keeps its own here, and an eviction
//! reads its victims' back into here. They go when the texture is back on the device, when its name dies, and with the device.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

/// One texture's levels, each there or still to come, and what the log calls it.
#[derive(Default)]
struct Kept {
    levels: Vec<Option<Vec<u8>>>,
    label: Vec<u8>,
}

impl Kept {
    fn of(mips: usize, label: &[u8]) -> Self {
        Self { levels: (0..mips).map(|_| None).collect(), label: label.into() }
    }
}

/// Room for `n` bytes, or `None` where the system has no memory for them.
fn room(n: usize) -> Option<Vec<u8>> {
    let mut v = Vec::new();
    v.try_reserve_exact(n).ok()?;
    Some(v)
}

/// The owner of all of them, by the texture's name.
#[derive(Default)]
pub struct KeptTexels {
    waiting: BTreeMap<u32, Kept>,
    /// An eviction's victims, while their texels are read back: not kept before the eviction is done with each.
    leaving: BTreeMap<u32, Kept>,
}

impl KeptTexels {
    pub const fn new() -> Self {
        Self { waiting: BTreeMap::new(), leaving: BTreeMap::new() }
    }

    /// `name` waits for room from now on, and its `mips` levels are to come.
    pub fn wait(&mut self, name: u32, mips: usize, label: &[u8]) {
        self.waiting.insert(name, Kept::of(mips, label));
    }

    /// Takes a copy of a level's texels. False when `name` does not wait, has no such level, or there is no memory.
    pub fn keep(&mut self, name: u32, level: usize, texels: &[u8]) -> bool {
        let Some(to) = self.waiting.get_mut(&name).and_then(|k| k.levels.get_mut(level)) else { return false };
        let Some(mut copy) = room(texels.len()) else { return false };
        copy.extend_from_slice(texels);
        *to = Some(copy);
        true
    }

    /// Room for one level of a victim, to read its texels into; `None` where there is no memory for it.
    pub fn leave(&mut self, name: u32, mips: usize, level: usize, bytes: usize) -> Option<&mut [u8]> {
        let kept = self.leaving.entry(name).or_insert_with(|| Kept::of(mips, &[]));
        let to = kept.levels.get_mut(level)?;
        let mut blank = room(bytes)?;
        blank.resize(bytes, 0);
        *to = Some(blank);
        to.as_deref_mut()
    }

    /// These victims are freed and wait for room; the others are still being read.
    pub fn freed(&mut self, names: &[u32]) {
        for name in names {
            if let Some(k) = self.leaving.remove(name) {
                self.waiting.insert(*name, k);
            }
        }
    }

    /// The eviction is over: what was read of victims it did not free goes.
    pub fn left(&mut self) {
        self.leaving.clear();
    }

    /// The label and levels of a texture that waits.
    pub fn of(&self, name: u32) -> Option<(&[u8], &[Option<Vec<u8>>])> {
        self.waiting.get(&name).map(|k| (&k.label[..], &k.levels[..]))
    }

    pub fn drop_of(&mut self, name: u32) {
        self.waiting.remove(&name);
    }

    pub fn clear(&mut self) {
        self.waiting.clear();
        self.leaving.clear();
    }

    /// The bytes kept, and under how many names.
    pub fn sums(&self) -> (usize, usize) {
        let all = self.waiting.values().chain(self.leaving.values());
        (all.flat_map(|k| k.levels.iter().flatten()).map(Vec::len).sum(), self.waiting.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn texels_wait_until_their_name_is_done_with() {
        let mut k = KeptTexels::new();
        assert!(!k.keep(5, 0, &[1]));
        k.wait(5, 2, b"tex a");
        assert!(k.keep(5, 0, &[1, 2]) && k.keep(5, 0, &[3, 4, 5]) && !k.keep(5, 2, &[1]) && !k.keep(6, 0, &[1]));
        let (label, levels) = k.of(5).unwrap();
        assert_eq!((label, levels), (&b"tex a"[..], &[Some(alloc::vec![3, 4, 5]), None][..]));
        assert_eq!(k.sums(), (3, 1));
        k.wait(5, 1, b"another");
        assert_eq!((k.sums(), k.of(5).unwrap().1.len()), ((0, 1), 1), "a name taken again starts over");
        k.drop_of(5);
        assert!(k.of(5).is_none());
    }

    #[test]
    fn a_victim_waits_only_once_it_was_freed() {
        let mut k = KeptTexels::new();
        for name in [1, 2] {
            k.leave(name, 2, 0, 4).unwrap().fill(name as u8);
            assert!(k.leave(name, 2, 1, 1).is_some() && k.leave(name, 2, 2, 1).is_none());
        }
        assert!(k.of(1).is_none() && k.sums() == (10, 0));
        k.freed(&[9]);
        assert_eq!(k.sums(), (10, 0), "the rest are still being read");
        k.freed(&[1]);
        k.left();
        assert_eq!((k.of(1).unwrap().1[0].as_deref(), k.of(2).is_none(), k.sums()), (Some(&[1; 4][..]), true, (5, 1)));
        k.leave(3, 1, 0, 8);
        k.left();
        assert_eq!(k.sums(), (5, 1), "a refused eviction keeps nothing");
        k.leave(3, 1, 0, 8);
        k.clear();
        assert_eq!(k.sums(), (0, 0));
    }

    #[test]
    fn no_memory_is_a_no() {
        let mut k = KeptTexels::new();
        assert!(k.leave(1, 1, 0, usize::MAX).is_none());
        k.left();
        assert_eq!(k.sums(), (0, 0));
    }
}
