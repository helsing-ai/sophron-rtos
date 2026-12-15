// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::health::Health;
use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

const ADDR: u8 = ADDRESS_DEFAULT;
const PSI: f32 = 6894.757;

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

fn read_tx(bytes: [u8; READ_BYTES]) -> I2cTx {
    I2cTx::read(ADDR, bytes.to_vec())
}

fn config_diff_a_1psi() -> Config {
    Config::default()
}

fn configured(expected: &[I2cTx], config: Config) -> Ms4525do<I2cMock> {
    let mut all = vec![read_tx([0, 0, 0, 0])];
    all.extend_from_slice(expected);
    let mut dev = Ms4525do::new(I2cMock::new(&all), config);
    dev.configure(&mut NoDelay).expect("configure reads once");
    dev
}

/// Bytes of a read with the given status, 14-bit pressure and 11-bit temperature.
fn frame(status: u8, pressure: u16, temp: u16) -> [u8; READ_BYTES] {
    [
        (status << 6) | ((pressure >> 8) as u8 & 0x3F),
        pressure as u8,
        (temp >> 3) as u8,
        ((temp & 0x07) << 5) as u8,
    ]
}

fn assert_near(actual: f32, expected: f32, tolerance: f32) {
    assert!(
        (actual - expected).abs() <= tolerance,
        "{actual} is not within {tolerance} of {expected}"
    );
}

/// The default configuration is the one of the C++ driver.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn default_config_is_address_28_type_a_differential_1_psi() {
    let c = Config::default();
    assert_eq!(c.address(), 0x28);
    assert_eq!(c.output_type, OutputType::A);
    assert_eq!(c.pressure_type, PressureType::Differential);
    assert_eq!(c.range, PressureRange::Psi1);
}

/// The mid count of type A gives zero pressure within the C++ tolerance.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn differential_type_a_gives_zero_pascal_at_mid_count() {
    let p = convert_pressure(&config_diff_a_1psi(), 8192);
    assert_near(p, 0.0, 1.0);
}

/// The 10 % and 90 % counts of type A give minus and plus the range.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn differential_type_a_gives_minus_and_plus_range_at_10_and_90_percent() {
    let c = config_diff_a_1psi();
    assert_near(convert_pressure(&c, 1638), -PSI, 2.0);
    assert_near(convert_pressure(&c, 14746), PSI, 2.0);
}

/// The ends of the count range extrapolate by 10/80 of the span for type A.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn differential_type_a_extrapolates_to_125_percent_at_the_count_ends() {
    let c = config_diff_a_1psi();
    assert_near(convert_pressure(&c, 0), -1.25 * PSI, 0.5);
    assert_near(convert_pressure(&c, 16383), 1.25 * PSI, 0.5);
}

/// Type B maps 5 % and 95 % to the range, and its ends extrapolate by 5/90.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn differential_type_b_uses_5_and_95_percent() {
    let c = Config::new(ADDR, OutputType::B, PressureType::Differential, 1)
        .expect("a valid configuration");
    assert_near(convert_pressure(&c, 819), -PSI, 2.0);
    assert_near(convert_pressure(&c, 15563), PSI, 2.0);
    assert_near(convert_pressure(&c, 0), -(1.0 + 1.0 / 9.0) * PSI, 0.5);
}

/// The pressure scales with the range that the caller gives.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn pressure_scales_with_the_configured_range() {
    let c = Config::new(ADDR, OutputType::A, PressureType::Differential, 30)
        .expect("a valid configuration");
    assert_near(convert_pressure(&c, 14746), 30.0 * PSI, 60.0);
}

/// Gauge, absolute, compound and vacuum use their own pressure span.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn pressure_types_use_their_own_span() {
    let make = |t| Config::new(ADDR, OutputType::A, t, 5).expect("a valid configuration");
    // At the 10 % count the fraction is zero, at the 90 % count it is one.
    let (low, high) = (1638, 14746);
    assert_near(convert_pressure(&make(PressureType::Gauge), low), 0.0, 5.0);
    assert_near(
        convert_pressure(&make(PressureType::Gauge), high),
        5.0 * PSI,
        30.0,
    );
    assert_near(
        convert_pressure(&make(PressureType::Absolute), high),
        5.0 * PSI,
        30.0,
    );
    assert_near(
        convert_pressure(&make(PressureType::Compound), low),
        -15.0 * PSI,
        5.0,
    );
    assert_near(
        convert_pressure(&make(PressureType::Compound), high),
        5.0 * PSI,
        30.0,
    );
}

