// @relation(SPH-CHIP-H7-002, SPH-CHIP-H7-003, SPH-CHIP-H7-004, SPH-CHIP-H7-006, SPH-CHIP-H7-009, SPH-CHIP-H7-042, SPH-CHIP-H7-047, SPH-CHIP-H7-046, SPH-CHIP-H7-052, SPH-PORT-114, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::safe::DFU_REQUEST;

/// One step of the reset handler, as the recording steps see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Pins,
    Vectors,
    Request,
    Bootloader,
    DebugInSleep,
    Identity,
    SleepClocks,
    Clocks,
    ClockSecurity,
    SafeState,
}

/// Steps that record their order, with a request word, the result of the identity check and the
/// result of the read-back of the clock security system.
struct Recording {
    request: u32,
    identity: bool,
    security_holds: bool,
    steps: Vec<Step>,
}

impl Recording {
    fn new(request: u32) -> Recording {
        Recording {
            request,
            identity: true,
            security_holds: true,
            steps: Vec::new(),
        }
    }
}

impl ResetSteps for Recording {
    fn pins_inactive(&mut self) {
        self.steps.push(Step::Pins);
    }
    fn use_kernel_vectors(&mut self) {
        self.steps.push(Step::Vectors);
    }
    fn take_request(&mut self) -> u32 {
        self.steps.push(Step::Request);
        self.request
    }
    fn start_rom_bootloader(&mut self) {
        self.steps.push(Step::Bootloader);
    }
    fn keep_debug_in_sleep(&mut self) {
        self.steps.push(Step::DebugInSleep);
    }
    fn identity_holds(&mut self) -> bool {
        self.steps.push(Step::Identity);
        self.identity
    }
    fn enter_safe_state(&mut self) {
        self.steps.push(Step::SafeState);
    }
    fn restore_sleep_clocks(&mut self) {
        self.steps.push(Step::SleepClocks);
    }
    fn configure_clocks(&mut self) {
        self.steps.push(Step::Clocks);
    }
    fn enable_clock_security(&mut self) -> bool {
        self.steps.push(Step::ClockSecurity);
        self.security_holds
    }
}

/// Gives the steps of one reset.
fn steps_of(request: u32, debug_build: bool, bootloader: bool) -> Vec<Step> {
    let mut recording = Recording::new(request);
    reset_sequence(&mut recording, debug_build, bootloader);
    recording.steps
}

const FULL: [Step; 7] = [
    Step::Pins,
    Step::Vectors,
    Step::Request,
    Step::Identity,
    Step::SleepClocks,
    Step::Clocks,
    Step::ClockSecurity,
];

const FULL_DEBUG: [Step; 8] = [
    Step::Pins,
    Step::Vectors,
    Step::Request,
    Step::DebugInSleep,
    Step::Identity,
    Step::SleepClocks,
    Step::Clocks,
    Step::ClockSecurity,
];

/// @relation(SPH-CHIP-H7-002, SPH-CHIP-H7-003, SPH-CHIP-H7-004, SPH-CHIP-H7-006, SPH-CHIP-H7-047, SPH-CHIP-H7-052, scope=function, role=Verifies)
#[test]
fn the_reset_sets_the_pins_then_the_vectors_then_reads_the_request_then_the_identity_then_the_clocks()
 {
    assert_eq!(steps_of(0, false, false), FULL, "release build");
    assert_eq!(
        steps_of(0, true, true),
        FULL_DEBUG,
        "debug build with no request"
    );
    assert_eq!(
        steps_of(DFU_REQUEST, false, true),
        FULL,
        "a release build ignores the request"
    );
    assert_eq!(
        steps_of(DFU_REQUEST, true, false),
        FULL_DEBUG,
        "a board with no ROM bootloader ignores the request"
    );
}

