// @relation(SPH-BLD-049, SPH-BLD-055, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the seal step: the image CRCs that the build tool writes into the image table of a linked
//! kernel executable, and the layout that the kernel linker script gives the table.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_build::{
    Catalogue, Manifest, SealFailure, generate, parse_board, parse_family, seal_kernel,
};
use hs_sophron_table::{KernelImage, SealError, Table, TaskImage, crc32c};

const VALID: &str = include_str!("manifests/valid.toml");
const FAMILY: &str = include_str!("manifests/boards/test-v7m/test-v7m.toml");
const BOARD: &str = include_str!("manifests/boards/test-v7m/test-board.toml");

fn manifest() -> Manifest {
    let catalogue = Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(BOARD, "test-v7m").expect("test board"),
        )],
    };
    Manifest::parse(VALID, &catalogue).expect("valid manifest")
}

const PT_LOAD: u32 = 1;
const SHT_PROGBITS: u32 = 1;
const SHT_STRTAB: u32 = 3;

/// One loadable segment of a test executable: its physical address and its bytes.
struct Part {
    address: u32,
    bytes: Vec<u8>,
}

/// Builds a little-endian ELF32 file with one loadable segment for each part, and a section over each
/// part. When `table` gives the index of a part, its section is `.sophron.table`.
fn elf(parts: &[Part], table: Option<usize>) -> Vec<u8> {
    let tails = vec![0; parts.len()];
    elf_with_fill(parts, table, &tails)
}

/// Builds the file of [`elf`], but the section over each part leaves out the number of bytes at the
/// end of the part that `tails` gives. Those bytes are in a segment and in no section, as the
/// alignment fill between two sections of a link is.
#[allow(
    clippy::too_many_lines,
    reason = "test fixture: one linear ELF image layout"
)]
fn elf_with_fill(parts: &[Part], table: Option<usize>, tails: &[usize]) -> Vec<u8> {
    let names = b"\0.sophron.table\0.shstrtab\0.part\0".to_vec();
    let programs = 52usize;
    let mut data_at = programs + 32 * parts.len();
    let mut offsets = Vec::new();
    for part in parts {
        offsets.push(data_at);
        data_at += part.bytes.len();
    }
    let names_at = data_at;
    let sections_at = names_at + names.len();
    let section_count = 2 + parts.len() as u16;
    let mut out = vec![0u8; sections_at + 40 * usize::from(section_count)];
    out[..6].copy_from_slice(&[0x7F, b'E', b'L', b'F', 1, 1]);
    out[6] = 1;
    out[16..18].copy_from_slice(&2u16.to_le_bytes());
    out[18..20].copy_from_slice(&40u16.to_le_bytes());
    out[28..32].copy_from_slice(&(programs as u32).to_le_bytes());
    out[32..36].copy_from_slice(&(sections_at as u32).to_le_bytes());
    out[40..42].copy_from_slice(&52u16.to_le_bytes());
    out[42..44].copy_from_slice(&32u16.to_le_bytes());
    out[44..46].copy_from_slice(&(parts.len() as u16).to_le_bytes());
    out[46..48].copy_from_slice(&40u16.to_le_bytes());
    out[48..50].copy_from_slice(&section_count.to_le_bytes());
    out[50..52].copy_from_slice(&1u16.to_le_bytes());
    for (index, part) in parts.iter().enumerate() {
        let at = programs + 32 * index;
        let words = [
            PT_LOAD,
            offsets[index] as u32,
            part.address,
            part.address,
            part.bytes.len() as u32,
            part.bytes.len() as u32,
            5,
            4,
        ];
        for (slot, word) in words.iter().enumerate() {
            out[at + 4 * slot..at + 4 * slot + 4].copy_from_slice(&word.to_le_bytes());
        }
        out[offsets[index]..offsets[index] + part.bytes.len()].copy_from_slice(&part.bytes);
    }
    out[names_at..names_at + names.len()].copy_from_slice(&names);
    let section = |out: &mut Vec<u8>, index: usize, words: [u32; 10]| {
        let at = sections_at + 40 * index;
        for (slot, word) in words.iter().enumerate() {
            out[at + 4 * slot..at + 4 * slot + 4].copy_from_slice(&word.to_le_bytes());
        }
    };
    for (index, part) in parts.iter().enumerate() {
        let name = if table == Some(index) { 1 } else { 26 };
        section(
            &mut out,
            2 + index,
            [
                name,
                SHT_PROGBITS,
                2,
                part.address,
                offsets[index] as u32,
                (part.bytes.len() - tails[index]) as u32,
                0,
                0,
                1,
                0,
            ],
        );
    }
    section(
        &mut out,
        1,
        [
            16,
            SHT_STRTAB,
            0,
            0,
            names_at as u32,
            names.len() as u32,
            0,
            0,
            1,
            0,
        ],
    );
    out
}

