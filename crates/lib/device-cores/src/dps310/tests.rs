// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

const ADDR: u8 = ADDRESS_SDO_LOW;

/// Coefficient bytes of the C++ test vector (`setupValidCalibrationData`).
const COEF_VECTOR: [u8; COEF_BYTES] = [
    0x12, 0x34, 0x56, 0x12, 0x34, 0x56, 0x78, 0x9A, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08,
    0x09, 0x0A,
];

/// Coefficients with c0 = 50 (25 degrees Celsius) and c00 = 100000 Pa, the rest
/// zero, so that raw counts of zero give a sample inside the range.
const COEF_IN_RANGE: [u8; COEF_BYTES] = [
    0x03, 0x20, 0x00, 0x18, 0x6A, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    0x00, 0x00,
];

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

/// The start-up writes and reads of `configure` up to the coefficient block.
fn bring_up_head(coef: &[u8; COEF_BYTES]) -> Vec<I2cTx> {
    vec![
        reg_read(REG_ID, PRODUCT_ID),
        reg_write(REG_RESET, 0x09),
        reg_read(REG_MEAS_CFG, 0xC0),
        reg_read(REG_MEAS_CFG, 0xC0),
        I2cTx::write_read(ADDR, vec![REG_COEF], coef.to_vec()),
    ]
}

/// The correction sequence, the temperature measurement and the restart of
/// continuous measurement.
fn correction() -> Vec<I2cTx> {
    vec![
        reg_write(REG_CORRECT_A, 0xA5),
        reg_write(REG_CORRECT_B, 0x96),
        reg_write(REG_CORRECT_C, 0x02),
        reg_write(REG_CORRECT_A, 0x00),
        reg_write(REG_CORRECT_B, 0x00),
        reg_write(REG_MEAS_CFG, 0x02),
        reg_read(REG_MEAS_CFG, 0x20),
        reg_write(REG_MEAS_CFG, 0x07),
    ]
}

/// The read-back after the correction, for a mode with CFG_REG written.
fn read_back(prs: u8, tmp: u8, cfg: Option<u8>) -> Vec<I2cTx> {
    let mut v = vec![
        reg_read(REG_PRS_CFG, prs),
        reg_read(REG_TMP_CFG, tmp),
        reg_read(REG_MEAS_CFG, 0xC7),
    ];
    if let Some(c) = cfg {
        v.push(reg_read(REG_CFG_REG, c));
    }
    v
}

/// The whole bus traffic of a Standard `configure`.
fn standard_configure(coef: &[u8; COEF_BYTES]) -> Vec<I2cTx> {
    let mut v = bring_up_head(coef);
    v.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x54),
        reg_write(REG_TMP_CFG, 0x54),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    v.extend(correction());
    v.extend(read_back(0x54, 0x54, Some(0x0C)));
    v
}

/// The probe returns the ID byte and does not judge it.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn probe_returns_the_product_id() {
    let expected = [reg_read(REG_ID, PRODUCT_ID), reg_read(REG_ID, 0xFF)];
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(baro.probe().expect("probe reads the ID"), PRODUCT_ID);
    assert_eq!(baro.probe().expect("probe reads the ID"), 0xFF);
    baro.release().done();
}

/// The unpacking of the C++ test vector gives the values that the data sheet
/// bit layout gives.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn unpack_matches_the_datasheet_layout() {
    let c = unpack_coefficients(&COEF_VECTOR);
    assert_eq!(c.c0, 0x123);
    assert_eq!(c.c1, 0x456);
    assert_eq!(c.c00, 0x12345);
    assert_eq!(c.c10, 0x6789A);
    assert_eq!(c.c01, 0x0102);
    assert_eq!(c.c11, 0x0304);
    assert_eq!(c.c20, 0x0506);
    assert_eq!(c.c21, 0x0708);
    assert_eq!(c.c30, 0x090A);
}

