// @relation(SPH-LIB-DEV-046, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

const ADDR: u8 = ADDRESS_SDO_LOW;

/// The trimming bytes of the Bosch test values in the post "BMP388 API introduction" of the Bosch
/// Sensortec community: T1 = 27402, T2 = 18868, T3 = -10, P1 = -244, P2 = -3254, P3 = 35, P4 = 0,
/// P5 = 25879, P6 = 31477, P7 = -13, P8 = -10, P9 = 16342, P10 = 29, P11 = -60. Each 16-bit value
/// is least significant byte first, as the part stores it.
const TRIM_VECTOR: [u8; TRIM_BYTES] = [
    0x0A, 0x6B, 0xB4, 0x49, 0xF6, 0x0C, 0xFF, 0x4A, 0xF3, 0x23, 0x00, 0x17, 0x65, 0xF5, 0x7A, 0xF3,
    0xF6, 0xD6, 0x3F, 0x1D, 0xC4,
];
/// The CRC of `TRIM_VECTOR`, from `cal_crc` of the Bosch self-test (`bmp3_selftest.c`).
const TRIM_VECTOR_CRC: u8 = 0x10;

/// Trimming bytes with the sign bit set in each coefficient.
const TRIM_SIGNS: [u8; TRIM_BYTES] = [
    0xFF, 0xFF, 0x00, 0x80, 0x80, 0x00, 0x80, 0xFF, 0xFF, 0xFF, 0x81, 0x34, 0x92, 0x00, 0xC0, 0x80,
    0x7F, 0x01, 0x80, 0xFE, 0x80,
];

/// The raw counts of the Bosch test values: pressure 8241776, temperature 8329880, least
/// significant byte first.
const DATA_VECTOR: [u8; DATA_BYTES] = [0x70, 0xC2, 0x7D, 0x98, 0x1A, 0x7F];

/// The result of the Bosch BMP3 Sensor API v2.0.6 (`bmp3.c`, `BMP3_FLOAT_COMPENSATION`, in
/// `double`) for `TRIM_VECTOR` and `DATA_VECTOR`: `parse_calib_data`, `compensate_temperature` and
/// `compensate_pressure`, compiled and run on the host.
const BOSCH_TEMPERATURE_CELSIUS: f64 = 23.045_441_821;
const BOSCH_PRESSURE_PASCALS: f64 = 83_922.747_820_670;

struct NoDelay;

impl DelayNs for NoDelay {
    fn delay_ns(&mut self, _ns: u32) {}
}

/// Delay that adds up the time that the driver asks for.
#[derive(Default)]
struct Counting {
    ns: u64,
}

impl DelayNs for Counting {
    fn delay_ns(&mut self, ns: u32) {
        self.ns += u64::from(ns);
    }
}

fn reg_read(reg: u8, value: u8) -> I2cTx {
    I2cTx::write_read(ADDR, vec![reg], vec![value])
}

fn reg_write(reg: u8, value: u8) -> I2cTx {
    I2cTx::write(ADDR, vec![reg, value])
}

/// The burst read of the trimming CRC and the 21 trimming bytes.
fn trim_read(crc: u8, trim: &[u8; TRIM_BYTES]) -> I2cTx {
    let mut block = vec![crc];
    block.extend_from_slice(trim);
    I2cTx::write_read(ADDR, vec![REG_TRIM_CRC], block)
}

/// The burst read of STATUS and the six data bytes.
fn data_read(status: u8, data: &[u8; DATA_BYTES]) -> I2cTx {
    let mut block = vec![status];
    block.extend_from_slice(data);
    I2cTx::write_read(ADDR, vec![REG_STATUS], block)
}

/// The identity read, the poll for cmd_rdy and the soft reset of `configure`.
fn reset(chip_id: u8) -> Vec<I2cTx> {
    vec![
        reg_read(REG_CHIP_ID, chip_id),
        reg_read(REG_STATUS, STATUS_CMD_RDY),
        reg_write(REG_CMD, 0xB6),
        reg_read(REG_ERR, 0x00),
    ]
}

/// The configuration writes of a mode, in order.
fn writes(osr: u8, odr: u8) -> Vec<I2cTx> {
    vec![
        reg_write(REG_OSR, osr),
        reg_write(REG_ODR, odr),
        reg_write(REG_CONFIG, 0x00),
        reg_write(REG_PWR_CTRL, 0x33),
    ]
}

