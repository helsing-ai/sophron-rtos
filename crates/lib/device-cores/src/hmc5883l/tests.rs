// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::health::Health;
use crate::sensor::Magnetometer;
use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

/// A delay that records each wait, in nanoseconds.
#[derive(Default)]
struct RecordingDelay {
    waits_ns: Vec<u32>,
}

impl DelayNs for RecordingDelay {
    fn delay_ns(&mut self, ns: u32) {
        self.waits_ns.push(ns);
    }
}

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn write(reg: u8, val: u8) -> I2cTx {
    I2cTx::write(ADDRESS, vec![reg, val])
}

fn read_reg(reg: u8, val: Vec<u8>) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![reg], val)
}

/// The driver reports the identity byte when registers A, B and C read `H43`.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn probe_returns_identity_when_all_three_registers_match() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[read_reg(0x0A, vec![0x48, 0x34, 0x33])]));
    assert_eq!(dev.probe().expect("bus ok"), CHIP_ID_VALUE);
    dev.release().done();
}

/// A part with a wrong register B or C never reports the identity byte, even
/// when register A is right.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn probe_rejects_a_part_with_a_wrong_secondary_identity_byte() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        read_reg(0x0A, vec![0x48, 0x34, 0x00]),
        read_reg(0x0A, vec![0x48, 0x35, 0x33]),
        read_reg(0x0A, vec![0xFF, 0xFF, 0xFF]),
    ]));
    assert_ne!(dev.probe().expect("bus ok"), CHIP_ID_VALUE);
    assert_ne!(dev.probe().expect("bus ok"), CHIP_ID_VALUE);
    assert_eq!(dev.probe().expect("bus ok"), 0xFF);
    dev.release().done();
}

/// A bus error in the probe reaches the caller.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn probe_returns_the_bus_error() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        read_reg(0x0A, vec![0; 3]).with_error(ErrorKind::Other)
    ]));
    assert_eq!(
        dev.probe().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

const ID: [u8; 3] = [0x48, 0x34, 0x33];

fn identity() -> I2cTx {
    read_reg(0x0A, ID.to_vec())
}

fn configuration(a: u8, b: u8) -> I2cTx {
    read_reg(0x00, vec![a, b])
}

/// The transactions of a successful `configure`.
fn configure_sequence() -> Vec<I2cTx> {
    vec![
        identity(),
        write(0x00, 0x70),
        write(0x01, 0x20),
        write(0x02, 0x00),
        configuration(0x70, 0x20),
    ]
}

fn configured_device(mut extra: Vec<I2cTx>) -> Hmc5883l<I2cMock> {
    let mut tx = configure_sequence();
    tx.append(&mut extra);
    let mut dev = Hmc5883l::new(I2cMock::new(&tx));
    dev.configure(&mut RecordingDelay::default())
        .expect("configure succeeds");
    dev
}

/// `configure` checks the identity, writes configuration A, configuration B and the mode
/// register in this order, reads back the two configuration registers, and waits for nothing.
/// @relation(SPH-LIB-DEV-025, SPH-LIB-DEV-014, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_writes_registers_in_order_and_reads_them_back_without_a_wait() {
    let mut dev = Hmc5883l::new(I2cMock::new(&configure_sequence()));
    let mut delay = RecordingDelay::default();
    dev.configure(&mut delay).expect("configure succeeds");
    assert!(delay.waits_ns.is_empty());
    dev.release().done();
}

/// `configure` refuses a part with a wrong identity, and writes nothing.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_part_before_any_write() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[read_reg(0x0A, vec![0x48, 0x35, 0x33])]));
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("wrong part"),
        Error::WrongPart
    );
    dev.release().done();
}

