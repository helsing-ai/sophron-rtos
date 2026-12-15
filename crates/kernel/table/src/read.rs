// @relation(SPH-KRN-003, SPH-BLD-007, SPH-PROC-051, SPH-BLD-049, SPH-BLD-052, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! A validated view of an image table.
//!
//! Offsets are sums with saturating arithmetic. A saturated offset is outside every slice, so the
//! bounded read at that offset gives `None`. A record index is a `u8`, so the product of an index
//! and a record length is at most 255 × 52 and does not wrap on any target word size. The products
//! use `wrapping_mul` because the F\* library of the hax pin gives no model of `saturating_mul`
//! (SPH-PROC-051).

use crate::layout::{
    BAND_OFFSET, BUDGET_OFFSET, Band, CORE_OFFSET, FAULT_BITS_OFFSET, FIRST_REGION_OFFSET,
    FLAG_DEBUG_IMAGE, FLAGS_OFFSET, FLAGS_WORD_KNOWN, GRANT_FAULT_REPORT, GRANT_SELF_TEST,
    GRANT_TASK_STATE, GRANTS_OFFSET, HEADER_LEN, INTERRUPT_CAPACITY_OFFSET, IRQ_BITS_OFFSET,
    IRQ_COUNT_OFFSET, IRQ_LEN, IRQ_NUMBER_OFFSET, IRQ_OWNER_OFFSET, IrqEntry, KERNEL_CRC_OFFSET,
    KERNEL_IMAGE_LEN, KERNEL_LENGTH_OFFSET, KERNEL_START_OFFSET, KernelImage, MAGIC, MAGIC_OFFSET,
    MPU_FLAGS_OFFSET, NAME_LEN, NAME_OFFSET, PERIOD_BUDGET_OFFSET, PERIOD_OFFSET, POST_MASK_OFFSET,
    PRIORITY_OFFSET, REGION_ATTRIBUTES_OFFSET, REGION_BASE_OFFSET, REGION_COUNT_OFFSET, REGION_LEN,
    REGION_LIMIT_OFFSET, REGION_SIZE_OFFSET, RESTART_OFFSET, RegionEntry, SEND_MASK_OFFSET,
    STACK_OFFSET, SUPERVISOR_OFFSET, TABLE_CRC_LEN, TASK_CAPACITY_OFFSET, TASK_COUNT_OFFSET,
    TASK_IMAGE_CRC_OFFSET, TASK_IMAGE_LEN, TASK_IMAGE_LENGTH_OFFSET, TASK_LEN,
    TASK_REGION_COUNT_OFFSET, TableHeader, TaskEntry, TaskImage, VERSION, VERSION_OFFSET,
    records_len, table_len,
};
use hs_sophron_task::{TASK_MASK_BYTES, TaskMask};

/// A structural defect of the table bytes.
#[cfg_attr(kani, derive(kani::Arbitrary))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// The bytes are shorter than the header or than the counts need.
    TooShort,
    /// The bytes are longer than the counts need.
    TooLong,
    /// The magic number is wrong.
    BadMagic,
    /// The layout version is not [`VERSION`].
    BadVersion,
    /// A task record has an unknown band byte.
    BadBand,
    /// A task names regions outside the region records.
    BadRegionRange,
    /// A task record holds an unknown grant, or a reserved byte of its grants word is not zero.
    BadGrant,
    /// The header holds an unknown flag, or a reserved byte of its flags word is not zero.
    BadFlags,
}

/// A table whose length, magic, version and records are valid.
#[derive(Clone, Copy, Debug)]
pub struct Table<'bytes> {
    bytes: &'bytes [u8],
    header: TableHeader,
}