/// The reads of the configuration registers, for the read-back and for `health`.
fn reads(osr: u8, odr: u8, config: u8, pwr_ctrl: u8) -> Vec<I2cTx> {
    vec![
        reg_read(REG_OSR, osr),
        reg_read(REG_ODR, odr),
        reg_read(REG_CONFIG, config),
        reg_read(REG_PWR_CTRL, pwr_ctrl),
    ]
}

/// The whole bus traffic of a `configure` in a mode, for a part with a chip ID.
fn configure_traffic(chip_id: u8, osr: u8, odr: u8) -> Vec<I2cTx> {
    let mut v = reset(chip_id);
    v.push(trim_read(TRIM_VECTOR_CRC, &TRIM_VECTOR));
    v.extend(writes(osr, odr));
    v.push(reg_read(REG_ERR, 0x00));
    v.extend(reads(osr, odr, 0x00, 0x33));
    v
}

/// The whole bus traffic of a Standard `configure` of a BMP388.
fn standard_configure() -> Vec<I2cTx> {
    configure_traffic(CHIP_ID_BMP388, 0x03, 0x02)
}

/// The probe returns the chip ID and does not judge it.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn probe_returns_the_chip_id() {
    let expected = [
        reg_read(REG_CHIP_ID, CHIP_ID_BMP388),
        reg_read(REG_CHIP_ID, 0xFF),
    ];
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(baro.probe().expect("probe reads the ID"), CHIP_ID_BMP388);
    assert_eq!(baro.probe().expect("probe reads the ID"), 0xFF);
    baro.release().done();
}

/// The parse of the Bosch test bytes gives the Bosch test values, with the 16-bit values least
/// significant byte first.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn parse_gives_the_bosch_test_values() {
    let t = parse_trimming(&TRIM_VECTOR);
    let expected = Trimming {
        t1: 27_402,
        t2: 18_868,
        t3: -10,
        p1: -244,
        p2: -3_254,
        p3: 35,
        p4: 0,
        p5: 25_879,
        p6: 31_477,
        p7: -13,
        p8: -10,
        p9: 16_342,
        p10: 29,
        p11: -60,
    };
    assert_eq!(t, expected);
}

/// The parse gives the sign of data sheet table 23: T1, T2, P5 and P6 are unsigned, and each other
/// coefficient is signed. The expected values are the output of `parse_calib_data` of the Bosch
/// API for the same bytes.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn parse_gives_the_sign_of_each_coefficient() {
    let t = parse_trimming(&TRIM_SIGNS);
    let expected = Trimming {
        t1: 65_535,
        t2: 32_768,
        t3: -128,
        p1: -32_768,
        p2: -1,
        p3: -1,
        p4: -127,
        p5: 37_428,
        p6: 49_152,
        p7: -128,
        p8: 127,
        p9: -32_767,
        p10: -2,
        p11: -128,
    };
    assert_eq!(t, expected);
}

/// The scale of each coefficient is the scale of data sheet appendix 9.1. Each divisor is a power
/// of two, so each scaled value is exact.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn scale_matches_the_datasheet_divisors() {
    let two = |e: i32| 2.0f32.powi(e);
    let expected = Coefficients {
        t1: 65_535.0 * two(8),
        t2: 32_768.0 / two(30),
        t3: -128.0 / two(48),
        p1: (-32_768.0 - 16_384.0) / two(20),
        p2: (-1.0 - 16_384.0) / two(29),
        p3: -1.0 / two(32),
        p4: -127.0 / two(37),
        p5: 37_428.0 * two(3),
        p6: 49_152.0 / two(6),
        p7: -128.0 / two(8),
        p8: 127.0 / two(15),
        p9: -32_767.0 / two(48),
        p10: -2.0 / two(48),
        p11: -128.0 / two(65),
    };
    let c = parse_trimming(&TRIM_SIGNS).scale();
    assert_eq!(c, expected);
    // The values that the Bosch API gives for the same bytes.
    assert_eq!((c.t1, c.p1, c.p5), (16_776_960.0, -0.046_875, 299_424.0));
}

/// The trimming CRC gives the CRC of `cal_crc` of the Bosch self-test.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn trimming_crc_matches_the_bosch_self_test() {
    assert_eq!(trimming_crc(&TRIM_VECTOR), TRIM_VECTOR_CRC);
    assert_eq!(trimming_crc(&TRIM_SIGNS), 0x5D);
    assert_eq!(trimming_crc(&[0; TRIM_BYTES]), 0x01);
}