/// `configure` refuses a configuration register that does not read back.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_register_that_does_not_read_back() {
    for readback in [[0x00, 0x20], [0x70, 0x00]] {
        let mut dev = Hmc5883l::new(I2cMock::new(&[
            identity(),
            write(0x00, 0x70),
            write(0x01, 0x20),
            write(0x02, 0x00),
            configuration(readback[0], readback[1]),
        ]));
        assert_eq!(
            dev.configure(&mut RecordingDelay::default())
                .expect_err("read-back differs"),
            Error::ReadBackMismatch
        );
        dev.release().done();
    }
}

/// A bus error in `configure` stops the sequence at the failed write.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn configure_stops_at_the_first_bus_error() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        identity(),
        write(0x00, 0x70),
        write(0x01, 0x20).with_error(ErrorKind::Other),
    ]));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.configure(&mut delay).expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    assert!(delay.waits_ns.is_empty());
    dev.release().done();
}

/// `health` before `configure` gives an error, and reads nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_refuses_a_part_that_configure_did_not_set_up() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[]));
    assert_eq!(
        dev.health().expect_err("not configured"),
        Error::NotConfigured
    );
    dev.release().done();
}

/// `health` passes when the registers hold the written values, and it writes nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_passes_when_the_configuration_is_unchanged() {
    let mut dev = configured_device(vec![configuration(0x70, 0x20)]);
    dev.health().expect("configuration unchanged");
    dev.release().done();
}

/// `health` finds a register that the part reset.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_register() {
    let mut dev = configured_device(vec![configuration(0x10, 0x20), configuration(0x70, 0x00)]);
    assert_eq!(
        dev.health().expect_err("A changed"),
        Error::ConfigurationLost
    );
    assert_eq!(
        dev.health().expect_err("B changed"),
        Error::ConfigurationLost
    );
    dev.release().done();
}

/// `health` compares configuration B with the gain that `set_gain` wrote.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_expects_the_gain_that_set_gain_wrote() {
    let mut dev = configured_device(vec![write(0x01, 0xA0), configuration(0x70, 0xA0)]);
    dev.set_gain(Gain::Ga4_7).expect("bus ok");
    dev.health().expect("gain unchanged");
    dev.release().done();
}

/// `health` gives the bus error.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_returns_the_bus_error() {
    let mut dev = configured_device(vec![read_reg(0x00, vec![0; 2]).with_error(ErrorKind::Other)]);
    assert_eq!(
        dev.health().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// `decode` reads the register order X, Z, Y and returns X, Y, Z in teslas.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn decode_reorders_x_z_y_into_x_y_z_teslas() {
    // X = 256, Z = 128, Y = 64 counts (vector of the C++ test).
    let s = decode(&[0x01, 0x00, 0x00, 0x80, 0x00, 0x40], 1090.0).expect("no overflow");
    assert!(
        close(s.magnetic_field_microtesla[0], 256.0 / 1090.0 * 100.0, 1e-4),
        "x"
    );
    assert!(
        close(s.magnetic_field_microtesla[1], 64.0 / 1090.0 * 100.0, 1e-4),
        "y"
    );
    assert!(
        close(s.magnetic_field_microtesla[2], 128.0 / 1090.0 * 100.0, 1e-4),
        "z"
    );
}

/// `decode` keeps the sign of a negative axis.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn decode_keeps_the_sign_of_a_negative_axis() {
    // X = -1000 counts at 1090 counts per gauss.
    let s = decode(&[0xFC, 0x18, 0x00, 0x00, 0x00, 0x00], 1090.0).expect("no overflow");
    let x = s.magnetic_field_microtesla[0];
    assert!(close(x, -1000.0 / 1090.0 * 100.0, 1e-3), "x={x}");
}

