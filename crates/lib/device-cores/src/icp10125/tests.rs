// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::health::Health;
use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::delay::{CheckedDelay, Transaction as DelayTx};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

const K: [u16; OTP_WORDS] = [45_000, 32_768, 20_000, 16_384];

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

fn word(hi: u8, lo: u8) -> Vec<u8> {
    vec![hi, lo, crc8(&[hi, lo])]
}

fn measurement(t: u16, p_hi: u16, p_lo: u16) -> Vec<u8> {
    let mut v = word((t >> 8) as u8, t as u8);
    v.extend(word((p_hi >> 8) as u8, p_hi as u8));
    v.extend(word((p_lo >> 8) as u8, p_lo as u8));
    v
}

fn id_transactions(id: u8) -> Vec<I2cTx> {
    vec![
        I2cTx::write(ADDRESS, vec![0xEF, 0xC8]),
        I2cTx::read(ADDRESS, word(0x12, id)),
    ]
}

fn otp_transactions() -> Vec<I2cTx> {
    let mut tx = vec![I2cTx::write(ADDRESS, vec![0xC5, 0x95, 0x00, 0x66, 0x9C])];
    for k in K {
        tx.push(I2cTx::write(ADDRESS, vec![0xC7, 0xF7]));
        tx.push(I2cTx::read(ADDRESS, word((k >> 8) as u8, k as u8)));
    }
    tx
}

fn configured(mut tx: Vec<I2cTx>) -> Icp10125<I2cMock> {
    let mut all = id_transactions(0x08);
    all.push(I2cTx::write(ADDRESS, vec![0x80, 0x5D]));
    all.extend(otp_transactions());
    all.append(&mut tx);
    let mut baro = Icp10125::new(I2cMock::new(&all));
    let mut delay = CheckedDelay::new(&[
        DelayTx::delay_us(RESET_WAIT_US),
        DelayTx::delay_ms(OTP_SETUP_WAIT_MS),
    ]);
    baro.configure(&mut delay).expect("configure");
    delay.done();
    baro
}

/// A raw count at a limit of its format gives the saturation error with the bit of that channel:
/// bit 0 is the pressure, bit 1 is the temperature.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn read_refuses_a_count_at_a_format_limit_and_names_it() {
    let cases: [(u16, u16, u16, u8); 5] = [
        (0x8000, 0x0000, 0x0000, 0b01),
        (0x8000, 0xFFFF, 0xFF00, 0b01),
        (0x0000, 0x6000, 0x0000, 0b10),
        (0xFFFF, 0x6000, 0x0000, 0b10),
        (0xFFFF, 0xFFFF, 0xFF00, 0b11),
    ];
    for (t, p_hi, p_lo, channels) in cases {
        let mut baro = configured(vec![
            I2cTx::write(ADDRESS, vec![0x68, 0x25]),
            I2cTx::read(ADDRESS, measurement(t, p_hi, p_lo)),
        ]);
        let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(Mode::Normal.conversion_ms())]);
        assert_eq!(
            baro.read(&mut delay),
            Err(Error::Saturated { channels }),
            "t {t:04X} p {p_hi:04X}{p_lo:04X}"
        );
        delay.done();
        baro.release().done();
    }
    let inside = RawCounts {
        temperature: 1,
        pressure: 0x00FF_FFFE,
    };
    assert_eq!(saturated_counts(inside), 0);
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::Crc,
        Error::NotConfigured,
        Error::WrongIdentity(0),
        Error::ConfigurationLost(0),
        Error::OutOfRange,
        Error::Conversion,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::Crc
            | Error::NotConfigured
            | Error::WrongIdentity(_)
            | Error::ConfigurationLost(_)
            | Error::OutOfRange
            | Error::Conversion => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// `configure` and `read` send only the commands of the C++ driver: read ID, soft reset, set OTP
/// address with its argument, read OTP and a measurement command.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn the_driver_sends_only_the_known_commands() {
    use crate::test_bus::RecordingI2c;
    let mut all = id_transactions(0x08);
    all.push(I2cTx::write(ADDRESS, vec![0x80, 0x5D]));
    all.extend(otp_transactions());
    all.push(I2cTx::write(ADDRESS, vec![0x68, 0x25]));
    all.push(I2cTx::read(ADDRESS, measurement(0x8000, 0x6000, 0x0000)));
    let mut baro = Icp10125::new(RecordingI2c::new(I2cMock::new(&all)));
    let mut delay = CheckedDelay::new(&[
        DelayTx::delay_us(RESET_WAIT_US),
        DelayTx::delay_ms(OTP_SETUP_WAIT_MS),
        DelayTx::delay_ms(Mode::Normal.conversion_ms()),
    ]);
    baro.configure(&mut delay).expect("configure");
    let _ = baro.read(&mut delay);
    delay.done();
    let mut bus = baro.release();
    let known: [&[u8]; 8] = [
        &[0xEF, 0xC8],
        &[0x80, 0x5D],
        &[0xC5, 0x95, 0x00, 0x66, 0x9C],
        &[0xC7, 0xF7],
        &[0x60, 0x9C],
        &[0x68, 0x25],
        &[0x70, 0xDF],
        &[0x78, 0x66],
    ];
    for write in &bus.writes {
        assert!(known.contains(&write.as_slice()), "command {write:02X?}");
    }
    bus.inner.done();
}

