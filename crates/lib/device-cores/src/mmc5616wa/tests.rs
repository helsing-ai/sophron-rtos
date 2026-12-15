// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

/// A delay that records the length of each wait, in nanoseconds.
#[derive(Default)]
struct RecordingDelay {
    waits_ns: Vec<u32>,
}

impl RecordingDelay {
    fn total_ms(&self) -> u64 {
        self.waits_ns.iter().map(|ns| u64::from(*ns)).sum::<u64>() / 1_000_000
    }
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

// Vector of the C++ test `SuccessfulMagneticMeasurementRead`.
const BURST_A: [u8; 9] = [0x80, 0x47, 0x80, 0x12, 0x7F, 0xE8, 0x80, 0x20, 0x80];
// Vector of the C++ test `MagneticDataConversion`.
const BURST_B: [u8; 9] = [0x80, 0x03, 0x7F, 0xFC, 0x80, 0x00, 0xE0, 0x80, 0x00];

fn microtesla(counts: i32) -> f32 {
    counts as f32 * 6.25e-3
}

fn field(sample: &Magnetometer) -> [f32; 3] {
    sample.magnetic_field_microtesla
}

// Auto_SR_en is bit 5 of internal control 0, and Cmm_freq_en is bit 7 (data sheet v1.7, page 13).
const CTRL0_AUTO_SR: u8 = 0x20;
const CTRL0_AUTO_SR_AND_CMM_FREQ: u8 = 0xA0;

fn configure_transactions() -> Vec<I2cTx> {
    vec![
        read_reg(0x39, vec![0x11]),
        write(0x1C, 0x80),
        write(0x1C, 0x00),
        write(0x1B, CTRL0_AUTO_SR),
        write(0x1B, 0x08),
        write(0x1B, 0x10),
        write(0x1D, 0x00),
        write(0x1A, 0xFF),
        write(0x1B, CTRL0_AUTO_SR_AND_CMM_FREQ),
        write(0x1D, 0x90),
        read_reg(0x1C, vec![0x00]),
        read_reg(0x1A, vec![0xFF]),
        read_reg(0x1D, vec![0x90]),
    ]
}

/// `probe` returns the product identification register.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn probe_returns_the_product_identification_byte() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x39, vec![0x11]),
        read_reg(0x39, vec![0x22]),
    ]));
    assert_eq!(dev.probe().expect("bus ok"), CHIP_ID_VALUE);
    assert_eq!(dev.probe().expect("bus ok"), 0x22);
    dev.release().done();
}

/// A bus error in the probe reaches the caller.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn probe_returns_the_bus_error() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x39, vec![0]).with_error(ErrorKind::Other)
    ]));
    assert_eq!(
        dev.probe().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// `configure` resets, writes the bandwidth, pulses SET and RESET, and starts continuous mode,
/// with each wait from the caller.
/// @relation(SPH-LIB-DEV-024, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_runs_reset_set_reset_and_continuous_mode_with_waits_from_the_caller() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&configure_transactions()));
    let mut delay = RecordingDelay::default();
    dev.configure(&mut delay).expect("bus ok");
    // 20 + 10 after the reset, 1 + 10 after SET, 1 + 10 after RESET.
    assert_eq!(delay.total_ms(), 52);
    dev.release().done();
}

/// `configure` writes the bandwidth and the rate of the settings.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn configure_writes_the_bandwidth_and_the_rate_of_the_settings() {
    let mut expected = configure_transactions();
    expected[2] = write(0x1C, 0x03);
    expected[7] = write(0x1A, 0x40);
    expected[10] = read_reg(0x1C, vec![0x03]);
    expected[11] = read_reg(0x1A, vec![0x40]);
    let config = Config {
        bandwidth: Bandwidth::Bw11,
        odr: NonZeroU8::new(0x40).expect("non-zero"),
    };
    let mut dev = Mmc5616wa::with_config(I2cMock::new(&expected), config);
    dev.configure(&mut RecordingDelay::default())
        .expect("bus ok");
    dev.release().done();
}

/// A bus error in `configure` stops the sequence at the failed write.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn configure_stops_at_the_first_bus_error() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x39, vec![0x11]),
        write(0x1C, 0x80),
        write(0x1C, 0x00),
        write(0x1B, CTRL0_AUTO_SR).with_error(ErrorKind::Other),
    ]));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.configure(&mut delay).expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    assert_eq!(delay.total_ms(), 30);
    dev.release().done();
}

