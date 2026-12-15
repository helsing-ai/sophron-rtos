// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::sensor::Barometer;
use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

const ADDR: u8 = ADDRESS;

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

/// The reads of one result: the temperature at 0x2B first, then the pressure at 0x28, so that
/// PRESS_OUT_H (0x2A) is the last address read (DS13431, CTRL_REG2 note 1).
fn result_reads(pressure: [u8; 3], temperature: [u8; 2]) -> Vec<I2cTx> {
    vec![
        I2cTx::write_read(ADDR, vec![0x2B], temperature.to_vec()),
        I2cTx::write_read(ADDR, vec![0x28], pressure.to_vec()),
    ]
}

/// The transactions of `configure` for a part that boots at the first read.
fn configure_transactions() -> Vec<I2cTx> {
    vec![
        reg_read(REG_WHO_AM_I, WHO_AM_I_VALUE),
        reg_read(REG_CTRL_REG2, 0x00),
        reg_write(REG_CTRL_REG2, 0x04),
        reg_read(REG_INT_SOURCE, 0x00),
        reg_write(REG_CTRL_REG2, 0x08),
        reg_write(REG_CTRL_REG1, 0x25),
        reg_write(REG_CTRL_REG2, 0x38),
        reg_read(REG_CTRL_REG2, 0x38),
        reg_write(REG_CTRL_REG2, 0x38),
        reg_read(REG_CTRL_REG1, 0x25),
        reg_read(REG_CTRL_REG2, 0x38),
    ]
}

/// The probe returns the WHO_AM_I byte and does not judge it.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn probe_returns_the_who_am_i_byte() {
    let expected = [
        reg_read(REG_WHO_AM_I, WHO_AM_I_VALUE),
        reg_read(REG_WHO_AM_I, 0xFF),
    ];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(baro.probe().expect("probe reads the ID"), WHO_AM_I_VALUE);
    assert_eq!(baro.probe().expect("probe reads the ID"), 0xFF);
    baro.release().done();
}

/// The probe reports a bus error as an error, not as a zero ID.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn probe_reports_a_bus_error() {
    let expected = [reg_read(REG_WHO_AM_I, 0).with_error(ErrorKind::Other)];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(baro.probe(), Err(Error::Bus(ErrorKind::Other)));
    baro.release().done();
}

/// The configure sequence writes the registers in the order and with the values
/// of the C++ driver, and waits 10 ms after the reset and 10 ms at each end.
/// @relation(SPH-LIB-DEV-022, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_writes_the_registers_in_order_with_the_waits() {
    let expected = configure_transactions();
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    let mut delay = Counting::default();
    baro.configure(&mut delay).expect("configure succeeds");
    assert_eq!(delay.ns, 30_000_000);
    baro.release().done();
}

/// The reset keeps the other bits of CTRL_REG2, and the full-scale step clears
/// only FS_MODE.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn configure_keeps_other_ctrl_reg2_bits_and_clears_fs_mode() {
    let expected = [
        reg_read(REG_WHO_AM_I, WHO_AM_I_VALUE),
        reg_read(REG_CTRL_REG2, 0x41),
        reg_write(REG_CTRL_REG2, 0x45),
        reg_read(REG_INT_SOURCE, 0x00),
        reg_write(REG_CTRL_REG2, 0x08),
        reg_write(REG_CTRL_REG1, 0x25),
        reg_write(REG_CTRL_REG2, 0x38),
        reg_read(REG_CTRL_REG2, 0x78),
        reg_write(REG_CTRL_REG2, 0x38),
        reg_read(REG_CTRL_REG1, 0x25),
        reg_read(REG_CTRL_REG2, 0x38),
    ];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    baro.configure(&mut Counting::default())
        .expect("configure succeeds");
    baro.release().done();
}

/// The boot poll waits for BOOT_ON to clear and waits 10 ms between reads.
/// @relation(SPH-LIB-DEV-022, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn configure_polls_until_boot_on_clears() {
    let mut expected = configure_transactions();
    expected.splice(
        3..4,
        [
            reg_read(REG_INT_SOURCE, INT_SOURCE_BOOT_ON),
            reg_read(REG_INT_SOURCE, INT_SOURCE_BOOT_ON),
            reg_read(REG_INT_SOURCE, 0x00),
        ],
    );
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    let mut delay = Counting::default();
    baro.configure(&mut delay).expect("configure succeeds");
    assert_eq!(delay.ns, 50_000_000);
    baro.release().done();
}