/// Each coefficient with its sign bit set unpacks as a negative number, and the
/// neighbour that shares a byte stays unchanged.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn unpack_sign_extends_negative_coefficients() {
    // c0 = 0xFFF (-1), c1 = 0x800 (-2048).
    let mut b = [0u8; COEF_BYTES];
    b[0] = 0xFF;
    b[1] = 0xF8;
    b[2] = 0x00;
    // c00 = 0x80000 (-524288), c10 = 0xFFFFF (-1).
    b[3] = 0x80;
    b[4] = 0x00;
    b[5] = 0x0F;
    b[6] = 0xFF;
    b[7] = 0xFF;
    // c01 = 0xFFFF (-1), c11 = 0x8000 (-32768), c20 = 0xFF00 (-256),
    // c21 = 0x8001 (-32767), c30 = 0xFFFE (-2).
    b[8..18].copy_from_slice(&[0xFF, 0xFF, 0x80, 0x00, 0xFF, 0x00, 0x80, 0x01, 0xFF, 0xFE]);
    let c = unpack_coefficients(&b);
    assert_eq!(c.c0, -1);
    assert_eq!(c.c1, -2048);
    assert_eq!(c.c00, -524_288);
    assert_eq!(c.c10, -1);
    assert_eq!(c.c01, -1);
    assert_eq!(c.c11, -32_768);
    assert_eq!(c.c20, -256);
    assert_eq!(c.c21, -32_767);
    assert_eq!(c.c30, -2);
}

/// The C++ test vector for a negative c0 (bytes 0xFF 0xF0, rest zero) gives
/// c0 = -1 and leaves c1 at zero.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn unpack_negative_c0_leaves_c1_unchanged() {
    let mut b = [0u8; COEF_BYTES];
    b[0] = 0xFF;
    b[1] = 0xF0;
    let c = unpack_coefficients(&b);
    assert_eq!(c.c0, -1);
    assert_eq!(c.c1, 0);
}

/// A 24-bit raw count sign-extends at bit 23.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn decode_raw_sign_extends_24_bit_counts() {
    let (p, t) = decode_raw(&[0xFF, 0xFF, 0xFF, 0x80, 0x00, 0x00]);
    assert_eq!(p, -1);
    assert_eq!(t, -8_388_608);
    let (p, t) = decode_raw(&[0x7F, 0xFF, 0xFF, 0x00, 0x00, 0x01]);
    assert_eq!(p, 8_388_607);
    assert_eq!(t, 1);
}

/// Known raw counts compensate to the pressure and the temperature that the
/// data sheet formulas give. The values are exact in `f32`.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn compensate_known_counts_to_pascals_and_celsius() {
    let c = Coefficients {
        c0: 50,
        c1: 40,
        c00: 90_000,
        c10: 10_000,
        c01: 200,
        c11: 20,
        c20: 1_000,
        c21: 2,
        c30: 100,
    };
    let scale = Oversampling::X16.scale_factor();
    // Praw_sc = 1.0 and Traw_sc = 0.5.
    let s = compensate(&c, scale, 253_952, 126_976);
    assert_eq!(s.sensor_temperature_celsius, 45.0);
    assert_eq!(s.pressure_pascals, 101_211.0);
}

/// Zero raw counts give the offset terms: c00 pascals and c0 / 2 degrees.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn compensate_zero_counts_gives_the_offsets() {
    let c = unpack_coefficients(&COEF_VECTOR);
    let s = compensate(&c, Oversampling::X8.scale_factor(), 0, 0);
    assert_eq!(s.pressure_pascals, c.c00 as f32);
    assert_eq!(s.sensor_temperature_celsius, c.c0 as f32 * 0.5);
}

/// Each oversampling rate has the scale factor and the shift need of the data
/// sheet table, and the PRC bits count up from zero.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn oversampling_scale_factors_and_shift_match_the_datasheet() {
    let table = [
        (Oversampling::X1, 524_288.0, false),
        (Oversampling::X2, 1_572_864.0, false),
        (Oversampling::X4, 3_670_016.0, false),
        (Oversampling::X8, 7_864_320.0, false),
        (Oversampling::X16, 253_952.0, true),
        (Oversampling::X32, 516_096.0, true),
        (Oversampling::X64, 1_040_384.0, true),
        (Oversampling::X128, 2_088_960.0, true),
    ];
    for (i, (osr, scale, shift)) in table.iter().enumerate() {
        assert_eq!(osr.scale_factor(), *scale);
        assert_eq!(osr.needs_shift(), *shift);
        assert_eq!(usize::from(osr.prc_bits()), i);
    }
}

