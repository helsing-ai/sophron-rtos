// @relation(SPH-BLD-049, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Writes the image CRCs into the image table of a linked kernel executable (SPH-BLD-049).
//!
//! The values depend on the linked images, so the step runs after the link: `sophron-build seal
//! <kernel-executable> <task-executable>...`. It reads the loadable content of each executable from
//! its program headers, computes each CRC-32C, and writes the image part of the table in the file.

use hs_sophron_table::{KernelImage, SealError, Table, TaskImage, crc32c, seal};

/// The type of a loadable program header.
const PT_LOAD: u32 = 1;
/// The section type of a section that holds no bytes in the file.
const SHT_NOBITS: u32 = 8;
/// The section flag of a section that occupies memory when the image runs.
const SHF_ALLOC: u32 = 2;
/// The name of the table section.
const TABLE_SECTION: &[u8] = b".sophron.table";

/// Why an executable cannot be sealed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SealFailure {
    /// The file is not a little-endian ELF32 file, or a header or a segment lies outside it.
    Format(&'static str),
    /// The kernel executable has no table section.
    NoTable,
    /// The table section does not parse, or the task images are not one for each task.
    Table(SealError),
    /// The loadable content of the named image has a gap at the address.
    Gap(String, u32),
    /// A byte of the loadable content of the named image, at the address, is in no section. A tool
    /// that writes the sections does not write it.
    Unsectioned(String, u32),
    /// The kernel executable holds loadable content after its image table.
    AfterTable,
    /// The image of the named task does not start at the base of its code region.
    TaskStart(String),
    /// No task executable has the name of a task of the table.
    MissingTask(String),
}

/// The load address of an image and its loadable content.
struct Content {
    start: u32,
    bytes: Vec<u8>,
}

impl Content {
    /// Gives the length of the content as a word. An ELF32 segment is shorter than 2^32 bytes.
    fn length(&self) -> u32 {
        u32::try_from(self.bytes.len()).unwrap_or(u32::MAX)
    }
}

/// Writes the image CRCs into the table of `kernel` (SPH-BLD-049). `tasks` gives each task
/// executable with its name; the table gives the order.
///
/// # Errors
///
/// Gives the first reason that the images cannot be sealed. The kernel bytes are then unchanged.
pub fn seal_kernel(kernel: &mut [u8], tasks: &[(String, Vec<u8>)]) -> Result<(), SealFailure> {
    let found = table_section(kernel);
    let Ok((table_offset, table_address, table_len)) = found else {
        return Err(failure_of(found));
    };
    let content = loadable(kernel, "the kernel");
    let Ok(content) = content else {
        return Err(failure_of(content));
    };
    let table_end = table_address.saturating_add(u32::try_from(table_len).unwrap_or(u32::MAX));
    let content_end = content.start.saturating_add(content.length());
    let inside = table_address >= content.start;
    if table_end != content_end || !inside {
        return Err(SealFailure::AfterTable);
    }
    let length = table_address - content.start;
    let covered = content
        .bytes
        .get(..usize::try_from(length).unwrap_or(usize::MAX));
    let kernel_image = KernelImage {
        start: content.start,
        length,
        crc: crc32c(covered.unwrap_or(&[])),
    };
    let mut table = kernel[table_offset..table_offset + table_len].to_vec();
    let images = task_images(&table, tasks);
    let Ok(images) = images else {
        return Err(failure_of(images));
    };
    let sealed = seal(&mut table, &kernel_image, &images);
    let Ok(()) = sealed else {
        return Err(SealFailure::Table(
            sealed.err().unwrap_or(SealError::TaskCount),
        ));
    };
    kernel[table_offset..table_offset + table_len].copy_from_slice(&table);
    Ok(())
}

/// Gives the failure of a result that is an error.
fn failure_of<T>(result: Result<T, SealFailure>) -> SealFailure {
    result.err().unwrap_or(SealFailure::NoTable)
}

