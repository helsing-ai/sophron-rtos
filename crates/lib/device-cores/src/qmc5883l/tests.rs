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

/// The driver reports the chip identity byte of the part.
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn probe_returns_the_chip_identity_byte() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[read_reg(0x0D, vec![0xFF])]));
    assert_eq!(dev.probe().expect("bus ok"), CHIP_ID_VALUE);
    dev.release().done();
}

/// The driver returns a wrong identity byte unchanged, so the caller can reject it.
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn probe_returns_a_wrong_identity_byte_unchanged() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[read_reg(0x0D, vec![0x48])]));
    assert_eq!(dev.probe().expect("bus ok"), 0x48);
    dev.release().done();
}

/// A bus error in the probe reaches the caller.
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn probe_returns_the_bus_error() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[
        read_reg(0x0D, vec![0]).with_error(ErrorKind::Other)
    ]));
    assert_eq!(
        dev.probe().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

fn identity() -> I2cTx {
    read_reg(0x0D, vec![0xFF])
}

fn configuration(c1: u8, c2: u8, period: u8) -> I2cTx {
    read_reg(0x09, vec![c1, c2, period])
}

/// The transactions of a successful `configure`.
fn configure_sequence() -> Vec<I2cTx> {
    vec![
        identity(),
        write(0x0B, 0x01),
        write(0x09, 0x09),
        write(0x0A, 0x00),
        configuration(0x09, 0x00, 0x01),
    ]
}

fn configured_device(mut extra: Vec<I2cTx>) -> Qmc5883l<I2cMock> {
    let mut tx = configure_sequence();
    tx.append(&mut extra);
    let mut dev = Qmc5883l::new(I2cMock::new(&tx));
    dev.configure(&mut RecordingDelay::default())
        .expect("configure succeeds");
    dev
}

/// `configure` checks the identity, writes the set/reset period, control 1 and control 2 in this
/// order, reads the three registers back, and asks the caller's delay for no wait.
/// @relation(SPH-LIB-DEV-026, SPH-LIB-DEV-014, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_writes_registers_in_order_and_reads_them_back_without_a_wait() {
    let mut dev = Qmc5883l::new(I2cMock::new(&configure_sequence()));
    let mut delay = RecordingDelay::default();
    dev.configure(&mut delay).expect("configure succeeds");
    assert!(delay.waits_ns.is_empty());
    dev.release().done();
}

/// `configure` refuses a part with a wrong identity, and writes nothing.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_part_before_any_write() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[read_reg(0x0D, vec![0x48])]));
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("wrong part"),
        Error::WrongPart
    );
    dev.release().done();
}

/// `configure` refuses each register that does not read back.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_register_that_does_not_read_back() {
    for readback in [[0x00, 0x00, 0x01], [0x09, 0x80, 0x01], [0x09, 0x00, 0x00]] {
        let mut dev = Qmc5883l::new(I2cMock::new(&[
            identity(),
            write(0x0B, 0x01),
            write(0x09, 0x09),
            write(0x0A, 0x00),
            configuration(readback[0], readback[1], readback[2]),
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
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn configure_stops_at_the_first_bus_error() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[
        identity(),
        write(0x0B, 0x01),
        write(0x09, 0x09).with_error(ErrorKind::Other),
    ]));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.configure(&mut delay).expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// `health` before `configure` gives an error.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_refuses_a_part_that_configure_did_not_set_up() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[]));
    assert_eq!(
        dev.health().expect_err("not configured"),
        Error::NotConfigured
    );
    dev.release().done();
}

/// `health` passes when the registers hold the written values.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_passes_when_the_configuration_is_unchanged() {
    let mut dev = configured_device(vec![configuration(0x09, 0x00, 0x01)]);
    dev.health().expect("configuration unchanged");
    dev.release().done();
}

