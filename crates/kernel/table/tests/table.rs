// @relation(SPH-MC-006, SPH-BLD-007, SPH-KRN-003, SPH-BLD-049, SPH-BLD-052, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the image table encoding and parsing.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_table::{
    BAND_OFFSET, Band, CORE_OFFSET, EncodeError, FLAG_DEBUG_IMAGE, FLAGS_OFFSET,
    GRANT_FAULT_REPORT, GRANT_SELF_TEST, GRANT_TASK_STATE, GRANTS_OFFSET, HEADER_LEN, IrqEntry,
    KERNEL_CRC_OFFSET, KERNEL_IMAGE_LEN, KERNEL_START_OFFSET, KernelImage, MAGIC, MAGIC_OFFSET,
    MAX_RESTART_WINDOW_S, NAME_LEN, NAME_OFFSET, POST_MASK_OFFSET, ParseError, REGION_READ,
    RESTART_OFFSET, RegionEntry, SEND_MASK_OFFSET, SealError, TASK_COUNT_OFFSET, TASK_IMAGE_LEN,
    TASK_IMAGE_LENGTH_OFFSET, TASK_LEN, TASK_REGION_COUNT_OFFSET, Table, TableHeader, TaskEntry,
    TaskImage, VERSION, VERSION_OFFSET, crc32c, crc32c_finish, crc32c_update, encode, records_len,
    seal, table_len,
};

fn name(text: &str) -> [u8; NAME_LEN] {
    let mut bytes = [0u8; NAME_LEN];
    bytes[..text.len()].copy_from_slice(text.as_bytes());
    bytes
}

fn task(text: &str, band: Band, priority: u8) -> TaskEntry {
    TaskEntry {
        name: name(text),
        band,
        priority,
        first_region: 0,
        region_count: 1,
        restart_times: 3,
        restart_window_s: 86_400,
        budget_us: 500,
        stack_bytes: 4096,
        send_mask: 0b01,
        post_mask: 0b10,
        period_us: 10_000,
        period_budget_us: 2_000,
        grants: GRANT_TASK_STATE,
    }
}

const HEADER: TableHeader = TableHeader {
    task_count: 0,
    irq_count: 0,
    region_count: 0,
    region_limit: 8,
    mpu_flags: 1,
    supervisor: 0,
    fault_bits: 1 << 31,
    debug_image: true,
    core: 0,
    task_capacity: hs_sophron_task::TASK_CAPACITY,
    interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
};

fn sample() -> Vec<u8> {
    sample_with(&HEADER)
}

fn sample_with(header: &TableHeader) -> Vec<u8> {
    let tasks = [task("supervisor", Band::Safety, 0), task("qm", Band::Qm, 1)];
    let irqs = [IrqEntry {
        irq: 5,
        owner: 1,
        bits: 4,
    }];
    let regions = [RegionEntry {
        base: 0x2000_0000,
        size: 1024,
        attributes: REGION_READ,
    }];
    let mut buffer = vec![0u8; 512];
    let len = encode(header, &tasks, &irqs, &regions, &mut buffer).expect("table fits");
    buffer.truncate(len);
    buffer
}

/// @relation(SPH-BLD-007, scope=function, role=Verifies)
#[test]
fn encoded_table_parses_to_the_same_records() {
    let bytes = sample();
    assert_eq!(bytes.len(), table_len(2, 1, 1));
    let table = Table::parse(&bytes).expect("valid table");
    let header = table.header();
    assert_eq!(
        (header.task_count, header.irq_count, header.region_count),
        (2, 1, 1)
    );
    assert_eq!(header.fault_bits, 1 << 31);
    assert_eq!(table.task(1), Some(task("qm", Band::Qm, 1)));
    assert_eq!(table.irq(0).map(|irq| irq.owner), Some(1));
    assert_eq!(table.region(0).map(|region| region.size), Some(1024));
    assert_eq!(table.task(2), None);
    assert_eq!(table.irq(1), None);
    assert_eq!(table.region(1), None);
}