/// The standard mode writes the registers in the order of the C++ driver: reset,
/// two ready waits, the coefficients, COEF_SRCE, PRS_CFG, TMP_CFG, CFG_REG and
/// MEAS_CFG. The reset wait is 40 ms.
/// @relation(SPH-LIB-DEV-021, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_standard_writes_the_registers_in_order() {
    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x54),
        reg_write(REG_TMP_CFG, 0x54),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    expected.extend(correction());
    expected.extend(read_back(0x54, 0x54, Some(0x0C)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    let mut delay = Counting::default();
    baro.configure(&mut delay).expect("configure succeeds");
    assert_eq!(delay.ns, 40_000_000);
    baro.release().done();
}

/// The low-power mode (8 times) writes no CFG_REG, because it needs no shift.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn configure_low_power_writes_no_shift_register() {
    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x53),
        reg_write(REG_TMP_CFG, 0x53),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    expected.extend(correction());
    expected.extend(read_back(0x53, 0x53, None));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::LowPower);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.release().done();
}

/// The high-precision mode runs at 16 Hz with 64 times oversampling and the shift.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn configure_high_precision_uses_16_hz_and_64x() {
    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x46),
        reg_write(REG_TMP_CFG, 0x46),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    expected.extend(correction());
    expected.extend(read_back(0x46, 0x46, Some(0x0C)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::HighPrecision);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.release().done();
}

/// When COEF_SRCE names the MEMS sensor, TMP_CFG selects it, and PRS_CFG does not change.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn configure_selects_the_sensor_that_the_coefficients_name() {
    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x80),
        reg_write(REG_PRS_CFG, 0x54),
        reg_write(REG_TMP_CFG, 0xD4),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    expected.extend(correction());
    expected.extend(read_back(0x54, 0xd4, Some(0x0C)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.release().done();
}

/// The driver polls MEAS_CFG until SENSOR_RDY and then COEF_RDY come, and waits
/// between the polls.
/// @relation(SPH-LIB-DEV-021, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_polls_until_the_ready_flags_come() {
    let expected = [
        reg_read(REG_ID, PRODUCT_ID),
        reg_write(REG_RESET, 0x09),
        reg_read(REG_MEAS_CFG, 0x00),
        reg_read(REG_MEAS_CFG, 0x40),
        reg_read(REG_MEAS_CFG, 0x40),
        reg_read(REG_MEAS_CFG, 0xC0),
        I2cTx::write_read(ADDR, vec![REG_COEF], COEF_VECTOR.to_vec()),
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x54),
        reg_write(REG_TMP_CFG, 0x54),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
    ];
    let mut expected = expected.to_vec();
    expected.extend(correction());
    expected.extend(read_back(0x54, 0x54, Some(0x0C)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    let mut delay = Counting::default();
    baro.configure(&mut delay).expect("configure succeeds");
    // 40 ms reset wait and two 1 ms poll waits.
    assert_eq!(delay.ns, 42_000_000);
    baro.release().done();
}

/// A COEF_RDY flag that never comes ends the bring-up with `NotReady` after a
/// bounded number of reads, and no coefficient read follows.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn configure_fails_when_coef_rdy_never_comes() {
    let mut expected = vec![
        reg_read(REG_ID, PRODUCT_ID),
        reg_write(REG_RESET, 0x09),
        reg_read(REG_MEAS_CFG, 0x40),
    ];
    expected.extend((0..READY_POLLS).map(|_| reg_read(REG_MEAS_CFG, 0x40)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(baro.configure(&mut NoDelay), Err(Error::NotReady));
    baro.release().done();
}

/// A SENSOR_RDY flag that never comes ends the bring-up with `NotReady`.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn configure_fails_when_sensor_rdy_never_comes() {
    let mut expected = vec![reg_read(REG_ID, PRODUCT_ID), reg_write(REG_RESET, 0x09)];
    expected.extend((0..READY_POLLS).map(|_| reg_read(REG_MEAS_CFG, 0x00)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(baro.configure(&mut NoDelay), Err(Error::NotReady));
    baro.release().done();
}

/// A bus error on the reset write ends the bring-up and reaches the caller.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn configure_reports_a_bus_error_on_reset() {
    let expected = [
        reg_read(REG_ID, PRODUCT_ID),
        reg_write(REG_RESET, 0x09).with_error(ErrorKind::Other),
    ];
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::Bus(ErrorKind::Other))
    );
    baro.release().done();
}

/// A bus error on the coefficient read ends the bring-up before the measurement starts.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn configure_reports_a_bus_error_on_coefficient_read() {
    let expected = [
        reg_read(REG_ID, PRODUCT_ID),
        reg_write(REG_RESET, 0x09),
        reg_read(REG_MEAS_CFG, 0xC0),
        reg_read(REG_MEAS_CFG, 0xC0),
        I2cTx::write_read(ADDR, vec![REG_COEF], vec![0; COEF_BYTES]).with_error(ErrorKind::Other),
    ];
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::Bus(ErrorKind::Other))
    );
    baro.release().done();
}

