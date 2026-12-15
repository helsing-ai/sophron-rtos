// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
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

fn close(a: f32, b: f32) -> bool {
    (a - b).abs() <= 1.0e-4
}

fn identity_ok() -> Vec<I2cTx> {
    vec![read_reg(0, 0x48), read_reg(1, 0x0C)]
}

fn reset_ok() -> Vec<I2cTx> {
    vec![write(0x32, 0x01), read_reg(0x32, 0x00)]
}

fn write(reg: u8, val: u8) -> I2cTx {
    I2cTx::write(ADDRESS, vec![reg, val])
}

fn read_reg(reg: u8, val: u8) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![reg], vec![val])
}

fn read_data(bytes: [u8; 6]) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![0x11], bytes.to_vec())
}

/// The driver reports the identity byte when WIA1 and WIA2 match.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn probe_returns_identity_when_both_registers_match() {
    let mut dev = Ak09918c::new(I2cMock::new(&[read_reg(0, 0x48), read_reg(1, 0x0C)]));
    assert_eq!(dev.probe().expect("bus ok"), CHIP_ID_VALUE);
    dev.release().done();
}

/// A part with a wrong company ID or device ID never reports the identity byte.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn probe_rejects_a_wrong_company_or_device_id() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        read_reg(0, 0xFF),
        read_reg(1, 0xFF),
        read_reg(0, 0x48),
        read_reg(1, 0xFF),
    ]));
    assert_eq!(dev.probe().expect("bus ok"), 0xFF);
    assert_eq!(dev.probe().expect("bus ok"), 0x00);
    dev.release().done();
}

/// A bus error in the probe reaches the caller.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn probe_returns_the_bus_error() {
    let mut dev = Ak09918c::new(I2cMock::new(&[I2cTx::write_read(
        ADDRESS,
        vec![0],
        vec![0],
    )
    .with_error(ErrorKind::Other)]));
    assert_eq!(
        dev.probe().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// `configure` resets the part, goes through power-down and starts the 100 Hz
/// mode, with each wait taken from the caller.
/// @relation(SPH-LIB-DEV-023, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_resets_then_starts_continuous_mode_with_waits_from_the_caller() {
    let mut tx = identity_ok();
    tx.extend(reset_ok());
    tx.extend([write(0x31, 0x00), write(0x31, 0x08), read_reg(0x31, 0x08)]);
    let mut dev = Ak09918c::new(I2cMock::new(&tx));
    let mut delay = RecordingDelay::default();
    dev.configure(&mut delay).expect("bus ok");
    assert_eq!(delay.waits_ns, vec![10_000_000, 100_000_000, 10_000_000]);
    dev.release().done();
}

/// The reset waits again while the reset bit stays set, and ends when it clears.
/// @relation(SPH-LIB-DEV-023, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn reset_waits_until_the_reset_bit_clears() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        write(0x32, 0x01),
        read_reg(0x32, 0x01),
        read_reg(0x32, 0x01),
        read_reg(0x32, 0x00),
    ]));
    let mut delay = RecordingDelay::default();
    dev.reset(&mut delay).expect("reset completes");
    assert_eq!(delay.waits_ns, vec![10_000_000; 3]);
    dev.release().done();
}

/// A reset bit that never clears gives an error after 11 reads.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn reset_times_out_when_the_reset_bit_never_clears() {
    let mut tx = vec![write(0x32, 0x01)];
    tx.extend((0..11).map(|_| read_reg(0x32, 0x01)));
    let mut dev = Ak09918c::new(I2cMock::new(&tx));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.reset(&mut delay).expect_err("never clears"),
        Error::ResetTimeout
    );
    dev.release().done();
}