/// @relation(SPH-BLD-007, scope=function, role=Verifies)
#[test]
fn layout_is_little_endian_with_magic_first() {
    let bytes = sample();
    assert_eq!(&bytes[MAGIC_OFFSET..VERSION_OFFSET], &MAGIC.to_le_bytes());
    assert_eq!(
        &bytes[VERSION_OFFSET..TASK_COUNT_OFFSET],
        &VERSION.to_le_bytes()
    );
    assert_eq!(
        VERSION, 1,
        "the layout stays version 1 until the first release candidate"
    );
    let name = HEADER_LEN + NAME_OFFSET;
    assert_eq!(&bytes[name..name + b"supervisor".len()], b"supervisor");
}

/// @relation(SPH-BLD-007, SPH-SUP-004, scope=function, role=Verifies)
#[test]
fn the_restart_policy_is_n_in_byte_20_and_t_in_bytes_21_to_23() {
    let bytes = sample();
    let record = HEADER_LEN + TASK_LEN;
    let restart = record + RESTART_OFFSET;
    assert_eq!(bytes[restart], 3, "N");
    assert_eq!(
        &bytes[restart + 1..restart + 4],
        &86_400u32.to_le_bytes()[..3],
        "T in seconds, 24 bits, little-endian"
    );
}

/// @relation(SPH-BLD-007, SPH-BLD-023, scope=function, role=Verifies)
#[test]
fn the_flags_word_holds_the_debug_flag_the_core_and_the_capacities() {
    let bytes = sample();
    assert_eq!(
        &bytes[FLAGS_OFFSET..HEADER_LEN],
        &[
            FLAG_DEBUG_IMAGE,
            0,
            hs_sophron_task::TASK_CAPACITY,
            hs_sophron_task::INTERRUPT_CAPACITY
        ],
        "a debug image of core 0, at the capacities of the build"
    );
    let record = HEADER_LEN + TASK_LEN;
    assert_eq!(
        &bytes[record + GRANTS_OFFSET..record + TASK_LEN],
        &[GRANT_TASK_STATE, 0, 0, 0]
    );
    let mut granted = task("watchdog", Band::Safety, 0);
    granted.grants = GRANT_FAULT_REPORT | GRANT_TASK_STATE;
    granted.region_count = 0;
    let mut header = HEADER;
    header.debug_image = false;
    let mut buffer = vec![0u8; 512];
    let len = encode(&header, &[granted], &[], &[], &mut buffer).expect("table fits");
    let table = Table::parse(&buffer[..len]).expect("valid table");
    assert_eq!(table.task(0).map(|entry| entry.grants), Some(0b11));
    assert!(!table.header().debug_image, "a release image");
    let debug = sample();
    let table = Table::parse(&debug).expect("valid table");
    assert!(table.header().debug_image);
    assert_eq!(
        table.task(1).map(|entry| entry.grants),
        Some(GRANT_TASK_STATE)
    );
}

/// @relation(SPH-BLD-052, scope=function, role=Verifies)
#[test]
fn the_self_test_grant_is_bit_2_of_the_grants_byte() {
    assert_eq!(GRANT_SELF_TEST, 0b100);
    let mut granted = task("selftest", Band::Safety, 0);
    granted.grants = GRANT_SELF_TEST;
    granted.region_count = 0;
    let mut buffer = vec![0u8; 512];
    let len = encode(&HEADER, &[granted], &[], &[], &mut buffer).expect("table fits");
    assert_eq!(buffer[HEADER_LEN + GRANTS_OFFSET], 0b100);
    let table = Table::parse(&buffer[..len]).expect("a known grant");
    assert_eq!(
        table.task(0).map(|entry| entry.grants),
        Some(GRANT_SELF_TEST)
    );
}

/// @relation(SPH-KRN-003, SPH-BLD-023, scope=function, role=Verifies)
#[test]
fn an_unknown_grant_or_flag_is_a_defect() {
    let good = sample();
    for at in [GRANTS_OFFSET, GRANTS_OFFSET + 1, GRANTS_OFFSET + 3] {
        let mut grant = good.clone();
        grant[HEADER_LEN + at] = 0b1000;
        assert_eq!(
            Table::parse(&grant).err(),
            Some(ParseError::BadGrant),
            "{at}"
        );
    }
    let mut flags = good.clone();
    flags[FLAGS_OFFSET] = 0b10;
    assert_eq!(Table::parse(&flags).err(), Some(ParseError::BadFlags));
}