/// Each bandwidth maps to its register value.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn bandwidth_register_values_match_the_c_plus_plus_constants() {
    assert_eq!(Bandwidth::Bw00.register_value(), 0x00);
    assert_eq!(Bandwidth::Bw01.register_value(), 0x01);
    assert_eq!(Bandwidth::Bw10.register_value(), 0x02);
    assert_eq!(Bandwidth::Bw11.register_value(), 0x03);
}

/// The 20-bit assembly takes bits 3:0 from the high nibble of the low byte.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn assemble_raw_joins_three_bytes_into_twenty_bits() {
    assert_eq!(assemble_raw(0x80, 0x03, 0xE0), 0x8003E);
    assert_eq!(assemble_raw(0x00, 0x00, 0x00), 0);
    assert_eq!(assemble_raw(0xFF, 0xFF, 0xFF), 0xF_FFFF);
    // The low nibble of the low byte is not data.
    assert_eq!(assemble_raw(0x12, 0x34, 0x5F), 0x12345);
}

/// `decode` turns a burst into teslas, in the order X, Y, Z.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn decode_returns_teslas_in_the_order_x_y_z() {
    let s = field(&decode(&BURST_A));
    // X 0x80478, Y 0x80122, Z 0x7FE88 (-376 counts) against the midpoint 0x80000.
    assert!(close(s[0], microtesla(1144), 1e-6), "x");
    assert!(close(s[1], microtesla(290), 1e-6), "y");
    assert!(close(s[2], microtesla(-376), 1e-6), "z");
}

/// `decode` keeps the sign of an axis below the midpoint.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn decode_keeps_the_sign_of_an_axis_below_the_midpoint() {
    let s = field(&decode(&BURST_B));
    // X 0x8003E is +62 counts, Y 0x7FFC8 is -56 counts, Z is the midpoint.
    assert!(close(s[0], microtesla(62), 1e-6), "x");
    assert!(close(s[1], microtesla(-56), 1e-6), "y");
    assert_eq!(s[2], 0.0);
}

/// The extreme raw values give the extreme fields.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn decode_maps_the_extreme_raw_values_to_the_range_ends() {
    let low = field(&decode(&[0; 9]));
    let high = field(&decode(&[0xFF; 9]));
    for axis in 0..3 {
        assert_eq!(low[axis], microtesla(-524_288));
        assert_eq!(high[axis], microtesla(524_287));
    }
    assert!(close(low[0], -3276.8, 1e-3));
}

/// The temperature register covers -75 to 125 degrees Celsius at 0.8 per count.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn decode_temperature_maps_the_register_to_celsius() {
    assert!(close(decode_temperature(0), -75.0, 0.1));
    assert!(close(decode_temperature(125), 25.0, 0.1));
    assert!(close(decode_temperature(250), 125.0, 0.1));
}

/// `read` checks the status once, reads nine bytes and decodes them into microteslas.
/// @relation(SPH-LIB-DEV-024, SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn read_returns_a_magnetometer_sample_in_microteslas_when_the_done_bit_is_set() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x18, vec![0x40]),
        read_reg(0x00, BURST_A.to_vec()),
    ]));
    let s = dev.read().expect("bus ok").expect("sample");
    assert!(close(field(&s)[0], microtesla(1144), 1e-6));
    assert!(close(field(&s)[2], microtesla(-376), 1e-6));
    dev.release().done();
}

/// A read with a clear done bit gives `None` and reads no data register.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_gives_none_when_the_part_has_no_new_sample() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x18, vec![0x00]),
        read_reg(0x18, vec![0x80]),
    ]));
    assert_eq!(dev.read().expect("no error"), None);
    assert_eq!(dev.read().expect("temperature bit is not data"), None);
    dev.release().done();
}

/// A bus error of the status read reaches the caller.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error_of_the_status_read() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x18, vec![0]).with_error(ErrorKind::Other)
    ]));
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// A bus error of the data burst reaches the caller.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error_of_the_data_burst() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x18, vec![0x40]),
        read_reg(0x00, vec![0; 9]).with_error(ErrorKind::Other),
    ]));
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// A sample outside 30 G on an axis inside the format gives an error. The raw codes of the part
/// reach 32.8 G.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn read_refuses_a_sample_outside_the_range_of_the_part() {
    // X raw 0xFF000 is 520192 counts, 3251.2 uT.
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x18, vec![0x40]),
        read_reg(
            0x00,
            vec![0xFF, 0x00, 0x80, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00],
        ),
    ]));
    assert_eq!(dev.read().expect_err("range"), Error::OutOfRange);
    dev.release().done();
}

