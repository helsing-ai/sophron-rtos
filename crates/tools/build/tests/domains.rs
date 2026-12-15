// @relation(SPH-BLD-056, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the groups of bus masters that share one access domain: the declaration in the family,
//! and the refusal of a manifest that gives the masters of one group to more than one task.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Manifest, parse_board, parse_family};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

/// The family masters with a card controller, and the group of the Ethernet MAC and the card
/// controller.
const MASTERS: &str = "dma_masters = [\"dma1\", \"eth\", \"sdmmc1\"]";
const GROUP: &str = "\n[[dma_domain]]\nmasters = [\"eth\", \"sdmmc1\"]\n";

/// A DMA engine, an Ethernet MAC and a card controller, each with its bus master.
const MASTERS_BOARD: &str = r#"
[[peripheral]]
name = "dma1"
base = 0x40020000
size = 0x1000
bus_master = "engine"

[[peripheral]]
name = "eth"
base = 0x40028000
size = 0x2000
bus_master = "own"

[[peripheral]]
name = "sdmmc1"
base = 0x52007000
size = 0x1000
bus_master = "own"
"#;

/// Gives the test family with the card controller in `dma_masters` and the groups `groups`.
fn family_with(groups: &str) -> String {
    let family = FAMILY.replacen("dma_masters = [\"dma1\", \"eth\"]", MASTERS, 1);
    assert_ne!(family, FAMILY, "the fixture declares its bus masters");
    format!("{family}{groups}")
}

fn catalogue_with(groups: &str) -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(&family_with(groups)).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(&format!("{BOARD}{MASTERS_BOARD}"), "test-v7m").expect("test board"),
        )],
    }
}

fn parse(groups: &str, additions: &str) -> Result<Manifest, Vec<String>> {
    Manifest::parse(&format!("{VALID}{additions}"), &catalogue_with(groups))
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

fn owner(peripheral: &str, task: &str) -> String {
    format!("\n[[peripheral]]\nname = \"{peripheral}\"\nowner = \"{task}\"\n")
}

fn buffer(name: &str, task: &str, master: &str) -> String {
    format!(
        "\n[[dma_buffer]]\nname = \"{name}\"\nowner = \"{task}\"\nbytes = 1024\nmaster = \"{master}\"\n"
    )
}

/// Tells whether `errors` holds the refusal of the group of `eth` and `sdmmc1` with `first` and
/// `second` as the two holders.
fn refuses(errors: &[String], first: &str, second: &str) -> bool {
    errors.iter().any(|error| {
        error.contains(
            "the bus masters `eth`, `sdmmc1` share one access domain, and two tasks hold them",
        ) && error.contains(first)
            && error.contains(second)
    })
}

/// @relation(SPH-BLD-056, scope=function, role=Verifies)
#[test]
fn the_peripherals_of_one_domain_for_two_tasks_stop_the_build() {
    let additions = format!("{}{}", owner("eth", "client"), owner("sdmmc1", "sensor"));
    let errors = parse(GROUP, &additions).expect_err("two owners of one domain");
    assert!(
        refuses(
            &errors,
            "peripheral `eth` belongs to `client`",
            "peripheral `sdmmc1` belongs to `sensor`"
        ),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-056, scope=function, role=Verifies)
#[test]
fn a_dma_buffer_of_one_domain_for_another_task_stops_the_build() {
    let additions = format!(
        "{}{}",
        owner("eth", "client"),
        buffer("cards", "sensor", "sdmmc1")
    );
    let errors = parse(GROUP, &additions).expect_err("two holders of one domain");
    assert!(
        refuses(
            &errors,
            "peripheral `eth` belongs to `client`",
            "DMA buffer `cards` of `sdmmc1` belongs to `sensor`"
        ),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-056, scope=function, role=Verifies)
#[test]
fn a_block_buffer_of_one_domain_for_another_driver_stops_the_build() {
    let disk = r#"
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

[[block_client]]
driver = "disk"
client = "client"
first_block = 0
blocks = 1024

[[block_buffer]]
name = "client_blocks"
driver = "disk"
client = "client"
blocks = 4
master = "sdmmc1"
"#;
    let sends = VALID.replacen(
        "sends_to = [\"sensor\"]",
        "sends_to = [\"sensor\", \"disk\"]",
        1,
    );
    assert_ne!(sends, VALID, "the fixture holds the client");
    let text = format!(
        "{sends}{disk}{}{}",
        owner("eth", "sensor"),
        owner("sdmmc1", "disk")
    );
    let errors = Manifest::parse(&text, &catalogue_with(GROUP))
        .map(|_| ())
        .expect_err("two holders of one domain");
    let errors: Vec<String> = errors.iter().map(ToString::to_string).collect();
    assert!(
        refuses(
            &errors,
            "peripheral `eth` belongs to `sensor`",
            "block buffer `client_blocks` of `sdmmc1` belongs to `disk`"
        ),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-056, scope=function, role=Verifies)
#[test]
fn one_task_that_holds_each_master_of_a_domain_is_accepted() {
    let additions = format!(
        "{}{}{}{}",
        owner("eth", "client"),
        owner("sdmmc1", "client"),
        buffer("frames", "client", "eth"),
        buffer("cards", "client", "sdmmc1")
    );
    parse(GROUP, &additions).expect("one holder of the domain");
}

/// @relation(SPH-BLD-056, scope=function, role=Verifies)
#[test]
fn bus_masters_that_the_family_does_not_group_have_their_own_owners() {
    let additions = format!("{}{}", owner("eth", "client"), owner("sdmmc1", "sensor"));
    parse("", &additions).expect("each master is alone in its domain");
    let engine = format!(
        "{}{}{}",
        owner("dma1", "supervisor"),
        buffer("samples", "sensor", "dma1"),
        buffer("frames", "client", "dma1")
    );
    parse(GROUP, &engine).expect("the engine is alone in its domain");
}

/// @relation(SPH-BLD-056, scope=function, role=Verifies)
#[test]
fn a_group_that_is_not_a_set_of_family_masters_is_refused() {
    let cases = [
        (
            "\n[[dma_domain]]\nmasters = [\"eth\", \"usb1\"]\n",
            "the access domain of `eth`, `usb1` names `usb1`, which is not in `dma_masters`",
        ),
        (
            "\n[[dma_domain]]\nmasters = [\"eth\"]\n",
            "the access domain of `eth` holds fewer than two bus masters",
        ),
        (
            "\n[[dma_domain]]\nmasters = [\"eth\", \"sdmmc1\"]\n\n[[dma_domain]]\nmasters = [\"dma1\", \"eth\"]\n",
            "bus master `eth` is in two access domains",
        ),
    ];
    for (groups, message) in cases {
        let errors = parse(groups, "").expect_err("the family is refused");
        assert!(
            errors.iter().any(|error| error.contains(message)),
            "{message}: {errors:?}"
        );
    }
    let nested = family_with("dma_domains = [[\"eth\", \"sdmmc1\"]]\n");
    assert!(
        parse_family(&nested).is_err(),
        "a group is a table entry, not a nested array"
    );
}
