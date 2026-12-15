// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-032, SPH-LIB-DEV-043, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// Bounded model-checking proofs (Kani): each pure function of the core ranges over every value of
// its fixed-size input, not over samples.
use super::*;

/// The decode of a receive object never panics for any header and any 64 data bytes, and a frame
/// that it gives has the length that its data length code gives.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(73)]
fn decode_object_never_panics() {
    let header: [u8; HEADER_BYTES] = kani::any();
    let data: [u8; MAX_DATA] = kani::any();
    let available: usize = kani::any();
    kani::assume(available <= MAX_DATA);
    if let Some(frame) = decode_object(&header, &data[..available]) {
        assert!(frame.len() <= MAX_DATA);
        assert_eq!(
            usize::from(length_of(header[4], frame.is_fd())),
            frame.len()
        );
    }
}

/// The map from a data length code to a length is total: each byte gives a length of the CAN FD
/// table, and a classic frame has at most 8 bytes.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(17)]
fn length_of_is_total() {
    let dlc: u8 = kani::any();
    let fd: bool = kani::any();
    let length = length_of(dlc, fd);
    assert!(FD_LENGTHS.contains(&length));
    if !fd {
        assert!(length <= 8);
    }
}

/// Each length that has a data length code maps back to itself.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(17)]
fn dlc_of_and_length_of_agree() {
    let length: u8 = kani::any();
    if let Some(dlc) = dlc_of(length) {
        assert!(dlc < 16);
        assert_eq!(length_of(dlc, true), length);
    }
}

/// The instruction header gives back each command and each 12-bit address.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
fn instruction_round_trips() {
    let command: u8 = kani::any();
    let address: u16 = kani::any();
    kani::assume(command < 16 && address <= ADDRESS_MAX);
    assert_eq!(
        decode_instruction(instruction(command, address)),
        (command, address)
    );
}

/// A bit timing that encodes into C1NBTCFG or C1DBTCFG decodes back to itself, and its arithmetic
/// never panics.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
fn bit_timing_round_trips() {
    let timing: BitTiming = kani::any();
    let clock_hz: u32 = kani::any();
    let _ = timing.bit_rate(clock_hz);
    let _ = timing.sample_point_permille();
    if let Some(value) = timing.nbtcfg() {
        assert_eq!(BitTiming::from_register(value), timing);
    }
    if let Some(value) = timing.dbtcfg() {
        assert_eq!(BitTiming::from_register(value), timing);
    }
}

/// The error state is Configuration exactly when OPMOD reports Configuration mode. In each other
/// mode it is bus-off exactly when TXBO is 1 or TEC is 255, and error active only when no passive
/// bit is set.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
fn error_state_follows_trec() {
    let c1con: u32 = kani::any();
    let trec: u32 = kani::any();
    let status = BusStatus::from_registers(c1con, trec);
    let configuration = Mode::of_c1con(c1con) == Mode::Configuration;
    assert_eq!(status.state() == ErrorState::Configuration, configuration);
    assert_eq!(status.bus_off, (trec & C1TREC_TEC_MASK) == C1TREC_TEC_MASK);
    if !configuration {
        let bus_off = trec & C1TREC_TXBO != 0 || (trec & C1TREC_TEC_MASK) == C1TREC_TEC_MASK;
        assert_eq!(status.state() == ErrorState::BusOff, bus_off);
    }
    if status.state() == ErrorState::Active {
        assert_eq!(trec & (C1TREC_TXBP | C1TREC_RXBP), 0);
    }
}

/// An object address that the user address gives lies wholly in the RAM.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
fn object_address_stays_in_the_ram() {
    let user_address: u32 = kani::any();
    let bytes: usize = kani::any();
    if let Some(address) = object_address(user_address, bytes) {
        assert!(address >= RAM_BASE);
        assert!(usize::from(address) + bytes <= usize::from(RAM_END));
    }
}

/// The mode bits round-trip for each mode.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
fn mode_bits_round_trip() {
    let mode: Mode = kani::any();
    assert!(mode.bits() < 8);
    assert_eq!(Mode::from_bits(mode.bits()), mode);
}

/// A classic frame with any identifier and any 8 bytes survives the encode of its transmit
/// object and the decode of the object.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(73)]
fn classic_object_round_trips() {
    let raw: u32 = kani::any();
    let extended: bool = kani::any();
    let data: [u8; MAX_CLASSIC_DATA] = kani::any();
    let id = if extended {
        Id::extended(raw)
    } else {
        Id::standard(raw)
    };
    let Some(id) = id else {
        return;
    };
    let Some(frame) = Frame::classic(id, &data) else {
        return;
    };
    let mut object = [0u8; MAX_OBJECT_BYTES];
    let bytes = encode_object(&frame, &mut object);
    assert_eq!(bytes, HEADER_BYTES + MAX_CLASSIC_DATA);
    let (header, body) = object.split_at(HEADER_BYTES);
    let header: [u8; HEADER_BYTES] = [
        header[0], header[1], header[2], header[3], header[4], header[5], header[6], header[7],
    ];
    assert_eq!(decode_object(&header, body), Some(frame));
}

/// For each plan, the read-back list never panics, and each expected value lies inside its compare
/// mask. A register that holds the written value then always passes the read-back and the health
/// check, whatever the bits that the controller changes by itself.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(13)]
fn written_values_lie_inside_their_masks() {
    let plan: Plan = kani::any();
    let noise: u32 = kani::any();
    for written in plan.written() {
        assert_eq!(written.value & written.mask, written.value);
        let held = written.value | (noise & !written.mask);
        assert_eq!(held & written.mask, written.value);
    }
}

/// The SPI CRC never panics for any input of up to 8 bytes, and an update over two parts gives the
/// CRC of the whole.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(9)]
fn crc16_never_panics_and_composes() {
    let data: [u8; 8] = kani::any();
    let length: usize = kani::any();
    let split: usize = kani::any();
    kani::assume(length <= data.len() && split <= length);
    let whole = crc16(&data[..length]);
    assert_eq!(
        crc16_update(crc16(&data[..split]), &data[split..length]),
        whole
    );
}

/// The SPI CRC gives the check value 0xAEE7 of CRC-16 with the polynomial 0x8005, the start value
/// 0xFFFF, no reflection and no final XOR.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[kani::proof]
#[kani::unwind(10)]
fn crc16_matches_the_check_value() {
    assert_eq!(crc16(b"123456789"), 0xAEE7);
}

/// The header of a CRC instruction never panics, and its length field gives back the bytes of the
/// transfer: bytes for a register and 4-byte words for the RAM.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[kani::proof]
fn crc_header_counts_the_transfer() {
    let command: u8 = kani::any();
    let address: u16 = kani::any();
    let bytes: usize = kani::any();
    kani::assume(command < 16 && address <= ADDRESS_MAX);
    if let Some([first, low, length]) = crc_header(command, address, bytes) {
        assert_eq!(decode_instruction([first, low]), (command, address));
        let words = (RAM_BASE..RAM_END).contains(&address);
        let counted = if words {
            usize::from(length) * 4
        } else {
            usize::from(length)
        };
        assert_eq!(counted, bytes);
    }
}
