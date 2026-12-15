// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-042, SPH-LIB-DEV-043, SPH-LIB-DEV-044, SPH-LIB-DEV-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
#![allow(
    clippy::cognitive_complexity,
    reason = "test code; a test checks each register word of a sequence in turn"
)]
use super::*;
use embedded_hal::spi::{ErrorKind, ErrorType};
use embedded_hal_mock::eh1::delay::{CheckedDelay, NoopDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::spi::{Mock as SpiMock, Transaction as SpiTx};

/// The C1CON word that the bring-up writes: Configuration mode, STEF, ESIGM, RTXAT, WFT = 11,
/// WAKFIL, PXEDIS and ISOCRCEN.
const C1CON_WRITTEN: u32 = 0x040B_0760;
/// The C1CON value that Configuration mode reports after the configuration.
const C1CON_HELD: u32 = 0x048B_0760;
/// The C1CON word of the request of Normal CAN FD mode after the configuration.
const C1CON_REQUEST_NORMAL: u32 = 0x008B_0760;
/// The C1CON value that Normal CAN FD mode reports after the bring-up.
const C1CON_NORMAL: u32 = 0x000B_0760;
/// The C1CON value that Configuration mode reports after a reset.
const C1CON_CONFIG: u32 = 0x0498_0760;
/// The OSC value after a reset with a stable oscillator: OSCRDY and CLKODIV = 11.
const OSC_RESET_VALUE: u32 = 0x0000_0460;

fn read(address: u16, value: u32) -> Vec<SpiTx<u8>> {
    read_ram(address, value.to_le_bytes().to_vec())
}

/// The transfers of one READ_CRC of `data` at `address`, with the CRC that the device gives.
fn read_crc(address: u16, data: Vec<u8>, crc: u16) -> Vec<SpiTx<u8>> {
    let header = crc_header(CMD_READ_CRC, address, data.len()).expect("a CRC header");
    vec![
        SpiTx::transaction_start(),
        SpiTx::write_vec(header.to_vec()),
        SpiTx::read_vec(data),
        SpiTx::read_vec(crc.to_be_bytes().to_vec()),
        SpiTx::transaction_end(),
    ]
}

/// The CRC of a READ_CRC or WRITE_CRC of `data` at `address`.
fn crc_of(command: u8, address: u16, data: &[u8]) -> u16 {
    let header = crc_header(command, address, data.len()).expect("a CRC header");
    crc16_update(crc16(&header), data)
}

/// The read of the CRC register after each write, with no flag set.
fn crc_clean() -> Vec<SpiTx<u8>> {
    let data = 0u32.to_le_bytes().to_vec();
    let crc = crc_of(CMD_READ_CRC, CRC, &data);
    read_crc(CRC, data, crc)
}

fn write(address: u16, value: u32) -> Vec<SpiTx<u8>> {
    write_ram(address, value.to_le_bytes().to_vec())
}

/// The transfers of one WRITE_SAFE of one byte, then the read of the CRC register.
fn write_byte(address: u16, value: u8) -> Vec<SpiTx<u8>> {
    let header = instruction(CMD_WRITE_SAFE, address);
    let crc = crc16_update(crc16(&header), &[value]).to_be_bytes();
    let mut t = write_bytes(vec![header[0], header[1], value, crc[0], crc[1]]);
    t.extend(crc_clean());
    t
}

fn write_bytes(bytes: Vec<u8>) -> Vec<SpiTx<u8>> {
    vec![
        SpiTx::transaction_start(),
        SpiTx::write_vec(bytes),
        SpiTx::transaction_end(),
    ]
}

fn read_ram(address: u16, data: Vec<u8>) -> Vec<SpiTx<u8>> {
    let crc = crc_of(CMD_READ_CRC, address, &data);
    read_crc(address, data, crc)
}

/// The transfers of one WRITE_CRC of `data` at `address`, without the read of the CRC register.
fn write_crc(address: u16, data: Vec<u8>) -> Vec<SpiTx<u8>> {
    let header = crc_header(CMD_WRITE_CRC, address, data.len()).expect("a CRC header");
    let crc = crc_of(CMD_WRITE_CRC, address, &data);
    vec![
        SpiTx::transaction_start(),
        SpiTx::write_vec(header.to_vec()),
        SpiTx::write_vec(data),
        SpiTx::write_vec(crc.to_be_bytes().to_vec()),
        SpiTx::transaction_end(),
    ]
}

/// The transfers of one WRITE_CRC of `data` at `address`, then the read of the CRC register.
fn write_ram(address: u16, data: Vec<u8>) -> Vec<SpiTx<u8>> {
    let mut t = write_crc(address, data);
    t.extend(crc_clean());
    t
}

fn classic_500k() -> Config {
    Config::classic_40mhz(500).expect("the 500 kbit/s preset")
}

/// The RESET instruction alone.
fn reset_instruction() -> Vec<SpiTx<u8>> {
    write_bytes(vec![0x00, 0x00])
}

/// The transfers of the reset of a controller in Configuration mode that holds `c1con`: the
/// request of Configuration mode, its first poll, and RESET.
fn reset_from(c1con: u32) -> Vec<SpiTx<u8>> {
    let mut t = read(C1CON, c1con);
    t.extend(write(
        C1CON,
        (c1con & !C1CON_REQOP_MASK) | C1CON_REQOP_CONFIGURATION,
    ));
    t.extend(read(C1CON, c1con));
    t.extend(reset_instruction());
    t
}

/// The transfers of the reset of a controller that holds its reset values.
fn reset_transfers() -> Vec<SpiTx<u8>> {
    reset_from(C1CON_CONFIG)
}

/// The DEVID value of the tests: ID 0, revision 0.
const DEVID_VALUE: u32 = 0x0000_0000;

/// The reads of the identity check of a part that holds its reset values.
fn identity_reads() -> Vec<SpiTx<u8>> {
    let mut t = read(OSC, OSC_RESET_VALUE);
    t.extend(read(C1CON, C1CON_CONFIG));
    t.extend(read(DEVID, DEVID_VALUE));
    t
}

/// The transfers of the reset, the oscillator poll and the identity check of a part that holds
/// its reset values.
fn identity() -> Vec<SpiTx<u8>> {
    let mut t = reset_transfers();
    t.extend(read(OSC, OSC_RESET_VALUE));
    t.extend(identity_reads());
    t
}

/// The writes of the configuration, from the write of C1CON to the write of C1INT.
fn configure_writes() -> Vec<SpiTx<u8>> {
    let mut t = write(C1CON, C1CON_WRITTEN);
    // One byte to byte 3 of IOCON: INTOD, PM1 and PM0.
    t.extend(write_byte(IOCON + 3, 0x43));
    t.extend(write(C1NBTCFG, 0x030F_0202));
    t.extend(write(C1DBTCFG, 0x030F_0202));
    t.extend(write(C1TDC, 0));
    t.extend(write(C1TEFCON, 0x0600_0001));
    t.extend(write(C1FIFOCON2, 0x0600_0080));
    t.extend(write(C1FIFOCON1, 0x1F00_0001));
    t.extend(write(C1FLTOBJ0, 0));
    t.extend(write(C1MASK0, 0));
    t.extend(write(C1FLTCON0, 0x0000_0081));
    // ECCEN, SECIE and DEDIE before the RAM clear, so that each RAM word gets its parity.
    t.extend(write(ECCCON, 0x0000_0007));
    for address in (0x400u16..0xC00).step_by(64) {
        t.extend(write_ram(address, vec![0; 64]));
    }
    t.extend(write(C1BDIAG0, 0));
    t.extend(write(C1BDIAG1, 0));
    t.extend(write(C1INT, 0x001A_0000));
    t
}

/// The transfers of the request of Normal CAN FD mode after the read-back.
fn request_normal() -> Vec<SpiTx<u8>> {
    let mut t = read(C1CON, C1CON_HELD);
    t.extend(write(C1CON, C1CON_REQUEST_NORMAL));
    t
}

/// The transfers of the bring-up from the reset to the request of Normal CAN FD mode.
fn bring_up() -> Vec<SpiTx<u8>> {
    let mut t = identity();
    t.extend(configure_writes());
    t.extend(held(C1CON_HELD));
    t.extend(request_normal());
    t
}

/// The values that the controller holds in the registers of the read-back after the bring-up,
/// with `c1con` in C1CON.
fn held_values(c1con: u32) -> [(u16, u32); WRITTEN_REGISTERS] {
    [
        (C1CON, c1con),
        (IOCON, 0x4300_0003),
        (C1NBTCFG, 0x030F_0202),
        (C1DBTCFG, 0x030F_0202),
        (C1TEFCON, 0x0600_0001),
        (C1FIFOCON2, 0x0600_0080),
        (C1FIFOCON1, 0x1F00_0001),
        (C1FLTOBJ0, 0),
        (C1MASK0, 0),
        (C1FLTCON0, 0x0000_0081),
        (ECCCON, 0x0000_0007),
        (C1INT, 0x001A_0000),
    ]
}

/// The reads of a health check of a controller that holds the configuration, in the mode that
/// `c1con` reports, and whose RAM reports no error.
fn health_reads(c1con: u32) -> Vec<SpiTx<u8>> {
    let mut t = read(C1CON, c1con);
    t.extend(held(c1con));
    t.extend(read(ECCSTAT, 0));
    t
}

/// The reads of the read-back, or of the health check, of a controller that holds the
/// configuration.
fn held(c1con: u32) -> Vec<SpiTx<u8>> {
    held_values(c1con)
        .into_iter()
        .flat_map(|(address, value)| read(address, value))
        .collect()
}

/// The transfers of the bring-up up to the read-back, with `values` in the read-back. A test
/// gives a value that differs to see the error.
fn bring_up_until_read_back(values: &[(u16, u32)]) -> Vec<SpiTx<u8>> {
    let mut t = identity();
    t.extend(configure_writes());
    for &(address, value) in values {
        t.extend(read(address, value));
    }
    t
}

/// A driver after a bring-up that ended in Normal CAN FD mode, on a mock that then expects
/// `after`.
fn started(after: Vec<SpiTx<u8>>) -> Mcp2518fd<SpiMock<u8>> {
    let mut t = bring_up();
    t.extend(read(C1CON, C1CON_NORMAL));
    t.extend(after);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.start(&mut NoopDelay::new()).expect("the bring-up");
    driver
}

/// A delay that adds up each wait, so that a test can compare the sum with the documented worst
/// case.
#[derive(Default)]
struct Summing {
    ns: u64,
}

impl DelayNs for Summing {
    fn delay_ns(&mut self, ns: u32) {
        self.ns += u64::from(ns);
    }
}

/// A SPI device whose every transfer fails.
struct Broken;

impl ErrorType for Broken {
    type Error = ErrorKind;
}

impl SpiDevice for Broken {
    fn transaction(&mut self, _: &mut [Operation<'_, u8>]) -> Result<(), ErrorKind> {
        Err(ErrorKind::Other)
    }
}

/// Each preset of the C++ driver gives its C1NBTCFG value: 1000, 500, 250 and 125 kbit/s from
/// 40 MHz.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn presets_give_the_register_values_of_the_cpp_driver() {
    for (kbit_s, register) in [
        (1000, 0x010F_0202),
        (500, 0x030F_0202),
        (250, 0x070F_0202),
        (125, 0x0F0F_0202),
    ] {
        let timing = BitTiming::preset_40mhz(kbit_s).expect("a preset");
        assert_eq!(timing.nbtcfg(), Some(register), "{kbit_s} kbit/s");
        assert_eq!(timing.dbtcfg(), Some(register), "{kbit_s} kbit/s");
        assert_eq!(BitTiming::from_register(register), timing);
    }
}

/// The fields of each preset give back the bit rate from 40 MHz, with 20 time quanta in a bit.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn preset_fields_give_back_the_bit_rate() {
    for kbit_s in [125, 250, 500, 1000] {
        let timing = BitTiming::preset_40mhz(kbit_s).expect("a preset");
        assert_eq!(timing.quanta(), Some(20));
        assert_eq!(timing.bit_rate(40_000_000), Some(kbit_s * 1000));
    }
}

