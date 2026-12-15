// @relation(DEMO-NUCLEO-H7-005, DEMO-NUCLEO-H7-006, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the manifest of the NUCLEO-H753ZI demonstration against the path from the user button
//! B1 to the red LED LD3 and the console. The bench shows the state at rest; a press needs a person
//! at the board.
#![allow(
    clippy::expect_used,
    missing_docs,
    reason = "test code panics to report a failure"
)]

#[path = "../src/bits.rs"]
mod bits;

use hs_sophron_build::Manifest;
use std::path::Path;

fn manifest() -> Manifest {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("manifest.toml");
    Manifest::load(&path).expect("the manifest loads")
}

fn owner_of(manifest: &Manifest, peripheral: &str) -> String {
    manifest
        .peripherals
        .iter()
        .find(|entry| entry.name == peripheral)
        .map(|entry| entry.owner.clone())
        .expect("the manifest gives the peripheral")
}

/// @relation(DEMO-NUCLEO-H7-005, DEMO-NUCLEO-H7-006, scope=function, role=Verifies)
#[test]
fn the_button_task_owns_the_line_of_b1_and_the_port_of_pc13() {
    let manifest = manifest();
    let line = manifest
        .lines
        .iter()
        .find(|line| line.line.name == "button")
        .expect("the manifest gives the line of B1");
    assert_eq!(line.owner, "button");
    assert_eq!((line.line.port.as_str(), line.line.pin), ("gpioc", 13));
    assert_eq!(
        line.line.edge, "both",
        "a press and a release each wake the task"
    );
    assert_eq!(owner_of(&manifest, "gpioc"), "button");
    let button = manifest.task("button").expect("the button task");
    assert!(button.sends_to.iter().any(|to| to == "console"));
}

/// @relation(DEMO-NUCLEO-H7-005, scope=function, role=Verifies)
#[test]
fn the_button_task_gives_the_level_of_b1_to_the_task_that_owns_ld3() {
    let manifest = manifest();
    assert_eq!(owner_of(&manifest, "gpiob"), "blink", "LD3 is PB14");
    let button = manifest.task("button").expect("the button task");
    assert_eq!(button.posts_to, ["blink"]);
    let cell = manifest
        .cells
        .iter()
        .find(|cell| cell.name == "b1")
        .expect("the b1 cell");
    assert_eq!(cell.writer, "button");
    assert_eq!(cell.readers, ["blink"]);
}

/// @relation(DEMO-NUCLEO-H7-005, scope=function, role=Verifies)
#[test]
fn the_button_bit_is_free_in_the_blink_task() {
    let manifest = manifest();
    let blink = manifest.task("blink").expect("the blink task");
    let timer = manifest.timer_bit(blink).expect("a timer bit");
    let mut taken = (1_u32 << timer) | (1_u32 << manifest.fault_bit);
    for irq in manifest.irqs.iter().filter(|irq| irq.owner == "blink") {
        taken |= 1 << irq.bit;
    }
    assert_eq!(bits::BUTTON_BIT.count_ones(), 1);
    assert_eq!(bits::BUTTON_BIT & taken, 0);
}