/// A 24-bit raw count is unsigned and least significant byte first.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn decode_raw_reads_24_bit_unsigned_counts() {
    assert_eq!(decode_raw(&DATA_VECTOR), (8_241_776, 8_329_880));
    assert_eq!(
        decode_raw(&[0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x80]),
        (0x00FF_FFFF, 0x0080_0000)
    );
}

/// The Bosch test values compensate to the pressure and the temperature of the Bosch reference
/// compensation, inside the resolution of `f32`.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn compensate_matches_the_bosch_reference() {
    let c = parse_trimming(&TRIM_VECTOR).scale();
    let (raw_p, raw_t) = decode_raw(&DATA_VECTOR);
    let s = compensate(&c, raw_p, raw_t);
    let dt = (f64::from(s.sensor_temperature_celsius) - BOSCH_TEMPERATURE_CELSIUS).abs();
    let dp = (f64::from(s.pressure_pascals) - BOSCH_PRESSURE_PASCALS).abs();
    assert!(
        dt < 1e-4,
        "temperature {} differs by {dt}",
        s.sensor_temperature_celsius
    );
    // One unit in the last place of an f32 at 84 kPa is 0.0078 Pa.
    assert!(dp < 0.05, "pressure {} differs by {dp}", s.pressure_pascals);
}

/// `configure` resets the part, reads the trimming, then writes OSR, ODR, CONFIG and PWR_CTRL in
/// that order, and reads them back. It waits 2 ms after the reset.
/// @relation(SPH-LIB-DEV-046, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_standard_writes_the_registers_in_order() {
    let expected = standard_configure();
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    let mut delay = Counting::default();
    baro.configure(&mut delay).expect("configure succeeds");
    assert_eq!(delay.ns, 2_000_000);
    assert_eq!(baro.part(), Some(Part::Bmp388));
    baro.release().done();
}

/// The high-precision mode writes 16 times pressure and 2 times temperature oversampling at 25 Hz.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn configure_high_precision_uses_25_hz_and_16x() {
    let expected = configure_traffic(CHIP_ID_BMP388, 0x0C, 0x03);
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::HighPrecision);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.release().done();
}

/// `configure` accepts a BMP390, and reports the part that it found.
/// @relation(SPH-LIB-DEV-046, SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_accepts_a_bmp390() {
    let expected = configure_traffic(CHIP_ID_BMP390, 0x03, 0x02);
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(baro.part(), None);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(baro.part(), Some(Part::Bmp390));
    baro.release().done();
}

/// The driver polls STATUS until cmd_rdy comes, and waits between the polls.
/// @relation(SPH-LIB-DEV-046, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_polls_until_the_command_decoder_is_ready() {
    let mut expected = vec![
        reg_read(REG_CHIP_ID, CHIP_ID_BMP388),
        reg_read(REG_STATUS, 0x00),
        reg_read(REG_STATUS, 0x00),
    ];
    expected.extend(standard_configure().into_iter().skip(1));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    let mut delay = Counting::default();
    baro.configure(&mut delay).expect("configure succeeds");
    // Two 1 ms poll waits and the 2 ms reset wait.
    assert_eq!(delay.ns, 4_000_000);
    baro.release().done();
}

/// A command decoder that never becomes ready ends the bring-up with `NotReady` after a bounded
/// number of reads, and no reset follows. The wait is the documented worst case before the reset.
/// @relation(SPH-LIB-DEV-046, SPH-LIB-DEV-037, scope=function, role=Verifies)
#[test]
fn configure_fails_when_cmd_rdy_never_comes() {
    let mut expected = vec![reg_read(REG_CHIP_ID, CHIP_ID_BMP388)];
    expected.extend((0..READY_POLLS).map(|_| reg_read(REG_STATUS, 0x00)));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    let mut delay = Counting::default();
    assert_eq!(baro.configure(&mut delay), Err(Error::NotReady));
    assert_eq!(delay.ns, 10_000_000);
    baro.release().done();
}

/// A command error after the soft reset ends the bring-up with `PartError`.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_reset_that_the_part_did_not_take() {
    let expected = [
        reg_read(REG_CHIP_ID, CHIP_ID_BMP388),
        reg_read(REG_STATUS, STATUS_CMD_RDY),
        reg_write(REG_CMD, 0xB6),
        reg_read(REG_ERR, 0xFA),
    ];
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::PartError { err_reg: 0x02 })
    );
    baro.release().done();
}