/// The vacuum output is inversely proportional to the pressure: 0 psi at the 10 % count and minus
/// 15 psi at the 90 % count for type A (data sheet 07/2023, page 6 and the pressure type table).
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn vacuum_type_falls_from_zero_to_minus_15_psi() {
    let make =
        |output| Config::new(ADDR, output, PressureType::Vacuum, 5).expect("a valid configuration");
    assert_near(convert_pressure(&make(OutputType::A), 1638), 0.0, 30.0);
    assert_near(
        convert_pressure(&make(OutputType::A), 14746),
        -15.0 * PSI,
        30.0,
    );
    assert_near(convert_pressure(&make(OutputType::B), 819), 0.0, 30.0);
    assert_near(
        convert_pressure(&make(OutputType::B), 15563),
        -15.0 * PSI,
        30.0,
    );
}

/// The temperature runs linearly from minus 50 to plus 150 degrees Celsius.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn temperature_runs_from_minus_50_to_plus_150_celsius() {
    assert_near(convert_temperature(0), -50.0, 0.001);
    assert_near(convert_temperature(2047), 150.0, 0.001);
    assert_near(convert_temperature(1024), 50.0, 0.1);
    assert_near(convert_temperature(1023), 49.9, 0.1);
    assert_near(convert_temperature(511), 0.0, 0.1);
}

/// The decode splits the status, the 14-bit pressure and the 11-bit temperature.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn decode_splits_status_pressure_and_temperature() {
    let c = config_diff_a_1psi();
    // The bytes 0x1F 0xE0 hold the temperature count 255. The C++ test comment says 1023.
    let d = decode(&c, &[0x20, 0x00, 0x1F, 0xE0]);
    assert_eq!(d.status, Status::Normal);
    assert_eq!(d.sample.pressure_pascals, convert_pressure(&c, 0x2000));
    assert_eq!(
        d.sample.sensor_temperature_celsius,
        convert_temperature(255)
    );
    let d = decode(&c, &frame(0, 0x2000, 1023));
    assert_eq!(
        d.sample.sensor_temperature_celsius,
        convert_temperature(1023)
    );
    let d = decode(&c, &frame(0, 0x3FFF, 0x7FF));
    assert_eq!(d.sample.pressure_pascals, convert_pressure(&c, 0x3FFF));
    assert_near(d.sample.sensor_temperature_celsius, 150.0, 0.001);
    let d = decode(&c, &frame(0, 0, 0));
    assert_eq!(d.sample.pressure_pascals, convert_pressure(&c, 0));
    assert_near(d.sample.sensor_temperature_celsius, -50.0, 0.001);
}

/// The decode reads the status from the two top bits of the first byte.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn decode_reads_the_four_status_values() {
    let c = config_diff_a_1psi();
    assert_eq!(decode(&c, &[0x00, 0, 0, 0]).status, Status::Normal);
    assert_eq!(decode(&c, &[0x40, 0, 0, 0]).status, Status::Reserved);
    assert_eq!(decode(&c, &[0x80, 0, 0, 0]).status, Status::Stale);
    assert_eq!(decode(&c, &[0xC0, 0, 0, 0]).status, Status::Fault);
    for s in [
        Status::Normal,
        Status::Reserved,
        Status::Stale,
        Status::Fault,
    ] {
        assert_eq!(Status::from_bits(s.bits()), s);
    }
}

/// A zero range is refused when the caller builds the configuration.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn zero_pressure_range_is_refused() {
    assert_eq!(
        Config::new(ADDR, OutputType::A, PressureType::Differential, 0),
        Err(ConfigError::UnsupportedRange(0))
    );
}

/// A range that the part is not ordered with is refused.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn unordered_pressure_range_is_refused() {
    assert_eq!(
        Config::new(ADDR, OutputType::A, PressureType::Differential, 7),
        Err(ConfigError::UnsupportedRange(7))
    );
}

/// An address outside the five ordering options is refused.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn unlisted_address_is_refused() {
    assert_eq!(
        Config::new(0x29, OutputType::A, PressureType::Differential, 1),
        Err(ConfigError::UnsupportedAddress(0x29))
    );
    for a in VALID_ADDRESSES {
        assert!(Config::new(a, OutputType::A, PressureType::Differential, 1).is_ok());
    }
}

/// A status 0 read gives a sample in pascals and degrees Celsius.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn normal_status_gives_a_differential_pressure_sample() {
    let mut dev = configured(&[read_tx(frame(0, 0x2000, 1023))], Config::default());
    let s = dev
        .read_sample()
        .expect("normal read")
        .expect("a new sample");
    assert_near(s.pressure_pascals, 0.0, 1.0);
    assert_near(s.sensor_temperature_celsius, 49.9, 0.1);
    dev.release().done();
}

