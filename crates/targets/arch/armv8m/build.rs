// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Checks the crate against the High-Assurance Rust Coding Standard (SPH-PROC-002).

use std::process::ExitCode;

fn main() -> ExitCode {
    hs_ha_lint::enforce()
}
