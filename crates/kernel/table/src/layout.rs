// @relation(SPH-BLD-007, SPH-MC-006, SPH-STK-052, SPH-BLD-049, SPH-BLD-052, SPH-PORT-100, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The records of the image table.

use hs_sophron_task::{TASK_MASK_BYTES, TaskMask};

/// The magic number at the start of the table: `SPH1` in ASCII, little-endian.
pub const MAGIC: u32 = 0x3148_5053;
/// The layout version. It stays 1 until the first release candidate; a change of the layout after
/// that takes the next version.
pub const VERSION: u16 = 1;
/// The largest restart window in the 24-bit field of the task record, in seconds.
pub const MAX_RESTART_WINDOW_S: u32 = 0x00FF_FFFF;
/// The size of a `u32` field in bytes.
const WORD: usize = 4;

/// The header length in bytes.
pub const HEADER_LEN: usize = INTERRUPT_CAPACITY_OFFSET + 1;
/// The offset of the magic number in the header.
pub const MAGIC_OFFSET: usize = 0;
/// The offset of the layout version, a `u16`, in the header.
pub const VERSION_OFFSET: usize = MAGIC_OFFSET + WORD;
/// The offset of the task count in the header.
pub const TASK_COUNT_OFFSET: usize = VERSION_OFFSET + 2;
/// The offset of the interrupt count in the header.
pub const IRQ_COUNT_OFFSET: usize = TASK_COUNT_OFFSET + 1;
/// The offset of the region count in the header.
pub const REGION_COUNT_OFFSET: usize = IRQ_COUNT_OFFSET + 1;
/// The offset of the region limit in the header.
pub const REGION_LIMIT_OFFSET: usize = REGION_COUNT_OFFSET + 1;
/// The offset of the MPU flags in the header.
pub const MPU_FLAGS_OFFSET: usize = REGION_LIMIT_OFFSET + 1;
/// The offset of the task index of the supervisor in the header.
pub const SUPERVISOR_OFFSET: usize = MPU_FLAGS_OFFSET + 1;
/// The offset of the fault notification bits, a `u32`, in the header.
pub const FAULT_BITS_OFFSET: usize = SUPERVISOR_OFFSET + 1;
/// The offset of the flags byte in the header. The flags word holds the flags, the core index, the
/// task capacity and the interrupt capacity, one byte each.
pub const FLAGS_OFFSET: usize = FAULT_BITS_OFFSET + WORD;
/// The offset of the core index in the header: the core that runs the kernel of this table part,
/// 0 for the first core (SPH-MC-006).
pub const CORE_OFFSET: usize = FLAGS_OFFSET + 1;
/// The offset of the task capacity in the header (SPH-KRN-088).
pub const TASK_CAPACITY_OFFSET: usize = CORE_OFFSET + 1;
/// The offset of the interrupt capacity in the header (SPH-KRN-088).
pub const INTERRUPT_CAPACITY_OFFSET: usize = TASK_CAPACITY_OFFSET + 1;
/// Header flag: the build tool built the image in a debug profile (SPH-BLD-023, SPH-KRN-082).
pub const FLAG_DEBUG_IMAGE: u8 = 1;
/// The bits of the flags word that hold a defined flag or a byte after the flags: the core index
/// and the two capacities. Each other bit is reserved and zero.
pub const FLAGS_WORD_KNOWN: u32 = u32::from_le_bytes([FLAG_DEBUG_IMAGE, u8::MAX, u8::MAX, u8::MAX]);

