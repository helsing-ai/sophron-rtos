// @relation(SPH-MC-022, SPH-MC-023, SPH-CHIP-RP2350-013, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    clippy::panic,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;
use crate::domain::{LAST_BUS, TIMER1, core1_passes};
use std::collections::BTreeMap;

/// One step of the start of core 1, as the recording steps see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Read(u32),
    Write(u32, u32),
    Release,
    SafeState,
}

/// A fault of the model of ACCESSCTRL, which the read-back must find.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Fault {
    /// Each register holds the access bits of the word written.
    None,
    /// The register at the offset keeps its old value after a write.
    Stuck(u32),
    /// The register at the offset reads with this bit flipped.
    Flipped(u32, u32),
    /// The write of ACCESSCTRL_LOCK does not lock core 1.
    NoLock,
    /// FORCE_CORE_NS does not hold the bit of core 1.
    NotForced,
    /// GPIO_NSMASK0 keeps a set bit.
    PinOpen,
}

/// A model of ACCESSCTRL that records each step: a write keeps the low byte of a bus register, as
/// the hardware does, and the fault changes one register.
struct Recording {
    registers: BTreeMap<u32, u32>,
    fault: Fault,
    starts: bool,
    steps: Vec<Step>,
}

impl Recording {
    fn new(fault: Fault) -> Recording {
        let mut registers = BTreeMap::new();
        let mut offset = FIRST_BUS;
        while offset <= LAST_BUS {
            // The reset value of each bus register: each initiator, Secure and Non-secure.
            registers.insert(offset, 0xff);
            offset += 4;
        }
        registers.insert(GPIO_NSMASK[0], 0xffff_ffff);
        registers.insert(GPIO_NSMASK[1], 0xffff_ffff);
        registers.insert(FORCE_CORE_NS, 0);
        // The DMA bit of ACCESSCTRL_LOCK reads 1 from reset.
        registers.insert(LOCK, 1 << 2);
        Recording {
            registers,
            fault,
            starts: true,
            steps: Vec::new(),
        }
    }

    fn stored(&self, offset: u32, value: u32) -> u32 {
        if offset == LOCK {
            let old = self.registers[&LOCK];
            if let Fault::NoLock = self.fault {
                return old;
            }
            return old | (value & 0xff);
        }
        if offset == FORCE_CORE_NS {
            if let Fault::NotForced = self.fault {
                return 0;
            }
            return value & 0xff;
        }
        if offset == GPIO_NSMASK[0] {
            if let Fault::PinOpen = self.fault {
                return value | 1;
            }
            return value;
        }
        if let Fault::Stuck(stuck) = self.fault
            && stuck == offset
        {
            return self.registers[&offset];
        }
        value & 0xff
    }
}

impl AccessRegisters for Recording {
    fn read(&mut self, offset: u32) -> u32 {
        self.steps.push(Step::Read(offset));
        let value = *self
            .registers
            .get(&offset)
            .expect("a register of ACCESSCTRL");
        if let Fault::Flipped(flipped, bit) = self.fault
            && flipped == offset
        {
            return value ^ bit;
        }
        value
    }

    fn write(&mut self, offset: u32, value: u32) {
        self.steps.push(Step::Write(offset, value));
        let stored = self.stored(offset, value);
        self.registers.insert(offset, stored);
    }
}

impl StartSteps for Recording {
    fn release(&mut self) -> bool {
        self.steps.push(Step::Release);
        self.starts
    }

    fn enter_safe_state(&mut self) {
        self.steps.push(Step::SafeState);
    }
}

/// Gives the steps of one start of core 1 with `fault`.
fn start_with(fault: Fault) -> Vec<Step> {
    let mut recording = Recording::new(fault);
    start_in_domain(&mut recording, &[]);
    recording.steps
}

/// Gives the index of the first step that matches `wanted`.
fn position(steps: &[Step], wanted: fn(&Step) -> bool) -> Option<usize> {
    steps.iter().position(wanted)
}

fn is_lock(step: &Step) -> bool {
    let Step::Write(offset, _) = step else {
        return false;
    };
    *offset == LOCK
}

fn is_bus_write(step: &Step) -> bool {
    let Step::Write(offset, _) = step else {
        return false;
    };
    (FIRST_BUS..=LAST_BUS).contains(offset)
}