/// A bit rate without a preset gives no timing.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn bit_rate_without_a_preset_gives_none() {
    for kbit_s in [100, 333, 0, 2000] {
        assert_eq!(BitTiming::preset_40mhz(kbit_s), None, "{kbit_s} kbit/s");
        assert_eq!(Config::classic_40mhz(kbit_s), None, "{kbit_s} kbit/s");
    }
}

/// Each preset puts the sample point at 85 %.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn presets_sample_at_85_percent() {
    for kbit_s in [125, 250, 500, 1000] {
        let timing = BitTiming::preset_40mhz(kbit_s).expect("a preset");
        assert_eq!(timing.sample_point_permille(), Some(850), "{kbit_s} kbit/s");
    }
}

/// The FSIZE field is at bits 28:24: a FIFO of 32 objects gives 0x1F00_0000 and one of 8 objects
/// gives 0x0700_0000.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn fifo_size_field_is_at_bit_24() {
    let mut config = classic_500k();
    config.rx.depth = 32;
    config.tx.depth = 8;
    let plan = config.plan().expect("a valid configuration");
    assert_eq!(plan.rx_fifocon & 0x1F00_0000, 0x1F00_0000);
    assert_eq!(plan.tx_fifocon & 0x1F00_0000, 0x0700_0000);
}

/// A caller timing encodes each length less one, and a field that is too long or zero gives no
/// register value.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn caller_timing_encodes_or_rejects_each_field() {
    let data = BitTiming {
        prescaler: 1,
        segment1: 31,
        segment2: 8,
        jump_width: 8,
    };
    assert_eq!(data.dbtcfg(), Some(0x001E_0707));
    assert_eq!(data.bit_rate(40_000_000), Some(1_000_000));
    assert_eq!(
        BitTiming {
            segment1: 33,
            ..data
        }
        .dbtcfg(),
        None
    );
    assert_eq!(
        BitTiming {
            segment1: 33,
            ..data
        }
        .nbtcfg(),
        Some(0x0020_0707)
    );
    assert_eq!(
        BitTiming {
            prescaler: 0,
            ..data
        }
        .nbtcfg(),
        None
    );
    assert_eq!(
        BitTiming {
            prescaler: 257,
            ..data
        }
        .nbtcfg(),
        None
    );
    assert_eq!(
        BitTiming {
            jump_width: 9,
            ..data
        }
        .nbtcfg(),
        None
    );
    assert_eq!(
        BitTiming {
            prescaler: 0,
            ..data
        }
        .bit_rate(40_000_000),
        None
    );
}

/// The transmitter delay compensation is automatic above a data bit rate of 1 Mbit/s, with TDCO =
/// prescaler x segment 1 of the data timing in system clocks. At 1 Mbit/s and below it is off.
/// A TDCO above 63 does not fit its field, and a zero clock gives no bit rate: both are refused.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn delay_compensation_follows_the_data_bit_rate() {
    let mut config = classic_500k();
    assert_eq!(config.clock_hz, 40_000_000);
    assert_eq!(config.plan().expect("a plan").tdc, 0);
    config.data = BitTiming::preset_40mhz(1000).expect("a preset");
    assert_eq!(config.plan().expect("a plan").tdc, 0);
    // 2 Mbit/s: 1 + 15 + 4 time quanta of one system clock each.
    config.data = BitTiming {
        prescaler: 1,
        segment1: 15,
        segment2: 4,
        jump_width: 4,
    };
    assert_eq!(config.data.bit_rate(config.clock_hz), Some(2_000_000));
    assert_eq!(config.plan().expect("a plan").tdc, 0x0002_0F00);
    // 5 Mbit/s with a prescaler of 2: 1 + 2 + 1 time quanta, TDCO = 4.
    config.data = BitTiming {
        prescaler: 2,
        segment1: 2,
        segment2: 1,
        jump_width: 1,
    };
    assert_eq!(config.plan().expect("a plan").tdc, 0x0002_0400);
    let mut fast = config;
    fast.clock_hz = 400_000_000;
    fast.data = BitTiming {
        prescaler: 4,
        segment1: 20,
        segment2: 4,
        jump_width: 4,
    };
    assert_eq!(fast.plan(), Err(ConfigError::Timing));
    let mut stopped = config;
    stopped.clock_hz = 0;
    assert_eq!(stopped.plan(), Err(ConfigError::Timing));
}

/// The bring-up writes C1TDC from the plan.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn bring_up_writes_the_delay_compensation_of_the_plan() {
    let mut config = classic_500k();
    config.data = BitTiming {
        prescaler: 1,
        segment1: 15,
        segment2: 4,
        jump_width: 4,
    };
    let mut t = identity();
    let mut writes = configure_writes();
    let position = |part: &[SpiTx<u8>], all: &[SpiTx<u8>]| {
        all.windows(part.len())
            .position(|w| w == part)
            .expect("the transfers are in the bring-up")
    };
    let dbtcfg = write(C1DBTCFG, 0x030F_0202);
    let at = position(&dbtcfg, &writes);
    writes.splice(at..at + dbtcfg.len(), write(C1DBTCFG, 0x000E_0303));
    let tdc = write(C1TDC, 0);
    let at = position(&tdc, &writes);
    writes.splice(at..at + tdc.len(), write(C1TDC, 0x0002_0F00));
    t.extend(writes);
    let mut values = held_values(C1CON_HELD);
    values[3].1 = 0x000E_0303;
    for (address, value) in values {
        t.extend(read(address, value));
    }
    t.extend(request_normal());
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), config);
    driver.start(&mut NoopDelay::new()).expect("the bring-up");
    driver.release().done();
}

