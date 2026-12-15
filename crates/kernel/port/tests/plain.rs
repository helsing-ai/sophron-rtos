// @relation(SPH-PORT-010, SPH-PORT-011, SPH-PORT-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the plain-type conversions and the returned wait.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_port::{Plain, Step, plain_struct, words_of};

fn round_trip<T: Plain<N> + PartialEq + core::fmt::Debug, const N: usize>(value: T) {
    let words = value.to_words();
    assert_eq!(T::from_words(&words), value);
}

/// @relation(SPH-PORT-011, scope=function, role=Verifies)
#[test]
fn primitive_values_round_trip_at_their_bounds() {
    round_trip(0u32);
    round_trip(u32::MAX);
    round_trip(i32::MIN);
    round_trip(i32::MAX);
    round_trip(-1i32);
    round_trip(u64::MAX);
    round_trip(0x0123_4567_89AB_CDEFu64);
    round_trip(i64::MIN);
    round_trip(f32::MIN_POSITIVE);
    round_trip(-2.5f64);
    round_trip(true);
    round_trip(false);
}

/// @relation(SPH-PORT-011, scope=function, role=Verifies)
#[test]
fn every_word_pattern_gives_a_value() {
    for word in [0u32, 1, 2, 0x8000_0000, u32::MAX] {
        let _ = u32::from_words(&[word]);
        let _ = i32::from_words(&[word]);
        let _ = bool::from_words(&[word]);
        let nan_or_value = f32::from_words(&[word]);
        assert_eq!(nan_or_value.to_bits(), word);
    }
    assert!(bool::from_words(&[2]));
}

/// @relation(SPH-PORT-011, scope=function, role=Verifies)
#[test]
fn u64_puts_the_low_word_first() {
    assert_eq!(0x0000_0002_0000_0001u64.to_words(), [1, 2]);
}

/// @relation(SPH-PORT-010, scope=function, role=Verifies)
#[test]
fn step_carries_a_wait_or_a_value() {
    let wait: Step<u8> = Step::Wait { us: 500 };
    let done: Step<u8> = Step::Done(7);
    assert_ne!(wait, done);
    assert_eq!(done, Step::Done(7));
}

plain_struct! {
    /// A structure of plain fields of each width, for the layout tests.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Estimate {
        /// One word.
        pub valid: bool,
        /// Four words, element `k` in word `k`.
        pub quaternion: [f32; 4],
        /// Two words, low word first.
        pub time_us: u64,
        /// One word.
        pub sequence: u32,
    }
}

plain_struct! {
    /// A structure with a plain structure as a field.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Tagged {
        /// One word.
        pub tag: u32,
        /// The nested structure.
        pub estimate: Estimate,
    }
}

/// @relation(SPH-PORT-012, scope=function, role=Verifies)
#[test]
fn array_of_one_word_values_puts_element_k_in_word_k() {
    let values = [1u32, 2, 3];
    assert_eq!(values.to_words(), [1, 2, 3]);
    round_trip([i32::MIN, -1, 0, i32::MAX]);
    round_trip([f32::MAX, -0.0, f32::MIN_POSITIVE]);
    round_trip([true, false]);
    assert_eq!(words_of::<[f32; 4], _>(), 4);
}

/// @relation(SPH-PORT-012, scope=function, role=Verifies)
#[test]
fn structure_fields_follow_each_other_in_field_order() {
    let estimate = Estimate {
        valid: true,
        quaternion: [1.0, 0.0, -0.5, 0.25],
        time_us: 0x0000_0002_0000_0001,
        sequence: 7,
    };
    let words = estimate.to_words();
    assert_eq!(words_of::<Estimate, _>(), 8);
    assert_eq!(words[0], 1);
    assert_eq!(words[1], 1.0f32.to_bits());
    assert_eq!(words[4], 0.25f32.to_bits());
    assert_eq!(words[5], 1, "low word of the time first");
    assert_eq!(words[6], 2);
    assert_eq!(words[7], 7);
    round_trip(estimate);
}

/// @relation(SPH-PORT-012, scope=function, role=Verifies)
#[test]
fn nested_structure_is_plain() {
    let tagged = Tagged {
        tag: 9,
        estimate: Estimate {
            valid: false,
            quaternion: [0.0; 4],
            time_us: u64::MAX,
            sequence: u32::MAX,
        },
    };
    assert_eq!(words_of::<Tagged, _>(), 9);
    assert_eq!(tagged.to_words()[0], 9);
    round_trip(tagged);
}

/// @relation(SPH-PORT-012, scope=function, role=Verifies)
#[test]
fn every_word_pattern_gives_a_structure() {
    for word in [0u32, 1, 0x8000_0000, u32::MAX] {
        let estimate = Estimate::from_words(&[word; 8]);
        assert_eq!(estimate.sequence, word);
        assert_eq!(estimate.valid, word != 0);
    }
}

/// A container sized by the number of words of its type, as a cell is.
struct Holder<T: Plain<N>, const N: usize> {
    words: [u32; N],
    value: core::marker::PhantomData<T>,
}

/// @relation(SPH-PORT-012, scope=function, role=Verifies)
#[test]
fn words_of_sizes_a_generic_container() {
    let holder: Holder<Estimate, { words_of::<Estimate, _>() }> = Holder {
        words: [0; 8],
        value: core::marker::PhantomData,
    };
    assert_eq!(holder.words.len(), 8);
}
