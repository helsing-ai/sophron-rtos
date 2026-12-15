// @relation(SPH-SHIM-001, SPH-SHIM-002, SPH-SHIM-003, SPH-SHIM-010, SPH-SHIM-011, SPH-SHIM-012, SPH-SHIM-014, SPH-SHIM-015, SPH-SHIM-020, SPH-SHIM-021, SPH-SHIM-022, SPH-SHIM-023, SPH-SHIM-025, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the shim core against a model of the target.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_shim_core::{BootAreas, DeviceAreas, ShimCore, Trap};
use hs_sophron_task::{
    FaultKind, Request, Span, Start, Syscall, SyscallReturn, TaskId, TaskIndex, decode_return,
};
use support::{
    Action, MODEL_TASK_AREAS, ModelArch, ModelChip, data_base, make_state, qm, recv_all,
    regions_of, safety, set_call, table, take_order,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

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

/// The running task makes a system call, 1 µs after the previous one.
fn call(shim: &mut Shim<'_>, call: Syscall, outbox: Span, inbox: Span) {
    let task = shim.running().expect("a task runs").0;
    set_call(shim.arch_mut(), task, call, outbox, inbox);
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Syscall);
}

/// The running task blocks in a receive on every bit, with a full inbox.
fn block(shim: &mut Shim<'_>) {
    let task = shim.running().expect("a task runs").0;
    let (recv, outbox, inbox) = recv_all(task);
    call(shim, recv, outbox, inbox);
}

/// Gives the last result written into the context of a task.
fn last_result(shim: &Shim<'_>, task: u8) -> Option<SyscallReturn> {
    shim.arch().actions.iter().rev().find_map(|action| {
        let Action::Result(to, words) = action else {
            return None;
        };
        (*to == task).then(|| decode_return(words).expect("valid result words"))
    })
}

/// The first task gets its regions, which the shim core reads back (SPH-SHIM-059), and then runs.
/// @relation(SPH-SHIM-020, SPH-SHIM-022, scope=function, role=Verifies)
#[test]
fn boot_programs_the_regions_of_the_first_task_then_selects_it() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = boot(&bytes);
    assert!(!shim.halted());
    assert_eq!(shim.running(), Some(TaskIndex(0)));
    let actions = &shim.arch().actions;
    let n = actions.len();
    assert_eq!(actions[n - 3], Action::Regions(regions_of(0).to_vec()));
    assert_eq!(actions[n - 2], Action::ReadBack(regions_of(0).to_vec()));
    assert_eq!(actions[n - 1], Action::Select(Some(0)));
}

/// @relation(SPH-SHIM-022, scope=function, role=Verifies)
#[test]
fn each_switch_programs_only_the_regions_of_the_next_task() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    let actions = &shim.arch().actions;
    let n = actions.len();
    assert_eq!(actions[n - 2], Action::Regions(regions_of(1).to_vec()));
    assert_eq!(actions[n - 1], Action::Select(Some(1)));
}

/// @relation(SPH-SHIM-003, scope=function, role=Verifies)
#[test]
fn table_that_does_not_parse_enters_the_safe_state() {
    let shim = boot(&[0u8; 8]);
    assert!(shim.halted());
    assert!(shim.chip().safe);
    assert_eq!(shim.running(), None);
}

/// @relation(SPH-SHIM-003, scope=function, role=Verifies)
#[test]
fn task_with_more_regions_than_slots_enters_the_safe_state() {
    let bytes = table(&[safety()], &[]);
    let shim = ShimCore::boot(
        make_state(),
        &bytes[..],
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(1),
        ModelChip::new(),
    );
    assert!(shim.halted());
    assert!(
        !shim
            .arch()
            .actions
            .iter()
            .any(|action| matches!(action, Action::Select(Some(_)))),
        "no task runs"
    );
}

