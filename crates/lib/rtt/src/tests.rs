// @relation(SPH-LIB-RTT-001, SPH-LIB-RTT-002, SPH-LIB-RTT-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;
use core::mem::{offset_of, size_of};

/// A small ring, so that each test reaches the end of the storage.
const SMALL: usize = 8;

fn bytes_of<const N: usize>(block: &ControlBlock<N>) -> Vec<u8> {
    block
        .storage
        .iter()
        .map(|byte| byte.load(Ordering::Relaxed))
        .collect()
}

/// Gives a block whose fields are started, for the ring tests. The block moves after `start`, so
/// the storage address in its descriptor is not used here.
fn started() -> ControlBlock<SMALL> {
    let block = ControlBlock::<SMALL>::new();
    block.start();
    block
}

fn write_offset<const N: usize>(block: &ControlBlock<N>) -> u32 {
    block.up.write.load(Ordering::Relaxed)
}

#[test]
fn the_control_block_has_the_layout_of_the_protocol() {
    let word = size_of::<usize>();
    assert_eq!(offset_of!(ControlBlock<SMALL>, max_up), 16);
    assert_eq!(offset_of!(ControlBlock<SMALL>, max_down), 20);
    assert_eq!(offset_of!(ControlBlock<SMALL>, up), 24);
    assert_eq!(offset_of!(Descriptor, storage), word);
    assert_eq!(offset_of!(Descriptor, size), 2 * word);
    assert_eq!(offset_of!(Descriptor, write), 2 * word + 4);
    assert_eq!(offset_of!(Descriptor, read), 2 * word + 8);
    assert_eq!(offset_of!(Descriptor, flags), 2 * word + 12);
}

#[test]
fn the_storage_follows_the_control_block() {
    let block = ControlBlock::<SMALL>::new();
    block.start();
    let base = core::ptr::from_ref(&block).addr();
    let storage = block.up.storage.load(Ordering::Relaxed).addr();
    assert_eq!(storage, base + offset_of!(ControlBlock<SMALL>, storage));
    assert!(offset_of!(ControlBlock<SMALL>, storage) + SMALL <= size_of::<ControlBlock<SMALL>>());
}

#[test]
fn a_started_block_holds_the_identifier_and_one_up_buffer() {
    let block = started();
    let id: Vec<u8> = block.id.iter().map(|b| b.load(Ordering::Relaxed)).collect();
    assert_eq!(id, ID);
    assert_eq!(block.max_up.load(Ordering::Relaxed), 1);
    assert_eq!(block.max_down.load(Ordering::Relaxed), 0);
    assert_eq!(block.up.size.load(Ordering::Relaxed), SMALL as u32);
    assert_eq!(block.up.flags.load(Ordering::Relaxed), FLAGS_NO_BLOCK_TRIM);
    assert_eq!(write_offset(&block), 0);
}

#[test]
fn a_block_that_is_not_started_has_no_identifier() {
    let block = ControlBlock::<SMALL>::new();
    assert!(block.id.iter().all(|b| b.load(Ordering::Relaxed) == 0));
}

#[test]
fn a_write_puts_the_bytes_after_the_write_offset() {
    let block = started();
    let written = block.writer().write(b"abc").unwrap();
    assert_eq!(written, 3);
    assert_eq!(write_offset(&block), 3);
    assert_eq!(&bytes_of(&block)[..3], b"abc");
}

#[test]
fn a_write_wraps_at_the_end_of_the_storage() {
    let block = started();
    block.up.write.store(6, Ordering::Relaxed);
    block.up.read.store(5, Ordering::Relaxed);
    let written = block.writer().write(b"wxyz").unwrap();
    assert_eq!(written, 4);
    assert_eq!(write_offset(&block), 2);
    assert_eq!(bytes_of(&block), b"yz\0\0\0\0wx");
}

#[test]
fn a_full_ring_drops_the_bytes_and_reports_them_written() {
    let block = started();
    let written = block.writer().write(b"0123456789").unwrap();
    assert_eq!(written, 10);
    assert_eq!(write_offset(&block), SMALL as u32 - 1);
    assert_eq!(bytes_of(&block), b"0123456\0");
    assert_eq!(block.writer().write(b"more").unwrap(), 4);
    assert_eq!(write_offset(&block), SMALL as u32 - 1);
}

#[test]
fn a_reader_that_advances_frees_space_for_more_bytes() {
    let block = started();
    block.writer().write(b"0123456").unwrap();
    block.up.read.store(3, Ordering::Relaxed);
    block.writer().write(b"abcdef").unwrap();
    assert_eq!(write_offset(&block), 2);
    assert_eq!(bytes_of(&block), b"bc23456a");
}

#[test]
fn a_read_offset_outside_the_ring_drops_each_byte() {
    let block = started();
    block.up.read.store(SMALL as u32, Ordering::Relaxed);
    assert_eq!(block.writer().write(b"abc").unwrap(), 3);
    assert_eq!(write_offset(&block), 0);
    assert!(bytes_of(&block).iter().all(|byte| *byte == 0));
}

#[test]
fn an_empty_write_changes_nothing() {
    let block = started();
    assert_eq!(block.writer().write(b"").unwrap(), 0);
    assert_eq!(write_offset(&block), 0);
}

#[test]
fn the_task_block_has_one_writer() {
    let mut first = take().expect("the first take gives the writer");
    assert!(take().is_none());
    first.write_all(b"one writer\n").unwrap();
    let id: Vec<u8> = _SEGGER_RTT
        .id
        .iter()
        .map(|b| b.load(Ordering::Relaxed))
        .collect();
    assert_eq!(id, ID);
    assert_eq!(&bytes_of(&_SEGGER_RTT)[..11], b"one writer\n");
}
