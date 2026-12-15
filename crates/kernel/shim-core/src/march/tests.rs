// @relation(SPH-PORT-085, SPH-PORT-086, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of March C- on a memory model that injects the faults of its fault model: stuck-at,
//! transition, address decoder and coupling faults.
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;

/// A fault of the model memory.
#[derive(Clone, Copy, Debug)]
enum Fault {
    /// Bit `bit` of word `word` always reads `value`.
    StuckAt { word: u32, bit: u32, value: bool },
    /// Bit `bit` of word `word` does not change from 0 to 1 (`rising`) or from 1 to 0.
    Transition { word: u32, bit: u32, rising: bool },
    /// A write to word `aggressor` that changes it in the direction `rising` inverts word `victim`
    /// (an inversion coupling fault).
    Inversion {
        aggressor: u32,
        victim: u32,
        rising: bool,
    },
    /// A write to word `aggressor` that changes it in the direction `rising` sets word `victim` to
    /// `value` (an idempotent coupling fault).
    Idempotent {
        aggressor: u32,
        victim: u32,
        rising: bool,
        value: bool,
    },
    /// Word `victim` holds `value` while word `aggressor` holds `when` (a state coupling fault).
    State {
        aggressor: u32,
        victim: u32,
        when: bool,
        value: bool,
    },
    /// The address of word `from` selects word `to`: a write and a read of `from` reach `to`.
    Decoder { from: u32, to: u32 },
}

/// A memory of 32-bit words with at most one fault.
struct Model {
    words: Vec<u32>,
    fault: Option<Fault>,
    reads: usize,
    writes: usize,
}

impl Model {
    fn new(count: u32, fill: u32, fault: Option<Fault>) -> Model {
        Model {
            words: vec![fill; count as usize],
            fault,
            reads: 0,
            writes: 0,
        }
    }

    fn cell(&self, index: u32) -> usize {
        if let Some(Fault::Decoder { from, to }) = self.fault {
            if index == from {
                return to as usize;
            }
        }
        index as usize
    }

    /// The value that a write of `value` leaves in a cell that holds `old`, with a transition fault.
    fn after_transition(&self, cell: usize, old: u32, value: u32) -> u32 {
        let Some(Fault::Transition { word, bit, rising }) = self.fault else {
            return value;
        };
        let mask = 1 << bit;
        let blocked = if rising {
            old & mask == 0 && value & mask != 0
        } else {
            old & mask != 0 && value & mask == 0
        };
        if word as usize == cell && blocked {
            return value ^ mask;
        }
        value
    }

    /// Applies a coupling fault that a change of `cell` from `old` to `new` triggers.
    fn couple(&mut self, cell: usize, old: u32, new: u32) {
        let rose = old == 0 && new == u32::MAX;
        let fell = old == u32::MAX && new == 0;
        let (aggressor, victim, rising, value) = match self.fault {
            Some(Fault::Inversion {
                aggressor,
                victim,
                rising,
            }) => (aggressor, victim, rising, None),
            Some(Fault::Idempotent {
                aggressor,
                victim,
                rising,
                value,
            }) => (aggressor, victim, rising, Some(value)),
            _ => return,
        };
        let triggered = if rising { rose } else { fell };
        if aggressor as usize != cell || !triggered {
            return;
        }
        let target = &mut self.words[victim as usize];
        *target = match value {
            None => !*target,
            Some(true) => u32::MAX,
            Some(false) => 0,
        };
    }

    fn store(&mut self, index: u32, value: u32) {
        let cell = self.cell(index);
        let old = self.words[cell];
        let new = self.after_transition(cell, old, value);
        self.words[cell] = new;
        self.couple(cell, old, new);
    }

    fn load(&self, index: u32) -> u32 {
        let cell = self.cell(index);
        let value = self.words[cell];
        match self.fault {
            Some(Fault::StuckAt {
                word,
                bit,
                value: high,
            }) if word as usize == cell => {
                let mask = 1 << bit;
                if high { value | mask } else { value & !mask }
            }
            Some(Fault::State {
                aggressor,
                victim,
                when,
                value: high,
            }) if victim as usize == cell
                && (self.words[aggressor as usize] == u32::MAX) == when =>
            {
                if high {
                    u32::MAX
                } else {
                    0
                }
            }
            _ => value,
        }
    }
}

impl MarchMemory for Model {
    const ONES: u64 = 0xFFFF_FFFF;

    fn write(&mut self, index: u32, ones: bool) {
        self.writes += 1;
        self.store(index, if ones { u32::MAX } else { 0 });
    }

    fn read(&mut self, index: u32) -> u64 {
        self.reads += 1;
        u64::from(self.load(index))
    }
}

const WORDS: u32 = 8;

fn run(fault: Option<Fault>) -> (Result<(), MarchFailure>, Model) {
    let mut model = Model::new(WORDS, 0xA5A5_5A5A, fault);
    let result = march_c_minus(&mut model, WORDS);
    (result, model)
}

