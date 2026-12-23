//! What the shim holds by a handle, per device: a program's block ([`super::fill`]), a dispatch's ([`super::dispatch`]).
//! A handle is the slot in its low word and the entry's serial in its high one, so one that outlives its entry, or is
//! asked of another device, finds nothing.

use alloc::vec::Vec;

/// An entry's handle; 0 is none.
pub type Handle = u64;

struct Entry<T> {
    key: usize,
    serial: u32,
    it: T,
}

/// Entries of several devices by handle.
pub struct Slots<T> {
    serial: u32,
    all: Vec<Option<Entry<T>>>,
}

impl<T> Slots<T> {
    pub const fn new() -> Self {
        Self { serial: 0, all: Vec::new() }
    }

    /// Takes `it`, of the device `key` (0 for a check's).
    pub fn add(&mut self, key: usize, it: T) -> Handle {
        self.serial = self.serial.wrapping_add(1).max(1);
        let slot = self.all.iter().position(Option::is_none).unwrap_or(self.all.len());
        if slot == self.all.len() {
            self.all.push(None);
        }
        self.all[slot] = Some(Entry { key, serial: self.serial, it });
        u64::from(self.serial) << 32 | slot as u64
    }

    fn slot(&mut self, key: usize, h: Handle) -> Option<&mut Option<Entry<T>>> {
        let s = self.all.get_mut((h & 0xFFFF_FFFF) as usize)?;
        s.as_ref().is_some_and(|e| e.key == key && e.serial == (h >> 32) as u32).then_some(s)
    }

    pub fn get(&mut self, key: usize, h: Handle) -> Option<&mut T> {
        Some(&mut self.slot(key, h)?.as_mut()?.it)
    }

    /// False for a handle nothing answers to.
    pub fn remove(&mut self, key: usize, h: Handle) -> bool {
        self.slot(key, h).is_some_and(|s| s.take().is_some())
    }

    /// The device was destroyed, and everything on it with it.
    pub fn forget(&mut self, key: usize) {
        for s in self.all.iter_mut().filter(|s| s.as_ref().is_some_and(|e| e.key == key)) {
            *s = None;
        }
    }
}

impl<T> Default for Slots<T> {
    fn default() -> Self {
        Self::new()
    }
}
