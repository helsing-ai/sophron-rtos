// @relation(SPH-SHIM-003, SPH-SHIM-004, SPH-SHIM-005, SPH-SHIM-006, SPH-SHIM-024, SPH-MC-006, SPH-SHIM-082, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the boot sequence of the shim core: the checks of the region plan, the memory set to
//! zero, and the first context of each task.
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

use hs_sophron_shim_core::{BootAreas, CoreState, DeviceAreas, ShimCore, Trap};
use hs_sophron_table::{REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_WRITE, RegionEntry};
use hs_sophron_task::{FaultKind, Start};
use support::{
    Action, DATA_SIZE, FRAME_BYTES, MEMORY_BASE, MODEL_TASK_AREAS, ModelArch, ModelChip,
    STACK_BYTES, code_base, data_base, make_state, qm, regions_of, safety, table, table_of,
    table_of_core,
};

fn boot_with(bytes: &[u8], arch: ModelArch) -> ShimCore<'_, '_, ModelArch, ModelChip> {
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

fn no_task_runs(actions: &[Action]) -> bool {
    !actions
        .iter()
        .any(|action| matches!(action, Action::Select(Some(_))))
}

/// A cell region that one task writes, after the two regions of the task.
fn cell_region() -> RegionEntry {
    RegionEntry {
        base: MEMORY_BASE + 0x8000,
        size: 0x100,
        attributes: REGION_READ | REGION_WRITE,
    }
}

/// @relation(SPH-SHIM-004, scope=function, role=Verifies)
#[test]
fn boot_zeroes_each_writable_memory_region_before_the_first_task_runs() {
    let mut writer = regions_of(1).to_vec();
    writer.push(cell_region());
    let bytes = table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), writer, STACK_BYTES),
        ],
        &[],
    );
    let mut arch = ModelArch::new(8);
    arch.write(data_base(0), &[0xAA; 16]);
    arch.write(MEMORY_BASE + 0x8000, &[0xAA; 16]);
    let shim = boot_with(&bytes, arch);
    assert!(!shim.halted());
    assert_eq!(shim.arch().read(data_base(0), 16), &[0; 16]);
    assert_eq!(shim.arch().read(MEMORY_BASE + 0x8000, 16), &[0; 16]);
    let actions = &shim.arch().actions;
    let zeroed: Vec<_> = actions
        .iter()
        .filter_map(|action| match action {
            Action::Zero { base, size } => Some((*base, *size)),
            _ => None,
        })
        .collect();
    assert_eq!(
        zeroed,
        vec![
            (data_base(0), DATA_SIZE),
            (data_base(1), DATA_SIZE),
            (MEMORY_BASE + 0x8000, 0x100)
        ]
    );
    let last_zero = actions
        .iter()
        .rposition(|a| matches!(a, Action::Zero { .. }))
        .unwrap();
    let first_select = actions
        .iter()
        .position(|a| matches!(a, Action::Select(Some(_))))
        .unwrap();
    assert!(last_zero < first_select);
}

/// @relation(SPH-SHIM-004, scope=function, role=Verifies)
#[test]
fn boot_leaves_code_read_only_and_device_regions_unchanged() {
    let mut reader = regions_of(1).to_vec();
    reader.push(RegionEntry {
        attributes: REGION_READ,
        ..cell_region()
    });
    reader.push(RegionEntry {
        base: 0x4000_0000,
        size: 0x1000,
        attributes: REGION_READ | REGION_WRITE | REGION_DEVICE,
    });
    let bytes = table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), reader, STACK_BYTES),
        ],
        &[],
    );
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(!shim.halted());
    for action in &shim.arch().actions {
        let Action::Zero { base, .. } = action else {
            continue;
        };
        assert!(
            *base == data_base(0) || *base == data_base(1),
            "only the data regions are zeroed, not 0x{base:08x}"
        );
    }
}

/// @relation(SPH-SHIM-005, SPH-SHIM-006, SPH-SHIM-024, scope=function, role=Verifies)
#[test]
fn boot_sets_each_task_to_its_entry_point_after_the_zeroing() {
    let bytes = table(&[safety(), qm(), qm()], &[]);
    let shim = boot_with(&bytes, ModelArch::new(8));
    let actions = &shim.arch().actions;
    for task in 0..3u8 {
        let expected = Action::Reset {
            task,
            entry: code_base(task),
            stack_base: data_base(task),
            stack_top: data_base(task) + STACK_BYTES,
            start: Start::Boot,
        };
        let reset = actions
            .iter()
            .position(|a| *a == expected)
            .unwrap_or_else(|| panic!("task {task} is reset to its entry point"));
        let last_zero = actions
            .iter()
            .rposition(|a| matches!(a, Action::Zero { .. }))
            .unwrap();
        let first_select = actions
            .iter()
            .position(|a| matches!(a, Action::Select(Some(_))))
            .unwrap();
        assert!(last_zero < reset && reset < first_select);
    }
}

/// @relation(SPH-SHIM-006, scope=function, role=Verifies)
#[test]
fn code_region_without_execute_access_enters_the_safe_state() {
    let mut regions = regions_of(0).to_vec();
    regions[0].attributes = REGION_READ;
    let bytes = table_of(&[(safety(), regions, STACK_BYTES)], &[]);
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(shim.halted());
    assert!(no_task_runs(&shim.arch().actions));
}