/// The filter is a caller choice: accept each frame (the default), only standard frames, or only
/// extended frames. MIDE = 0 matches both kinds; MIDE = 1 matches the kind that EXIDE gives. The
/// mask of each identifier bit is 0, so each identifier of the kind matches.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn filter_follows_the_choice_of_the_caller() {
    assert_eq!(classic_500k().filter, Filter::All);
    assert_eq!(Filter::default(), Filter::All);
    for (filter, fltobj, mask) in [
        (Filter::All, 0, 0),
        (Filter::Standard, 0, 0x4000_0000),
        (Filter::Extended, 0x4000_0000, 0x4000_0000),
    ] {
        let mut config = classic_500k();
        config.filter = filter;
        let plan = config.plan().expect("a plan");
        assert_eq!((plan.fltobj, plan.mask), (fltobj, mask), "{filter:?}");
        let written = plan.written();
        assert!(written
            .iter()
            .any(|w| w.register == C1FLTOBJ0 && w.value == fltobj && w.mask == u32::MAX));
        assert!(written
            .iter()
            .any(|w| w.register == C1MASK0 && w.value == mask && w.mask == u32::MAX));
    }
}

/// A configuration whose FIFOs do not fit the RAM, or whose depth is zero, is rejected before any
/// transfer.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn configuration_that_does_not_fit_is_rejected_without_bus_traffic() {
    let mut config = classic_500k();
    config.rx.payload = Payload::Bytes64;
    assert_eq!(config.plan(), Err(ConfigError::Layout));
    let mut zero = classic_500k();
    zero.tx.depth = 0;
    assert_eq!(zero.plan(), Err(ConfigError::Layout));
    let mut driver = Mcp2518fd::new(SpiMock::new(&[]), config);
    assert_eq!(
        driver.start(&mut NoopDelay::new()),
        Err(Error::Config(ConfigError::Layout))
    );
    driver.release().done();
}

/// The instruction header holds the command in bits 7:4 and the 12-bit address after it.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn instruction_header_holds_command_and_address() {
    assert_eq!(instruction(CMD_READ, OSC), [0x3E, 0x00]);
    assert_eq!(instruction(CMD_WRITE, C1FIFOCON1 + 1), [0x20, 0x5D]);
    assert_eq!(instruction(CMD_RESET, 0), [0x00, 0x00]);
    assert_eq!(decode_instruction([0x3E, 0x04]), (CMD_READ, IOCON));
}

/// The SPI CRC is the CRC-16 with the polynomial 0x8005, the start value 0xFFFF, no reflection
/// and no final XOR: its check value for the ASCII bytes `123456789` is 0xAEE7. An update over
/// two parts gives the CRC of the whole.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[test]
fn spi_crc_gives_the_check_value() {
    assert_eq!(crc16(b"123456789"), 0xAEE7);
    assert_eq!(crc16(&[]), CRC_INIT);
    assert_eq!(crc16_update(crc16(b"1234"), b"56789"), 0xAEE7);
    // The table of the Linux driver gives 0xFF00 ^ table[0xFE] = 0xFF00 ^ 0x8207 for the byte 1.
    assert_eq!(crc16(&[0x01]), 0x7D07);
}

/// The header of a CRC instruction holds the command, the address and the length: the number of
/// bytes for a register, and the number of 4-byte words for the RAM. A length that the field
/// cannot hold, and a RAM transfer that is not whole words, give no header.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[test]
fn crc_header_counts_bytes_for_registers_and_words_for_the_ram() {
    assert_eq!(crc_header(CMD_READ_CRC, OSC, 4), Some([0xBE, 0x00, 4]));
    assert_eq!(crc_header(CMD_WRITE_CRC, C1INT, 2), Some([0xA0, 0x1C, 2]));
    assert_eq!(crc_header(CMD_READ_CRC, 0x438, 16), Some([0xB4, 0x38, 4]));
    assert_eq!(
        crc_header(CMD_WRITE_CRC, RAM_BASE, 1020),
        Some([0xA4, 0x00, 255])
    );
    assert_eq!(crc_header(CMD_WRITE_CRC, RAM_BASE, 1024), None);
    assert_eq!(crc_header(CMD_READ_CRC, RAM_BASE, 6), None);
    assert_eq!(crc_header(CMD_READ_CRC, C1CON, 256), None);
    assert_eq!(
        crc_header(CMD_READ_CRC, C1CON, 255),
        Some([0xB0, 0x00, 255])
    );
}

/// Each access goes on the bus in the CRC framing of the data sheet, with the CRC computed apart
/// from the driver: READ_CRC of OSC, WRITE_SAFE of byte 3 of IOCON, and WRITE_CRC of the two flag
/// bytes of C1INT, each write followed by a READ_CRC of the CRC register.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[test]
fn accesses_use_the_crc_instructions() {
    let crc_register = vec![
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![0xBE, 0x08, 0x04]),
        SpiTx::read_vec(vec![0, 0, 0, 0]),
        SpiTx::read_vec(
            crc16(&[0xBE, 0x08, 0x04, 0, 0, 0, 0])
                .to_be_bytes()
                .to_vec(),
        ),
        SpiTx::transaction_end(),
    ];
    let mut t = vec![
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![0xBE, 0x00, 0x04]),
        SpiTx::read_vec(vec![0x60, 0x04, 0x00, 0x00]),
        SpiTx::read_vec(vec![0x6C, 0x41]),
        SpiTx::transaction_end(),
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![0xB0, 0x00, 0x04]),
        SpiTx::read_vec(C1CON_CONFIG.to_le_bytes().to_vec()),
        SpiTx::read_vec(
            crc16_update(crc16(&[0xB0, 0x00, 0x04]), &C1CON_CONFIG.to_le_bytes())
                .to_be_bytes()
                .to_vec(),
        ),
        SpiTx::transaction_end(),
    ];
    t.extend(read(DEVID, DEVID_VALUE));
    t.extend([
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![0xA0, 0x1C, 0x02]),
        SpiTx::write_vec(vec![0x17, 0xDF]),
        SpiTx::write_vec(
            crc_of(CMD_WRITE_CRC, C1INT, &[0x17, 0xDF])
                .to_be_bytes()
                .to_vec(),
        ),
        SpiTx::transaction_end(),
    ]);
    t.extend(crc_register.clone());
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.check_identity().expect("the identity");
    driver
        .clear_interrupt_flags(C1INT_MODIF | C1INT_CERRIF)
        .expect("a clear");
    driver.release().done();

    let mut t = write_bytes(vec![0xCE, 0x07, 0x43, 0x12, 0x52]);
    t.extend(crc_register);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.write_byte(IOCON + 3, 0x43).expect("a safe write");
    driver.release().done();
}

/// A read whose CRC does not match is read again one time, and the second read gives the value.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[test]
fn read_with_a_crc_mismatch_is_read_again() {
    let value = C1CON_NORMAL.to_le_bytes().to_vec();
    let good = crc_of(CMD_READ_CRC, C1CON, &value);
    let mut t = read_crc(C1CON, value.clone(), good ^ 0x0001);
    t.extend(read_crc(C1CON, value, good));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.mode(), Ok(Mode::NormalFd));
    driver.release().done();
}

/// A second CRC mismatch gives [`Error::ReadCrc`] with the address, and no value: a value with a
/// flipped bit and a good CRC of the first read is still refused.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[test]
fn second_read_crc_mismatch_is_an_error() {
    assert_eq!(READ_CRC_ATTEMPTS, 2);
    let value = 0x0035_8000u32.to_le_bytes().to_vec();
    let good = crc_of(CMD_READ_CRC, C1TREC, &value);
    let mut flipped = value.clone();
    flipped[0] ^= 0x80;
    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(read_crc(C1TREC, flipped, good));
    t.extend(read_crc(C1TREC, value, good ^ 0x8000));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.bus_status(), Err(Error::ReadCrc { address: C1TREC }));
    driver.release().done();
}

