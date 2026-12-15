// @relation(SPH-BLD-001, SPH-BLD-008, SPH-PROC-022, SPH-BLD-049, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Command-line front end of the build tool.
//!
//! `sophron-build <manifest.toml> <output-dir>` writes `table.bin`, `sophron_generated.rs`,
//! `sophron.ld` and `regions.tsv` into the output directory.
//!
//! `sophron-build seal <kernel-executable> <task-executable>...` writes the image CRCs into the image
//! table of a linked kernel executable (SPH-BLD-049). The file name of a task executable is the name
//! of its task.

use hs_sophron_build::{Manifest, generate, seal_kernel};
use std::path::{Path, PathBuf};
use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let [command, kernel, tasks @ ..] = arguments.as_slice() {
        if command == "seal" {
            return seal(kernel, tasks);
        }
    }
    let [manifest_path, output_dir] = arguments.as_slice() else {
        eprintln!(
            "usage: sophron-build <manifest.toml> <output-dir>\n       sophron-build seal <kernel-executable> <task-executable>..."
        );
        return ExitCode::from(2);
    };
    build(manifest_path, output_dir)
}

/// Writes the image CRCs into the table of the kernel executable `kernel` (SPH-BLD-049).
fn seal(kernel: &str, task_paths: &[String]) -> ExitCode {
    let mut tasks = Vec::new();
    for path in task_paths {
        let Ok(bytes) = std::fs::read(path) else {
            eprintln!("read {path}: cannot read the file");
            return ExitCode::FAILURE;
        };
        let Some(name) = Path::new(path).file_name() else {
            eprintln!("{path}: the path has no file name");
            return ExitCode::FAILURE;
        };
        tasks.push((name.to_string_lossy().into_owned(), bytes));
    }
    let Ok(mut bytes) = std::fs::read(kernel) else {
        eprintln!("read {kernel}: cannot read the file");
        return ExitCode::FAILURE;
    };
    let sealed = seal_kernel(&mut bytes, &tasks);
    let Ok(()) = sealed else {
        eprintln!("{kernel}: cannot seal the images: {:?}", sealed.err());
        return ExitCode::FAILURE;
    };
    let Ok(()) = std::fs::write(kernel, bytes) else {
        eprintln!("write {kernel}: cannot write the file");
        return ExitCode::FAILURE;
    };
    ExitCode::SUCCESS
}

/// Writes the outputs of the manifest into the output directory.
fn build(manifest_path: &str, output_dir: &str) -> ExitCode {
    let manifest = Manifest::load(Path::new(manifest_path));
    let Ok(manifest) = manifest else {
        for error in manifest.err().unwrap_or_default() {
            eprintln!("{manifest_path}: {error}");
        }
        return ExitCode::FAILURE;
    };
    let outputs = generate(&manifest);
    let Ok(outputs) = outputs else {
        for error in outputs.err().unwrap_or_default() {
            eprintln!("{manifest_path}: region plan: {error}");
        }
        return ExitCode::FAILURE;
    };
    let directory = PathBuf::from(output_dir);
    let created = std::fs::create_dir_all(&directory);
    let Ok(()) = created else {
        eprintln!("create {output_dir}: cannot create the directory");
        return ExitCode::FAILURE;
    };
    let files: [(&str, &[u8]); 4] = [
        ("table.bin", &outputs.table),
        ("sophron_generated.rs", outputs.rust.as_bytes()),
        ("sophron.ld", outputs.linker_script.as_bytes()),
        ("regions.tsv", outputs.region_report.as_bytes()),
    ];
    for (name, content) in files {
        let written = std::fs::write(directory.join(name), content);
        let Ok(()) = written else {
            eprintln!("write {name}: cannot write the file");
            return ExitCode::FAILURE;
        };
    }
    ExitCode::SUCCESS
}
