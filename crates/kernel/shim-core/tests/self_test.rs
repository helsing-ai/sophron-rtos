// @relation(SPH-SHIM-060, SPH-SHIM-061, SPH-SHIM-062, SPH-PORT-091, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the self-test call in the shim core: one step of the self-test list for each call, the
//! time bound of a step, the read-back of the memory protection unit, and the image CRC step, which
//! checks one part of the images for each call.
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

use hs_sophron_shim_core::{BootAreas, Chip, DeviceAreas, Mechanism, SelfTestStep, ShimCore, Trap};
use hs_sophron_table::{GRANT_SELF_TEST, RegionEntry, Table};
use hs_sophron_task::{
    DeviceId, Span, StepResult, Syscall, SyscallReturn, TaskIndex, decode_return,
};
use support::{
    Action, KERNEL_LENGTH, KERNEL_START, MODEL_PART_BYTES, MODEL_TASK_AREAS, ModelArch, ModelChip,
    TASK_IMAGE_LENGTH, code_base, flash_byte, make_state, qm, regions_of, safety, set_call, table,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

/// The index of each step of the model list: the steps of the architecture layer, then those of
/// the chip layer.
const READ_BACK: u8 = 0;
const ARCH: u8 = 1;
const CRC: u8 = 2;
const CHIP: u8 = 3;

/// The result of a step.
const fn result(step: u8, passed: bool) -> StepResult {
    StepResult { step, passed }
}

/// Runs the steps of the architecture layer, so that the next call runs the image CRC step.
fn run_arch_steps(shim: &mut Shim<'_>) {
    assert_eq!(self_test(shim).step, READ_BACK);
    assert_eq!(self_test(shim).step, ARCH);
}

/// The test system: the supervisor, the `selftest` task with the grant, and a QM task.
fn system() -> Vec<u8> {
    table(&[safety(), safety().grants(GRANT_SELF_TEST), qm()], &[])
}

/// Boots the system, and blocks the supervisor so that the `selftest` task runs.
fn boot(bytes: &[u8], arch: ModelArch) -> Shim<'_> {
    let mut shim = ShimCore::boot(
        make_state(),
        bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        arch,
        ModelChip::new(),
    );
    assert!(!shim.halted(), "the test system boots");
    let recv = Syscall::Recv {
        mask: 1,
        accept_requests: false,
    };
    set_call(shim.arch_mut(), 0, recv, Span::EMPTY, Span::EMPTY);
    shim.trap(Trap::Syscall);
    assert_eq!(shim.running().map(|task| task.0), Some(1));
    shim
}

/// Makes one self-test call of task 1, and gives its result.
fn self_test(shim: &mut Shim<'_>) -> StepResult {
    set_call(
        shim.arch_mut(),
        1,
        Syscall::SelfTest,
        Span::EMPTY,
        Span::EMPTY,
    );
    shim.arch_mut().actions.clear();
    shim.trap(Trap::Syscall);
    let Some(Action::Result(1, words)) = shim
        .arch()
        .actions
        .iter()
        .rev()
        .find(|action| matches!(action, Action::Result(1, _)))
        .cloned()
    else {
        panic!("task 1 gets a result: {:?}", shim.arch().actions);
    };
    let Some(SyscallReturn::SelfTest(step)) = decode_return(&words) else {
        panic!("a self-test result: {words:?}");
    };
    step
}

/// The number of bytes of the image table that its CRC covers.
fn table_bytes(bytes: &[u8]) -> u32 {
    Table::parse(bytes).unwrap().crc_covered().len() as u32
}

/// The number of calls of the image CRC step that covers each image: one for each part.
fn crc_calls(bytes: &[u8]) -> u32 {
    let parts = |length: u32| length.div_ceil(MODEL_PART_BYTES);
    parts(table_bytes(bytes)) + parts(KERNEL_LENGTH) + 3 * parts(TASK_IMAGE_LENGTH)
}

/// @relation(SPH-SHIM-060, scope=function, role=Verifies)
#[test]
fn each_call_runs_the_next_step_and_the_list_starts_again_after_its_last_step() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    assert_eq!(
        self_test(&mut shim),
        result(READ_BACK, true),
        "the read-back"
    );
    assert_eq!(self_test(&mut shim), result(ARCH, true), "the arch step");
    assert!(
        shim.arch()
            .actions
            .contains(&Action::ArchStep(0, regions_of(1).to_vec())),
        "the arch step reads the regions of the caller: {:?}",
        shim.arch().actions
    );
    for call in 0..crc_calls(&bytes) {
        assert_eq!(self_test(&mut shim), result(CRC, true), "CRC part {call}");
    }
    assert_eq!(self_test(&mut shim), result(CHIP, true));
    assert!(shim.chip().actions.contains(&Action::ChipStep(0)));
    assert_eq!(
        self_test(&mut shim).step,
        READ_BACK,
        "the cycle starts again at the first step"
    );
    assert_eq!(
        shim.running().map(|task| task.0),
        Some(1),
        "the caller runs"
    );
}