/// A raw value at a limit of the 20-bit format, 0 or 0xFFFFF, gives the saturation error with the
/// bit of that axis.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn read_refuses_an_axis_at_a_format_limit_and_names_it() {
    let zero_field = [0x80, 0x00, 0x80, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00];
    for axis in 0..3 {
        for (high, mid, low) in [(0x00, 0x00, 0x00), (0xFF, 0xFF, 0xF0)] {
            let mut data = zero_field;
            data[axis * 2] = high;
            data[axis * 2 + 1] = mid;
            data[6 + axis] = low;
            let mut dev = Mmc5616wa::new(I2cMock::new(&[
                read_reg(0x18, vec![0x40]),
                read_reg(0x00, data.to_vec()),
            ]));
            assert_eq!(
                dev.read().expect_err("saturated"),
                Error::Saturated {
                    channels: 1 << axis
                },
                "axis {axis} at {high:02X}{mid:02X}{low:02X}"
            );
            dev.release().done();
        }
    }
    assert_eq!(saturated_axes(&[0x00; 9]), 0b111);
    assert_eq!(saturated_axes(&[0xFF; 9]), 0b111);
    assert_eq!(saturated_axes(&zero_field), 0);
}

/// One count inside each limit of the format is no saturation, and a range fault on another axis
/// wins over a saturation.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_range_fault_wins_over_a_saturated_axis() {
    assert_eq!(
        saturated_axes(&[0x00, 0x00, 0xFF, 0xFF, 0x80, 0x00, 0x10, 0xE0, 0x00]),
        0
    );
    let mut dev = Mmc5616wa::new(I2cMock::new(&[
        read_reg(0x18, vec![0x40]),
        read_reg(
            0x00,
            vec![0x00, 0x00, 0xFF, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00],
        ),
    ]));
    assert_eq!(dev.read().expect_err("range"), Error::OutOfRange);
    dev.release().done();
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::WrongIdentity { found: 0 },
        Error::ReadBack {
            register: 0x1C,
            wrote: 0,
            read: 1,
        },
        Error::ConfigurationLost {
            register: 0x1C,
            wrote: 0,
            read: 1,
        },
        Error::NotConfigured,
        Error::OutOfRange,
        Error::NotReady,
        Error::SelfTestFailed,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::WrongIdentity { .. }
            | Error::ReadBack { .. }
            | Error::ConfigurationLost { .. }
            | Error::NotConfigured
            | Error::OutOfRange
            | Error::NotReady
            | Error::SelfTestFailed => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// The transactions of a self-test with the factory values 100, 50 and 200, a part that ends the
/// operation at the second poll, and the status byte `status`.
fn self_test_transactions(status: u8) -> Vec<I2cTx> {
    vec![
        write(0x1D, 0x00),
        read_reg(0x27, vec![100, 50, 200]),
        I2cTx::write(ADDRESS, vec![0x1E, 80, 40, 160]),
        write(0x1B, 0x41),
        read_reg(0x1B, vec![0x41]),
        read_reg(0x1B, vec![0x00]),
        read_reg(0x18, vec![status]),
        write(0x1D, 0x90),
        write(0x1B, CTRL0_AUTO_SR_AND_CMM_FREQ),
        read_reg(0x1C, vec![0x00]),
        read_reg(0x1A, vec![0xFF]),
        read_reg(0x1D, vec![0x90]),
    ]
}

/// A part that `configure` set up, with the transactions of `extra` after it.
fn configured_device(extra: Vec<I2cTx>) -> Mmc5616wa<I2cMock> {
    let mut transactions = configure_transactions();
    transactions.extend(extra);
    let mut dev = Mmc5616wa::new(I2cMock::new(&transactions));
    dev.configure(&mut RecordingDelay::default())
        .expect("configure");
    dev
}

/// `self_test` follows the procedure of the data sheet: it writes 80 % of each factory value as the
/// threshold, starts the test, waits until the part clears the start bits, passes when
/// `Sat_sensor` is clear, and restores continuous mode.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_passes_when_sat_sensor_is_clear_and_restores_continuous_mode() {
    let mut dev = configured_device(self_test_transactions(0x00));
    let mut delay = RecordingDelay::default();
    dev.self_test(&mut delay).expect("self-test passes");
    // 5 ms mode wait and one poll wait.
    assert_eq!(delay.total_ms(), 6);
    dev.release().done();
}

