// @relation(SPH-PORT-085, SPH-PORT-086, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the two passes of the start-up RAM test on a model address space.
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;
use std::collections::BTreeMap;

/// A model address space of 32-bit or 64-bit words: each word that the test wrote, and the address
/// of each access in order.
struct Space<const WIDTH: u32> {
    words: BTreeMap<u32, u64>,
    accessed: Vec<u32>,
    stuck: Option<u32>,
}

impl<const WIDTH: u32> Space<WIDTH> {
    fn new() -> Space<WIDTH> {
        Space {
            words: BTreeMap::new(),
            accessed: Vec::new(),
            stuck: None,
        }
    }
}

impl<const WIDTH: u32> RamAccess for Space<WIDTH> {
    const WIDTH: u32 = WIDTH;
    const ONES: u64 = if WIDTH == 8 { u64::MAX } else { 0xFFFF_FFFF };

    fn write(&mut self, address: u32, ones: bool) {
        assert_eq!(address % WIDTH, 0, "an aligned access");
        self.accessed.push(address);
        self.words
            .insert(address, if ones { Self::ONES } else { 0 });
    }

    fn read(&mut self, address: u32) -> u64 {
        self.accessed.push(address);
        let value = self.words.get(&address).copied().unwrap_or(0x5A5A_5A5A);
        if self.stuck == Some(address) {
            return value | 1;
        }
        value
    }
}

const SRAM: Ram = Ram {
    base: 0x2000_0000,
    size: 0x4000,
};
const DTCM: Ram = Ram {
    base: 0x3000_0000,
    size: 0x2000,
};

/// The window of a stack at the top of the SRAM.
fn window() -> Ram {
    reset_window(SRAM.base + SRAM.size)
}

fn inside(ram: Ram, address: u32) -> bool {
    address >= ram.base && address < ram.base + ram.size
}

/// The first pass touches no word of the window, and the second pass touches only words of the
/// window. Both passes together test each word of each RAM, and leave each word zero.
/// @relation(SPH-PORT-085, SPH-PORT-086, scope=function, role=Verifies)
#[test]
fn the_two_passes_test_each_word_once_and_end_in_zero() {
    let mut first = Space::<4>::new();
    let rams = [SRAM, DTCM];
    assert_eq!(
        test_rams(&rams, window(), RamPass::OutsideWindow, &mut first),
        Ok(())
    );
    assert!(first.accessed.iter().all(|a| !inside(window(), *a)));
    let mut second = Space::<4>::new();
    assert_eq!(
        test_rams(&rams, window(), RamPass::Window, &mut second),
        Ok(())
    );
    assert!(second.accessed.iter().all(|a| inside(window(), *a)));
    let tested: Vec<u32> = first
        .words
        .keys()
        .chain(second.words.keys())
        .copied()
        .collect();
    let expected = (SRAM.size + DTCM.size) / 4;
    assert_eq!(tested.len() as u32, expected, "each word once");
    assert!(
        first
            .words
            .values()
            .chain(second.words.values())
            .all(|v| *v == 0)
    );
}

/// Each word gets ten accesses: one write in element 1, a read and a write in each of elements 2
/// to 5, and a read in element 6.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn each_word_gets_ten_accesses() {
    let mut space = Space::<4>::new();
    let ram = Ram {
        base: 0x2000_0000,
        size: 64,
    };
    let none = Ram {
        base: 0x1000_0000,
        size: 0,
    };
    assert_eq!(
        test_rams(&[ram], none, RamPass::OutsideWindow, &mut space),
        Ok(())
    );
    assert_eq!(space.accessed.len(), 10 * 16);
}

