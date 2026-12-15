// @relation(SPH-BLD-029, SPH-BLD-030, SPH-BLD-061, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the clients of a block driver task and of the block buffers that they share.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Manifest, generate, parse_board, parse_family};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

/// Two QM clients of one QM block driver task, and a safety task.
const TASKS: &str = r#"
[[task]]
name = "disk"
entry = "tasks::disk"
band = "qm"
priority = 3
budget_us = 1000
period_us = 4000
period_budget_us = 4000
stack_bytes = 2048
restart_times = 3
restart_within_s = 10

[[task]]
name = "logger"
entry = "tasks::logger"
band = "qm"
priority = 4
budget_us = 1000
period_us = 4000
period_budget_us = 4000
stack_bytes = 2048
restart_times = 3
restart_within_s = 10
sends_to = ["disk"]

[[task]]
name = "archive"
entry = "tasks::archive"
band = "qm"
priority = 5
budget_us = 1000
period_us = 4000
period_budget_us = 4000
stack_bytes = 2048
restart_times = 3
restart_within_s = 10
sends_to = ["disk"]
"#;

const CLIENTS: &str = r#"
[[block_client]]
driver = "disk"
client = "logger"
first_block = 0
blocks = 1024

[[block_client]]
driver = "disk"
client = "archive"
first_block = 1024
blocks = 2048

[[block_buffer]]
name = "logger_blocks"
driver = "disk"
client = "logger"
blocks = 4
"#;

fn catalogue() -> Catalogue {
    catalogue_of(BOARD)
}

fn catalogue_of(board: &str) -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(board, "test-v7m").expect("test board"),
        )],
    }
}