/// @relation(SPH-MC-006, scope=function, role=Verifies)
#[test]
fn the_core_index_round_trips() {
    assert_eq!(Table::parse(&sample()).expect("sample").header().core, 0);
    let bytes = sample_with(&TableHeader { core: 1, ..HEADER });
    assert_eq!(bytes[CORE_OFFSET], 1);
    let table = Table::parse(&bytes).expect("a table of core 1 parses");
    assert_eq!(table.header().core, 1);
}

/// @relation(SPH-BLD-007, SPH-SUP-004, scope=function, role=Verifies)
#[test]
fn an_unbounded_window_round_trips_as_zero() {
    let mut forever = task("qm", Band::Qm, 1);
    forever.restart_window_s = 0;
    let regions = [RegionEntry {
        base: 0x2000_0000,
        size: 1024,
        attributes: REGION_READ,
    }];
    let mut buffer = vec![0u8; 512];
    let len = encode(
        &HEADER,
        &[task("s", Band::Safety, 0), forever],
        &[],
        &regions,
        &mut buffer,
    )
    .expect("table fits");
    let table = Table::parse(&buffer[..len]).expect("valid table");
    assert_eq!(table.task(1).map(|entry| entry.restart_window_s), Some(0));
}

/// @relation(SPH-BLD-007, SPH-SUP-004, scope=function, role=Verifies)
#[test]
fn encode_refuses_a_window_beyond_24_bits() {
    let mut wide = task("qm", Band::Qm, 1);
    wide.restart_window_s = MAX_RESTART_WINDOW_S;
    let mut buffer = vec![0u8; 512];
    assert!(
        encode(&HEADER, &[wide], &[], &[], &mut buffer).is_ok(),
        "24 bits fit"
    );
    wide.restart_window_s = MAX_RESTART_WINDOW_S + 1;
    assert_eq!(
        encode(&HEADER, &[wide], &[], &[], &mut buffer),
        Err(EncodeError::RestartWindowTooLarge)
    );
}

/// @relation(SPH-KRN-003, scope=function, role=Verifies)
#[test]
fn structural_defects_are_reported() {
    let good = sample();
    assert_eq!(Table::parse(&good[..10]).err(), Some(ParseError::TooShort));
    assert_eq!(
        Table::parse(&good[..good.len() - 1]).err(),
        Some(ParseError::TooShort)
    );
    let mut long = good.clone();
    long.push(0);
    assert_eq!(Table::parse(&long).err(), Some(ParseError::TooLong));
    let mut magic = good.clone();
    magic[MAGIC_OFFSET] ^= 1;
    assert_eq!(Table::parse(&magic).err(), Some(ParseError::BadMagic));
    let mut version = good.clone();
    version[VERSION_OFFSET] = 3;
    assert_eq!(
        Table::parse(&version).err(),
        Some(ParseError::BadVersion),
        "a table of the previous layout is refused"
    );
    let mut band = good.clone();
    band[HEADER_LEN + BAND_OFFSET] = 7;
    assert_eq!(Table::parse(&band).err(), Some(ParseError::BadBand));
    let mut range = good;
    range[HEADER_LEN + TASK_REGION_COUNT_OFFSET] = 2;
    assert_eq!(Table::parse(&range).err(), Some(ParseError::BadRegionRange));
}

/// @relation(SPH-BLD-007, scope=function, role=Verifies)
#[test]
fn encode_reports_a_short_buffer() {
    let tasks = [task("a", Band::Safety, 0)];
    let mut buffer = vec![0u8; table_len(1, 0, 0) - 1];
    assert_eq!(
        encode(&HEADER, &tasks, &[], &[], &mut buffer),
        Err(EncodeError::BufferTooShort)
    );
}

/// @relation(SPH-BLD-007, scope=function, role=Verifies)
#[test]
fn encode_refuses_more_than_255_records() {
    let regions = vec![
        RegionEntry {
            base: 0,
            size: 32,
            attributes: 0
        };
        256
    ];
    let mut buffer = vec![0u8; 8192];
    assert_eq!(
        encode(&HEADER, &[], &[], &regions, &mut buffer),
        Err(EncodeError::TooManyRecords)
    );
}

