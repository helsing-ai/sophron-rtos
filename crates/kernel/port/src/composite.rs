// @relation(SPH-PORT-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Composite plain types: arrays of one-word values, and structures of plain fields (SPH-PORT-012).

use crate::plain::Plain;

/// Gives the number of words of a plain type. The declaration of a plain structure adds these
/// numbers to get its own.
pub const fn words_of<T: Plain<N>, const N: usize>() -> usize {
    N
}

/// An array of one-word values is plain, with element `k` in word `k`.
impl<T: Plain<1>, const K: usize> Plain<K> for [T; K] {
    fn to_words(&self) -> [u32; K] {
        let mut words = [0u32; K];
        for (word, value) in words.iter_mut().zip(self.iter()) {
            let [value_word] = value.to_words();
            *word = value_word;
        }
        words
    }

    fn from_words(words: &[u32; K]) -> Self {
        let mut values = [T::from_words(&[0]); K];
        for (value, word) in values.iter_mut().zip(words.iter()) {
            *value = T::from_words(&[*word]);
        }
        values
    }
}

/// Writes the words of one field at `offset`, and gives the offset after them. Words past the end
/// of `out` are not written; the declaration sizes `out` so that this does not occur.
#[doc(hidden)]
pub fn put<const M: usize>(out: &mut [u32], offset: usize, words: [u32; M]) -> usize {
    for (slot, word) in out.iter_mut().skip(offset).zip(words.iter()) {
        *slot = *word;
    }
    offset.saturating_add(M)
}

/// Reads one field from the words at `offset`, and gives it with the offset after its words.
#[doc(hidden)]
pub fn take<T: Plain<M>, const M: usize>(words: &[u32], offset: usize) -> (T, usize) {
    let mut field_words = [0u32; M];
    for (slot, word) in field_words.iter_mut().zip(words.iter().skip(offset)) {
        *slot = *word;
    }
    (T::from_words(&field_words), offset.saturating_add(M))
}

/// Declares a structure and makes it plain (SPH-PORT-012). Each field shall be plain. The words of
/// the fields follow each other in the order of the fields.
///
/// It is a macro, not a function or a generic (HA-LOCAL-MACRO): the word count of the structure is
/// a const generic argument that adds the word counts of the fields, and stable Rust cannot compute
/// such a sum from the field types of a generic structure.
///
/// ```
/// hs_sophron_port::plain_struct! {
///     /// An attitude estimate.
///     #[derive(Clone, Copy, Debug, PartialEq)]
///     pub struct Attitude {
///         /// The quaternion, scalar first.
///         pub quaternion: [f32; 4],
///         /// The time of the estimate in microseconds.
///         pub time_us: u64,
///     }
/// }
/// ```
#[macro_export]
macro_rules! plain_struct {
    (
        $(#[$meta:meta])*
        $vis:vis struct $name:ident {
            $( $(#[$field_meta:meta])* $field_vis:vis $field:ident : $ty:ty ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        $vis struct $name {
            $( $(#[$field_meta])* $field_vis $field: $ty ),+
        }

        impl $crate::Plain<{ 0 $( + $crate::words_of::<$ty, _>() )+ }> for $name {
            fn to_words(&self) -> [u32; { 0 $( + $crate::words_of::<$ty, _>() )+ }] {
                let mut words = [0u32; { 0 $( + $crate::words_of::<$ty, _>() )+ }];
                let offset = 0usize;
                $( let offset = $crate::put(&mut words, offset, $crate::Plain::to_words(&self.$field)); )+
                let _ = offset;
                words
            }

            fn from_words(words: &[u32; { 0 $( + $crate::words_of::<$ty, _>() )+ }]) -> Self {
                let offset = 0usize;
                $( let ($field, offset) = $crate::take::<$ty, _>(words, offset); )+
                let _ = offset;
                Self { $( $field ),+ }
            }
        }
    };
}