/// @relation(SPH-SHIM-060, scope=function, role=Verifies)
#[test]
fn the_regions_of_the_caller_are_programmed_before_the_step_and_the_result_after_it() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    self_test(&mut shim);
    let actions = &shim.arch().actions;
    let programmed = actions
        .iter()
        .position(|action| *action == Action::Regions(regions_of(1).to_vec()))
        .expect("the regions of the caller");
    let step = actions
        .iter()
        .position(|action| matches!(action, Action::ReadBack(..)))
        .expect("the step");
    let result = actions
        .iter()
        .position(|action| matches!(action, Action::Result(1, _)))
        .expect("the result");
    let resumed = actions
        .iter()
        .rposition(|action| *action == Action::Select(Some(1)))
        .expect("the caller resumes");
    assert!(
        programmed < step && step < result && result < resumed,
        "{actions:?}"
    );
    let results = actions
        .iter()
        .filter(|action| matches!(action, Action::Result(1, _)))
        .count();
    assert_eq!(results, 1, "the task gets the result of the step only");
}

/// @relation(SPH-SHIM-060, scope=function, role=Verifies)
#[test]
fn a_step_that_finds_a_fault_fails_and_the_list_goes_on() {
    let bytes = system();
    let mut arch = ModelArch::new(8);
    arch.arch_step_results.insert(0, false);
    let mut shim = boot(&bytes, arch);
    assert_eq!(self_test(&mut shim), result(READ_BACK, true));
    assert_eq!(self_test(&mut shim), result(ARCH, false));
    assert_eq!(
        self_test(&mut shim).step,
        CRC,
        "a failure is data, not a fault"
    );
    assert!(!shim.halted());
    for _ in 1..crc_calls(&bytes) {
        self_test(&mut shim);
    }
    shim.chip_mut().chip_step_results.insert(0, false);
    assert_eq!(self_test(&mut shim), result(CHIP, false));
}

/// @relation(SPH-SHIM-060, scope=function, role=Verifies)
#[test]
fn a_step_that_takes_longer_than_its_bound_fails() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    // Each arch step has a bound of 5 µs, and the start and the end of a step read the time once.
    shim.chip_mut().tick_us = 5;
    assert_eq!(
        self_test(&mut shim),
        result(READ_BACK, true),
        "5 µs is the bound"
    );
    assert_eq!(self_test(&mut shim), result(ARCH, true));
    for _ in 0..crc_calls(&bytes) {
        self_test(&mut shim);
    }
    shim.chip_mut().tick_us = 6;
    assert_eq!(
        self_test(&mut shim),
        result(CHIP, false),
        "6 µs is past the bound of 5 µs"
    );
}

/// @relation(SPH-SHIM-060, SPH-KRN-070, scope=function, role=Verifies)
#[test]
fn a_self_test_call_without_the_grant_runs_no_step_and_faults_the_caller() {
    let bytes = table(&[safety(), qm(), qm()], &[]);
    let mut shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    );
    // The supervisor waits for the fault bit of the test tables.
    let recv = Syscall::Recv {
        mask: 1 << 31,
        accept_requests: false,
    };
    set_call(shim.arch_mut(), 0, recv, Span::EMPTY, Span::EMPTY);
    shim.trap(Trap::Syscall);
    assert_eq!(shim.running().map(|task| task.0), Some(1));
    set_call(
        shim.arch_mut(),
        1,
        Syscall::SelfTest,
        Span::EMPTY,
        Span::EMPTY,
    );
    shim.arch_mut().actions.clear();
    shim.trap(Trap::Syscall);
    assert!(
        !shim.arch().actions.iter().any(|action| matches!(
            action,
            Action::ArchStep(..) | Action::ReadBack(..) | Action::Read { .. }
        )),
        "no step runs: {:?}",
        shim.arch().actions
    );
    assert_eq!(
        shim.running().map(|task| task.0),
        Some(0),
        "the supervisor runs"
    );
}

