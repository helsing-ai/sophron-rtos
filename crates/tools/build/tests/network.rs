// @relation(SPH-BLD-043, SPH-BLD-045, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the network address of a system: the check of the address and the constants for the
//! task that owns `eth`; and of the link of a network peripheral from the board declarations.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, Link, Manifest, generate, parse_board, parse_family};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

/// The Ethernet MAC of the board, and its owner in the manifest.
const ETH_BOARD: &str = "\n[[peripheral]]\nname = \"eth\"\nbase = 0x40028000\nsize = 0x2000\nirq = 61\nbus_master = \"own\"\n";
const ETH_OWNER: &str = "\n[[peripheral]]\nname = \"eth\"\nowner = \"client\"\n";

fn catalogue() -> Catalogue {
    Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(&format!("{BOARD}{ETH_BOARD}"), "test-v7m").expect("test board"),
        )],
    }
}

/// Parses the valid manifest with the owner of `eth` when `owned` is true, and with the network
/// address `address`.
fn parse(address: &str, owned: bool) -> Result<Manifest, Vec<String>> {
    let owner = if owned { ETH_OWNER } else { "" };
    let text = format!("{VALID}{owner}\n[network]\naddress = \"{address}\"\n");
    Manifest::parse(&text, &catalogue())
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

/// @relation(SPH-BLD-043, scope=function, role=Verifies)
#[test]
fn a_host_address_gives_constants_for_the_declarations() {
    let manifest = parse("192.168.77.2/24", true).expect("a valid address");
    let outputs = generate(&manifest).expect("outputs");
    let declarations = outputs.declarations;
    assert!(
        declarations.contains("pub const NETWORK_ADDRESS: [u8; 4] = [192, 168, 77, 2];"),
        "{declarations}"
    );
    assert!(declarations.contains("pub const NETWORK_PREFIX: u8 = 24;"));
}

/// @relation(SPH-BLD-043, scope=function, role=Verifies)
#[test]
fn a_system_without_an_address_gets_no_network_constant() {
    let manifest = Manifest::parse(VALID, &catalogue()).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    assert!(!outputs.declarations.contains("NETWORK_ADDRESS"));
}

/// @relation(SPH-BLD-043, scope=function, role=Verifies)
#[test]
fn an_address_that_is_not_a_unicast_host_address_is_refused() {
    let host = "is not a unicast host address of its prefix";
    let form = "is not an IPv4 address with a prefix length";
    let cases = [
        ("192.168.77.0/24", host),
        ("192.168.77.255/24", host),
        ("224.0.0.1/24", host),
        ("127.0.0.1/8", host),
        ("0.1.2.3/8", host),
        ("10.0.0.1/0", host),
        ("192.168.77.2", form),
        ("192.168.77.2/33", form),
        ("192.168.77/24", form),
        ("192.168.77.2.1/24", form),
        ("192.168.077.2/24", form),
        ("192.168.256.2/24", form),
        ("192.168.-1.2/24", form),
    ];
    for (address, message) in cases {
        let errors = parse(address, true).expect_err(address);
        assert!(
            errors.iter().any(|error| error.contains(message)),
            "{address}: {errors:?}"
        );
    }
    assert!(parse("10.0.0.1/31", true).is_ok(), "a point-to-point link");
}

/// @relation(SPH-BLD-043, scope=function, role=Verifies)
#[test]
fn an_address_with_no_owner_of_eth_is_refused() {
    let errors = parse("192.168.77.2/24", false).expect_err("no owner");
    assert!(
        errors
            .iter()
            .any(|error| error.contains("no task owns `eth`")),
        "{errors:?}"
    );
}

/// A catalogue whose boards each declare `eth` with the link keys of `links`, one entry per board.
fn link_catalogue(links: &[&str]) -> Result<Catalogue, String> {
    let mut boards = Vec::new();
    for (index, keys) in links.iter().enumerate() {
        let text = format!("{BOARD}{ETH_BOARD}{keys}");
        boards.push((format!("board{index}"), parse_board(&text, "test-v7m")?));
    }
    Ok(Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY)?,
        boards,
    })
}

