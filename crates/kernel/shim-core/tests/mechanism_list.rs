// @relation(SPH-SHIM-083, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the boot check of the list of hardware safety mechanisms of the chip layer. The unit
//! tests of `mechanisms` check each fact of a mechanism; these tests check that the boot refuses a
//! list with a mechanism that is not complete.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_shim_core::{
    BootAreas, Chip, DeviceAreas, Mechanism, MechanismTest, SelfTestStep, ShimCore,
};
use hs_sophron_table::RegionEntry;
use hs_sophron_task::{DeviceId, TaskIndex};
use support::{Action, MODEL_TASK_AREAS, ModelArch, ModelChip, make_state, qm, safety, table};

/// A mechanism with each fact of SPH-PORT-112 and SPH-PORT-115.
const COMPLETE: Mechanism = Mechanism {
    name: "the ECC of the model RAM",
    faults: "a double-bit error of a read",
    reaction: "the fault interrupt commands the safe state",
    test: MechanismTest::None("the model chip has no means of injection"),
    fault_path_us: 20,
    pin_signal_us: None,
};

/// [`COMPLETE`] with no name.
const UNNAMED: Mechanism = Mechanism {
    name: "",
    ..COMPLETE
};

/// The model chip with a list of mechanisms that holds [`COMPLETE`], or [`UNNAMED`] when `NAMED` is
/// false.
struct ListedChip<const NAMED: bool>(ModelChip);

impl<const NAMED: bool> Chip for ListedChip<NAMED> {
    const SELF_TEST_STEPS: &'static [SelfTestStep] = ModelChip::SELF_TEST_STEPS;
    const SAFETY_MECHANISMS: &'static [Mechanism] = if NAMED { &[COMPLETE] } else { &[UNNAMED] };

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

/// A chip layer that states a mechanism with no name does not boot: the shim core enters the safe
/// state, and no task runs.
/// @relation(SPH-SHIM-083, scope=function, role=Verifies)
#[test]
fn a_chip_layer_with_an_incomplete_mechanism_does_not_boot() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ListedChip::<false>(ModelChip::new()),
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

/// The same system boots when the mechanism has its name.
/// @relation(SPH-SHIM-083, scope=function, role=Verifies)
#[test]
fn a_chip_layer_with_a_complete_list_boots() {
    let bytes = table(&[safety(), qm()], &[]);
    let shim = ShimCore::boot(
        make_state(),
        &bytes,
        &BootAreas {
            memory: &MODEL_TASK_AREAS,
            board: DeviceAreas::NONE,
        },
        ModelArch::new(8),
        ListedChip::<true>(ModelChip::new()),
    );
    assert!(!shim.halted(), "the system boots");
}
