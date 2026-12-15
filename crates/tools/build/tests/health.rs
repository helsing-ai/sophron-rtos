// @relation(SPH-BLD-050, SPH-BLD-051, SPH-BLD-052, SPH-PORT-100, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the built-in test keys of the manifest: the health task and the health policy of each
//! task, the senders of a destructive test, the self-test grant, and the secret data region.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{Catalogue, HealthPolicy, Manifest, generate, parse_board, parse_family};
use hs_sophron_table::{GRANT_SELF_TEST, REGION_SECRET, Table};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

/// An unclaimed task below the QM task `client` of the valid manifest. It may send to the sensor.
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
sends_to = ["sensor"]
"#;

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

fn replaced(text: &str, old: &str, new: &str) -> String {
    assert!(text.contains(old), "the fixture holds {old:?}");
    text.replacen(old, new, 1)
}

/// The valid manifest with the sensor as the health task, with the fault report, and the client
/// with the policy `record`. The client already sends to the sensor.
fn with_health() -> String {
    let text = replaced(
        VALID,
        "supervisor = \"supervisor\"",
        "supervisor = \"supervisor\"\nhealth = \"sensor\"",
    );
    let text = replaced(
        &text,
        "posts_to = [\"client\"]",
        "posts_to = [\"client\"]\ngrants = [\"fault_report\"]",
    );
    replaced(
        &text,
        "sends_to = [\"sensor\"]",
        "sends_to = [\"sensor\"]\nhealth = \"record\"",
    )
}

fn refused(text: &str, message: &str) {
    let errors = parse(text).expect_err("the manifest is invalid");
    assert!(
        errors.iter().any(|error| error.contains(message)),
        "{message}: {errors:?}"
    );
}

/// @relation(SPH-BLD-050, scope=function, role=Verifies)
#[test]
fn the_health_task_gets_the_policy_of_each_task() {
    let manifest = parse(&with_health()).expect("valid");
    assert_eq!(manifest.health.as_deref(), Some("sensor"));
    assert_eq!(manifest.tasks[2].health, Some(HealthPolicy::Record));
    let declarations = generate(&manifest).expect("outputs").declarations;
    for expected in [
        "pub const HEALTH_FAULT_TASKS: hs_sophron_task::TaskMask = 0b0;",
        "pub const HEALTH_RECORD_TASKS: hs_sophron_task::TaskMask = 0b100;",
    ] {
        assert!(
            declarations.contains(expected),
            "{expected}\n{declarations}"
        );
    }

    let fault = replaced(&with_health(), "health = \"record\"", "health = \"fault\"");
    let declarations = generate(&parse(&fault).expect("valid"))
        .expect("outputs")
        .declarations;
    assert!(
        declarations.contains("pub const HEALTH_FAULT_TASKS: hs_sophron_task::TaskMask = 0b100;")
    );
    assert!(
        declarations.contains("pub const HEALTH_RECORD_TASKS: hs_sophron_task::TaskMask = 0b0;")
    );
}

/// @relation(SPH-BLD-050, scope=function, role=Verifies)
#[test]
fn a_system_without_a_health_task_gets_no_policy_constant() {
    let declarations = generate(&parse(VALID).expect("valid"))
        .expect("outputs")
        .declarations;
    assert!(!declarations.contains("HEALTH_"), "{declarations}");
}

/// @relation(SPH-BLD-050, scope=function, role=Verifies)
#[test]
fn a_policy_is_fault_or_record() {
    let text = replaced(
        &with_health(),
        "health = \"record\"",
        "health = \"degraded\"",
    );
    let errors = parse(&text).expect_err("an unknown policy");
    assert!(
        errors.iter().any(|error| error.contains("manifest syntax")),
        "{errors:?}"
    );
}

/// @relation(SPH-BLD-050, scope=function, role=Verifies)
#[test]
fn a_policy_needs_a_health_task() {
    let text = replaced(&with_health(), "health = \"sensor\"\n", "");
    refused(
        &text,
        "task `client` gives a health policy and the manifest names no health task",
    );
}

/// @relation(SPH-BLD-050, scope=function, role=Verifies)
#[test]
fn the_health_task_is_a_safety_task_of_the_manifest() {
    let text = replaced(&with_health(), "health = \"sensor\"", "health = \"nobody\"");
    refused(&text, "the health task `nobody` is not a task");

    let qm = format!(
        "{}{}",
        replaced(&with_health(), "health = \"sensor\"", "health = \"guest\""),
        replaced(GUEST, "band = \"unclaimed\"", "band = \"qm\"")
    );
    refused(&qm, "the health task `guest` is not a safety task");
}