/// A part whose BOOT_ON never clears gives `BootTimeout` after 11 reads and
/// writes nothing more.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn configure_fails_when_boot_on_never_clears() {
    let mut expected = vec![
        reg_read(REG_WHO_AM_I, WHO_AM_I_VALUE),
        reg_read(REG_CTRL_REG2, 0x00),
        reg_write(REG_CTRL_REG2, 0x04),
    ];
    expected.extend((0..11).map(|_| reg_read(REG_INT_SOURCE, INT_SOURCE_BOOT_ON)));
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    let mut delay = Counting::default();
    assert_eq!(baro.configure(&mut delay), Err(Error::BootTimeout));
    assert_eq!(delay.ns, 110_000_000);
    baro.release().done();
}

/// A bus error on the reset write ends `configure` with that error.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn configure_reports_a_bus_error_on_the_reset_write() {
    let expected = [
        reg_read(REG_WHO_AM_I, WHO_AM_I_VALUE),
        reg_read(REG_CTRL_REG2, 0x00),
        reg_write(REG_CTRL_REG2, 0x04).with_error(ErrorKind::Other),
    ];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(
        baro.configure(&mut Counting::default()),
        Err(Error::Bus(ErrorKind::Other))
    );
    baro.release().done();
}

/// A bus error on the boot flag read is not read as a cleared flag.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn configure_reports_a_bus_error_on_the_boot_flag_read() {
    let expected = [
        reg_read(REG_WHO_AM_I, WHO_AM_I_VALUE),
        reg_read(REG_CTRL_REG2, 0x00),
        reg_write(REG_CTRL_REG2, 0x04),
        reg_read(REG_INT_SOURCE, 0x00).with_error(ErrorKind::Other),
    ];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(
        baro.configure(&mut Counting::default()),
        Err(Error::Bus(ErrorKind::Other))
    );
    baro.release().done();
}

/// A bus error on the first start-up write ends `configure`.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn configure_reports_a_bus_error_on_the_odr_write() {
    let mut expected = configure_transactions();
    expected.truncate(6);
    expected[5] = reg_write(REG_CTRL_REG1, 0x25).with_error(ErrorKind::Other);
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(
        baro.configure(&mut Counting::default()),
        Err(Error::Bus(ErrorKind::Other))
    );
    baro.release().done();
}

/// 800 hPa and 25 degrees Celsius: the C++ test vector.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn decode_known_bytes_gives_pascals_and_celsius() {
    let s = decode_sample(&[0x00, 0x00, 0x32, 0xC4, 0x09]);
    assert_eq!(s.pressure_pascals, 80_000.0);
    assert_eq!(s.sensor_temperature_celsius, 25.0);
    let s = decode_sample(&[0x00, 0x40, 0x38, 0xD0, 0x07]);
    assert_eq!(s.pressure_pascals, 90_000.0);
    assert_eq!(s.sensor_temperature_celsius, 20.0);
}

/// A negative temperature count (-2000 and -1000) decodes to a negative value.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn decode_negative_temperature() {
    let s = decode_sample(&[0x00, 0x00, 0x32, 0x30, 0xF8]);
    assert_eq!(s.sensor_temperature_celsius, -20.0);
    let s = decode_sample(&[0x00, 0x00, 0x32, 0x18, 0xFC]);
    assert_eq!(s.sensor_temperature_celsius, -10.0);
}

/// A pressure count with bit 23 set sign-extends: 0xFF0000 is -65536 counts.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn decode_negative_pressure_sign_extends_24_bits() {
    let s = decode_sample(&[0x00, 0x00, 0xFF, 0x00, 0x00]);
    assert_eq!(s.pressure_pascals, -1_600.0);
    let s = decode_sample(&[0xFF, 0xFF, 0xFF, 0x00, 0x00]);
    assert_eq!(s.pressure_pascals, -100.0 / 4096.0);
    let s = decode_sample(&[0xFF, 0xFF, 0x7F, 0x00, 0x00]);
    assert_eq!(s.pressure_pascals, 8_388_607.0 / 4096.0 * 100.0);
}

/// The data-ready test needs both P_DA and T_DA.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn data_ready_needs_pressure_and_temperature_bits() {
    assert!(data_ready(0x03));
    assert!(data_ready(0x33));
    assert!(!data_ready(0x00));
    assert!(!data_ready(0x01));
    assert!(!data_ready(0x02));
    assert!(!data_ready(0x30));
}

/// A sample read returns the decoded values when both data bits are set. It reads the
/// temperature before the pressure, so that PRESS_OUT_H is the last address read and the block
/// data update keeps the bytes of one sample.
/// @relation(SPH-LIB-DEV-022, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn read_sample_returns_decoded_values() {
    let mut expected = vec![reg_read(REG_STATUS, 0x03)];
    expected.extend(result_reads([0x00, 0x00, 0x32], [0xC4, 0x09]));
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(
        baro.read_sample().expect("read succeeds"),
        Some(Barometer {
            pressure_pascals: 80_000.0,
            sensor_temperature_celsius: 25.0
        })
    );
    baro.release().done();
}