/// A RAM with 64-bit access is tested in 64-bit words, so each first write is a 64-bit write, as the
/// ECC of the S32K3 SRAM needs (SPH-CHIP-S32K3-003).
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn a_wide_ram_is_tested_in_wide_words() {
    let mut space = Space::<8>::new();
    let ram = Ram {
        base: 0x2040_0000,
        size: 0x100,
    };
    let none = reset_window(0x2000_0400);
    assert_eq!(
        test_rams(&[ram], none, RamPass::OutsideWindow, &mut space),
        Ok(())
    );
    assert_eq!(space.words.len(), 0x100 / 8);
    assert!(space.accessed.iter().all(|a| a % 8 == 0));
}

/// A failed word stops the test and names the address of the word.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn a_failed_word_names_its_address() {
    for (pass, address) in [
        (RamPass::OutsideWindow, DTCM.base + 0x40),
        (RamPass::OutsideWindow, SRAM.base),
        (RamPass::Window, window().base + 4),
    ] {
        let mut space = Space::<4>::new();
        space.stuck = Some(address);
        let result = test_rams(&[SRAM, DTCM], window(), pass, &mut space);
        assert_eq!(
            result,
            Err(RamFault::Word {
                address,
                element: 2
            })
        );
    }
}

/// A RAM or a window that is not aligned to the access width, or that passes the end of the address
/// space, is a wrong declaration: no word is tested.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn a_wrong_declaration_tests_no_word() {
    let wrong = [
        Ram {
            base: 0x2000_0002,
            size: 0x100,
        },
        Ram {
            base: 0x2000_0000,
            size: 0x102,
        },
        Ram {
            base: 0xFFFF_FF00,
            size: 0x200,
        },
    ];
    for ram in wrong {
        let mut space = Space::<4>::new();
        assert_eq!(
            test_rams(&[ram], window(), RamPass::OutsideWindow, &mut space),
            Err(RamFault::Plan),
            "{ram:?}"
        );
        assert!(space.accessed.is_empty());
    }
    let mut space = Space::<8>::new();
    let odd_window = Ram {
        base: 0x2000_0004,
        size: 0x400,
    };
    assert_eq!(
        test_rams(&[SRAM], odd_window, RamPass::Window, &mut space),
        Err(RamFault::Plan)
    );
}

/// A window that covers no RAM gives a second pass with no access, and a window at the base of a
/// RAM or across its top splits it at the window.
/// @relation(SPH-PORT-085, scope=function, role=Verifies)
#[test]
fn the_window_splits_only_the_ram_that_holds_it() {
    let mut space = Space::<4>::new();
    assert_eq!(
        test_rams(&[DTCM], window(), RamPass::Window, &mut space),
        Ok(())
    );
    assert!(space.accessed.is_empty());
    let low = reset_window(SRAM.base + 0x400);
    assert_eq!(low.base, SRAM.base);
    let mut first = Space::<4>::new();
    assert_eq!(
        test_rams(&[SRAM], low, RamPass::OutsideWindow, &mut first),
        Ok(())
    );
    assert_eq!(first.words.len() as u32, (SRAM.size - 0x400) / 4);
    assert_eq!(reset_window(0x200).base, 0);
    assert_eq!(reset_window(0x200).size, 0x200);
}

/// A RAM that ends below the window passes whole to the first pass, and gives no word to the
/// second.
/// @relation(SPH-PORT-085, SPH-PORT-086, scope=function, role=Verifies)
#[test]
fn a_ram_below_the_window_is_tested_whole_in_the_first_pass() {
    let high = reset_window(DTCM.base + DTCM.size);
    let mut first = Space::<4>::new();
    assert_eq!(
        test_rams(&[SRAM], high, RamPass::OutsideWindow, &mut first),
        Ok(())
    );
    assert_eq!(first.words.len() as u32, SRAM.size / 4);
    let mut second = Space::<4>::new();
    assert_eq!(
        test_rams(&[SRAM], high, RamPass::Window, &mut second),
        Ok(())
    );
    assert!(second.accessed.is_empty());
}

