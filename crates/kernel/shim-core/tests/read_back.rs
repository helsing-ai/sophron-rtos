// @relation(SPH-SHIM-059, SPH-STK-054, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the read-back of the memory protection unit at boot: the shim core reads the regions of
//! the first task back before the task runs, and commands the safe state when a register does not
//! hold its value.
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
use support::{
    Action, MODEL_TASK_AREAS, ModelArch, ModelChip, make_state, qm, recv_all, regions_of, safety,
    set_call, table,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

fn boot(bytes: &[u8], arch: ModelArch) -> Shim<'_> {
    ShimCore::boot(
        make_state(),
        bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        arch,
        ModelChip::new(),
    )
}

fn read_backs(shim: &Shim<'_>) -> Vec<Vec<hs_sophron_table::RegionEntry>> {
    shim.arch()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::ReadBack(regions) => Some(regions.clone()),
            _ => None,
        })
        .collect()
}

/// The regions of the first task are read back after they are programmed and before the task is
/// selected, and an intact memory protection unit boots.
/// @relation(SPH-SHIM-059, SPH-STK-054, scope=function, role=Verifies)
#[test]
fn the_regions_of_the_first_task_are_read_back_before_it_runs() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = boot(&bytes, ModelArch::new(8));
    assert!(!shim.halted());
    assert_eq!(read_backs(&shim), vec![regions_of(0).to_vec()]);
    let actions = &shim.arch().actions;
    let programmed = actions
        .iter()
        .position(|a| matches!(a, Action::Regions(_)))
        .expect("the regions are programmed");
    let read_back = actions
        .iter()
        .position(|a| matches!(a, Action::ReadBack(_)))
        .expect("the regions are read back");
    let selected = actions
        .iter()
        .position(|a| matches!(a, Action::Select(Some(0))))
        .expect("the first task runs");
    assert!(programmed < read_back && read_back < selected);
}

/// A region register that does not take its value commands the safe state, and the first task does
/// not run. Each slot that holds a region of the task, and a slot that the task does not use, is
/// tested.
/// @relation(SPH-SHIM-059, SPH-STK-054, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_take_its_value_commands_the_safe_state() {
    for slot in [0, 1] {
        let bytes = table(&[safety(), qm()], &[]);
        let mut arch = ModelArch::new(8);
        arch.stuck_slot = Some(slot);
        let shim = boot(&bytes, arch);
        assert!(shim.halted(), "slot {slot}");
        assert!(shim.chip().safe, "slot {slot}");
        assert!(
            !shim
                .arch()
                .actions
                .iter()
                .any(|a| matches!(a, Action::Select(Some(_)))),
            "no task runs with slot {slot} stuck"
        );
    }
}

/// A slot that the task does not use and that still holds an enabled region from earlier code is a
/// difference from the region plan.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_slot_left_enabled_by_earlier_code_commands_the_safe_state() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut arch = ModelArch::new(8);
    arch.mpu[5] = Some(regions_of(3)[1]);
    arch.stuck_slot = Some(5);
    let shim = boot(&bytes, arch);
    assert!(shim.halted());
}

/// The read-back runs one time at boot. A later switch to another task programs its regions with no
/// read-back, so that a task switch does not take the time of the test.
/// @relation(SPH-SHIM-059, scope=function, role=Verifies)
#[test]
fn a_later_task_switch_does_not_read_back() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes, ModelArch::new(8));
    let (call, outbox, inbox) = recv_all(0);
    set_call(shim.arch_mut(), 0, call, outbox, inbox);
    shim.trap(Trap::Syscall);
    assert!(!shim.halted());
    assert!(
        shim.arch()
            .actions
            .iter()
            .any(|a| matches!(a, Action::Select(Some(1)))),
        "the second task runs"
    );
    assert_eq!(read_backs(&shim).len(), 1);
}