/// `health` finds each register that the part reset.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_register() {
    let mut dev = configured_device(vec![
        configuration(0x00, 0x00, 0x01),
        configuration(0x09, 0x01, 0x01),
        configuration(0x09, 0x00, 0x00),
    ]);
    for _ in 0..3 {
        assert_eq!(dev.health().expect_err("changed"), Error::ConfigurationLost);
    }
    dev.release().done();
}

/// `health` gives the bus error.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_returns_the_bus_error() {
    let mut dev = configured_device(vec![read_reg(0x09, vec![0; 3]).with_error(ErrorKind::Other)]);
    assert_eq!(
        dev.health().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// `decode` reads little-endian axes in the order X, Y, Z into teslas.
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn decode_reads_little_endian_x_y_z_into_teslas() {
    // X = 256, Y = 64, Z = 128 counts (vector of the C++ test).
    let s = decode(&[0x00, 0x01, 0x40, 0x00, 0x80, 0x00]).expect("no overflow");
    assert!(
        close(
            s.magnetic_field_microtesla[0],
            256.0 / 12_000.0 * 100.0,
            1e-5
        ),
        "x"
    );
    assert!(
        close(
            s.magnetic_field_microtesla[1],
            64.0 / 12_000.0 * 100.0,
            1e-5
        ),
        "y"
    );
    assert!(
        close(
            s.magnetic_field_microtesla[2],
            128.0 / 12_000.0 * 100.0,
            1e-5
        ),
        "z"
    );
}

/// `decode` keeps the sign of a negative axis.
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn decode_keeps_the_sign_of_a_negative_axis() {
    // Y = -12000 counts is -1 G, that is -100 microteslas.
    let s = decode(&[0x00, 0x00, 0x20, 0xD1, 0x00, 0x00]).expect("no overflow");
    let y = s.magnetic_field_microtesla[1];
    assert!(close(y, -100.0, 1e-3), "y={y}");
}

/// An axis at either limit of the 16-bit format gives the saturation error with the bit of that
/// axis, not a sample, in each position.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn decode_refuses_an_axis_at_either_format_limit_and_names_it() {
    for axis in 0..3 {
        for limit in [FORMAT_MIN, FORMAT_MAX] {
            let mut d = [0x00u8; 6];
            d[axis * 2..axis * 2 + 2].copy_from_slice(&limit.to_le_bytes());
            assert_eq!(
                decode(&d),
                Err(DecodeError::Saturated {
                    channels: 1 << axis
                }),
                "axis {axis} at {limit}"
            );
        }
    }
}

/// Each saturated axis has its bit in the mask.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn decode_names_each_saturated_axis() {
    let mut d = [0x00u8; 6];
    d[0..2].copy_from_slice(&FORMAT_MAX.to_le_bytes());
    d[4..6].copy_from_slice(&FORMAT_MIN.to_le_bytes());
    assert_eq!(decode(&d), Err(DecodeError::Saturated { channels: 0b101 }));
}

/// One count inside each limit of the format decodes as a measurement.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn decode_accepts_one_count_inside_each_format_limit() {
    let mut d = [0x00u8; 6];
    d[0..2].copy_from_slice(&(FORMAT_MAX - 1).to_le_bytes());
    d[2..4].copy_from_slice(&(FORMAT_MIN + 1).to_le_bytes());
    let s = decode(&d).expect("not saturated");
    assert!(close(
        s.magnetic_field_microtesla[0],
        32_766.0 / COUNTS_PER_GAUSS * 100.0,
        1e-3
    ));
    assert!(close(
        s.magnetic_field_microtesla[1],
        -32_767.0 / COUNTS_PER_GAUSS * 100.0,
        1e-3
    ));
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
        Error::NotFinite,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::WrongPart
            | Error::ReadBackMismatch
            | Error::NotConfigured
            | Error::ConfigurationLost
            | Error::NotFinite => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// `read` gives the sample as a `Magnetometer` in microteslas.