/// A memory with no fault passes, and holds zero in each word after the test, whatever it held
/// before (SPH-PORT-086). The test makes ten accesses to each word.
/// @relation(SPH-PORT-085, SPH-PORT-086, scope=function, role=Verifies)
#[test]
fn a_memory_with_no_fault_passes_and_ends_in_zero() {
    for fill in [0, u32::MAX, 0xDEAD_BEEF] {
        let mut model = Model::new(WORDS, fill, None);
        assert_eq!(march_c_minus(&mut model, WORDS), Ok(()));
        assert!(model.words.iter().all(|word| *word == 0), "fill {fill:#x}");
        assert_eq!(model.reads + model.writes, 10 * WORDS as usize);
    }
}

/// A memory of zero words, and of one word, are the bounds of the count.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn the_bounds_of_the_word_count() {
    let mut empty = Model::new(0, 0, None);
    assert_eq!(march_c_minus(&mut empty, 0), Ok(()));
    assert_eq!(empty.reads + empty.writes, 0);
    let mut one = Model::new(1, 0x1234, None);
    assert_eq!(march_c_minus(&mut one, 1), Ok(()));
    assert_eq!(one.words, vec![0]);
    let stuck = Fault::StuckAt {
        word: 0,
        bit: 31,
        value: true,
    };
    let mut faulty = Model::new(1, 0, Some(stuck));
    assert!(march_c_minus(&mut faulty, 1).is_err());
}

/// Each stuck-at fault of each bit of each word is detected, at the word that holds it.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn each_stuck_at_fault_is_detected() {
    let faults = (0..WORDS).flat_map(|word| (0..64).map(move |n| (word, n >> 1, n & 1 == 1)));
    for (word, bit, value) in faults {
        let (result, _) = run(Some(Fault::StuckAt { word, bit, value }));
        let failure = result.expect_err("a stuck-at fault fails the test");
        assert_eq!(failure.word, word, "word {word} bit {bit} stuck at {value}");
    }
}

/// Each transition fault, up and down, of each word is detected.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn each_transition_fault_is_detected() {
    let faults = (0..WORDS).flat_map(|word| {
        [0, 7, 31]
            .into_iter()
            .flat_map(move |bit| [(word, bit, false), (word, bit, true)])
    });
    for (word, bit, rising) in faults {
        let (result, _) = run(Some(Fault::Transition { word, bit, rising }));
        let failure = result.expect_err("a transition fault fails the test");
        assert_eq!(failure.word, word);
    }
}

/// Each coupling fault of the fault model between two different words.
fn coupling_faults() -> Vec<Fault> {
    let mut faults = Vec::new();
    let pairs = (0..WORDS).flat_map(|a| (0..WORDS).map(move |v| (a, v)));
    for (aggressor, victim) in pairs.filter(|(a, v)| a != v) {
        for (rising, value) in [(false, false), (false, true), (true, false), (true, true)] {
            faults.push(Fault::Inversion {
                aggressor,
                victim,
                rising,
            });
            faults.push(Fault::Idempotent {
                aggressor,
                victim,
                rising,
                value,
            });
            faults.push(Fault::State {
                aggressor,
                victim,
                when: rising,
                value,
            });
        }
    }
    faults
}

/// Each inversion, idempotent and state coupling fault between two different words, in each
/// direction of the addresses, is detected.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn each_coupling_fault_between_two_words_is_detected() {
    for fault in coupling_faults() {
        assert!(run(Some(fault)).0.is_err(), "{fault:?}");
    }
}

/// An address decoder fault that maps one address to another word is detected.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn each_address_decoder_fault_is_detected() {
    for from in 0..WORDS {
        for to in (0..WORDS).filter(|to| *to != from) {
            assert!(run(Some(Fault::Decoder { from, to })).0.is_err());
        }
    }
}

/// The failure names the element that found it: a word stuck at one fails the first read of zero
/// (element 2), and a word stuck at zero fails the first read of ones (element 3).
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn the_failure_names_the_element() {
    let ones = run(Some(Fault::StuckAt {
        word: 3,
        bit: 0,
        value: true,
    }));
    assert_eq!(
        ones.0,
        Err(MarchFailure {
            element: 2,
            word: 3
        })
    );
    let zero = run(Some(Fault::StuckAt {
        word: 3,
        bit: 0,
        value: false,
    }));
    assert_eq!(
        zero.0,
        Err(MarchFailure {
            element: 3,
            word: 3
        })
    );
}

/// A 64-bit memory compares each read with the 64-bit pattern, so a fault in the upper half of a
/// word is detected.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn a_wide_memory_compares_each_bit() {
    struct Wide {
        words: Vec<u64>,
    }
    impl MarchMemory for Wide {
        const ONES: u64 = u64::MAX;
        fn write(&mut self, index: u32, ones: bool) {
            self.words[index as usize] = if ones { u64::MAX } else { 0 };
        }
        fn read(&mut self, index: u32) -> u64 {
            let value = self.words[index as usize];
            if index == 2 {
                return value & !(1 << 63);
            }
            value
        }
    }
    let mut wide = Wide { words: vec![7; 4] };
    assert_eq!(
        march_c_minus(&mut wide, 4),
        Err(MarchFailure {
            element: 3,
            word: 2
        })
    );
}