/// A RAM read uses READ_CRC with the length in words, and a mismatch at both reads of a received
/// object gives [`Error::ReadCrc`] before the tail moves on.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[test]
fn ram_read_with_crc_mismatches_is_an_error() {
    let object = vec![
        0x45, 0x03, 0, 0, 0x02, 0x08, 0, 0, 0xAA, 0xBB, 0, 0, 0, 0, 0, 0,
    ];
    let good = crc_of(CMD_READ_CRC, 0x550, &object);
    let mut t = read(C1FIFOSTA1, FIFOSTA_TFNRFNIF);
    t.extend(read(C1FIFOUA1, 0x0000_0150));
    t.extend(read_crc(0x550, object.clone(), good ^ 1));
    t.extend(read_crc(0x550, object, good ^ 2));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.receive(), Err(Error::ReadCrc { address: 0x550 }));
    driver.release().done();
}

/// A write that the device refuses for its CRC sets CRCERRIF, and a short write sets FERRIF. The
/// driver reads the CRC register after the write, clears both flags with a WRITE_SAFE of 0 to
/// byte 2, and gives [`Error::WriteCrc`] with the flags.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[test]
fn write_that_the_device_refuses_for_its_crc_is_an_error() {
    for flags in [CRC_CRCERRIF, CRC_FERRIF, CRC_CRCERRIF | CRC_FERRIF] {
        let mut t = write_crc(C1INT, vec![0x17, 0xFF]);
        t.extend(read(CRC, flags | 0x1234));
        let clear = instruction(CMD_WRITE_SAFE, CRC + 2);
        let crc = crc16_update(crc16(&clear), &[0]).to_be_bytes();
        t.extend(write_bytes(vec![clear[0], clear[1], 0, crc[0], crc[1]]));
        let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
        assert_eq!(
            driver.clear_interrupt_flags(C1INT_MODIF),
            Err(Error::WriteCrc {
                address: C1INT,
                flags
            }),
            "flags {flags:#x}"
        );
        driver.release().done();
    }
}

/// A transfer that the length field of a CRC instruction cannot hold is refused before any bus
/// traffic.
/// @relation(SPH-LIB-DEV-043, scope=function, role=Verifies)
#[test]
fn transfer_too_long_for_the_length_field_is_refused() {
    let mut driver = Mcp2518fd::new(SpiMock::new(&[]), classic_500k());
    assert_eq!(
        driver.write_ram(RAM_BASE, &[0; 1024]),
        Err(Error::Length(1024))
    );
    let mut out = [0u8; 6];
    assert_eq!(driver.read_ram(RAM_BASE, &mut out), Err(Error::Length(6)));
    driver.release().done();
}

/// The reset requests Configuration mode and polls it, then sends RESET and waits 3 ms. The mode
/// change requests the mode and polls OPMOD after a wait of 10 ms.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn reset_waits_and_mode_change_polls_opmod() {
    let mut t = reset_transfers();
    t.extend(read(OSC, OSC_OSCRDY));
    t.extend(read(C1CON, C1CON_CONFIG));
    t.extend(read(C1CON, C1CON_CONFIG));
    t.extend(write(C1CON, 0x0698_0760));
    t.extend(read(C1CON, C1CON_CONFIG));
    t.extend(read(C1CON, 0x06D8_0760));
    let delays = [
        DelayTx::blocking_delay_ms(10),
        DelayTx::blocking_delay_ms(3),
        DelayTx::blocking_delay_ms(10),
        DelayTx::blocking_delay_ms(10),
    ];
    let mut delay = CheckedDelay::new(&delays);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.reset(&mut delay).expect("the reset");
    driver.check_oscillator(&mut delay).expect("the oscillator");
    driver
        .check_mode(Mode::Configuration)
        .expect("Configuration mode after the reset");
    driver
        .enter_mode(Mode::Normal20, &mut delay)
        .expect("Normal CAN 2.0 mode");
    driver.release().done();
    delay.done();
}

/// The reset sends RESET only after the controller reports Configuration mode (data sheet section
/// 4.1.1). A controller that does not reach it gives a timeout, and no RESET goes on the bus.
/// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn reset_waits_for_configuration_mode_before_reset() {
    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(write(C1CON, C1CON_WRITTEN));
    t.extend(read(C1CON, C1CON_NORMAL));
    t.extend(read(C1CON, C1CON_HELD));
    t.extend(reset_instruction());
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.reset(&mut NoopDelay::new()).expect("the reset");
    driver.release().done();

    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(write(C1CON, C1CON_WRITTEN));
    for _ in 0..MODE_POLLS {
        t.extend(read(C1CON, C1CON_NORMAL));
    }
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.reset(&mut NoopDelay::new()),
        Err(Error::Timeout(Wait::Mode(Mode::Configuration)))
    );
    driver.release().done();
}

/// After the reset the controller must report Configuration mode.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn mode_other_than_configuration_after_reset_is_an_error() {
    let t = read(C1CON, C1CON_NORMAL);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.check_mode(Mode::Configuration),
        Err(Error::Mode {
            expected: Mode::Configuration,
            actual: Mode::NormalFd
        })
    );
    driver.release().done();
}

/// The bring-up writes each register in its order, reads each one back, and ends in Normal CAN FD
/// mode.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn start_writes_the_configure_sequence_in_order() {
    let mut t = bring_up();
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.start(&mut NoopDelay::new()).expect("the bring-up");
    driver.release().done();
}

/// The bring-up writes C1CON with ISOCRCEN = 1, so that each CAN FD frame carries the CRC of
/// ISO 11898-1:2015, and the read-back compares the bit.
/// @relation(SPH-LIB-DEV-042, scope=function, role=Verifies)
#[test]
fn bring_up_selects_the_iso_crc() {
    assert_eq!(C1CON_WRITTEN & C1CON_ISOCRCEN, C1CON_ISOCRCEN);
    let plan = classic_500k().plan().expect("a valid configuration");
    let [c1con, ..] = plan.written();
    assert_eq!(c1con.register, C1CON);
    assert_eq!(c1con.value & C1CON_ISOCRCEN, C1CON_ISOCRCEN);
    assert_eq!(c1con.mask & C1CON_ISOCRCEN, C1CON_ISOCRCEN);
    let mut t = bring_up();
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.start(&mut NoopDelay::new()).expect("the bring-up");
    driver.release().done();
}

/// The C1CON word of the bring-up keeps each field at its reset value but TXQEN, ESIGM and RTXAT:
/// the wake-up filter time stays T11FILTER, and ISOCRCEN, PXEDIS and WAKFIL stay 1.
/// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-042, scope=function, role=Verifies)
#[test]
fn c1con_word_keeps_the_reset_fields() {
    assert_eq!(C1CON_WRITTEN & C1CON_WFT_MASK, C1CON_WFT_T11FILTER);
    assert_eq!(C1CON_CONFIGURED, C1CON_WRITTEN);
    let changed = C1CON_TXQEN | C1CON_ESIGM | C1CON_RTXAT;
    let read_only = C1CON_OPMOD_MASK | C1CON_BUSY;
    assert_eq!(
        (C1CON_CONFIGURED ^ C1CON_RESET) & !read_only,
        changed,
        "only TXQEN, ESIGM and RTXAT differ from the reset value"
    );
}

/// The bring-up writes IOCON with one single-byte write to byte 3: INTOD = 1 makes the interrupt
/// pins open-drain, and PM1 and PM0 keep their reset value 1. XSTBYEN in byte 0 keeps its reset
/// value 0. The read-back compares byte 3 only.
/// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn iocon_is_written_one_byte_with_intod() {
    assert_eq!(IOCON_INTOD, 1 << 30);
    assert_eq!(IOCON_CONFIGURED, IOCON_INTOD | IOCON_PM1 | IOCON_PM0);
    assert_eq!(IOCON_CONFIGURED & (1 << 6), 0, "XSTBYEN stays 0");
    let plan = classic_500k().plan().expect("a valid configuration");
    let iocon = plan.written()[1];
    assert_eq!(iocon.register, IOCON);
    assert_eq!(iocon.mask, 0xFF00_0000);
    assert_eq!(iocon.value, 0x4300_0000);
    let mut t = bring_up();
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.start(&mut NoopDelay::new()).expect("the bring-up");
    driver.release().done();
}