/// A debug build keeps the processor clock in Sleep mode before the first task starts. A release
/// build does not write DBGMCU_CR. The step keeps each other bit of the register.
/// @relation(SPH-CHIP-H7-042, scope=function, role=Verifies)
#[test]
fn only_a_debug_build_keeps_the_debug_clock_in_sleep() {
    for (request, bootloader) in [(0, false), (0, true), (DFU_REQUEST, false)] {
        let release = steps_of(request, false, bootloader);
        assert!(
            !release.contains(&Step::DebugInSleep),
            "a release build does not write DBGMCU_CR: {release:?}"
        );
        let debug = steps_of(request, true, bootloader);
        let count = debug
            .iter()
            .filter(|step| **step == Step::DebugInSleep)
            .count();
        assert_eq!(count, 1, "a debug build sets DBGSLEEP_D1 once: {debug:?}");
    }
    for before in [0, DBGMCU_CR_DBGSLEEP_D1, 0b110, 1 << 28 | 1 << 21 | 1 << 20] {
        let after = debug_in_sleep(before);
        assert_eq!(
            after & DBGMCU_CR_DBGSLEEP_D1,
            DBGMCU_CR_DBGSLEEP_D1,
            "DBGSLEEP_D1 is set"
        );
        assert_eq!(
            after & !DBGMCU_CR_DBGSLEEP_D1,
            before & !DBGMCU_CR_DBGSLEEP_D1,
            "the other bits keep their values"
        );
    }
}

/// @relation(SPH-CHIP-H7-003, SPH-CHIP-H7-009, scope=function, role=Verifies)
#[test]
fn a_requested_bootloader_starts_after_the_vectors_and_before_any_clock() {
    assert_eq!(
        steps_of(DFU_REQUEST, true, true),
        [Step::Pins, Step::Vectors, Step::Request, Step::Bootloader]
    );
}

/// The clocks and then the clock security system are the last steps of the reset sequence: the RAM
/// test and then the caches follow them in the start-up step of the chip layer.
/// @relation(SPH-CHIP-H7-006, scope=function, role=Verifies)
#[test]
fn the_clocks_are_set_once_and_last() {
    for (request, debug_build, bootloader) in [(0, false, false), (0, true, true)] {
        let steps = steps_of(request, debug_build, bootloader);
        let clocks = steps.iter().filter(|step| **step == Step::Clocks).count();
        assert_eq!(clocks, 1);
        assert!(
            steps.ends_with(&[Step::Clocks, Step::ClockSecurity]),
            "{steps:?}"
        );
    }
}

/// The clock security system starts once, directly after the clock setting started HSE and switched
/// the processor to PLL1, in each build. A requested bootloader and another chip start no clock and
/// no clock security system (SPH-CHIP-H7-046).
/// @relation(SPH-CHIP-H7-046, scope=function, role=Verifies)
#[test]
fn the_clock_security_system_starts_after_the_clocks() {
    for (request, debug_build, bootloader) in [(0, false, false), (0, true, true), (0, true, false)]
    {
        let steps = steps_of(request, debug_build, bootloader);
        let security = steps.iter().filter(|s| **s == Step::ClockSecurity).count();
        assert_eq!(security, 1, "{steps:?}");
        let adjacent = steps
            .windows(2)
            .any(|pair| pair == [Step::Clocks, Step::ClockSecurity]);
        assert!(adjacent, "{steps:?}");
    }
    let bootloader = steps_of(DFU_REQUEST, true, true);
    assert!(!bootloader.contains(&Step::ClockSecurity), "{bootloader:?}");
    let mut other_chip = Recording::new(0);
    other_chip.identity = false;
    reset_sequence(&mut other_chip, false, false);
    assert!(!other_chip.steps.contains(&Step::ClockSecurity));
}

/// HSECSSON is bit 19 of RCC_CR (RM0433, section 8.7.2). The value sets it and keeps each other bit,
/// so that HSEON, HSEBYP and PLL1ON stay as the clock setting left them (SPH-CHIP-H7-046).
/// @relation(SPH-CHIP-H7-046, scope=function, role=Verifies)
#[test]
fn the_clock_security_value_sets_hsecsson_only() {
    assert_eq!(CR_HSECSSON, 1 << 19);
    for before in [
        0,
        u32::MAX,
        0x0301_C025,
        1 << 16 | 1 << 17 | 1 << 24 | 1 << 25,
    ] {
        let after = with_clock_security(before);
        assert_eq!(after & CR_HSECSSON, CR_HSECSSON, "HSECSSON is set");
        assert_eq!(after & !CR_HSECSSON, before & !CR_HSECSSON, "{before:#x}");
    }
}

/// A clock security system that does not read back gives the safe state directly after its enable,
/// in each build (SPH-PORT-114).
/// @relation(SPH-PORT-114, SPH-CHIP-H7-046, scope=function, role=Verifies)
#[test]
fn a_clock_security_system_that_does_not_read_back_gives_the_safe_state() {
    for debug_build in [false, true] {
        let mut recording = Recording::new(0);
        recording.security_holds = false;
        reset_sequence(&mut recording, debug_build, true);
        assert!(
            recording
                .steps
                .ends_with(&[Step::ClockSecurity, Step::SafeState]),
            "{:?}",
            recording.steps
        );
    }
}

