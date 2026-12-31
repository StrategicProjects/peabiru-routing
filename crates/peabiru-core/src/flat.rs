//! [`Flat`]: an array of a network that is either its own, as while it is
//! built, or a part of the bytes of a saved one, used where it is.
//!
//! The arrays of the streets, of their names and of the car hierarchy are
//! all of this type, so that every function works on a network opened from
//! a file mapped into memory ([`Network::open`](crate::Network::open)) as on
//! any other, and reads of the file the pages it needs.
//!
//! This module and `saved/map.rs` hold all the `unsafe` code of the crate:
//! here, bytes read as numbers ([`Part::of`]) and the slice given back for
//! them ([`Part::as_slice`]). Nothing else can make a [`Part`], and it
//! reads as an ordinary slice, whose indexing is checked: whatever numbers
//! a file holds, no read goes outside of its bytes.

use crate::saved::io::Le;
use std::mem::{align_of, size_of};
use std::ops::{Deref, DerefMut};
use std::ptr::NonNull;
use std::sync::Arc;

/// Whoever holds the bytes of a saved network that is used in place, for as
/// long as anything points into them.
#[derive(Clone)]
pub(crate) struct Owner(Arc<dyn AsRef<[u8]> + Send + Sync>);

impl Owner {
    pub(crate) fn new(bytes: impl AsRef<[u8]> + Send + Sync + 'static) -> Self {
        Owner(Arc::new(bytes))
    }

    pub(crate) fn bytes(&self) -> &[u8] {
        (*self.0).as_ref()
    }
}

// Bytes that are only read cannot be seen half changed after a panic. (An
// owner whose `as_ref` itself panics is asked again by `Network::verify`,
// and may panic again.)
impl std::panic::UnwindSafe for Owner {}
impl std::panic::RefUnwindSafe for Owner {}

/// The largest alignment a [`Plain`] type may need: where the tables of a
/// saved network start.
pub(crate) const ALIGN: usize = 8;

/// A number, or a few of one kind in a row, that can be read from the bytes
/// of a saved network where they are.
///
/// # Safety
///
/// For a type `T`: every `size_of::<T>()` bytes are a valid value of it (no
/// `bool`, no `char`, no reference), it has no padding and nothing in it
/// changes through a shared reference. On a little-endian target the bytes
/// of a value in memory are those of [`Le::put`].
pub(crate) unsafe trait Plain:
    Le + PartialEq + std::fmt::Debug + Send + Sync + 'static
{
}

macro_rules! plain {
    ($($t:ty),*) => {$(
        const _: () = assert!(size_of::<$t>() == <$t as Le>::SIZE && align_of::<$t>() <= ALIGN);
        // SAFETY: an integer, a float, or an array of integers: all bit
        // patterns are values, and arrays have no padding. Its size is that
        // of its bytes in a file (asserted above), which are `to_le_bytes`,
        // the bytes in memory on a little-endian target.
        unsafe impl Plain for $t {}
    )*};
}
plain!(u8, i8, i16, u32, i32, u64, i64, f32, [u32; 2], [i32; 2], [u32; 8]);

/// Some of the bytes of an [`Owner`]. Made whole by [`Held::all`] and cut by
/// [`Held::get`] alone, so that `bytes` is always inside what the owner
/// holds.
#[derive(Clone, Copy)]
pub(crate) struct Held<'a> {
    owner: &'a Owner,
    bytes: &'a [u8],
}

impl<'a> Held<'a> {
    pub(crate) fn all(owner: &'a Owner) -> Self {
        Held {
            owner,
            bytes: owner.bytes(),
        }
    }

    pub(crate) fn bytes(self) -> &'a [u8] {
        self.bytes
    }

    pub(crate) fn get(self, range: std::ops::Range<usize>) -> Option<Held<'a>> {
        let bytes = self.bytes.get(range)?;
        Some(Held { bytes, ..self })
    }
}

/// `len` values inside the bytes of `owner`.
pub(crate) struct Part<T> {
    /// Aligned, and good for `len` reads as long as `owner` is there.
    at: NonNull<T>,
    len: usize,
    owner: Owner,
}

// SAFETY: a `Part` is a shared slice of values that never change (`T` is
// `Send` and `Sync`), and the reference count of an owner that is both too.
unsafe impl<T: Plain> Send for Part<T> {}
// SAFETY: as above; it gives nothing but `&[T]`.
unsafe impl<T: Plain> Sync for Part<T> {}
// nothing in it changes, so nothing can be seen half changed after a panic
impl<T: Plain> std::panic::UnwindSafe for Part<T> {}
impl<T: Plain> std::panic::RefUnwindSafe for Part<T> {}