/// A configuration error after the writes ends the bring-up with `PartError`, before the
/// read-back, and the driver stays unconfigured.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_configuration_error() {
    let mut expected = reset(CHIP_ID_BMP388);
    expected.push(trim_read(TRIM_VECTOR_CRC, &TRIM_VECTOR));
    expected.extend(writes(0x03, 0x02));
    expected.push(reg_read(REG_ERR, 0x04));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::PartError { err_reg: 0x04 })
    );
    assert_eq!(baro.read_sample(), Err(Error::NotConfigured));
    baro.release().done();
}

/// A trimming block whose CRC differs from register 0x30 ends the bring-up before any
/// configuration write.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn configure_refuses_trimming_with_a_wrong_crc() {
    let mut corrupt = TRIM_VECTOR;
    corrupt[12] ^= 0x01;
    let mut expected = reset(CHIP_ID_BMP388);
    expected.push(trim_read(TRIM_VECTOR_CRC, &corrupt));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::TrimmingCrc {
            expected: TRIM_VECTOR_CRC,
            found: trimming_crc(&corrupt)
        })
    );
    baro.release().done();
}

/// A bus error on the reset write ends the bring-up and reaches the caller.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn configure_reports_a_bus_error_on_reset() {
    let expected = [
        reg_read(REG_CHIP_ID, CHIP_ID_BMP388),
        reg_read(REG_STATUS, STATUS_CMD_RDY),
        reg_write(REG_CMD, 0xB6).with_error(ErrorKind::Other),
    ];
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::Bus(ErrorKind::Other))
    );
    baro.release().done();
}

/// A bus error on the trimming read ends the bring-up before the measurement starts.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn configure_reports_a_bus_error_on_the_trimming_read() {
    let mut expected = reset(CHIP_ID_BMP388);
    expected.push(trim_read(TRIM_VECTOR_CRC, &TRIM_VECTOR).with_error(ErrorKind::Other));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::Bus(ErrorKind::Other))
    );
    baro.release().done();
}

/// After `configure`, a sample read returns the compensated values of the Bosch test vector, and
/// the driver uses the address that the caller gave.
/// @relation(SPH-LIB-DEV-046, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn read_sample_returns_compensated_values() {
    let mut expected = standard_configure();
    expected.push(data_read(STATUS_DRDY_PRESS | 0x50, &DATA_VECTOR));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    let s = baro
        .read_sample()
        .expect("read succeeds")
        .expect("a sample is ready");
    let c = parse_trimming(&TRIM_VECTOR).scale();
    assert_eq!(s, compensate(&c, 8_241_776, 8_329_880));
    baro.release().done();
}

/// A sample read before `configure` fails and makes no bus access.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn read_sample_before_configure_is_an_error() {
    let mut baro = Bmp388::new(I2cMock::new(&[]), ADDR, Mode::Standard);
    assert_eq!(baro.read_sample(), Err(Error::NotConfigured));
    baro.release().done();
}

/// A bus error on the data read reaches the caller.
/// @relation(SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn read_sample_reports_a_bus_error() {
    let mut expected = standard_configure();
    expected.push(data_read(STATUS_DRDY_PRESS, &DATA_VECTOR).with_error(ErrorKind::Other));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(baro.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    baro.release().done();
}

/// `configure` refuses a part whose chip ID is not a BMP388 or a BMP390, with the value that it
/// found, and writes nothing.
/// @relation(SPH-LIB-DEV-031, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_identity() {
    for found in [0x00, 0x58, 0x61, 0xFF] {
        let expected = [reg_read(REG_CHIP_ID, found)];
        let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
        assert_eq!(
            baro.configure(&mut NoDelay),
            Err(Error::WrongIdentity { found })
        );
        assert_eq!(baro.part(), None);
        baro.release().done();
    }
}

/// A register that does not read back as written gives `ReadBack` with the address, and the
/// driver stays unconfigured.
/// @relation(SPH-LIB-DEV-032, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_register_that_does_not_read_back() {
    let mut expected = reset(CHIP_ID_BMP388);
    expected.push(trim_read(TRIM_VECTOR_CRC, &TRIM_VECTOR));
    expected.extend(writes(0x03, 0x02));
    expected.push(reg_read(REG_ERR, 0x00));
    expected.extend([reg_read(REG_OSR, 0x03), reg_read(REG_ODR, 0x00)]);
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::ReadBack {
            register: REG_ODR,
            expected: 0x02,
            found: 0x00
        })
    );
    assert_eq!(baro.read_sample(), Err(Error::NotConfigured));
    baro.release().done();
}