/// Tells what the start does after the read-back, by the kind of each step after the lock.
fn outcome(steps: &[Step]) -> &'static str {
    let mut released = false;
    let mut safe = false;
    for step in steps {
        match step {
            Step::Read(_) | Step::Write(..) => {}
            Step::Release => released = true,
            Step::SafeState => safe = true,
        }
    }
    match (released, safe) {
        (true, false) => "released",
        (false, true) => "safe state",
        (true, true) => "released, then safe state",
        (false, false) => "nothing",
    }
}

/// @relation(SPH-MC-022, scope=function, role=Verifies)
#[test]
fn the_plan_holds_one_word_for_each_bus_register_from_rom_to_xip_aux() {
    assert_eq!(
        BUS_REGISTERS,
        usize::try_from((LAST_BUS - FIRST_BUS) / 4 + 1).expect("a small count"),
        "one word for each bus register"
    );
    assert_eq!(bus_offset(0), FIRST_BUS);
    assert_eq!(bus_offset(BUS_REGISTERS - 1), LAST_BUS);
}

/// The domain is programmed, then locked, then read back, and only then is core 1 released
/// (SPH-MC-022).
/// @relation(SPH-MC-022, SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn the_domain_is_programmed_locked_and_read_back_before_core_1_is_released() {
    let steps = start_with(Fault::None);
    assert_eq!(outcome(&steps), "released", "{steps:?}");
    let last_program = steps
        .iter()
        .rposition(is_bus_write)
        .expect("the domain is programmed");
    let force = position(&steps, |step| {
        *step == Step::Write(FORCE_CORE_NS, PASSWORD | FORCE_CORE1_NS)
    })
    .expect("FORCE_CORE_NS is set");
    let lock = position(&steps, is_lock).expect("the domain is locked");
    let release = position(&steps, |step| *step == Step::Release).expect("core 1 is released");
    assert!(
        last_program < lock,
        "each bus register is written before the lock"
    );
    assert!(force < lock, "FORCE_CORE_NS is set before the lock");
    assert_eq!(
        steps[lock],
        Step::Write(LOCK, PASSWORD | LOCK_CORE1),
        "the lock of core 1, with the password"
    );
    let reads_after_lock: Vec<u32> = steps[lock + 1..release]
        .iter()
        .filter_map(|step| {
            let Step::Read(offset) = step else {
                return None;
            };
            Some(*offset)
        })
        .collect();
    let mut wanted: Vec<u32> = (0..BUS_REGISTERS).map(bus_offset).collect();
    wanted.extend(GPIO_NSMASK);
    wanted.push(FORCE_CORE_NS);
    wanted.push(LOCK);
    assert_eq!(
        reads_after_lock, wanted,
        "each register of the domain is read back once after the lock and before the release"
    );
    assert!(
        steps[lock + 1..release]
            .iter()
            .all(|step| !matches!(step, Step::Write(..))),
        "no write between the lock and the release"
    );
    assert_eq!(steps.last(), Some(&Step::Release), "the release is last");
}

/// Each fault of the read-back commands the safe state, and core 1 is not released (SPH-MC-022).
/// @relation(SPH-MC-022, SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn a_read_back_that_differs_from_the_plan_commands_the_safe_state_and_core_1_stays_in_reset() {
    let faults = [
        Fault::None,
        Fault::Stuck(sram_of_core0()),
        Fault::Stuck(LAST_BUS),
        Fault::Flipped(FIRST_BUS, 1 << 5),
        Fault::Flipped(TIMER1, 1 << 4),
        Fault::NoLock,
        Fault::NotForced,
        Fault::PinOpen,
    ];
    for fault in faults {
        let steps = start_with(fault);
        let expected = match fault {
            Fault::None => "released",
            Fault::Stuck(_)
            | Fault::Flipped(..)
            | Fault::NoLock
            | Fault::NotForced
            | Fault::PinOpen => "safe state",
        };
        assert_eq!(outcome(&steps), expected, "{fault:?}: {steps:?}");
        if expected == "safe state" {
            assert_eq!(
                steps.last(),
                Some(&Step::SafeState),
                "{fault:?}: the safe state is the last step"
            );
            let lock = position(&steps, is_lock).expect("the domain is locked");
            let safe = position(&steps, |step| *step == Step::SafeState).expect("safe state");
            assert!(lock < safe, "{fault:?}: the read-back follows the lock");
        }
    }
}

/// The offset of the bus register of SRAM0, a bank of core 0 that core 1 must not pass.
fn sram_of_core0() -> u32 {
    crate::domain::sram(0)
}

