//! Memory that C# reads in place between two calls.

use alloc::vec;
use core::ops::{Deref, DerefMut};

/// A row, or a list of them, that stays where it is until it is dropped. Kept as a pointer: a box that is used takes back every
/// pointer lent of what it holds.
pub struct Kept<T: ?Sized>(*mut T);

// SAFETY: it owns what it points to, as a box does.
unsafe impl<T: ?Sized + Send> Send for Kept<T> {}

impl<T> Kept<T> {
    pub fn new(v: T) -> Self {
        Self(alloc::boxed::Box::into_raw(alloc::boxed::Box::new(v)))
    }

    /// A row of zeros, which is never on the stack.
    ///
    /// # Safety
    /// All zeros is a value of `T`.
    pub unsafe fn zeros() -> Self {
        // SAFETY: as said.
        Self(alloc::boxed::Box::into_raw(unsafe { alloc::boxed::Box::new_zeroed().assume_init() }))
    }

    pub fn lent(&self) -> *mut T {
        self.0
    }
}

impl<T: Clone> Kept<[T]> {
    pub fn all(v: T, n: usize) -> Self {
        Self(alloc::boxed::Box::into_raw(vec![v; n].into_boxed_slice()))
    }
}

impl<T> Kept<[T]> {
    /// `n` rows of zeros, whose memory is not touched before somebody writes it.
    ///
    /// # Safety
    /// All zeros is a value of `T`.
    pub unsafe fn zeroed(n: usize) -> Self {
        // SAFETY: as said.
        Self(alloc::boxed::Box::into_raw(unsafe { alloc::boxed::Box::new_zeroed_slice(n).assume_init() }))
    }

    pub fn lent(&self) -> *mut T {
        self.0.cast()
    }
}

impl<T: ?Sized> Deref for Kept<T> {
    type Target = T;
    fn deref(&self) -> &T {
        // SAFETY: a box's memory, freed with this alone, and only its owner's thread writes it.
        unsafe { &*self.0 }
    }
}

impl<T: ?Sized> DerefMut for Kept<T> {
    fn deref_mut(&mut self) -> &mut T {
        // SAFETY: as above.
        unsafe { &mut *self.0 }
    }
}

impl<T: ?Sized> Drop for Kept<T> {
    fn drop(&mut self) {
        // SAFETY: made by `Box::into_raw` and freed here alone.
        drop(unsafe { alloc::boxed::Box::from_raw(self.0) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_lent_stays_good_while_it_is_used() {
        let (mut list, mut one) = (Kept::all(1, 3), Kept::new([4, 5]));
        let (row, words) = (list.lent(), one.lent());
        (list[2], one[0]) = (7, 6);
        // SAFETY: what is kept lives, and no reference to it does.
        unsafe {
            assert_eq!((*row.add(2), (*words)[0]), (7, 6));
            (*row, (*words)[1]) = (9, 8);
        }
        assert_eq!((&*list, *one), (&[9, 1, 7][..], [6, 8]));
        // SAFETY: zero is a number.
        assert_eq!(&*unsafe { Kept::<[u32]>::zeroed(3) }, &[0; 3]);
    }
}