impl<'bytes> Table<'bytes> {
    /// Parses and validates the table structure.
    ///
    /// # Errors
    ///
    /// Gives the first structural defect found.
    pub fn parse(bytes: &'bytes [u8]) -> Result<Table<'bytes>, ParseError> {
        parse_table(bytes)
    }

    /// Gives the header.
    pub fn header(&self) -> TableHeader {
        self.header
    }

    /// Gives task record `index`, or `None` when the index is not below the task count.
    pub fn task(&self, index: u8) -> Option<TaskEntry> {
        task_at(self, index)
    }

    /// Gives interrupt record `index`, or `None` when the index is not below the count.
    pub fn irq(&self, index: u8) -> Option<IrqEntry> {
        irq_at(self, index)
    }

    /// Gives region record `index`, or `None` when the index is not below the count.
    pub fn region(&self, index: u8) -> Option<RegionEntry> {
        region_at(self, index)
    }

    /// Gives the kernel image record (SPH-BLD-049).
    pub fn kernel_image(&self) -> Option<KernelImage> {
        let header = self.header;
        let offset = records_len(header.task_count, header.irq_count, header.region_count);
        let fields = Fields {
            bytes: self.bytes,
            base: offset,
        };
        let (Some(start), Some(length), Some(crc)) = (
            fields.word(KERNEL_START_OFFSET),
            fields.word(KERNEL_LENGTH_OFFSET),
            fields.word(KERNEL_CRC_OFFSET),
        ) else {
            return None;
        };
        Some(KernelImage { start, length, crc })
    }

    /// Gives the image record of task `index`, or `None` when the index is not below the task count
    /// (SPH-BLD-049).
    pub fn task_image(&self, index: u8) -> Option<TaskImage> {
        let header = self.header;
        if index >= header.task_count {
            return None;
        }
        let offset = records_len(header.task_count, header.irq_count, header.region_count)
            .saturating_add(KERNEL_IMAGE_LEN)
            .saturating_add(usize::from(index).wrapping_mul(TASK_IMAGE_LEN));
        let fields = Fields {
            bytes: self.bytes,
            base: offset,
        };
        let (Some(length), Some(crc)) = (
            fields.word(TASK_IMAGE_LENGTH_OFFSET),
            fields.word(TASK_IMAGE_CRC_OFFSET),
        ) else {
            return None;
        };
        Some(TaskImage { length, crc })
    }

    /// Gives the bytes that the CRC of the table covers: each byte before the CRC field
    /// (SPH-BLD-049).
    pub fn crc_covered(&self) -> &'bytes [u8] {
        let end = self.bytes.len().saturating_sub(TABLE_CRC_LEN);
        self.bytes.get(..end).unwrap_or(&[])
    }

    /// Gives the CRC of the table, the last field of the table (SPH-BLD-049).
    pub fn crc(&self) -> Option<u32> {
        read_u32(self.bytes, self.bytes.len().saturating_sub(TABLE_CRC_LEN))
    }

    /// Tells whether the grants word of task record `index` holds only known grants.
    fn grants_valid(&self, index: u8) -> bool {
        let offset = HEADER_LEN
            .saturating_add(usize::from(index).wrapping_mul(TASK_LEN))
            .saturating_add(GRANTS_OFFSET);
        let known = u32::from(GRANT_FAULT_REPORT | GRANT_TASK_STATE | GRANT_SELF_TEST);
        let Some(word) = read_u32(self.bytes, offset) else {
            return false;
        };
        word & !known == 0
    }
}

/// Gives task record `index` of `table` for [`Table::task`]. The record accessors are outside the
/// impl block, because hax reads no contract of a method of an impl block with a lifetime
/// parameter (SPH-PROC-051).
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::implies(
    index >= table.header.task_count,
    !found(result),
)))]
fn task_at(table: &Table<'_>, index: u8) -> Option<TaskEntry> {
    if index >= table.header.task_count {
        return None;
    }
    let offset = HEADER_LEN.saturating_add(usize::from(index).wrapping_mul(TASK_LEN));
    read_task(table.bytes, offset)
}