/// The CRC-8 of 0xBEEF is 0x92, the example of the part family.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn crc8_matches_the_known_example() {
    assert_eq!(crc8(&[0xBE, 0xEF]), 0x92);
    assert_eq!(crc8(&[0x00, 0x66]), 0x9C);
}

/// A word with a right CRC gives its value, and a word with a wrong CRC gives an error.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn check_word_accepts_good_crc_and_rejects_bad_crc() {
    assert_eq!(check_word(&[0xBE, 0xEF, 0x92]), Ok(0xBEEF));
    assert_eq!(check_word(&[0xBE, 0xEF, 0x93]), Err(CrcError));
    assert_eq!(check_word(&[0x12, 0x34, 0xFF]), Err(CrcError));
}

/// The probe returns the low five bits of the second ID byte, and the CRC of the word is checked.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn probe_returns_product_id_from_low_five_bits() {
    let tx = [
        I2cTx::write(ADDRESS, vec![0xEF, 0xC8]),
        I2cTx::read(ADDRESS, word(0x12, 0x08)),
        I2cTx::write(ADDRESS, vec![0xEF, 0xC8]),
        I2cTx::read(ADDRESS, word(0x12, 0xE8)),
    ];
    let mut baro = Icp10125::new(I2cMock::new(&tx));
    assert_eq!(baro.probe().expect("probe"), PRODUCT_ID);
    assert_eq!(baro.probe().expect("probe"), PRODUCT_ID);
    baro.release().done();
}

/// A wrong CRC in the ID word is an error, not an identity.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn probe_reports_crc_error_on_bad_id_word() {
    let tx = [
        I2cTx::write(ADDRESS, vec![0xEF, 0xC8]),
        I2cTx::read(ADDRESS, vec![0x08, 0x11, 0xFF]),
    ];
    let mut baro = Icp10125::new(I2cMock::new(&tx));
    assert_eq!(baro.probe(), Err(Error::Crc));
    baro.release().done();
}

/// The bring-up resets the part, sets the OTP address, and reads four constants, with each wait
/// taken from the delay that the caller gives.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn configure_reads_four_otp_constants_with_delays() {
    let baro = configured(vec![]);
    assert_eq!(baro.constants(), Some(K));
    baro.release().done();
}

/// A wrong CRC in an OTP word stops the bring-up with an error and leaves no constants.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn configure_stops_on_otp_crc_error() {
    let mut tx = id_transactions(0x08);
    tx.extend([
        I2cTx::write(ADDRESS, vec![0x80, 0x5D]),
        I2cTx::write(ADDRESS, vec![0xC5, 0x95, 0x00, 0x66, 0x9C]),
        I2cTx::write(ADDRESS, vec![0xC7, 0xF7]),
        I2cTx::read(ADDRESS, vec![0x12, 0x34, 0xFF]),
    ]);
    let mut baro = Icp10125::new(I2cMock::new(&tx));
    let mut delay = CheckedDelay::new(&[
        DelayTx::delay_us(RESET_WAIT_US),
        DelayTx::delay_ms(OTP_SETUP_WAIT_MS),
    ]);
    assert_eq!(baro.configure(&mut delay), Err(Error::Crc));
    assert_eq!(baro.constants(), None);
    delay.done();
    baro.release().done();
}

/// The OTP unpacking reads each word as a big-endian unsigned value.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn unpack_otp_reads_big_endian_words() {
    let mut words = [[0u8; WORD_BYTES]; OTP_WORDS];
    for (w, k) in words.iter_mut().zip(K) {
        let [hi, lo] = k.to_be_bytes();
        *w = [hi, lo, crc8(&[hi, lo])];
    }
    assert_eq!(unpack_otp(&words), Ok(K));
    words[3][2] ^= 1;
    assert_eq!(unpack_otp(&words), Err(CrcError));
}

