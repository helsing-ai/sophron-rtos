// @relation(SPH-DRV-STM32L4-010, SPH-DRV-STM32L4-014, SPH-DRV-STM32L4-015, SPH-DRV-STM32L4-017, SPH-DRV-STM32L4-023, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the encoding of the frames and the filter in the mailbox and filter registers.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::integer_division,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]
use super::*;

/// The 29-bit identifier sits in bits 31:3 of CAN_TIxR: EXID[28:18] in bits 31:21 and EXID[17:0]
/// in bits 20:3, with IDE = 1 in bit 2, RTR = 0 in bit 1 and TXRQ in bit 0.
///
/// @relation(SPH-DRV-STM32L4-017, SPH-DRV-STM32L4-001, scope=function, role=Verifies)
#[test]
fn the_identifier_word_holds_the_29_bit_identifier_with_ide_and_no_rtr() {
    let frame = Frame::new(0x1ABC_DEF5, &[]).expect("a 29-bit identifier");
    assert_eq!(frame.identifier_word(), (0x1ABC_DEF5 << 3) | 0b100);
    let highest = Frame::new(MAX_ID, &[]).expect("the highest identifier");
    assert_eq!(highest.identifier_word(), 0xFFFF_FFFC);
    let lowest = Frame::new(0, &[]).expect("identifier zero");
    assert_eq!(lowest.identifier_word(), 0b100);
}

/// The DLC is the length, and the data words hold byte 0 in bits 7:0 of CAN_TDLxR and byte 4 in
/// bits 7:0 of CAN_TDHxR. The bytes after the length are zero.
///
/// @relation(SPH-DRV-STM32L4-017, scope=function, role=Verifies)
#[test]
fn the_length_and_data_words_follow_the_byte_order_of_the_mailbox() {
    let frame = Frame::new(0x10, &[1, 2, 3, 4, 5, 6, 7, 8]).expect("eight bytes");
    assert_eq!(frame.length_word(), 8);
    assert_eq!(frame.data_words(), (0x0403_0201, 0x0807_0605));
    let short = Frame::new(0x10, &[0xAA, 0xBB, 0xCC]).expect("three bytes");
    assert_eq!(short.length_word(), 3);
    assert_eq!(short.data_words(), (0x00CC_BBAA, 0));
    assert_eq!(short.data(), &[0xAA, 0xBB, 0xCC]);
    assert_eq!(short.bytes(), &[0xAA, 0xBB, 0xCC, 0, 0, 0, 0, 0]);
    let empty = Frame::new(0x10, &[]).expect("no byte");
    assert_eq!(empty.length_word(), 0);
    assert_eq!(empty.data(), &[] as &[u8]);
}

/// A frame refuses an identifier above 29 bits and more than eight bytes.
///
/// @relation(SPH-DRV-STM32L4-017, SPH-DRV-STM32L4-001, scope=function, role=Verifies)
#[test]
fn a_frame_refuses_a_wide_identifier_and_more_than_eight_bytes() {
    assert_eq!(Frame::new(MAX_ID + 1, &[]), None);
    assert_eq!(Frame::new(u32::MAX, &[]), None);
    assert_eq!(Frame::new(0, &[0; 9]), None);
    assert!(Frame::new(0, &[0; 8]).is_some());
}

/// A received extended data frame gives its identifier, its length and its data; the bytes after
/// the length are zero whatever the mailbox holds, and the TIME and FMI fields have no effect.
///
/// @relation(SPH-DRV-STM32L4-014, SPH-DRV-STM32L4-023, scope=function, role=Verifies)
#[test]
fn a_received_frame_gives_the_identifier_the_length_and_zero_after_it() {
    let identifier = (0x0C00_7E01 << 3) | 0b100;
    let length = (0xBEEF << 16) | (0x2A << 8) | 5;
    let frame = Frame::from_mailbox(identifier, length, 0x4433_2211, 0xEEEE_EE55)
        .expect("an extended data frame");
    assert_eq!(frame.id(), 0x0C00_7E01);
    assert_eq!(frame.data(), &[0x11, 0x22, 0x33, 0x44, 0x55]);
    assert_eq!(frame.bytes(), &[0x11, 0x22, 0x33, 0x44, 0x55, 0, 0, 0]);
}

/// A DLC of 9 to 15 gives eight bytes.
///
/// @relation(SPH-DRV-STM32L4-014, SPH-DRV-STM32L4-001, scope=function, role=Verifies)
#[test]
fn a_dlc_above_eight_gives_eight_bytes() {
    let identifier = (0x123 << 3) | 0b100;
    for dlc in 9..=15 {
        let frame = Frame::from_mailbox(identifier, dlc, 0x0403_0201, 0x0807_0605)
            .expect("an extended data frame");
        assert_eq!(frame.data(), &[1, 2, 3, 4, 5, 6, 7, 8], "DLC {dlc}");
    }
}

/// A received standard frame or remote frame gives no frame.
///
/// @relation(SPH-DRV-STM32L4-015, scope=function, role=Verifies)
#[test]
fn a_received_standard_or_remote_frame_gives_no_frame() {
    let standard = 0x123 << 21;
    assert_eq!(Frame::from_mailbox(standard, 1, 0, 0), None);
    let remote = (0x123 << 3) | 0b110;
    assert_eq!(Frame::from_mailbox(remote, 0, 0, 0), None);
    let standard_remote = (0x123 << 21) | 0b010;
    assert_eq!(Frame::from_mailbox(standard_remote, 0, 0, 0), None);
}

/// The filter registers hold the identifier and the mask at the place of CAN_RIxR, and the mask
/// always requires IDE = 1 and RTR = 0.
///
/// @relation(SPH-DRV-STM32L4-010, scope=function, role=Verifies)
#[test]
fn the_filter_registers_require_ide_and_no_rtr() {
    assert_eq!(Filter::ALL.registers(), Some((0b100, 0b110)));
    let filter = Filter {
        id: 0x0000_FC80,
        mask: 0x0000_FF80,
    };
    assert_eq!(
        filter.registers(),
        Some(((0x0000_FC80 << 3) | 0b100, (0x0000_FF80 << 3) | 0b110))
    );
}

/// A filter refuses an identifier or a mask above 29 bits.
///
/// @relation(SPH-DRV-STM32L4-003, scope=function, role=Verifies)
#[test]
fn a_filter_refuses_a_wide_identifier_or_mask() {
    let wide_id = Filter {
        id: MAX_ID + 1,
        mask: 0,
    };
    let wide_mask = Filter {
        id: 0,
        mask: MAX_ID + 1,
    };
    assert_eq!(wide_id.registers(), None);
    assert_eq!(wide_mask.registers(), None);
    let full = Filter {
        id: MAX_ID,
        mask: MAX_ID,
    };
    assert_eq!(full.registers(), Some((0xFFFF_FFFC, 0xFFFF_FFFE)));
}
