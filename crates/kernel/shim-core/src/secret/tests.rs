// @relation(SPH-PORT-100, SPH-SHIM-025, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the secret regions and of the order of the safe state.

use super::{
    MAX_SECRET_REGIONS, SafeStateSteps, SecretRegions, apply_safe_state, find_secret_regions,
    is_secret, secret_region_valid, secret_regions,
};
use hs_sophron_table::{
    Band, REGION_DEVICE, REGION_EXECUTE, REGION_READ, REGION_SECRET, REGION_SHARED, REGION_WRITE,
    RegionEntry, Table, TableHeader, TaskEntry, encode,
};
use std::collections::BTreeMap;

const BASE: u32 = 0x2000_0000;

/// A model of the memory and the outputs of a chip, which records each step in order.
#[derive(Default)]
struct Model {
    memory: BTreeMap<u32, u8>,
    steps: Vec<Step>,
}

#[derive(Debug, PartialEq, Eq)]
enum Step {
    Outputs,
    Zero(u32),
}

impl SafeStateSteps for Model {
    fn outputs_inactive(&mut self) {
        self.steps.push(Step::Outputs);
    }

    fn zero_byte(&mut self, address: u32) {
        self.memory.insert(address, 0);
        self.steps.push(Step::Zero(address));
    }
}

fn region(base: u32, size: u32, attributes: u32) -> RegionEntry {
    RegionEntry {
        base,
        size,
        attributes,
    }
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn the_outputs_are_inactive_before_each_byte_of_each_secret_region_is_zero() {
    let secret = REGION_READ | REGION_WRITE | REGION_SECRET;
    let regions = [region(BASE, 64, secret), region(BASE + 0x1000, 32, secret)];
    let mut model = Model::default();
    for address in (BASE..BASE + 64).chain(BASE + 0x1000..BASE + 0x1020) {
        model.memory.insert(address, 0xA5);
    }
    model.memory.insert(BASE + 64, 0xA5);
    apply_safe_state(&mut model, &regions);
    assert_eq!(
        model.steps.first(),
        Some(&Step::Outputs),
        "the outputs first"
    );
    assert_eq!(model.steps.len(), 1 + 64 + 32, "one write for each byte");
    for address in (BASE..BASE + 64).chain(BASE + 0x1000..BASE + 0x1020) {
        assert_eq!(model.memory[&address], 0, "0x{address:08x}");
    }
    assert_eq!(
        model.memory[&(BASE + 64)],
        0xA5,
        "a byte past the region keeps its value"
    );
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn with_no_secret_region_the_safe_state_writes_no_memory() {
    let mut model = Model::default();
    apply_safe_state(&mut model, &[]);
    assert_eq!(model.steps, [Step::Outputs]);
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn only_plain_writable_memory_can_be_secret() {
    let secret = REGION_READ | REGION_WRITE | REGION_SECRET;
    assert!(secret_region_valid(&region(BASE, 32, secret)));
    for (attributes, case) in [
        (REGION_READ | REGION_SECRET, "read only"),
        (secret | REGION_DEVICE, "device"),
        (secret | REGION_SHARED, "shared"),
        (secret | REGION_EXECUTE, "executable"),
    ] {
        assert!(
            !secret_region_valid(&region(BASE, 32, attributes)),
            "{case}"
        );
    }
    assert!(
        !secret_region_valid(&region(0xFFFF_FFE0, 64, secret)),
        "wraps"
    );
    let mut model = Model::default();
    apply_safe_state(
        &mut model,
        &[region(0x4000_0000, 32, secret | REGION_DEVICE)],
    );
    assert_eq!(
        model.steps,
        [Step::Outputs],
        "an invalid region is not written"
    );
    assert!(is_secret(&region(BASE, 32, secret)));
    assert!(!is_secret(&region(BASE, 32, REGION_READ | REGION_WRITE)));
}

fn table_with(regions: &[RegionEntry]) -> Vec<u8> {
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor: 0,
        fault_bits: 1,
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let task = TaskEntry {
        name: [0; 16],
        band: Band::Safety,
        priority: 0,
        first_region: 0,
        region_count: u8::try_from(regions.len()).unwrap(),
        restart_times: 0,
        restart_window_s: 0,
        budget_us: 1,
        stack_bytes: 32,
        send_mask: 0,
        post_mask: 0,
        period_us: 1,
        period_budget_us: 1,
        grants: 0,
    };
    let mut buffer = vec![0u8; 8192];
    let len = encode(&header, &[task], &[], regions, &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

/// @relation(SPH-PORT-100, scope=function, role=Verifies)
#[test]
fn the_secret_regions_of_a_table_are_its_regions_with_the_secret_attribute() {
    let data = region(BASE, 64, REGION_READ | REGION_WRITE | REGION_SECRET);
    let plain = region(BASE + 0x100, 64, REGION_READ | REGION_WRITE);
    let bytes = table_with(&[plain, data]);
    let found = secret_regions(&Table::parse(&bytes).unwrap()).expect("valid");
    assert_eq!(found.as_slice(), [data]);
    let none = table_with(&[plain]);
    assert!(
        secret_regions(&Table::parse(&none).unwrap())
            .unwrap()
            .as_slice()
            .is_empty()
    );
    let device = region(
        0x4000_0000,
        64,
        REGION_READ | REGION_WRITE | REGION_DEVICE | REGION_SECRET,
    );
    let bad = table_with(&[plain, device]);
    assert_eq!(
        secret_regions(&Table::parse(&bad).unwrap()),
        None,
        "a secret device"
    );
    let over = u32::try_from(MAX_SECRET_REGIONS).unwrap() + 1;
    let many: Vec<RegionEntry> = (0..over)
        .map(|i| region(BASE + i * 0x100, 32, data.attributes))
        .collect();
    let too_many = table_with(&many);
    assert_eq!(
        secret_regions(&Table::parse(&too_many).unwrap()),
        None,
        "one region more than the capacity"
    );
    let most: Vec<RegionEntry> = many[..32].to_vec();
    let at_most = table_with(&most);
    assert_eq!(
        secret_regions(&Table::parse(&at_most).unwrap())
            .unwrap()
            .as_slice()
            .len(),
        32
    );
}

/// The search in place replaces the regions of an earlier search, and a refused table leaves no
/// region, also after an earlier table with secret regions, so that the safe state of a refused
/// table writes no address of it (SPH-PORT-100, SPH-SHIM-025).
/// @relation(SPH-PORT-100, SPH-SHIM-025, scope=function, role=Verifies)
#[test]
fn a_refused_table_leaves_no_secret_region_in_place() {
    let data = region(BASE, 64, REGION_READ | REGION_WRITE | REGION_SECRET);
    let other = region(BASE + 0x100, 64, data.attributes);
    let mut found = SecretRegions::NONE;
    let first = table_with(&[data, other]);
    assert!(find_secret_regions(
        &Table::parse(&first).unwrap(),
        &mut found
    ));
    assert_eq!(found.as_slice(), [data, other]);
    let second = table_with(&[other]);
    assert!(find_secret_regions(
        &Table::parse(&second).unwrap(),
        &mut found
    ));
    assert_eq!(found.as_slice(), [other]);
    let device = region(
        0x4000_0000,
        64,
        REGION_READ | REGION_WRITE | REGION_DEVICE | REGION_SECRET,
    );
    let refused = table_with(&[data, device]);
    assert!(!find_secret_regions(
        &Table::parse(&refused).unwrap(),
        &mut found
    ));
    assert!(found.as_slice().is_empty());
}