/// `self_test` fails when the part sets `Sat_sensor`, and restores continuous mode.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_fails_when_sat_sensor_is_set_and_restores_continuous_mode() {
    let mut dev = configured_device(self_test_transactions(0x20));
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("self-test fails"),
        Error::SelfTestFailed
    );
    dev.release().done();
}

/// `self_test` gives `NotReady` when the part does not end the operation in 200 polls, and
/// restores continuous mode.
/// @relation(SPH-LIB-DEV-059, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn self_test_gives_not_ready_when_the_part_does_not_end_the_test() {
    let mut extra = vec![
        write(0x1D, 0x00),
        read_reg(0x27, vec![100, 50, 200]),
        I2cTx::write(ADDRESS, vec![0x1E, 80, 40, 160]),
        write(0x1B, 0x41),
    ];
    extra.extend((0..200).map(|_| read_reg(0x1B, vec![0x40])));
    extra.extend(vec![
        write(0x1D, 0x90),
        write(0x1B, CTRL0_AUTO_SR_AND_CMM_FREQ),
        read_reg(0x1C, vec![0x00]),
        read_reg(0x1A, vec![0xFF]),
        read_reg(0x1D, vec![0x90]),
    ]);
    let mut dev = configured_device(extra);
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.self_test(&mut delay).expect_err("not ready"),
        Error::NotReady
    );
    assert_eq!(delay.total_ms(), 204);
    dev.release().done();
}

/// `self_test` before `configure` gives `NotConfigured` and makes no bus access.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_refuses_a_part_that_configure_did_not_set_up() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[]));
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("not configured"),
        Error::NotConfigured
    );
    dev.release().done();
}

/// The threshold is 80 % of the factory value, rounded down, for the whole byte range.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_threshold_is_four_fifths_of_the_factory_value() {
    assert_eq!(self_test_threshold(0), 0);
    assert_eq!(self_test_threshold(5), 4);
    assert_eq!(self_test_threshold(100), 80);
    assert_eq!(self_test_threshold(255), 204);
}

/// `configure`, `read_temperature` and `self_test` write only registers that the data sheet
/// documents as writable, with the factory-use bits at zero: `Start_MDT` (bit 2 of internal
/// control 0), and `INT_mdt_en` and `INT_meas_done_en` (bits 5 and 6 of internal control 2).
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_fixed_bits() {
    use crate::test_bus::{check_register_writes, RecordingI2c, Writable};
    let writable = [
        Writable::free(0x1A),
        Writable::fixed(0x1B, 0x04, 0x00),
        Writable::free(0x1C),
        Writable::fixed(0x1D, 0x60, 0x00),
        Writable::free(0x1E),
        Writable::free(0x1F),
        Writable::free(0x20),
    ];
    let mut transactions = configure_transactions();
    transactions.extend(temperature_transactions(125));
    transactions.extend(self_test_transactions(0x00));
    let mut dev = Mmc5616wa::new(RecordingI2c::new(I2cMock::new(&transactions)));
    let mut delay = RecordingDelay::default();
    dev.configure(&mut delay).expect("configure");
    dev.read_temperature(&mut delay).expect("temperature");
    dev.self_test(&mut delay).expect("self-test passes");
    let mut bus = dev.release();
    check_register_writes(&bus.register_writes(), &writable);
    bus.inner.done();
}

/// The range check accepts the ends of the range and refuses a value that is not finite.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn is_in_range_accepts_the_ends_and_refuses_nan_and_infinity() {
    let make = |x: f32| Magnetometer {
        magnetic_field_microtesla: [x, 0.0, 0.0],
    };
    assert!(is_in_range(&make(3000.0)));
    assert!(is_in_range(&make(-3000.0)));
    assert!(!is_in_range(&make(3000.1)));
    assert!(!is_in_range(&make(f32::NAN)));
    assert!(!is_in_range(&make(f32::INFINITY)));
}

fn temperature_transactions(raw: u8) -> Vec<I2cTx> {
    vec![
        write(0x1D, 0x00),
        read_reg(0x18, vec![0x00]),
        write(0x1B, CTRL0_AUTO_SR | 0x02),
        read_reg(0x18, vec![0x80]),
        read_reg(0x09, vec![raw]),
        write(0x1D, 0x90),
        write(0x1B, CTRL0_AUTO_SR_AND_CMM_FREQ),
    ]
}

