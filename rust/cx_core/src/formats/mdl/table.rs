//! Numbers different things as they come: an open table of the numbers and the hash of each. What is compared is the
//! caller's to keep. The hash is no secret, so a file can be made whose things all want one seat: every seat looked at is
//! charged, also when the table grows.

use super::list::List;
use super::Stop;
use crate::formats::budget::Budget;

const FREE: u32 = u32::MAX;

/// The seats of the first table; twice as many whenever half are taken.
const FIRST: usize = 16;

/// Steps to go to a seat, and to look at the one after it.
const SEAT: u64 = 4;
const NEXT: u64 = 1;

/// Steps it takes to find out that a thing is another one of the same hash. No list has it near: what it is made of is
/// fetched from anywhere in memory, once for nearly nothing in a file nobody made for it.
const OTHER: u64 = 256;

/// The hash of a thing by its words.
pub(super) fn hash(words: impl Iterator<Item = u32>) -> u32 {
    let h = words.fold(0x9E37_79B9_7F4A_7C15u64, |h, w| {
        (h ^ u64::from(w)).wrapping_mul(0xFF51_AFD7_ED55_8CCD).rotate_left(31)
    });
    (h ^ (h >> 32)) as u32
}

#[derive(Default)]
pub(super) struct Table {
    /// The number that sits there, and its hash beside it: the seats passed over are looked at in one go.
    seats: List<(u32, u32)>,
    /// How many things have a number.
    len: usize,
}

impl Table {
    /// The number of the thing with this hash that `same` says is it, or where a new one would sit.
    pub fn find(
        &self,
        hash: u32,
        b: &Budget,
        mut same: impl FnMut(usize) -> Result<bool, Stop>,
    ) -> Result<Result<usize, usize>, Stop> {
        let mask = self.seats.len().wrapping_sub(1);
        let mut at = hash as usize & mask;
        b.steps(SEAT)?;
        while let Some((n, its)) = self.seats.get(at).copied().filter(|s| s.0 != FREE) {
            if its == hash {
                if same(n as usize)? {
                    return Ok(Ok(n as usize));
                }
                b.steps(OTHER)?;
            }
            b.steps(NEXT)?;
            at = (at + 1) & mask;
        }
        Ok(Err(at))
    }

    /// Gives a new thing the next number and the seat [`Self::find`] found for it.
    pub fn add(&mut self, hash: u32, mut seat: usize, b: &Budget) -> Result<usize, Stop> {
        let n = self.add_unlike();
        if self.len * 2 > self.seats.len() {
            self.grow(b)?;
            seat = self.free(hash, b)?;
        }
        if let Some(s) = self.seats.get_mut(seat) {
            *s = (n as u32, hash);
        }
        Ok(n)
    }

    /// Gives a thing that is like none a number and no seat.
    pub fn add_unlike(&mut self) -> usize {
        self.len += 1;
        self.len - 1
    }

    /// The first free seat for `hash`.
    fn free(&self, hash: u32, b: &Budget) -> Result<usize, Stop> {
        let mask = self.seats.len().wrapping_sub(1);
        let mut at = hash as usize & mask;
        b.steps(SEAT)?;
        while self.seats.get(at).is_some_and(|s| s.0 != FREE) {
            b.steps(NEXT)?;
            at = (at + 1) & mask;
        }
        Ok(at)
    }

    fn grow(&mut self, b: &Budget) -> Result<(), Stop> {
        let size = (self.seats.len() * 2).max(FIRST);
        let old = core::mem::replace(&mut self.seats, List::filled(size, (FREE, 0), b)?);
        for (n, hash) in old.drain(b)?.filter(|s| s.0 != FREE) {
            let at = self.free(hash, b)?;
            if let Some(s) = self.seats.get_mut(at) {
                *s = (n, hash);
            }
        }
        Ok(())
    }
}