/// A status 2 read gives no sample and no error, and it reports the stale sample.
/// @relation(SPH-LIB-DEV-034, SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn stale_status_gives_none() {
    let mut dev = configured(&[read_tx(frame(2, 0x2000, 1023))], Config::default());
    assert_eq!(dev.read_sample(), Ok(None));
    dev.release().done();
}

/// A pressure count outside the output range gives an error.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn count_outside_the_output_range_gives_an_error() {
    let mut dev = configured(
        &[
            read_tx(frame(0, 1637, 1023)),
            read_tx(frame(0, 14747, 1023)),
            read_tx(frame(0, 1638, 1023)),
            read_tx(frame(0, 14746, 1023)),
        ],
        Config::default(),
    );
    assert_eq!(dev.read_sample(), Err(Error::OutOfRange));
    assert_eq!(dev.read_sample(), Err(Error::OutOfRange));
    assert!(dev.read_sample().expect("low edge").is_some());
    assert!(dev.read_sample().expect("high edge").is_some());
    dev.release().done();
}

/// The output range of type B is wider than the range of type A.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn type_b_uses_its_own_output_range() {
    let config = Config::new(ADDR, OutputType::B, PressureType::Differential, 1)
        .expect("a valid configuration");
    let mut dev = configured(
        &[read_tx(frame(0, 819, 1023)), read_tx(frame(0, 818, 1023))],
        config,
    );
    assert!(dev.read_sample().expect("low edge").is_some());
    assert_eq!(dev.read_sample(), Err(Error::OutOfRange));
    dev.release().done();
}

/// A pressure count at a limit of the 14-bit format, 0 or 16383, and a temperature count at a limit
/// of the 11-bit format, 0 or 2047, give the saturation error with the bit of that channel: bit 0
/// is the pressure, bit 1 is the temperature.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_count_at_a_format_limit_gives_the_saturation_error() {
    let mut dev = configured(
        &[
            read_tx(frame(0, 0, 1023)),
            read_tx(frame(0, 16383, 1023)),
            read_tx(frame(0, 0x2000, 0)),
            read_tx(frame(0, 0x2000, 2047)),
            read_tx(frame(0, 16383, 2047)),
        ],
        Config::default(),
    );
    for channels in [0b01, 0b01, 0b10, 0b10, 0b11] {
        assert_eq!(dev.read_sample(), Err(Error::Saturated { channels }));
    }
    dev.release().done();
}

/// A pressure count outside the output range and inside the format is a fault, not a saturation,
/// also when the temperature is saturated. A stale sample is not judged.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_range_fault_wins_over_a_saturated_temperature() {
    let mut dev = configured(
        &[read_tx(frame(0, 1, 2047)), read_tx(frame(2, 0, 2047))],
        Config::default(),
    );
    assert_eq!(dev.read_sample(), Err(Error::OutOfRange));
    assert_eq!(dev.read_sample(), Ok(None));
    dev.release().done();
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::Status(Condition::Reserved),
        Error::Status(Condition::Fault),
        Error::NotConfigured,
        Error::OutOfRange,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_) | Error::Status(_) | Error::NotConfigured | Error::OutOfRange => {
                assert_ne!(saturated, other)
            }
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// The driver writes nothing to the part: the part has no register (data sheet, I2C interface).
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn the_driver_writes_nothing_to_the_part() {
    use crate::test_bus::RecordingI2c;
    let expected = [
        read_tx([0, 0, 0, 0]),
        read_tx(frame(0, 0x2000, 1023)),
        read_tx([0, 0, 0, 0]),
    ];
    let mut dev = Ms4525do::new(
        RecordingI2c::new(I2cMock::new(&expected)),
        Config::default(),
    );
    dev.configure(&mut NoDelay).expect("configure");
    dev.read_sample().expect("read").expect("a sample");
    dev.probe().expect("probe");
    dev.health().expect("health");
    let mut bus = dev.release();
    assert!(bus.writes.is_empty(), "writes: {:?}", bus.writes);
    bus.inner.done();
}

/// The range check accepts a finite sample and refuses a value that is not finite.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn range_check_refuses_a_value_that_is_not_finite() {
    let c = Config::default();
    let mut d = decode(&c, &frame(0, 0x2000, 1023));
    assert!(is_in_range(&c, &d));
    d.sample.pressure_pascals = f32::NAN;
    assert!(!is_in_range(&c, &d));
    d.sample.pressure_pascals = 0.0;
    d.sample.sensor_temperature_celsius = f32::INFINITY;
    assert!(!is_in_range(&c, &d));
}