/// Gives the image record of each task of `table`, in table order.
fn task_images(table: &[u8], tasks: &[(String, Vec<u8>)]) -> Result<Vec<TaskImage>, SealFailure> {
    let parsed = Table::parse(table);
    let Ok(parsed) = parsed else {
        let error = parsed
            .err()
            .unwrap_or(hs_sophron_table::ParseError::TooShort);
        return Err(SealFailure::Table(SealError::Parse(error)));
    };
    let mut images = Vec::new();
    for index in 0..parsed.header().task_count {
        let entry = parsed
            .task(index)
            .expect("a record for each index below the count");
        let name = task_name(&entry.name);
        let Some(bytes) = executable_of(tasks, &name) else {
            return Err(SealFailure::MissingTask(name));
        };
        let content = loadable(bytes, &name);
        let Ok(content) = content else {
            return Err(failure_of(content));
        };
        // The first region record of a task is its code region (SPH-SHIM-006).
        let Some(code) = parsed.region(entry.first_region) else {
            return Err(SealFailure::TaskStart(name));
        };
        if content.start != code.base {
            return Err(SealFailure::TaskStart(name));
        }
        images.push(TaskImage {
            length: content.length(),
            crc: crc32c(&content.bytes),
        });
    }
    Ok(images)
}

/// Gives the executable of the task named `name`.
fn executable_of<'tasks>(tasks: &'tasks [(String, Vec<u8>)], name: &str) -> Option<&'tasks [u8]> {
    for (task, bytes) in tasks {
        if task == name {
            return Some(bytes);
        }
    }
    None
}