/// After `configure`, a sample read returns the compensated values, and the
/// driver uses the address that the caller gave.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn read_sample_returns_compensated_values() {
    let mut expected = standard_configure(&COEF_IN_RANGE);
    expected.extend([
        reg_read(REG_MEAS_CFG, MEAS_CFG_PRS_RDY),
        I2cTx::write_read(ADDR, vec![REG_PSR_B2], vec![0, 0, 0, 0, 0, 0]),
    ]);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    let s = baro
        .read_sample()
        .expect("read succeeds")
        .expect("a sample is ready");
    assert_eq!(s.pressure_pascals, 100_000.0);
    assert_eq!(s.sensor_temperature_celsius, 25.0);
    baro.release().done();
}

/// A sample read with PRS_RDY clear returns no sample and reads no result bytes.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn read_sample_returns_none_when_no_result_is_ready() {
    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x54),
        reg_write(REG_TMP_CFG, 0x54),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    expected.extend(correction());
    expected.extend(read_back(0x54, 0x54, Some(0x0C)));
    expected.extend([reg_read(REG_MEAS_CFG, 0x00)]);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(baro.read_sample(), Ok(None));
    baro.release().done();
}

/// A sample read before `configure` fails and makes no bus access.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn read_sample_before_configure_is_an_error() {
    let mut baro = Dps310::new(I2cMock::new(&[]), ADDR, Mode::Standard);
    assert_eq!(baro.read_sample(), Err(Error::NotConfigured));
    baro.release().done();
}

/// A bus error on the result read reaches the caller.
/// @relation(SPH-LIB-DEV-021, scope=function, role=Verifies)
#[test]
fn read_sample_reports_a_bus_error() {
    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x54),
        reg_write(REG_TMP_CFG, 0x54),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    expected.extend(correction());
    expected.extend(read_back(0x54, 0x54, Some(0x0C)));
    expected.extend([
        reg_read(REG_MEAS_CFG, MEAS_CFG_PRS_RDY),
        I2cTx::write_read(ADDR, vec![REG_PSR_B2], vec![0; 6]).with_error(ErrorKind::Other),
    ]);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(baro.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    baro.release().done();
}

/// `configure` refuses a part whose ID differs from the product ID, with the
/// value that it found, and writes nothing.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_identity() {
    let expected = [reg_read(REG_ID, 0x20)];
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::WrongIdentity { found: 0x20 })
    );
    baro.release().done();
}

/// A register that does not read back as written gives `ReadBack` with the
/// address, and the driver stays unconfigured.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_register_that_does_not_read_back() {
    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x54),
        reg_write(REG_TMP_CFG, 0x54),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    expected.extend(correction());
    expected.extend([reg_read(REG_PRS_CFG, 0x54), reg_read(REG_TMP_CFG, 0x00)]);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(
        baro.configure(&mut NoDelay),
        Err(Error::ReadBack {
            register: REG_TMP_CFG,
            expected: 0x54,
            found: 0x00
        })
    );
    assert_eq!(baro.read_sample(), Err(Error::NotConfigured));
    baro.release().done();
}

/// The read-back ignores the status bits of MEAS_CFG, which the part sets.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn read_back_ignores_the_status_bits_of_meas_cfg() {
    let mut expected = standard_configure(&COEF_VECTOR);
    // The status bits differ from the read in `standard_configure`.
    let n = expected.len();
    expected[n - 2] = reg_read(REG_MEAS_CFG, 0x07);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.release().done();
}

/// The correction sequence writes the five values in the order of the
/// manufacturer driver, then measures the temperature once, before the
/// read-back and before the first pressure sample. The test reads none of the
/// correction registers back.
/// @relation(SPH-LIB-DEV-038, scope=function, role=Verifies)
#[test]
fn configure_applies_the_temperature_correction_in_order() {
    let expected = standard_configure(&COEF_VECTOR);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    let mut delay = Counting::default();
    baro.configure(&mut delay).expect("configure succeeds");
    // 40 ms after the reset only: every flag is set at the first read.
    assert_eq!(delay.ns, 40_000_000);
    baro.release().done();
}

