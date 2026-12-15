<!-- SPDX-FileCopyrightText: 2026 Helsing GmbH -->
<!-- SPDX-License-Identifier: Apache-2.0 -->
# Declare a plain type for a cell or a ring

A cell or a ring holds only a plain type: a type that converts to a fixed number of 32-bit words
and back, where each pattern of words gives a valid value. This guide shows how to declare the
output type of a function crate plain.

## Use a primitive type

These types are plain with no declaration: `u32`, `i32`, `f32` and `bool` (one word), and `u64`,
`i64` and `f64` (two words, low word first).

## Use an array

An array of one-word values is plain. Element `k` is in word `k`.

```rust
static GYRO: Cell<[f32; 3], 3> = Cell::new();
```

An array of a type with more than one word is not plain. Put such values in a structure.

## Declare a structure

Write the structure inside `plain_struct!`. Each field must be plain. A field can be another
plain structure.

```rust
hs_sophron_port::plain_struct! {
    /// An attitude estimate.
    #[derive(Clone, Copy, Debug, PartialEq)]
    pub struct Attitude {
        /// The quaternion, scalar first.
        pub quaternion: [f32; 4],
        /// The time of the estimate in microseconds.
        pub time_us: u64,
    }
}
```

The words of the fields follow each other in the order of the fields, with no word between them.
`Attitude` has six words: the quaternion in words 0 to 3, and the time in words 4 and 5.

## Give the number of words to the cell

A cell takes the type and its number of words. Use `words_of` so that the number follows the type:

```rust
use hs_sophron_port::words_of;

static ATTITUDE: Cell<Attitude, { words_of::<Attitude, _>() }> = Cell::new();
```

The manifest states the same number in the `words` field of the cell.

## Use an enumeration

An enumeration is not plain, because some word patterns give no variant. Encode it as a `u32`
field, and decode it with an `if` chain whose last `else` is the failure path
(HA-LAST-ELSE in the Sophron High-Assurance Rust Coding Standard).
