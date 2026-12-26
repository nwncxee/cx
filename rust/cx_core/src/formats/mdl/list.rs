//! The lists a model is made of. One grows only by its [`Budget`], and its elements are handed out as a whole only for the
//! price of a pass over them: a loop in a loop is counted without anyone having to think of it.

use super::Stop;
use crate::formats::budget::Budget;
use alloc::boxed::Box;
use alloc::vec::{IntoIter, Vec};

/// Steps a pass over a list takes for each element, with a little work on it.
const PASS: u64 = 4;

pub struct List<T>(Vec<T>);

impl<T> Default for List<T> {
    fn default() -> Self {
        List(Vec::new())
    }
}

impl<T: core::fmt::Debug> core::fmt::Debug for List<T> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        self.0.fmt(f)
    }
}

/// A test looks at a model for nothing.
#[cfg(test)]
impl<T> core::ops::Deref for List<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.0
    }
}

impl<T> List<T> {
    /// An empty list with room for `n`.
    pub fn room(n: usize, b: &Budget) -> Result<Self, Stop> {
        let mut v = Vec::new();
        b.reserve(&mut v, n)?;
        Ok(List(v))
    }

    /// A list of `iter`'s items.
    pub fn of(iter: impl ExactSizeIterator<Item = T>, b: &Budget) -> Result<Self, Stop> {
        let mut v = List::room(iter.len(), b)?;
        v.extend(iter, b)?;
        Ok(v)
    }

    /// Room for `more` elements and no more than that.
    pub fn reserve(&mut self, more: usize, b: &Budget) -> Result<(), Stop> {
        Ok(b.reserve(&mut self.0, more)?)
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[inline]
    pub fn get(&self, i: usize) -> Option<&T> {
        self.0.get(i)
    }

    #[inline]
    pub fn get_mut(&mut self, i: usize) -> Option<&mut T> {
        self.0.get_mut(i)
    }

    #[inline]
    pub fn last_mut(&mut self) -> Option<&mut T> {
        self.0.last_mut()
    }

    pub fn pop(&mut self) -> Option<T> {
        self.0.pop()
    }

    pub fn truncate(&mut self, n: usize) {
        self.0.truncate(n);
    }

    #[inline]
    pub fn push(&mut self, x: T, b: &Budget) -> Result<(), Stop> {
        Ok(b.push(&mut self.0, x)?)
    }

    /// Adds all of `iter`'s items.
    pub fn extend(&mut self, iter: impl ExactSizeIterator<Item = T>, b: &Budget) -> Result<(), Stop> {
        let n = iter.len();
        b.steps(n as u64)?;
        b.reserve(&mut self.0, n)?;
        // an iterator that says too little does not make the list grow
        self.0.extend(iter.take(n));
        Ok(())
    }

    /// Puts `x` before element `at`.
    pub fn insert(&mut self, at: usize, x: T, b: &Budget) -> Result<(), Stop> {
        self.push(x, b)?;
        if let Some(later) = self.0.get_mut(at..) {
            b.steps(later.len() as u64)?;
            later.rotate_right(1);
        }
        Ok(())
    }

    /// The elements from `at` on, as a list of their own.
    pub fn split_off(&mut self, at: usize, b: &Budget) -> Result<Self, Stop> {
        if at == 0 {
            return Ok(core::mem::take(self));
        }
        let mut v = List::room(self.len().saturating_sub(at), b)?;
        v.0.extend(self.0.drain(at.min(self.0.len())..));
        Ok(v)
    }

    /// All elements, for one pass over them.
    #[inline]
    pub fn all(&self, b: &Budget) -> Result<&[T], Stop> {
        b.steps(self.0.len() as u64 * PASS)?;
        Ok(&self.0)
    }

    /// The same, to change them.
    #[inline]
    pub fn all_mut(&mut self, b: &Budget) -> Result<&mut [T], Stop> {
        b.steps(self.0.len() as u64 * PASS)?;
        Ok(&mut self.0)
    }

    /// The `n` elements from `at` on, for one pass; none where they are not all there.
    #[inline]
    pub fn run(&self, at: usize, n: usize, b: &Budget) -> Result<&[T], Stop> {
        b.steps(n as u64)?;
        Ok(self.0.get(at..).and_then(|v| v.get(..n)).unwrap_or_default())
    }

    /// The elements in `range`, for a search that pays for its looks itself; none where they are not all there.
    #[inline]
    pub fn part(&self, range: core::ops::Range<usize>) -> &[T] {
        self.0.get(range).unwrap_or_default()
    }

    /// The same, to change them.
    #[inline]
    pub fn part_mut(&mut self, range: core::ops::Range<usize>) -> &mut [T] {
        self.0.get_mut(range).unwrap_or_default()
    }

    /// The elements themselves.
    pub fn drain(self, b: &Budget) -> Result<IntoIter<T>, Stop> {
        b.steps(self.0.len() as u64 * PASS)?;
        Ok(self.0.into_iter())
    }

    /// The list as a box, which takes no more memory for one that was given just the room it needs.
    pub fn boxed(self) -> Box<[T]> {
        self.0.into_boxed_slice()
    }

    /// The vector, with room for `n` more, for whoever fills it by hand.
    pub(super) fn room_for(&mut self, n: usize, b: &Budget) -> Result<&mut Vec<T>, Stop> {
        b.make_room(&mut self.0, n)?;
        Ok(&mut self.0)
    }
}

impl<T: Copy> List<T> {
    /// `n` times `x`.
    pub fn filled(n: usize, x: T, b: &Budget) -> Result<Self, Stop> {
        Ok(List(b.filled(n, x)?))
    }

    /// Makes the list `n` long, with `x` for what it is short of.
    pub fn fill_to(&mut self, n: usize, x: T, b: &Budget) -> Result<(), Stop> {
        let more = n.saturating_sub(self.len());
        b.steps(more as u64)?;
        b.reserve(&mut self.0, more)?;
        self.0.resize(n, x);
        Ok(())
    }
}

impl<T: Copy + Default> List<T> {
    /// `n` defaults.
    pub fn zeroed(n: usize, b: &Budget) -> Result<Self, Stop> {
        List::filled(n, T::default(), b)
    }
}
