//! Lists copied as the bytes they are, out of a file and into a block: both are little-endian, and so is every machine
//! this runs on.

use super::Stop;
use alloc::vec::Vec;

const _: () = assert!(cfg!(target_endian = "little"));

/// A type that is nothing but its bytes.
///
/// # Safety
/// It has no padding, and any bytes of its size are a value of it.
pub(super) unsafe trait Plain: Copy {}

macro_rules! plain {
    ($($t:ty: $size:expr),*) => {$(
        const _: () = assert!(size_of::<$t>() == $size);
        // SAFETY: only numbers, whose sizes add up to the type's.
        unsafe impl Plain for $t {}
    )*};
}
plain!(u8: 1, i16: 2, u16: 2, i32: 4, u32: 4, u64: 8, f32: 4);
plain!(super::Face: 12 + 4 + 4 + 12 + 12 + 4, super::RawFace: 12 + 4 + 12 + 4, super::AabbNode: 12 + 12 + 4 * 4);

// SAFETY: an array has no padding between its elements.
unsafe impl<T: Plain, const N: usize> Plain for [T; N] {}

/// The bytes of `v`.
#[inline]
pub(super) fn bytes<T: Plain>(v: &[T]) -> &[u8] {
    // SAFETY: the bytes `v` borrows, all of them initialised for want of padding.
    unsafe { core::slice::from_raw_parts(v.as_ptr().cast(), size_of_val(v)) }
}

/// The `n` elements at `at` of `s`; none where they are not all there.
pub(super) fn list<T: Plain>(s: &[u8], at: usize, n: usize) -> Result<Vec<T>, Stop> {
    let mut v = Vec::new();
    append(&mut v, s, at, n)?;
    Ok(v)
}

/// Adds them to `v`.
pub(super) fn append<T: Plain>(v: &mut Vec<T>, s: &[u8], at: usize, n: usize) -> Result<(), Stop> {
    let Some(from) = n.checked_mul(size_of::<T>()).and_then(|len| s.get(at..)?.get(..len)) else { return Ok(()) };
    v.try_reserve(n).map_err(|_| Stop::NoRoom)?;
    let len = v.len();
    // SAFETY: `from` is `n` elements long and there is room for them behind the others; any bytes are a value.
    unsafe {
        core::ptr::copy_nonoverlapping(from.as_ptr(), v.as_mut_ptr().add(len).cast(), from.len());
        v.set_len(len + n);
    }
    Ok(())
}