/// A device that does not hold the reset values of OSC and C1CON after RESET is refused before
/// the first configuration write: a wrong part, a part with the PLL on, and a bus with no part
/// whose data line floats high.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn device_without_the_reset_values_is_refused() {
    for (osc, c1con, register, expected, actual) in [
        (0x0000_0560, C1CON_CONFIG, OSC, 0x460, 0x560),
        (0x0000_0420, C1CON_CONFIG, OSC, 0x460, 0x420),
        (0xFFFF_FFFF, 0xFFFF_FFFF, OSC, 0x460, 0x560),
        (
            OSC_RESET_VALUE,
            0x0480_0000,
            C1CON,
            C1CON_CONFIG,
            0x0480_0000,
        ),
        (
            OSC_RESET_VALUE,
            0x0498_0740,
            C1CON,
            C1CON_CONFIG,
            0x0498_0740,
        ),
    ] {
        let mut t = reset_transfers();
        t.extend(read(OSC, osc));
        t.extend(read(OSC, osc));
        if register == C1CON {
            t.extend(read(C1CON, c1con));
        }
        let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
        assert_eq!(
            driver.start(&mut NoopDelay::new()),
            Err(Error::Identity {
                register,
                expected,
                actual
            }),
            "OSC {osc:#x}, C1CON {c1con:#x}"
        );
        driver.release().done();
    }
}

/// The identity check reads DEVID after OSC and C1CON, and gives the device ID and the silicon
/// revision; the driver keeps them after the bring-up. DEVID bits 31:8 are unimplemented and read
/// 0, so a value with one of them set is refused. The data sheet gives no ID value, so no ID is
/// refused.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn identity_check_reads_devid_for_the_record() {
    assert_eq!(
        DeviceId::from_devid(0x0000_00A3),
        DeviceId {
            id: 0xA,
            revision: 3
        }
    );
    let mut t = read(OSC, OSC_RESET_VALUE);
    t.extend(read(C1CON, C1CON_CONFIG));
    t.extend(read(DEVID, 0x0000_0012));
    t.extend(read(OSC, OSC_RESET_VALUE));
    t.extend(read(C1CON, C1CON_CONFIG));
    t.extend(read(DEVID, 0x0000_0112));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.check_identity(), Ok(DeviceId { id: 1, revision: 2 }));
    assert_eq!(
        driver.check_identity(),
        Err(Error::Identity {
            register: DEVID,
            expected: 0,
            actual: 0x0000_0100
        })
    );
    driver.release().done();

    let mut t = bring_up();
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.device_id(), None);
    driver.start(&mut NoopDelay::new()).expect("the bring-up");
    assert_eq!(driver.device_id(), Some(DeviceId { id: 0, revision: 0 }));
    driver.release().done();
}

/// The identity check ignores BUSY in C1CON, which the controller sets, and refuses a part that
/// is not in Configuration mode after RESET with the mode error.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn identity_check_ignores_busy_and_reports_the_mode() {
    let mut t = read(OSC, OSC_RESET_VALUE);
    t.extend(read(C1CON, C1CON_CONFIG | C1CON_BUSY));
    t.extend(read(DEVID, DEVID_VALUE));
    t.extend(read(OSC, OSC_RESET_VALUE));
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.check_identity(), Ok(DeviceId { id: 0, revision: 0 }));
    assert_eq!(
        driver.check_identity(),
        Err(Error::Mode {
            expected: Mode::Configuration,
            actual: Mode::NormalFd
        })
    );
    driver.release().done();
}

/// An interrupt enable that does not read back is an error, not a warning.
/// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn interrupt_enable_readback_mismatch_is_an_error() {
    let mut values = held_values(C1CON_HELD);
    values[WRITTEN_REGISTERS - 1].1 = 0x0012_0000;
    let t = bring_up_until_read_back(&values);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.start(&mut NoopDelay::new()),
        Err(Error::Readback {
            register: C1INT,
            expected: 0x001A_0000,
            actual: 0x0012_0000
        })
    );
    driver.release().done();
}

/// Each register that the bring-up writes and reads back gives [`Error::Readback`] with its
/// address when a compared bit differs, and the bring-up stops there: the reset value of each
/// register in place of the written value.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn register_that_does_not_read_back_is_refused() {
    let plan = classic_500k().plan().expect("a valid configuration");
    for (index, written) in plan.written().into_iter().enumerate() {
        let mut values = held_values(C1CON_HELD);
        // Flip the lowest compared bit of the register.
        let bit = written.mask & written.mask.wrapping_neg();
        values[index].1 ^= bit;
        let t = bring_up_until_read_back(&values[..=index]);
        let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
        assert_eq!(
            driver.start(&mut NoopDelay::new()),
            Err(Error::Readback {
                register: written.register,
                expected: written.value,
                actual: written.value ^ bit
            }),
            "register {:#05x}",
            written.register
        );
        driver.release().done();
    }
}

/// The read-back does not compare the bits that the controller changes by itself: OPMOD, REQOP
/// and BUSY of C1CON, the GPIO bits of IOCON, UINC, TXREQ and FRESET of the FIFO control
/// registers, and the flags of C1INT.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn read_back_ignores_the_bits_that_the_controller_changes() {
    let mut values = held_values(C1CON_HELD | C1CON_BUSY | 0x0700_0000);
    values[1].1 |= 0x0003_0000;
    values[4].1 |= FIFOCON_UINC | FIFOCON_FRESET;
    values[5].1 |= FIFOCON_TXREQ | FIFOCON_UINC | FIFOCON_FRESET;
    values[6].1 |= FIFOCON_UINC;
    values[11].1 |= C1INT_FLAGS;
    let mut t = bring_up_until_read_back(&values);
    t.extend(read(C1CON, C1CON_HELD));
    t.extend(write(C1CON, C1CON_REQUEST_NORMAL));
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.start(&mut NoopDelay::new()).expect("the bring-up");
    driver.release().done();
}

/// After the bring-up, the health check reads the mode and the registers of the read-back, writes
/// nothing and does not wait, and gives `Ok` when they hold the configuration.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reads_the_configuration_and_writes_nothing() {
    let mut driver = started(health_reads(C1CON_NORMAL));
    assert_eq!(driver.health(), Ok(()));
    driver.release().done();
}

/// A health check that finds a changed register gives [`Error::ConfigurationLost`] with the
/// register, and one that finds the controller out of the requested mode gives [`Error::Mode`]:
/// a controller that reset reports Configuration mode.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_register_and_a_reset_controller() {
    let mut values = held_values(C1CON_NORMAL);
    values[2].1 = 0x0F0F_0202;
    let mut after = read(C1CON, C1CON_NORMAL);
    for &(address, value) in &values[..=2] {
        after.extend(read(address, value));
    }
    after.extend(read(C1CON, C1CON_CONFIG));
    let mut driver = started(after);
    assert_eq!(
        driver.health(),
        Err(Error::ConfigurationLost {
            register: C1NBTCFG,
            expected: 0x030F_0202,
            actual: 0x0F0F_0202
        })
    );
    assert_eq!(
        driver.health(),
        Err(Error::Mode {
            expected: Mode::NormalFd,
            actual: Mode::Configuration
        })
    );
    driver.release().done();
}

/// The bring-up turns on the RAM ECC with SECIE and DEDIE before the RAM clear, and the read-back
/// compares ECCCON.
/// @relation(SPH-LIB-DEV-044, scope=function, role=Verifies)
#[test]
fn bring_up_turns_on_the_ram_ecc_before_the_ram_clear() {
    assert_eq!(
        ECCCON_CONFIGURED,
        ECCCON_ECCEN | ECCCON_SECIE | ECCCON_DEDIE
    );
    let plan = classic_500k().plan().expect("a valid configuration");
    assert!(plan
        .written()
        .iter()
        .any(|w| w.register == ECCCON && w.value == ECCCON_CONFIGURED && w.mask == u32::MAX));
    let writes = configure_writes();
    let ecccon = write(ECCCON, ECCCON_CONFIGURED);
    let first_ram = write_ram(RAM_BASE, vec![0; 64]);
    let at = |part: &[SpiTx<u8>]| {
        writes
            .windows(part.len())
            .position(|w| w == part)
            .expect("the transfers are in the bring-up")
    };
    assert!(at(&ecccon) < at(&first_ram));
    let mut values = held_values(C1CON_HELD);
    let index = values
        .iter()
        .position(|&(register, _)| register == ECCCON)
        .expect("ECCCON in the read-back");
    values[index].1 = 0;
    let t = bring_up_until_read_back(&values[..=index]);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.start(&mut NoopDelay::new()),
        Err(Error::Readback {
            register: ECCCON,
            expected: ECCCON_CONFIGURED,
            actual: 0
        })
    );
    driver.release().done();
}