/// @relation(SPH-BLD-007, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn band_byte_round_trips_and_rejects_unknown() {
    assert_eq!(Band::from_byte(Band::Safety.to_byte()), Some(Band::Safety));
    assert_eq!(Band::from_byte(Band::Qm.to_byte()), Some(Band::Qm));
    assert_eq!(
        Band::from_byte(Band::Unclaimed.to_byte()),
        Some(Band::Unclaimed)
    );
    assert_eq!(Band::Unclaimed.to_byte(), 2, "the band byte of SPH-BLD-007");
    assert_eq!(Band::from_byte(3), None);
}

/// @relation(SPH-STK-052, scope=function, role=Verifies)
#[test]
fn the_bands_are_ordered_safety_then_qm_then_unclaimed() {
    assert!(Band::Safety.is_above(Band::Qm));
    assert!(Band::Qm.is_above(Band::Unclaimed));
    assert!(Band::Safety.is_above(Band::Unclaimed));
    assert!(!Band::Unclaimed.is_above(Band::Qm));
    assert!(!Band::Qm.is_above(Band::Qm), "a band is not above itself");
}

/// @relation(SPH-BLD-007, SPH-STK-052, scope=function, role=Verifies)
#[test]
fn an_unclaimed_task_record_parses() {
    let tasks = [
        task("supervisor", Band::Safety, 0),
        task("guest", Band::Unclaimed, 1),
    ];
    let mut buffer = vec![0u8; 512];
    let len = encode(
        &HEADER,
        &tasks,
        &[],
        &[RegionEntry {
            base: 0x2000_0000,
            size: 1024,
            attributes: REGION_READ,
        }],
        &mut buffer,
    )
    .expect("table fits");
    let table = Table::parse(&buffer[..len]).expect("a table with an unclaimed task is valid");
    assert_eq!(table.task(1), Some(task("guest", Band::Unclaimed, 1)));
}