/// Each gain maps to its counts per gauss, and a field of one gauss at each
/// gain decodes to 100 microteslas.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn gain_table_matches_counts_per_gauss() {
    let table = [
        (Gain::Ga0_88, 0x00, 1370),
        (Gain::Ga1_3, 0x20, 1090),
        (Gain::Ga1_9, 0x40, 820),
        (Gain::Ga2_5, 0x60, 660),
        (Gain::Ga4_0, 0x80, 440),
        (Gain::Ga4_7, 0xA0, 390),
        (Gain::Ga5_6, 0xC0, 330),
        (Gain::Ga8_1, 0xE0, 230),
    ];
    for (gain, reg, counts) in table {
        assert_eq!(gain.register_value(), reg);
        assert_eq!(gain.counts_per_gauss(), f32::from(counts as u16));
        let b = (counts as u16).to_be_bytes();
        let s = decode(&[b[0], b[1], 0, 0, 0, 0], gain.counts_per_gauss());
        let s = s.expect("one gauss is inside the register range at each gain");
        assert!(
            close(s.magnetic_field_microtesla[0], 100.0, 1e-3),
            "{gain:?}"
        );
    }
}

/// The bit of each axis in the mask of the saturation error. The register order is X, Z, Y, and the
/// mask order is X, Y, Z.
const AXIS_BIT_OF_REGISTER_PAIR: [u8; 3] = [0b001, 0b100, 0b010];

/// The overflow value in any axis gives the saturation error with the bit of that axis.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn decode_refuses_an_overflow_in_any_axis_and_names_it() {
    for pair in 0..3 {
        let mut d = [0x00u8; 6];
        d[pair * 2..pair * 2 + 2].copy_from_slice(&OVERFLOW_VALUE.to_be_bytes());
        assert_eq!(
            decode(&d, 1090.0),
            Err(DecodeError::Saturated {
                channels: AXIS_BIT_OF_REGISTER_PAIR[pair]
            }),
            "register pair {pair}"
        );
    }
}

/// A count at either limit of the 12-bit format, -2048 or 2047, gives the saturation error with
/// the bit of that axis, and one count inside each limit is a measurement.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn decode_refuses_a_count_at_a_format_limit_and_names_it() {
    for pair in 0..3 {
        for limit in [MIN_COUNT, MAX_COUNT] {
            let mut d = [0x00u8; 6];
            d[pair * 2..pair * 2 + 2].copy_from_slice(&limit.to_be_bytes());
            assert_eq!(
                decode(&d, 1090.0),
                Err(DecodeError::Saturated {
                    channels: AXIS_BIT_OF_REGISTER_PAIR[pair]
                }),
                "register pair {pair} at {limit}"
            );
        }
    }
    assert!(decode(&[0x07, 0xFE, 0x00, 0x00, 0x00, 0x00], 1090.0).is_ok());
    assert!(decode(&[0xF8, 0x01, 0x00, 0x00, 0x00, 0x00], 1090.0).is_ok());
}

/// Each saturated axis has its bit, and an overflow and a format limit join in one mask.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn decode_names_each_saturated_axis() {
    let mut d = [0x00u8; 6];
    d[0..2].copy_from_slice(&OVERFLOW_VALUE.to_be_bytes());
    d[4..6].copy_from_slice(&MAX_COUNT.to_be_bytes());
    assert_eq!(
        decode(&d, 1090.0),
        Err(DecodeError::Saturated { channels: 0b011 })
    );
}

/// A count outside the format is a fault, not a saturation, also when another axis is saturated.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_count_outside_the_format_wins_over_a_saturated_axis() {
    let mut d = [0x00u8; 6];
    d[0..2].copy_from_slice(&OVERFLOW_VALUE.to_be_bytes());
    d[2..4].copy_from_slice(&3000i16.to_be_bytes());
    assert_eq!(decode(&d, 1090.0), Err(DecodeError::OutOfRange));
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::WrongPart,
        Error::ReadBackMismatch,
        Error::NotConfigured,
        Error::ConfigurationLost,
        Error::OutOfRange,
        Error::NotFinite,
        Error::NotReady,
        Error::SelfTestFailed,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::WrongPart
            | Error::ReadBackMismatch
            | Error::NotConfigured
            | Error::ConfigurationLost
            | Error::OutOfRange
            | Error::NotFinite
            | Error::NotReady
            | Error::SelfTestFailed => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// A count outside the output range of the data registers gives an error, at both ends.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn decode_refuses_a_count_outside_the_register_range() {
    for axis in 0..3 {
        for value in [2048i16, 0x7FFF, -2049, -4095] {
            let mut d = [0x00u8; 6];
            d[axis * 2..axis * 2 + 2].copy_from_slice(&value.to_be_bytes());
            assert_eq!(
                decode(&d, 1090.0),
                Err(DecodeError::OutOfRange),
                "axis {axis} value {value}"
            );
        }
    }
}