/// A bus error in the reset write reaches the caller, and no mode write follows.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn configure_stops_at_a_failed_reset_write() {
    let mut tx = identity_ok();
    tx.push(write(0x32, 0x01).with_error(ErrorKind::Other));
    let mut dev = Ak09918c::new(I2cMock::new(&tx));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.configure(&mut delay).expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// A failed write of the second mode value reaches the caller.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn set_mode_returns_the_error_of_the_mode_write() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        write(0x31, 0x00),
        write(0x31, 0x02).with_error(ErrorKind::Other),
    ]));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.set_mode(Mode::Continuous10Hz, &mut delay)
            .expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// Each mode writes its CNTL2 value.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn each_mode_has_its_register_value() {
    assert_eq!(Mode::Continuous10Hz.register_value(), 0x02);
    assert_eq!(Mode::Continuous20Hz.register_value(), 0x04);
    assert_eq!(Mode::Continuous50Hz.register_value(), 0x06);
    assert_eq!(Mode::Continuous100Hz.register_value(), 0x08);
}

/// Known bytes decode into the shared type in microteslas, at 0.15 microtesla per count.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_scales_known_counts_to_microteslas() {
    // X = 0x1234, Y = 0x5678, Z = 0x9ABC as signed.
    let s = decode(&[0x34, 0x12, 0x78, 0x56, 0xBC, 0x9A], 0).expect("no overflow");
    assert!(close(s.magnetic_field_microtesla[0], 4660.0 * 0.15));
    assert!(close(s.magnetic_field_microtesla[1], 22136.0 * 0.15));
    assert!(close(s.magnetic_field_microtesla[2], -25924.0 * 0.15));
}

/// Negative counts decode into negative microteslas.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn decode_keeps_the_sign_of_negative_axes() {
    let s = decode(&[156, 255, 56, 255, 212, 254], 0).expect("no overflow");
    assert!(close(s.magnetic_field_microtesla[0], -100.0 * 0.15));
    assert!(close(s.magnetic_field_microtesla[1], -200.0 * 0.15));
    assert!(close(s.magnetic_field_microtesla[2], -300.0 * 0.15));
}

/// The counts at the ends of the measuring range decode without a fault.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn decode_handles_the_ends_of_the_range() {
    // -32751 and 32751 are 0x8011 and 0x7FEF, one count inside each limit of the format.
    let s = decode(&[0x11, 0x80, 0x00, 0x00, 0xEF, 0x7F], 0).expect("in range");
    assert!(close(s.magnetic_field_microtesla[0], -32751.0 * 0.15));
    assert_eq!(s.magnetic_field_microtesla[1], 0.0);
    assert!(close(s.magnetic_field_microtesla[2], 32751.0 * 0.15));
}

/// A count at a limit of the format, -32752 or 32752, gives the saturation error with the bit of
/// that axis.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn decode_refuses_a_count_at_a_format_limit_and_names_it() {
    for axis in 0..3 {
        for limit in [-32752i16, 32752] {
            let mut data = [0u8; 6];
            data[axis * 2..axis * 2 + 2].copy_from_slice(&limit.to_le_bytes());
            assert_eq!(
                decode(&data, 0),
                Err(DecodeError::Saturated {
                    channels: 1 << axis
                }),
                "axis {axis} at {limit}"
            );
        }
    }
    let mut both = [0u8; 6];
    both[0..2].copy_from_slice(&32752i16.to_le_bytes());
    both[2..4].copy_from_slice(&(-32752i16).to_le_bytes());
    assert_eq!(
        decode(&both, 0),
        Err(DecodeError::Saturated { channels: 0b011 })
    );
}

/// A count outside the format is a fault, not a saturation, also when another axis is saturated.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_count_outside_the_format_wins_over_a_saturated_axis() {
    let mut data = [0u8; 6];
    data[0..2].copy_from_slice(&32752i16.to_le_bytes());
    data[2..4].copy_from_slice(&32753i16.to_le_bytes());
    assert_eq!(decode(&data, 0), Err(DecodeError::OutOfRange));
}

/// `read` gives the saturation error with the bit of the saturated axis, and ends the sample.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn read_refuses_a_saturated_axis_with_its_channel() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        read_reg(0x10, 0x01),
        read_data([0, 0, 0, 0, 0xF0, 0x7F]),
        read_reg(0x18, 0x00),
    ]));
    assert_eq!(
        dev.read().expect_err("saturated"),
        Error::Saturated { channels: 0b100 }
    );
    dev.release().done();
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::NotReady,
        Error::ResetTimeout,
        Error::Overflow,
        Error::OutOfRange,
        Error::WrongIdentity,
        Error::ReadBackMismatch,
        Error::ConfigurationLost,
        Error::NotConfigured,
        Error::SelfTestFailed,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::NotReady
            | Error::ResetTimeout
            | Error::Overflow
            | Error::OutOfRange
            | Error::WrongIdentity
            | Error::ReadBackMismatch
            | Error::ConfigurationLost
            | Error::NotConfigured
            | Error::SelfTestFailed => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// `configure` and `self_test` write only CNTL2 and CNTL3, the read/write registers of table