/// @relation(SPH-BLD-050, scope=function, role=Verifies)
#[test]
fn a_task_with_a_policy_sends_to_the_health_task() {
    let text = format!(
        "{}{}",
        with_health(),
        replaced(GUEST, "sends_to = [\"sensor\"]", "health = \"record\"")
    );
    refused(
        &text,
        "task `guest` has a health policy and may not send to health task `sensor`",
    );
}

/// @relation(SPH-BLD-050, scope=function, role=Verifies)
#[test]
fn the_policy_fault_needs_the_fault_report_of_the_health_task() {
    let text = replaced(&with_health(), "health = \"record\"", "health = \"fault\"");
    let text = replaced(
        &text,
        "grants = [\"fault_report\"]",
        "grants = [\"task_state\"]",
    );
    refused(
        &text,
        "task `client` has the health policy `fault` and health task `sensor` does not have the fault report",
    );
    let record = replaced(&with_health(), "grants = [\"fault_report\"]", "");
    parse(&record).expect("the policy `record` needs no fault report");
}

/// The valid manifest with the client in `destructive_test_from` of the sensor, which is a safety
/// task, and with the guest, which is unclaimed.
fn with_senders(senders: &str) -> String {
    let text = replaced(
        VALID,
        "posts_to = [\"client\"]",
        &format!("posts_to = [\"client\"]\ndestructive_test_from = {senders}"),
    );
    format!("{text}{GUEST}")
}

/// The valid manifest with the client as a safety task, which may send to the sensor.
fn with_safety_client(senders: &str) -> String {
    let text = replaced(
        &with_senders(senders),
        "band = \"qm\"\npriority = 2",
        "band = \"safety\"\npriority = 2",
    );
    replaced(
        &text,
        "restart_times = 3\nrestart_within_s = 10\nsends_to = [\"sensor\"]",
        "sends_to = [\"sensor\"]",
    )
}

/// @relation(SPH-BLD-051, scope=function, role=Verifies)
#[test]
fn the_senders_of_a_destructive_test_are_a_constant_of_the_owner() {
    let manifest = parse(&with_safety_client("[\"client\"]")).expect("a safety sender");
    let declarations = generate(&manifest).expect("outputs").declarations;
    let expected = "pub const DESTRUCTIVE_TEST_FROM_SENSOR: hs_sophron_task::DestructiveTestSenders = hs_sophron_task::DestructiveTestSenders::from_mask(0b100);";
    assert!(
        declarations.contains(expected),
        "{expected}\n{declarations}"
    );
    assert!(!declarations.contains("DESTRUCTIVE_TEST_FROM_CLIENT"));
}

/// @relation(SPH-BLD-051, scope=function, role=Verifies)
#[test]
fn a_qm_owner_accepts_a_lower_band_sender() {
    let text = replaced(
        VALID,
        "sends_to = [\"sensor\"]",
        "sends_to = [\"sensor\"]\ndestructive_test_from = [\"guest\"]",
    );
    let guest = replaced(GUEST, "sends_to = [\"sensor\"]", "sends_to = [\"client\"]");
    let manifest = parse(&format!("{text}{guest}")).expect("an unclaimed sender of a QM owner");
    let declarations = generate(&manifest).expect("outputs").declarations;
    assert!(declarations.contains("DestructiveTestSenders::from_mask(0b1000);"));
}

/// @relation(SPH-BLD-051, scope=function, role=Verifies)
#[test]
fn a_safety_owner_refuses_a_qm_or_an_unclaimed_sender() {
    refused(
        &with_senders("[\"client\"]"),
        "safety task `sensor` lists QM task `client` in `destructive_test_from`",
    );
    refused(
        &with_senders("[\"guest\"]"),
        "safety task `sensor` lists unclaimed task `guest` in `destructive_test_from`",
    );
}

/// @relation(SPH-BLD-051, scope=function, role=Verifies)
#[test]
fn a_sender_of_a_destructive_test_may_send_to_the_owner() {
    refused(
        &with_senders("[\"supervisor\"]"),
        "task `supervisor` in `destructive_test_from` of `sensor` may not send to it",
    );
    refused(
        &with_senders("[\"nobody\"]"),
        "task `sensor` lists unknown task `nobody` in `destructive_test_from`",
    );
    let text = replaced(
        &with_safety_client("[\"client\"]"),
        "sends_to = [\"sensor\"]\n",
        "",
    );
    refused(
        &text,
        "task `client` in `destructive_test_from` of `sensor` may not send to it",
    );
}

const MULTICORE: &str = include_str!("manifests/multicore.toml");
const MC_FAMILY: &str = include_str!("manifests/boards/test-mc/test-mc.toml");
const MC_BOARD: &str = include_str!("manifests/boards/test-mc/test-mc-board.toml");