/// A scale that gives a value that is not finite gives an error.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn decode_refuses_a_value_that_is_not_finite() {
    assert_eq!(
        decode(&[0x00, 0x01, 0x00, 0x00, 0x00, 0x00], 0.0),
        Err(DecodeError::NotFinite)
    );
}

/// `read` gives the sample as a `Magnetometer` in microteslas.
/// @relation(SPH-LIB-DEV-040, SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn read_gives_a_magnetometer_in_microteslas() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, vec![0x04, 0x42, 0x00, 0x00, 0x00, 0x00]),
    ]));
    // 1090 counts at 1090 counts per gauss is one gauss.
    let sample: Magnetometer = dev.read().expect("bus ok").expect("sample");
    assert!(close(sample.magnetic_field_microtesla[0], 100.0, 1e-3));
    assert_eq!(sample.magnetic_field_microtesla[1], 0.0);
    dev.release().done();
}

/// `read` makes one status read and gives `None` when RDY is clear.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_gives_none_when_the_part_has_no_new_sample() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[read_reg(0x09, vec![0x00])]));
    assert_eq!(dev.read().expect("no error"), None);
    dev.release().done();
}

/// `read` ignores the LOCK bit and uses the RDY bit only.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_gives_none_when_only_the_lock_bit_is_set() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[read_reg(0x09, vec![0x02])]));
    assert_eq!(dev.read().expect("no error"), None);
    dev.release().done();
}

/// `read` gives the saturation error with the bit of the saturated axis.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn read_refuses_a_saturated_axis_with_its_channel() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, vec![0x00, 0x00, 0x00, 0x00, 0xF0, 0x00]),
    ]));
    assert_eq!(
        dev.read().expect_err("saturated"),
        Error::Saturated { channels: 0b010 }
    );
    dev.release().done();
}

/// `read` gives an error for a sample outside the range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn read_returns_out_of_range_error_for_a_count_above_the_range() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, vec![0x08, 0x00, 0x00, 0x00, 0x00, 0x00]),
    ]));
    assert_eq!(dev.read().expect_err("out of range"), Error::OutOfRange);
    dev.release().done();
}

/// `read` returns the bus error of the data read.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error_of_the_data_read() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, vec![0; 6]).with_error(ErrorKind::Other),
    ]));
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// After `set_gain`, `read` discards two samples, and the third has the new scale.
/// @relation(SPH-LIB-DEV-025, scope=function, role=Verifies)
#[test]
fn set_gain_discards_samples_until_the_part_applies_the_gain() {
    // 390 counts per gauss at the new gain: 0x0186 = 390 counts = 1 G = 100 microteslas.
    let sample = vec![0x01, 0x86, 0x00, 0x00, 0x00, 0x00];
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        write(0x01, 0xA0),
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, sample.clone()),
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, sample.clone()),
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, sample),
    ]));
    dev.set_gain(Gain::Ga4_7).expect("bus ok");
    assert_eq!(dev.gain(), Gain::Ga4_7);
    assert_eq!(dev.read().expect("bus ok"), None);
    assert_eq!(dev.read().expect("bus ok"), None);
    let s = dev
        .read()
        .expect("bus ok")
        .expect("sample with the new gain");
    assert!(close(s.magnetic_field_microtesla[0], 100.0, 1e-3));
    dev.release().done();
}

