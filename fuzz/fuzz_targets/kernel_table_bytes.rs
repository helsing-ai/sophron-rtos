// @relation(SPH-KRN-003, SPH-KRN-004, SPH-KRN-062, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes `Kernel::load` and the boot step with arbitrary table bytes.
//!
//! The target checks that neither call panics, that the boot outcome commands the safe state
//! exactly when the kernel halted, and that a halted kernel gives `Outcome::SAFE`. A valid header
//! prefix is mixed into half of the inputs, so that the fuzzer reaches the configuration rules
//! and not only the magic check.
#![no_main]

use hs_sophron_kernel::{Event, EventKind, Kernel, Outcome};
use hs_sophron_table::{MAGIC, VERSION};
use libfuzzer_sys::fuzz_target;

fn boot(bytes: &[u8]) {
    let mut kernel: Kernel = Kernel::INITIAL;
    kernel.load(bytes);
    let outcome = kernel.step(Event {
        time_us: 0,
        kind: EventKind::Boot { device_id: None },
    });
    let halted = kernel.halt_reason().is_some();
    assert_eq!(outcome.safe_state, halted);
    if halted {
        assert_eq!(outcome, Outcome::SAFE);
    } else {
        assert!(outcome.run.is_some(), "a valid table has a runnable task at boot");
        assert!(usize::from(kernel.task_count()) >= 1);
    }
}

fuzz_target!(|data: &[u8]| {
    boot(data);
    let mut prefixed = Vec::with_capacity(data.len() + 6);
    prefixed.extend_from_slice(&MAGIC.to_le_bytes());
    prefixed.extend_from_slice(&VERSION.to_le_bytes());
    prefixed.extend_from_slice(data);
    boot(&prefixed);
});
