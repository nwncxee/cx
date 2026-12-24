//! Numbers different things as they come: an open table of the numbers and the hash of each. What is compared is the
//! caller's to keep. The hash is no secret, so a file can be made whose things all want one seat: every seat looked at is
//! charged, also when the table grows.

use super::list::List;
use super::Stop;
use crate::formats::budget::Budget;

const FREE: u32 = u32::MAX;

/// The seats of the first table; twice as many whenever half are taken.
const FIRST: usize = 64;

/// Steps a look at one seat takes, with the hash behind it.
const SEAT: u64 = 4;

/// The hash of a thing by its words.
pub(super) fn hash(words: impl Iterator<Item = u32>) -> u32 {
    let h = words.fold(0x9E37_79B9_7F4A_7C15u64, |h, w| {
        (h ^ u64::from(w)).wrapping_mul(0xFF51_AFD7_ED55_8CCD).rotate_left(31)
    });
    (h ^ (h >> 32)) as u32
}

#[derive(Default)]
pub(super) struct Table {
    seats: List<u32>,
    /// The hash of each number; none for a thing like no other, which takes no seat.
    hashes: List<Option<u32>>,
}

impl Table {
    /// How many things have a number.
    pub fn len(&self) -> usize {
        self.hashes.len()
    }

    /// The number of the thing with this hash that `same` says is it, or where a new one would sit.
    pub fn find(
        &self,
        hash: u32,
        b: &Budget,
        mut same: impl FnMut(usize) -> Result<bool, Stop>,
    ) -> Result<Result<usize, usize>, Stop> {
        let mask = self.seats.len().wrapping_sub(1);
        let mut at = hash as usize & mask;
        while let Some(n) = self.seats.get(at).copied().filter(|n| *n != FREE) {
            b.steps(SEAT)?;
            let n = n as usize;
            if self.hashes.get(n) == Some(&Some(hash)) && same(n)? {
                return Ok(Ok(n));
            }
            at = (at + 1) & mask;
        }
        Ok(Err(at))
    }

    /// Gives a new thing the next number and the seat [`Self::find`] found for it.
    pub fn add(&mut self, hash: u32, seat: usize, b: &Budget) -> Result<usize, Stop> {
        let n = self.len();
        self.hashes.push(Some(hash), b)?;
        if (n + 1) * 2 > self.seats.len() {
            self.grow(b)?;
        } else if let Some(s) = self.seats.get_mut(seat) {
            *s = n as u32;
        }
        Ok(n)
    }

    /// Gives a thing that is like none a number and no seat.
    pub fn add_unlike(&mut self, b: &Budget) -> Result<usize, Stop> {
        self.hashes.push(None, b)?;
        Ok(self.len() - 1)
    }

    fn grow(&mut self, b: &Budget) -> Result<(), Stop> {
        let size = (self.seats.len() * 2).max(FIRST);
        self.seats = List::filled(size, FREE, b)?;
        for (n, hash) in self.hashes.all(b)?.iter().enumerate() {
            let Some(hash) = hash else { continue };
            let mut at = *hash as usize & (size - 1);
            while self.seats.get(at).is_some_and(|s| *s != FREE) {
                b.steps(SEAT)?;
                at = (at + 1) & (size - 1);
            }
            if let Some(s) = self.seats.get_mut(at) {
                *s = n as u32;
            }
        }
        Ok(())
    }
}
