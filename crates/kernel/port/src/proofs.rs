// @relation(SPH-PORT-011, SPH-CELL-001, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the plain-type conversions (HA-PANIC-EVIDENCE).

use crate::plain::Plain;

/// `u32` round trips through its words.
/// @relation(SPH-PORT-011, scope=function, role=Verifies)
#[kani::proof]
fn u32_round_trips() {
    let value: u32 = kani::any();
    assert_eq!(u32::from_words(&value.to_words()), value);
}

/// `i32` round trips through its words.
/// @relation(SPH-PORT-011, scope=function, role=Verifies)
#[kani::proof]
fn i32_round_trips() {
    let value: i32 = kani::any();
    assert_eq!(i32::from_words(&value.to_words()), value);
}

/// `u64` round trips through its words, with the low word first.
/// @relation(SPH-PORT-011, scope=function, role=Verifies)
#[kani::proof]
fn u64_round_trips() {
    let value: u64 = kani::any();
    let words = value.to_words();
    assert_eq!(u64::from_words(&words), value);
    assert_eq!(u64::from(words[0]), value & 0xFFFF_FFFF);
}

/// `i64` round trips through its words.
/// @relation(SPH-PORT-011, scope=function, role=Verifies)
#[kani::proof]
fn i64_round_trips() {
    let value: i64 = kani::any();
    assert_eq!(i64::from_words(&value.to_words()), value);
}

/// `bool` round trips through its words, and every word gives a value.
/// @relation(SPH-PORT-011, SPH-CELL-001, scope=function, role=Verifies)
#[kani::proof]
fn bool_round_trips_and_every_word_is_valid() {
    let value: bool = kani::any();
    assert_eq!(bool::from_words(&value.to_words()), value);
    let word: u32 = kani::any();
    assert_eq!(bool::from_words(&[word]), word != 0);
}

/// `f32` round trips bit for bit, NaN payloads included, and every word gives a value.
/// @relation(SPH-PORT-011, SPH-CELL-001, scope=function, role=Verifies)
#[kani::proof]
fn f32_round_trips_bit_for_bit() {
    let word: u32 = kani::any();
    let value = f32::from_words(&[word]);
    assert_eq!(value.to_words(), [word]);
}

/// `f64` round trips bit for bit, NaN payloads included, and every word pair gives a value.
/// @relation(SPH-PORT-011, SPH-CELL-001, scope=function, role=Verifies)
#[kani::proof]
fn f64_round_trips_bit_for_bit() {
    let words: [u32; 2] = kani::any();
    let value = f64::from_words(&words);
    assert_eq!(value.to_words(), words);
}

crate::plain_struct! {
    /// A structure of each field width, for the round-trip harness.
    #[derive(Clone, Copy, Debug, PartialEq)]
    struct Mixed {
        /// One word.
        flag: bool,
        /// Three words.
        vector: [i32; 3],
        /// Two words.
        time_us: u64,
    }
}

/// An array of one-word values round trips through its words. The unwind bound covers the byte
/// comparison of the array, which loops once for each byte.
/// @relation(SPH-PORT-012, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(17)]
fn array_round_trips() {
    let value: [u32; 4] = kani::any();
    assert_eq!(<[u32; 4]>::from_words(&value.to_words()), value);
}

/// A plain structure round trips through its words, and each word pattern gives a structure. The
/// unwind bound covers the byte comparison of the structure.
/// @relation(SPH-PORT-012, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(25)]
fn structure_round_trips() {
    let value = Mixed {
        flag: kani::any(),
        vector: kani::any(),
        time_us: kani::any(),
    };
    assert_eq!(Mixed::from_words(&value.to_words()), value);
    let words: [u32; 6] = kani::any();
    let decoded = Mixed::from_words(&words);
    assert_eq!(
        decoded.vector[0],
        i32::from_ne_bytes(words[1].to_ne_bytes())
    );
}
