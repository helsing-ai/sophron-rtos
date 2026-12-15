// @relation(DEMO-NUCLEO-L4-001, SPH-SHIM-072, SPH-BLD-057, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the manifest of the demonstration system: its tasks and their peripherals
//! (DEMO-NUCLEO-L4-001), and the region plan that the shim core accepts at boot (SPH-SHIM-072,
//! SPH-BLD-057).
#![allow(
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use hs_sophron_build::{Manifest, generate};
use hs_sophron_chip_stm32l4::{READ_ONLY_AREAS, SAFETY_TASK_AREAS, TASK_PERIPHERAL_AREAS};
use hs_sophron_shim_core::{Area, DeviceAreas, TaskAreas, table_regions_permitted};
use hs_sophron_table::Table;
use std::path::Path;

fn manifest() -> Manifest {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest.toml");
    Manifest::load(&path).expect("the manifest loads")
}

/// The system holds the supervisor, the console task on USART2, the button task on GPIOC with a
/// period, and the faults task, and each task but the supervisor writes through the console task.
/// @relation(DEMO-NUCLEO-L4-001, scope=function, role=Verifies)
#[test]
fn the_system_holds_the_tasks_of_the_requirement() {
    let manifest = manifest();
    let names: Vec<_> = manifest
        .tasks
        .iter()
        .map(|task| task.name.as_str())
        .collect();
    assert_eq!(names, ["supervisor", "console", "button", "faults"]);
    assert_eq!(manifest.supervisor, "supervisor");
    let owners: Vec<_> = manifest
        .peripherals
        .iter()
        .map(|peripheral| (peripheral.name.as_str(), peripheral.owner.as_str()))
        .collect();
    assert_eq!(owners, [("usart2", "console"), ("gpioc", "button")]);
    for task in &manifest.tasks {
        let writes = task.sends_to == ["console"];
        assert_eq!(
            writes,
            ["button", "faults"].contains(&task.name.as_str()),
            "{}",
            task.name
        );
    }
    let button = manifest
        .tasks
        .iter()
        .find(|task| task.name == "button")
        .expect("the button task");
    assert_eq!(
        button.period_us, 10_000,
        "the poll period of the button task"
    );
}

/// Reads the task memory areas from the board source of a kernel, as the kernel build includes it.
fn task_areas(board_source: &str) -> Vec<Area> {
    let start = board_source
        .find("const SOPHRON_TASK_AREAS")
        .expect("the kernel build gets the task areas");
    let rest = &board_source[start..];
    let rest = &rest[..rest.find("];").expect("the list ends")];
    let mut areas = Vec::new();
    for line in rest.lines() {
        let Some(fields) = line
            .trim()
            .strip_prefix("hs_sophron_shim_core::Area { base: 0x")
        else {
            continue;
        };
        let (base, rest) = fields.split_once(", size: 0x").expect("an area has a size");
        let size = rest.trim_end_matches(" },");
        areas.push(Area {
            base: u32::from_str_radix(base, 16).expect("a base"),
            size: u32::from_str_radix(size, 16).expect("a size"),
        });
    }
    areas
}

/// The kernel of the board boots past the area check.
/// @relation(SPH-SHIM-072, SPH-BLD-057, scope=function, role=Verifies)
#[test]
fn the_kernel_passes_the_area_check() {
    let outputs = generate(&manifest()).expect("the system builds");
    let [kernel] = outputs.kernels.as_slice() else {
        panic!("one kernel");
    };
    let table = Table::parse(&outputs.table).expect("the table parses");
    let memory = task_areas(&kernel.board_source);
    let areas = TaskAreas {
        memory: &memory,
        chip: DeviceAreas {
            all: &TASK_PERIPHERAL_AREAS,
            safety: &SAFETY_TASK_AREAS,
            read_only: &READ_ONLY_AREAS,
        },
        board: DeviceAreas::NONE,
    };
    assert!(table_regions_permitted(&table, &areas));
}
