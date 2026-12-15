// @relation(SPH-PORT-100, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the secret regions that a fault outside the shim core, for example a panic, gives to the
//! safe state from the bytes of the image table.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

mod support;

use hs_sophron_shim_core::secret_regions_of;
use hs_sophron_table::{REGION_DEVICE, REGION_SECRET, RegionEntry};
use support::{STACK_BYTES, qm, regions_of, safety, table, table_of};

/// The regions of task `task`, with the secret attribute on the data region.
fn with_secret_data(task: u8) -> Vec<RegionEntry> {
    let mut regions = regions_of(task).to_vec();
    regions[1].attributes |= REGION_SECRET;
    regions
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn the_secret_regions_of_a_valid_table_are_given() {
    let bytes = table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), with_secret_data(1), STACK_BYTES),
        ],
        &[],
    );
    assert_eq!(
        secret_regions_of(&bytes).as_slice(),
        [with_secret_data(1)[1]]
    );
    let plain = table(&[safety(), qm()], &[]);
    assert!(
        secret_regions_of(&plain).as_slice().is_empty(),
        "a table with no secret region"
    );
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn bytes_that_are_not_a_table_give_no_secret_region() {
    assert!(secret_regions_of(&[]).as_slice().is_empty());
    assert!(secret_regions_of(&[0xFF; 16]).as_slice().is_empty());
}

/// A table with a secret region that the safe state cannot clear never booted a task, so it gives
/// no secret region.
/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn a_table_with_a_secret_device_region_gives_no_secret_region() {
    let mut device = with_secret_data(1);
    device[1].attributes |= REGION_DEVICE;
    let bytes = table_of(
        &[
            (safety(), regions_of(0).to_vec(), STACK_BYTES),
            (qm(), device, STACK_BYTES),
        ],
        &[],
    );
    assert!(secret_regions_of(&bytes).as_slice().is_empty());
}