/// @relation(SPH-SHIM-010, SPH-SHIM-021, scope=function, role=Verifies)
#[test]
fn request_and_reply_copy_between_the_task_buffers() {
    let bytes = table(&[safety(), safety(), qm().sends(0b10)], &[]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    block(&mut shim);
    assert_eq!(shim.running(), Some(TaskIndex(2)));
    let outbox = Span {
        addr: data_base(2) + 0x200,
        len: 3,
    };
    let reply_inbox = Span {
        addr: data_base(2) + 0x300,
        len: 8,
    };
    shim.arch_mut().write(outbox.addr, &[1, 2, 3]);
    let send = Syscall::Send {
        to: TaskIndex(1),
        op: 7,
        len: 0,
        reply_capacity: 0,
    };
    call(&mut shim, send, outbox, reply_inbox);
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    assert_eq!(shim.arch().read(data_base(1), 3), [1, 2, 3]);
    let request = Request {
        sender: TaskId {
            index: TaskIndex(2),
            generation: 0,
        },
        op: 7,
        len: 3,
    };
    assert_eq!(last_result(&shim, 1), Some(SyscallReturn::Request(request)));
    let reply_box = Span {
        addr: data_base(1) + 0x400,
        len: 2,
    };
    shim.arch_mut().write(reply_box.addr, &[9, 8]);
    let reply = Syscall::Reply {
        to: request.sender,
        code: 5,
        len: 0,
    };
    call(&mut shim, reply, reply_box, Span::EMPTY);
    assert_eq!(shim.arch().read(reply_inbox.addr, 2), [9, 8]);
    block(&mut shim);
    assert_eq!(shim.running(), Some(TaskIndex(2)));
    assert_eq!(
        last_result(&shim, 2),
        Some(SyscallReturn::Reply { code: 5, len: 2 })
    );
}

/// @relation(SPH-SHIM-010, scope=function, role=Verifies)
#[test]
fn outbox_outside_the_regions_of_the_caller_is_a_memory_fault() {
    let bytes = table(&[safety(), safety(), qm().sends(0b10)], &[]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    block(&mut shim);
    let foreign = Span {
        addr: data_base(1),
        len: 4,
    };
    let send = Syscall::Send {
        to: TaskIndex(1),
        op: 0,
        len: 0,
        reply_capacity: 0,
    };
    call(&mut shim, send, foreign, Span::EMPTY);
    assert_eq!(
        shim.running(),
        Some(TaskIndex(0)),
        "the supervisor gets the report"
    );
    assert_eq!(
        last_result(&shim, 0),
        Some(SyscallReturn::Notified(1 << 31))
    );
    assert!(
        !shim
            .arch()
            .actions
            .iter()
            .any(|action| matches!(action, Action::Copy { .. })),
        "no byte is copied"
    );
}

/// @relation(SPH-SHIM-010, scope=function, role=Verifies)
#[test]
fn inbox_in_a_read_only_region_is_a_memory_fault() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    let code = Span {
        addr: regions_of(1)[0].base,
        len: 128,
    };
    let recv = Syscall::Recv {
        mask: 1,
        accept_requests: true,
    };
    call(&mut shim, recv, Span::EMPTY, code);
    assert_eq!(shim.running(), Some(TaskIndex(0)));
    assert_eq!(
        last_result(&shim, 0),
        Some(SyscallReturn::Notified(1 << 31))
    );
}

/// @relation(SPH-SHIM-015, scope=function, role=Verifies)
#[test]
fn malformed_call_words_are_a_system_call_violation() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    shim.arch_mut().calls.insert(1, [99, 0, 0, 0, 0, 0, 0, 0]);
    shim.trap(Trap::Syscall);
    assert_eq!(shim.running(), Some(TaskIndex(0)));
    assert_eq!(
        last_result(&shim, 0),
        Some(SyscallReturn::Notified(1 << 31))
    );
}

/// @relation(SPH-SHIM-011, scope=function, role=Verifies)
#[test]
fn task_fault_reaches_the_kernel_with_its_kind() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    shim.trap(Trap::TaskFault(Some(FaultKind::IllegalInstruction)));
    assert_eq!(shim.running(), Some(TaskIndex(0)));
    call(
        &mut shim,
        Syscall::Faults { part: 0 },
        Span::EMPTY,
        Span::EMPTY,
    );
    let Some(SyscallReturn::Faults(record)) = last_result(&shim, 0) else {
        panic!("a fault record");
    };
    assert_eq!(record.kinds[1], Some(FaultKind::IllegalInstruction));
}

