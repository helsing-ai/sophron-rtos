// @relation(SPH-KRN-087, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Checks the crate against the High-Assurance Rust Coding Standard (SPH-PROC-002), and reads the
//! task capacity and the interrupt capacity of the build (SPH-KRN-087).
//!
//! The integrator states each capacity in the environment of the build, normally in the `[env]`
//! table of the `.cargo/config.toml` of the workspace. Each capacity is 32, 64 or 128, and 32 when
//! the setting is absent. The script gives each value to the crate as a `cfg`.

use std::process::ExitCode;

/// The capacities that a build can state (SPH-KRN-087).
const CAPACITIES: [&str; 3] = ["32", "64", "128"];

/// Gives the capacity that `variable` states, 32 when it is absent, or `None` for another value.
fn capacity(variable: &str) -> Option<String> {
    println!("cargo::rerun-if-env-changed={variable}");
    let Ok(value) = std::env::var(variable) else {
        return Some(String::from("32"));
    };
    CAPACITIES.contains(&value.as_str()).then_some(value)
}

/// Gives the capacity of `variable` to the crate as `cfg(name = "N")`, or reports the defect.
fn emit(variable: &str, name: &str) -> bool {
    println!("cargo::rustc-check-cfg=cfg({name}, values(\"32\", \"64\", \"128\"))");
    let Some(value) = capacity(variable) else {
        println!("cargo::error={variable} must be 32, 64 or 128 (SPH-KRN-087)");
        return false;
    };
    println!("cargo::rustc-cfg={name}=\"{value}\"");
    true
}

fn main() -> ExitCode {
    let tasks = emit("SOPHRON_MAX_TASKS", "sophron_tasks");
    let interrupts = emit("SOPHRON_MAX_INTERRUPTS", "sophron_interrupts");
    if !(tasks && interrupts) {
        return ExitCode::FAILURE;
    }
    hs_ha_lint::enforce()
}