/// 11.2, with the fixed bits at zero, and each CNTL2 value is a permitted mode code.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_fixed_bits() {
    use crate::test_bus::{check_register_writes, RecordingI2c, Writable};
    let writable = [
        Writable::fixed(0x31, 0xE0, 0x00),
        Writable::fixed(0x32, 0xFE, 0x00),
    ];
    let mut tx = configure_tx_until_mode(0x08);
    tx.extend(self_test_tx([100, 0, 206, 255, 12, 254], restore_tx()));
    let mut dev = Ak09918c::new(RecordingI2c::new(I2cMock::new(&tx)));
    dev.configure(&mut RecordingDelay::default())
        .expect("configured");
    dev.self_test(&mut RecordingDelay::default())
        .expect("passes");
    let mut bus = dev.release();
    let writes = bus.register_writes();
    check_register_writes(&writes, &writable);
    let mode_codes = [0x00, 0x01, 0x02, 0x04, 0x06, 0x08, 0x10];
    for (register, value) in writes {
        if register == 0x31 {
            assert!(mode_codes.contains(&value), "CNTL2 = 0x{value:02X}");
        }
    }
    bus.inner.done();
}

/// A count outside -32752 to 32752 gives an error on each axis.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn decode_refuses_a_count_outside_the_range() {
    // -32753 and 32753 are 0x800F and 0x7FF1.
    for axis in 0..3 {
        for bytes in [[0x0F, 0x80], [0xF1, 0x7F]] {
            let mut data = [0u8; 6];
            data[axis * 2..axis * 2 + 2].copy_from_slice(&bytes);
            assert_eq!(decode(&data, 0), Err(DecodeError::OutOfRange));
        }
    }
}

/// A set HOFL bit gives an error and never a value, even with saturated data.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn decode_refuses_a_sample_with_the_overflow_bit() {
    let saturated = [0xFF, 0x7F, 0xFF, 0x7F, 0xFF, 0x7F];
    assert_eq!(decode(&saturated, ST2_HOFL), Err(DecodeError::Overflow));
    assert!(decode(&[0; 6], !ST2_HOFL).is_ok());
}

/// The data overrun bit comes from ST1 bit 1 and does not stop a sample.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn data_overrun_reads_bit_1_of_st1() {
    assert!(data_overrun(0x03));
    assert!(!data_overrun(0x01));
}

/// `read` reads ST1 once, then six data bytes, then ST2, with no wait.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_reads_status_then_data_then_st2() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        read_reg(0x10, 0x01),
        read_data([156, 255, 56, 255, 212, 254]),
        read_reg(0x18, 0x00),
    ]));
    let s = dev.read().expect("bus ok").expect("sample");
    assert!(close(s.magnetic_field_microtesla[0], -100.0 * 0.15));
    dev.release().done();
}

/// A read with DRDY clear gives `None` after one ST1 read.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_gives_none_when_no_sample_is_ready() {
    let mut dev = Ak09918c::new(I2cMock::new(&[read_reg(0x10, 0x00)]));
    assert_eq!(dev.read().expect("bus ok"), None);
    dev.release().done();
}

/// A sample with ST1 DOR set and DRDY set still reads, as in the C++ driver.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn read_accepts_a_sample_with_the_overrun_bit() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        read_reg(0x10, 0x03),
        read_data([0; 6]),
        read_reg(0x18, 0x00),
    ]));
    assert!(dev.read().expect("bus ok").is_some());
    dev.release().done();
}

