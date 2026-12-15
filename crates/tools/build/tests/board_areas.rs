// @relation(SPH-BLD-062, SPH-PORT-111, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the task memory areas of a board (SPH-PORT-111, SPH-BLD-062): the declaration, the
//! region of the owner, the checks of the kernel build, and the areas that the kernel build gives
//! the shim core.
#![allow(
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Manifest, generate, parse_board, parse_family, plan};
use hs_sophron_table::{REGION_DEVICE, REGION_READ, REGION_WRITE};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

/// A board with one task memory area `pages`: 4 KiB of flash after the kernel code, outside each
/// task area of the family, with the kinds that `kinds` states.
fn board_with(kinds: &str) -> String {
    board_at(0x0811_0000, kinds)
}

/// A board with one task memory area `pages` of 4 KiB at `base`.
fn board_at(base: u32, kinds: &str) -> String {
    format!("{BOARD}\n[[task_area]]\nname = \"pages\"\nbase = 0x{base:08X}\nsize = 0x1000\n{kinds}")
}

fn with_owner(owner: &str) -> String {
    format!("{VALID}\n[[peripheral]]\nname = \"pages\"\nowner = \"{owner}\"\n")
}

fn catalogue_of(boards: &[(&str, String)]) -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: boards
            .iter()
            .map(|(name, text)| {
                (
                    String::from(*name),
                    parse_board(text, "test-v7m").expect("test board"),
                )
            })
            .collect(),
    }
}

fn parse(board: &str, manifest: &str) -> Result<Manifest, Vec<String>> {
    Manifest::parse(manifest, &catalogue_of(&[("test-board", board.to_owned())]))
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

fn errors_of(board: &str, manifest: &str) -> Vec<String> {
    parse(board, manifest).expect_err("the manifest is refused")
}

fn assert_refused(board: &str, manifest: &str, message: &str) {
    let errors = errors_of(board, manifest);
    assert!(
        errors.iter().any(|error| error.contains(message)),
        "expected `{message}` in {errors:?}"
    );
}

/// Gives the attributes of the region of task `task` over the area `pages`.
fn pages_attributes(manifest: &Manifest, task: &str) -> u32 {
    let planned = plan(manifest).expect("plan fits");
    let index = manifest.task_index(task).expect("the task");
    planned.tasks[index]
        .iter()
        .find(|region| region.label == "peripheral.pages")
        .expect("the region of the area")
        .attributes
}

/// The owner of a task memory area gets one device region over it, with write access unless the
/// area is read-only (SPH-BLD-062).
/// @relation(SPH-BLD-062, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn the_owner_gets_one_device_region_over_the_area() {
    for (kinds, attributes) in [
        ("", REGION_READ | REGION_WRITE | REGION_DEVICE),
        ("safety = 1\n", REGION_READ | REGION_WRITE | REGION_DEVICE),
        ("read_only = 1\n", REGION_READ | REGION_DEVICE),
        ("safety = 1\nread_only = 1\n", REGION_READ | REGION_DEVICE),
    ] {
        let manifest = parse(&board_with(kinds), &with_owner("sensor")).expect("valid");
        assert_eq!(
            pages_attributes(&manifest, "sensor"),
            attributes,
            "`{kinds}`"
        );
    }
}

/// The kernel build of the board gives the shim core each task memory area with its kinds, and a
/// board with none gives empty lists (SPH-BLD-062).
/// @relation(SPH-BLD-062, scope=function, role=Verifies)
#[test]
fn the_kernel_build_gives_the_areas_with_their_kinds() {
    let manifest = parse(
        &board_with("safety = 1\nread_only = 1\n"),
        &with_owner("sensor"),
    )
    .expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let board = &outputs.kernels[0].board_source;
    let area = "hs_sophron_shim_core::Area { base: 0x08110000, size: 0x00001000 }";
    assert!(
        board.contains(&format!("all: &[\n        {area},\n    ]")),
        "{board}"
    );
    assert!(
        board.contains(&format!("safety: &[\n        {area},\n    ]")),
        "{board}"
    );
    assert!(
        board.contains(&format!("read_only: &[\n        {area},\n    ]")),
        "{board}"
    );
    assert!(board.contains(
        "pub(crate) const SOPHRON_BOARD_AREAS: hs_sophron_shim_core::DeviceAreas<'static>"
    ));
    let manifest = parse(BOARD, VALID).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let board = &outputs.kernels[0].board_source;
    assert!(
        board.contains("all: &[\n    ],\n    safety: &[\n    ],\n    read_only: &[\n    ],"),
        "{board}"
    );
}