/// A status byte with no data bit gives no sample and reads no result bytes.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn read_sample_returns_none_when_no_data_bit_is_set() {
    let expected = [reg_read(REG_STATUS, 0x00)];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(baro.read_sample().expect("read succeeds"), None);
    baro.release().done();
}

/// A status byte with only one data bit gives no sample: the other value would
/// be stale.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn read_sample_returns_none_when_one_data_bit_is_missing() {
    let expected = [reg_read(REG_STATUS, 0x01), reg_read(REG_STATUS, 0x02)];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(baro.read_sample().expect("read succeeds"), None);
    assert_eq!(baro.read_sample().expect("read succeeds"), None);
    baro.release().done();
}

/// A bus error on the status read, and one on the result read, give an error.
/// @relation(SPH-LIB-DEV-022, scope=function, role=Verifies)
#[test]
fn read_sample_reports_a_bus_error() {
    let expected = [
        reg_read(REG_STATUS, 0).with_error(ErrorKind::Other),
        reg_read(REG_STATUS, 0x03),
        I2cTx::write_read(ADDR, vec![0x2B], vec![0; 2]).with_error(ErrorKind::Other),
        reg_read(REG_STATUS, 0x03),
        I2cTx::write_read(ADDR, vec![0x2B], vec![0; 2]),
        I2cTx::write_read(ADDR, vec![0x28], vec![0; 3]).with_error(ErrorKind::Other),
    ];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(baro.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    assert_eq!(baro.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    assert_eq!(baro.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    baro.release().done();
}

/// A part with a different WHO_AM_I is refused, and nothing is written.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_identity() {
    let expected = [reg_read(REG_WHO_AM_I, 0xB5)];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(
        baro.configure(&mut Counting::default()),
        Err(Error::WrongIdentity { found: 0xB5 })
    );
    baro.release().done();
}

/// A CTRL_REG1 that does not read back is refused.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_ctrl_reg1_that_does_not_read_back() {
    let mut expected = configure_transactions();
    expected[9] = reg_read(REG_CTRL_REG1, 0x00);
    let mut baro = Ilps22qs::new(I2cMock::new(&expected[..10]), ADDR);
    assert_eq!(
        baro.configure(&mut Counting::default()),
        Err(Error::ReadBack {
            register: REG_CTRL_REG1,
            expected: 0x25,
            found: 0x00
        })
    );
    baro.release().done();
}

/// A CTRL_REG2 that does not read back is refused, and SWRESET is not compared.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_ctrl_reg2_that_does_not_read_back() {
    let mut expected = configure_transactions();
    expected[10] = reg_read(REG_CTRL_REG2, 0x30);
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(
        baro.configure(&mut Counting::default()),
        Err(Error::ReadBack {
            register: REG_CTRL_REG2,
            expected: 0x38,
            found: 0x30
        })
    );
    baro.release().done();

    let mut expected = configure_transactions();
    expected[10] = reg_read(REG_CTRL_REG2, 0x3C);
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    baro.configure(&mut Counting::default())
        .expect("SWRESET is not compared");
    baro.release().done();
}

/// `health` passes when both registers hold the written values, and writes nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_passes_for_the_written_configuration() {
    let mut expected = configure_transactions();
    expected.extend([reg_read(REG_CTRL_REG1, 0x25), reg_read(REG_CTRL_REG2, 0x38)]);
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    let mut delay = Counting::default();
    baro.configure(&mut delay).expect("configure succeeds");
    let waited = delay.ns;
    baro.health().expect("the configuration is intact");
    assert_eq!(delay.ns, waited);
    baro.release().done();
}

/// `health` finds a register that the part reset.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_register() {
    let mut expected = configure_transactions();
    expected.extend([reg_read(REG_CTRL_REG1, 0x25), reg_read(REG_CTRL_REG2, 0x00)]);
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    baro.configure(&mut Counting::default())
        .expect("configure succeeds");
    assert_eq!(
        baro.health(),
        Err(Error::ConfigurationLost {
            register: REG_CTRL_REG2,
            expected: 0x38,
            found: 0x00
        })
    );
    baro.release().done();
}

/// `health` before `configure` refuses, and reads nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_refuses_before_configure() {
    let mut baro = Ilps22qs::new(I2cMock::new(&[]), ADDR);
    assert_eq!(baro.health(), Err(Error::NotConfigured));
    baro.release().done();
}

/// A read with no new sample gives `None`, not an error.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_with_no_new_sample_gives_none() {
    let expected = [reg_read(REG_STATUS, 0x00)];
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(baro.read_sample(), Ok(None));
    baro.release().done();
}

