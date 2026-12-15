// @relation(SPH-LIB-BLK-003, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the split-phase block device interface.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_block_device::{A4, Aligned, BlockDevice, Blocking, Progress, SplitDevice};

/// A device of four blocks in memory.
struct Memory {
    blocks: [[u8; 16]; 4],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct OutOfRange;

impl BlockDevice<16> for Memory {
    type Error = OutOfRange;
    type Align = A4;

    fn read(&mut self, address: u32, data: &mut [Aligned<A4, [u8; 16]>]) -> Result<(), OutOfRange> {
        for (index, block) in data.iter_mut().enumerate() {
            let at = usize::try_from(address).map_err(|_| OutOfRange)? + index;
            **block = *self.blocks.get(at).ok_or(OutOfRange)?;
        }
        Ok(())
    }

    fn write(&mut self, address: u32, data: &[Aligned<A4, [u8; 16]>]) -> Result<(), OutOfRange> {
        for (index, block) in data.iter().enumerate() {
            let at = usize::try_from(address).map_err(|_| OutOfRange)? + index;
            *self.blocks.get_mut(at).ok_or(OutOfRange)? = **block;
        }
        Ok(())
    }

    fn size(&mut self) -> Result<u64, OutOfRange> {
        Ok(64)
    }
}

/// @relation(SPH-LIB-BLK-003, scope=function, role=Verifies)
#[test]
fn a_blocking_device_is_a_split_device_whose_operation_ends_at_its_start() {
    let mut device = Blocking::new(Memory {
        blocks: [[0; 16]; 4],
    });
    assert_eq!(device.progress(), Progress::Idle);
    device.start_write(2, &Aligned([7; 16])).expect("start");
    assert_eq!(device.progress(), Progress::Done(Ok(())));
    assert_eq!(
        device.progress(),
        Progress::Idle,
        "the end is reported one time"
    );
    device.start_read(2).expect("start");
    assert_eq!(device.progress(), Progress::Done(Ok(())));
    let mut block = Aligned([0; 16]);
    device.take_read(&mut block);
    assert_eq!(*block, [7; 16]);
}

/// @relation(SPH-LIB-BLK-003, scope=function, role=Verifies)
#[test]
fn a_failed_operation_reports_its_error_and_a_second_start_is_refused() {
    let mut device = Blocking::new(Memory {
        blocks: [[0; 16]; 4],
    });
    device.start_read(9).expect("the start takes the request");
    assert_eq!(device.progress(), Progress::Done(Err(OutOfRange)));
    device.start_read(0).expect("start");
    assert!(device.start_read(1).is_err(), "one operation at a time");
    assert_eq!(device.progress(), Progress::Done(Ok(())));
    device.start_size().expect("start");
    assert_eq!(device.progress(), Progress::Done(Ok(())));
    assert_eq!(device.take_size(), 64);
}

/// A wrapped device whose block 2 holds the pattern 7, and a caller block that holds the pattern
/// 0xAA, so that a take that gives no block shows.
fn written() -> (Blocking<Memory, 16>, Aligned<A4, [u8; 16]>) {
    let mut blocks = [[0; 16]; 4];
    blocks[2] = [7; 16];
    (Blocking::new(Memory { blocks }), Aligned([0xAA; 16]))
}

/// Starts the read of `address` and gives its end.
fn read(device: &mut Blocking<Memory, 16>, address: u32) -> Progress<OutOfRange> {
    device.start_read(address).expect("start");
    device.progress()
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_before_any_operation_gives_zeros() {
    let (mut device, mut block) = written();
    device.take_read(&mut block);
    assert_eq!(*block, [0; 16]);
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_failed_read_gives_zeros() {
    let (mut device, mut block) = written();
    assert_eq!(read(&mut device, 2), Progress::Done(Ok(())));
    assert_eq!(read(&mut device, 9), Progress::Done(Err(OutOfRange)));
    device.take_read(&mut block);
    assert_eq!(*block, [0; 16], "not the block of the read before");
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_write_gives_zeros() {
    let (mut device, mut block) = written();
    assert_eq!(read(&mut device, 2), Progress::Done(Ok(())));
    device.start_write(1, &Aligned([3; 16])).expect("start");
    assert_eq!(device.progress(), Progress::Done(Ok(())));
    device.take_read(&mut block);
    assert_eq!(*block, [0; 16]);
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_size_question_gives_zeros() {
    let (mut device, mut block) = written();
    assert_eq!(read(&mut device, 2), Progress::Done(Ok(())));
    device.start_size().expect("start");
    assert_eq!(device.progress(), Progress::Done(Ok(())));
    device.take_read(&mut block);
    assert_eq!(*block, [0; 16]);
}

/// @relation(SPH-LIB-BLK-005, scope=function, role=Verifies)
#[test]
fn take_after_a_read_that_succeeded_gives_the_block() {
    let (mut device, mut block) = written();
    assert_eq!(read(&mut device, 2), Progress::Done(Ok(())));
    device.take_read(&mut block);
    assert_eq!(*block, [7; 16]);
}