/// Parses the valid manifest, with the owner of `eth`, on the boards of `catalogue`.
fn parse_on(catalogue: &Catalogue) -> Result<Manifest, Vec<String>> {
    let names: Vec<String> = catalogue
        .boards
        .iter()
        .map(|(name, _)| format!("\"{name}\""))
        .collect();
    let text = format!("{VALID}{ETH_OWNER}").replacen(
        "boards = [\"test-board\"]",
        &format!("boards = [{}]", names.join(", ")),
        1,
    );
    Manifest::parse(&text, catalogue)
        .map_err(|errors| errors.iter().map(ToString::to_string).collect())
}

const FULL_100: &str = "link_speed_mbps = 100\nlink_duplex = \"full\"\n";

/// @relation(SPH-BLD-045, scope=function, role=Verifies)
#[test]
fn the_link_of_the_board_reaches_the_chip_check_and_the_owner() {
    let catalogue = link_catalogue(&[FULL_100]).expect("a board with a link");
    let (_, board) = &catalogue.boards[0];
    let link = board.peripheral("eth").and_then(|eth| eth.link());
    assert_eq!(
        link,
        Some(Link {
            speed_mbps: 100,
            full_duplex: true
        })
    );
    let manifest = parse_on(&catalogue).expect("valid");
    let outputs = generate(&manifest).expect("outputs");
    assert!(
        outputs
            .task_peripherals
            .contains("chip::with_link(peripheral, Some((100, true)))"),
        "{}",
        outputs.task_peripherals
    );
    let start = outputs
        .tasks
        .iter()
        .find(|image| image.name == "client")
        .map(|image| format!("{}{}", outputs.declarations, image.rust))
        .expect("the start code of the owner");
    assert!(start.contains("pub eth_link_speed_mbps: u32,"), "{start}");
    assert!(start.contains("eth_link_speed_mbps: 100,"), "{start}");
    assert!(start.contains("eth_link_full_duplex: true,"), "{start}");
    let half = link_catalogue(&["link_speed_mbps = 10\nlink_duplex = \"half\"\n"]).expect("half");
    let outputs = generate(&parse_on(&half).expect("valid")).expect("outputs");
    assert!(
        outputs
            .task_peripherals
            .contains("chip::with_link(peripheral, Some((10, false)))")
    );
}

/// @relation(SPH-BLD-045, scope=function, role=Verifies)
#[test]
fn a_peripheral_without_a_link_gives_none_to_the_chip_check_and_no_field() {
    let catalogue = link_catalogue(&[""]).expect("a board without a link");
    let outputs = generate(&parse_on(&catalogue).expect("valid")).expect("outputs");
    assert!(
        outputs
            .task_peripherals
            .contains("chip::with_link(peripheral, None)")
    );
    assert!(!outputs.declarations.contains("link_speed_mbps"));
    for image in &outputs.tasks {
        assert!(!image.rust.contains("link_speed_mbps"));
    }
}

/// @relation(SPH-BLD-045, scope=function, role=Verifies)
#[test]
fn a_link_with_a_wrong_or_missing_key_is_refused() {
    let cases = [
        (
            "link_speed_mbps = 100\n",
            "states `link_speed_mbps` without `link_duplex`",
        ),
        (
            "link_duplex = \"full\"\n",
            "states `link_duplex` without `link_speed_mbps`",
        ),
        (
            "link_speed_mbps = 1000\nlink_duplex = \"full\"\n",
            "states `link_speed_mbps = 1000`; the speeds are 10 and 100",
        ),
        (
            "link_speed_mbps = 100\nlink_duplex = \"auto\"\n",
            "states `link_duplex = \"auto\"`; the values are `full` and `half`",
        ),
    ];
    for (keys, message) in cases {
        let error = link_catalogue(&[keys]).expect_err(keys);
        assert!(error.contains(message), "{keys}: {error}");
    }
}

/// @relation(SPH-BLD-045, scope=function, role=Verifies)
#[test]
fn boards_that_differ_in_the_link_stop_the_build() {
    let half = "link_speed_mbps = 100\nlink_duplex = \"half\"\n";
    for links in [[FULL_100, half], [FULL_100, ""]] {
        let catalogue = link_catalogue(&links).expect("two boards");
        let errors = parse_on(&catalogue).expect_err("one task image serves each board");
        assert!(
            errors
                .iter()
                .any(|error| error.contains("`eth` has another link on board `board1`")),
            "{errors:?}"
        );
    }
}
