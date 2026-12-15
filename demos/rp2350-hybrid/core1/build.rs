// @relation(DEMO-RP2350-009, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Generates the image table and the image inputs of core 1: this package builds only the
//! executables of core 1, for the instruction set of that core (SPH-BLD-036, SPH-PORT-068).

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Baseline profile build script: a failure stops the build with its message"
)]

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=../manifest.toml");
    println!("cargo::rerun-if-changed=../../../boards");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set"));
    let manifest = hs_sophron_build::Manifest::load(Path::new("../manifest.toml"))
        .unwrap_or_else(|errors| panic!("manifest.toml: {errors:?}"))
        .for_cargo_profile();
    let outputs = hs_sophron_build::generate(&manifest)
        .unwrap_or_else(|errors| panic!("manifest.toml: region plan: {errors:?}"));
    std::fs::write(out_dir.join("sophron_generated.rs"), &outputs.rust).expect("write start code");
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.starts_with("riscv32") {
        return;
    }
    hs_sophron_build::emit_core_images(&outputs, &out_dir, 1)
        .expect("write the image inputs of the core");
}
