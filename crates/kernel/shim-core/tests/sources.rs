// @relation(SPH-SHIM-023, SPH-SHIM-048, SPH-SHIM-049, SPH-PORT-066, SPH-MC-015, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the sources of a divided interrupt line: the model chip divides line 28 into sources 64
//! to 71, one for each bit of its pending word.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_shim_core::{BootAreas, DeviceAreas, ShimCore, Trap};
use hs_sophron_task::{Span, Syscall, SyscallReturn, TaskIndex, decode_return};
use support::{
    Action, DIVIDED_LINE, MODEL_TASK_AREAS, ModelArch, ModelChip, make_state, qm, recv_all, safety,
    set_call, table,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

/// Task 1 owns source 64 with bit 0b10; task 2 owns source 65 with bit 0b100.
const IRQS: [(u8, u8, u32); 2] = [(64, 1, 0b10), (65, 2, 0b100)];

fn boot(table: &[u8]) -> Shim<'_> {
    ShimCore::boot(
        make_state(),
        table,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    )
}

fn call(shim: &mut Shim<'_>, call: Syscall) {
    let task = shim.running().expect("a task runs").0;
    set_call(shim.arch_mut(), task, call, Span::EMPTY, Span::EMPTY);
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Syscall);
}

fn block(shim: &mut Shim<'_>) {
    let task = shim.running().expect("a task runs").0;
    let (recv, outbox, inbox) = recv_all(task);
    set_call(shim.arch_mut(), task, recv, outbox, inbox);
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Syscall);
}

/// Boots, lets the supervisor block, and lets task 1 and task 2 each unmask their source and block.
fn waiting(bytes: &[u8]) -> Shim<'_> {
    let mut shim = boot(bytes);
    block(&mut shim);
    call(&mut shim, Syscall::UnmaskIrq { irq: 64 });
    block(&mut shim);
    call(&mut shim, Syscall::UnmaskIrq { irq: 65 });
    block(&mut shim);
    shim
}

/// Gives the bits of the last notification result of task `task`.
fn notified(shim: &Shim<'_>, task: u8) -> Option<u32> {
    for action in shim.arch().actions.iter().rev() {
        let Action::Result(to, words) = action else {
            continue;
        };
        if *to != task {
            continue;
        }
        if let Some(SyscallReturn::Notified(bits)) = decode_return(words) {
            return Some(bits);
        }
        return None;
    }
    None
}

/// @relation(SPH-SHIM-023, scope=function, role=Verifies)
#[test]
fn the_line_is_enabled_once_and_stays_enabled_while_one_source_is_unmasked() {
    let bytes = table(&[safety(), qm(), qm()], &IRQS);
    let mut shim = boot(&bytes);
    block(&mut shim);
    call(&mut shim, Syscall::UnmaskIrq { irq: 64 });
    assert_eq!(
        shim.arch()
            .actions
            .iter()
            .filter(|action| **action == Action::Irq(DIVIDED_LINE, true))
            .count(),
        1,
        "the line is enabled, not the source number: {:?}",
        shim.arch().actions
    );
    assert!(!shim.arch().actions.contains(&Action::Irq(64, true)));
}

/// @relation(SPH-SHIM-048, scope=function, role=Verifies)
#[test]
fn one_trap_of_the_line_gives_each_owner_its_own_event() {
    let bytes = table(&[safety(), qm(), qm()], &IRQS);
    let mut shim = waiting(&bytes);
    shim.chip_mut().pending = 0b11;
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    assert!(!shim.halted(), "no event names the line itself");
    assert!(
        shim.chip()
            .actions
            .contains(&Action::ReadSources(DIVIDED_LINE))
    );
    assert_eq!(
        shim.running(),
        Some(TaskIndex(1)),
        "task 1 has the higher priority"
    );
    assert_eq!(notified(&shim, 1), Some(0b10));
    // Task 2 holds its event in the kernel core, and gets it when task 1 waits again.
    block(&mut shim);
    assert_eq!(shim.running(), Some(TaskIndex(2)));
    assert_eq!(notified(&shim, 2), Some(0b100));
    assert!(
        !shim
            .chip()
            .actions
            .contains(&Action::Acknowledge(DIVIDED_LINE)),
        "the read of the sources clears them"
    );
}