/// @relation(SPH-SHIM-012, SPH-SHIM-025, scope=function, role=Verifies)
#[test]
fn privileged_fault_enters_the_safe_state_and_stays() {
    let bytes = table(&[safety(), qm()], &[(5, 1, 1)]);
    let mut shim = boot(&bytes);
    shim.trap(Trap::PrivilegedFault);
    assert!(shim.halted());
    assert!(shim.chip().safe);
    assert_eq!(shim.chip().alarm, None);
    let after = shim.arch().actions.len();
    shim.trap(Trap::Interrupt(5));
    shim.trap(Trap::Syscall);
    assert_eq!(
        shim.arch().actions.len(),
        after,
        "no trap acts after the safe state"
    );
}

/// @relation(SPH-SHIM-012, scope=function, role=Verifies)
#[test]
fn fault_of_unknown_kind_enters_the_safe_state() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    shim.trap(Trap::TaskFault(None));
    assert!(shim.halted());
}

/// @relation(SPH-SHIM-025, scope=function, role=Verifies)
#[test]
fn safety_fault_enters_the_safe_state_through_the_chip() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    shim.trap(Trap::TaskFault(Some(FaultKind::MemoryAccess)));
    assert!(shim.halted());
    assert_eq!(shim.chip().actions.last(), Some(&Action::SafeState));
    assert_eq!(shim.arch().actions.last(), Some(&Action::Select(None)));
}

/// The safe state reads no record of the image table before the outputs: it clears the alarm, ends
/// the task selection and calls the safe-state operation of the chip layer, and it masks the enabled
/// interrupt only when that operation returns (SPH-SHIM-025).
/// @relation(SPH-SHIM-025, scope=function, role=Verifies)
#[test]
fn the_safe_state_calls_the_chip_layer_before_it_masks_the_interrupts() {
    let bytes = table(&[safety(), qm()], &[(5, 1, 0b100)]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    call(
        &mut shim,
        Syscall::UnmaskIrq { irq: 5 },
        Span::EMPTY,
        Span::EMPTY,
    );
    assert!(shim.arch().actions.contains(&Action::Irq(5, true)));
    let _ = take_order();
    shim.trap(Trap::PrivilegedFault);
    assert_eq!(
        take_order(),
        [
            Action::Alarm(None),
            Action::Select(None),
            Action::SafeState,
            Action::Irq(5, false),
        ]
    );
}

/// @relation(SPH-SHIM-023, scope=function, role=Verifies)
#[test]
fn interrupt_is_enabled_only_after_its_owner_unmasks_it() {
    let bytes = table(&[safety(), qm()], &[(5, 1, 0b100)]);
    let mut shim = boot(&bytes);
    assert!(!shim.arch().actions.contains(&Action::Irq(5, true)));
    block(&mut shim);
    call(
        &mut shim,
        Syscall::UnmaskIrq { irq: 5 },
        Span::EMPTY,
        Span::EMPTY,
    );
    assert_eq!(
        shim.arch().actions.last().cloned(),
        Some(Action::Select(Some(1)))
    );
    assert!(shim.arch().actions.contains(&Action::Irq(5, true)));
    block(&mut shim);
    shim.trap(Trap::Interrupt(5));
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    assert!(
        shim.arch().actions.ends_with(&[
            Action::Irq(5, false),
            Action::Result(
                1,
                hs_sophron_task::encode_return(&SyscallReturn::Notified(0b100))
            ),
            Action::Regions(regions_of(1).to_vec()),
            Action::Select(Some(1)),
        ]),
        "the interrupt is masked before its owner runs: {:?}",
        shim.arch().actions
    );
}

/// @relation(SPH-SHIM-014, scope=function, role=Verifies)
#[test]
fn early_alarm_is_set_again_and_gives_no_event() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    call(
        &mut shim,
        Syscall::SetTimer {
            deadline_us: 500,
            bits: 1,
        },
        Span::EMPTY,
        Span::EMPTY,
    );
    let recv = Syscall::Recv {
        mask: 1,
        accept_requests: false,
    };
    call(&mut shim, recv, Span::EMPTY, Span::EMPTY);
    assert_eq!(shim.running(), Some(TaskIndex(1)));
    let armed = shim.chip().alarm.expect("an alarm is armed");
    shim.chip_mut().now_us = 100;
    shim.trap(Trap::Alarm);
    assert_eq!(
        shim.running(),
        Some(TaskIndex(1)),
        "no event before the deadline"
    );
    assert_eq!(shim.chip().alarm, Some(armed));
    shim.chip_mut().now_us = 500;
    shim.trap(Trap::Alarm);
    assert_eq!(shim.running(), Some(TaskIndex(0)));
    assert_eq!(last_result(&shim, 0), Some(SyscallReturn::Notified(1)));
}

