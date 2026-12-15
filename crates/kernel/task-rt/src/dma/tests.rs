// @relation(SPH-TGT-012, SPH-TGT-013, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::expect_used,
    clippy::indexing_slicing,
    clippy::as_conversions,
    reason = "test code takes the address of a local buffer and panics to report a failure"
)]
use super::*;

/// A DMA buffer over a buffer of the test, in place of a shared region.
fn over(buffer: &mut [u32; 4]) -> DmaBuffer {
    let mut dma = DmaBuffer::from_start_code(0, 16, 0);
    dma.base = buffer.as_mut_ptr() as usize;
    dma
}

/// @relation(SPH-TGT-012, scope=function, role=Verifies)
#[test]
fn a_word_reaches_its_offset_in_the_buffer() {
    let mut buffer = [0u32; 4];
    let mut dma = over(&mut buffer);
    assert!(dma.write_word(8, 0x8000_0001));
    assert_eq!(dma.read_word(8), Some(0x8000_0001));
    assert_eq!(dma.read_word(12), Some(0));
    assert_eq!(buffer[2], 0x8000_0001);
}

/// @relation(SPH-TGT-012, scope=function, role=Verifies)
#[test]
fn a_word_outside_the_buffer_or_misaligned_gives_no_access() {
    let mut buffer = [7u32; 4];
    let mut dma = over(&mut buffer);
    assert!(!dma.write_word(16, 1));
    assert!(!dma.write_word(2, 1));
    assert!(!dma.write_word(usize::MAX, 1));
    assert_eq!(dma.read_word(13), None);
    assert_eq!(dma.read_word(16), None);
    assert_eq!(buffer, [7; 4]);
}

/// @relation(SPH-TGT-013, scope=function, role=Verifies)
#[test]
fn the_barrier_changes_no_byte_of_the_buffer() {
    let mut buffer = [3u32; 4];
    let mut dma = over(&mut buffer);
    dma.barrier();
    assert_eq!(buffer, [3; 4]);
}

/// @relation(SPH-TGT-012, scope=function, role=Verifies)
#[test]
fn a_split_gives_two_handles_over_disjoint_bytes() {
    let mut buffer = [0u32; 4];
    let dma = over(&mut buffer);
    let base = dma.base;
    let (mut first, mut second) = dma.split_at(4).ok().expect("a split at a word");
    assert_eq!((first.len(), second.len()), (4, 12));
    assert_eq!(second.base, base.wrapping_add(4));
    assert!(first.write_word(0, 1));
    assert!(!first.write_word(4, 2), "the first part ends at the split");
    assert!(second.write_word(0, 3));
    assert_eq!(buffer[0], 1);
    assert_eq!(buffer[1], 3);
}

/// @relation(SPH-TGT-012, scope=function, role=Verifies)
#[test]
fn a_split_past_the_end_or_off_a_word_gives_the_buffer_back() {
    let mut buffer = [0u32; 4];
    let dma = over(&mut buffer);
    let dma = dma.split_at(17).err().expect("past the end");
    let dma = dma.split_at(2).err().expect("not a word");
    assert_eq!(dma.len(), 16);
    assert!(dma.split_at(16).is_ok(), "an empty second part");
}

/// @relation(SPH-PORT-044, SPH-BLD-018, scope=function, role=Verifies)
#[test]
fn the_handle_gives_the_index_the_address_and_the_size_of_the_start_code() {
    let dma = DmaBuffer::from_start_code(0x2400_0000, 0x800, 3);
    assert_eq!(dma.index(), 3, "a client names the buffer by its index");
    assert_eq!(dma.address(), 0x2400_0000, "the address for the bus master");
    assert_eq!(dma.len(), 0x800);
    assert!(!dma.is_empty());
    assert!(DmaBuffer::from_start_code(0x2400_0000, 0, 0).is_empty());
}

/// @relation(SPH-PORT-041, SPH-TGT-012, scope=function, role=Verifies)
#[test]
fn the_bytes_are_the_bytes_of_the_buffer() {
    let mut buffer = [0u32; 4];
    let mut dma = over(&mut buffer);
    let bytes = dma.bytes();
    assert_eq!(bytes.len(), 16);
    bytes[4..8].copy_from_slice(&0x0403_0201u32.to_ne_bytes());
    assert_eq!(dma.read_word(4), Some(0x0403_0201));
    assert_eq!(buffer[1], 0x0403_0201);
}

/// Writes `value` to the first byte of a shared memory, through the interface that a library of
/// shared buffers takes, and gives its index.
fn fill_first<M: hs_sophron_task::SharedMemory>(memory: &mut M, value: u8) -> u8 {
    memory.bytes()[0] = value;
    memory.index()
}

/// @relation(SPH-BLD-018, SPH-PORT-041, scope=function, role=Verifies)
#[test]
fn a_dma_buffer_is_a_shared_memory_with_its_index_and_bytes() {
    let mut buffer = [0u32; 4];
    let mut dma = over(&mut buffer);
    dma.index = 5;
    assert_eq!(fill_first(&mut dma, 0xA5), 5);
    assert_eq!(dma.bytes()[0], 0xA5);
}