/// `read` returns an overflow error and still reads ST2 to end the sample.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn read_returns_overflow_when_st2_has_the_overflow_bit() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        read_reg(0x10, 0x01),
        read_data([0xFF, 0x7F, 0xFF, 0x7F, 0xFF, 0x7F]),
        read_reg(0x18, ST2_HOFL),
    ]));
    assert_eq!(dev.read().expect_err("overflow"), Error::Overflow);
    dev.release().done();
}

/// `read` gives an error for a count outside the range, and ends the sample.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn read_returns_out_of_range_for_a_count_outside_the_range() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        read_reg(0x10, 0x01),
        read_data([0x0F, 0x80, 0, 0, 0, 0]),
        read_reg(0x18, 0x00),
    ]));
    assert_eq!(dev.read().expect_err("range"), Error::OutOfRange);
    dev.release().done();
}

/// A bus error in the ST1 read is an error and never a zero status.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error_of_the_status_read() {
    let mut dev = Ak09918c::new(I2cMock::new(&[I2cTx::write_read(
        ADDRESS,
        vec![0x10],
        vec![0],
    )
    .with_error(ErrorKind::Other)]));
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// A bus error in the data read is an error and never a zero sample.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error_of_the_data_read() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        read_reg(0x10, 0x01),
        I2cTx::write_read(ADDRESS, vec![0x11], vec![0; 6]).with_error(ErrorKind::Other),
    ]));
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// A bus error in the ST2 read is an error and never a sample without ST2.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error_of_the_st2_read() {
    let mut dev = Ak09918c::new(I2cMock::new(&[
        read_reg(0x10, 0x01),
        read_data([0; 6]),
        I2cTx::write_read(ADDRESS, vec![0x18], vec![0]).with_error(ErrorKind::Other),
    ]));
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

fn self_test_tx(data: [u8; 6], ending: Vec<I2cTx>) -> Vec<I2cTx> {
    let mut tx = vec![
        write(0x31, 0x00),
        write(0x31, 0x10),
        read_reg(0x10, 0x01),
        read_data(data),
        read_reg(0x18, 0x00),
    ];
    tx.extend(ending);
    tx
}

/// The restore of the 100 Hz mode of `configure` after the self-test.
fn restore_tx() -> Vec<I2cTx> {
    vec![write(0x31, 0x00), write(0x31, 0x08), read_reg(0x31, 0x08)]
}

/// A part that `configure` set up, with the transactions of `extra` after it.
fn configured_device(extra: Vec<I2cTx>) -> Ak09918c<I2cMock> {
    let mut tx = configure_tx_until_mode(0x08);
    tx.extend(extra);
    let mut dev = Ak09918c::new(I2cMock::new(&tx));
    dev.configure(&mut RecordingDelay::default())
        .expect("configured");
    dev
}

/// The self-test passes for X = 100, Y = -50, Z = -500, and restores the mode of `configure`
/// through power-down.
/// @relation(SPH-LIB-DEV-059, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn self_test_passes_for_counts_inside_the_limits_and_restores_the_mode() {
    let mut dev = configured_device(self_test_tx([100, 0, 206, 255, 12, 254], restore_tx()));
    let mut delay = RecordingDelay::default();
    dev.self_test(&mut delay).expect("passes");
    assert_eq!(
        delay.waits_ns,
        vec![100_000_000, 10_000_000, 100_000_000, 10_000_000]
    );
    dev.release().done();
}

/// The self-test fails for a Z count above -150, and restores the mode of `configure`.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_fails_for_counts_outside_the_limits_and_restores_the_mode() {
    // Z = -149.
    let mut dev = configured_device(self_test_tx([0, 0, 0, 0, 0x6B, 0xFF], restore_tx()));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.self_test(&mut delay).expect_err("fails"),
        Error::SelfTestFailed
    );
    dev.release().done();
}

/// A self-test result with HOFL set fails, also with counts inside the limits.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_fails_when_st2_has_the_overflow_bit() {
    let mut tx = vec![
        write(0x31, 0x00),
        write(0x31, 0x10),
        read_reg(0x10, 0x01),
        read_data([100, 0, 206, 255, 12, 254]),
        read_reg(0x18, ST2_HOFL),
    ];
    tx.extend(restore_tx());
    let mut dev = configured_device(tx);
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("overflow"),
        Error::SelfTestFailed
    );
    dev.release().done();
}

