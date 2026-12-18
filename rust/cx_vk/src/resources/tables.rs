//! Generation-checked id tables over `cx_core`'s verified `HandleTable`.
//!
//! An id is `(generation << 20) | slot`-shaped as `HandleTable` defines. Removing an id bumps its slot's
//! generation at once, so a stale id (removed, or its slot reused) fails to resolve until that slot has been
//! reused 4095 times: the generation is 12 bits and wraps past its top value back to 1, and freed slots are
//! handed out last-freed first, so a create/destroy loop can cycle one slot. An id kept across that many
//! reuses of its slot resolves to whatever holds the slot then; nothing here holds an id that long, and a
//! caller must not either. A destroyed buffer is the one entry that stays in its table past its destroy, by
//! design: it is removed at its retire (`retire::bury`), so a list recorded before the destroy still resolves it.

use alloc::vec::Vec;
use cx_core::graphics::rhi::handles::{HandleTable, INDEX_BITS, INDEX_MASK};

/// A table of `T` by `u32` id.
pub struct Table<T> {
    pub(crate) ids: HandleTable,
    pub(crate) slots: Vec<Option<T>>,
}

impl<T> Table<T> {
    /// An empty table.
    pub fn new() -> Self {
        Self { ids: HandleTable::new(), slots: Vec::new() }
    }

    /// Stores `v`; its id, or `v` back when every slot is taken (the caller frees what `v` owns).
    pub fn try_add(&mut self, v: T) -> Result<u32, T> {
        let id = self.ids.add();
        if id == 0 {
            return Err(v);
        }
        let slot = (id & INDEX_MASK) as usize;
        if slot >= self.slots.len() {
            self.slots.resize_with(slot + 1, || None);
        }
        self.slots[slot] = Some(v);
        Ok(id)
    }

    /// Stores `v`; its id (never 0), or 0 when every slot is taken (`v` dropped: use [`Table::try_add`] for
    /// values owning GPU objects).
    pub fn add(&mut self, v: T) -> u32 {
        self.try_add(v).unwrap_or(0)
    }

    /// The value for `id`, or `None` when stale.
    pub fn get(&self, id: u32) -> Option<&T> {
        let slot = self.ids.try_get(id);
        if slot < 0 {
            return None;
        }
        self.slots.get(slot as usize).and_then(Option::as_ref)
    }

    /// As [`Table::get`], mutable.
    pub fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        let slot = self.ids.try_get(id);
        if slot < 0 {
            return None;
        }
        self.slots.get_mut(slot as usize).and_then(Option::as_mut)
    }

    /// Removes and returns the value; `id` is stale afterwards.
    pub fn remove(&mut self, id: u32) -> Option<T> {
        let slot = self.ids.remove(id);
        if slot < 0 {
            return None;
        }
        self.slots.get_mut(slot as usize).and_then(Option::take)
    }

    /// Live entries.
    pub fn len(&self) -> usize {
        self.ids.count()
    }

    /// No live entries.
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The live id of slot `slot` (its current generation).
    fn id_of(&self, slot: usize) -> u32 {
        (self.ids.slot_gen[slot] << INDEX_BITS) | slot as u32
    }

    /// Visits every live value (close, memory reports).
    pub fn for_each(&self, mut f: impl FnMut(u32, &T)) {
        for (slot, v) in self.slots.iter().enumerate() {
            if let Some(v) = v {
                f(self.id_of(slot), v);
            }
        }
    }

    /// As [`Table::for_each`], mutable.
    pub fn for_each_mut(&mut self, mut f: impl FnMut(u32, &mut T)) {
        for slot in 0..self.slots.len() {
            let id = self.id_of(slot);
            if let Some(v) = self.slots[slot].as_mut() {
                f(id, v);
            }
        }
    }

    /// Appends every live id to `out` (close walks a snapshot while removing).
    pub fn ids_into(&self, out: &mut Vec<u32>) {
        for (slot, v) in self.slots.iter().enumerate() {
            if v.is_some() {
                out.push(self.id_of(slot));
            }
        }
    }
}

impl<T> Default for Table<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn add_get_remove_and_stale() {
        let mut t: Table<u32> = Table::new();
        let a = t.add(7);
        let b = t.add(9);
        assert!(a != 0 && b != 0 && a != b);
        assert_eq!(t.get(a), Some(&7));
        assert_eq!(t.len(), 2);
        assert_eq!(t.remove(a), Some(7));
        assert_eq!(t.get(a), None);
        assert_eq!(t.remove(a), None);
        // The reused slot gets a new generation; the old id stays stale.
        let c = t.add(11);
        assert_eq!(c & INDEX_MASK, a & INDEX_MASK);
        assert_ne!(c, a);
        assert_eq!(t.get(a), None);
        assert_eq!(t.get(c), Some(&11));
        assert_eq!(t.get(0), None);
    }

    #[test]
    fn for_each_sees_live_ids() {
        let mut t: Table<u32> = Table::new();
        let ids: Vec<u32> = (0..40).map(|v| t.add(v)).collect();
        for id in ids.iter().step_by(2) {
            t.remove(*id);
        }
        let mut seen = Vec::new();
        t.for_each(|id, v| seen.push((id, *v)));
        assert_eq!(seen.len(), 20);
        for (id, v) in seen {
            assert_eq!(t.get(id), Some(&v));
        }
        t.for_each_mut(|_, v| *v += 100);
        let mut all = Vec::new();
        t.ids_into(&mut all);
        assert_eq!(all.len(), 20);
        assert!(all.iter().all(|id| *t.get(*id).unwrap_or(&0) >= 100));
    }
}