/// The offset of the name in a task record.
pub const NAME_OFFSET: usize = 0;
/// The offset of the band in a task record.
pub const BAND_OFFSET: usize = NAME_OFFSET + NAME_LEN;
/// The offset of the priority in a task record.
pub const PRIORITY_OFFSET: usize = BAND_OFFSET + 1;
/// The offset of the index of the first region record of the task in a task record.
pub const FIRST_REGION_OFFSET: usize = PRIORITY_OFFSET + 1;
/// The offset of the number of region records of the task in a task record.
pub const TASK_REGION_COUNT_OFFSET: usize = FIRST_REGION_OFFSET + 1;
/// The offset of the restart word in a task record: N in its low byte, and T in seconds in its
/// three high bytes (SPH-SUP-003).
pub const RESTART_OFFSET: usize = TASK_REGION_COUNT_OFFSET + 1;
/// The offset of the budget in a task record.
pub const BUDGET_OFFSET: usize = RESTART_OFFSET + WORD;
/// The offset of the stack size in a task record.
pub const STACK_OFFSET: usize = BUDGET_OFFSET + WORD;
/// The offset of the send mask in a task record. The send mask and the post mask each hold
/// [`TASK_MASK_BYTES`] bytes, the width of the task capacity (SPH-BLD-054).
pub const SEND_MASK_OFFSET: usize = STACK_OFFSET + WORD;
/// The offset of the post mask in a task record.
pub const POST_MASK_OFFSET: usize = SEND_MASK_OFFSET + TASK_MASK_BYTES;
/// The offset of the period in a task record.
pub const PERIOD_OFFSET: usize = POST_MASK_OFFSET + TASK_MASK_BYTES;
/// The offset of the period budget in a task record.
pub const PERIOD_BUDGET_OFFSET: usize = PERIOD_OFFSET + WORD;
/// The offset of the grants byte in a task record. The three bytes after it are zero.
pub const GRANTS_OFFSET: usize = PERIOD_BUDGET_OFFSET + WORD;
/// The task record length in bytes.
pub const TASK_LEN: usize = GRANTS_OFFSET + WORD;

/// The offset of the interrupt number in an interrupt record.
pub const IRQ_NUMBER_OFFSET: usize = 0;
/// The offset of the task index of the owner in an interrupt record.
pub const IRQ_OWNER_OFFSET: usize = IRQ_NUMBER_OFFSET + 1;
/// The offset of the notification bits in an interrupt record. The two bytes before it are zero.
pub const IRQ_BITS_OFFSET: usize = WORD;
/// The interrupt record length in bytes.
pub const IRQ_LEN: usize = IRQ_BITS_OFFSET + WORD;

/// The offset of the base address in a region record.
pub const REGION_BASE_OFFSET: usize = 0;
/// The offset of the size in a region record.
pub const REGION_SIZE_OFFSET: usize = REGION_BASE_OFFSET + WORD;
/// The offset of the attributes in a region record.
pub const REGION_ATTRIBUTES_OFFSET: usize = REGION_SIZE_OFFSET + WORD;
/// The region record length in bytes.
pub const REGION_LEN: usize = REGION_ATTRIBUTES_OFFSET + WORD;

/// The offset of the start address in the kernel image record (SPH-BLD-049).
pub const KERNEL_START_OFFSET: usize = 0;
/// The offset of the length in the kernel image record.
pub const KERNEL_LENGTH_OFFSET: usize = KERNEL_START_OFFSET + WORD;
/// The offset of the CRC-32C in the kernel image record.
pub const KERNEL_CRC_OFFSET: usize = KERNEL_LENGTH_OFFSET + WORD;
/// The length of the kernel image record: start address `u32`, length `u32` and CRC-32C `u32`
/// (SPH-BLD-049).
pub const KERNEL_IMAGE_LEN: usize = KERNEL_CRC_OFFSET + WORD;
/// The offset of the length in a task image record.
pub const TASK_IMAGE_LENGTH_OFFSET: usize = 0;
/// The offset of the CRC-32C in a task image record.
pub const TASK_IMAGE_CRC_OFFSET: usize = TASK_IMAGE_LENGTH_OFFSET + WORD;
/// The length of a task image record: length `u32` and CRC-32C `u32` (SPH-BLD-049).
pub const TASK_IMAGE_LEN: usize = TASK_IMAGE_CRC_OFFSET + WORD;
/// The length of the CRC-32C of the table, the last field of the table (SPH-BLD-049).
pub const TABLE_CRC_LEN: usize = WORD;
/// Grant: the task may fault another task with the fault report (SPH-KRN-080).
pub const GRANT_FAULT_REPORT: u8 = 1;
/// Grant: the task may read the state of a task (SPH-KRN-081).
pub const GRANT_TASK_STATE: u8 = 1 << 1;
/// Grant: the task may run the next step of the self-test list of the target (SPH-SHIM-060). Only a
/// safety task holds it (SPH-KRN-086).
pub const GRANT_SELF_TEST: u8 = 1 << 2;
/// The length of a task name field in bytes.
pub const NAME_LEN: usize = 16;