/// The table of the test manifest, as the build tool generates it.
fn table() -> Vec<u8> {
    generate(&manifest()).expect("outputs").table
}

/// The code base of each task, from the region records of the table.
fn code_base(table: &[u8], index: u8) -> u32 {
    let parsed = Table::parse(table).unwrap();
    let task = parsed.task(index).unwrap();
    parsed.region(task.first_region).unwrap().base
}

fn bytes(seed: u8, length: usize) -> Vec<u8> {
    (0..length)
        .map(|i| (i as u8).wrapping_mul(31) ^ seed)
        .collect()
}

/// Each task executable of a test system, with its task name.
type Tasks = Vec<(String, Vec<u8>)>;

/// A kernel of code, read-only data and initialised data, with the table last, an image for each
/// task at its code base, and the flash content of the kernel image.
fn system() -> (Vec<u8>, Tasks, Vec<u8>) {
    let table = table();
    let code = bytes(1, 0x400);
    let data = bytes(2, 0x40);
    let kernel = elf(
        &[
            Part {
                address: 0x0800_0000,
                bytes: code.clone(),
            },
            Part {
                address: 0x0800_0400,
                bytes: data.clone(),
            },
            Part {
                address: 0x0800_0440,
                bytes: table.clone(),
            },
        ],
        Some(2),
    );
    let tasks = vec![
        (
            String::from("supervisor"),
            elf(
                &[Part {
                    address: code_base(&table, 0),
                    bytes: bytes(3, 0x120),
                }],
                None,
            ),
        ),
        (String::from("sensor"), sensor(code_base(&table, 1), 0x80)),
        (
            String::from("client"),
            elf(
                &[Part {
                    address: code_base(&table, 2),
                    bytes: bytes(6, 0x40),
                }],
                None,
            ),
        ),
    ];
    let mut flash = code;
    flash.extend_from_slice(&data);
    (kernel, tasks, flash)
}

/// The image of the sensor task: two segments, the second at `second` bytes after the first.
fn sensor(base: u32, second: u32) -> Vec<u8> {
    elf(
        &[
            Part {
                address: base,
                bytes: bytes(4, 0x80),
            },
            Part {
                address: base + second,
                bytes: bytes(5, 0x10),
            },
        ],
        None,
    )
}

