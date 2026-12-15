// @relation(SPH-DBG-032, SPH-DBG-040, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Minimal ELF32 and image-table reader for the debug proxy.
//!
//! Reads the processor flags (`e_flags`), the `.sophron.table` section and the symbol table of a
//! little-endian 32-bit ELF kernel executable, and extracts the task names with `hs-sophron-table`.

use hs_sophron_table::Table;

/// ELF identification magic bytes.
const ELF_MAGIC: [u8; 4] = [0x7F, b'E', b'L', b'F'];
/// `ELFCLASS32`.
const CLASS_32: u8 = 1;
/// `ELFDATA2LSB`.
const DATA_LSB: u8 = 1;
/// `SHT_SYMTAB`.
const SHT_SYMTAB: u32 = 2;
/// `EF_ARM_ABI_FLOAT_SOFT`.
const FLOAT_SOFT: u32 = 0x200;
/// `EF_ARM_ABI_FLOAT_HARD`.
const FLOAT_HARD: u32 = 0x400;

/// One symbol from the ELF symbol table.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Symbol {
    /// The symbol name from the linked string table.
    pub name: String,
    /// The symbol value (`st_value`).
    pub address: u64,
    /// The symbol size in bytes (`st_size`).
    pub size: u64,
}

/// The parts of a kernel executable that the debug proxy reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KernelExecutable {
    /// Processor flags (`e_flags`) of the ELF header.
    pub flags: u32,
    /// Raw bytes of the `.sophron.table` section.
    pub table: Vec<u8>,
    /// Symbols from `.symtab`.
    pub symbols: Vec<Symbol>,
}

/// Gives the ARM floating-point ABI from ELF `e_flags`: `"soft"`, `"hard"`, or `None` when neither
/// or both flags are set.
pub fn float_abi_of(flags: u32) -> Option<&'static str> {
    let soft = flags & FLOAT_SOFT != 0;
    let hard = flags & FLOAT_HARD != 0;
    if soft && !hard {
        return Some("soft");
    }
    if hard && !soft {
        return Some("hard");
    }
    None
}

fn read_u16(bytes: &[u8], at: usize) -> Option<u16> {
    let slice = bytes.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([slice[0], slice[1]]))
}

fn read_u32(bytes: &[u8], at: usize) -> Option<u32> {
    let slice = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes([slice[0], slice[1], slice[2], slice[3]]))
}

fn c_string(table: &[u8], offset: usize) -> Option<&str> {
    let rest = table.get(offset..)?;
    let end = rest.iter().position(|&byte| byte == 0)?;
    std::str::from_utf8(rest.get(..end)?).ok()
}

struct SectionHeader {
    name_offset: usize,
    kind: u32,
    offset: usize,
    size: usize,
    link: usize,
    entsize: usize,
}

fn read_section_header(bytes: &[u8], at: usize) -> Option<SectionHeader> {
    Some(SectionHeader {
        name_offset: usize::try_from(read_u32(bytes, at)?).ok()?,
        kind: read_u32(bytes, at.checked_add(4)?)?,
        offset: usize::try_from(read_u32(bytes, at.checked_add(16)?)?).ok()?,
        size: usize::try_from(read_u32(bytes, at.checked_add(20)?)?).ok()?,
        link: usize::try_from(read_u32(bytes, at.checked_add(24)?)?).ok()?,
        entsize: usize::try_from(read_u32(bytes, at.checked_add(36)?)?).ok()?,
    })
}

fn section_bytes<'a>(bytes: &'a [u8], header: &SectionHeader) -> Option<&'a [u8]> {
    let end = header.offset.checked_add(header.size)?;
    bytes.get(header.offset..end)
}

