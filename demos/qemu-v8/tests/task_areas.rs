// @relation(SPH-SHIM-072, SPH-BLD-057, SPH-BLD-062, DEMO-QEMU-007, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests that the shim core accepts the region plan of the demonstration system at boot: each region
//! of each kernel lies in the task memory areas that the build gives that kernel, in an area of the
//! chip layer that the task may reach, or in a task memory area of the board (SPH-SHIM-072,
//! SPH-BLD-057, SPH-BLD-062).
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure"
)]

use hs_sophron_build::{Manifest, generate};
use hs_sophron_chip_qemu_an524::{READ_ONLY_AREAS, SAFETY_TASK_AREAS, TASK_PERIPHERAL_AREAS};
use hs_sophron_shim_core::{Area, DeviceAreas, TaskAreas, table_regions_permitted};
use hs_sophron_table::Table;
use std::path::Path;

/// Reads the task memory areas from the board source of a kernel, as the kernel build includes it.
fn task_areas(board_source: &str) -> Vec<Area> {
    let start = board_source
        .find("const SOPHRON_TASK_AREAS")
        .expect("the kernel build gets the task areas");
    let rest = &board_source[start..];
    areas_of(&rest[..rest.find("];").expect("the list ends")])
}

/// Reads one list of the task memory areas of the board, `all`, `safety` or `read_only`, from the
/// board source of a kernel (SPH-BLD-062).
fn board_areas(board_source: &str, list: &str) -> Vec<Area> {
    let start = board_source
        .find("const SOPHRON_BOARD_AREAS")
        .expect("the kernel build gets the task memory areas of the board");
    let rest = &board_source[start..];
    let rest = &rest[rest
        .find(&format!("    {list}: &["))
        .expect("the board areas hold the list")..];
    areas_of(&rest[..rest.find("    ],").expect("the list ends")])
}

/// Reads each area of a list of the board source.
fn areas_of(list: &str) -> Vec<Area> {
    let mut areas = Vec::new();
    for line in list.lines() {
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

/// The kernel of each board and each core of the system boots past the area check. The kernel of
/// each board gets the read-only task memory area of the board, which a task owns (DEMO-QEMU-007).
/// @relation(SPH-SHIM-072, SPH-BLD-057, SPH-BLD-062, DEMO-QEMU-007, scope=function, role=Verifies)
#[test]
fn each_kernel_of_the_system_passes_the_area_check() {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest.toml");
    let manifest = Manifest::load(&path).expect("the manifest loads");
    let outputs = generate(&manifest).expect("the system builds");
    assert!(!outputs.kernels.is_empty(), "the system has a kernel");
    for kernel in &outputs.kernels {
        let table = if kernel.core == 0 {
            &outputs.table
        } else {
            &outputs
                .cores
                .iter()
                .find(|core| core.core == kernel.core)
                .expect("the outputs of the core")
                .table
        };
        let table = Table::parse(table).expect("the table parses");
        let memory = task_areas(&kernel.board_source);
        let board = board_areas(&kernel.board_source, "all");
        let safety = board_areas(&kernel.board_source, "safety");
        let read_only = board_areas(&kernel.board_source, "read_only");
        assert!(
            !board.is_empty(),
            "board {} states a task memory area",
            kernel.board
        );
        assert_eq!(
            read_only, board,
            "each task memory area of board {} is read-only",
            kernel.board
        );
        let areas = TaskAreas {
            memory: &memory,
            chip: DeviceAreas {
                all: &TASK_PERIPHERAL_AREAS,
                safety: &SAFETY_TASK_AREAS,
                read_only: &READ_ONLY_AREAS,
            },
            board: DeviceAreas {
                all: &board,
                safety: &safety,
                read_only: &read_only,
            },
        };
        assert!(
            table_regions_permitted(&table, &areas),
            "kernel of core {} of board {}",
            kernel.core,
            kernel.board
        );
    }
}