/// Runs the arch steps, then gives the result of each call of the image CRC step for one cycle.
fn crc_cycle(shim: &mut Shim<'_>, calls: u32) -> Vec<StepResult> {
    run_arch_steps(shim);
    (0..calls).map(|_| self_test(shim)).collect()
}

/// Gives each flash read of the last call as an address and a length.
fn flash_reads(shim: &Shim<'_>) -> Vec<(u32, u32)> {
    shim.arch()
        .actions
        .iter()
        .filter_map(|action| match action {
            Action::Read { address, len } => Some((*address, *len as u32)),
            _ => None,
        })
        .collect()
}

/// The address of each byte of each image in the model flash.
fn image_bytes() -> std::collections::BTreeSet<u32> {
    let mut bytes: std::collections::BTreeSet<u32> =
        (KERNEL_START..KERNEL_START + KERNEL_LENGTH).collect();
    for task in 0..3 {
        bytes.extend(code_base(task)..code_base(task) + TASK_IMAGE_LENGTH);
    }
    bytes
}

/// @relation(SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn the_crc_parts_cover_each_image_in_one_cycle_and_no_part_is_longer_than_the_part_size() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    run_arch_steps(&mut shim);
    let mut covered = std::collections::BTreeSet::new();
    for call in 0..crc_calls(&bytes) {
        let step = self_test(&mut shim);
        assert_eq!(step, result(CRC, true));
        let reads = flash_reads(&shim);
        let read: u32 = reads.iter().map(|(_, len)| len).sum();
        assert!(read <= MODEL_PART_BYTES, "call {call} reads {read} bytes");
        for (address, len) in reads {
            let fresh = (address..address + len).all(|byte| covered.insert(byte));
            assert!(
                fresh,
                "call {call} reads no byte a second time in the cycle"
            );
        }
    }
    assert_eq!(covered, image_bytes(), "each byte of each image in flash");
    assert_eq!(
        self_test(&mut shim).step,
        CHIP,
        "the list goes on after the cycle"
    );
}

/// @relation(SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn a_changed_byte_of_an_image_fails_the_part_that_ends_that_image() {
    let bytes = system();
    let calls = crc_calls(&bytes);
    let table_parts = table_bytes(&bytes).div_ceil(MODEL_PART_BYTES);
    let kernel_parts = KERNEL_LENGTH.div_ceil(MODEL_PART_BYTES);
    let task_parts = TASK_IMAGE_LENGTH.div_ceil(MODEL_PART_BYTES);
    let cases = [
        (KERNEL_START, table_parts + kernel_parts - 1),
        (
            KERNEL_START + KERNEL_LENGTH - 1,
            table_parts + kernel_parts - 1,
        ),
        (code_base(0), table_parts + kernel_parts + task_parts - 1),
        (
            code_base(2) + TASK_IMAGE_LENGTH - 1,
            table_parts + kernel_parts + 3 * task_parts - 1,
        ),
    ];
    for (address, failing_call) in cases {
        let mut shim = boot(&bytes, ModelArch::new(8));
        shim.arch_mut()
            .flash
            .insert(address, flash_byte(address) ^ 0x10);
        let results = crc_cycle(&mut shim, calls);
        for (call, result) in results.iter().enumerate() {
            let expected = call as u32 != failing_call;
            assert_eq!(result.passed, expected, "0x{address:08x}, call {call}");
        }
        assert!(!shim.halted(), "a failure is data for the selftest task");
    }
}

/// @relation(SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn the_first_parts_of_a_cycle_check_the_image_table_and_read_no_flash() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    run_arch_steps(&mut shim);
    let table_parts = table_bytes(&bytes).div_ceil(MODEL_PART_BYTES);
    assert!(table_parts >= 2, "the test table needs more than one part");
    for part in 0..table_parts {
        shim.arch_mut().actions.clear();
        assert_eq!(self_test(&mut shim), result(CRC, true), "{part}");
        assert!(
            !shim
                .arch()
                .actions
                .iter()
                .any(|action| matches!(action, Action::Read { .. })),
            "the table is in the bytes of the shim core, part {part}"
        );
    }
    shim.arch_mut().actions.clear();
    self_test(&mut shim);
    assert!(
        shim.arch().actions.contains(&Action::Read {
            address: KERNEL_START,
            len: 64
        }),
        "the kernel image follows the table"
    );
}

