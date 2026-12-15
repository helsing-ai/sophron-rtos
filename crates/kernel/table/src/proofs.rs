// @relation(SPH-KRN-003, SPH-BLD-007, SPH-BLD-049, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Proof harnesses of the table reader (HA-PANIC-EVIDENCE).

use crate::layout::{
    HEADER_LEN, IRQ_LEN, KERNEL_IMAGE_LEN, REGION_LEN, TABLE_CRC_LEN, TASK_IMAGE_LEN, TASK_LEN,
};
use crate::read::Table;

/// The largest input: a header, one task, one interrupt, one region and the image part.
const MAX_BYTES: usize = HEADER_LEN
    + TASK_LEN
    + IRQ_LEN
    + REGION_LEN
    + KERNEL_IMAGE_LEN
    + TASK_IMAGE_LEN
    + TABLE_CRC_LEN;

/// `Table::parse` does not panic on any input of up to `MAX_BYTES` bytes, and the record
/// accessors of a parsed table do not panic for any index.
/// @relation(SPH-KRN-003, SPH-KRN-004, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(3)]
fn parse_and_accessors_never_panic() {
    let bytes: [u8; MAX_BYTES] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= MAX_BYTES);
    let Some(input) = bytes.get(..len) else {
        return;
    };
    let parsed = Table::parse(input);
    kani::cover!(parsed.is_ok(), "a table parses");
    let Ok(table) = parsed else {
        return;
    };
    let index: u8 = kani::any();
    let header = table.header();
    let task = table.task(index);
    let irq = table.irq(index);
    let region = table.region(index);
    assert_eq!(table.task_image(index).is_some(), index < header.task_count);
    assert!(table.kernel_image().is_some());
    assert!(table.crc().is_some());
    assert_eq!(task.is_some(), index < header.task_count);
    assert_eq!(irq.is_some(), index < header.irq_count);
    assert_eq!(region.is_some(), index < header.region_count);
}

/// One lookup of the CRC-32C table equals eight steps of the bitwise definition of SPH-BLD-049, for
/// each state and each byte. So the CRC of the table is the CRC of the bitwise definition for each
/// input.
/// @relation(SPH-BLD-049, SPH-SHIM-058, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(9)]
fn the_crc_lookup_is_eight_bitwise_steps() {
    let state: u32 = kani::any();
    let byte: u8 = kani::any();
    let mut bitwise = state ^ u32::from(byte);
    for _ in 0..8 {
        bitwise = crate::crc::bitwise_step(bitwise);
    }
    assert_eq!(crate::crc::crc32c_byte(state, byte), bitwise);
}

/// The largest list of the harness: the header and two entries.
const MAX_DMA_BYTES: usize = crate::dma::DMA_HEADER_LEN + 2 * crate::dma::DMA_ENTRY_LEN;

/// `dma_count` and `dma_entry` do not panic on any input of up to `MAX_DMA_BYTES` bytes and any
/// index. An entry exists exactly for an index below the count of a well-formed list, and its name
/// is 1 to 16 bytes of the field (SPH-BLD-042).
/// @relation(SPH-BLD-042, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(50)]
fn dma_reader_stays_inside_the_list() {
    let bytes: [u8; MAX_DMA_BYTES] = kani::any();
    let len: usize = kani::any();
    kani::assume(len <= MAX_DMA_BYTES);
    let Some(input) = bytes.get(..len) else {
        return;
    };
    let index: usize = kani::any();
    let count = crate::dma::dma_count(input);
    let entry = crate::dma::dma_entry(input, index);
    kani::cover!(entry.is_some(), "an entry reads");
    if let Some(entry) = entry {
        let Some(count) = count else {
            panic!("an entry of a list with no count");
        };
        assert!(index < count);
        assert!(!entry.master.is_empty());
        assert!(entry.master.len() <= crate::dma::DMA_MASTER_LEN);
    }
    if let Some(count) = count {
        assert_eq!(input.len(), crate::dma::dma_len(count));
    }
}
