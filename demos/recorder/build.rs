// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Runs the build tool on the manifest and writes the start code into `OUT_DIR`.

#![allow(
    clippy::expect_used,
    reason = "Baseline profile build script: a failure stops the build with its message"
)]

use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-changed=manifest.toml");
    println!("cargo::rerun-if-changed=../../boards");
    let manifest = match hs_sophron_build::Manifest::load(std::path::Path::new("manifest.toml")) {
        Ok(manifest) => manifest.for_cargo_profile(),
        Err(errors) => {
            for error in errors {
                println!("cargo::error=manifest.toml: {error}");
            }
            return;
        }
    };
    let outputs = match hs_sophron_build::generate(&manifest) {
        Ok(outputs) => outputs,
        Err(errors) => {
            for error in errors {
                println!("cargo::error=manifest.toml: region plan: {error}");
            }
            return;
        }
    };
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set"));
    std::fs::write(out_dir.join("host_start.rs"), outputs.host_start).expect("write start code");
    std::fs::write(out_dir.join("table.bin"), outputs.table).expect("write table");
}