impl<T: Plain> Part<T> {
    /// The values whose bytes are `held`; `None` when they cannot be read
    /// where they are: they do not start at a multiple of the type's
    /// alignment, are not a whole number of values, or are little-endian on
    /// a target that is not.
    fn of(held: Held) -> Option<Part<T>> {
        const {
            assert!(size_of::<T>() == T::SIZE && size_of::<T>() > 0 && align_of::<T>() <= ALIGN);
        }
        let bytes = held.bytes;
        if cfg!(target_endian = "big")
            || bytes.as_ptr() as usize % align_of::<T>() != 0
            || bytes.len() % size_of::<T>() != 0
        {
            return None;
        }
        Some(Part {
            at: NonNull::from(bytes).cast(),
            len: bytes.len() / size_of::<T>(),
            owner: held.owner.clone(),
        })
    }

    #[inline]
    fn as_slice(&self) -> &[T] {
        // SAFETY: `of` is the only maker of a `Part` (its fields are private
        // to this module and never change), and it took `at` from a slice of
        // `len * size_of::<T>()` bytes, so the range is one allocation or
        // mapping, no longer than `isize::MAX` bytes, and not null; it
        // checked that `at` is aligned, and any bytes are values of a
        // `Plain` type.
        //
        // That slice was borrowed from the value inside the count of
        // `owner` (`Held::all`). It is there as long as this reference is: the count
        // held here keeps the value from being moved, dropped or borrowed
        // mutably, and without one of these a type cannot take back or
        // change bytes it has lent through `&self`, as it does not know
        // whether the loan has ended. The lifetime of the result is that of
        // `self`, and so within that of `owner`.
        unsafe { std::slice::from_raw_parts(self.at.as_ptr(), self.len) }
    }
}

impl<T> Clone for Part<T> {
    fn clone(&self) -> Self {
        Part {
            at: self.at,
            len: self.len,
            owner: self.owner.clone(),
        }
    }
}

/// An array of a network. It reads as a slice; whatever changes it
/// (`push`, `extend`, a mutable slice) first makes it this network's own,
/// by a copy when it is a part of a saved one, which is never written to.
pub(crate) enum Flat<T: Plain> {
    Own(Vec<T>),
    Part(Part<T>),
}

impl<T: Plain> Flat<T> {
    /// The values whose bytes are `held`, used where they are if they can
    /// be ([`Part::of`]) and copied otherwise. The bytes are a whole number
    /// of values.
    pub(crate) fn held(held: Held) -> Flat<T> {
        match Part::of(held) {
            Some(part) => Flat::Part(part),
            None => Flat::copied(held.bytes),
        }
    }

    /// A copy of the values that `bytes`, a whole number of them, hold.
    pub(crate) fn copied(bytes: &[u8]) -> Flat<T> {
        Flat::Own(bytes.chunks_exact(T::SIZE).map(T::get).collect())
    }

    /// The array, to change it.
    pub(crate) fn own(&mut self) -> &mut Vec<T> {
        if let Flat::Part(part) = self {
            *self = Flat::Own(part.as_slice().to_vec());
        }
        match self {
            Flat::Own(v) => v,
            Flat::Part(_) => unreachable!("made its own above"),
        }
    }

    pub(crate) fn push(&mut self, value: T) {
        self.own().push(value);
    }

    pub(crate) fn extend_from_slice(&mut self, values: &[T]) {
        self.own().extend_from_slice(values);
    }

    /// Whether it is used where the saved network is.
    #[cfg(test)]
    pub(crate) fn is_in_place(&self) -> bool {
        matches!(self, Flat::Part(_))
    }
}

impl<T: Plain> Deref for Flat<T> {
    type Target = [T];
    #[inline]
    fn deref(&self) -> &[T] {
        match self {
            Flat::Own(v) => v,
            Flat::Part(part) => part.as_slice(),
        }
    }
}

impl<T: Plain> DerefMut for Flat<T> {
    #[inline]
    fn deref_mut(&mut self) -> &mut [T] {
        self.own()
    }
}

impl<T: Plain> Default for Flat<T> {
    fn default() -> Self {
        Flat::Own(Vec::new())
    }
}

impl<T: Plain> Clone for Flat<T> {
    fn clone(&self) -> Self {
        match self {
            Flat::Own(v) => Flat::Own(v.clone()),
            Flat::Part(part) => Flat::Part(part.clone()),
        }
    }
}

impl<T: Plain> std::fmt::Debug for Flat<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        (**self).fmt(f)
    }
}