/// A read with no new sample does not use up a discard.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_with_no_new_sample_keeps_the_discard_count() {
    let sample = vec![0x01, 0x86, 0x00, 0x00, 0x00, 0x00];
    let mut dev = Hmc5883l::new(I2cMock::new(&[
        write(0x01, 0xA0),
        read_reg(0x09, vec![0x00]),
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, sample.clone()),
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, sample.clone()),
        read_reg(0x09, vec![0x01]),
        read_reg(0x03, sample),
    ]));
    dev.set_gain(Gain::Ga4_7).expect("bus ok");
    assert_eq!(dev.read().expect("bus ok"), None);
    assert_eq!(dev.read().expect("bus ok"), None);
    assert_eq!(dev.read().expect("bus ok"), None);
    assert!(dev.read().expect("bus ok").is_some());
    dev.release().done();
}

/// The part is the one that `probe` identifies, and `probe` gives the bus error.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn probe_gives_the_identity_that_configure_checks() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[identity()]));
    assert_eq!(dev.probe().expect("bus ok"), CHIP_ID_VALUE);
    dev.release().done();
}

/// The registers that the data sheet documents as writable (page 11), with the fixed bits: CRA7 is
/// 0 (table 4), CRB4 to CRB0 are 0 (table 8), MR7 to MR2 are 0 (table 10).
const WRITABLE: [crate::test_bus::Writable; 3] = [
    crate::test_bus::Writable::fixed(0x00, 0x80, 0x00),
    crate::test_bus::Writable::fixed(0x01, 0x1F, 0x00),
    crate::test_bus::Writable::fixed(0x02, 0xFC, 0x00),
];

/// The status, then the data, of one set of data that the self-test reads.
fn self_test_set(x: i16, y: i16, z: i16) -> Vec<I2cTx> {
    let mut data = Vec::new();
    data.extend_from_slice(&x.to_be_bytes());
    data.extend_from_slice(&z.to_be_bytes());
    data.extend_from_slice(&y.to_be_bytes());
    vec![read_reg(0x09, vec![0x01]), read_reg(0x03, data)]
}

/// The transactions of one gain step of the self-test: the gain, the mode, two discarded sets and
/// the judged set.
fn self_test_step(gain_register: u8, judged: [i16; 3]) -> Vec<I2cTx> {
    let mut tx = vec![write(0x01, gain_register), write(0x02, 0x00)];
    tx.extend(self_test_set(0, 0, 0));
    tx.extend(self_test_set(0, 0, 0));
    tx.extend(self_test_set(judged[0], judged[1], judged[2]));
    tx
}

/// The restore of the configuration after the self-test, at the gain of `configure`.
fn self_test_restore() -> Vec<I2cTx> {
    vec![
        write(0x00, 0x70),
        write(0x01, 0x20),
        configuration(0x70, 0x20),
    ]
}

/// `self_test` passes at gain 5 when each axis is inside 243 to 575 counts, and restores the
/// configuration of `configure`.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_passes_at_gain_5_inside_the_limits_and_restores_the_configuration() {
    let mut tx = vec![write(0x00, 0x71)];
    tx.extend(self_test_step(0xA0, [243, 575, 452]));
    tx.extend(self_test_restore());
    let mut dev = configured_device(tx);
    let mut delay = RecordingDelay::default();
    dev.self_test(&mut delay).expect("self-test passes");
    dev.release().done();
}

/// `self_test` repeats the test at gain 6 and at gain 7 with the limits of each gain, and fails
/// when an axis is outside the limits of gain 7 too. It restores the configuration after the
/// failure.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_fails_when_an_axis_is_outside_the_limits_at_each_gain() {
    let mut tx = vec![write(0x00, 0x71)];
    tx.extend(self_test_step(0xA0, [242, 300, 300]));
    tx.extend(self_test_step(0xC0, [300, 488, 300]));
    tx.extend(self_test_step(0xE0, [300, 300, 340]));
    tx.extend(self_test_restore());
    let mut dev = configured_device(tx);
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("self-test fails"),
        Error::SelfTestFailed
    );
    dev.release().done();
}