/// Gives interrupt record `index` of `table` for [`Table::irq`].
#[cfg_attr(hax, hax_lib::ensures(|result| record_agrees(
    table,
    found(result),
    index,
    table.header.irq_count,
)))]
// The offset is a sum of products of the record lengths; the default solver limit of the module
// does not close it.
#[cfg_attr(hax, hax_lib::fstar::options("--z3rlimit 60"))]
fn irq_at(table: &Table<'_>, index: u8) -> Option<IrqEntry> {
    if index >= table.header.irq_count {
        return None;
    }
    let offset = records_len(table.header.task_count, 0, 0)
        .saturating_add(usize::from(index).wrapping_mul(IRQ_LEN));
    read_irq(table.bytes, offset)
}

/// Gives region record `index` of `table` for [`Table::region`].
#[cfg_attr(hax, hax_lib::ensures(|result| record_agrees(
    table,
    found(result),
    index,
    table.header.region_count,
)))]
// The offset is a sum of products of the record lengths; the default solver limit of the module
// does not close it.
#[cfg_attr(hax, hax_lib::fstar::options("--z3rlimit 60"))]
fn region_at(table: &Table<'_>, index: u8) -> Option<RegionEntry> {
    if index >= table.header.region_count {
        return None;
    }
    let offset = records_len(table.header.task_count, table.header.irq_count, 0)
        .saturating_add(usize::from(index).wrapping_mul(REGION_LEN));
    read_region(table.bytes, offset)
}

/// Parses and validates the table structure for [`Table::parse`].
///
/// The function is outside the impl block, because hax reads no contract of a method of an impl
/// block with a lifetime parameter (SPH-PROC-051).
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::Prop::from(parse_obeys_the_layout(bytes, result))
    & hax_lib::forall(|index: u8| parsed_task_is_valid(result, index))
    & hax_lib::forall(|index: u8| parsed_accessors_agree(result, index))))]
#[cfg_attr(hax, hax_lib::fstar::options("--z3rlimit 100 --split_queries always"))]
fn parse_table(bytes: &[u8]) -> Result<Table<'_>, ParseError> {
    let Some(header) = read_header(bytes) else {
        return Err(ParseError::TooShort);
    };
    let magic_ok = read_u32(bytes, MAGIC_OFFSET) == Some(MAGIC);
    if !magic_ok {
        return Err(ParseError::BadMagic);
    }
    let version_ok = read_u16(bytes, VERSION_OFFSET) == Some(VERSION);
    if !version_ok {
        return Err(ParseError::BadVersion);
    }
    let known = FLAGS_WORD_KNOWN;
    let flags_ok = read_u32(bytes, FLAGS_OFFSET).unwrap_or(0) & !known == 0;
    if !flags_ok {
        return Err(ParseError::BadFlags);
    }
    let expected = table_len(header.task_count, header.irq_count, header.region_count);
    if bytes.len() < expected {
        return Err(ParseError::TooShort);
    }
    if bytes.len() > expected {
        return Err(ParseError::TooLong);
    }
    let table = Table { bytes, header };
    let Some(defect) = find_task_defect(&table) else {
        return Ok(table);
    };
    Err(defect)
}

/// Tells whether no defect is found.
///
/// A match, not `Option::is_none`, because the F\* library of the hax pin states `is_none` only in
/// one direction, and the proof of [`Table::parse`] needs both (SPH-PROC-051).
fn is_clear(defect: Option<ParseError>) -> bool {
    let None = defect else {
        return false;
    };
    true
}

/// Tells whether a record is found, for the same reason as [`is_clear`] (SPH-PROC-051).
#[cfg(hax)]
fn found<T>(record: Option<T>) -> bool {
    let Some(_) = record else {
        return false;
    };
    true
}