/// Region attribute: readable.
pub const REGION_READ: u32 = 1;
/// Region attribute: writable.
pub const REGION_WRITE: u32 = 1 << 1;
/// Region attribute: executable.
pub const REGION_EXECUTE: u32 = 1 << 2;
/// Region attribute: device memory.
pub const REGION_DEVICE: u32 = 1 << 3;
/// Region attribute: memory shared with another bus initiator, for example a DMA buffer. It is not
/// cached, and the kernel copies no request or reply from or into it (SPH-BLD-018, SPH-SHIM-026).
pub const REGION_SHARED: u32 = 1 << 4;
/// Region attribute: the region holds a secret, which the safe-state operation sets to zero after
/// the controlled pins are inactive (SPH-PORT-100).
pub const REGION_SECRET: u32 = 1 << 5;

/// MPU flag: the default memory map is disabled for unprivileged code.
pub const MPU_BACKGROUND_DISABLED: u8 = 1;
/// MPU flag: the regions obey the PMSAv8 rules, a base and a size in multiples of 32 bytes. When the
/// flag is clear, the regions obey the PMSAv7 rules, a power-of-two size on its own alignment
/// (SPH-BLD-007).
pub const MPU_PMSAV8: u8 = 1 << 1;
/// MPU flag: the regions obey the NAPOT rules of the RISC-V physical memory protection unit, a
/// power-of-two size on its own alignment of at least 32 bytes. An Arm architecture layer refuses a
/// table with the flag (SPH-BLD-005, SPH-ARCH-RV32-005).
pub const MPU_NAPOT: u8 = 1 << 2;

/// The scope of a task. The order from the highest band is safety, QM, unclaimed (SPH-STK-052).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Band {
    /// A safety task.
    Safety,
    /// A quality-managed task.
    Qm,
    /// A task about whose code nothing is claimed.
    Unclaimed,
}

impl Band {
    /// Gives the byte of the band in the table. The byte is also the rank: a smaller byte is a
    /// higher band.
    pub fn to_byte(self) -> u8 {
        if self == Band::Safety {
            return 0;
        }
        if self == Band::Qm {
            return 1;
        }
        2
    }

    /// Gives the band of a byte, or `None` for an unknown byte.
    pub fn from_byte(byte: u8) -> Option<Band> {
        if byte == 0 {
            return Some(Band::Safety);
        }
        if byte == 1 {
            return Some(Band::Qm);
        }
        if byte == 2 {
            return Some(Band::Unclaimed);
        }
        None
    }

    /// Tells whether this band is above `other` (SPH-STK-052).
    pub fn is_above(self, other: Band) -> bool {
        self.to_byte() < other.to_byte()
    }
}

/// The table header.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TableHeader {
    /// The number of task records.
    pub task_count: u8,
    /// The number of interrupt records.
    pub irq_count: u8,
    /// The number of region records.
    pub region_count: u8,
    /// The number of MPU regions that the target has, or 0 for no MPU.
    pub region_limit: u8,
    /// The MPU flags.
    pub mpu_flags: u8,
    /// The task index of the supervisor.
    pub supervisor: u8,
    /// The notification bits that report a fault to the supervisor.
    pub fault_bits: u32,
    /// True when the build tool built the image in a debug profile (SPH-KRN-082).
    pub debug_image: bool,
    /// The index of the core that runs the kernel of this table part (SPH-MC-006).
    pub core: u8,
    /// The task capacity of the build that wrote the table (SPH-KRN-088).
    pub task_capacity: u8,
    /// The interrupt capacity of the build that wrote the table (SPH-KRN-088).
    pub interrupt_capacity: u8,
}