/// Each mode has its command and its conversion time.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn modes_have_their_commands_and_conversion_times() {
    let all = [
        (Mode::LowPower, 0x609C, 2),
        (Mode::Normal, 0x6825, 7),
        (Mode::LowNoise, 0x70DF, 24),
        (Mode::UltraLowNoise, 0x7866, 95),
    ];
    for (mode, command, ms) in all {
        assert_eq!(mode.command(), command);
        assert_eq!(mode.conversion_ms(), ms);
    }
}

/// A measurement sends the command, waits for the conversion time of the mode, reads nine bytes,
/// and gives pascals and degrees Celsius.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn read_sends_command_waits_and_decodes() {
    let mut baro = configured(vec![
        I2cTx::write(ADDRESS, vec![0x78, 0x66]),
        I2cTx::read(ADDRESS, measurement(0x1234, 0x5678, 0x9ABC)),
    ]);
    baro.set_mode(Mode::UltraLowNoise);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(95)]);
    let s = baro.read(&mut delay).expect("read");
    delay.done();
    assert!(
        close(s.sensor_temperature_celsius, -32.5565, 0.001),
        "t={}",
        s.sensor_temperature_celsius
    );
    assert!(
        close(s.pressure_pascals, 46_036.7, 1.0),
        "p={}",
        s.pressure_pascals
    );
    baro.release().done();
}

/// A measurement before the OTP read is an error and causes no bus traffic.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn read_before_configure_is_an_error() {
    let mut baro = Icp10125::new(I2cMock::new(&[]));
    let mut delay = CheckedDelay::new(&[]);
    assert_eq!(baro.read(&mut delay), Err(Error::NotConfigured));
    delay.done();
    baro.release().done();
}

/// A wrong CRC in any of the three measurement words gives an error.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn measurement_crc_error_in_each_word_is_reported() {
    for bad in [2usize, 5, 8] {
        let mut data = measurement(0x1234, 0x5678, 0x9ABC);
        data[bad] ^= 0xFF;
        let raw: [u8; MEASUREMENT_BYTES] = data.clone().try_into().expect("nine bytes");
        assert_eq!(decode_measurement(&raw), Err(CrcError));
        let mut baro = configured(vec![
            I2cTx::write(ADDRESS, vec![0x68, 0x25]),
            I2cTx::read(ADDRESS, data),
        ]);
        let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(7)]);
        assert_eq!(baro.read(&mut delay), Err(Error::Crc));
        delay.done();
        baro.release().done();
    }
}

/// The pressure count is the high word and the first byte of the low word.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn decode_measurement_builds_pressure_from_three_bytes() {
    let raw: [u8; MEASUREMENT_BYTES] = measurement(0x1234, 0x5678, 0x9ABC)
        .try_into()
        .expect("nine bytes");
    assert_eq!(
        decode_measurement(&raw),
        Ok(RawCounts {
            temperature: 0x1234,
            pressure: 0x56_789A
        })
    );
}

/// Known raw counts convert to the expected temperature and pressure.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn convert_known_counts_to_pascals_and_celsius() {
    let mid = convert(
        RawCounts {
            temperature: 0x8000,
            pressure: 0x80_0000,
        },
        &K,
    )
    .expect("finite");
    assert!(
        close(mid.sensor_temperature_celsius, 42.5, 1e-4),
        "t={}",
        mid.sensor_temperature_celsius
    );
    assert!(
        close(mid.pressure_pascals, 308_571.4, 5.0),
        "p={}",
        mid.pressure_pascals
    );
    let top = convert(
        RawCounts {
            temperature: 0xFFFF,
            pressure: 0xFF,
        },
        &K,
    )
    .expect("finite");
    assert!(
        close(top.sensor_temperature_celsius, 129.997, 0.001),
        "t={}",
        top.sensor_temperature_celsius
    );
    assert!(
        close(top.pressure_pascals, 65_709.5, 5.0),
        "p={}",
        top.pressure_pascals
    );
}

/// Constants that make a divisor of the pressure conversion zero give no sample, not a value that
/// is not finite. At the temperature count 0x8000, `k3` = 1792 makes `s1` equal to `s2`.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn convert_refuses_constants_that_make_a_divisor_zero() {
    let raw = RawCounts {
        temperature: 0x8000,
        pressure: 0x80_0000,
    };
    assert_eq!(pressure_pa(raw, &[0, 0, 0, 1792]), None);
    assert_eq!(convert(raw, &[0, 0, 0, 1792]), None);
}

/// A bus error in a command write is returned as `Error::Bus`.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn bus_error_is_reported() {
    let tx = [I2cTx::write(ADDRESS, vec![0xEF, 0xC8]).with_error(ErrorKind::Other)];
    let mut baro = Icp10125::new(I2cMock::new(&tx));
    assert_eq!(baro.probe(), Err(Error::Bus(ErrorKind::Other)));
    baro.release().done();
}

