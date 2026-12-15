// @relation(SPH-BLD-002, SPH-BLD-023, SPH-BLD-029, SPH-BLD-048, SPH-STK-052, SPH-STK-053, SPH-STK-011, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the unclaimed band in the manifest: its order below the QM band, the rules that protect
//! the higher bands from it, and the bus masters that it may not own.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Manifest, generate, parse_board, parse_family};
use hs_sophron_table::{Band, Table};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

/// An unclaimed task below the QM task `client` of the valid manifest.
const GUEST: &str = r#"
[[task]]
name = "guest"
entry = "tasks::Guest"
band = "unclaimed"
priority = 3
budget_us = 1000
period_us = 4000
period_budget_us = 4000
stack_bytes = 4096
restart_times = 3
restart_within_s = 10
"#;

fn catalogue_with(board: &str) -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(board, "test-v7m").expect("test board"),
        )],
    }
}

fn parse_on(board: &str, text: &str) -> Result<Manifest, Vec<String>> {
    Manifest::parse(text, &catalogue_with(board))
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

fn parse(text: &str) -> Result<Manifest, Vec<String>> {
    parse_on(BOARD, text)
}

/// The valid manifest with the unclaimed task, its task text changed from `old` to `new`, and
/// `extra` appended.
fn guest_with(old: &str, new: &str, extra: &str) -> String {
    assert!(GUEST.contains(old), "the guest holds {old:?}");
    format!("{VALID}{}{extra}", GUEST.replacen(old, new, 1))
}

fn refused(text: &str, message: &str) {
    let errors = parse(text).expect_err("the manifest is invalid");
    assert!(
        errors.iter().any(|error| error.contains(message)),
        "{message}: {errors:?}"
    );
}

/// @relation(SPH-BLD-002, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_below_the_qm_band_is_valid_and_reaches_the_image_table() {
    let manifest = parse(&format!("{VALID}{GUEST}")).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    let table = Table::parse(&outputs.table).expect("the image table parses");
    assert_eq!(table.task(3).map(|task| task.band), Some(Band::Unclaimed));
}

/// @relation(SPH-BLD-002, SPH-STK-012, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_above_a_qm_task_is_refused() {
    let text = VALID.replacen("band = \"qm\"", "band = \"unclaimed\"", 1);
    let text = format!("{text}{}", GUEST.replacen("\"unclaimed\"", "\"qm\"", 1));
    refused(
        &text,
        "unclaimed task `client` has priority 2, above QM task `guest` at 3",
    );
}

/// @relation(SPH-BLD-002, SPH-STK-012, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_above_a_safety_task_is_refused() {
    let text = VALID.replacen("band = \"qm\"", "band = \"unclaimed\"", 1);
    let text = format!("{text}{}", GUEST.replacen("\"unclaimed\"", "\"safety\"", 1));
    refused(
        &text,
        "unclaimed task `client` has priority 2, above safety task `guest` at 3",
    );
}

/// @relation(SPH-BLD-002, SPH-STK-013, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_may_not_post_to_a_higher_band() {
    refused(
        &guest_with(
            "restart_within_s = 10",
            "restart_within_s = 10\nposts_to = [\"client\"]",
            "",
        ),
        "unclaimed task `guest` posts to QM task `client`",
    );
    refused(
        &guest_with(
            "restart_within_s = 10",
            "restart_within_s = 10\nposts_to = [\"sensor\"]",
            "",
        ),
        "unclaimed task `guest` posts to safety task `sensor`",
    );
}

/// @relation(SPH-BLD-002, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_may_send_a_request_to_a_higher_band() {
    let text = guest_with(
        "restart_within_s = 10",
        "restart_within_s = 10\nsends_to = [\"sensor\", \"client\"]",
        "",
    );
    parse(&text).expect("a request is the checked way up");
}