/// `self_test` passes at gain 7 at the edges of its limits, 143 and 339 counts.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_passes_at_gain_7_at_the_edges_of_its_limits() {
    let mut tx = vec![write(0x00, 0x71)];
    tx.extend(self_test_step(0xA0, [0, 0, 0]));
    tx.extend(self_test_step(0xC0, [205, 300, 300]));
    tx.extend(self_test_step(0xE0, [143, 339, 200]));
    tx.extend(self_test_restore());
    let mut dev = configured_device(tx);
    dev.self_test(&mut RecordingDelay::default())
        .expect("self-test passes at gain 7");
    dev.release().done();
}

/// After `self_test`, `read` discards two samples, because the part applies the restored gain from
/// its second measurement.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn read_discards_two_samples_after_the_self_test() {
    let mut tx = vec![write(0x00, 0x71)];
    tx.extend(self_test_step(0xA0, [400, 400, 400]));
    tx.extend(self_test_restore());
    for _ in 0..3 {
        tx.push(read_reg(0x09, vec![0x01]));
        tx.push(read_reg(0x03, vec![0x00, 0x10, 0x00, 0x00, 0x00, 0x00]));
    }
    let mut dev = configured_device(tx);
    dev.self_test(&mut RecordingDelay::default())
        .expect("self-test passes");
    assert_eq!(dev.read().expect("bus ok"), None);
    assert_eq!(dev.read().expect("bus ok"), None);
    assert!(dev.read().expect("bus ok").is_some());
    dev.release().done();
}

/// `self_test` gives `NotReady` when the part gives no set of data in 21 status reads, waits 10 ms
/// before each read, and restores the configuration.
/// @relation(SPH-LIB-DEV-059, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn self_test_gives_not_ready_after_the_bounded_status_reads() {
    let mut tx = vec![write(0x00, 0x71), write(0x01, 0xA0), write(0x02, 0x00)];
    for _ in 0..21 {
        tx.push(read_reg(0x09, vec![0x00]));
    }
    tx.extend(self_test_restore());
    let mut dev = configured_device(tx);
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.self_test(&mut delay).expect_err("no data"),
        Error::NotReady
    );
    assert_eq!(delay.waits_ns, vec![10_000_000; 21]);
    dev.release().done();
}

/// `self_test` before `configure` gives `NotConfigured`, and makes no bus access.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_refuses_a_part_that_configure_did_not_set_up() {
    let mut dev = Hmc5883l::new(I2cMock::new(&[]));
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("not configured"),
        Error::NotConfigured
    );
    dev.release().done();
}

/// `configure`, `set_gain` and `self_test` write only the registers that the data sheet
/// documents as writable, with each fixed bit at its value.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_fixed_bits() {
    use crate::test_bus::{check_register_writes, RecordingI2c};
    let mut tx = configure_sequence();
    tx.push(write(0x01, 0xE0));
    tx.push(write(0x00, 0x71));
    tx.extend(self_test_step(0xA0, [0, 0, 0]));
    tx.extend(self_test_step(0xC0, [0, 0, 0]));
    tx.extend(self_test_step(0xE0, [0, 0, 0]));
    tx.extend(vec![
        write(0x00, 0x70),
        write(0x01, 0xE0),
        configuration(0x70, 0xE0),
    ]);
    let mut dev = Hmc5883l::new(RecordingI2c::new(I2cMock::new(&tx)));
    dev.configure(&mut RecordingDelay::default())
        .expect("configure succeeds");
    dev.set_gain(Gain::Ga8_1).expect("bus ok");
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("self-test fails"),
        Error::SelfTestFailed
    );
    let mut bus = dev.release();
    check_register_writes(&bus.register_writes(), &WRITABLE);
    bus.inner.done();
}
