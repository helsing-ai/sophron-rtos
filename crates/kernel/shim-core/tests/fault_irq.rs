// @relation(SPH-SHIM-063, SPH-SHIM-064, SPH-PORT-087, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the fault interrupts of the chip layer in the shim core: the enable at boot, the refusal
//! of a table or an alarm that names one, and the decision of the chip layer on a trap.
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

use hs_sophron_shim_core::{BootAreas, Chip, DeviceAreas, Mechanism, SelfTestStep, ShimCore, Trap};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::{DeviceId, TaskIndex};
use support::{
    Action, MODEL_ALARM_IRQ, MODEL_FAULT_IRQS, MODEL_TASK_AREAS, ModelArch, ModelChip, make_state,
    qm, safety, table,
};

type Shim<'table> = ShimCore<'table, 'table, ModelArch, ModelChip>;

fn boot(bytes: &[u8]) -> Shim<'_> {
    ShimCore::boot(
        make_state(),
        bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ModelChip::new(),
    )
}

/// The position of the first action of the architecture layer that `found` accepts.
fn arch_position(shim: &Shim<'_>, found: impl Fn(&Action) -> bool) -> Option<usize> {
    shim.arch().actions.iter().position(found)
}

/// Each fault interrupt is cleared and then enabled at boot, before the first task runs, and the
/// chip layer prepared its peripherals before (SPH-SHIM-063).
/// @relation(SPH-SHIM-063, scope=function, role=Verifies)
#[test]
fn each_fault_interrupt_is_cleared_then_enabled_at_boot() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = boot(&bytes);
    assert!(!shim.halted());
    assert!(
        shim.chip()
            .actions
            .iter()
            .any(|a| matches!(a, Action::Prepare(_))),
        "the peripherals are prepared"
    );
    let first_task = arch_position(&shim, |a| matches!(a, Action::Select(Some(_)))).unwrap();
    for irq in MODEL_FAULT_IRQS {
        let cleared = arch_position(&shim, |a| *a == Action::ClearPending(irq)).expect("cleared");
        let enabled = arch_position(&shim, |a| *a == Action::Irq(irq, true)).expect("enabled");
        assert!(cleared < enabled, "irq {irq}: the clear comes first");
        assert!(enabled < first_task, "irq {irq}: before the first task");
    }
}

/// A fault interrupt stays enabled when an outcome changes the masks of the interrupt records: no
/// mask of the kernel core reaches it (SPH-SHIM-063).
/// @relation(SPH-SHIM-063, scope=function, role=Verifies)
#[test]
fn no_outcome_disables_a_fault_interrupt() {
    let bytes = table(&[safety(), qm()], &[(5, 1, 1)]);
    let shim = boot(&bytes);
    for irq in MODEL_FAULT_IRQS {
        assert!(
            !shim.arch().actions.contains(&Action::Irq(irq, false)),
            "irq {irq}"
        );
    }
}

/// An interrupt record that names a fault interrupt stops the boot before the first task
/// (SPH-SHIM-063).
/// @relation(SPH-SHIM-063, scope=function, role=Verifies)
#[test]
fn a_table_that_gives_a_fault_interrupt_to_a_task_does_not_boot() {
    for irq in MODEL_FAULT_IRQS {
        let bytes = table(&[safety(), qm()], &[(irq, 1, 1)]);
        let shim = boot(&bytes);
        assert!(shim.halted(), "irq {irq}");
        assert!(shim.chip().safe);
        assert_eq!(
            arch_position(&shim, |a| matches!(a, Action::Select(Some(_)))),
            None,
            "no task runs"
        );
    }
}

/// The model chip with the alarm on a fault interrupt.
struct AlarmOnFault(ModelChip);

impl Chip for AlarmOnFault {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = ModelChip::SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = &[];
    const FAULT_IRQS: &'static [u8] = &[MODEL_ALARM_IRQ];

    fn alarm_irq(&self) -> u8 {
        MODEL_ALARM_IRQ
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

/// An alarm on a fault interrupt stops the boot before the first task (SPH-SHIM-063).
/// @relation(SPH-SHIM-063, scope=function, role=Verifies)
#[test]
fn an_alarm_on_a_fault_interrupt_does_not_boot() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        AlarmOnFault(ModelChip::new()),
    );
    assert!(shim.halted());
    assert!(shim.chip().0.safe);
}

/// An uncorrectable fault enters the safe state, with no kernel event: the kernel core holds no
/// record of the interrupt, so an event would halt it as a contract violation, and the report is asked
/// first (SPH-SHIM-064).
/// @relation(SPH-SHIM-064, SPH-PORT-087, scope=function, role=Verifies)
#[test]
fn an_uncorrectable_fault_enters_the_safe_state() {
    let bytes = table(&[safety(), qm()], &[]);
    for irq in MODEL_FAULT_IRQS {
        let mut shim = boot(&bytes);
        shim.chip_mut().now_us += 1;
        shim.trap(Trap::Interrupt(irq));
        assert!(shim.halted(), "irq {irq}");
        let chip = &shim.chip().actions;
        let report = chip.iter().position(|a| *a == Action::FaultReport(irq));
        let safe = chip.iter().position(|a| *a == Action::SafeState);
        assert!(report.is_some() && report < safe, "the report comes first");
        assert!(
            !chip.contains(&Action::Acknowledge(irq)),
            "no shared-controller path"
        );
    }
}

/// A corrected error is counted by the chip layer, gives no event and no safe state, and the running
/// task continues (SPH-SHIM-064).
/// @relation(SPH-SHIM-064, SPH-PORT-087, scope=function, role=Verifies)
#[test]
fn a_corrected_error_is_counted_and_the_task_continues() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    let irq = MODEL_FAULT_IRQS[0];
    shim.chip_mut().fault_reports.insert(irq, false);
    let running = shim.running();
    let arch_before = shim.arch().actions.len();
    for _ in 0..3 {
        shim.chip_mut().now_us += 1;
        shim.trap(Trap::Interrupt(irq));
    }
    assert!(!shim.halted());
    assert_eq!(shim.chip().corrected, 3);
    assert_eq!(shim.running(), running);
    assert_eq!(
        shim.arch().actions.len(),
        arch_before,
        "no switch, no region change and no result"
    );
}

/// An interrupt that is not a fault interrupt takes the path of an interrupt record: the chip layer
/// acknowledges it and gives no report of it (SPH-SHIM-064).
/// @relation(SPH-SHIM-064, scope=function, role=Verifies)
#[test]
fn another_interrupt_gets_no_fault_report() {
    let bytes = table(&[safety(), qm()], &[(5, 1, 1)]);
    let mut shim = boot(&bytes);
    shim.chip_mut().now_us += 1;
    shim.trap(Trap::Interrupt(5));
    assert!(shim.chip().actions.contains(&Action::Acknowledge(5)));
    assert!(
        !shim
            .chip()
            .actions
            .iter()
            .any(|a| matches!(a, Action::FaultReport(_)))
    );
}

/// After the safe state, a fault interrupt changes nothing (SPH-SHIM-025).
/// @relation(SPH-SHIM-064, scope=function, role=Verifies)
#[test]
fn a_fault_interrupt_after_the_safe_state_changes_nothing() {
    let bytes = table(&[safety(), qm()], &[]);
    let mut shim = boot(&bytes);
    shim.trap(Trap::Interrupt(MODEL_FAULT_IRQS[0]));
    let actions = shim.chip().actions.len();
    shim.trap(Trap::Interrupt(MODEL_FAULT_IRQS[1]));
    assert_eq!(shim.chip().actions.len(), actions);
}
