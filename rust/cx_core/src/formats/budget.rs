//! What reading one untrusted file may take: bytes of memory and steps of work, from one [`Budget`] that everything the
//! reader does charges. Memory is charged by what is asked of the allocator and not given back, so what is alive never
//! passes the budget, and asking for it is itself counted as work. Memory the machine does not have is an answer here
//! and never an abort.

use core::cell::Cell;

use alloc::boxed::Box;
use alloc::vec::Vec;

#[cfg(verus_keep_ghost)]
use vstd::prelude::*;

/// Why a budget said no.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Short {
    /// More bytes than the budget has.
    Bytes,
    /// More steps than the budget has.
    Steps,
    /// The machine has no memory for it.
    Memory,
}

/// The bytes and steps left. A step is what a desktop core does in some two nanoseconds; whoever charges one says what
/// its work costs where nothing it touches is in a cache.
pub struct Budget {
    bytes: Cell<u64>,
    steps: Cell<u64>,
}

/// What an allocation takes beside its bytes, and the least one takes.
const CHUNK: u64 = 16;
const LEAST_CHUNK: u64 = 32;

/// Bytes a step fills: fresh memory comes page by page from the system, and what it holds is written once.
const BYTES_PER_STEP: u64 = 4;

/// What one more element on a list costs.
const PUSH: u64 = 1;

#[cfg(verus_keep_ghost)]
verus! {
    #[verifier::external_type_specification]
    pub struct ExShort(Short);

    #[verifier::external_type_specification]
    #[verifier::external_body]
    pub struct ExBudget(Budget);
}

impl Budget {
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub const fn new(bytes: u64, steps: u64) -> Budget {
        Budget { bytes: Cell::new(bytes), steps: Cell::new(steps) }
    }

