//! The palette rows each draw record's shader reads: five words of ten rows and a word that says what they are for. All of them
//! go to the GPU together, or, while nobody has ever worn a colour, one record's worth of zeros.
//!
//! A stage worker only asks ([`Colours::holds`], through a shared borrow); the game thread writes once no worker runs.

use alloc::boxed::Box;
use alloc::vec::Vec;
use core::cell::UnsafeCell;

use crate::alloy::assets::tables::{PLT_LAYERS, PLT_WORDS_PER_RECORD, plt_pack_record_words};

/// Words of a record, and which of them says what the rows are for: 0 when nobody reads them.
const WORDS: usize = PLT_WORDS_PER_RECORD;
const FLAG: usize = WORDS - 1;

pub type Rows = [u16; PLT_LAYERS];

/// Who reads the rows of a record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum For {
    /// Its diffuse, which is layered.
    Diffuse,
    /// A content stage, off an ordinary diffuse.
    Stage,
}

/// Where C# finds it, rewritten by every call that moves one of these. The words never move.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct ColourView {
    pub words: *const u32,
    /// Words there are, and words the GPU's buffer has.
    pub len: i32,
    pub sent: i32,
    /// Times they were sent: the frame sends them again when this moved.
    pub sends: i64,
    /// Records written, and records asked for by a part whose object was gone.
    pub writes: i64,
    pub orphans: i64,
}

pub struct Colours {
    /// Cells, because C# reads them between calls.
    words: Vec<UnsafeCell<u32>>,
    /// Somebody has worn a colour.
    worn: bool,
    /// A record was written since the last send.
    unsent: bool,
    sent: usize,
    sends: i64,
    writes: i64,
    orphans: i64,
}

impl Colours {
    pub fn new(records: usize) -> Box<Self> {
        let words = (0..records * WORDS).map(|_| UnsafeCell::new(0)).collect();
        Box::new(Self { words, worn: false, unsent: false, sent: 0, sends: 0, writes: 0, orphans: 0 })
    }

    pub fn view(&self) -> ColourView {
        ColourView {
            words: self.words.as_ptr().cast(),
            len: self.words.len() as i32,
            sent: self.sent as i32,
            sends: self.sends,
            writes: self.writes,
            orphans: self.orphans,
        }
    }

    fn word(&self, slot: usize, k: usize) -> Option<u32> {
        // SAFETY: written through `&mut self` alone.
        self.words.get(slot.checked_mul(WORDS)?.checked_add(k)?).map(|w| unsafe { *w.get() })
    }

    /// Does anybody read the rows of record `slot`?
    pub fn read(&self, slot: usize) -> bool {
        self.word(slot, FLAG).is_some_and(|w| w != 0)
    }

    /// Does record `slot` hold what [`Self::stage`] would write: `rows` for that reader, or nothing? One past the table does.
    pub fn holds(&self, slot: usize, rows: Option<(&Rows, For)>) -> bool {
        let Some((rows, by)) = rows else { return !self.read(slot) };
        let want = pack(rows, by);
        // the reader first: most who are not up to date have another one
        (0..WORDS).rev().all(|k| self.word(slot, k).is_none_or(|w| w == want[k]))
    }

    /// Writes the rows of record `slot`, or that nobody reads them: those are left as they are.
    pub fn stage(&mut self, slot: usize, rows: Option<(&Rows, For)>) {
        let Some(at) = self.words.get_mut(slot.saturating_mul(WORDS)..).and_then(|w| w.first_chunk_mut::<WORDS>()) else { return };
        let mut moved = false;
        let mut put = |k: usize, v: u32| {
            moved |= *at[k].get_mut() != v;
            *at[k].get_mut() = v;
        };
        match rows {
            Some((rows, by)) => pack(rows, by).into_iter().enumerate().for_each(|(k, v)| put(k, v)),
            None => put(FLAG, 0),
        }
        if moved {
            self.worn |= rows.is_some();
            self.unsent = true;
            self.writes += 1;
        }
    }

