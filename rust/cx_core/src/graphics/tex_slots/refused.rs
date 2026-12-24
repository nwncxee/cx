//! How long a texture the device had no room for waits before it is read again. Each refusal costs the read and the decode
//! of a whole file, so the wait doubles while nothing changes, and starts anew where the next try has a better chance.

use super::*;

/// The wait after a first refusal, in milliseconds.
pub const RETRY_FIRST_MS: i64 = 1000;
/// The longest wait.
pub const RETRY_MOST_MS: i64 = 60_000;

/// The wait of a file already refused `tries` times.
fn wait_ms(tries: u8) -> i64 {
    (RETRY_FIRST_MS << tries.min(6)).min(RETRY_MOST_MS)
}

/// The slots whose present file was refused and has not loaded since.
pub(super) struct Refused {
    /// How often, for each slot.
    tries: Vec<u8>,
    /// Those with any.
    slots: Vec<usize>,
}

impl Refused {
    pub(super) fn new() -> Self {
        Self { tries: alloc::vec![0; MAX_SLOTS], slots: Vec::new() }
    }

    /// Slot `i` was refused: how long it waits now.
    pub(super) fn wait(&mut self, i: usize) -> i64 {
        let tries = self.tries[i];
        if tries == 0 {
            self.slots.push(i);
        }
        self.tries[i] = tries.saturating_add(1);
        wait_ms(tries)
    }

    /// Slot `i` loaded, or is another file's.
    pub(super) fn forget(&mut self, i: usize) {
        if self.tries[i] != 0 {
            self.tries[i] = 0;
            self.slots.retain(|&s| s != i);
        }
    }
}

impl TexSlots {
    /// There may be room now: every refused texture waits as after its first refusal, counted from its last. None is
    /// tried more often than that, however often this is called.
    pub fn refused_anew(&mut self) {
        let Book { table, refused, .. } = &mut self.book;
        for i in refused.slots.drain(..) {
            let last = wait_ms(refused.tries[i] - 1);
            refused.tries[i] = 0;
            if table.state[i] == STATE_FAILED {
                table.retry_at[i] -= last - RETRY_FIRST_MS;
            }
        }
    }

    #[cfg(test)]
    pub(super) fn refused_now(&self) -> usize {
        self.book.refused.slots.len()
    }
}