/// @relation(SPH-SHIM-006, scope=function, role=Verifies)
#[test]
fn data_region_without_write_access_enters_the_safe_state() {
    let mut regions = regions_of(0).to_vec();
    regions[1].attributes = REGION_READ;
    let bytes = table_of(&[(safety(), regions, STACK_BYTES)], &[]);
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(shim.halted());
    assert!(no_task_runs(&shim.arch().actions));
}

/// @relation(SPH-SHIM-006, scope=function, role=Verifies)
#[test]
fn stack_larger_than_the_data_region_enters_the_safe_state() {
    let bytes = table_of(&[(safety(), regions_of(0).to_vec(), DATA_SIZE + 8)], &[]);
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(shim.halted());
    assert!(no_task_runs(&shim.arch().actions));
}

/// @relation(SPH-SHIM-006, scope=function, role=Verifies)
#[test]
fn stack_smaller_than_the_first_context_enters_the_safe_state() {
    let bytes = table_of(&[(safety(), regions_of(0).to_vec(), FRAME_BYTES - 8)], &[]);
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(shim.halted());
    assert!(no_task_runs(&shim.arch().actions));
}

/// @relation(SPH-SHIM-006, scope=function, role=Verifies)
#[test]
fn stack_top_not_aligned_to_eight_bytes_enters_the_safe_state() {
    let bytes = table_of(&[(safety(), regions_of(0).to_vec(), STACK_BYTES + 4)], &[]);
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(shim.halted());
    assert!(no_task_runs(&shim.arch().actions));
}

/// @relation(SPH-SHIM-006, scope=function, role=Verifies)
#[test]
fn task_with_one_region_enters_the_safe_state() {
    let regions = vec![RegionEntry {
        base: code_base(0),
        size: 0x1000,
        attributes: REGION_READ | REGION_EXECUTE,
    }];
    let bytes = table_of(&[(safety(), regions, 0)], &[]);
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(shim.halted());
    assert!(no_task_runs(&shim.arch().actions));
}

/// @relation(SPH-SHIM-003, scope=function, role=Verifies)
#[test]
fn region_rules_that_the_architecture_refuses_enter_the_safe_state() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut arch = ModelArch::new(8);
    arch.accepted_rules = hs_sophron_table::MPU_BACKGROUND_DISABLED | hs_sophron_table::MPU_PMSAV8;
    let shim = boot_with(&bytes, arch);
    assert!(shim.halted(), "a PMSAv7 table on a PMSAv8 layer is refused");
    let actions = &shim.arch().actions;
    assert!(no_task_runs(actions));
    assert!(!actions.iter().any(|a| matches!(a, Action::Zero { .. })));
}

/// @relation(SPH-SHIM-003, scope=function, role=Verifies)
#[test]
fn region_that_the_architecture_cannot_program_enters_the_safe_state() {
    let mut regions = regions_of(0).to_vec();
    regions.push(RegionEntry {
        base: MEMORY_BASE + 0x8000,
        size: 0x300,
        attributes: REGION_READ,
    });
    let bytes = table_of(&[(safety(), regions, STACK_BYTES)], &[]);
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(shim.halted());
    let actions = &shim.arch().actions;
    assert!(no_task_runs(actions));
    assert!(
        !actions.iter().any(|a| matches!(a, Action::Zero { .. })),
        "the safe state comes before any change of memory"
    );
}

/// @relation(SPH-MC-006, scope=function, role=Verifies)
#[test]
fn a_table_part_of_another_core_enters_the_safe_state() {
    let bytes = core1_table();
    let shim = boot_with(&bytes, ModelArch::new(8));
    assert!(shim.halted(), "core 0 refuses the table part of core 1");
    assert!(no_task_runs(&shim.arch().actions));
}

fn core1_table() -> Vec<u8> {
    let tasks = [
        (safety(), regions_of(0).to_vec(), STACK_BYTES),
        (qm(), regions_of(1).to_vec(), STACK_BYTES),
    ];
    table_of_core(&tasks, &[], 1)
}

/// @relation(SPH-MC-006, scope=function, role=Verifies)
#[test]
fn a_table_part_of_its_own_core_boots() {
    let bytes = core1_table();
    let mut chip = ModelChip::new();
    chip.core = 1;
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        chip,
    );
    assert!(!shim.halted(), "core 1 accepts the table part of core 1");
}

/// The boot sets each value of the state of the shim core in place: a state that already ran a
/// system, with a task that faulted, boots to the same actions as a state that never ran
/// (SPH-SHIM-082).
/// @relation(SPH-SHIM-082, scope=function, role=Verifies)
#[test]
fn a_state_that_ran_boots_as_a_new_state() {
    let bytes = table(&[safety(), qm()], &[(7, 1, 1)]);
    let mut fresh = CoreState::INITIAL;
    let expected = ShimCore::boot(
        &mut fresh,
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    assert!(!expected.halted());
    let expected_arch = expected.arch().actions.clone();
    let expected_chip = expected.chip().actions.clone();
    let mut used = CoreState::INITIAL;
    {
        let mut first = ShimCore::boot(
            &mut used,
            &bytes,
            &BootAreas {
                memory: &MODEL_TASK_AREAS,
                board: DeviceAreas::NONE,
            },
            ModelArch::new(8),
            ModelChip::new(),
        );
        first.trap(Trap::TaskFault(Some(FaultKind::Panic)));
        assert!(
            first.halted(),
            "a fault of the safety task commands the safe state"
        );
    }
    let again = ShimCore::boot(
        &mut used,
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    assert!(
        !again.halted(),
        "the boot clears the safe state of the earlier run"
    );
    assert_eq!(again.arch().actions, expected_arch);
    assert_eq!(again.chip().actions, expected_chip);
}