/// The health check reads ECCSTAT, writes nothing, and reports a detected double-bit error and a
/// single-bit error as a failure with the address of the RAM word. The single-bit error is a
/// failure too, because its correction does not work in all cases (errata item 2).
/// @relation(SPH-LIB-DEV-044, SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reports_each_ram_ecc_error_with_its_address() {
    for (eccstat, flags, address) in [
        (0x0438_0004, ECCSTAT_DEDIF, 0x438),
        (0x0BFC_0002, ECCSTAT_SECIF, 0xBFC),
        (0x0400_0006, ECCSTAT_DEDIF | ECCSTAT_SECIF, 0x400),
    ] {
        let mut after = read(C1CON, C1CON_NORMAL);
        after.extend(held(C1CON_NORMAL));
        after.extend(read(ECCSTAT, eccstat));
        let mut driver = started(after);
        assert_eq!(
            driver.health(),
            Err(Error::Ram { address, flags }),
            "ECCSTAT {eccstat:#x}"
        );
        driver.release().done();
    }
}

/// The clear of the RAM error flags writes 0 to byte 0 of ECCSTAT with WRITE_SAFE: the flags are
/// HS/C, and the other bits of the byte are unimplemented.
/// @relation(SPH-LIB-DEV-044, scope=function, role=Verifies)
#[test]
fn ram_error_flags_clear_with_a_write_of_zero() {
    let t = write_byte(ECCSTAT, 0);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.clear_ram_errors().expect("a clear");
    driver.release().done();
}

/// The health check before a bring-up, and after a reset, gives [`Error::NotConfigured`] with no
/// bus traffic. After a stop it expects Configuration mode.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_before_a_bring_up_or_after_a_reset_is_not_configured() {
    let mut driver = Mcp2518fd::new(SpiMock::new(&[]), classic_500k());
    assert_eq!(driver.health(), Err(Error::NotConfigured));
    driver.release().done();

    let mut after = read(C1CON, C1CON_NORMAL);
    after.extend(write(C1CON, C1CON_WRITTEN));
    after.extend(read(C1CON, C1CON_HELD));
    after.extend(health_reads(C1CON_HELD));
    after.extend(reset_from(C1CON_HELD));
    let mut driver = started(after);
    let mut delay = NoopDelay::new();
    driver.stop(&mut delay).expect("Configuration mode");
    assert_eq!(driver.health(), Ok(()));
    driver.reset(&mut delay).expect("the reset");
    assert_eq!(driver.health(), Err(Error::NotConfigured));
    driver.release().done();
}

/// A bring-up whose Configuration mode before the reset, oscillator and Normal CAN FD mode each
/// arrive at the last poll waits for the documented worst case of 2012 ms, and no more.
/// @relation(SPH-LIB-DEV-037, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn bring_up_waits_at_most_the_documented_worst_case() {
    assert_eq!(START_WORST_CASE_MS, 2012);
    assert_eq!(MODE_WORST_CASE_MS, 1000);
    // A controller in Normal CAN FD mode that reaches Configuration mode at the last poll.
    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(write(C1CON, C1CON_WRITTEN));
    for _ in 1..MODE_POLLS {
        t.extend(read(C1CON, C1CON_NORMAL));
    }
    t.extend(read(C1CON, C1CON_HELD));
    t.extend(reset_instruction());
    for _ in 1..OSC_POLLS {
        t.extend(read(OSC, 0));
    }
    t.extend(read(OSC, OSC_RESET_VALUE));
    t.extend(identity_reads());
    t.extend(configure_writes());
    t.extend(held(C1CON_HELD));
    t.extend(request_normal());
    for _ in 1..MODE_POLLS {
        t.extend(read(C1CON, C1CON_HELD));
    }
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut delay = Summing::default();
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver.start(&mut delay).expect("the bring-up");
    driver.release().done();
    assert_eq!(delay.ns, u64::from(START_WORST_CASE_MS) * 1_000_000);
}

/// The health check and the receive of an empty FIFO take no delay, and only read.
/// @relation(SPH-LIB-DEV-037, SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_and_receive_take_no_delay() {
    let mut after = health_reads(C1CON_NORMAL);
    after.extend(read(C1FIFOSTA1, 0));
    let mut driver = started(after);
    // Neither call takes a delay, so neither can wait. The mock checks that each is reads only.
    assert_eq!(driver.health(), Ok(()));
    assert_eq!(driver.receive(), Ok(None));
    driver.release().done();
}

/// A mode that never arrives ends after 100 reads of C1CON with a timeout.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn mode_poll_that_never_completes_times_out() {
    let mut t = read(C1CON, C1CON_CONFIG);
    t.extend(write(C1CON, 0x0098_0760));
    for _ in 0..MODE_POLLS {
        t.extend(read(C1CON, C1CON_CONFIG));
    }
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.enter_mode(Mode::NormalFd, &mut NoopDelay::new()),
        Err(Error::Timeout(Wait::Mode(Mode::NormalFd)))
    );
    driver.release().done();
}

/// An oscillator that never reports OSCRDY ends after a fixed number of reads with a timeout.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn oscillator_that_never_starts_times_out() {
    let mut t = Vec::new();
    for _ in 0..OSC_POLLS {
        t.extend(read(OSC, 0));
    }
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.check_oscillator(&mut NoopDelay::new()),
        Err(Error::Timeout(Wait::Oscillator))
    );
    driver.release().done();
}

/// A classic frame with an extended identifier goes into the object at the FIFO head, and the
/// driver then sets UINC and TXREQ.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn classic_frame_goes_into_the_transmit_fifo() {
    let id = Id::extended(0x1234_5678).expect("an extended identifier");
    let frame = Frame::classic(id, &[1, 2, 3]).expect("a classic frame");
    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(read(C1FIFOSTA2, FIFOSTA_TFNRFNIF));
    t.extend(read(C1FIFOUA2, 0x0000_0038));
    t.extend(write_ram(
        0x438,
        vec![
            0x8D, 0xC4, 0xB3, 0x02, 0x13, 0, 0, 0, 1, 2, 3, 0, 0, 0, 0, 0,
        ],
    ));
    t.extend(write(C1FIFOCON2, 0x0600_0380));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    driver
        .transmit(&frame, &mut NoopDelay::new())
        .expect("a queued frame");
    driver.release().done();
}

/// A CAN FD frame with bit rate switching and 12 bytes sets FDF, BRS and the DLC 9.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn fd_frame_goes_into_the_transmit_fifo() {
    let mut config = classic_500k();
    config.tx.payload = Payload::Bytes12;
    let id = Id::standard(0x123).expect("a standard identifier");
    let data: Vec<u8> = (1..=12).collect();
    let frame = Frame::fd(id, true, &data).expect("a CAN FD frame");
    let mut object = vec![0x23, 0x01, 0, 0, 0xC9, 0, 0, 0];
    object.extend_from_slice(&data);
    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(read(C1FIFOSTA2, FIFOSTA_TFNRFNIF));
    t.extend(read(C1FIFOUA2, 0x0000_0040));
    t.extend(write_ram(0x440, object));
    t.extend(write(C1FIFOCON2, 0x2600_0380));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), config);
    driver
        .transmit(&frame, &mut NoopDelay::new())
        .expect("a queued frame");
    driver.release().done();
}

/// A frame longer than the payload of the transmit FIFO is rejected before any transfer.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn frame_longer_than_the_fifo_payload_is_rejected() {
    let id = Id::standard(1).expect("a standard identifier");
    let frame = Frame::fd(id, false, &[0; 12]).expect("a CAN FD frame");
    let mut driver = Mcp2518fd::new(SpiMock::new(&[]), classic_500k());
    assert_eq!(
        driver.transmit(&frame, &mut NoopDelay::new()),
        Err(Error::TooLong)
    );
    driver.release().done();
}

/// A full transmit FIFO is reset one time, and the driver polls FRESET until it clears; when the
/// FIFO stays full the frame is not sent.
/// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn transmit_fifo_that_stays_full_gives_full() {
    let frame = Frame::classic(Id::standard(1).expect("an identifier"), &[]).expect("a frame");
    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(read(C1FIFOSTA2, 0));
    t.extend(write(C1FIFOCON2, 0x0600_0480));
    t.extend(read(C1FIFOCON2, 0x0600_0480));
    t.extend(read(C1FIFOCON2, 0x0600_0080));
    t.extend(read(C1FIFOSTA2, 0));
    let delays = [DelayTx::blocking_delay_us(FIFO_RESET_POLL_US)];
    let mut delay = CheckedDelay::new(&delays);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.transmit(&frame, &mut delay), Err(Error::Full));
    driver.release().done();
    delay.done();
}