/// The self-test before `configure` gives `NotConfigured` and makes no bus access.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_refuses_a_part_that_configure_did_not_set_up() {
    let mut dev = Ak09918c::new(I2cMock::new(&[]));
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("not configured"),
        Error::NotConfigured
    );
    dev.release().done();
}

/// The self-test limits include their end values.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn self_test_limits_include_the_end_values() {
    assert!(self_test_passes(&[200, 0, 0x38, 0xFF, 0x18, 0xFC]));
    assert!(self_test_passes(&[0x38, 0xFF, 200, 0, 0x6A, 0xFF]));
    assert!(!self_test_passes(&[201, 0, 0, 0, 0x18, 0xFC]));
    assert!(!self_test_passes(&[0, 0, 0, 0, 0x17, 0xFC]));
}

/// A self-test with no ready bit ends with `NotReady`, does not loop, and restores the mode.
/// @relation(SPH-LIB-DEV-023, SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_gives_not_ready_when_the_ready_bit_never_comes() {
    let mut tx = vec![write(0x31, 0x00), write(0x31, 0x10)];
    tx.extend((0..11).map(|_| read_reg(0x10, 0x00)));
    tx.extend(restore_tx());
    let mut dev = configured_device(tx);
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.self_test(&mut delay).expect_err("never ready"),
        Error::NotReady
    );
    dev.release().done();
}

/// A bus error in the self-test power-down write reaches the caller, after the restore.
/// @relation(SPH-LIB-DEV-023, scope=function, role=Verifies)
#[test]
fn self_test_returns_the_bus_error_of_the_first_write() {
    let mut tx = vec![write(0x31, 0x00).with_error(ErrorKind::Other)];
    tx.extend(restore_tx());
    let mut dev = configured_device(tx);
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.self_test(&mut delay).expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

fn configure_tx_until_mode(readback: u8) -> Vec<I2cTx> {
    let mut tx = identity_ok();
    tx.extend(reset_ok());
    tx.extend([
        write(0x31, 0x00),
        write(0x31, 0x08),
        read_reg(0x31, readback),
    ]);
    tx
}

/// `configure` refuses another part, and writes nothing.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_identity() {
    let mut dev = Ak09918c::new(I2cMock::new(&[read_reg(0, 0x48), read_reg(1, 0x00)]));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.configure(&mut delay).expect_err("wrong part"),
        Error::WrongIdentity
    );
    dev.release().done();
}

/// `configure` refuses a CNTL2 that does not read back the mode.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_mode_that_does_not_read_back() {
    let mut dev = Ak09918c::new(I2cMock::new(&configure_tx_until_mode(0x00)));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.configure(&mut delay).expect_err("no read-back"),
        Error::ReadBackMismatch
    );
    dev.release().done();
}

/// `health` before `configure` gives an error and reads nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_refuses_before_configure() {
    let mut dev = Ak09918c::new(I2cMock::new(&[]));
    assert_eq!(
        dev.health().expect_err("not configured"),
        Error::NotConfigured
    );
    dev.release().done();
}

/// `health` reads CNTL2 only, and passes when it holds the written mode.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_passes_when_the_mode_is_unchanged() {
    let mut tx = configure_tx_until_mode(0x08);
    tx.push(read_reg(0x31, 0x08));
    let mut dev = Ak09918c::new(I2cMock::new(&tx));
    let mut delay = RecordingDelay::default();
    dev.configure(&mut delay).expect("configured");
    let waits = delay.waits_ns.len();
    dev.health().expect("healthy");
    assert_eq!(delay.waits_ns.len(), waits);
    dev.release().done();
}

/// `health` finds a CNTL2 that a reset of the part changed.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_mode_register() {
    let mut tx = configure_tx_until_mode(0x08);
    tx.push(read_reg(0x31, 0x00));
    let mut dev = Ak09918c::new(I2cMock::new(&tx));
    let mut delay = RecordingDelay::default();
    dev.configure(&mut delay).expect("configured");
    assert_eq!(dev.health().expect_err("lost"), Error::ConfigurationLost);
    dev.release().done();
}
