// @relation(DEMO-QEMU-003, SPH-AC-041, SPH-AC-043, SPH-AC-044, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Generates the image table, the kernel linker inputs and the inputs of each task image, and
//! compiles the C++ model with its adapter into objects that only the controller task links
//! (DEMO-QEMU-003). The flags meet the conditions on foreign code in a task (SPH-AC-040 to
//! SPH-AC-045).

#![allow(
    clippy::expect_used,
    clippy::panic,
    reason = "Baseline profile build script: a failure stops the build with its message"
)]
use std::path::{Path, PathBuf};
use std::process::Command;

/// The C++ sources: the model and the adapter. A generated model replaces `model/` and names its
/// files here; the adapter keeps the C interface of `integration/model_task.h`.
const SOURCES: [&str; 2] = ["model/airspeed_ctrl.cpp", "integration/model_task.cpp"];

/// The flags for the Cortex-M4F of mps2-an386, with the hard-float ABI of family `mps-cmsdk`.
/// The image is freestanding: no C or C++ library, no exceptions, no run-time type information,
/// no unwind tables and no guard variables. Jump tables are off so call paths remain statically
/// analysable.
const FLAGS: [&str; 20] = [
    "--target=thumbv7em-none-eabihf",
    "-mcpu=cortex-m4",
    "-mfpu=fpv4-sp-d16",
    "-mfloat-abi=hard",
    "-std=c++14",
    "-O2",
    "-ffreestanding",
    "-nostdinc++",
    "-nostdlibinc",
    "-fno-exceptions",
    "-fno-rtti",
    "-fno-threadsafe-statics",
    "-fno-unwind-tables",
    "-fno-asynchronous-unwind-tables",
    "-fno-jump-tables",
    "-ffunction-sections",
    "-fdata-sections",
    "-Icompat",
    "-Imodel",
    "-Iintegration",
];

fn main() {
    println!("cargo::rerun-if-changed=manifest.toml");
    println!("cargo::rerun-if-changed=../../boards");
    println!("cargo::rerun-if-changed=model");
    println!("cargo::rerun-if-changed=integration");
    println!("cargo::rerun-if-changed=compat");
    println!("cargo::rerun-if-env-changed=CXX");
    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR is set"));
    let manifest = hs_sophron_build::Manifest::load(Path::new("manifest.toml"))
        .unwrap_or_else(|errors| panic!("manifest.toml: {errors:?}"))
        .for_cargo_profile();
    let outputs = hs_sophron_build::generate(&manifest)
        .unwrap_or_else(|errors| panic!("manifest.toml: region plan: {errors:?}"));
    std::fs::write(out_dir.join("sophron_generated.rs"), &outputs.rust).expect("write start code");
    std::fs::write(out_dir.join("sophron.ld"), &outputs.linker_script).expect("write sophron.ld");
    let target = std::env::var("TARGET").unwrap_or_default();
    if !target.starts_with("thumbv") {
        return;
    }
    hs_sophron_build::emit_task_images(&outputs, &out_dir).expect("write the task image inputs");
    let compiler = std::env::var("CXX").unwrap_or_else(|_| String::from("clang++"));
    for source in SOURCES {
        let object = out_dir.join(format!(
            "{}.o",
            Path::new(source)
                .file_stem()
                .expect("a file name")
                .to_string_lossy()
        ));
        let status = Command::new(&compiler)
            .args(FLAGS)
            .arg("-c")
            .arg(source)
            .arg("-o")
            .arg(&object)
            .status()
            .unwrap_or_else(|error| panic!("run {compiler}: {error}"));
        assert!(status.success(), "{compiler} failed on {source}");
        println!("cargo::rustc-link-arg-bin=controller={}", object.display());
    }
}
