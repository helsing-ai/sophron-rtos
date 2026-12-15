// @relation(SPH-PORT-011, SPH-CELL-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The plain-type declaration (SPH-PORT-011).

/// A type that converts to `N` 32-bit words and back, with both conversions total.
///
/// Each pattern of `N` words shall give a valid value. A cell or a ring holds only a plain type
/// (SPH-CELL-001), so a torn read gives a wrong value that the sequence check detects, never
/// undefined behaviour.
pub trait Plain<const N: usize>: Copy {
    /// Gives the words of the value.
    fn to_words(&self) -> [u32; N];
    /// Gives the value of the words.
    fn from_words(words: &[u32; N]) -> Self;
}

impl Plain<1> for u32 {
    fn to_words(&self) -> [u32; 1] {
        [*self]
    }

    fn from_words(words: &[u32; 1]) -> Self {
        let [word] = *words;
        word
    }
}

impl Plain<1> for i32 {
    fn to_words(&self) -> [u32; 1] {
        [u32::from_ne_bytes(self.to_ne_bytes())]
    }

    fn from_words(words: &[u32; 1]) -> Self {
        let [word] = *words;
        i32::from_ne_bytes(word.to_ne_bytes())
    }
}

impl Plain<1> for f32 {
    fn to_words(&self) -> [u32; 1] {
        [self.to_bits()]
    }

    fn from_words(words: &[u32; 1]) -> Self {
        let [word] = *words;
        f32::from_bits(word)
    }
}

impl Plain<1> for bool {
    fn to_words(&self) -> [u32; 1] {
        [u32::from(*self)]
    }

    fn from_words(words: &[u32; 1]) -> Self {
        let [word] = *words;
        word != 0
    }
}

impl Plain<2> for u64 {
    fn to_words(&self) -> [u32; 2] {
        let [b0, b1, b2, b3, b4, b5, b6, b7] = self.to_le_bytes();
        [
            u32::from_le_bytes([b0, b1, b2, b3]),
            u32::from_le_bytes([b4, b5, b6, b7]),
        ]
    }

    fn from_words(words: &[u32; 2]) -> Self {
        let [low, high] = *words;
        let [b0, b1, b2, b3] = low.to_le_bytes();
        let [b4, b5, b6, b7] = high.to_le_bytes();
        u64::from_le_bytes([b0, b1, b2, b3, b4, b5, b6, b7])
    }
}

impl Plain<2> for i64 {
    fn to_words(&self) -> [u32; 2] {
        u64::from_ne_bytes(self.to_ne_bytes()).to_words()
    }

    fn from_words(words: &[u32; 2]) -> Self {
        i64::from_ne_bytes(u64::from_words(words).to_ne_bytes())
    }
}

impl Plain<2> for f64 {
    fn to_words(&self) -> [u32; 2] {
        self.to_bits().to_words()
    }

    fn from_words(words: &[u32; 2]) -> Self {
        f64::from_bits(u64::from_words(words))
    }
}
