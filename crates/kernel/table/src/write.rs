// @relation(SPH-BLD-007, SPH-BLD-049, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Encodes an image table into a caller-supplied buffer, and seals it with the image CRCs.

use crate::crc::crc32c;
use crate::layout::{
    FLAG_DEBUG_IMAGE, IrqEntry, KernelImage, MAGIC, MAX_RESTART_WINDOW_S, NAME_LEN, RegionEntry,
    TableHeader, TaskEntry, TaskImage, VERSION, records_len, table_len,
};
use crate::read::{ParseError, Table};

/// The value of a reserved byte of a record.
const RESERVED: u8 = 0;
/// The flags byte of a table with no flag set.
const NO_FLAGS: u8 = 0;

/// A failure to encode a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EncodeError {
    /// A list is longer than 255 records.
    TooManyRecords,
    /// The buffer is shorter than the table.
    BufferTooShort,
    /// A restart window does not fit the 24 bits of its field.
    RestartWindowTooLarge,
}

/// Writes bytes at a moving position. A write past the end sets the overflow flag.
struct Writer<'buffer> {
    buffer: &'buffer mut [u8],
    position: usize,
    overflow: bool,
}

impl Writer<'_> {
    fn bytes(&mut self, data: &[u8]) {
        for byte in data {
            let Some(slot) = self.buffer.get_mut(self.position) else {
                self.overflow = true;
                return;
            };
            *slot = *byte;
            self.position = self.position.saturating_add(1);
        }
    }

    fn u16(&mut self, value: u16) {
        self.bytes(&value.to_le_bytes());
    }

    fn u32(&mut self, value: u32) {
        self.bytes(&value.to_le_bytes());
    }
}

fn count(len: usize) -> Option<u8> {
    let Ok(value) = u8::try_from(len) else {
        return None;
    };
    Some(value)
}

/// Encodes the table into `buffer`, and gives the number of bytes written.
///
/// The header counts come from the slice lengths; the count fields of `header` are ignored.
///
/// # Errors
///
/// Gives an error when a list has more than 255 records or the buffer is too short.
pub fn encode(
    header: &TableHeader,
    tasks: &[TaskEntry],
    irqs: &[IrqEntry],
    regions: &[RegionEntry],
    buffer: &mut [u8],
) -> Result<usize, EncodeError> {
    let (Some(task_count), Some(irq_count), Some(region_count)) =
        (count(tasks.len()), count(irqs.len()), count(regions.len()))
    else {
        return Err(EncodeError::TooManyRecords);
    };
    let len = table_len(task_count, irq_count, region_count);
    if buffer.len() < len {
        return Err(EncodeError::BufferTooShort);
    }
    for task in tasks {
        if task.restart_window_s > MAX_RESTART_WINDOW_S {
            return Err(EncodeError::RestartWindowTooLarge);
        }
    }
    let mut writer = Writer {
        buffer,
        position: 0,
        overflow: false,
    };
    write_header(&mut writer, header, [task_count, irq_count, region_count]);
    for task in tasks {
        write_task(&mut writer, task);
    }
    for irq in irqs {
        writer.bytes(&[irq.irq, irq.owner, RESERVED, RESERVED]);
        writer.u32(irq.bits);
    }
    for region in regions {
        writer.u32(region.base);
        writer.u32(region.size);
        writer.u32(region.attributes);
    }
    // The image part stays zero until the build seals the linked images (SPH-BLD-049).
    let images = len.saturating_sub(writer.position);
    for _ in 0..images {
        writer.bytes(&[0]);
    }
    if writer.overflow {
        return Err(EncodeError::BufferTooShort);
    }
    Ok(writer.position)
}

/// A failure to seal a table.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealError {
    /// The bytes are not a valid table.
    Parse(ParseError),
    /// The number of task images is not the task count of the table.
    TaskCount,
}

/// Writes the kernel image record, the image record of each task in table order, and then the
/// CRC-32C of the table over each byte before its CRC field (SPH-BLD-049).
///
/// # Errors
///
/// Gives an error when `table` does not parse, or when `tasks` does not hold one image for each
/// task.
pub fn seal(table: &mut [u8], kernel: &KernelImage, tasks: &[TaskImage]) -> Result<(), SealError> {
    let parsed = Table::parse(table);
    let Ok(parsed) = parsed else {
        return Err(SealError::Parse(
            parsed.err().unwrap_or(ParseError::TooShort),
        ));
    };
    let header = parsed.header();
    if tasks.len() != usize::from(header.task_count) {
        return Err(SealError::TaskCount);
    }
    let start = records_len(header.task_count, header.irq_count, header.region_count);
    let mut writer = Writer {
        buffer: table,
        position: start,
        overflow: false,
    };
    writer.u32(kernel.start);
    writer.u32(kernel.length);
    writer.u32(kernel.crc);
    for task in tasks {
        writer.u32(task.length);
        writer.u32(task.crc);
    }
    let end = writer.position;
    let covered = writer.buffer.get(..end).unwrap_or(&[]);
    let crc = crc32c(covered);
    writer.u32(crc);
    Ok(())
}

/// Writes the header with the record counts `[tasks, interrupts, regions]`.
fn write_header(writer: &mut Writer<'_>, header: &TableHeader, counts: [u8; 3]) {
    let [task_count, irq_count, region_count] = counts;
    writer.u32(MAGIC);
    writer.u16(VERSION);
    writer.bytes(&[
        task_count,
        irq_count,
        region_count,
        header.region_limit,
        header.mpu_flags,
        header.supervisor,
    ]);
    writer.u32(header.fault_bits);
    let flags = if header.debug_image {
        FLAG_DEBUG_IMAGE
    } else {
        NO_FLAGS
    };
    writer.bytes(&[
        flags,
        header.core,
        header.task_capacity,
        header.interrupt_capacity,
    ]);
}

fn write_task(writer: &mut Writer<'_>, task: &TaskEntry) {
    let name: &[u8; NAME_LEN] = &task.name;
    writer.bytes(name);
    let [window_0, window_1, window_2, _] = task.restart_window_s.to_le_bytes();
    writer.bytes(&[
        task.band.to_byte(),
        task.priority,
        task.first_region,
        task.region_count,
        task.restart_times,
        window_0,
        window_1,
        window_2,
    ]);
    writer.u32(task.budget_us);
    writer.u32(task.stack_bytes);
    writer.bytes(&task.send_mask.to_le_bytes());
    writer.bytes(&task.post_mask.to_le_bytes());
    writer.u32(task.period_us);
    writer.u32(task.period_budget_us);
    writer.bytes(&[task.grants, RESERVED, RESERVED, RESERVED]);
}