/// The bitwise definition of CRC-32C of SPH-BLD-049, written out from the parameters, for the
/// comparison with the table.
fn bitwise_crc32c(bytes: &[u8]) -> u32 {
    let mut state = 0xFFFF_FFFFu32;
    for byte in bytes {
        state ^= u32::from(*byte);
        for _ in 0..8 {
            state = if state & 1 == 1 {
                (state >> 1) ^ 0x82F6_3B78
            } else {
                state >> 1
            };
        }
    }
    state ^ 0xFFFF_FFFF
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn the_crc_of_the_check_string_is_the_value_of_the_specification() {
    assert_eq!(crc32c(b"123456789"), 0xE306_9283);
    assert_eq!(crc32c(b""), 0, "no byte");
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn the_crc_equals_the_bitwise_definition_and_does_not_depend_on_the_parts() {
    let bytes: Vec<u8> = (0..1000u32).map(|i| (i * 7 + i / 3) as u8).collect();
    assert_eq!(crc32c(&bytes), bitwise_crc32c(&bytes));
    for split in [0, 1, 17, 500, 999, 1000] {
        let (first, second) = bytes.split_at(split);
        let state = crc32c_update(crc32c_update(0xFFFF_FFFF, first), second);
        assert_eq!(crc32c_finish(state), crc32c(&bytes), "split at {split}");
    }
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn the_crc_detects_each_one_bit_change() {
    let bytes = [0x5Au8; 64];
    let crc = crc32c(&bytes);
    for bit in 0..bytes.len() * 8 {
        let mut changed = bytes;
        changed[bit / 8] ^= 1 << (bit % 8);
        assert_ne!(crc32c(&changed), crc, "bit {bit}");
    }
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn the_image_part_follows_the_records_and_is_zero_before_the_seal() {
    let bytes = sample();
    let records = records_len(2, 1, 1);
    assert_eq!(bytes.len(), records + 12 + 2 * 8 + 4);
    assert!(bytes[records..].iter().all(|byte| *byte == 0));
    let table = Table::parse(&bytes).expect("valid table");
    assert_eq!(
        table.kernel_image(),
        Some(KernelImage {
            start: 0,
            length: 0,
            crc: 0
        })
    );
    assert_eq!(table.task_image(1), Some(TaskImage { length: 0, crc: 0 }));
    assert_eq!(table.task_image(2), None);
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn the_seal_writes_each_image_record_then_the_crc_of_the_table() {
    let mut bytes = sample();
    let kernel = KernelImage {
        start: 0x0800_0000,
        length: 0x1234,
        crc: 0xAABB_CCDD,
    };
    let tasks = [
        TaskImage {
            length: 0x100,
            crc: 0x1111_1111,
        },
        TaskImage {
            length: 0x200,
            crc: 0x2222_2222,
        },
    ];
    seal(&mut bytes, &kernel, &tasks).expect("the table seals");
    let records = records_len(2, 1, 1);
    let word = |at: usize| &bytes[at..at + 4];
    assert_eq!(
        word(records + KERNEL_START_OFFSET),
        &0x0800_0000u32.to_le_bytes()
    );
    assert_eq!(
        word(records + KERNEL_CRC_OFFSET),
        &0xAABB_CCDDu32.to_le_bytes()
    );
    let second_task = records + KERNEL_IMAGE_LEN + TASK_IMAGE_LEN;
    assert_eq!(
        word(second_task + TASK_IMAGE_LENGTH_OFFSET),
        &0x200u32.to_le_bytes()
    );
    let table = Table::parse(&bytes).expect("a sealed table parses");
    assert_eq!(table.kernel_image(), Some(kernel));
    assert_eq!(table.task_image(0), Some(tasks[0]));
    assert_eq!(table.task_image(1), Some(tasks[1]));
    let end = bytes.len() - 4;
    assert_eq!(table.crc_covered(), &bytes[..end]);
    assert_eq!(table.crc(), Some(crc32c(&bytes[..end])));
    assert_eq!(&bytes[end..], &crc32c(&bytes[..end]).to_le_bytes());
}

/// @relation(SPH-BLD-049, scope=function, role=Verifies)
#[test]
fn the_seal_refuses_a_wrong_task_count_or_a_bad_table() {
    let mut bytes = sample();
    let kernel = KernelImage {
        start: 0,
        length: 4,
        crc: 1,
    };
    let one = [TaskImage { length: 4, crc: 2 }];
    assert_eq!(seal(&mut bytes, &kernel, &one), Err(SealError::TaskCount));
    assert_eq!(bytes, sample(), "a refused seal writes nothing");
    let mut short = sample();
    short.pop();
    assert_eq!(
        seal(&mut short, &kernel, &[one[0], one[0]]),
        Err(SealError::Parse(ParseError::TooShort))
    );
}

/// The header states the task capacity and the interrupt capacity of the build, and each task mask
/// of a task record holds the width of the task capacity (SPH-KRN-088, SPH-BLD-054).
/// @relation(SPH-KRN-088, SPH-BLD-054, scope=function, role=Verifies)
#[test]
fn the_header_states_the_capacities_and_the_masks_take_their_width() {
    let bytes = sample();
    let table = Table::parse(&bytes).expect("sample");
    assert_eq!(table.header().task_capacity, hs_sophron_task::TASK_CAPACITY);
    assert_eq!(
        table.header().interrupt_capacity,
        hs_sophron_task::INTERRUPT_CAPACITY
    );
    assert_eq!(
        POST_MASK_OFFSET - SEND_MASK_OFFSET,
        hs_sophron_task::TASK_MASK_BYTES
    );
    let mut wide = task("wide", Band::Safety, 0);
    wide.region_count = 0;
    wide.send_mask = hs_sophron_task::TaskMask::MAX;
    wide.post_mask = 0b10;
    let mut buffer = vec![0u8; 512];
    let len = encode(&HEADER, &[wide], &[], &[], &mut buffer).expect("table fits");
    let table = Table::parse(&buffer[..len]).expect("valid table");
    assert_eq!(
        table
            .task(0)
            .map(|entry| (entry.send_mask, entry.post_mask)),
        Some((hs_sophron_task::TaskMask::MAX, 0b10)),
        "each bit of the send mask survives, and the post mask stays its own field"
    );
}