/// `health` before `configure` fails, and it makes no bus access.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_before_configure_fails_without_bus_traffic() {
    let mut dev = Ms4525do::new(I2cMock::new(&[]), Config::default());
    assert_eq!(dev.health(), Err(Error::NotConfigured));
    dev.release().done();
}

/// `health` makes no bus access, and it reports the fault of the last read until a good read.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reports_the_last_fault_and_makes_no_bus_access() {
    let mut dev = configured(
        &[
            read_tx(frame(3, 0x2000, 1023)),
            read_tx(frame(2, 0x2000, 1023)),
        ],
        Config::default(),
    );
    assert_eq!(dev.health(), Ok(()));
    assert_eq!(dev.read_sample(), Err(Error::Status(Condition::Fault)));
    assert_eq!(dev.health(), Err(Error::Status(Condition::Fault)));
    assert_eq!(dev.read_sample(), Ok(None));
    assert_eq!(dev.health(), Ok(()));
    dev.release().done();
}

/// A status 3 read reaches the caller as a fault.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn fault_status_gives_a_fault_error() {
    let mut dev = configured(&[read_tx(frame(3, 0x2000, 1023))], Config::default());
    assert_eq!(dev.read_sample(), Err(Error::Status(Condition::Fault)));
    dev.release().done();
}

/// A status 1 read is an error, not a sample.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn reserved_status_gives_a_reserved_error() {
    let mut dev = configured(&[read_tx(frame(1, 0x2000, 1023))], Config::default());
    assert_eq!(dev.read_sample(), Err(Error::Status(Condition::Reserved)));
    dev.release().done();
}

/// A bus error is an error and not a zero reading.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn bus_error_on_read_is_returned() {
    let mut dev = configured(
        &[read_tx([0; 4]).with_error(ErrorKind::Other)],
        Config::default(),
    );
    assert_eq!(dev.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    dev.release().done();
}

/// A sample read before `configure` makes no bus traffic and fails.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn read_before_configure_is_refused_without_bus_traffic() {
    let mut dev = Ms4525do::new(I2cMock::new(&[]), Config::default());
    assert_eq!(dev.read_sample(), Err(Error::NotConfigured));
    dev.release().done();
}

/// The configure call waits the start-up time, reads once, and accepts any status.
/// @relation(SPH-LIB-DEV-027, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_waits_the_startup_time_and_reads_once() {
    let mut dev = Ms4525do::new(I2cMock::new(&[read_tx(frame(3, 0, 0))]), Config::default());
    let mut delay = Counting::default();
    dev.configure(&mut delay)
        .expect("configure ignores the status");
    assert_eq!(delay.ns, 8_400_000);
    dev.release().done();
}

/// A bus error in `configure` leaves the driver not configured.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn bus_error_in_configure_is_returned_and_blocks_reads() {
    let mut dev = Ms4525do::new(
        I2cMock::new(&[read_tx([0; 4]).with_error(ErrorKind::Other)]),
        Config::default(),
    );
    assert_eq!(
        dev.configure(&mut NoDelay),
        Err(Error::Bus(ErrorKind::Other))
    );
    assert_eq!(dev.read_sample(), Err(Error::NotConfigured));
    dev.release().done();
}

/// The part has no identity register, so `configure` accepts any status of its read.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_accepts_each_status_because_the_part_has_no_identity() {
    for status in 0..4u8 {
        let mut dev = Ms4525do::new(
            I2cMock::new(&[read_tx(frame(status, 0, 0))]),
            Config::default(),
        );
        dev.configure(&mut NoDelay).expect("no identity to refuse");
        dev.release().done();
    }
}

/// The probe returns the status bits as the identity byte, for each status.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn probe_returns_the_status_bits() {
    let expected = [
        read_tx(frame(0, 0x3FFF, 0x7FF)),
        read_tx(frame(1, 0, 0)),
        read_tx(frame(2, 0, 0)),
        read_tx(frame(3, 0x3FFF, 0x7FF)),
    ];
    let mut dev = Ms4525do::new(I2cMock::new(&expected), Config::default());
    for want in 0..4u8 {
        assert_eq!(dev.probe().expect("probe reads"), want);
    }
    dev.release().done();
}

/// A bus error in the probe is returned.
/// @relation(SPH-LIB-DEV-027, scope=function, role=Verifies)
#[test]
fn bus_error_in_probe_is_returned() {
    let mut dev = Ms4525do::new(
        I2cMock::new(&[read_tx([0; 4]).with_error(ErrorKind::Other)]),
        Config::default(),
    );
    assert_eq!(dev.probe(), Err(Error::Bus(ErrorKind::Other)));
    dev.release().done();
}
