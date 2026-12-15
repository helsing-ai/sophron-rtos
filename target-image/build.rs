// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Generates the start code and the linker script of the target check image.

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Baseline profile build script: a failure stops the build with its message"
)]

use std::path::PathBuf;

fn main() {
    println!("cargo::rerun-if-changed=manifest.toml");
    println!("cargo::rerun-if-changed=../boards");
    println!("cargo::rerun-if-changed=memory.x");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set"));
    let manifest = hs_sophron_build::Manifest::load(std::path::Path::new("manifest.toml"))
        .unwrap_or_else(|errors| panic!("manifest.toml: {errors:?}"))
        .for_cargo_profile();
    let outputs = hs_sophron_build::generate(&manifest)
        .unwrap_or_else(|errors| panic!("manifest.toml: region plan: {errors:?}"));
    std::fs::write(out_dir.join("sophron_generated.rs"), outputs.rust).expect("write start code");
    std::fs::write(out_dir.join("sophron.ld"), outputs.linker_script).expect("write linker script");
    let target = std::env::var("TARGET").unwrap_or_default();
    if target.starts_with("thumbv") {
        std::fs::copy("memory.x", out_dir.join("memory.x")).expect("copy memory.x");
        println!("cargo::rustc-link-search={}", out_dir.display());
        println!("cargo::rustc-link-arg=-Tmemory.x");
    }
}
