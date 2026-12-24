//! The host's copy of one device buffer, in pages: an area's geometry never has to be moved to make the copy longer.

use alloc::vec;
use alloc::vec::Vec;

/// Records of `stride` elements in pages of `1 << shift` records, so no record crosses a page.
pub struct Mirror<T> {
    stride: usize,
    shift: u32,
    pages: Vec<Vec<T>>,
    /// Elements backed here.
    len: usize,
    /// Elements the device buffer is to hold.
    reserved: usize,
}

impl<T: Copy + Default> Mirror<T> {
    pub fn new(stride: usize, shift: u32) -> Self {
        Self { stride, shift, pages: Vec::new(), len: 0, reserved: 0 }
    }
    pub fn len(&self) -> usize {
        self.len
    }
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    pub fn reserved(&self) -> usize {
        self.reserved
    }
    pub fn stride(&self) -> usize {
        self.stride
    }

    /// Backs `needed` records and reserves `reserved`, which is no less. Only a short last page is ever copied.
    pub fn ensure(&mut self, needed: usize, reserved: usize) {
        debug_assert!(0 < needed && needed <= reserved);
        let per_page = 1usize << self.shift;
        let records = reserved.min(needed.div_ceil(per_page) << self.shift);
        self.reserved = reserved * self.stride;
        if records * self.stride <= self.len {
            return;
        }
        let first = (self.len / self.stride) >> self.shift;
        for p in first..=(records - 1) >> self.shift {
            let len = (records - (p << self.shift)).min(per_page) * self.stride;
            match self.pages.get_mut(p) {
                Some(page) => {
                    // zeroed at once by the allocator, where a resize would write every element
                    let mut longer = vec![T::default(); len];
                    longer[..page.len()].copy_from_slice(page);
                    *page = longer;
                }
                None => self.pages.push(vec![T::default(); len]),
            }
        }
        self.len = records * self.stride;
    }

    /// Lets go of whole pages past `records`, all but one kept for the next arrival, and says how many elements went.
    pub fn trim(&mut self, records: usize) -> usize {
        if records > self.len / self.stride {
            return 0;
        }
        let used = records.div_ceil(1 << self.shift);
        if self.pages.len() < used + 2 {
            return 0;
        }
        self.pages.truncate(if records == 0 { 0 } else { used + 1 });
        let was = self.len;
        self.len = (self.pages.len() << self.shift) * self.stride;
        was - self.len
    }

    /// Up to `n` elements from `record` on, as many as its page still has.
    pub fn segment(&self, record: usize, n: usize) -> &[T] {
        let (page, at) = self.place(record);
        let rest = &self.pages[page][at..];
        &rest[..n.min(rest.len())]
    }
    pub fn segment_mut(&mut self, record: usize, n: usize) -> &mut [T] {
        let (page, at) = self.place(record);
        let rest = &mut self.pages[page][at..];
        let n = n.min(rest.len());
        &mut rest[..n]
    }
    fn place(&self, record: usize) -> (usize, usize) {
        (record >> self.shift, (record & ((1 << self.shift) - 1)) * self.stride)
    }

    pub fn write(&mut self, mut record: usize, mut src: &[T]) {
        while !src.is_empty() {
            let to = self.segment_mut(record, src.len());
            let n = to.len();
            to.copy_from_slice(&src[..n]);
            record += n / self.stride;
            src = &src[n..];
        }
    }
    pub fn read(&self, mut record: usize, mut to: &mut [T]) {
        while !to.is_empty() {
            let from = self.segment(record, to.len());
            to[..from.len()].copy_from_slice(from);
            record += from.len() / self.stride;
            to = &mut to[from.len()..];
        }
    }
    /// The pieces of `records` records from `record` on, page by page.
    pub fn pieces(&self, record: usize, records: usize) -> impl Iterator<Item = (usize, &[T])> {
        let (mut at, mut left) = (record, records);
        core::iter::from_fn(move || {
            if left == 0 {
                return None;
            }
            let piece = self.segment(at, left * self.stride);
            let from = at;
            at += piece.len() / self.stride;
            left -= piece.len() / self.stride;
            Some((from, piece))
        })
    }
    /// The records of `records` from `record` on, one by one.
    pub fn records(&self, record: usize, records: usize) -> impl Iterator<Item = &[T]> {
        self.pieces(record, records).flat_map(|(_, piece)| piece.chunks_exact(self.stride))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Pages of 4 records of 3: hand-counted lengths.
    #[test]
    fn pages_back_only_what_is_placed_and_read_across_their_ends() {
        let mut m = Mirror::<f32>::new(3, 2);
        m.ensure(2, 16);
        assert_eq!((m.reserved(), m.len()), (48, 12));
        m.ensure(15, 16);
        assert_eq!(m.len(), 48);
        let src: Vec<f32> = (1..=18).map(|i| i as f32).collect();
        m.write(2, &src);
        let mut back = vec![0.0; 18];
        m.read(2, &mut back);
        assert_eq!(back, src);
        assert_eq!(m.pieces(2, 6).map(|(at, p)| (at, p.len())).collect::<Vec<_>>(), [(2, 6), (4, 12)]);

        assert_eq!(m.trim(3), 24, "page 0 is in use, page 1 kept, 2 and 3 go");
        assert_eq!((m.len(), m.reserved()), (24, 48));
        assert_eq!(m.trim(3), 0);
        m.ensure(14, 16);
        m.read(2, &mut back);
        assert_eq!((m.len(), &back), (48, &src));
        assert_eq!((m.trim(0), m.len()), (48, 0));
    }

    #[test]
    fn a_short_last_page_grows_and_keeps_what_it_held() {
        let mut m = Mirror::<u16>::new(1, 3);
        m.ensure(2, 5);
        assert_eq!(m.len(), 5);
        m.write(0, &[1, 2, 3, 4, 5]);
        m.ensure(6, 20);
        assert_eq!((m.len(), m.segment(0, 9)), (8, &[1, 2, 3, 4, 5, 0, 0, 0][..]));
    }
}
