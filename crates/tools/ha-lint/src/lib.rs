// @relation(SPH-PROC-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Build-time lint for the Sophron High-Assurance Rust Coding Standard.
//!
//! A crate calls [`enforce`] from its build script. The build fails when a machine-checkable rule
//! of the standard is broken, so no build of the crate can exist that skipped the check. The
//! lint reads the profile from `[package.metadata.helsing]` in the crate manifest. It reads
//! syntax with `syn`. It does not expand a macro: it checks the tokens of each `macro_rules!` body
//! and of each macro call (HA-MACRO-EXPANSION).

mod metrics;
mod profile;
mod rules;
mod scan;
mod source;
mod visitor;

pub use metrics::{CrateMetrics, FunctionMetrics, measure_crate};
pub use profile::{Declaration, Profile, read_declaration};
pub use rules::Rule;
pub use scan::{CheckError, Report, Violation, check_crate, check_sources};
pub use source::check_source;
pub use visitor::Finding;

use std::path::PathBuf;
use std::process::ExitCode;

/// Checks the crate that the build script belongs to, and fails the build on a violation.
///
/// Call this from `build.rs`: `fn main() -> ExitCode { hs_ha_lint::enforce() }`.
pub fn enforce() -> ExitCode {
    println!("cargo::rerun-if-changed=src");
    println!("cargo::rerun-if-changed=Cargo.toml");
    let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") else {
        println!("cargo::error=CARGO_MANIFEST_DIR is not set; run from a build script");
        return ExitCode::FAILURE;
    };
    let report = check_crate(&PathBuf::from(manifest_dir));
    let Ok(report) = report else {
        println!("cargo::error={}", describe_error(&report));
        return ExitCode::FAILURE;
    };
    for violation in &report.violations {
        println!("cargo::error={violation}");
    }
    if report.violations.is_empty() {
        return ExitCode::SUCCESS;
    }
    ExitCode::FAILURE
}

fn describe_error(result: &Result<Report, CheckError>) -> String {
    let Err(error) = result else {
        return String::from("no error");
    };
    error.to_string()
}