/// Gives the first defect of the task records of `table`, or `None`.
///
/// The function is outside the impl block, and the loop keeps the first defect and does not return
/// early: hax reads no contract of a method here, and gives a loop with an early return no loop
/// invariant. The F\* proof of [`Table::parse`] needs both (SPH-PROC-051).
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::implies(
    is_clear(result),
    hax_lib::forall(|index: u8| hax_lib::implies(
        index < table.header.task_count,
        task_is_valid(table, index),
    )),
)))]
#[cfg_attr(hax, hax_lib::fstar::options("--z3rlimit 100 --split_queries always"))]
fn find_task_defect(table: &Table<'_>) -> Option<ParseError> {
    let mut defect = None;
    for index in 0..table.header.task_count {
        #[cfg(hax)]
        hax_lib::loop_invariant!(|index: u8| hax_lib::implies(
            is_clear(defect),
            hax_lib::forall(|task: u8| hax_lib::implies(task < index, task_is_valid(table, task),)),
        ));
        if is_clear(defect) {
            defect = task_defect(table, index);
        }
        // The step of the invariant: a task below index + 1 is below index or is index.
        #[cfg(hax)]
        hax_lib::assert_prop!(hax_lib::forall(|task: u8| hax_lib::implies(
            task <= index,
            task < index || task == index,
        )));
    }
    defect
}

/// Gives the defect of task record `index` of `table`, or `None`.
#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::implies(
    is_clear(result),
    task_is_valid(table, index),
)))]
fn task_defect(table: &Table<'_>, index: u8) -> Option<ParseError> {
    let Some(task) = table.task(index) else {
        return Some(ParseError::BadBand);
    };
    let end = u16::from(task.first_region).saturating_add(u16::from(task.region_count));
    if end > u16::from(table.header.region_count) {
        return Some(ParseError::BadRegionRange);
    }
    if !table.grants_valid(index) {
        return Some(ParseError::BadGrant);
    }
    None
}

/// Tells whether `length` bytes from `offset` are inside `bytes` (SPH-PROC-051).
#[cfg(hax)]
fn fits(bytes: &[u8], offset: usize, length: usize) -> bool {
    offset <= bytes.len() && bytes.len().wrapping_sub(offset) >= length
}

/// Tells whether the length of the table bytes is the length that its counts need
/// (SPH-PROC-051).
#[cfg(hax)]
fn has_its_length(table: &Table<'_>) -> bool {
    let header = table.header;
    table.bytes.len() == table_len(header.task_count, header.irq_count, header.region_count)
}

/// Tells whether an accessor obeys its rule (SPH-PROC-051): no record at an index not below the
/// count, and for a table with the length that its counts need, a record at each index below it.
#[cfg(hax)]
fn record_agrees(table: &Table<'_>, found: bool, index: u8, count: u8) -> bool {
    if index >= count {
        return !found;
    }
    !has_its_length(table) || found
}

/// Tells whether task record `index` of `table` obeys the layout (SPH-PROC-051): the record reads
/// with a known band, its regions are inside the region records, and its grants word holds only
/// known grants.
#[cfg(hax)]
fn task_is_valid(table: &Table<'_>, index: u8) -> bool {
    let Some(task) = table.task(index) else {
        return false;
    };
    let end = u16::from(task.first_region).saturating_add(u16::from(task.region_count));
    end <= u16::from(table.header.region_count) && table.grants_valid(index)
}

/// Tells whether each record accessor of `table` gives a record exactly for an index below its
/// count (SPH-PROC-051).
#[cfg(hax)]
fn accessors_agree(table: &Table<'_>, index: u8) -> bool {
    let header = table.header;
    found(table.task(index)) == (index < header.task_count)
        && found(table.irq(index)) == (index < header.irq_count)
        && found(table.region(index)) == (index < header.region_count)
}

/// Tells whether the flags word of the header holds only known flags (SPH-PROC-051).
#[cfg(hax)]
fn flags_valid(bytes: &[u8]) -> bool {
    let known = FLAGS_WORD_KNOWN;
    read_u32(bytes, FLAGS_OFFSET).unwrap_or(0) & !known == 0
}

/// Tells whether a parse result is a table of the given bytes, with the length that its counts
/// need and known flags (SPH-PROC-051). An error satisfies it.
#[cfg(hax)]
fn parse_obeys_the_layout(bytes: &[u8], result: Result<Table<'_>, ParseError>) -> bool {
    let Ok(table) = result else {
        return true;
    };
    table.bytes == bytes && has_its_length(&table) && flags_valid(bytes)
}