fn parse(text: &str) -> Result<Manifest, Vec<String>> {
    Manifest::parse(text, &catalogue())
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

fn system(clients: &str) -> String {
    format!("{VALID}{TASKS}{clients}")
}

fn start_of(manifest: &Manifest, task: &str) -> String {
    let outputs = generate(manifest).expect("outputs");
    outputs
        .tasks
        .iter()
        .find(|image| image.name == task)
        .map(|image| image.rust.clone())
        .expect("task image")
}

/// @relation(SPH-BLD-029, scope=function, role=Verifies)
#[test]
fn the_driver_gets_the_table_of_its_clients() {
    let manifest = parse(&system(CLIENTS)).expect("valid");
    let declarations = generate(&manifest).expect("outputs").declarations;
    assert!(
        declarations
            .contains("pub const BLOCK_CLIENTS_DISK: [hs_sophron_task::BlockClient; 2] = ["),
        "{declarations}"
    );
    assert!(
        declarations.contains("hs_sophron_task::BlockClient { client: hs_sophron_task::TaskIndex(4), first_block: 0, blocks: 1024, priority: 4 },"),
        "{declarations}"
    );
    assert!(
        declarations.contains("hs_sophron_task::BlockClient { client: hs_sophron_task::TaskIndex(5), first_block: 1024, blocks: 2048, priority: 5 },"),
        "{declarations}"
    );
}

/// @relation(SPH-BLD-029, scope=function, role=Verifies)
#[test]
fn overlapping_ranges_stop_the_build() {
    let overlapping = CLIENTS.replacen("first_block = 1024", "first_block = 1000", 1);
    let errors = parse(&system(&overlapping)).expect_err("overlap");
    assert!(
        errors.iter().any(|error| error
            .contains("the block ranges of clients `logger` and `archive` of `disk` overlap")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-029, scope=function, role=Verifies)
#[test]
fn a_client_that_may_not_send_to_the_driver_stops_the_build() {
    let text = system(CLIENTS).replacen("sends_to = [\"disk\"]", "", 1);
    let errors = parse(&text).expect_err("no send");
    assert!(
        errors.iter().any(|error| error
            .contains("block client `logger` may not send to its block driver task `disk`")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-029, scope=function, role=Verifies)
#[test]
fn a_safety_client_of_a_qm_driver_stops_the_build() {
    let safety = format!(
        "{CLIENTS}\n[[block_client]]\ndriver = \"disk\"\nclient = \"sensor\"\nfirst_block = 4096\nblocks = 8\n"
    );
    let errors = parse(&system(&safety)).expect_err("safety client");
    assert!(
        errors.iter().any(|error| error.contains(
            "block client `sensor` is a safety task and its block driver task `disk` is a QM task"
        )),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-030, scope=function, role=Verifies)
#[test]
fn a_block_buffer_is_one_shared_region_of_the_client_and_the_driver() {
    let manifest = parse(&system(CLIENTS)).expect("valid");
    let logger = start_of(&manifest, "logger");
    let disk = start_of(&manifest, "disk");
    let handle = |text: &str| {
        text.lines()
            .find(|line| {
                line.contains("logger_blocks: hs_sophron_task_rt::DmaBuffer::from_start_code(")
            })
            .map(str::trim)
            .map(String::from)
    };
    let in_logger = handle(&logger).expect("the client holds the buffer");
    assert_eq!(
        handle(&disk),
        Some(in_logger.clone()),
        "one address and size in both"
    );
    assert!(
        in_logger.contains(", 0x800, 0)"),
        "4 blocks of 512 bytes: {in_logger}"
    );
    let declarations = generate(&manifest).expect("outputs").declarations;
    assert!(
        declarations.contains("hs_sophron_task::BlockBufferGrant { index: 0, client: hs_sophron_task::TaskIndex(4), blocks: 4 },"),
        "{declarations}"
    );
    assert!(
        declarations.contains("pub const BLOCK_BUFFER_LOGGER_BLOCKS: u8 = 0;"),
        "{declarations}"
    );
    assert!(!start_of(&manifest, "archive").contains("logger_blocks"));
}

/// @relation(SPH-BLD-030, scope=function, role=Verifies)
#[test]
fn a_block_buffer_of_a_task_that_is_not_a_client_stops_the_build() {
    let stranger = CLIENTS.replacen(
        "client = \"logger\"\nblocks = 4",
        "client = \"client\"\nblocks = 4",
        1,
    );
    let errors = parse(&system(&stranger)).expect_err("not a client");
    assert!(
        errors.iter().any(|error| error
            .contains("block buffer `logger_blocks`: `client` is not a block client of `disk`")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-030, scope=function, role=Verifies)
#[test]
fn a_block_buffer_between_bands_stops_the_build() {
    let text = system(CLIENTS).replacen(
        "name = \"logger\"\nentry = \"tasks::logger\"\nband = \"qm\"",
        "name = \"logger\"\nentry = \"tasks::logger\"\nband = \"safety\"",
        1,
    );
    let errors = parse(&text).expect_err("bands");
    assert!(
        errors.iter().any(|error| error
            .contains("block buffer `logger_blocks` is between tasks of different bands")),
        "{errors:?}"
    );
}

/// A block buffer belongs to its block driver task. The block buffer of the client `logger` of the
/// driver `disk` names DMA engine `dma1` as its master. When `disk` owns the engine and no other task
/// holds a buffer of it, the engine serves its owner alone; when the client `archive` owns the engine
/// and holds a DMA buffer of it, the engine serves its owner and `disk`, and the build stops
/// (SPH-BLD-061).
/// @relation(SPH-BLD-061, scope=function, role=Verifies)
#[test]
fn a_block_buffer_counts_for_the_owner_of_a_dma_engine() {
    let board = format!(
        "{BOARD}\n[[peripheral]]\nname = \"dma1\"\nbase = 0x40020000\nsize = 0x1000\nbus_master = \"engine\"\n"
    );
    let catalogue = catalogue_of(&board);
    let clients = CLIENTS.replacen("blocks = 4\n", "blocks = 4\nmaster = \"dma1\"\n", 1);
    assert_ne!(clients, CLIENTS, "the fixture holds the block buffer");
    let engine_of =
        |owner: &str| format!("\n[[peripheral]]\nname = \"dma1\"\nowner = \"{owner}\"\n");
    let driver_owns = format!("{}{}", system(&clients), engine_of("disk"));
    let result = Manifest::parse(&driver_owns, &catalogue);
    assert!(result.is_ok(), "the driver owns the engine: {result:?}");
    let own_buffer = "\n[[dma_buffer]]\nname = \"samples\"\nowner = \"archive\"\nbytes = 256\nmaster = \"dma1\"\n";
    let client_owns = format!("{}{}{own_buffer}", system(&clients), engine_of("archive"));
    let errors: Vec<String> = Manifest::parse(&client_owns, &catalogue)
        .expect_err("the owner and the driver hold buffers of the engine")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(
        errors.iter().any(|error| error
            .contains("DMA engine `dma1` serves buffers of its owner `archive` and of `disk`")),
        "{errors:?}"
    );
}