/// A temperature flag that never comes ends `configure` with `NotReady`, and
/// no continuous measurement starts again.
/// @relation(SPH-LIB-DEV-038, scope=function, role=Verifies)
#[test]
fn configure_fails_when_the_temperature_measurement_never_completes() {
    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x54),
        reg_write(REG_TMP_CFG, 0x54),
        reg_write(REG_CFG_REG, 0x0C),
        reg_write(REG_MEAS_CFG, 0x07),
        reg_write(REG_CORRECT_A, 0xA5),
        reg_write(REG_CORRECT_B, 0x96),
        reg_write(REG_CORRECT_C, 0x02),
        reg_write(REG_CORRECT_A, 0x00),
        reg_write(REG_CORRECT_B, 0x00),
        reg_write(REG_MEAS_CFG, 0x02),
    ]);
    expected.extend((0..READY_POLLS).map(|_| reg_read(REG_MEAS_CFG, 0x00)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    assert_eq!(baro.configure(&mut NoDelay), Err(Error::NotReady));
    baro.release().done();
}

/// `health` of a configured part that holds its configuration succeeds, reads
/// only, and does not wait.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_accepts_the_configuration_that_configure_wrote() {
    let mut expected = standard_configure(&COEF_VECTOR);
    expected.extend(read_back(0x54, 0x54, Some(0x0C)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.health().expect("the configuration is intact");
    baro.release().done();
}

/// `health` finds a part that reset: MEAS_CTRL is back at zero.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_that_stopped_measuring() {
    let mut expected = standard_configure(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_PRS_CFG, 0x54),
        reg_read(REG_TMP_CFG, 0x54),
        reg_read(REG_MEAS_CFG, 0xC0),
    ]);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(
        baro.health(),
        Err(Error::ConfigurationLost {
            register: REG_MEAS_CFG,
            expected: 0x07,
            found: 0x00
        })
    );
    baro.release().done();
}

/// `health` finds a changed CFG_REG, and compares it only when `configure`
/// wrote it.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_compares_cfg_reg_only_when_configure_wrote_it() {
    let mut expected = standard_configure(&COEF_VECTOR);
    expected.extend(read_back(0x54, 0x54, Some(0x00)));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(
        baro.health(),
        Err(Error::ConfigurationLost {
            register: REG_CFG_REG,
            expected: 0x0C,
            found: 0x00
        })
    );
    baro.release().done();

    let mut expected = bring_up_head(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_COEF_SRCE, 0x00),
        reg_write(REG_PRS_CFG, 0x53),
        reg_write(REG_TMP_CFG, 0x53),
        reg_write(REG_MEAS_CFG, 0x07),
    ]);
    expected.extend(correction());
    expected.extend(read_back(0x53, 0x53, None));
    expected.extend(read_back(0x53, 0x53, None));
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::LowPower);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    baro.health().expect("LowPower holds no CFG_REG check");
    baro.release().done();
}

/// `health` before `configure` fails and makes no bus access.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_before_configure_is_an_error() {
    let mut baro = Dps310::new(I2cMock::new(&[]), ADDR, Mode::Standard);
    assert_eq!(baro.health(), Err(Error::NotConfigured));
    baro.release().done();
}

/// Two reads in a row give a sample and then `None` when the part sets
/// PRS_RDY once. The missing sample is no error.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_with_no_new_sample_gives_none_not_an_error() {
    let mut expected = standard_configure(&COEF_IN_RANGE);
    expected.extend([
        reg_read(REG_MEAS_CFG, MEAS_CFG_PRS_RDY),
        I2cTx::write_read(ADDR, vec![REG_PSR_B2], vec![0; 6]),
        reg_read(REG_MEAS_CFG, 0x00),
    ]);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert!(baro.read_sample().expect("first read").is_some());
    assert_eq!(baro.read_sample(), Ok(None));
    baro.release().done();
}

