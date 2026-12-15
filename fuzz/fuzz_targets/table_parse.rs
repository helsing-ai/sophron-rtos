// @relation(SPH-KRN-003, SPH-BLD-007, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Fuzzes `Table::parse` with arbitrary bytes.
//!
//! The target checks that the parser and the record accessors do not panic, and that the records
//! of a table that parses encode with `encode` to the same bytes. The reserved bytes of the layout
//! are not in the records, so the comparison sets them to zero in the input first.
#![no_main]

use hs_sophron_table::{
    HEADER_LEN, IRQ_LEN, MAGIC, TASK_LEN, Table, VERSION, encode, table_len,
};
use libfuzzer_sys::fuzz_target;

/// Sets the reserved bytes of each task record and each interrupt record to zero.
fn clear_reserved(bytes: &mut [u8], task_count: u8, irq_count: u8) {
    for index in 0..usize::from(task_count) {
        let base = HEADER_LEN + index * TASK_LEN;
        bytes[base + 21..base + 24].fill(0);
    }
    let irq_base = table_len(task_count, 0, 0);
    for index in 0..usize::from(irq_count) {
        let base = irq_base + index * IRQ_LEN;
        bytes[base + 2..base + 4].fill(0);
    }
}

fn check(bytes: &[u8]) {
    let Ok(table) = Table::parse(bytes) else {
        return;
    };
    let header = table.header();
    let tasks: Vec<_> = (0..=u8::MAX).filter_map(|index| table.task(index)).collect();
    let irqs: Vec<_> = (0..=u8::MAX).filter_map(|index| table.irq(index)).collect();
    let regions: Vec<_> = (0..=u8::MAX).filter_map(|index| table.region(index)).collect();
    assert_eq!(tasks.len(), usize::from(header.task_count));
    assert_eq!(irqs.len(), usize::from(header.irq_count));
    assert_eq!(regions.len(), usize::from(header.region_count));
    let mut encoded = vec![0u8; bytes.len()];
    let len = encode(&header, &tasks, &irqs, &regions, &mut encoded).expect("a parsed table encodes");
    assert_eq!(len, bytes.len());
    let mut expected = bytes.to_vec();
    clear_reserved(&mut expected, header.task_count, header.irq_count);
    assert_eq!(encoded, expected, "the parsed records re-encode to the input");
}

fuzz_target!(|data: &[u8]| {
    check(data);
    let mut prefixed = Vec::with_capacity(data.len() + 6);
    prefixed.extend_from_slice(&MAGIC.to_le_bytes());
    prefixed.extend_from_slice(&VERSION.to_le_bytes());
    prefixed.extend_from_slice(data);
    check(&prefixed);
});
