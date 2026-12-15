// @relation(SPH-BLD-059, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the peripherals in a read-only area or in an area of a safety task (SPH-BLD-059): the
//! board flag, the region of the owner, and the constants that let the chip layer stop the kernel
//! build.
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

/// A block of factory data, which the board declares with `read_only`.
fn factory_board(read_only: &str) -> String {
    format!(
        "{BOARD}\n[[peripheral]]\nname = \"factory\"\nbase = 0x1FFF7500\nsize = 0x100\n{read_only}"
    )
}

fn with_owner(owner: &str) -> String {
    format!("{VALID}\n[[peripheral]]\nname = \"factory\"\nowner = \"{owner}\"\n")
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

/// Gives the attributes of the region of task `task` over the factory block.
fn factory_attributes(manifest: &Manifest, task: &str) -> u32 {
    let planned = plan(manifest).expect("plan fits");
    let index = manifest.task_index(task).expect("the task");
    planned.tasks[index]
        .iter()
        .find(|region| region.label == "peripheral.factory")
        .expect("the region of the block")
        .attributes
}

/// The owner of a peripheral that the board declares read-only gets a region with read access and no
/// write access; with `read_only = 0` or no flag, the region grants write access.
/// @relation(SPH-BLD-059, scope=function, role=Verifies)
#[test]
fn the_owner_of_a_read_only_peripheral_gets_no_write_access() {
    let manifest = parse(&factory_board("read_only = 1\n"), &with_owner("client")).expect("valid");
    assert_eq!(
        factory_attributes(&manifest, "client"),
        REGION_READ | REGION_DEVICE
    );
    for flag in ["read_only = 0\n", ""] {
        let manifest = parse(&factory_board(flag), &with_owner("client")).expect("valid");
        assert_eq!(
            factory_attributes(&manifest, "client"),
            REGION_READ | REGION_WRITE | REGION_DEVICE,
            "flag `{flag}`"
        );
    }
}

/// The kernel build holds a constant that compares the flag of each peripheral with the read-only
/// areas of the chip layer, in both directions, and names the peripheral: a read-only peripheral
/// lies inside a read-only area, and another peripheral shares no byte with one.
/// @relation(SPH-BLD-059, scope=function, role=Verifies)
#[test]
fn the_chip_layer_checks_the_read_only_flag_of_each_peripheral() {
    for (flag, check, stated) in [
        ("read_only = 1\n", "!hs_sophron_shim_core::areas_hold", "1"),
        (
            "read_only = 0\n",
            "hs_sophron_shim_core::areas_overlap",
            "0",
        ),
        ("", "hs_sophron_shim_core::areas_overlap", "0"),
    ] {
        let manifest = parse(&factory_board(flag), &with_owner("client")).expect("valid");
        let kernel = generate(&manifest).expect("outputs").task_peripherals;
        assert!(
            kernel.contains(&format!(
                "const _: () = if {check}(&chip::READ_ONLY_AREAS, 0x1fff7500, 0x100) {{"
            )),
            "{kernel}"
        );
        assert!(
            kernel.contains(&format!(
                "peripheral `factory`: the board states `read_only = {stated}`, and the chip layer does not agree"
            )),
            "{kernel}"
        );
    }
}

/// A value other than 0 or 1 stops the build.
/// @relation(SPH-BLD-059, scope=function, role=Verifies)
#[test]
fn a_read_only_value_other_than_0_or_1_stops_the_build() {
    for value in ["2", "\"yes\"", "true"] {
        let board = factory_board(&format!("read_only = {value}\n"));
        let result = parse_board(&board, "test-v7m");
        assert!(result.is_err(), "`read_only = {value}`: {result:?}");
    }
    let error = parse_board(&factory_board("read_only = 2\n"), "test-v7m").expect_err("0 or 1");
    assert!(
        error.contains("peripheral `factory` states `read_only = 2`; the value is 0 or 1"),
        "{error}"
    );
}

/// Two boards that differ in the flag of one peripheral stop the build.
/// @relation(SPH-BLD-059, scope=function, role=Verifies)
#[test]
fn boards_that_differ_in_the_read_only_flag_stop_the_build() {
    let catalogue = catalogue_of(&[
        ("test-board", factory_board("read_only = 1\n")),
        ("other-board", factory_board("read_only = 0\n")),
    ]);
    let text = with_owner("client").replacen(
        "boards = [\"test-board\"]",
        "boards = [\"test-board\", \"other-board\"]",
        1,
    );
    let errors = Manifest::parse(&text, &catalogue)
        .expect_err("the boards differ")
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>();
    assert!(
        errors.iter().any(|error| error
            .contains("peripheral `factory` has another `read_only` on board `other-board`")),
        "{errors:?}"
    );
}

/// The kernel build holds a constant that stops the build when the peripheral of a task that is not
/// a safety task shares a byte with an area of a safety task; a peripheral of a safety task gets no
/// such constant.
/// @relation(SPH-BLD-059, scope=function, role=Verifies)
#[test]
fn the_chip_layer_checks_each_peripheral_of_a_task_that_is_not_a_safety_task() {
    let check = "const _: () = if hs_sophron_shim_core::areas_overlap(&chip::SAFETY_TASK_AREAS, 0x1fff7500, 0x100) {";
    let manifest = parse(&factory_board(""), &with_owner("client")).expect("valid");
    let kernel = generate(&manifest).expect("outputs").task_peripherals;
    assert!(kernel.contains(check), "{kernel}");
    assert!(
        kernel.contains(
            "peripheral `factory` shares a byte with an area of a safety task, and task `client` is not a safety task"
        ),
        "{kernel}"
    );
    let manifest = parse(&factory_board(""), &with_owner("sensor")).expect("valid");
    let kernel = generate(&manifest).expect("outputs").task_peripherals;
    assert!(!kernel.contains(check), "a safety task owns the block");
}