/// A FRESET that never clears ends after [`FIFO_RESET_POLLS`] reads with a timeout, and the frame
/// is not sent.
/// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn transmit_fifo_reset_that_never_completes_times_out() {
    let frame = Frame::classic(Id::standard(1).expect("an identifier"), &[]).expect("a frame");
    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(read(C1FIFOSTA2, 0));
    t.extend(write(C1FIFOCON2, 0x0600_0480));
    for _ in 0..FIFO_RESET_POLLS {
        t.extend(read(C1FIFOCON2, 0x0600_0480));
    }
    let mut delay = Summing::default();
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.transmit(&frame, &mut delay),
        Err(Error::Timeout(Wait::FifoReset))
    );
    driver.release().done();
    assert_eq!(delay.ns, u64::from(FIFO_RESET_WORST_CASE_US) * 1_000);
}

/// A transmission outside Normal CAN FD mode runs the bring-up again and reports the mode.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn transmit_outside_normal_mode_recovers_and_reports_offline() {
    let frame = Frame::classic(Id::standard(1).expect("an identifier"), &[]).expect("a frame");
    let mut t = read(C1CON, C1CON_CONFIG);
    t.extend(bring_up());
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.transmit(&frame, &mut NoopDelay::new()),
        Err(Error::Offline(Mode::Configuration))
    );
    driver.release().done();
}

/// A classic frame with a standard identifier comes out of the receive FIFO in one burst read of
/// its object, and the tail moves on with a byte write of UINC.
/// @relation(SPH-LIB-DEV-030, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn classic_frame_comes_out_of_the_receive_fifo() {
    let mut t = read(C1FIFOSTA1, FIFOSTA_TFNRFNIF);
    t.extend(read(C1FIFOUA1, 0x0000_0150));
    t.extend(read_ram(
        0x550,
        vec![
            0x45, 0x03, 0, 0, 0x02, 0x08, 0, 0, 0xAA, 0xBB, 0xCC, 0xDD, 0, 0, 0, 0,
        ],
    ));
    t.extend(write_byte(C1FIFOCON1 + 1, 0x01));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    let frame = driver.receive().expect("a read").expect("a frame");
    assert_eq!(frame.id(), Id::standard(0x345).expect("an identifier"));
    assert_eq!(frame.format(), Format::Classic);
    assert_eq!(frame.data(), &[0xAA, 0xBB]);
    driver.release().done();
}

/// A CAN FD frame with an extended identifier and 16 bytes comes out of the receive FIFO.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn fd_frame_comes_out_of_the_receive_fifo() {
    let mut config = classic_500k();
    config.rx.payload = Payload::Bytes16;
    let data: Vec<u8> = (0x10..0x20).collect();
    let mut object = vec![0x8D, 0xC4, 0xB3, 0x02, 0xDA, 0, 0, 0];
    object.extend_from_slice(&data);
    let mut t = read(C1FIFOSTA1, FIFOSTA_TFNRFNIF);
    t.extend(read(C1FIFOUA1, 0x0000_0200));
    t.extend(read_ram(0x600, object));
    t.extend(write_byte(C1FIFOCON1 + 1, 0x01));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), config);
    let frame = driver.receive().expect("a read").expect("a frame");
    assert_eq!(
        frame.id(),
        Id::extended(0x1234_5678).expect("an identifier")
    );
    assert_eq!(frame.format(), Format::Fd { switched: true });
    assert_eq!(frame.data(), data.as_slice());
    driver.release().done();
}

/// An empty receive FIFO gives no frame after one status read.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn empty_receive_fifo_gives_no_frame() {
    let t = read(C1FIFOSTA1, 0);
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.receive(), Ok(None));
    driver.release().done();
}

/// A received CAN FD object whose DLC asks for more bytes than the FIFO payload is an error, and
/// the tail still moves on.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn received_object_longer_than_the_payload_is_an_error() {
    let mut t = read(C1FIFOSTA1, FIFOSTA_TFNRFNIF);
    t.extend(read(C1FIFOUA1, 0));
    t.extend(read_ram(
        0x400,
        vec![1, 0, 0, 0, 0x8F, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
    ));
    t.extend(write_byte(C1FIFOCON1 + 1, 0x01));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.receive(), Err(Error::Object));
    driver.release().done();
}

/// A user address whose object passes the end of the RAM is an error.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn user_address_outside_the_ram_is_an_error() {
    let mut t = read(C1FIFOSTA1, FIFOSTA_TFNRFNIF);
    t.extend(read(C1FIFOUA1, 0x0000_07FC));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.receive(), Err(Error::Address(0x7FC)));
    driver.release().done();
    assert_eq!(object_address(0x7F0, 16), Some(0xBF0));
    assert_eq!(object_address(0x7F4, 16), None);
}

/// C1TREC values in Normal CAN FD mode give the counters and the error states: active, passive
/// and bus-off.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn error_state_follows_the_trec_register() {
    let on_bus = |trec| BusStatus::from_registers(C1CON_NORMAL, trec);
    let active = on_bus(0x0001_6005);
    assert_eq!(active.mode, Mode::NormalFd);
    assert_eq!(active.transmit_errors, 0x60);
    assert_eq!(active.receive_errors, 0x05);
    assert!(active.warning && !active.transmit_warning && !active.receive_warning);
    assert_eq!(active.state(), ErrorState::Active);
    let passive = on_bus(0x0015_8000);
    assert!(passive.transmit_passive && passive.transmit_warning);
    assert_eq!(passive.state(), ErrorState::Passive);
    assert_eq!(on_bus(0x0008_0090).state(), ErrorState::Passive);
    let txbo = on_bus(0x0020_0000);
    assert!(txbo.transmit_bus_off && !txbo.bus_off);
    assert_eq!(txbo.state(), ErrorState::BusOff);
    let saturated = on_bus(0x0000_FF00);
    assert!(saturated.bus_off && !saturated.transmit_bus_off);
    assert_eq!(saturated.state(), ErrorState::BusOff);

    let mut t = read(C1CON, C1CON_NORMAL);
    t.extend(read(C1TREC, 0x0035_8000));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    let status = driver.bus_status().expect("a status");
    assert_eq!(status.transmit_errors, 0x80);
    assert_eq!(status.state(), ErrorState::BusOff);
    driver.release().done();
}

/// In Configuration mode TXBO reads 1 because the controller is not on the bus (data sheet
/// register 3-20). The state is then Configuration, not bus-off.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn configuration_mode_is_not_bus_off() {
    let status = BusStatus::from_registers(C1CON_CONFIG, 0x0020_0000);
    assert!(status.transmit_bus_off);
    assert_eq!(status.mode, Mode::Configuration);
    assert_eq!(status.state(), ErrorState::Configuration);

    let mut t = read(C1CON, C1CON_HELD);
    t.extend(read(C1TREC, 0x0020_0000));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.bus_status().expect("a status").state(),
        ErrorState::Configuration
    );
    driver.release().done();
}

/// The service of the interrupt writes nothing to C1INT when no HS/C flag is set: RXIF and TEFIF
/// follow their FIFOs. It empties the transmit event FIFO.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn interrupt_service_drains_transmit_events_without_a_write_of_c1int() {
    let mut t = read(C1INT, 0x001A_0012);
    t.extend(read(C1TEFSTA, TEFSTA_TEFNEIF));
    t.extend(write(C1TEFCON, 0x0600_0101));
    t.extend(read(C1TEFSTA, 0));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.service_interrupt(), Ok(C1INT_RXIF | C1INT_TEFIF));
    driver.release().done();
}

/// The service of the interrupt clears each HS/C flag that it read with a write of 0 to that flag
/// and 1 to each other flag, in the two flag bytes of C1INT only, so that the interrupt line
/// releases. A flag that the controller sets after the read stays set, and the enables do not
/// change.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn interrupt_service_clears_the_hsc_flags_with_a_write_of_zero() {
    assert_eq!(
        C1INT_CLEARABLE,
        C1INT_IVMIF | C1INT_WAKIF | C1INT_CERRIF | C1INT_SERRIF | C1INT_MODIF | C1INT_TBCIF
    );
    let mut t = read(C1INT, 0x001A_200A);
    t.extend(write_ram(C1INT, vec![0x17, 0xDF]));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.service_interrupt(),
        Ok(C1INT_MODIF | C1INT_CERRIF | C1INT_RXIF)
    );
    driver.release().done();
}

/// A transmit event FIFO that never empties ends after a fixed number of increments.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn transmit_event_drain_that_never_completes_times_out() {
    let mut t = read(C1INT, 0x0000_0010);
    for _ in 0..TEF_DRAIN_LIMIT {
        t.extend(read(C1TEFSTA, TEFSTA_TEFNEIF));
        t.extend(write(C1TEFCON, 0x0600_0101));
    }
    t.extend(read(C1TEFSTA, TEFSTA_TEFNEIF));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(
        driver.service_interrupt(),
        Err(Error::Timeout(Wait::TransmitEvents))
    );
    driver.release().done();
}