/// @relation(SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn a_second_cycle_gives_the_same_results_as_the_first() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    let calls = crc_calls(&bytes);
    let first = crc_cycle(&mut shim, calls);
    assert_eq!(self_test(&mut shim).step, CHIP);
    let second = crc_cycle(&mut shim, calls);
    assert_eq!(first, second);
    assert!(second.iter().all(|result| result.passed));
}

/// The model chip with a self-test list that holds no image CRC step.
struct ChipWithoutCrcStep(ModelChip);

impl Chip for ChipWithoutCrcStep {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = &[];
    const SAFETY_MECHANISMS: &'static [Mechanism] = &[];

    fn alarm_irq(&self) -> u8 {
        self.0.alarm_irq()
    }

    fn prepare_peripherals(&mut self, regions: &[RegionEntry]) {
        self.0.prepare_peripherals(regions);
    }

    fn core(&self) -> u8 {
        self.0.core()
    }

    fn now_us(&mut self) -> u64 {
        self.0.now_us()
    }

    fn device_id(&mut self) -> Option<DeviceId> {
        self.0.device_id()
    }

    fn set_alarm(&mut self, at_us: Option<u64>) {
        self.0.set_alarm(at_us);
    }

    fn enter_safe_state(&mut self, secrets: &[RegionEntry]) {
        self.0.enter_safe_state(secrets);
    }

    fn acknowledge(&mut self, irq: u8) {
        self.0.acknowledge(irq);
    }

    fn reset_peripherals(&mut self, task: TaskIndex) {
        self.0.reset_peripherals(task);
    }
}

/// @relation(SPH-PORT-091, SPH-SHIM-062, scope=function, role=Verifies)
#[test]
fn a_target_without_a_valid_self_test_list_does_not_boot() {
    let bytes = system();
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ChipWithoutCrcStep(ModelChip::new()),
    );
    assert!(shim.halted(), "the safe state");
    assert!(shim.chip().0.safe);
    assert!(
        !shim
            .arch()
            .actions
            .iter()
            .any(|action| matches!(action, Action::Select(Some(_)))),
        "no task runs"
    );
}

/// @relation(SPH-SHIM-061, scope=function, role=Verifies)
#[test]
fn the_read_back_step_compares_the_registers_with_the_regions_of_the_caller() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    assert_eq!(self_test(&mut shim), result(READ_BACK, true));
    assert!(
        shim.arch()
            .actions
            .contains(&Action::ReadBack(regions_of(1).to_vec())),
        "the plan of the caller: {:?}",
        shim.arch().actions
    );
}

/// @relation(SPH-SHIM-061, scope=function, role=Verifies)
#[test]
fn a_region_register_that_changed_after_boot_fails_the_read_back_step() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    // A slot whose register no longer takes a value holds the data region of the supervisor while
    // the caller runs: the read-back finds it.
    shim.arch_mut().stuck_slot = Some(1);
    shim.arch_mut().mpu[1] = Some(regions_of(0)[1]);
    set_call(
        shim.arch_mut(),
        1,
        Syscall::SelfTest,
        Span::EMPTY,
        Span::EMPTY,
    );
    shim.trap(Trap::Syscall);
    let Some(Action::Result(1, words)) = shim
        .arch()
        .actions
        .iter()
        .rev()
        .find(|action| matches!(action, Action::Result(1, _)))
        .cloned()
    else {
        panic!("a result");
    };
    assert_eq!(
        decode_return(&words),
        Some(SyscallReturn::SelfTest(result(READ_BACK, false)))
    );
    assert!(!shim.halted(), "a failure is data for the selftest task");
}

/// @relation(SPH-SHIM-061, scope=function, role=Verifies)
#[test]
fn a_register_changed_while_the_caller_runs_fails_the_read_back_step() {
    let bytes = system();
    let mut shim = boot(&bytes, ModelArch::new(8));
    assert_eq!(self_test(&mut shim), result(READ_BACK, true));
    for _ in 0..crc_calls(&bytes) + 2 {
        self_test(&mut shim);
    }
    // A slot that no plan uses holds a region: a fault set a disabled slot.
    shim.arch_mut().stuck_slot = Some(7);
    shim.arch_mut().mpu[7] = Some(regions_of(0)[1]);
    assert_eq!(self_test(&mut shim), result(READ_BACK, false));
    shim.arch_mut().stuck_slot = None;
    for _ in 0..crc_calls(&bytes) + 2 {
        self_test(&mut shim);
    }
    assert_eq!(
        self_test(&mut shim),
        result(READ_BACK, true),
        "the next program of the regions writes the slot again"
    );
}