/// A raw count at a limit of the 24-bit format gives the saturation error with the bit of that
/// channel, before the compensation: bit 0 is the pressure, bit 1 is the temperature.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_raw_count_at_a_format_limit_gives_the_saturation_error() {
    let cases: [([u8; RESULT_BYTES], u8); 5] = [
        ([0x7F, 0xFF, 0xFF, 0, 0, 0], 0b01),
        ([0x80, 0x00, 0x00, 0, 0, 0], 0b01),
        ([0, 0, 0, 0x7F, 0xFF, 0xFF], 0b10),
        ([0, 0, 0, 0x80, 0x00, 0x00], 0b10),
        ([0x80, 0x00, 0x00, 0x7F, 0xFF, 0xFF], 0b11),
    ];
    for (data, channels) in cases {
        let mut expected = standard_configure(&COEF_IN_RANGE);
        expected.push(reg_read(REG_MEAS_CFG, 0xD7));
        expected.push(I2cTx::write_read(ADDR, vec![REG_PSR_B2], data.to_vec()));
        let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
        baro.configure(&mut NoDelay).expect("configure");
        assert_eq!(
            baro.read_sample(),
            Err(Error::Saturated { channels }),
            "data {data:02X?}"
        );
        baro.release().done();
    }
    assert_eq!(saturated_counts(8_388_606, -8_388_607), 0);
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::NotReady,
        Error::NotConfigured,
        Error::WrongIdentity { found: 0 },
        Error::ReadBack {
            register: 0,
            expected: 0,
            found: 1,
        },
        Error::ConfigurationLost {
            register: 0,
            expected: 0,
            found: 1,
        },
        Error::OutOfRange,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::NotReady
            | Error::NotConfigured
            | Error::WrongIdentity { .. }
            | Error::ReadBack { .. }
            | Error::ConfigurationLost { .. }
            | Error::OutOfRange => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// `configure` writes only registers that the data sheet documents as writable, with the reserved
/// bits at zero, and the three registers of the correction that SPH-LIB-DEV-038 requires.
/// @relation(SPH-LIB-DEV-063, SPH-LIB-DEV-038, scope=function, role=Verifies)
#[test]
fn configure_writes_only_the_writable_registers_and_the_correction() {
    use crate::test_bus::{check_register_writes, RecordingI2c, Writable};
    let writable = [
        Writable::fixed(0x06, 0x80, 0x00),
        Writable::free(0x07),
        Writable::fixed(0x08, 0xF8, 0x00),
        Writable::free(0x09),
        Writable::fixed(0x0C, 0x70, 0x00),
        // Not in the data sheet: the correction sequence of SPH-LIB-DEV-038.
        Writable::free(0x0E),
        Writable::free(0x0F),
        Writable::free(0x62),
    ];
    let mut baro = Dps310::new(
        RecordingI2c::new(I2cMock::new(&standard_configure(&COEF_IN_RANGE))),
        ADDR,
        Mode::Standard,
    );
    baro.configure(&mut NoDelay).expect("configure");
    let mut bus = baro.release();
    check_register_writes(&bus.register_writes(), &writable);
    bus.inner.done();
}

/// A sample whose temperature is outside the range gives `OutOfRange`.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_sample_out_of_range_gives_an_error() {
    // The coefficients of `COEF_VECTOR` give 145.5 degrees Celsius.
    let mut expected = standard_configure(&COEF_VECTOR);
    expected.extend([
        reg_read(REG_MEAS_CFG, MEAS_CFG_PRS_RDY),
        I2cTx::write_read(ADDR, vec![REG_PSR_B2], vec![0; 6]),
    ]);
    let mut baro = Dps310::new(I2cMock::new(&expected), ADDR, Mode::Standard);
    baro.configure(&mut NoDelay).expect("configure succeeds");
    assert_eq!(baro.read_sample(), Err(Error::OutOfRange));
    baro.release().done();
}

/// The range check accepts the limits and refuses each value beyond them and
/// each value that is not finite.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn the_range_check_refuses_values_beyond_the_limits() {
    let sample = |p: f32, t: f32| Barometer {
        pressure_pascals: p,
        sensor_temperature_celsius: t,
    };
    assert!(is_in_range(&sample(30_000.0, -40.0)));
    assert!(is_in_range(&sample(120_000.0, 85.0)));
    assert!(!is_in_range(&sample(29_999.0, 20.0)));
    assert!(!is_in_range(&sample(120_001.0, 20.0)));
    assert!(!is_in_range(&sample(100_000.0, -41.0)));
    assert!(!is_in_range(&sample(100_000.0, 86.0)));
    assert!(!is_in_range(&sample(f32::NAN, 20.0)));
    assert!(!is_in_range(&sample(100_000.0, f32::INFINITY)));
}

/// The decode gives the shared barometer type, in pascals and degrees Celsius.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn compensate_gives_the_shared_barometer_type() {
    let c = unpack_coefficients(&COEF_IN_RANGE);
    let s: Barometer = compensate(&c, Oversampling::X16.scale_factor(), 0, 0);
    assert_eq!(s.pressure_pascals, 100_000.0);
    assert_eq!(s.sensor_temperature_celsius, 25.0);
}