/// A sample with the pressure sign bit set is out of range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn read_refuses_a_negative_pressure() {
    let mut expected = vec![reg_read(REG_STATUS, 0x03)];
    expected.extend(result_reads([0x01, 0x00, 0x80], [0x00, 0x00]));
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(baro.read_sample(), Err(Error::OutOfRange));
    baro.release().done();
}

/// A pressure count at either limit of the 24-bit format, and a temperature count at either limit
/// of the 16-bit format, give the saturation error with the bit of that channel: bit 0 is the
/// pressure, bit 1 is the temperature.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn read_refuses_a_count_at_a_format_limit_and_names_its_channel() {
    let cases: [([u8; 3], [u8; 2], u8); 5] = [
        ([0xFF, 0xFF, 0x7F], [0xC4, 0x09], 0b01),
        ([0x00, 0x00, 0x80], [0xC4, 0x09], 0b01),
        ([0x00, 0x00, 0x32], [0xFF, 0x7F], 0b10),
        ([0x00, 0x00, 0x32], [0x00, 0x80], 0b10),
        ([0xFF, 0xFF, 0x7F], [0x00, 0x80], 0b11),
    ];
    for (pressure, temperature, channels) in cases {
        let mut expected = vec![reg_read(REG_STATUS, 0x03)];
        expected.extend(result_reads(pressure, temperature));
        let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
        assert_eq!(
            baro.read_sample(),
            Err(Error::Saturated { channels }),
            "pressure {pressure:02X?} temperature {temperature:02X?}"
        );
        baro.release().done();
    }
}

/// One count inside each limit of each format is a measurement, and a negative pressure that is
/// not at the format limit stays a range fault when the temperature is saturated.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_count_inside_the_format_limits_is_no_saturation() {
    assert_eq!(saturated_channels_of(&[0xFE, 0xFF, 0x7F, 0x01, 0x80]), 0);
    let mut expected = vec![reg_read(REG_STATUS, 0x03)];
    expected.extend(result_reads([0x01, 0x00, 0x80], [0xFF, 0x7F]));
    let mut baro = Ilps22qs::new(I2cMock::new(&expected), ADDR);
    assert_eq!(baro.read_sample(), Err(Error::OutOfRange));
    baro.release().done();
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    let difference = (0x10, 0x25, 0x00);
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::BootTimeout,
        Error::WrongIdentity { found: 0 },
        Error::ReadBack {
            register: difference.0,
            expected: difference.1,
            found: difference.2,
        },
        Error::ConfigurationLost {
            register: difference.0,
            expected: difference.1,
            found: difference.2,
        },
        Error::NotConfigured,
        Error::OutOfRange,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::BootTimeout
            | Error::WrongIdentity { .. }
            | Error::ReadBack { .. }
            | Error::ConfigurationLost { .. }
            | Error::NotConfigured
            | Error::OutOfRange => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// `configure` writes only CTRL_REG1 and CTRL_REG2, which the register map documents as R/W, with
/// bit 7 of CTRL_REG1 and bit 1 of CTRL_REG2 at zero (DS13431, table 19 and sections 9.6, 9.7).
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn configure_writes_only_the_writable_registers_with_their_fixed_bits() {
    use crate::test_bus::{check_register_writes, RecordingI2c, Writable};
    let writable = [
        Writable::fixed(0x10, 0x80, 0x00),
        Writable::fixed(0x11, 0x02, 0x00),
    ];
    let mut baro = Ilps22qs::new(
        RecordingI2c::new(I2cMock::new(&configure_transactions())),
        ADDR,
    );
    baro.configure(&mut Counting::default())
        .expect("configure succeeds");
    let mut bus = baro.release();
    check_register_writes(&bus.register_writes(), &writable);
    bus.inner.done();
}

/// The range check refuses a value that is not finite, and accepts the limits.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn range_check_refuses_values_that_are_not_finite() {
    assert!(is_in_range(0.0, 0.0));
    assert!(is_in_range(PRESSURE_MAX_PA, TEMP_MAX_C));
    assert!(is_in_range(100_000.0, TEMP_MIN_C));
    assert!(!is_in_range(f32::NAN, 0.0));
    assert!(!is_in_range(1.0, f32::INFINITY));
    assert!(!is_in_range(-1.0, 0.0));
    assert!(!is_in_range(PRESSURE_MAX_PA + 1.0, 0.0));
}

/// The decode gives the shared type, in pascals and degrees Celsius.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_gives_the_shared_barometer_type() {
    let s: Barometer = decode_sample(&[0x00, 0x00, 0x32, 0xC4, 0x09]);
    assert_eq!(
        s,
        Barometer {
            pressure_pascals: 80_000.0,
            sensor_temperature_celsius: 25.0
        }
    );
}
