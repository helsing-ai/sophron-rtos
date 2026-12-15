// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Writes the declarations of the manifest into `OUT_DIR`: the task indices, the notification bits
//! and the handle types.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Baseline profile build script: a failure stops the build with its message"
)]

use std::path::{Path, PathBuf};

fn main() {
    println!("cargo::rerun-if-changed=../manifest.toml");
    println!("cargo::rerun-if-changed=../../../boards");
    let manifest = hs_sophron_build::Manifest::load(Path::new("../manifest.toml"))
        .unwrap_or_else(|errors| panic!("manifest.toml: {errors:?}"))
        .for_cargo_profile();
    let outputs = hs_sophron_build::generate(&manifest)
        .unwrap_or_else(|errors| panic!("manifest.toml: region plan: {errors:?}"));
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set"));
    std::fs::write(out_dir.join("declarations.rs"), outputs.declarations)
        .expect("write declarations");
}