impl<T: Plain> PartialEq for Flat<T> {
    fn eq(&self, other: &Self) -> bool {
        **self == **other
    }
}

impl<T: Plain + Eq> Eq for Flat<T> {}

impl<T: Plain> From<Vec<T>> for Flat<T> {
    fn from(v: Vec<T>) -> Self {
        Flat::Own(v)
    }
}

impl<T: Plain> FromIterator<T> for Flat<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Flat::Own(iter.into_iter().collect())
    }
}

impl<T: Plain> Extend<T> for Flat<T> {
    fn extend<I: IntoIterator<Item = T>>(&mut self, iter: I) {
        self.own().extend(iter);
    }
}

impl<'a, T: Plain> IntoIterator for &'a Flat<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T: Plain> IntoIterator for &'a mut Flat<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.iter_mut()
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A copy of some bytes that starts `by` past a multiple of 8 and, when
    /// that is 0 and they are whole words, ends with its allocation, so that
    /// a sanitizer sees a read past them.
    pub(crate) struct At(Vec<u64>, std::ops::Range<usize>);

    impl At {
        pub(crate) fn new(bytes: &[u8], by: usize) -> Self {
            let mut padded = vec![0u8; by];
            padded.extend_from_slice(bytes);
            padded.resize(padded.len().next_multiple_of(8), 0);
            let word = |w: &[u8]| u64::from_ne_bytes(w.try_into().unwrap());
            let words: Vec<u64> = padded.chunks_exact(8).map(word).collect();
            At(words, by..by + bytes.len())
        }
    }

    impl AsRef<[u8]> for At {
        fn as_ref(&self) -> &[u8] {
            let all: &[u64] = &self.0;
            // SAFETY: the bytes of a slice of `u64`, borrowed with it.
            let all = unsafe { std::slice::from_raw_parts(all.as_ptr().cast(), 8 * all.len()) };
            &all[self.1.clone()]
        }
    }

    fn owner(bytes: &[u8], by: usize) -> Owner {
        Owner::new(At::new(bytes, by))
    }

    #[test]
    fn a_part_reads_as_its_values_and_outlives_what_it_was_made_from() {
        let bytes: Vec<u8> = (0..24).collect();
        let owner = owner(&bytes, 0);
        let all = Held::all(&owner);
        let pairs: Flat<[u32; 2]> = Flat::held(all);
        let words: Flat<u64> = Flat::held(all.get(8..24).unwrap());
        let none: Flat<i16> = Flat::held(all.get(24..24).unwrap());
        assert!(all.get(8..25).is_none());
        drop(owner);
        let copy = pairs.clone();
        assert_eq!(pairs[2], [0x1312_1110, 0x1716_1514]);
        assert_eq!(words[..], [0x0f0e_0d0c_0b0a_0908, 0x1716_1514_1312_1110]);
        assert!(none.is_empty());
        let in_place = cfg!(target_endian = "little");
        assert_eq!(pairs.is_in_place() && words.is_in_place(), in_place);
        drop(pairs);
        assert_eq!(copy.len(), 3);
        std::thread::spawn(move || assert_eq!(copy[0], [0x0302_0100, 0x0706_0504]))
            .join()
            .unwrap();
    }

    #[test]
    fn values_that_are_not_aligned_are_copied() {
        let bytes: Vec<u8> = (0..16).collect();
        for by in 1..8 {
            let owner = owner(&bytes, by);
            let words: Flat<u64> = Flat::held(Held::all(&owner));
            assert!(!words.is_in_place());
            assert_eq!(words[..], [0x0706_0504_0302_0100, 0x0f0e_0d0c_0b0a_0908]);
            let small: Flat<u8> = Flat::held(Held::all(&owner));
            assert_eq!(small[..], bytes[..]);
        }
    }

    #[test]
    fn a_change_is_made_on_a_copy() {
        let bytes = [1u8, 0, 0, 0, 2, 0, 0, 0];
        let owner = owner(&bytes, 0);
        let part: Flat<u32> = Flat::held(Held::all(&owner));
        let (mut a, mut b, mut c) = (part.clone(), part.clone(), part.clone());
        a.push(3);
        b[0] = 7;
        c.extend([9, 9]);
        assert_eq!((&a[..], &b[..]), (&[1, 2, 3][..], &[7, 2][..]));
        assert_eq!(c[..], [1, 2, 9, 9]);
        assert_eq!(part[..], [1, 2]);
        assert_eq!(owner.bytes(), bytes);
        assert_ne!(a, part);
        assert_eq!(part, Flat::from(vec![1, 2]));
    }
}