/// A task memory area gets no description of the chip layer: the chip layer neither serves nor
/// resets it (SPH-PORT-111).
/// @relation(SPH-BLD-062, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn a_task_memory_area_is_no_peripheral_of_the_chip_layer() {
    let manifest = parse(&board_with(""), &with_owner("sensor")).expect("valid");
    let kernel = generate(&manifest).expect("outputs").task_peripherals;
    assert!(
        !kernel.contains("chip::task_peripheral(\"pages\")"),
        "{kernel}"
    );
}

/// The manifest gives an area of a safety task to a safety task only (SPH-BLD-062).
/// @relation(SPH-BLD-062, scope=function, role=Verifies)
#[test]
fn an_area_of_a_safety_task_goes_to_a_safety_task_only() {
    assert!(parse(&board_with("safety = 1\n"), &with_owner("sensor")).is_ok());
    assert_refused(
        &board_with("safety = 1\n"),
        &with_owner("client"),
        "task memory area `pages` is an area of a safety task, and task `client` is not a safety task",
    );
    assert!(parse(&board_with(""), &with_owner("client")).is_ok());
}

/// An area outside each memory area of the board, or over a kernel area or a task area of the
/// family, stops the build (SPH-BLD-062).
/// @relation(SPH-BLD-062, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn an_area_in_the_wrong_place_stops_the_build() {
    for (base, message) in [
        (0x3000_0000, "is not memory of the board"),
        (0x0810_0000, "shares a byte with a kernel area"),
        (0x2008_0000, "shares a byte with a kernel area"),
        (0x0800_0000, "shares a byte with a task area of the family"),
        (0x2000_0000, "shares a byte with a task area of the family"),
    ] {
        assert_refused(
            &board_at(base, ""),
            &with_owner("sensor"),
            &format!("task memory area `pages` {message}"),
        );
    }
}

/// An area that shares a byte with a peripheral or with another task memory area of the board stops
/// the build (SPH-BLD-062).
/// @relation(SPH-BLD-062, scope=function, role=Verifies)
#[test]
fn an_area_over_a_peripheral_or_another_area_stops_the_build() {
    let over_spi =
        format!("{BOARD}\n[[task_area]]\nname = \"pages\"\nbase = 0x40013000\nsize = 0x400\n");
    let error = parse_board(&over_spi, "test-v7m").expect_err("over spi1");
    assert!(
        error.contains("task memory area `pages` shares a byte with peripheral `spi1`"),
        "{error}"
    );
    let two = format!(
        "{}\n[[task_area]]\nname = \"record\"\nbase = 0x08110800\nsize = 0x100\n",
        board_with("")
    );
    let error = parse_board(&two, "test-v7m").expect_err("two areas overlap");
    assert!(
        error.contains("task memory area `record` shares a byte with task memory area `pages`"),
        "{error}"
    );
}

/// A kind other than 0 or 1 stops the build (SPH-BLD-062).
/// @relation(SPH-BLD-062, scope=function, role=Verifies)
#[test]
fn a_kind_other_than_0_or_1_stops_the_build() {
    for key in ["safety", "read_only"] {
        let error =
            parse_board(&board_with(&format!("{key} = 2\n")), "test-v7m").expect_err("0 or 1");
        assert!(
            error.contains(&format!(
                "task memory area `pages` states `{key} = 2`; the value is 0 or 1"
            )),
            "{error}"
        );
    }
}