mod sequence {
    //! The order of the two passes and the change of the stack, with a model processor that
    //! records each step and ends each path that does not return with a panic that the test
    //! catches.
    use super::super::*;
    use crate::target::Processor;
    use std::cell::RefCell;

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum Step {
        Pass(RamPass, Ram),
        Stack(u32),
        Tested,
        Failed,
    }

    thread_local! {
        static STEPS: RefCell<Vec<Step>> = const { RefCell::new(Vec::new()) };
        static FAIL: RefCell<Option<RamPass>> = const { RefCell::new(None) };
    }

    fn record(step: Step) {
        STEPS.with(|steps| steps.borrow_mut().push(step));
    }

    struct Cpu;

    impl Processor for Cpu {
        fn use_kernel_vectors() {}
        fn enable_caches() {}
        fn reset_system() -> ! {
            panic!("no reset")
        }
        fn start_code(_stack: u32, _entry: u32) -> ! {
            panic!("no other code")
        }
        /// Records the change of the stack, and runs the second pass as the entry would. The entry
        /// is `extern "C"`, which a test panic cannot unwind through, so the model runs the plain
        /// function behind it.
        fn continue_on_stack(
            stack_top: u32,
            _function: extern "C" fn(u32) -> !,
            argument: u32,
        ) -> ! {
            record(Step::Stack(stack_top));
            finish_ram_test::<Plan, After>(argument)
        }
        fn identity() -> u32 {
            0
        }
        fn send_event() {}
        fn semihost(_operation: u32, _argument: u32) -> u32 {
            0
        }
    }

    struct Plan;

    impl RamPlan for Plan {
        fn test(pass: RamPass, window: Ram) -> Result<(), RamFault> {
            record(Step::Pass(pass, window));
            if FAIL.with(|fail| *fail.borrow()) == Some(pass) {
                return Err(RamFault::Word {
                    address: window.base,
                    element: 2,
                });
            }
            Ok(())
        }
    }

    struct After;

    impl AfterRamTest for After {
        fn tested() -> ! {
            record(Step::Tested);
            std::panic::panic_any("end")
        }
        fn failed() -> ! {
            record(Step::Failed);
            std::panic::panic_any("end")
        }
    }

    fn steps_with(fail: Option<RamPass>) -> Vec<Step> {
        STEPS.with(|steps| steps.borrow_mut().clear());
        FAIL.with(|f| *f.borrow_mut() = fail);
        let ended = std::panic::catch_unwind(|| start_up_ram_test::<Cpu, Plan, After>(0x2001_0000));
        assert!(ended.is_err(), "the sequence does not return");
        STEPS.with(|steps| steps.borrow().clone())
    }

    /// The first pass runs on the stack of the caller, the second pass on a stack whose top is the
    /// base of the window, and then the reset continues.
    /// @relation(SPH-PORT-085, scope=function, role=Verifies)
    #[test]
    fn the_second_pass_runs_on_a_stack_below_the_window() {
        let window = reset_window(0x2001_0000);
        assert_eq!(
            steps_with(None),
            vec![
                Step::Pass(RamPass::OutsideWindow, window),
                Step::Stack(window.base),
                Step::Pass(RamPass::Window, window),
                Step::Tested,
            ]
        );
        assert_eq!(window.base % 16, 0);
    }

    /// A failure of either pass commands the safe state, and the reset does not continue.
    /// @relation(SPH-PORT-085, SPH-STK-054, scope=function, role=Verifies)
    #[test]
    fn a_failed_pass_commands_the_safe_state() {
        let window = reset_window(0x2001_0000);
        assert_eq!(
            steps_with(Some(RamPass::OutsideWindow)),
            vec![Step::Pass(RamPass::OutsideWindow, window), Step::Failed]
        );
        assert_eq!(
            steps_with(Some(RamPass::Window)),
            vec![
                Step::Pass(RamPass::OutsideWindow, window),
                Step::Stack(window.base),
                Step::Pass(RamPass::Window, window),
                Step::Failed,
            ]
        );
    }
}