/// One task record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskEntry {
    /// The task name, padded with zero bytes.
    pub name: [u8; NAME_LEN],
    /// The band.
    pub band: Band,
    /// The priority. 0 is the highest.
    pub priority: u8,
    /// The index of the first region record of the task.
    pub first_region: u8,
    /// The number of region records of the task.
    pub region_count: u8,
    /// N of the restart policy: the most restarts in one window (SPH-SUP-003).
    pub restart_times: u8,
    /// T of the restart policy in seconds, 24 bits in the record. 0 is an unbounded window; the
    /// build tool refuses a finite window of 0 (SPH-SUP-004, SPH-BLD-002).
    pub restart_window_s: u32,
    /// The budget for one activation in microseconds.
    pub budget_us: u32,
    /// The stack size in bytes.
    pub stack_bytes: u32,
    /// Bit `n` set: the task may send to task `n`.
    pub send_mask: TaskMask,
    /// Bit `n` set: the task may post to task `n`.
    pub post_mask: TaskMask,
    /// The period in microseconds (SPH-KRN-052).
    pub period_us: u32,
    /// The processor time that the task may use in one period, in microseconds (SPH-KRN-052).
    pub period_budget_us: u32,
    /// The privileged calls of the task: [`GRANT_FAULT_REPORT`], [`GRANT_TASK_STATE`] and
    /// [`GRANT_SELF_TEST`].
    pub grants: u8,
}

/// One interrupt record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IrqEntry {
    /// The interrupt number.
    pub irq: u8,
    /// The task index of the owner.
    pub owner: u8,
    /// The notification bits to post to the owner.
    pub bits: u32,
}

/// One region record.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RegionEntry {
    /// The base address.
    pub base: u32,
    /// The size in bytes.
    pub size: u32,
    /// The attribute bits.
    pub attributes: u32,
}

/// The kernel image: the loadable content of the kernel executable from its lowest load address to
/// the start of the image table (SPH-BLD-049).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KernelImage {
    /// The lowest load address.
    pub start: u32,
    /// The length in bytes.
    pub length: u32,
    /// The CRC-32C of the bytes.
    pub crc: u32,
}

/// A task image: the loadable content of a task executable from the base of its code region
/// (SPH-BLD-049).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaskImage {
    /// The length in bytes.
    pub length: u32,
    /// The CRC-32C of the bytes.
    pub crc: u32,
}

/// Gives the offset of the kernel image record: the length of the header and of the task, interrupt
/// and region records.
///
/// The counts are `u8`, and a task record holds at most 76 bytes at the largest task capacity, so
/// the largest result is 20 + 255 × 96 = 24 500 bytes, and no operation wraps on any target word
/// size. The products use `wrapping_mul` because the F\* library of the
/// hax pin gives no model of `saturating_mul` (SPH-PROC-051).
pub fn records_len(task_count: u8, irq_count: u8, region_count: u8) -> usize {
    let tasks = usize::from(task_count).wrapping_mul(TASK_LEN);
    let irqs = usize::from(irq_count).wrapping_mul(IRQ_LEN);
    let regions = usize::from(region_count).wrapping_mul(REGION_LEN);
    HEADER_LEN
        .saturating_add(tasks)
        .saturating_add(irqs)
        .saturating_add(regions)
}

/// Gives the table length in bytes for the given counts: the records, the kernel image record, a
/// task image record for each task, and the CRC of the table (SPH-BLD-049).
///
/// The largest result is 24 500 + 12 + 255 × 8 + 4 = 26 556 bytes, below 2^16.
pub fn table_len(task_count: u8, irq_count: u8, region_count: u8) -> usize {
    let images = usize::from(task_count).wrapping_mul(TASK_IMAGE_LEN);
    records_len(task_count, irq_count, region_count)
        .saturating_add(KERNEL_IMAGE_LEN)
        .saturating_add(images)
        .saturating_add(TABLE_CRC_LEN)
}