/// Two boards that state an area at another base, size or kind stop the build (SPH-BLD-062).
/// @relation(SPH-BLD-062, scope=function, role=Verifies)
#[test]
fn boards_that_differ_in_an_area_stop_the_build() {
    let text = with_owner("sensor").replacen(
        "boards = [\"test-board\"]",
        "boards = [\"test-board\", \"other-board\"]",
        1,
    );
    for other in [board_with("read_only = 1\n"), board_at(0x0812_0000, "")] {
        let catalogue = catalogue_of(&[("test-board", board_with("")), ("other-board", other)]);
        let errors: Vec<String> = Manifest::parse(&text, &catalogue)
            .expect_err("the boards differ")
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(
            errors
                .iter()
                .any(|error| error
                    .contains("task memory area `pages` differs on board `other-board`")),
            "{errors:?}"
        );
    }
}

/// A name that is both a peripheral and a task memory area of the board stops the build.
/// @relation(SPH-BLD-062, scope=function, role=Verifies)
#[test]
fn a_name_of_a_peripheral_and_an_area_stops_the_build() {
    let twice = format!(
        "{}\n[[task_area]]\nname = \"spi1\"\nbase = 0x08120000\nsize = 0x100\n",
        board_with("")
    );
    let error = parse_board(&twice, "test-v7m").expect_err("one name");
    assert!(
        error.contains("task memory area `spi1` has the name of a peripheral"),
        "{error}"
    );
}

/// A task memory area given to a task of core 1 stops the build: only core 0 owns hardware
/// (SPH-BLD-062, SPH-PORT-111).
/// @relation(SPH-BLD-062, SPH-PORT-111, scope=function, role=Verifies)
#[test]
fn an_area_given_to_a_task_of_another_core_stops_the_build() {
    const MC_FAMILY: &str = include_str!("manifests/boards/test-mc/test-mc.toml");
    const MC_BOARD: &str = include_str!("manifests/boards/test-mc/test-mc-board.toml");
    const MC_MANIFEST: &str = include_str!("manifests/multicore.toml");
    let board =
        format!("{MC_BOARD}\n[[task_area]]\nname = \"pages\"\nbase = 0x10100000\nsize = 0x1000\n");
    let catalogue = Catalogue {
        family_name: String::from("test-mc"),
        family: parse_family(MC_FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-mc-board"),
            parse_board(&board, "test-mc").expect("test board"),
        )],
    };
    let text = format!("{MC_MANIFEST}\n[[peripheral]]\nname = \"pages\"\nowner = \"compute\"\n");
    let errors: Vec<String> = Manifest::parse(&text, &catalogue)
        .expect_err("a task of core 1 owns the area")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(
        errors.iter().any(|error| error
            .contains("task memory area `pages` belongs to task `compute` of core 1; only a task of core 0 owns a task memory area")),
        "{errors:?}"
    );
}

/// Two boards that state an area with no owner at another base, size or kind stop the build
/// (SPH-BLD-062).
/// @relation(SPH-BLD-062, scope=function, role=Verifies)
#[test]
fn boards_that_differ_in_an_area_with_no_owner_stop_the_build() {
    let text = VALID.replacen(
        "boards = [\"test-board\"]",
        "boards = [\"test-board\", \"other-board\"]",
        1,
    );
    for other in [
        board_with("read_only = 1\n"),
        board_at(0x0812_0000, ""),
        BOARD.to_owned(),
    ] {
        let catalogue = catalogue_of(&[("test-board", board_with("")), ("other-board", other)]);
        let errors: Vec<String> = Manifest::parse(&text, &catalogue)
            .expect_err("the boards differ")
            .iter()
            .map(ToString::to_string)
            .collect();
        assert!(
            errors
                .iter()
                .any(|error| error
                    .contains("task memory area `pages` differs on board `other-board`")),
            "{errors:?}"
        );
    }
}
