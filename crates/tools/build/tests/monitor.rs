// @relation(SPH-DBG-061, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the status block of the system monitor in the build outputs (SPH-DBG-061).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Manifest, generate, parse_board, parse_family, plan};
use hs_sophron_table::{REGION_READ, REGION_WRITE};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

fn catalogue() -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(BOARD, "test-v7m").expect("test board"),
        )],
    }
}

fn parse(text: &str) -> Result<Manifest, Vec<String>> {
    Manifest::parse(text, &catalogue())
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

/// The test manifest with task `client` as the monitor task.
fn monitored(task: &str) -> String {
    VALID.replacen(
        "supervisor = \"supervisor\"",
        &format!("supervisor = \"supervisor\"\nmonitor = \"{task}\""),
        1,
    )
}

/// @relation(SPH-DBG-061, scope=function, role=Verifies)
#[test]
fn only_the_monitor_task_reads_the_status_block() {
    let manifest = parse(&monitored("client")).expect("a valid manifest");
    let planned = plan(&manifest).expect("the plan fits");
    let mut holders = Vec::new();
    for (task, regions) in manifest.tasks.iter().zip(&planned.tasks) {
        for region in regions {
            if region.label == "monitor.status" {
                holders.push((task.name.clone(), region.attributes, region.size));
            }
        }
    }
    assert_eq!(holders.len(), 1, "{holders:?}");
    let (task, attributes, size) = &holders[0];
    assert_eq!(task, "client");
    assert_eq!(attributes & REGION_READ, REGION_READ);
    assert_eq!(
        attributes & REGION_WRITE,
        0,
        "the monitor task cannot write the block"
    );
    assert!(*size >= Manifest::MONITOR_STATUS_BYTES);
}

/// @relation(SPH-DBG-061, scope=function, role=Verifies)
#[test]
fn the_kernel_image_and_the_monitor_task_name_the_same_block() {
    let manifest = parse(&monitored("client")).expect("a valid manifest");
    let planned = plan(&manifest).expect("the plan fits");
    let outputs = generate(&manifest).expect("the outputs");
    let index = manifest.task_index("client").expect("client");
    let status = planned.tasks[index]
        .iter()
        .find(|region| region.label == "monitor.status")
        .expect("the block");
    let symbol = format!("__sophron_monitor_status = 0x{:08x};", status.base);
    for kernel in &outputs.kernels {
        assert!(
            kernel.linker_script.contains(&symbol),
            "{}",
            kernel.linker_script
        );
    }
    let client = outputs
        .tasks
        .iter()
        .find(|image| image.name == "client")
        .expect("client image");
    let reader = format!(
        "status: hs_sophron_monitor::StatusReader::from_start_code(0x{:08x}, 0x{:x}),",
        status.base, status.size
    );
    assert!(client.rust.contains(&reader), "{}", client.rust);
    for image in &outputs.tasks {
        if image.name != "client" {
            assert!(!image.rust.contains("StatusReader"), "{}", image.name);
        }
    }
    assert!(
        outputs
            .declarations
            .contains("pub status: hs_sophron_monitor::StatusReader,")
    );
}

/// @relation(SPH-DBG-061, scope=function, role=Verifies)
#[test]
fn a_system_without_a_monitor_has_no_status_block() {
    let manifest = parse(VALID).expect("a valid manifest");
    let planned = plan(&manifest).expect("the plan fits");
    let outputs = generate(&manifest).expect("the outputs");
    for regions in &planned.tasks {
        assert!(
            regions
                .iter()
                .all(|region| region.label != "monitor.status")
        );
    }
    for kernel in &outputs.kernels {
        assert!(!kernel.linker_script.contains("__sophron_monitor_status"));
    }
}

/// @relation(SPH-DBG-061, scope=function, role=Verifies)
#[test]
fn the_monitor_is_a_qm_task_of_the_manifest() {
    let unknown = parse(&monitored("nobody")).expect_err("an unknown task");
    assert!(
        unknown
            .iter()
            .any(|error| error.contains("`nobody` is not a task")),
        "{unknown:?}"
    );
    let safety = parse(&monitored("sensor")).expect_err("a safety task");
    assert!(
        safety
            .iter()
            .any(|error| error.contains("`sensor` is a safety task")),
        "{safety:?}"
    );
}

/// The region of the status block holds the status block of the monitor crate at the task capacity
/// of the build (SPH-DBG-061, SPH-KRN-087).
/// @relation(SPH-DBG-061, SPH-KRN-087, scope=function, role=Verifies)
#[test]
fn the_status_region_holds_the_block_at_the_task_capacity() {
    let block = hs_sophron_monitor::STATUS_WORDS * 4;
    assert!(
        block <= usize::try_from(Manifest::MONITOR_STATUS_BYTES).unwrap(),
        "a block of {block} bytes"
    );
}