    /// A budget nothing of this world passes, for what is no file's to size.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub const fn endless() -> Budget {
        Budget::new(u64::MAX, u64::MAX)
    }

    /// The bytes and the steps left.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn left(&self) -> (u64, u64) {
        (self.bytes.get(), self.steps.get())
    }

    /// Counts `n` steps of work whose length the file decides.
    #[inline]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true), verifier::external_body)]
    pub fn steps(&self, n: u64) -> Result<(), Short> {
        match self.steps.get().checked_sub(n) {
            Some(left) => {
                self.steps.set(left);
                Ok(())
            }
            None => {
                self.steps.set(0);
                Err(Short::Steps)
            }
        }
    }

    /// Counts `count` times `each` bytes, and the work of filling them.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r => ensures true), verifier::external_body)]
    pub fn bytes(&self, count: usize, each: usize) -> Result<(), Short> {
        let n = (count as u64).saturating_mul(each as u64);
        match self.bytes.get().checked_sub(n) {
            Some(left) => self.bytes.set(left),
            None => {
                self.bytes.set(0);
                return Err(Short::Bytes);
            }
        }
        self.steps(n / BYTES_PER_STEP)
    }

    /// Refuses at once what `count` lists of `each` bytes will be refused for before the last, and charges nothing: each
    /// is charged when it is made, which may be long work apart.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn fits(&self, count: usize, each: usize) -> Result<(), Short> {
        if (count as u64).saturating_mul(each as u64) > self.bytes.get() { Err(Short::Bytes) } else { Ok(()) }
    }

    /// Makes `v` hold `to` elements without growing again. The charge comes first: a size the budget refuses is never
    /// asked of the allocator.
    #[cold]
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    fn grow<T>(&self, v: &mut Vec<T>, to: usize) -> Result<(), Short> {
        let each = size_of::<T>();
        let small = LEAST_CHUNK.saturating_sub((to as u64).saturating_mul(each as u64));
        // all of the new room: the old is let go of only when the new one is filled
        let bytes = to.checked_mul(each).and_then(|n| n.checked_add(small.max(CHUNK) as usize));
        self.bytes(1, bytes.unwrap_or(usize::MAX))?;
        v.try_reserve_exact(to - v.len()).map_err(|_| Short::Memory)
    }

    /// Room in `v` for `more` elements and no more than that.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            final(v)@ == old(v)@,
    ), verifier::external_body)]
    pub fn reserve<T>(&self, v: &mut Vec<T>, more: usize) -> Result<(), Short> {
        if v.capacity() - v.len() < more {
            self.grow(v, v.len().checked_add(more).ok_or(Short::Bytes)?)?;
        }
        Ok(())
    }

    /// Adds `x` to a list that grows with the file.
    #[inline(always)]
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r.is_ok() ==> final(v)@ == old(v)@.push(x),
            r.is_err() ==> final(v)@ == old(v)@,
    ), verifier::external_body)]
    pub fn push<T>(&self, v: &mut Vec<T>, x: T) -> Result<(), Short> {
        self.steps(PUSH)?;
        if v.len() == v.capacity() {
            self.grow(v, (v.len() * 2).max(4))?;
        }
        v.push(x);
        Ok(())
    }

    /// Room in `v` for `more` elements, and for as many again as it has where it grows: more will come.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn make_room<T>(&self, v: &mut Vec<T>, more: usize) -> Result<(), Short> {
        if v.capacity() - v.len() < more {
            let to = v.len().checked_add(more).ok_or(Short::Bytes)?;
            self.grow(v, to.max(v.len().saturating_mul(2)))?;
        }
        Ok(())
    }

    /// Adds a copy of all of `from`.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn append<T: Copy>(&self, v: &mut Vec<T>, from: &[T]) -> Result<(), Short> {
        self.make_room(v, from.len())?;
        v.extend_from_slice(from);
        Ok(())
    }

    /// `n` times `x`.
    #[cfg_attr(verus_keep_ghost, verus_builtin_macros::verus_spec(r =>
        ensures
            r matches Ok(v) ==> v.len() == n && forall|k: int| 0 <= k < n ==> v@[k] == x,
    ), verifier::external_body)]
    pub fn filled<T: Copy>(&self, n: usize, x: T) -> Result<Vec<T>, Short> {
        let mut v = Vec::new();
        self.reserve(&mut v, n)?;
        v.resize(n, x);
        Ok(v)
    }

    /// `x` in a box of its own.
    #[cfg_attr(verus_keep_ghost, verifier::external_body)]
    pub fn boxed<T>(&self, x: T) -> Result<Box<T>, Short> {
        const { assert!(size_of::<T>() != 0) };
        let mut one = Vec::new();
        self.reserve(&mut one, 1)?;
        one.push(x);
        let one: *mut [T] = Box::into_raw(one.into_boxed_slice());
        // SAFETY: the box of one element just taken apart, which has the layout and the place of the element.
        Ok(unsafe { Box::from_raw(one.cast::<T>()) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_is_charged_by_the_room_it_takes() {
        let b = Budget::new(1000, 1000);
        let mut v: Vec<u64> = Vec::new();
        for i in 0..5 {
            b.push(&mut v, i).unwrap();
        }
        // room for four, then for eight when the fifth came
        let took = 32 + 64 + 2 * CHUNK;
        assert_eq!(b.left(), (1000 - took, 1000 - 5 - took / 4));
        assert_eq!(v, [0, 1, 2, 3, 4]);
        let _one = b.boxed(7u8).unwrap();
        assert_eq!(b.left().0, 1000 - took - LEAST_CHUNK, "a letter takes the least chunk there is");
    }

    #[test]
    fn what_is_refused_is_refused_from_then_on_and_never_asked_for() {
        let b = Budget::new(100, 1000);
        assert_eq!(b.filled(usize::MAX, 0u64).unwrap_err(), Short::Bytes);
        assert_eq!(b.boxed(0u8).unwrap_err(), Short::Bytes);
        let b = Budget::new(1000, 3);
        assert_eq!((b.steps(3), b.steps(1), b.steps(0)), (Ok(()), Err(Short::Steps), Ok(())));
        assert_eq!(b.push(&mut Vec::new(), 0u8).unwrap_err(), Short::Steps);
    }

    #[test]
    #[cfg_attr(miri, ignore = "Miri ends the run at a size it has no memory for")]
    fn memory_there_is_not_is_an_answer() {
        assert_eq!(Budget::endless().filled(isize::MAX as usize, 0u8).unwrap_err(), Short::Memory);
    }
}
