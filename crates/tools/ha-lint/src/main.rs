// @relation(SPH-PROC-002, SPH-PROC-012, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Command-line front end of the coding-standard checker.
//!
//! `ha-lint check <crate-dir>...` checks each crate against the profile that its manifest declares.
//! `ha-lint metrics <crate-dir>...` prints the size and complexity of each crate as TSV.

use hs_ha_lint::{check_crate, measure_crate};
use std::path::PathBuf;
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let Some((command, rest)) = arguments.split_first() else {
        eprintln!("usage: ha-lint check <crate-dir>... | metrics <crate-dir>...");
        return ExitCode::from(2);
    };
    if command == "check" {
        return run_check(rest);
    }
    if command == "metrics" {
        return run_metrics(rest);
    }
    eprintln!("unknown command {command}");
    ExitCode::from(2)
}

fn run_check(crate_dirs: &[String]) -> ExitCode {
    let mut clean = true;
    for crate_dir in crate_dirs {
        let report = check_crate(&PathBuf::from(crate_dir));
        let Ok(report) = report else {
            eprintln!("{crate_dir}: cannot check the crate");
            return ExitCode::FAILURE;
        };
        for allowance in &report.allowances {
            println!("allowed  {crate_dir}/{allowance}");
        }
        for violation in &report.violations {
            println!("VIOLATION {crate_dir}/{violation}");
        }
        clean = clean && report.violations.is_empty();
    }
    if clean {
        return ExitCode::SUCCESS;
    }
    ExitCode::FAILURE
}

fn run_metrics(crate_dirs: &[String]) -> ExitCode {
    println!("crate\tfile\tline\tfunction\tcode_lines\tcyclomatic\tcognitive\tdecisions");
    for crate_dir in crate_dirs {
        let metrics = measure_crate(&PathBuf::from(crate_dir));
        let Ok(metrics) = metrics else {
            eprintln!("{crate_dir}: cannot measure the crate");
            return ExitCode::FAILURE;
        };
        println!(
            "{crate_dir}\t<total>\t0\t<implementation>\t{}\t\t\t",
            metrics.implementation_lines
        );
        println!(
            "{crate_dir}\t<total>\t0\t<tests>\t{}\t\t\t",
            metrics.test_lines
        );
        for function in &metrics.functions {
            println!(
                "{crate_dir}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                function.file.display(),
                function.line,
                function.name,
                function.code_lines,
                function.cyclomatic,
                function.cognitive,
                function.decisions
            );
        }
    }
    ExitCode::SUCCESS
}