/// A bus error in the reset write stops the bring-up before any wait.
/// @relation(SPH-LIB-DEV-020, scope=function, role=Verifies)
#[test]
fn configure_reports_bus_error_on_reset() {
    let mut tx = id_transactions(0x08);
    tx.push(I2cTx::write(ADDRESS, vec![0x80, 0x5D]).with_error(ErrorKind::Other));
    let mut baro = Icp10125::new(I2cMock::new(&tx));
    let mut delay = CheckedDelay::new(&[]);
    assert_eq!(
        baro.configure(&mut delay),
        Err(Error::Bus(ErrorKind::Other))
    );
    delay.done();
    baro.release().done();
}

/// A part with another product ID is refused, before any reset.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_identity() {
    let tx = id_transactions(0x09);
    let mut baro = Icp10125::new(I2cMock::new(&tx));
    let mut delay = CheckedDelay::new(&[]);
    assert_eq!(baro.configure(&mut delay), Err(Error::WrongIdentity(0x09)));
    assert_eq!(baro.constants(), None);
    delay.done();
    baro.release().done();
}

/// A health check of a configured part reads the ID word and does not wait.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_accepts_a_part_that_gives_its_id() {
    let mut baro = configured(id_transactions(0x08));
    assert_eq!(baro.health(), Ok(()));
    baro.release().done();
}

/// A health check finds a part that gives another ID.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_identity() {
    let mut baro = configured(id_transactions(0x01));
    assert_eq!(baro.health(), Err(Error::ConfigurationLost(0x01)));
    baro.release().done();
}

/// A health check finds a part that does not answer.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reports_a_part_that_does_not_answer() {
    let mut baro = configured(vec![
        I2cTx::write(ADDRESS, vec![0xEF, 0xC8]).with_error(ErrorKind::Other)
    ]);
    assert_eq!(baro.health(), Err(Error::Bus(ErrorKind::Other)));
    baro.release().done();
}

/// A health check before `configure` is an error and causes no bus traffic.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_before_configure_is_an_error() {
    let mut baro = Icp10125::new(I2cMock::new(&[]));
    assert_eq!(baro.health(), Err(Error::NotConfigured));
    baro.release().done();
}

/// Each read starts a new conversion, so two reads give two samples and two waits.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn each_read_is_a_new_conversion() {
    let mut baro = configured(vec![
        I2cTx::write(ADDRESS, vec![0x68, 0x25]),
        I2cTx::read(ADDRESS, measurement(0x1234, 0x5678, 0x9ABC)),
        I2cTx::write(ADDRESS, vec![0x68, 0x25]),
        I2cTx::read(ADDRESS, measurement(0x1234, 0x5678, 0x9ABC)),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(7), DelayTx::delay_ms(7)]);
    baro.read(&mut delay).expect("first read");
    baro.read(&mut delay).expect("second read");
    delay.done();
    baro.release().done();
}

/// A pressure outside the accepted range gives an error, not a sample. With these constants, the
/// pressure count 0x80_0000 at the temperature count 0x8000 gives about 308 kPa.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn read_refuses_a_pressure_outside_the_range() {
    let mut baro = configured(vec![
        I2cTx::write(ADDRESS, vec![0x68, 0x25]),
        I2cTx::read(ADDRESS, measurement(0x8000, 0x8000, 0x0000)),
    ]);
    let mut delay = CheckedDelay::new(&[DelayTx::delay_ms(7)]);
    assert_eq!(baro.read(&mut delay), Err(Error::OutOfRange));
    delay.done();
    baro.release().done();
}

/// The range check accepts the limits and refuses a value outside them and a value that is not
/// finite.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn in_range_checks_both_values() {
    assert!(in_range(PRESSURE_MIN_PA, TEMPERATURE_MIN_C));
    assert!(in_range(PRESSURE_MAX_PA, TEMPERATURE_MAX_C));
    assert!(!in_range(PRESSURE_MIN_PA - 1.0, 20.0));
    assert!(!in_range(PRESSURE_MAX_PA + 1.0, 20.0));
    assert!(!in_range(100_000.0, TEMPERATURE_MAX_C + 1.0));
    assert!(!in_range(f32::NAN, 20.0));
    assert!(!in_range(100_000.0, f32::INFINITY));
}

/// A decode gives the shared `Barometer` type, in pascals and degrees Celsius.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn convert_gives_the_shared_barometer_type() {
    let b: Barometer = convert(
        RawCounts {
            temperature: 0x8000,
            pressure: 0x80_0000,
        },
        &K,
    )
    .expect("finite");
    assert!(close(b.sensor_temperature_celsius, 42.5, 1e-4));
}
