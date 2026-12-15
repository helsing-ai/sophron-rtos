// @relation(SPH-PORT-085, SPH-PORT-086, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of March C- on a small memory (HA-PANIC-EVIDENCE). The routine treats each word
//! the same way, so a memory of a few words shows each order of an aggressor and a victim.

use super::{MarchMemory, march_c_minus};

/// The number of words of the proof memory.
const WORDS: u32 = 3;

/// A memory of three 8-bit words, with one bit that can be stuck.
struct Small {
    words: [u8; 3],
    stuck: Option<(u32, u8, bool)>,
}

impl MarchMemory for Small {
    const ONES: u64 = 0xFF;

    fn write(&mut self, index: u32, ones: bool) {
        if let Some(word) = self
            .words
            .get_mut(usize::try_from(index).unwrap_or(usize::MAX))
        {
            *word = if ones { 0xFF } else { 0 };
        }
    }

    fn read(&mut self, index: u32) -> u64 {
        let Some(word) = self.words.get(usize::try_from(index).unwrap_or(usize::MAX)) else {
            return 0;
        };
        let mut value = *word;
        if let Some((at, bit, high)) = self.stuck {
            if at == index {
                let mask = 1_u8 << (bit & 7);
                value = if high { value | mask } else { value & !mask };
            }
        }
        u64::from(value)
    }
}

/// For every content of a memory with no fault, the test passes and each word then holds zero.
/// @relation(SPH-PORT-085, SPH-PORT-086, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(5)]
fn a_memory_with_no_fault_passes_and_ends_in_zero() {
    let mut memory = Small {
        words: kani::any(),
        stuck: None,
    };
    assert!(march_c_minus(&mut memory, WORDS).is_ok());
    assert_eq!(memory.words, [0; 3]);
}

/// For every content and every stuck-at fault of one bit of one word, the test fails at that word.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(4)]
fn each_stuck_at_fault_fails_at_its_word() {
    let at: u32 = kani::any();
    kani::assume(at < WORDS);
    let mut memory = Small {
        words: kani::any(),
        stuck: Some((at, kani::any(), kani::any())),
    };
    let result = march_c_minus(&mut memory, WORDS);
    assert!(result.is_err(), "a stuck-at fault passed the test");
    if let Err(failure) = result {
        assert_eq!(failure.word, at);
    }
}