/// The read-back holds when RCC_CR shows HSECSSON, whatever the other bits (SPH-PORT-114).
/// @relation(SPH-PORT-114, SPH-CHIP-H7-046, scope=function, role=Verifies)
#[test]
fn the_clock_security_read_back_needs_hsecsson() {
    for other in [0, !CR_HSECSSON, 0x0301_C025 & !CR_HSECSSON] {
        assert!(clock_security_holds(other | CR_HSECSSON), "{other:#x}");
        assert!(!clock_security_holds(other), "{other:#x}");
    }
}

/// An identity of another chip gives the safe state after the request word is read and before a
/// clock register is written, in each build (SPH-CHIP-H7-047).
/// @relation(SPH-CHIP-H7-047, SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn another_chip_gives_the_safe_state_before_the_clocks() {
    for debug_build in [false, true] {
        let mut recording = Recording::new(0);
        recording.identity = false;
        reset_sequence(&mut recording, debug_build, true);
        let steps = recording.steps;
        assert_eq!(steps.last(), Some(&Step::SafeState), "{steps:?}");
        assert!(!steps.contains(&Step::Clocks), "{steps:?}");
        let request = steps.iter().position(|s| *s == Step::Request);
        let identity = steps.iter().position(|s| *s == Step::Identity);
        assert!(
            request < identity,
            "the request word is read first: {steps:?}"
        );
    }
}

/// The sleep clock registers are the nine contiguous words from RCC_AHB3LPENR at offset 0x0FC to
/// RCC_APB4LPENR at offset 0x11C, each with its reset value from RM0433, sections 8.7.49 to 8.7.57.
/// The TIM2 bit of RCC_APB1LLPENR, the clock of the time base in CSleep mode, is set
/// (SPH-CHIP-H7-052).
/// @relation(SPH-CHIP-H7-052, scope=function, role=Verifies)
#[test]
fn the_sleep_clocks_are_the_reset_values_of_the_nine_registers() {
    assert_eq!(SLEEP_CLOCKS_OFFSET, 0x0FC);
    let last = SLEEP_CLOCKS_OFFSET + 4 * (SLEEP_CLOCKS.len() - 1);
    assert_eq!(last, 0x11C, "RCC_APB4LPENR");
    let expected = [
        (0x0FC, 0xF001_5131, "RCC_AHB3LPENR"),
        (0x100, 0x1E03_C023, "RCC_AHB1LPENR"),
        (0x104, 0xE000_0271, "RCC_AHB2LPENR"),
        (0x108, 0x3128_07FF, "RCC_AHB4LPENR"),
        (0x10C, 0x0000_0058, "RCC_APB3LPENR"),
        (0x110, 0xE8FF_CBFF, "RCC_APB1LLPENR"),
        (0x114, 0x0000_0136, "RCC_APB1HLPENR"),
        (0x118, 0x31D7_3033, "RCC_APB2LPENR"),
        (0x11C, 0x0421_DEAA, "RCC_APB4LPENR"),
    ];
    assert_eq!(SLEEP_CLOCKS.len(), expected.len());
    for (index, ((offset, value, name), actual)) in
        expected.into_iter().zip(SLEEP_CLOCKS).enumerate()
    {
        assert_eq!(SLEEP_CLOCKS_OFFSET + 4 * index, offset, "{name}");
        assert_eq!(actual, value, "{name}");
    }
    const APB1L_TIM2LPEN: u32 = 1;
    let [_, _, _, _, _, apb1l, _, _, _] = SLEEP_CLOCKS;
    assert_ne!(apb1l & APB1L_TIM2LPEN, 0, "TIM2 runs in CSleep mode");
}

/// Another chip gives the safe state before a sleep clock register is written (SPH-CHIP-H7-047,
/// SPH-CHIP-H7-052).
/// @relation(SPH-CHIP-H7-047, SPH-CHIP-H7-052, scope=function, role=Verifies)
#[test]
fn another_chip_writes_no_sleep_clock() {
    let mut recording = Recording::new(0);
    recording.identity = false;
    reset_sequence(&mut recording, false, false);
    assert!(
        !recording.steps.contains(&Step::SleepClocks),
        "{:?}",
        recording.steps
    );
    assert_eq!(recording.steps.last(), Some(&Step::SafeState));
}