/// A stuck register of a bank of core 0 keeps the reset value, which core 1 passes: the read-back
/// finds the hole in the domain before core 1 runs (SPH-MC-022).
/// @relation(SPH-MC-022, SPH-CHIP-RP2350-013, scope=function, role=Verifies)
#[test]
fn a_bank_of_core_0_that_stays_open_to_core_1_is_found_by_the_read_back() {
    let mut recording = Recording::new(Fault::Stuck(sram_of_core0()));
    let plan = program_domain(&mut recording, &[]);
    lock_domain(&mut recording);
    let index = usize::try_from((sram_of_core0() - FIRST_BUS) / 4).expect("a small index");
    assert!(
        !core1_passes(plan.words[index] & 0xff),
        "the plan closes SRAM0 to core 1"
    );
    assert!(
        core1_passes(recording.registers[&sram_of_core0()]),
        "the stuck register leaves SRAM0 open"
    );
    assert!(!domain_held(&mut recording, &plan));
}

/// A core 1 that does not start after a good read-back also commands the safe state.
/// @relation(SPH-MC-022, SPH-CHIP-RP2350-014, scope=function, role=Verifies)
#[test]
fn a_core_1_that_does_not_start_commands_the_safe_state_after_its_release() {
    let mut recording = Recording::new(Fault::None);
    recording.starts = false;
    start_in_domain(&mut recording, &[]);
    let tail: Vec<Step> = recording
        .steps
        .iter()
        .rev()
        .take(2)
        .rev()
        .copied()
        .collect();
    assert_eq!(tail, [Step::Release, Step::SafeState]);
}

/// Each bus register gets the word of the domain of core 1, with the password, and the read-back
/// compares against the same words (SPH-CHIP-RP2350-013).
/// @relation(SPH-CHIP-RP2350-013, SPH-MC-022, scope=function, role=Verifies)
#[test]
fn each_bus_register_gets_the_domain_word_with_the_password() {
    let mut recording = Recording::new(Fault::None);
    let plan = program_domain(&mut recording, &[]);
    for (index, word) in plan.words.iter().enumerate() {
        let offset = bus_offset(index);
        assert_eq!(*word, domain_word(offset, 0xff, &[]), "0x{offset:03x}");
        assert_eq!(word & 0xffff_0000, PASSWORD, "0x{offset:03x}");
        assert!(
            recording.steps.contains(&Step::Write(offset, *word)),
            "0x{offset:03x} is written"
        );
    }
    for mask in GPIO_NSMASK {
        assert!(recording.steps.contains(&Step::Write(mask, 0)));
    }
    lock_domain(&mut recording);
    assert!(domain_held(&mut recording, &plan));
}

/// A register that changes after the boot is found by a later comparison with the plan of the
/// boot, and the comparison writes no register, so it can run at an interval (SPH-MC-023).
/// @relation(SPH-MC-023, scope=function, role=Verifies)
#[test]
fn a_later_comparison_finds_a_register_that_changed_after_the_boot_and_writes_nothing() {
    let mut recording = Recording::new(Fault::None);
    assert!(
        set_domain_plan(&mut recording).1,
        "the boot read-back holds"
    );
    let plan = set_domain_plan(&mut Recording::new(Fault::None)).0;
    let before = recording.steps.len();
    assert!(
        domain_held(&mut recording, &plan),
        "no change: the domain holds"
    );
    assert!(
        domain_held(&mut recording, &plan),
        "a second comparison gives the same result"
    );
    let corrupted = [
        (sram_of_core0(), core1_bits()),
        (TIMER1, 0),
        (GPIO_NSMASK[1], 1 << 3),
        (FORCE_CORE_NS, 0),
        (LOCK, 1 << 2),
    ];
    for (offset, value) in corrupted {
        let mut changed = Recording::new(Fault::None);
        let _ = set_domain_plan(&mut changed);
        changed.registers.insert(offset, value);
        assert!(
            !domain_held(&mut changed, &plan),
            "0x{offset:03x} = 0x{value:x} after the boot is a difference"
        );
    }
    assert!(
        recording.steps[before..]
            .iter()
            .all(|step| matches!(step, Step::Read(_))),
        "a comparison only reads"
    );
}

/// The bits by which core 1 passes a bus register.
fn core1_bits() -> u32 {
    crate::domain::BUS_CORE1 | crate::domain::BUS_NSP | crate::domain::BUS_NSU
}

/// Programs and locks the domain of `recording` as the boot does, and gives the plan and the result
/// of the read-back.
fn set_domain_plan(recording: &mut Recording) -> (DomainPlan, bool) {
    let plan = program_domain(recording, &[]);
    lock_domain(recording);
    let held = domain_held(recording, &plan);
    (plan, held)
}