/// The read-back ignores the reserved bits of each register, for which the data sheet guarantees
/// no value.
/// @relation(SPH-LIB-DEV-032, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn read_back_ignores_the_reserved_bits() {
    let mut expected = reset(CHIP_ID_BMP388);
    expected.push(trim_read(TRIM_VECTOR_CRC, &TRIM_VECTOR));
    expected.extend(writes(0x03, 0x02));
    expected.push(reg_read(REG_ERR, 0xF8));
    expected.extend(reads(0xC3, 0xE2, 0xF1, 0xFF));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.release().done();
}

/// `health` of a configured part that holds its configuration succeeds, reads only, and does not
/// wait.
/// @relation(SPH-LIB-DEV-033, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn health_accepts_the_configuration_that_configure_wrote() {
    let mut expected = standard_configure();
    expected.extend(reads(0x03, 0x02, 0x00, 0x33));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.health().expect("the configuration is intact");
    baro.release().done();
}

/// `health` finds a part that reset: OSR is back at its reset value 0x02.
/// @relation(SPH-LIB-DEV-033, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_that_reset() {
    let mut expected = standard_configure();
    expected.push(reg_read(REG_OSR, 0x02));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(
        baro.health(),
        Err(Error::ConfigurationLost {
            register: REG_OSR,
            expected: 0x03,
            found: 0x02
        })
    );
    baro.release().done();
}

/// `health` finds a part that stopped measuring: PWR_CTRL is in sleep mode.
/// @relation(SPH-LIB-DEV-033, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_that_stopped_measuring() {
    let mut expected = standard_configure();
    expected.extend(reads(0x03, 0x02, 0x00, 0x03));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(
        baro.health(),
        Err(Error::ConfigurationLost {
            register: REG_PWR_CTRL,
            expected: 0x33,
            found: 0x03
        })
    );
    baro.release().done();
}

/// `health` before `configure` fails and makes no bus access.
/// @relation(SPH-LIB-DEV-033, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn health_before_configure_is_an_error() {
    let mut baro = Bmp388::new(I2cMock::new(&[]), ADDR, Mode::Standard);
    assert_eq!(baro.health(), Err(Error::NotConfigured));
    baro.release().done();
}

/// Two reads in a row give a sample and then `None` when the part sets drdy_press once. The
/// missing sample is no error.
/// @relation(SPH-LIB-DEV-034, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn a_read_with_no_new_sample_gives_none_not_an_error() {
    let mut expected = standard_configure();
    expected.extend([
        data_read(STATUS_DRDY_PRESS, &DATA_VECTOR),
        data_read(STATUS_CMD_RDY | 0x40, &DATA_VECTOR),
    ]);
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert!(baro.read_sample().expect("first read").is_some());
    assert_eq!(baro.read_sample(), Ok(None));
    baro.release().done();
}

/// A sample whose temperature is outside the range gives `OutOfRange`.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn a_sample_out_of_range_gives_an_error() {
    // A raw temperature of zero gives less than -120 degrees Celsius with `TRIM_VECTOR`.
    let mut data = DATA_VECTOR;
    data[3..].fill(0);
    let mut expected = standard_configure();
    expected.push(data_read(STATUS_DRDY_PRESS, &data));
    let mut baro = Bmp388::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(baro.read_sample(), Err(Error::OutOfRange));
    baro.release().done();
}

/// The range check accepts the limits and refuses each value beyond them and each value that is
/// not finite.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn the_range_check_refuses_values_beyond_the_limits() {
    let sample = |p: f32, t: f32| Barometer {
        pressure_pascals: p,
        sensor_temperature_celsius: t,
    };
    assert!(is_in_range(&sample(30_000.0, -40.0)));
    assert!(is_in_range(&sample(125_000.0, 85.0)));
    assert!(!is_in_range(&sample(29_999.0, 20.0)));
    assert!(!is_in_range(&sample(125_001.0, 20.0)));
    assert!(!is_in_range(&sample(100_000.0, -41.0)));
    assert!(!is_in_range(&sample(100_000.0, 86.0)));
    assert!(!is_in_range(&sample(f32::NAN, 20.0)));
    assert!(!is_in_range(&sample(100_000.0, f32::INFINITY)));
}

/// The compensation gives the shared barometer type, in pascals and degrees Celsius.
/// @relation(SPH-LIB-DEV-040, SPH-LIB-DEV-046, scope=function, role=Verifies)
#[test]
fn compensate_gives_the_shared_barometer_type() {
    let c = parse_trimming(&TRIM_VECTOR).scale();
    let s: Barometer = compensate(&c, 8_241_776, 8_329_880);
    assert!(is_in_range(&s));
}