/// Gives the name of a task record: the bytes before the first zero byte.
fn task_name(field: &[u8]) -> String {
    let mut end = field.len();
    for (index, byte) in field.iter().enumerate().rev() {
        if *byte == 0 {
            end = index;
        }
    }
    String::from_utf8_lossy(&field[..end]).into_owned()
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    let Some(field) = bytes.get(at..at.saturating_add(2)) else {
        return None;
    };
    Some(u16::from_le_bytes([field[0], field[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    let Some(field) = bytes.get(at..at.saturating_add(4)) else {
        return None;
    };
    Some(u32::from_le_bytes([field[0], field[1], field[2], field[3]]))
}

fn usize_at(bytes: &[u8], at: usize) -> Option<usize> {
    let Some(word) = u32_at(bytes, at) else {
        return None;
    };
    usize::try_from(word).ok()
}

/// Tells whether the file is a little-endian ELF32 file.
fn is_elf32(bytes: &[u8]) -> bool {
    bytes.get(..6) == Some(&[0x7F, b'E', b'L', b'F', 1, 1][..])
}

/// One loadable segment: the load address, the file offset and the bytes in the file.
struct Segment<'bytes> {
    address: u32,
    offset: usize,
    bytes: &'bytes [u8],
}

/// Gives the loadable content of an executable: the bytes of each loadable segment in the order
/// of its load address, which must follow each other with no gap, and each of which must be in a
/// section. The load address is the physical address, so that initialised data is at its place in
/// flash.
fn loadable(bytes: &[u8], what: &str) -> Result<Content, SealFailure> {
    let segments = segments(bytes);
    let Some(segments) = segments else {
        return Err(SealFailure::Format(
            "a program header or a segment lies outside the file",
        ));
    };
    let Some(sections) = section_ranges(bytes) else {
        return Err(SealFailure::Format(
            "a section header lies outside the file",
        ));
    };
    for segment in &segments {
        if let Some(offset) = first_unsectioned(segment, &sections) {
            let address = segment
                .address
                .saturating_add(u32::try_from(offset).unwrap_or(u32::MAX));
            return Err(SealFailure::Unsectioned(String::from(what), address));
        }
    }
    let Some(first) = segments.first() else {
        return Err(SealFailure::Format("the file has no loadable content"));
    };
    let start = first.address;
    let mut content = Vec::new();
    let mut next = start;
    for segment in &segments {
        if segment.address != next {
            return Err(SealFailure::Gap(String::from(what), next));
        }
        content.extend_from_slice(segment.bytes);
        let length = u32::try_from(segment.bytes.len()).unwrap_or(u32::MAX);
        next = segment.address.saturating_add(length);
    }
    Ok(Content {
        start,
        bytes: content,
    })
}

/// Gives each loadable segment with bytes in the file, sorted by load address, or `None` when the
/// file is not an ELF32 file or a header or a segment lies outside it.
fn segments(bytes: &[u8]) -> Option<Vec<Segment<'_>>> {
    if !is_elf32(bytes) {
        return None;
    }
    let (Some(offset), Some(size), Some(count)) = (
        usize_at(bytes, 0x1C),
        u16_at(bytes, 0x2A),
        u16_at(bytes, 0x2C),
    ) else {
        return None;
    };
    let mut segments = Vec::new();
    for index in 0..usize::from(count) {
        let at = offset.saturating_add(index.saturating_mul(usize::from(size)));
        let fields = (
            u32_at(bytes, at),
            usize_at(bytes, at + 4),
            u32_at(bytes, at + 12),
            usize_at(bytes, at + 16),
        );
        let (Some(kind), Some(file_offset), Some(address), Some(file_size)) = fields else {
            return None;
        };
        if kind != PT_LOAD || file_size == 0 {
            continue;
        }
        let Some(content) = bytes.get(file_offset..file_offset.saturating_add(file_size)) else {
            return None;
        };
        segments.push(Segment {
            address,
            offset: file_offset,
            bytes: content,
        });
    }
    segments.sort_by_key(segment_address);
    Some(segments)
}

fn segment_address(segment: &Segment<'_>) -> u32 {
    segment.address
}

/// Gives the file range of each section that occupies memory and holds bytes in the file, or `None`
/// when a section header lies outside the file.
fn section_ranges(bytes: &[u8]) -> Option<Vec<(usize, usize)>> {
    let (Some(offset), Some(size), Some(count)) = (
        usize_at(bytes, 0x20),
        u16_at(bytes, 0x2E),
        u16_at(bytes, 0x30),
    ) else {
        return None;
    };
    let mut ranges = Vec::new();
    for index in 0..usize::from(count) {
        let at = offset.saturating_add(index.saturating_mul(usize::from(size)));
        let fields = (
            u32_at(bytes, at + 4),
            u32_at(bytes, at + 8),
            usize_at(bytes, at + 16),
            usize_at(bytes, at + 20),
        );
        let (Some(kind), Some(flags), Some(file_offset), Some(length)) = fields else {
            return None;
        };
        if kind != SHT_NOBITS && flags & SHF_ALLOC != 0 && length != 0 {
            ranges.push((file_offset, file_offset.saturating_add(length)));
        }
    }
    Some(ranges)
}

/// Gives the offset in `segment` of its first byte that no range of `sections` holds, or `None` when
/// each byte is in a section.
fn first_unsectioned(segment: &Segment<'_>, sections: &[(usize, usize)]) -> Option<usize> {
    let end = segment.offset.saturating_add(segment.bytes.len());
    let mut at = segment.offset;
    while at < end {
        let mut reach = at;
        for &(start, stop) in sections {
            if start <= at && stop > reach {
                reach = stop;
            }
        }
        if reach == at {
            return Some(at - segment.offset);
        }
        at = reach;
    }
    None
}

/// Gives the file offset, the address and the size of the table section.
fn table_section(bytes: &[u8]) -> Result<(usize, u32, usize), SealFailure> {
    let malformed = SealFailure::Format("a section header lies outside the file");
    if !is_elf32(bytes) {
        return Err(SealFailure::Format(
            "the file is not a little-endian ELF32 file",
        ));
    }
    let header = (
        usize_at(bytes, 0x20),
        u16_at(bytes, 0x2E),
        u16_at(bytes, 0x30),
        u16_at(bytes, 0x32),
    );
    let (Some(offset), Some(size), Some(count), Some(names)) = header else {
        return Err(malformed);
    };
    let size = usize::from(size);
    let names_at = offset.saturating_add(usize::from(names).saturating_mul(size));
    let Some(names_offset) = usize_at(bytes, names_at.saturating_add(16)) else {
        return Err(malformed);
    };
    for index in 0..usize::from(count) {
        let at = offset.saturating_add(index.saturating_mul(size));
        let fields = (
            usize_at(bytes, at),
            u32_at(bytes, at + 4),
            u32_at(bytes, at + 12),
            usize_at(bytes, at + 16),
            usize_at(bytes, at + 20),
        );
        let (Some(name), Some(kind), Some(address), Some(file_offset), Some(length)) = fields
        else {
            return Err(malformed);
        };
        let named = has_name(bytes, names_offset.saturating_add(name), TABLE_SECTION);
        if !named || kind == SHT_NOBITS {
            continue;
        }
        if bytes
            .get(file_offset..file_offset.saturating_add(length))
            .is_none()
        {
            return Err(SealFailure::Format(
                "the table section lies outside the file",
            ));
        }
        return Ok((file_offset, address, length));
    }
    Err(SealFailure::NoTable)
}

/// Tells whether the zero-terminated name at `at` is `name`.
fn has_name(bytes: &[u8], at: usize, name: &[u8]) -> bool {
    let end = at.saturating_add(name.len());
    bytes.get(at..end) == Some(name) && bytes.get(end) == Some(&0)
}