/// @relation(SPH-BLD-050, scope=function, role=Verifies)
#[test]
fn the_health_task_runs_on_core_0() {
    let catalogue = Catalogue {
        family_name: String::from("test-mc"),
        family: parse_family(MC_FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-mc-board"),
            parse_board(MC_BOARD, "test-mc").expect("test board"),
        )],
    };
    let text = replaced(
        MULTICORE,
        "supervisor = \"supervisor\"",
        "supervisor = \"supervisor\"\nhealth = \"warden\"",
    );
    let errors: Vec<String> = Manifest::parse(&text, &catalogue)
        .expect_err("the health task serves core 0")
        .iter()
        .map(ToString::to_string)
        .collect();
    assert!(
        errors
            .iter()
            .any(|error| error.contains("task `warden` serves core 0 and runs on another core")),
        "{errors:?}"
    );
    let text = replaced(
        MULTICORE,
        "supervisor = \"supervisor\"",
        "supervisor = \"supervisor\"\nhealth = \"supervisor\"",
    );
    let manifest = Manifest::parse(&text, &catalogue).expect("a health task on core 0");
    assert_eq!(manifest.for_core(0).health.as_deref(), Some("supervisor"));
    assert_eq!(
        manifest.for_core(1).health,
        None,
        "core 1 has no health task"
    );
}

/// @relation(SPH-BLD-052, scope=function, role=Verifies)
#[test]
fn the_self_test_grant_of_a_safety_task_reaches_the_task_record() {
    let text = replaced(
        VALID,
        "posts_to = [\"client\"]",
        "posts_to = [\"client\"]\ngrants = [\"self_test\"]",
    );
    let manifest = parse(&text).expect("a safety task may state the grant");
    let table_bytes = generate(&manifest).expect("outputs").table;
    let table = Table::parse(&table_bytes).expect("table");
    assert_eq!(
        table.task(1).map(|entry| entry.grants),
        Some(GRANT_SELF_TEST)
    );
    assert_eq!(table.task(2).map(|entry| entry.grants), Some(0));

    let debug = replaced(
        VALID,
        "posts_to = [\"client\"]",
        "posts_to = [\"client\"]\ndebug_grants = [\"self_test\"]",
    );
    let manifest = parse(&debug).expect("valid").with_debug_build(true);
    let table_bytes = generate(&manifest).expect("outputs").table;
    let table = Table::parse(&table_bytes).expect("table");
    assert_eq!(
        table.task(1).map(|entry| entry.grants),
        Some(GRANT_SELF_TEST)
    );
}

/// @relation(SPH-BLD-052, scope=function, role=Verifies)
#[test]
fn the_self_test_grant_of_a_task_that_is_not_a_safety_task_stops_the_build() {
    for key in ["grants", "debug_grants"] {
        let qm = replaced(
            VALID,
            "sends_to = [\"sensor\"]",
            &format!("sends_to = [\"sensor\"]\n{key} = [\"self_test\"]"),
        );
        refused(
            &qm,
            "task `client` states the self-test grant; only a safety task may have it",
        );
        let guest = format!("{VALID}{GUEST}{key} = [\"self_test\"]\n");
        refused(
            &guest,
            "task `guest` states the self-test grant; only a safety task may have it",
        );
    }
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn a_task_that_states_secret_has_a_secret_data_region_and_no_region_is_secret_by_default() {
    let plain = generate(&parse(VALID).expect("valid"))
        .expect("outputs")
        .table;
    let table = Table::parse(&plain).expect("table");
    for index in 0..table.header().region_count {
        let region = table.region(index).expect("a region");
        assert_eq!(region.attributes & REGION_SECRET, 0, "region {index}");
    }
    let text = replaced(
        VALID,
        "sends_to = [\"sensor\"]",
        "sends_to = [\"sensor\"]\nsecret = true",
    );
    let table_bytes = generate(&parse(&text).expect("valid"))
        .expect("outputs")
        .table;
    let table = Table::parse(&table_bytes).expect("table");
    let client = table.task(2).expect("the client");
    for offset in 0..client.region_count {
        let region = table
            .region(client.first_region + offset)
            .expect("a region of the client");
        // The second region of a task is its data region: its stack, `.data` and `.bss`.
        let secret = offset == 1;
        assert_eq!(
            region.attributes & REGION_SECRET != 0,
            secret,
            "region {offset} of the client"
        );
    }
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn a_cell_cannot_be_secret() {
    let text = replaced(
        VALID,
        "name = \"reading\"",
        "name = \"reading\"\nsecret = true",
    );
    let errors = parse(&text).expect_err("a cell has no secret key");
    assert!(
        errors.iter().any(|error| error.contains("secret")),
        "the error names the key: {errors:?}"
    );
}