fn read_symbols(bytes: &[u8], sections: &[SectionHeader]) -> Result<Vec<Symbol>, String> {
    let mut symbols = Vec::new();
    for section in sections {
        if section.kind != SHT_SYMTAB {
            continue;
        }
        let entsize = if section.entsize >= 16 {
            section.entsize
        } else {
            return Err("invalid symbol entry size".into());
        };
        let strtab_header = sections
            .get(section.link)
            .ok_or_else(|| "symbol table links to missing string table".to_owned())?;
        let strtab = section_bytes(bytes, strtab_header)
            .ok_or_else(|| "string table out of bounds".to_owned())?;
        let symtab =
            section_bytes(bytes, section).ok_or_else(|| "symbol table out of bounds".to_owned())?;
        let mut at = 0usize;
        while let Some(next) = at.checked_add(entsize) {
            if next > symtab.len() {
                break;
            }
            let name_offset = usize::try_from(read_u32(symtab, at).unwrap_or(0)).unwrap_or(0);
            let value = u64::from(read_u32(symtab, at + 4).unwrap_or(0));
            let size = u64::from(read_u32(symtab, at + 8).unwrap_or(0));
            if let Some(name) = c_string(strtab, name_offset)
                && !name.is_empty()
            {
                symbols.push(Symbol {
                    name: name.to_owned(),
                    address: value,
                    size,
                });
            }
            at = next;
        }
    }
    Ok(symbols)
}

/// Reads the flags, `.sophron.table` section and symbol table of an ELF32 kernel executable.
///
/// # Errors
///
/// Refuses non-ELF32 little-endian files, truncated headers or sections, or an executable without
/// a `.sophron.table` section.
pub fn read_kernel_elf(bytes: &[u8]) -> Result<KernelExecutable, String> {
    if bytes.len() < 52 || bytes.get(..4) != Some(&ELF_MAGIC) {
        return Err("not an ELF file".into());
    }
    if bytes[4] != CLASS_32 || bytes[5] != DATA_LSB {
        return Err("expected little-endian 32-bit ELF".into());
    }
    let flags = read_u32(bytes, 36).ok_or_else(|| "truncated ELF header".to_owned())?;
    let shoff = usize::try_from(read_u32(bytes, 32).unwrap_or(0)).unwrap_or(0);
    let shentsize = usize::from(read_u16(bytes, 46).unwrap_or(0));
    let shnum = usize::from(read_u16(bytes, 48).unwrap_or(0));
    let shstrndx = usize::from(read_u16(bytes, 50).unwrap_or(0));
    if shentsize < 40 || shnum == 0 {
        return Err("ELF holds no section headers".into());
    }
    let mut sections = Vec::with_capacity(shnum);
    for index in 0..shnum {
        let offset = shoff
            .checked_add(index.saturating_mul(shentsize))
            .ok_or_else(|| "section header offset overflow".to_owned())?;
        let header = read_section_header(bytes, offset)
            .ok_or_else(|| "truncated section header table".to_owned())?;
        sections.push(header);
    }
    let shstr_header = sections
        .get(shstrndx)
        .ok_or_else(|| "missing section name string table".to_owned())?;
    let shstr = section_bytes(bytes, shstr_header)
        .ok_or_else(|| "section name string table out of bounds".to_owned())?;
    let mut table = None;
    for section in &sections {
        if c_string(shstr, section.name_offset) == Some(".sophron.table") {
            let slice = section_bytes(bytes, section)
                .ok_or_else(|| ".sophron.table out of bounds".to_owned())?;
            table = Some(slice.to_vec());
            break;
        }
    }
    let table = table.ok_or_else(|| "executable holds no .sophron.table section".to_owned())?;
    let symbols = read_symbols(bytes, &sections)?;
    Ok(KernelExecutable {
        flags,
        table,
        symbols,
    })
}

/// Parses the image table bytes and returns each task name in task-index order.
///
/// # Errors
///
/// Refuses invalid image table bytes or a task name that is not valid UTF-8.
pub fn task_names(table_bytes: &[u8]) -> Result<Vec<String>, String> {
    let table =
        Table::parse(table_bytes).map_err(|error| format!("invalid image table: {error:?}"))?;
    let count = table.header().task_count;
    let mut names = Vec::with_capacity(usize::from(count));
    for index in 0..count {
        let entry = table
            .task(index)
            .ok_or_else(|| format!("missing task record {index}"))?;
        let end = entry
            .name
            .iter()
            .position(|&byte| byte == 0)
            .unwrap_or(entry.name.len());
        let name = std::str::from_utf8(&entry.name[..end])
            .map_err(|_| format!("task {index} name is not UTF-8"))?;
        names.push(name.to_owned());
    }
    Ok(names)
}