/// The flags read without a change, and a clear writes 0 only to the named flags in the two low
/// bytes of C1INT.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn interrupt_flags_read_and_clear_only_the_named_flags() {
    let mut t = read(C1INT, 0x001A_2008);
    t.extend(write_ram(C1INT, vec![0x17, 0xDF]));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    assert_eq!(driver.interrupt_flags(), Ok(C1INT_MODIF | C1INT_CERRIF));
    driver
        .clear_interrupt_flags(C1INT_MODIF | C1INT_CERRIF)
        .expect("a clear");
    driver.release().done();
}

/// The register dump reads each register of the diagnostic line.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn dump_reads_the_diagnostic_registers() {
    let mut t = read(C1CON, 1);
    t.extend(read(C1INT, 2));
    t.extend(read(C1TREC, 3));
    t.extend(read(C1FIFOCON1, 4));
    t.extend(read(C1FIFOSTA1, 5));
    t.extend(read(C1FIFOCON2, 6));
    t.extend(read(C1FIFOSTA2, 7));
    let mut driver = Mcp2518fd::new(SpiMock::new(&t), classic_500k());
    let dump = driver.dump().expect("a dump");
    assert_eq!(
        dump,
        RegisterDump {
            c1con: 1,
            c1int: 2,
            c1trec: 3,
            rx_fifocon: 4,
            rx_fifosta: 5,
            tx_fifocon: 6,
            tx_fifosta: 7
        }
    );
    driver.release().done();
}

/// A bus error is an error of the call, not a register value of zero.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn bus_error_is_reported_not_read_as_zero() {
    let mut driver = Mcp2518fd::new(Broken, classic_500k());
    assert_eq!(driver.bus_status(), Err(Error::Spi(ErrorKind::Other)));
    assert_eq!(driver.receive(), Err(Error::Spi(ErrorKind::Other)));
    assert_eq!(
        driver.start(&mut NoopDelay::new()),
        Err(Error::Spi(ErrorKind::Other))
    );
}

/// The DLC map gives each CAN FD length, caps a classic frame at 8 bytes, and only lengths of the
/// table have a code.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn dlc_map_follows_the_can_fd_table() {
    for (code, length) in FD_LENGTHS.iter().enumerate() {
        let code = u8::try_from(code).expect("a code below 16");
        assert_eq!(length_of(code, true), *length);
        assert_eq!(length_of(code, false), (*length).min(8));
        assert_eq!(dlc_of(*length), Some(code));
    }
    assert_eq!(dlc_of(9), None);
    assert_eq!(dlc_of(65), None);
    assert!(Frame::fd(Id::standard(0).expect("an identifier"), false, &[0; 13]).is_none());
    assert!(Frame::classic(Id::standard(0).expect("an identifier"), &[0; 9]).is_none());
}

/// Identifiers out of their range are rejected.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn identifier_out_of_range_is_rejected() {
    assert!(Id::standard(0x800).is_none());
    assert!(Id::extended(0x2000_0000).is_none());
    assert!(Id::standard(0x7FF).is_some());
    assert!(Id::extended(0x1FFF_FFFF).is_some());
}

/// A frame survives the encode of its transmit object and the decode as a receive object, for
/// each format.
/// @relation(SPH-LIB-DEV-030, scope=function, role=Verifies)
#[test]
fn object_encode_and_decode_give_back_the_frame() {
    let standard = Id::standard(0x7FF).expect("an identifier");
    let extended = Id::extended(0x1FFF_FFFF).expect("an identifier");
    let frames = [
        Frame::classic(standard, &[9; 8]).expect("a frame"),
        Frame::remote(extended, 4).expect("a frame"),
        Frame::fd(extended, false, &[7; 64]).expect("a frame"),
        Frame::fd(standard, true, &[]).expect("a frame"),
    ];
    for frame in frames {
        let mut object = [0u8; MAX_OBJECT_BYTES];
        let bytes = encode_object(&frame, &mut object);
        assert_eq!(bytes % 4, 0);
        let (header, data) = object
            .split_first_chunk::<HEADER_BYTES>()
            .expect("a header");
        assert_eq!(decode_object(header, data), Some(frame));
    }
}

/// The bits of each byte of a register that the data sheet marks as unimplemented, which the
/// driver must write as 0, for each register that the driver writes (DS20006027, registers 3-2 to
/// 3-5 and 3-7 to 3-34). The key is the byte address.
fn unimplemented_bits(address: u16) -> Option<u8> {
    let register = address & !0x3;
    let byte = usize::from(address & 0x3);
    let masks: [u8; 4] = match register {
        C1CON => [0x80, 0xE0, 0x00, 0x00],
        C1NBTCFG => [0x80, 0x80, 0x00, 0x00],
        C1DBTCFG => [0xF0, 0xF0, 0xE0, 0x00],
        C1TDC => [0xC0, 0x80, 0xFC, 0xFC],
        C1INT => [0xE0, 0x00, 0xE0, 0x00],
        C1BDIAG0 => [0x00, 0x00, 0x00, 0x00],
        C1BDIAG1 => [0x00, 0x00, 0x40, 0x04],
        C1TEFCON => [0xD0, 0xFA, 0xFF, 0xE0],
        C1FIFOCON1 | C1FIFOCON2 => [0x00, 0xF8, 0x80, 0x00],
        C1FLTCON0 => [0x60, 0x60, 0x60, 0x60],
        C1FLTOBJ0 | C1MASK0 => [0x00, 0x00, 0x00, 0x80],
        IOCON => [0x7C, 0xFF, 0xFC, 0x8C],
        CRC => [0xFF, 0xFF, 0xFC, 0xFC],
        ECCCON => [0xF8, 0x80, 0xFF, 0xFF],
        ECCSTAT => [0xF9, 0xFF, 0xFF, 0xF0],
        _ => return None,
    };
    masks.get(byte).copied()
}

/// Decode the recorded SPI writes into (address, data) for each WRITE_SAFE and WRITE_CRC. A
/// READ_CRC header and the RESET instruction are not writes of a register.
fn register_writes_of(writes: &[Vec<u8>]) -> Vec<(u16, Vec<u8>)> {
    let mut decoded = Vec::new();
    let mut index = 0;
    while index < writes.len() {
        let w = &writes[index];
        let command = w[0] >> 4;
        let address = u16::from_be_bytes([w[0] & 0x0F, w[1]]);
        if command == CMD_WRITE_SAFE {
            decoded.push((address, vec![w[2]]));
        } else if command == CMD_WRITE_CRC {
            decoded.push((address, writes[index + 1].clone()));
            index += 2;
        }
        index += 1;
    }
    decoded
}

/// Check each byte of each write: a RAM byte is free, a register byte must be in a register that
/// the data sheet documents as writable, with its unimplemented bits at 0.
fn check_writes(writes: &[(u16, Vec<u8>)]) {
    assert!(!writes.is_empty(), "the driver wrote");
    for (address, data) in writes {
        for (offset, value) in (0u16..).zip(data.iter()) {
            let at = address + offset;
            if (RAM_BASE..RAM_END).contains(&at) {
                continue;
            }
            let Some(mask) = unimplemented_bits(at) else {
                panic!("write of {value:#04x} to {at:#05x}, which the driver must not write");
            };
            assert_eq!(value & mask, 0, "byte {at:#05x} = {value:#04x}");
        }
    }
}

/// The bring-up, a transmit, the service of an interrupt, the clear of interrupt flags and the
/// clear of the RAM errors write only the registers that the data sheet documents as writable,
/// with each unimplemented bit at 0, and the RAM.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_unimplemented_bits_clear() {
    use crate::test_bus::RecordingSpi;
    let mut t = bring_up();
    t.extend(read(C1CON, C1CON_NORMAL));
    let mut driver = Mcp2518fd::new(RecordingSpi::new(SpiMock::new(&t)), classic_500k());
    driver.start(&mut NoopDelay::new()).expect("the bring-up");
    let bus = driver.release();
    let mut writes = register_writes_of(&bus.writes);
    bus.inner.clone().done();

    let mut t = write_crc(C1INT, vec![0x17, 0xDF]);
    t.extend(crc_clean());
    t.extend(write_byte(ECCSTAT, 0));
    let mut driver = Mcp2518fd::new(RecordingSpi::new(SpiMock::new(&t)), classic_500k());
    driver
        .clear_interrupt_flags(C1INT_MODIF | C1INT_CERRIF)
        .expect("a clear");
    driver.clear_ram_errors().expect("a clear");
    let bus = driver.release();
    writes.extend(register_writes_of(&bus.writes));
    bus.inner.clone().done();
    check_writes(&writes);
}