/// @relation(SPH-LIB-DEV-040, SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn read_gives_a_magnetometer_in_microteslas() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[
        read_reg(0x06, vec![0x01]),
        read_reg(0x00, vec![0xE0, 0x2E, 0x00, 0x00, 0x00, 0x00]),
    ]));
    // 12000 counts at 12000 counts per gauss is one gauss.
    let sample: Magnetometer = dev.read().expect("bus ok").expect("sample");
    assert!(close(sample.magnetic_field_microtesla[0], 100.0, 1e-3));
    assert_eq!(sample.magnetic_field_microtesla[1], 0.0);
    dev.release().done();
}

/// `read` makes one status read and gives `None` when DRDY is clear.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_gives_none_when_the_part_has_no_new_sample() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[read_reg(0x06, vec![0x00])]));
    assert_eq!(dev.read().expect("no error"), None);
    dev.release().done();
}

/// `read` uses the DRDY bit only: the OVL and DOR bits do not make a sample.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_gives_none_when_only_the_overflow_bits_are_set() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[read_reg(0x06, vec![0x06])]));
    assert_eq!(dev.read().expect("no error"), None);
    dev.release().done();
}

/// `read` gives the saturation error with the bit of each saturated axis.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn read_refuses_a_saturated_axis_with_its_channel() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[
        read_reg(0x06, vec![0x03]),
        read_reg(0x00, vec![0x00, 0x00, 0x00, 0x80, 0x00, 0x00]),
        read_reg(0x06, vec![0x03]),
        read_reg(0x00, vec![0x00, 0x00, 0x00, 0x00, 0xFF, 0x7F]),
    ]));
    assert_eq!(
        dev.read().expect_err("saturated"),
        Error::Saturated { channels: 0b010 }
    );
    assert_eq!(
        dev.read().expect_err("saturated"),
        Error::Saturated { channels: 0b100 }
    );
    dev.release().done();
}

/// `configure` writes only the registers that the data sheet documents as writable, and writes
/// the read-only bits 5 to 1 of control 2 as zero (table 13).
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn configure_writes_only_the_writable_registers_of_the_data_sheet() {
    use crate::test_bus::{check_register_writes, RecordingI2c, Writable};
    let writable = [
        Writable::free(0x09),
        Writable::fixed(0x0A, 0x3E, 0x00),
        Writable::free(0x0B),
    ];
    let mut dev = Qmc5883l::new(RecordingI2c::new(I2cMock::new(&configure_sequence())));
    dev.configure(&mut RecordingDelay::default())
        .expect("configure succeeds");
    let mut bus = dev.release();
    check_register_writes(&bus.register_writes(), &writable);
    bus.inner.done();
}

/// `configure` turns on the DRDY pin: INT_ENB, bit 0 of control 2, is zero.
/// @relation(SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn configure_turns_on_the_data_ready_pin() {
    use crate::test_bus::RecordingI2c;
    let mut dev = Qmc5883l::new(RecordingI2c::new(I2cMock::new(&configure_sequence())));
    dev.configure(&mut RecordingDelay::default())
        .expect("configure succeeds");
    let mut bus = dev.release();
    let control2 = bus
        .register_writes()
        .into_iter()
        .find(|(reg, _)| *reg == 0x0A)
        .expect("configure writes control 2");
    assert_eq!(control2.1 & 0x01, 0, "INT_ENB = 0 turns the pin on");
    bus.inner.done();
}

/// `read` returns the bus error of the status read.
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error_of_the_status_read() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[
        read_reg(0x06, vec![0]).with_error(ErrorKind::Other)
    ]));
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// `read` returns the bus error of the data read.
/// @relation(SPH-LIB-DEV-026, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error_of_the_data_read() {
    let mut dev = Qmc5883l::new(I2cMock::new(&[
        read_reg(0x06, vec![0x01]),
        read_reg(0x00, vec![0; 6]).with_error(ErrorKind::Other),
    ]));
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}
