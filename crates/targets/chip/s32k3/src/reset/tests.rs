// @relation(SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-025, SPH-CHIP-S32K3-003, SPH-CHIP-S32K3-006, SPH-CHIP-S32K3-008, SPH-PORT-099, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use super::*;
use hs_sophron_table::{Band, IrqEntry, TableHeader, TaskEntry, encode};

/// One step of the reset handler, as the recording steps see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Pins,
    Identity,
    Clocks,
    SafeState,
}

/// Steps that record their order, with the result of the identity check and of the clock start.
struct Recording {
    identity: bool,
    clocks_start: bool,
    steps: Vec<Step>,
}

impl ResetSteps for Recording {
    fn pins_inactive(&mut self) {
        self.steps.push(Step::Pins);
    }
    fn identity_holds(&mut self) -> bool {
        self.steps.push(Step::Identity);
        self.identity
    }
    fn start_clocks(&mut self) -> bool {
        self.steps.push(Step::Clocks);
        self.clocks_start
    }
    fn enter_safe_state(&mut self) {
        self.steps.push(Step::SafeState);
    }
}

fn steps_of(identity: bool, clocks_start: bool) -> Vec<Step> {
    let mut recording = Recording {
        identity,
        clocks_start,
        steps: Vec::new(),
    };
    reset_sequence(&mut recording);
    recording.steps
}

/// The controlled pins come first, then the identity of the chip, then the clocks.
/// @relation(SPH-CHIP-S32K3-008, SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn the_reset_sets_the_pins_then_checks_the_identity_then_starts_the_clocks() {
    assert_eq!(
        steps_of(true, true),
        [Step::Pins, Step::Identity, Step::Clocks]
    );
}

/// An identity of another chip gives the safe state before a clock register is written.
/// @relation(SPH-PORT-099, scope=function, role=Verifies)
#[test]
fn another_chip_gives_the_safe_state_before_the_clocks() {
    assert_eq!(
        steps_of(false, true),
        [Step::Pins, Step::Identity, Step::SafeState]
    );
}

/// A clock that does not start gives the safe state.
/// @relation(SPH-CHIP-S32K3-004, scope=function, role=Verifies)
#[test]
fn a_clock_that_does_not_start_gives_the_safe_state() {
    assert_eq!(
        steps_of(true, false),
        [Step::Pins, Step::Identity, Step::Clocks, Step::SafeState]
    );
}

/// The SRAM bounds of the start-up test: 768 KiB from 0x2040_0000, aligned to the 64-bit words of
/// its ECC (SPH-CHIP-S32K3-003).
/// @relation(SPH-CHIP-S32K3-003, scope=function, role=Verifies)
#[test]
fn the_sram_is_768_kib_of_double_words() {
    assert_eq!(SRAM_START, 0x2040_0000);
    assert_eq!(SRAM_END - SRAM_START, 768 * 1024);
    assert_eq!(SRAM_START % 8, 0);
}

/// A writer that records each routing write.
#[derive(Default)]
struct Writes(Vec<(u8, u16)>);

impl RoutingWrites for Writes {
    fn route(&mut self, irq: u8, value: u16) {
        self.0.push((irq, value));
    }
}

/// Gives an image table with one task and the interrupts `irqs`.
fn table_with(irqs: &[u8]) -> Vec<u8> {
    let task = TaskEntry {
        name: [0; 16],
        band: Band::Safety,
        priority: 0,
        first_region: 0,
        region_count: 0,
        restart_times: 0,
        restart_window_s: 0,
        budget_us: 1000,
        stack_bytes: 1024,
        send_mask: 0,
        post_mask: 0,
        period_us: 1000,
        period_budget_us: 1000,
        grants: 0,
    };
    let irqs: Vec<IrqEntry> = irqs
        .iter()
        .map(|&irq| IrqEntry {
            irq,
            owner: 0,
            bits: 1,
        })
        .collect();
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 16,
        mpu_flags: 1,
        supervisor: 0,
        fault_bits: 1 << 31,
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let mut buffer = vec![0u8; 1024];
    let len = encode(&header, &[task], &irqs, &[], &mut buffer).expect("the table encodes");
    buffer.truncate(len);
    buffer
}

/// @relation(SPH-CHIP-S32K3-006, scope=function, role=Verifies)
#[test]
fn the_alarm_and_each_interrupt_of_the_table_go_to_cm7_0_only_and_are_locked() {
    let bytes = table_with(&[147, 224]);
    let table = Table::parse(&bytes).expect("the table parses");
    let mut writes = Writes::default();
    route_interrupts(&mut writes, &table);
    assert_eq!(
        writes.0,
        [
            (39, 0x8001),
            (37, 0x8001),
            (189, 0x8001),
            (84, 0x8001),
            (147, 0x8001),
            (224, 0x8001)
        ],
        "IRSPRC39 (STM_0), IRSPRC37 (ERM), IRSPRC189 (FCCU), IRSPRC84 (CMU_0), IRSPRC147 (LPUART6) and IRSPRC224 (GMAC), each LOCK and M7_0"
    );
}

/// @relation(SPH-CHIP-S32K3-006, SPH-CHIP-S32K3-024, SPH-CHIP-S32K3-025, scope=function, role=Verifies)
#[test]
fn a_table_with_no_interrupt_routes_the_alarm_and_the_fault_interrupts_only() {
    let bytes = table_with(&[]);
    let table = Table::parse(&bytes).expect("the table parses");
    let mut writes = Writes::default();
    route_interrupts(&mut writes, &table);
    assert_eq!(
        writes.0,
        [
            (ALARM_IRQ, ROUTE_CM7_0_LOCKED),
            (37, ROUTE_CM7_0_LOCKED),
            (189, ROUTE_CM7_0_LOCKED),
            (84, ROUTE_CM7_0_LOCKED)
        ]
    );
}

/// @relation(SPH-CHIP-S32K3-006, scope=function, role=Verifies)
#[test]
fn the_routing_word_sets_lock_and_m7_0_and_no_other_core() {
    assert_eq!(ROUTE_CM7_0_LOCKED & 0x8000, 0x8000, "LOCK");
    assert_eq!(ROUTE_CM7_0_LOCKED & 0x000F, 0x0001, "M7_0 only");
}