/// Gives the table bytes of a sealed kernel of [`system`].
fn sealed_table(kernel: &[u8]) -> Vec<u8> {
    let length = table().len();
    let at = kernel
        .windows(4)
        .position(|window| window == b"SPH1")
        .expect("the table is in the file");
    kernel[at..at + length].to_vec()
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn the_seal_writes_the_crc_of_each_image_and_of_the_table() {
    let (mut kernel, tasks, flash) = system();
    seal_kernel(&mut kernel, &tasks).expect("the images seal");
    let table = sealed_table(&kernel);
    let parsed = Table::parse(&table).expect("the sealed table parses");
    assert_eq!(
        parsed.kernel_image(),
        Some(KernelImage {
            start: 0x0800_0000,
            length: 0x440,
            crc: crc32c(&flash),
        }),
        "the kernel image ends at the table"
    );
    assert_eq!(
        parsed.task_image(0),
        Some(TaskImage {
            length: 0x120,
            crc: crc32c(&bytes(3, 0x120))
        })
    );
    let mut sensor = bytes(4, 0x80);
    sensor.extend_from_slice(&bytes(5, 0x10));
    assert_eq!(
        parsed.task_image(1),
        Some(TaskImage {
            length: 0x90,
            crc: crc32c(&sensor)
        }),
        "the segments of a task image in address order"
    );
    assert_eq!(
        parsed.task_image(2),
        Some(TaskImage {
            length: 0x40,
            crc: crc32c(&bytes(6, 0x40))
        })
    );
    let end = table.len() - 4;
    assert_eq!(parsed.crc(), Some(crc32c(&table[..end])));
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn a_second_seal_writes_the_same_bytes() {
    let (mut kernel, tasks, _) = system();
    seal_kernel(&mut kernel, &tasks).expect("the images seal");
    let first = kernel.clone();
    seal_kernel(&mut kernel, &tasks).expect("the images seal again");
    assert_eq!(kernel, first);
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn a_kernel_with_content_after_its_table_is_refused() {
    let table = table();
    let after = 0x0800_0040 + table.len() as u32;
    let mut kernel = elf(
        &[
            Part {
                address: 0x0800_0000,
                bytes: bytes(1, 0x40),
            },
            Part {
                address: 0x0800_0040,
                bytes: table,
            },
            Part {
                address: after,
                bytes: bytes(2, 4),
            },
        ],
        Some(1),
    );
    let before = kernel.clone();
    let (_, tasks, _) = system();
    assert_eq!(
        seal_kernel(&mut kernel, &tasks),
        Err(SealFailure::AfterTable)
    );
    assert_eq!(kernel, before, "a refused seal writes nothing");
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn a_gap_in_an_image_is_refused() {
    let table = table();
    let mut kernel = elf(
        &[
            Part {
                address: 0x0800_0000,
                bytes: bytes(1, 0x40),
            },
            Part {
                address: 0x0800_0044,
                bytes: table.clone(),
            },
        ],
        Some(1),
    );
    let (_, tasks, _) = system();
    assert_eq!(
        seal_kernel(&mut kernel, &tasks),
        Err(SealFailure::Gap(String::from("the kernel"), 0x0800_0040))
    );
    let (mut kernel, mut tasks, _) = system();
    let base = code_base(&table, 1);
    tasks[1].1 = sensor(base, 0x84);
    assert_eq!(
        seal_kernel(&mut kernel, &tasks),
        Err(SealFailure::Gap(String::from("sensor"), base + 0x80))
    );
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn a_byte_of_an_image_in_no_section_is_refused() {
    let table = table();
    let mut kernel = elf_with_fill(
        &[
            Part {
                address: 0x0800_0000,
                bytes: bytes(1, 0x40),
            },
            Part {
                address: 0x0800_0040,
                bytes: table.clone(),
            },
        ],
        Some(1),
        &[2, 0],
    );
    let before = kernel.clone();
    let (_, tasks, _) = system();
    assert_eq!(
        seal_kernel(&mut kernel, &tasks),
        Err(SealFailure::Unsectioned(
            String::from("the kernel"),
            0x0800_003E
        ))
    );
    assert_eq!(kernel, before, "a refused seal writes nothing");
    let (mut kernel, mut tasks, _) = system();
    let base = code_base(&table, 0);
    tasks[0].1 = elf_with_fill(
        &[Part {
            address: base,
            bytes: bytes(3, 0x120),
        }],
        None,
        &[2],
    );
    assert_eq!(
        seal_kernel(&mut kernel, &tasks),
        Err(SealFailure::Unsectioned(
            String::from("supervisor"),
            base + 0x11E
        ))
    );
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn a_missing_or_misplaced_task_image_is_refused() {
    let (mut kernel, tasks, _) = system();
    assert_eq!(
        seal_kernel(&mut kernel, &tasks[..1]),
        Err(SealFailure::MissingTask(String::from("sensor")))
    );
    let mut moved = tasks.clone();
    moved[0].1 = elf(
        &[Part {
            address: 0x0810_0004,
            bytes: bytes(3, 8),
        }],
        None,
    );
    assert_eq!(
        seal_kernel(&mut kernel, &moved),
        Err(SealFailure::TaskStart(String::from("supervisor")))
    );
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn a_kernel_without_a_table_or_a_valid_table_is_refused() {
    let mut plain = elf(
        &[Part {
            address: 0x0800_0000,
            bytes: bytes(1, 0x40),
        }],
        None,
    );
    let (_, tasks, _) = system();
    assert_eq!(seal_kernel(&mut plain, &tasks), Err(SealFailure::NoTable));
    let mut table = table();
    table[0] ^= 1;
    let mut kernel = elf(
        &[Part {
            address: 0x0800_0000,
            bytes: table,
        }],
        Some(0),
    );
    assert_eq!(
        seal_kernel(&mut kernel, &tasks),
        Err(SealFailure::Table(SealError::Parse(
            hs_sophron_table::ParseError::BadMagic
        )))
    );
}

/// Gives the line of `script` that places the output section `section`.
fn section_line<'script>(script: &'script str, section: &str) -> &'script str {
    script
        .lines()
        .find(|line| line.trim_start().starts_with(&format!("{section} ")))
        .unwrap_or_else(|| panic!("the section {section}: {script}"))
}

/// @relation(SPH-BLD-055, scope=function, role=Verifies)
#[test]
fn each_flash_section_of_a_kernel_fills_up_to_the_next() {
    let outputs = generate(&manifest()).expect("outputs");
    let script = &outputs.kernels.first().expect("one kernel").linker_script;
    assert!(
        section_line(script, ".vectors").contains(". = ORIGIN(FLASH) + 0x400; }"),
        "the vectors fill up to the metadata record: {script}"
    );
    for section in [
        ".sophron.meta",
        ".sophron.boot_block",
        ".text",
        ".rodata",
        ".sophron.dma",
    ] {
        assert!(
            section_line(script, section).contains(". = ALIGN(16); }"),
            "{section} ends on 16 bytes: {script}"
        );
    }
}

/// @relation(SPH-BLD-055, scope=function, role=Verifies)
#[test]
fn each_flash_section_of_a_boot_block_first_kernel_fills_up_to_the_next() {
    let first = BOARD.replacen(
        "mpu_regions = 8",
        "mpu_regions = 8\nboot_block_first = true",
        1,
    );
    let catalogue = Catalogue {
        family_name: String::from("test-v7m"),
        family: parse_family(FAMILY).expect("test family"),
        boards: vec![(
            String::from("test-board"),
            parse_board(&first, "test-v7m").expect("test board"),
        )],
    };
    let manifest = Manifest::parse(VALID, &catalogue).expect("valid manifest");
    let outputs = generate(&manifest).expect("outputs");
    let script = &outputs.kernels.first().expect("one kernel").linker_script;
    assert!(
        section_line(script, ".sophron.boot_block").contains(". = ORIGIN(FLASH) + 0x400; }"),
        "the boot block fills up to the metadata record: {script}"
    );
    assert!(
        section_line(script, ".sophron.meta").contains(". = ORIGIN(FLASH) + 0x800; }"),
        "the metadata record fills up to the vectors: {script}"
    );
    assert!(
        section_line(script, ".vectors").contains(". = ALIGN(16); }"),
        "{script}"
    );
}

/// @relation(SPH-BLD-055, scope=function, role=Verifies)
#[test]
fn the_code_and_the_read_only_data_of_a_task_end_on_16_bytes() {
    let outputs = generate(&manifest()).expect("outputs");
    for task in &outputs.tasks {
        for section in [".text", ".rodata"] {
            assert!(
                section_line(&task.linker_script, section).contains(". = ALIGN(16); }"),
                "{section} of {}: {}",
                task.name,
                task.linker_script
            );
        }
    }
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn the_table_is_the_last_flash_content_of_the_kernel() {
    let outputs = generate(&manifest()).expect("outputs");
    let script = &outputs.kernels.first().expect("one kernel").linker_script;
    let data = script.find("  .data : ").expect("the data section");
    let table = script
        .find("  .sophron.table : ")
        .expect("the table section");
    let bss = script.find("  .bss (NOLOAD)").expect("the bss section");
    assert!(data < table && table < bss, "{script}");
    for section in [".text", ".rodata", ".sophron.dma"] {
        let line = script
            .lines()
            .find(|line| line.trim_start().starts_with(&format!("{section} ")))
            .expect("the section");
        assert!(
            line.contains(". = ALIGN(16); }"),
            "{section} ends on 16 bytes: {line}"
        );
    }
}