/// Tells whether task record `index` of a parse result obeys the layout (SPH-PROC-051). An error,
/// and an index not below the task count, satisfy it.
#[cfg(hax)]
fn parsed_task_is_valid(result: Result<Table<'_>, ParseError>, index: u8) -> bool {
    let Ok(table) = result else {
        return true;
    };
    index >= table.header.task_count || task_is_valid(&table, index)
}

/// Tells whether each record accessor of a parse result gives a record exactly for an index below
/// its count (SPH-PROC-051). An error satisfies it.
#[cfg(hax)]
fn parsed_accessors_agree(result: Result<Table<'_>, ParseError>, index: u8) -> bool {
    let Ok(table) = result else {
        return true;
    };
    accessors_agree(&table, index)
}

#[cfg_attr(hax, hax_lib::ensures(|result| found(result) == (offset < bytes.len())))]
fn read_u8(bytes: &[u8], offset: usize) -> Option<u8> {
    // A let-else, not `Option::copied`, because the F* library of the hax pin gives no model of
    // `copied` (SPH-PROC-051).
    let Some(byte) = bytes.get(offset) else {
        return None;
    };
    Some(*byte)
}

#[cfg_attr(hax, hax_lib::ensures(|result| found(result) == fits(bytes, offset, N)))]
fn read_array<const N: usize>(bytes: &[u8], offset: usize) -> Option<[u8; N]> {
    let end = offset.saturating_add(N);
    let Some(slice) = bytes.get(offset..end) else {
        return None;
    };
    let Ok(array) = <[u8; N]>::try_from(slice) else {
        return None;
    };
    Some(array)
}

#[cfg_attr(hax, hax_lib::ensures(|result| found(result) == fits(bytes, offset, 2)))]
fn read_u16(bytes: &[u8], offset: usize) -> Option<u16> {
    let Some(array) = read_array::<2>(bytes, offset) else {
        return None;
    };
    Some(u16::from_le_bytes(array))
}

#[cfg_attr(hax, hax_lib::ensures(|result| found(result) == fits(bytes, offset, 4)))]
fn read_u32(bytes: &[u8], offset: usize) -> Option<u32> {
    let Some(array) = read_array::<4>(bytes, offset) else {
        return None;
    };
    Some(u32::from_le_bytes(array))
}

/// Reads the fixed-size fields of a record: eight bytes and four words at the given offsets.
struct Fields<'bytes> {
    bytes: &'bytes [u8],
    base: usize,
}

impl Fields<'_> {
    fn byte(&self, relative: usize) -> Option<u8> {
        read_u8(self.bytes, self.base.saturating_add(relative))
    }

    fn word(&self, relative: usize) -> Option<u32> {
        read_u32(self.bytes, self.base.saturating_add(relative))
    }

    fn mask(&self, relative: usize) -> Option<TaskMask> {
        let Some(array) =
            read_array::<TASK_MASK_BYTES>(self.bytes, self.base.saturating_add(relative))
        else {
            return None;
        };
        Some(TaskMask::from_le_bytes(array))
    }
}

fn read_header(bytes: &[u8]) -> Option<TableHeader> {
    let fields = Fields { bytes, base: 0 };
    let (Some(fault_bits), Some(flags), Some(core), Some(task_capacity), Some(interrupt_capacity)) = (
        fields.word(FAULT_BITS_OFFSET),
        fields.byte(FLAGS_OFFSET),
        fields.byte(CORE_OFFSET),
        fields.byte(TASK_CAPACITY_OFFSET),
        fields.byte(INTERRUPT_CAPACITY_OFFSET),
    ) else {
        return None;
    };
    let task_count = fields.byte(TASK_COUNT_OFFSET);
    let irq_count = fields.byte(IRQ_COUNT_OFFSET);
    let region_count = fields.byte(REGION_COUNT_OFFSET);
    let region_limit = fields.byte(REGION_LIMIT_OFFSET);
    let mpu_flags = fields.byte(MPU_FLAGS_OFFSET);
    let supervisor = fields.byte(SUPERVISOR_OFFSET);
    let (
        Some(task_count),
        Some(irq_count),
        Some(region_count),
        Some(region_limit),
        Some(mpu_flags),
        Some(supervisor),
    ) = (
        task_count,
        irq_count,
        region_count,
        region_limit,
        mpu_flags,
        supervisor,
    )
    else {
        return None;
    };
    Some(TableHeader {
        task_count,
        irq_count,
        region_count,
        region_limit,
        mpu_flags,
        supervisor,
        fault_bits,
        debug_image: flags & FLAG_DEBUG_IMAGE != 0,
        core,
        task_capacity,
        interrupt_capacity,
    })
}