/// @relation(SPH-SHIM-049, SPH-SHIM-023, scope=function, role=Verifies)
#[test]
fn a_masked_source_is_held_and_given_after_its_unmask() {
    let bytes = table(&[safety(), qm(), qm()], &IRQS);
    let mut shim = waiting(&bytes);
    // Source 64 fires: task 1 runs, and the kernel masks source 64 until task 1 unmasks it.
    shim.chip_mut().pending = 0b01;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    assert!(
        !shim
            .arch()
            .actions
            .contains(&Action::Irq(DIVIDED_LINE, false)),
        "source 65 is unmasked, so the line stays enabled"
    );
    // Source 64 fires again while it is masked: the shim core holds it and gives no event.
    let before = shim.arch().actions.len();
    shim.chip_mut().pending = 0b01;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    assert!(
        !shim.halted(),
        "the kernel core never sees a masked interrupt"
    );
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    assert!(
        !shim.arch().actions[before..]
            .iter()
            .any(|action| matches!(action, Action::Result(..)))
    );
    // Task 1 unmasks source 64 and waits: the held event wakes it at once.
    call(&mut shim, Syscall::UnmaskIrq { irq: 64 });
    block(&mut shim);
    assert_eq!(
        shim.running(),
        Some(TaskIndex(1)),
        "the held event is given"
    );
    assert_eq!(notified(&shim, 1), Some(0b10));
}

/// @relation(SPH-SHIM-023, scope=function, role=Verifies)
#[test]
fn the_line_is_disabled_only_when_each_source_is_masked() {
    let bytes = table(&[safety(), qm(), qm()], &IRQS);
    let mut shim = waiting(&bytes);
    shim.chip_mut().pending = 0b11;
    shim.trap(Trap::Interrupt(DIVIDED_LINE));
    assert_eq!(
        shim.arch()
            .actions
            .iter()
            .rev()
            .find(|action| matches!(action, Action::Irq(DIVIDED_LINE, _))),
        Some(&Action::Irq(DIVIDED_LINE, false)),
        "both sources are masked after their events"
    );
}

/// Gives each notification result of the trace, with the task that got it.
fn notifications(shim: &Shim<'_>) -> Vec<(u8, u32)> {
    let mut found = Vec::new();
    for action in &shim.arch().actions {
        let Action::Result(to, words) = action else {
            continue;
        };
        if let Some(SyscallReturn::Notified(bits)) = decode_return(words) {
            found.push((*to, bits));
        }
    }
    found
}

/// A post from another core rings the doorbell with bits that the sender chooses. Whatever the
/// sender writes, each receiving task gets only the bits of its own interrupt record of the image
/// table, and a doorbell bit that no record names gives no notification (SPH-MC-015).
/// @relation(SPH-MC-015, scope=function, role=Verifies)
#[test]
fn the_bits_of_a_doorbell_post_come_from_the_image_table_of_the_receiver() {
    let bytes = table(&[safety(), qm(), qm()], &IRQS);
    for written in [
        0b01_u32,
        0b10,
        0b11,
        0xff,
        0b1111_1100,
        0xffff_ffff,
        0xffff_ff00,
    ] {
        let mut shim = waiting(&bytes);
        let before = notifications(&shim).len();
        shim.chip_mut().pending = written;
        shim.chip_mut().now_us += 1;
        shim.trap(Trap::Interrupt(DIVIDED_LINE));
        // Each task that got an event waits again, so that each held event is given.
        for _ in 0..2 {
            if shim.running().is_some_and(|task| task.0 != 0) {
                block(&mut shim);
            }
        }
        assert!(
            !shim.halted(),
            "0x{written:x}: no event reaches the kernel as a fault"
        );
        let given = notifications(&shim)[before..].to_vec();
        let mut expected = Vec::new();
        for (source, owner, bits) in IRQS {
            if written & (1 << (source - 64)) != 0 {
                expected.push((owner, bits));
            }
        }
        assert_eq!(
            given, expected,
            "0x{written:x}: each owner gets the bits of its record, and nothing else"
        );
    }
}