/// `read_temperature` leaves continuous mode, measures, converts and resumes continuous mode.
/// @relation(SPH-LIB-DEV-024, SPH-LIB-DEV-014, SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn read_temperature_pauses_continuous_mode_and_resumes_it() {
    for (raw, expected) in [(0u8, -75.0f32), (125, 25.0), (250, 125.0)] {
        let mut dev = Mmc5616wa::new(I2cMock::new(&temperature_transactions(raw)));
        let mut delay = RecordingDelay::default();
        let t = dev.read_temperature(&mut delay).expect("temperature");
        assert!(close(t.temperature_celsius, expected, 0.1), "raw {raw}");
        assert_eq!(delay.total_ms(), 5);
        dev.release().done();
    }
}

/// A temperature bit that never comes gives an error after 20 polls, and the part resumes
/// continuous mode.
/// @relation(SPH-LIB-DEV-024, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn read_temperature_gives_up_and_still_resumes_continuous_mode() {
    let mut transactions = vec![
        write(0x1D, 0x00),
        read_reg(0x18, vec![0x00]),
        write(0x1B, CTRL0_AUTO_SR | 0x02),
    ];
    transactions.extend((0..20).map(|_| read_reg(0x18, vec![0x40])));
    transactions.push(write(0x1D, 0x90));
    transactions.push(write(0x1B, CTRL0_AUTO_SR_AND_CMM_FREQ));
    let mut dev = Mmc5616wa::new(I2cMock::new(&transactions));
    let mut delay = RecordingDelay::default();
    assert_eq!(
        dev.read_temperature(&mut delay).expect_err("not ready"),
        Error::NotReady
    );
    // 5 ms mode wait and 19 poll waits of 10 ms.
    assert_eq!(delay.total_ms(), 195);
    dev.release().done();
}

/// A failure to resume continuous mode reaches the caller.
/// @relation(SPH-LIB-DEV-024, scope=function, role=Verifies)
#[test]
fn read_temperature_returns_the_error_of_the_resume_write() {
    let mut transactions = temperature_transactions(125);
    transactions.truncate(6);
    transactions[5] = write(0x1D, 0x90).with_error(ErrorKind::Other);
    let mut dev = Mmc5616wa::new(I2cMock::new(&transactions));
    assert_eq!(
        dev.read_temperature(&mut RecordingDelay::default())
            .expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// `configure` refuses a part with another product identification, and writes nothing.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_part_with_another_identity() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[read_reg(0x39, vec![0x22])]));
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("wrong part"),
        Error::WrongIdentity { found: 0x22 }
    );
    dev.release().done();
}

/// `configure` refuses a register that does not hold the value that it wrote.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_register_that_does_not_read_back() {
    let mut transactions = configure_transactions();
    transactions[11] = read_reg(0x1A, vec![0x00]);
    let mut dev = Mmc5616wa::new(I2cMock::new(&transactions));
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("read-back"),
        Error::ReadBack {
            register: 0x1A,
            wrote: 0xFF,
            read: 0x00
        }
    );
    assert_eq!(
        dev.health().expect_err("no configuration"),
        Error::NotConfigured
    );
    dev.release().done();
}

fn health_transactions(ctrl1: u8, odr: u8, ctrl2: u8) -> Vec<I2cTx> {
    vec![
        read_reg(0x1C, vec![ctrl1]),
        read_reg(0x1A, vec![odr]),
        read_reg(0x1D, vec![ctrl2]),
    ]
}

/// `health` passes when the three registers hold the written values, and it only reads.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_passes_when_the_configuration_is_unchanged() {
    let mut transactions = configure_transactions();
    transactions.extend(health_transactions(0x00, 0xFF, 0x90));
    let mut dev = Mmc5616wa::new(I2cMock::new(&transactions));
    dev.configure(&mut RecordingDelay::default())
        .expect("configure");
    dev.health().expect("healthy");
    dev.release().done();
}

/// `health` finds a register that the part has reset.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_register_that_changed() {
    let mut transactions = configure_transactions();
    transactions.extend(health_transactions(0x00, 0xFF, 0x00));
    let mut dev = Mmc5616wa::new(I2cMock::new(&transactions));
    dev.configure(&mut RecordingDelay::default())
        .expect("configure");
    assert_eq!(
        dev.health().expect_err("lost"),
        Error::ConfigurationLost {
            register: 0x1D,
            wrote: 0x90,
            read: 0x00
        }
    );
    dev.release().done();
}

/// `health` before `configure` gives an error and does not touch the bus.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_before_configure_gives_not_configured() {
    let mut dev = Mmc5616wa::new(I2cMock::new(&[]));
    assert_eq!(dev.health().expect_err("none"), Error::NotConfigured);
    dev.release().done();
}