fn read_task(bytes: &[u8], offset: usize) -> Option<TaskEntry> {
    let Some(name) = read_array::<NAME_LEN>(bytes, offset.saturating_add(NAME_OFFSET)) else {
        return None;
    };
    let fields = Fields {
        bytes,
        base: offset,
    };
    let Some(band) = fields.byte(BAND_OFFSET) else {
        return None;
    };
    let Some(band) = Band::from_byte(band) else {
        return None;
    };
    let (Some(priority), Some(first_region), Some(region_count), Some(restart)) = (
        fields.byte(PRIORITY_OFFSET),
        fields.byte(FIRST_REGION_OFFSET),
        fields.byte(TASK_REGION_COUNT_OFFSET),
        fields.word(RESTART_OFFSET),
    ) else {
        return None;
    };
    // The low byte of the restart word is N; its three high bytes are T, little-endian. N is read
    // as a byte, not taken from the word, because hax does not extract an array pattern (HAX0001,
    // SPH-PROC-051).
    let Some(restart_times) = fields.byte(RESTART_OFFSET) else {
        return None;
    };
    let restart_window_s = restart >> u8::BITS;
    let (Some(budget_us), Some(stack_bytes), Some(send_mask), Some(post_mask)) = (
        fields.word(BUDGET_OFFSET),
        fields.word(STACK_OFFSET),
        fields.mask(SEND_MASK_OFFSET),
        fields.mask(POST_MASK_OFFSET),
    ) else {
        return None;
    };
    let (Some(period_us), Some(period_budget_us), Some(grants)) = (
        fields.word(PERIOD_OFFSET),
        fields.word(PERIOD_BUDGET_OFFSET),
        fields.byte(GRANTS_OFFSET),
    ) else {
        return None;
    };
    Some(TaskEntry {
        name,
        band,
        priority,
        first_region,
        region_count,
        restart_times,
        restart_window_s,
        budget_us,
        stack_bytes,
        send_mask,
        post_mask,
        period_us,
        period_budget_us,
        grants,
    })
}

#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::implies(
    fits(bytes, offset, IRQ_LEN),
    found(result),
)))]
fn read_irq(bytes: &[u8], offset: usize) -> Option<IrqEntry> {
    let fields = Fields {
        bytes,
        base: offset,
    };
    let (Some(irq), Some(owner), Some(bits)) = (
        fields.byte(IRQ_NUMBER_OFFSET),
        fields.byte(IRQ_OWNER_OFFSET),
        fields.word(IRQ_BITS_OFFSET),
    ) else {
        return None;
    };
    Some(IrqEntry { irq, owner, bits })
}

#[cfg_attr(hax, hax_lib::ensures(|result| hax_lib::implies(
    fits(bytes, offset, REGION_LEN),
    found(result),
)))]
fn read_region(bytes: &[u8], offset: usize) -> Option<RegionEntry> {
    let fields = Fields {
        bytes,
        base: offset,
    };
    let (Some(base), Some(size), Some(attributes)) = (
        fields.word(REGION_BASE_OFFSET),
        fields.word(REGION_SIZE_OFFSET),
        fields.word(REGION_ATTRIBUTES_OFFSET),
    ) else {
        return None;
    };
    Some(RegionEntry {
        base,
        size,
        attributes,
    })
}