    /// Record `slot` was asked for by a part whose object is gone: whoever has that row now would lend it a colour.
    pub fn orphan(&mut self, slot: usize) {
        self.orphans += 1;
        self.stage(slot, None);
    }

    /// What was written goes with this frame.
    pub fn send(&mut self) {
        let sent = if self.worn { self.words.len() } else { WORDS.min(self.words.len()) };
        if sent != self.sent || self.unsent {
            self.sent = sent;
            self.sends += 1;
        }
        self.unsent = false;
    }

    /// The buffer went with its device: the next [`Self::send`] sends everything.
    pub fn lost(&mut self) {
        self.sent = 0;
        self.unsent = false;
    }
}

fn pack(rows: &Rows, by: For) -> [u32; WORDS] {
    plt_pack_record_words(rows, false, by == For::Stage).words
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all(c: &Colours) -> Vec<u32> {
        let v = c.view();
        // SAFETY: as C# reads them.
        (0..v.len as usize).map(|k| unsafe { *v.words.add(k) }).collect()
    }

    #[test]
    fn who_wears_what() {
        let mut c = Colours::new(3);
        let rows = [1, 2, 3, 4, 5, 6, 7, 8, 9, 1791];
        c.send();
        assert_eq!((c.view().sent, c.view().sends), (6, 1), "nobody has worn a colour");
        c.send();
        c.stage(0, None);
        c.send();
        assert_eq!((c.view().sends, c.view().writes), (1, 0), "nothing moved");
        assert!(!c.holds(1, Some((&rows, For::Diffuse))) && c.holds(1, None));
        c.stage(1, Some((&rows, For::Diffuse)));
        assert!(c.holds(1, Some((&rows, For::Diffuse))) && !c.holds(1, Some((&rows, For::Stage))) && !c.holds(1, None));
        assert!(c.read(1) && !c.read(0) && !c.read(2));
        assert_eq!(all(&c)[6..12], [0x2_0001, 0x4_0003, 0x6_0005, 0x8_0007, 0x6FF_0009, 1]);
        c.stage(1, Some((&rows, For::Diffuse)));
        c.send();
        assert_eq!((c.view().sent, c.view().sends, c.view().writes), (18, 2, 1));
        c.stage(1, Some((&rows, For::Stage)));
        assert_eq!(all(&c)[11], 4);
        // each row by itself is seen
        for k in 0..10 {
            let mut other = rows;
            other[k] += 1;
            let of = Some((&other, For::Stage));
            assert!(!c.holds(1, of), "row {k}");
            c.stage(1, of);
            assert!(c.holds(1, of) && c.view().writes == 3 + 2 * k as i64, "row {k}");
            c.stage(1, Some((&rows, For::Stage)));
        }
        c.orphan(1);
        assert_eq!((all(&c)[10], all(&c)[11], c.view().orphans), (0x6FF_0009, 0, 1), "the rows stay, nobody reads them");
        assert!(c.holds(1, None));
        c.send();
        c.send();
        assert_eq!((c.view().sent, c.view().sends), (18, 3), "one who wore a colour once is enough");
        c.stage(2, None);
        c.lost();
        c.send();
        assert_eq!((c.view().sent, c.view().sends), (18, 4));
    }

    #[test]
    fn past_the_table_nothing_is_staged() {
        let mut c = Colours::new(1);
        let rows = [7; 10];
        for slot in [1, 2, usize::MAX / WORDS, usize::MAX / WORDS + 1] {
            c.stage(slot, Some((&rows, For::Diffuse)));
            c.stage(slot, None);
        }
        assert!([1, usize::MAX].iter().all(|&s| c.holds(s, Some((&rows, For::Diffuse))) && c.holds(s, None) && !c.read(s)));
        assert_eq!((c.view().writes, all(&c)), (0, alloc::vec![0; 6]));
    }
}