/// @relation(SPH-SHIM-020, scope=function, role=Verifies)
#[test]
fn reset_comes_before_the_switch_to_the_restarted_task() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    shim.trap(Trap::TaskFault(Some(FaultKind::Panic)));
    call(
        &mut shim,
        Syscall::Restart { task: TaskIndex(1) },
        Span::EMPTY,
        Span::EMPTY,
    );
    let actions = &shim.arch().actions;
    let reset = actions
        .iter()
        .rposition(|a| matches!(a, Action::Reset { task: 1, .. }))
        .expect("a reset");
    block(&mut shim);
    let actions = &shim.arch().actions;
    let select = actions
        .iter()
        .rposition(|a| *a == Action::Select(Some(1)))
        .expect("the task runs again");
    assert!(reset < select);
}

/// Blocks every task in a receive on notifications only, so that no task runs and no alarm is set.
fn idle(shim: &mut Shim<'_>) {
    let recv = Syscall::Recv {
        mask: 1,
        accept_requests: false,
    };
    while shim.running().is_some() {
        call(shim, recv, Span::EMPTY, Span::EMPTY);
    }
}

/// @relation(SPH-SHIM-012, scope=function, role=Verifies)
#[test]
fn system_call_trap_while_no_task_runs_enters_the_safe_state() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    idle(&mut shim);
    shim.trap(Trap::Syscall);
    assert!(shim.halted());
}

/// @relation(SPH-SHIM-014, scope=function, role=Verifies)
#[test]
fn alarm_trap_with_no_alarm_armed_clears_the_alarm() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    idle(&mut shim);
    assert_eq!(shim.chip().alarm, None);
    shim.trap(Trap::Alarm);
    assert!(!shim.halted());
    assert_eq!(shim.running(), None);
    assert_eq!(shim.chip().actions.last(), Some(&Action::Alarm(None)));
}

/// @relation(SPH-SHIM-027, scope=function, role=Verifies)
#[test]
fn an_interrupt_is_acknowledged_in_its_controller_before_the_kernel_sees_it() {
    let bytes = table(&[safety(), qm()], &[(5, 1, 0b100)]);
    let mut shim = boot(&bytes);
    block(&mut shim);
    call(
        &mut shim,
        Syscall::UnmaskIrq { irq: 5 },
        Span::EMPTY,
        Span::EMPTY,
    );
    block(&mut shim);
    let before = shim.chip().actions.len();
    shim.trap(Trap::Interrupt(5));
    assert_eq!(
        shim.chip().actions.get(before),
        Some(&Action::Acknowledge(5)),
        "the acknowledgement comes first: {:?}",
        shim.chip().actions
    );
    assert_eq!(shim.running(), Some(TaskIndex(1)), "the owner gets its bit");
}

/// @relation(SPH-SHIM-028, SPH-SUP-011, scope=function, role=Verifies)
#[test]
fn a_restart_resets_the_peripherals_and_passes_the_start_kind() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    assert!(
        shim.arch().actions.iter().all(|action| match action {
            Action::Reset { start, .. } => *start == Start::Boot,
            _ => true,
        }),
        "each first start is a boot"
    );
    assert!(
        !shim
            .chip()
            .actions
            .iter()
            .any(|action| matches!(action, Action::ResetPeripherals(_))),
        "a boot resets no peripheral of a task"
    );
    block(&mut shim);
    shim.trap(Trap::TaskFault(Some(FaultKind::Panic)));
    call(
        &mut shim,
        Syscall::Restart { task: TaskIndex(1) },
        Span::EMPTY,
        Span::EMPTY,
    );
    let resets: Vec<&Action> = shim
        .chip()
        .actions
        .iter()
        .filter(|action| matches!(action, Action::ResetPeripherals(_)))
        .collect();
    assert_eq!(
        resets,
        [&Action::ResetPeripherals(1)],
        "the peripherals of the restarted task only"
    );
    let restart = shim
        .arch()
        .actions
        .iter()
        .rev()
        .find_map(|action| match action {
            Action::Reset { task: 1, start, .. } => Some(*start),
            _ => None,
        });
    assert_eq!(restart, Some(Start::Restart));
}
