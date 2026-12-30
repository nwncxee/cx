//! What of the draw records and of their textures a frame sends to the device.

use alloc::vec::Vec;

/// Textures of a record.
pub const MAPS: usize = 8;
/// Two marked records with at most as many between them go as one run: a run costs more than the records that did not change.
const RECORD_GAP: i32 = 12;
/// The same of the textures, which are a quarter of the size.
const TEXTURE_GAP: i32 = 16;

/// Records that lie together.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Run {
    pub first: i32,
    pub count: i32,
}

/// What every texture's place on the device hangs on.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Keys {
    /// Which table of the device this is: a new one is empty.
    pub table: i64,
    /// Moves when a texture gets another place.
    pub moved: i64,
    /// The place of what a record without a picture samples, one whose picture waits for room, and one without another map.
    pub white: u32,
    pub clear: u32,
    pub none: u32,
}

/// A record's textures as they were when all of them had a place.
#[derive(Clone, Copy, Default)]
struct Known {
    names: [u32; MAPS],
    /// The turn it was in; none is 0.
    turn: u32,
}

#[derive(Default)]
pub struct Sends {
    /// By record, the place of each of its textures.
    places: Vec<[u32; MAPS]>,
    known: Vec<Known>,
    keys: Keys,
    /// Moves with the keys.
    turn: u32,
    marked: Vec<i32>,
    records: Vec<Run>,
    textures: Vec<Run>,
}

/// `at` joins the last run when at most `gap` records lie between, or begins another.
fn join(runs: &mut Vec<Run>, at: i32, gap: i32) {
    match runs.last_mut() {
        Some(r) if at <= r.first + r.count + gap => r.count = at + 1 - r.first,
        _ => runs.push(Run { first: at, count: 1 }),
    }
}

impl Sends {
    pub fn places(&self) -> &[[u32; MAPS]] {
        &self.places
    }

    /// The runs of records to send, and those of textures.
    pub fn runs(&self) -> (&[Run], &[Run]) {
        (&self.records, &self.textures)
    }

    /// Nothing is known of any table.
    pub fn forget(&mut self) {
        *self = Self::default();
    }

    /// Plans what goes of the first `names.len()` records when those in `marked` changed, or `all` did: `names` is what each samples, and
    /// `place` where a texture is, 0 for one that waits for room. True when everything goes, and no run is listed.
    pub fn plan(&mut self, keys: Keys, marked: &[i32], all: bool, names: &[[u32; MAPS]], mut place: impl FnMut(u32) -> u32) -> bool {
        let n = names.len();
        if keys.table != self.keys.table || self.places.len() < n {
            self.places.clear();
            self.places.resize(n, [0; MAPS]);
            // what was known was of the places before
            self.known.clear();
            self.known.resize(n, Known::default());
        }
        if keys != self.keys || self.turn == 0 {
            self.keys = keys;
            self.turn = self.turn.wrapping_add(1);
            if self.turn == 0 {
                self.known.fill(Known::default());
                self.turn = 1;
            }
        }
        self.records.clear();
        self.textures.clear();
        self.marked.clear();
        if !all {
            self.marked.extend(marked.iter().filter(|&&i| usize::try_from(i).is_ok_and(|i| i < n)));
            if !self.marked.is_sorted() {
                self.marked.sort_unstable();
            }
            self.marked.dedup();
        }
        if all || self.marked.len() * 2 > n {
            for i in 0..n {
                self.look(i, &names[i], &mut place);
            }
            return true;
        }
        for k in 0..self.marked.len() {
            let at = self.marked[k];
            join(&mut self.records, at, RECORD_GAP);
            if self.look(at as usize, &names[at as usize], &mut place) {
                join(&mut self.textures, at, TEXTURE_GAP);
            }
        }
        false
    }

    /// Whether a place of record `i`'s textures is another than the device has.
    #[inline]
    fn look(&mut self, i: usize, names: &[u32; MAPS], place: &mut impl FnMut(u32) -> u32) -> bool {
        let known = &mut self.known[i];
        if known.turn == self.turn && known.names == *names {
            return false;
        }
        let (mut other, mut waits) = (false, false);
        for (k, (&name, to)) in names.iter().zip(&mut self.places[i]).enumerate() {
            let mut at = if name != 0 { place(name) } else { 0 };
            waits |= name != 0 && at == 0;
            if at == 0 {
                at = match k {
                    0 if name != 0 => self.keys.clear,
                    0 => self.keys.white,
                    _ => self.keys.none,
                };
            }
            other |= *to != at;
            *to = at;
        }
        *known = if waits { Known::default() } else { Known { names: *names, turn: self.turn } };
        other
    }
}

#[cfg(test)]
mod tests;