/// @relation(SPH-BLD-002, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn a_qm_task_may_not_read_a_cell_of_an_unclaimed_task() {
    let cell = "\n[[cell]]\nname = \"guest_out\"\nvalue_type = \"u32\"\nwords = 1\nwriter = \"guest\"\nreaders = [\"client\"]\n";
    refused(
        &guest_with("priority = 3", "priority = 3", cell),
        "QM task `client` reads cell `guest_out`, which unclaimed task `guest` writes",
    );
    let down = "\n[[cell]]\nname = \"to_guest\"\nvalue_type = \"u32\"\nwords = 1\nwriter = \"client\"\nreaders = [\"guest\"]\n";
    parse(&guest_with("priority = 3", "priority = 3", down)).expect("data may go down");
}

/// @relation(SPH-BLD-002, SPH-SUP-003, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_declares_a_restart_policy() {
    refused(
        &guest_with("restart_times = 3\nrestart_within_s = 10\n", "", ""),
        "unclaimed task `guest` declares no restart policy",
    );
}

/// @relation(SPH-BLD-023, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_gets_no_fault_report_also_in_a_debug_build() {
    let grants = "restart_within_s = 10\ngrants = [\"fault_report\"]";
    refused(
        &guest_with("restart_within_s = 10", grants, ""),
        "unclaimed task `guest` states the fault report",
    );
    let debug = "restart_within_s = 10\ndebug_grants = [\"fault_report\"]";
    refused(
        &guest_with("restart_within_s = 10", debug, ""),
        "unclaimed task `guest` states the fault report",
    );
    let state = "restart_within_s = 10\ngrants = [\"task_state\"]";
    parse(&guest_with("restart_within_s = 10", state, "")).expect("the state query is allowed");
}

/// @relation(SPH-BLD-048, SPH-STK-053, SPH-STK-011, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_may_not_own_a_dma_buffer() {
    let buffer =
        "\n[[dma_buffer]]\nname = \"frames\"\nowner = \"guest\"\nbytes = 1500\nmaster = \"dma1\"\n";
    refused(
        &guest_with("priority = 3", "priority = 3", buffer),
        "unclaimed task `guest` owns DMA buffer `frames`",
    );
}

/// @relation(SPH-BLD-048, SPH-STK-053, SPH-STK-011, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_may_not_own_a_peripheral_with_a_bus_master() {
    let board = format!(
        "{BOARD}\n[[peripheral]]\nname = \"eth\"\nbase = 0x40028000\nsize = 0x2000\nirq = 61\nbus_master = \"own\"\n"
    );
    let owner = "\n[[peripheral]]\nname = \"eth\"\nowner = \"guest\"\n";
    let errors = parse_on(&board, &guest_with("priority = 3", "priority = 3", owner))
        .expect_err("the manifest is invalid");
    assert!(
        errors
            .iter()
            .any(|error| error
                .contains("unclaimed task `guest` owns `eth`, which holds a bus master")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-029, SPH-BLD-048, SPH-STK-053, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_may_not_share_a_block_buffer() {
    let disk = GUEST
        .replacen("\"guest\"", "\"disk\"", 1)
        .replacen("tasks::Guest", "tasks::Disk", 1)
        .replacen("priority = 3", "priority = 4", 1);
    let blocks = "\n[[block_client]]\ndriver = \"disk\"\nclient = \"guest\"\nfirst_block = 0\nblocks = 64\n\n[[block_buffer]]\nname = \"guest_blocks\"\nclient = \"guest\"\ndriver = \"disk\"\nblocks = 1\n";
    let text = format!(
        "{VALID}{}{disk}{blocks}",
        GUEST.replacen(
            "restart_within_s = 10",
            "restart_within_s = 10\nsends_to = [\"disk\"]",
            1
        )
    );
    let errors = parse(&text).expect_err("the manifest is invalid");
    assert!(
        errors.iter().any(
            |error| error.contains("unclaimed task `guest` shares block buffer `guest_blocks`")
        ),
        "{errors:?}"
    );
}
