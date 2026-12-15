#![allow(
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
    clippy::cognitive_complexity,
    reason = "test code; a test checks each part of the family in sequence"
)]
use super::*;
use crate::sensor::Power;
use embedded_hal::i2c::ErrorKind;
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};

const ADDR: u8 = DEFAULT_ADDRESS;
const PARTS: [Part; 4] = [Part::Ina226, Part::Ina228, Part::Ina237, Part::Ina238];

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

// A delay that does not wait.
struct NoDelay;
impl embedded_hal::delay::DelayNs for NoDelay {
    fn delay_ns(&mut self, _ns: u32) {}
}

// A delay that records each wait, in nanoseconds, and does not wait.
#[derive(Default)]
struct Recorded(Vec<u32>);
impl embedded_hal::delay::DelayNs for Recorded {
    fn delay_ns(&mut self, ns: u32) {
        self.0.push(ns);
    }
}

fn calibration(part: Part, shunt_ohm: f32, max_current_a: f32) -> Calibration {
    Calibration::new(part, shunt_ohm, max_current_a).expect("the calibration input is valid")
}

fn driver(part: Part, expected: &[I2cTx]) -> Ina2xx<I2cMock> {
    Ina2xx::new(I2cMock::new(expected), ADDR, calibration(part, 0.001, 10.0))
}

fn rd(reg: u8, bytes: &[u8]) -> I2cTx {
    I2cTx::write_read(ADDR, vec![reg], bytes.to_vec())
}

fn wr(reg: u8, value: u16) -> I2cTx {
    let [hi, lo] = value.to_be_bytes();
    I2cTx::write(ADDR, vec![reg, hi, lo])
}

// A calibration with a chosen current LSB, to use the worked examples of the data sheets. The
// maximum current is 100 A.
fn fixed(part: Part, current_lsb_a: f64, shunt_cal: u16) -> Calibration {
    Calibration {
        part,
        current_lsb_a,
        shunt_cal,
        current_max_counts: round_up_counts(100.0 / current_lsb_a),
        power_max_counts: round_up_counts(
            part.spec().bus_max_v * 100.0 / (part.spec().power_ratio * current_lsb_a),
        ),
    }
}

// The identity reads of `probe` for a part that answers as itself.
fn id_txs(part: Part) -> Vec<I2cTx> {
    match part {
        Part::Ina226 => vec![rd(0xFE, &[0x54, 0x49]), rd(0xFF, &[0x22, 0x61])],
        Part::Ina228 => vec![rd(0x3E, &[0x54, 0x49]), rd(0x3F, &[0x22, 0x81])],
        Part::Ina237 => vec![rd(0x3E, &[0x54, 0x49])],
        Part::Ina238 => vec![rd(0x3E, &[0x54, 0x49]), rd(0x3F, &[0x23, 0x81])],
    }
}

// The transfers of `configure` after the identity check, for 10 A and 1 mOhm.
fn setup_txs(part: Part) -> Vec<I2cTx> {
    let mut txs = vec![wr(0x00, 0x8000), rd(0x00, &[0x00, 0x00])];
    match part {
        Part::Ina226 => txs.extend([
            wr(0x05, 0x2800),
            wr(0x00, 0x4527),
            rd(0x05, &[0x28, 0x00]),
            rd(0x00, &[0x45, 0x27]),
        ]),
        _ => {
            let cal = if part == Part::Ina228 { 0x0106 } else { 0x019A };
            let [hi, lo] = u16::to_be_bytes(cal);
            txs.extend([
                wr(0x02, cal),
                wr(0x00, 0x0000),
                wr(0x01, 0xFB6A),
                wr(0x0B, 0x8001),
                rd(0x02, &[hi, lo]),
                rd(0x00, &[0x00, 0x00]),
                rd(0x01, &[0xFB, 0x6A]),
                rd(0x0B, &[0x80, 0x01]),
            ]);
        }
    }
    txs
}

// The register with the conversion-ready flag.
fn status_reg(part: Part) -> u8 {
    part.spec().status
}

// A status read that reports a new conversion.
fn ready(part: Part) -> I2cTx {
    let [hi, lo] = part.spec().ready_mask.to_be_bytes();
    rd(status_reg(part), &[hi, lo])
}

// A status read that reports no new conversion.
fn idle(part: Part) -> I2cTx {
    rd(status_reg(part), &[0x00, 0x00])
}

// A configured driver for 10 A and 1 mOhm. The mock expects the bring-up, then `after`.
fn configured(part: Part, after: &[I2cTx]) -> Ina2xx<I2cMock> {
    let mut txs = id_txs(part);
    txs.extend(setup_txs(part));
    txs.extend(after.iter().cloned());
    let mut dev = driver(part, &txs);
    dev.configure(&mut NoDelay)
        .expect("the bring-up of the fixture succeeds");
    dev
}

/// The INA226 identity check reads the manufacturer ID at 0xFE and the die ID at 0xFF, and
/// accepts both die IDs that the data sheet lists (0x2260 and 0x2261).
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn probe_accepts_an_ina226_with_either_die_id() {
    for die in [[0x22, 0x60], [0x22, 0x61]] {
        let mut dev = driver(Part::Ina226, &[rd(0xFE, &[0x54, 0x49]), rd(0xFF, &die)]);
        assert_eq!(dev.probe().expect("an INA226 is accepted"), 0x26);
        dev.release().done();
    }
}

/// The INA228 identity check reads the manufacturer ID at 0x3E and the device ID 0x2281 at 0x3F.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn probe_accepts_an_ina228() {
    let mut dev = driver(
        Part::Ina228,
        &[rd(0x3E, &[0x54, 0x49]), rd(0x3F, &[0x22, 0x81])],
    );
    assert_eq!(dev.probe().expect("an INA228 is accepted"), 0x28);
    dev.release().done();
}

/// The INA237 has no device ID register, so the identity check reads the manufacturer ID only.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn probe_of_an_ina237_reads_only_the_manufacturer_id() {
    let mut dev = driver(Part::Ina237, &[rd(0x3E, &[0x54, 0x49])]);
    assert_eq!(dev.probe().expect("an INA237 is accepted"), 0x37);
    dev.release().done();
}

/// The INA238 identity check reads the manufacturer ID and the device ID 0x2381, and ignores the
/// revision in the low 4 bits.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn probe_accepts_an_ina238_of_any_revision() {
    for id in [[0x23, 0x81], [0x23, 0x80], [0x23, 0x8F]] {
        let mut dev = driver(Part::Ina238, &[rd(0x3E, &[0x54, 0x49]), rd(0x3F, &id)]);
        assert_eq!(dev.probe().expect("an INA238 is accepted"), 0x38);
        dev.release().done();
    }
}

/// A device that does not return the manufacturer ID of Texas Instruments is refused after one
/// read, and the error holds the value that was read.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn probe_refuses_a_wrong_manufacturer_id() {
    for part in PARTS {
        let reg = if part == Part::Ina226 { 0xFE } else { 0x3E };
        let mut dev = driver(part, &[rd(reg, &[0x12, 0x34])]);
        assert_eq!(
            dev.probe(),
            Err(Error::WrongManufacturer { found: 0x1234 }),
            "{part:?}"
        );
        dev.release().done();
    }
}

/// A device of another part is refused: the device ID of an INA228 on a driver for an INA238,
/// of an INA238 on an INA228, and of an INA228 on an INA226.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn probe_refuses_a_device_of_another_part() {
    let cases = [
        (Part::Ina238, 0x3E, 0x3F, [0x22, 0x81], 0x2281),
        (Part::Ina228, 0x3E, 0x3F, [0x23, 0x81], 0x2381),
        (Part::Ina226, 0xFE, 0xFF, [0x22, 0x81], 0x2281),
    ];
    for (part, mfr, dev_reg, id, found) in cases {
        let mut dev = driver(part, &[rd(mfr, &[0x54, 0x49]), rd(dev_reg, &id)]);
        assert_eq!(dev.probe(), Err(Error::WrongDevice { found }), "{part:?}");
        dev.release().done();
    }
}

/// A bus error during the identity read is returned as `Error::Bus`.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn probe_returns_a_bus_error() {
    let mut dev = driver(
        Part::Ina237,
        &[rd(0x3E, &[0, 0]).with_error(ErrorKind::Other)],
    );
    assert_eq!(dev.probe(), Err(Error::Bus(ErrorKind::Other)));
    dev.release().done();
}

/// The configure sequence of an INA237 for 10 A and 1 mOhm: identity, reset, one poll,
/// SHUNT_CAL = 410 (0x19A) at 0x02, CONFIG = 0, ADC_CONFIG = 0xFB6A, ALATCH, the read-back, with
/// the waits of the C++ driver.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn configure_writes_the_ina237_sequence() {
    let mut expected = id_txs(Part::Ina237);
    expected.extend(setup_txs(Part::Ina237));
    let mut dev = driver(Part::Ina237, &expected);
    let mut delay = Recorded::default();
    dev.configure(&mut delay).expect("the bring-up succeeds");
    assert_eq!(
        delay.0,
        [10_000_000, 10_000_000],
        "reset wait, then settle wait"
    );
    dev.release().done();
}

/// The INA238 takes the same sequence as the INA237, with its device ID read.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn configure_writes_the_ina238_sequence() {
    let mut expected = id_txs(Part::Ina238);
    expected.extend(setup_txs(Part::Ina238));
    let mut dev = driver(Part::Ina238, &expected);
    dev.configure(&mut NoDelay).expect("the bring-up succeeds");
    dev.release().done();
}

/// The INA228 calibration for 10 A and 1 mOhm: the current LSB is 20 uA, and SHUNT_CAL is 262
/// (0x106) with the constant 13107.2e6 of the INA228.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn configure_writes_the_ina228_sequence() {
    let mut expected = id_txs(Part::Ina228);
    expected.extend(setup_txs(Part::Ina228));
    let mut dev = driver(Part::Ina228, &expected);
    dev.configure(&mut NoDelay).expect("the bring-up succeeds");
    dev.release().done();
}

/// The INA226 has its calibration at 0x05, no ADC_CONFIG register and one CONFIG write with the
/// averaging, the conversion times and the mode. For 10 A and 1 mOhm the LSB is 500 uA and CAL is
/// 10240 (0x2800).
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn configure_writes_the_ina226_sequence() {
    let mut expected = id_txs(Part::Ina226);
    expected.extend(setup_txs(Part::Ina226));
    let mut dev = driver(Part::Ina226, &expected);
    dev.configure(&mut NoDelay).expect("the bring-up succeeds");
    dev.release().done();
}

/// Each wait of the bring-up is a call of the delay that the caller gives: 10 ms after the
/// reset, 10 ms after each poll that still shows the reset bit, and 10 ms to settle
/// (SPH-LIB-DEV-014).
/// @relation(SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn each_wait_of_the_bring_up_is_a_call_of_the_given_delay() {
    let mut expected = id_txs(Part::Ina237);
    expected.extend([
        wr(0x00, 0x8000),
        rd(0x00, &[0x80, 0x00]),
        rd(0x00, &[0x80, 0x00]),
        rd(0x00, &[0x00, 0x00]),
    ]);
    expected.extend(setup_txs(Part::Ina237).into_iter().skip(2));
    let mut dev = driver(Part::Ina237, &expected);
    let mut delay = Recorded::default();
    dev.configure(&mut delay).expect("the bring-up succeeds");
    assert_eq!(delay.0, [10_000_000; 4], "reset, two polls, settle");
    dev.release().done();
}

/// The reset bit that never clears gives `Error::ResetTimeout` after eleven reads and ten polls
/// waits, as in the C++ driver, and nothing is written afterwards.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn configure_times_out_when_the_reset_bit_stays_set() {
    let mut expected = id_txs(Part::Ina237);
    expected.push(wr(0x00, 0x8000));
    expected.extend((0..11).map(|_| rd(0x00, &[0x80, 0x00])));
    let mut dev = driver(Part::Ina237, &expected);
    let mut delay = Recorded::default();
    assert_eq!(dev.configure(&mut delay), Err(Error::ResetTimeout));
    assert_eq!(delay.0.len(), 11, "the reset wait and ten poll waits");
    dev.release().done();
}

/// A bus error on the write of the calibration ends the bring-up with `Error::Bus` and writes no
/// further register.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn configure_returns_a_bus_error_from_the_calibration_write() {
    let mut expected = id_txs(Part::Ina237);
    expected.extend([
        wr(0x00, 0x8000),
        rd(0x00, &[0x00, 0x00]),
        wr(0x02, 0x019A).with_error(ErrorKind::Other),
    ]);
    let mut dev = driver(Part::Ina237, &expected);
    assert_eq!(
        dev.configure(&mut NoDelay),
        Err(Error::Bus(ErrorKind::Other))
    );
    dev.release().done();
}

/// A bus error on the ADC configuration write ends the bring-up with `Error::Bus`.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn configure_returns_a_bus_error_from_the_adc_configuration_write() {
    let mut expected = id_txs(Part::Ina237);
    expected.extend([
        wr(0x00, 0x8000),
        rd(0x00, &[0x00, 0x00]),
        wr(0x02, 0x019A),
        wr(0x00, 0x0000),
        wr(0x01, 0xFB6A).with_error(ErrorKind::Other),
    ]);
    let mut dev = driver(Part::Ina237, &expected);
    assert_eq!(
        dev.configure(&mut NoDelay),
        Err(Error::Bus(ErrorKind::Other))
    );
    dev.release().done();
}

/// `configure` refuses a part with a wrong manufacturer ID or a device ID of another part, and
/// writes no register.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_different_part_before_it_writes() {
    let mut dev = driver(Part::Ina238, &[rd(0x3E, &[0x12, 0x34])]);
    assert_eq!(
        dev.configure(&mut NoDelay),
        Err(Error::WrongManufacturer { found: 0x1234 })
    );
    dev.release().done();
    let mut dev = driver(
        Part::Ina238,
        &[rd(0x3E, &[0x54, 0x49]), rd(0x3F, &[0x22, 0x81])],
    );
    assert_eq!(
        dev.configure(&mut NoDelay),
        Err(Error::WrongDevice { found: 0x2281 })
    );
    dev.release().done();
}

/// A calibration register that does not hold the value that `configure` wrote gives
/// `Error::ReadBack`, which names the register and both values.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_calibration_that_does_not_read_back() {
    let mut expected = id_txs(Part::Ina237);
    expected.extend(setup_txs(Part::Ina237).into_iter().take(6));
    expected.push(rd(0x02, &[0x00, 0x00]));
    let mut dev = driver(Part::Ina237, &expected);
    assert_eq!(
        dev.configure(&mut NoDelay),
        Err(Error::ReadBack {
            register: 0x02,
            wrote: 0x019A,
            read: 0x0000
        })
    );
    dev.release().done();
}

/// Each configuration register is read back: CONFIG and ADC_CONFIG of the INA228, and CONFIG of
/// the INA226.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_configuration_register_that_does_not_read_back() {
    let mut expected = id_txs(Part::Ina228);
    expected.extend(setup_txs(Part::Ina228).into_iter().take(6));
    expected.extend([
        rd(0x02, &[0x01, 0x06]),
        rd(0x00, &[0x00, 0x00]),
        rd(0x01, &[0xFB, 0x68]),
    ]);
    let mut dev = driver(Part::Ina228, &expected);
    assert_eq!(
        dev.configure(&mut NoDelay),
        Err(Error::ReadBack {
            register: 0x01,
            wrote: 0xFB6A,
            read: 0xFB68
        })
    );
    dev.release().done();
    let mut expected = id_txs(Part::Ina226);
    expected.extend(setup_txs(Part::Ina226).into_iter().take(4));
    expected.extend([rd(0x05, &[0x28, 0x00]), rd(0x00, &[0x45, 0x26])]);
    let mut dev = driver(Part::Ina226, &expected);
    assert_eq!(
        dev.configure(&mut NoDelay),
        Err(Error::ReadBack {
            register: 0x00,
            wrote: 0x4527,
            read: 0x4526
        })
    );
    dev.release().done();
}

/// The read-back does not compare bit 15 of the calibration register (reserved) or bit 15 of
/// CONFIG (the reset bit, which clears by itself), so a part that returns them set is accepted.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn read_back_leaves_out_the_bits_that_the_part_changes() {
    let mut expected = id_txs(Part::Ina226);
    expected.extend(setup_txs(Part::Ina226).into_iter().take(4));
    expected.extend([rd(0x05, &[0xA8, 0x00]), rd(0x00, &[0xC5, 0x27])]);
    let mut dev = driver(Part::Ina226, &expected);
    dev.configure(&mut NoDelay)
        .expect("the compared bits are equal");
    dev.release().done();
}

/// `health` reads the calibration register, CONFIG and ADC_CONFIG, and accepts a part that holds
/// the configuration that `configure` wrote. It reads nothing else and writes nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_accepts_the_configuration_that_configure_wrote() {
    let mut dev = configured(
        Part::Ina237,
        &[
            rd(0x02, &[0x01, 0x9A]),
            rd(0x00, &[0x00, 0x00]),
            rd(0x01, &[0xFB, 0x6A]),
        ],
    );
    dev.health().expect("the configuration is unchanged");
    dev.release().done();
    let mut dev = configured(
        Part::Ina226,
        &[rd(0x05, &[0x28, 0x00]), rd(0x00, &[0x45, 0x27])],
    );
    dev.health().expect("the configuration is unchanged");
    dev.release().done();
}

/// A part that reset has a calibration register of zero and its reset configuration. `health`
/// gives `Error::ConfigurationLost` for the calibration register, which is the case where the
/// current reads zero with no other error.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_that_reset() {
    let mut dev = configured(Part::Ina238, &[rd(0x02, &[0x00, 0x00])]);
    assert_eq!(
        dev.health(),
        Err(Error::ConfigurationLost {
            register: 0x02,
            expected: 0x019A,
            found: 0
        })
    );
    dev.release().done();
}

/// `health` finds a changed ADC_CONFIG that has the reset value 0xFB68.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_adc_configuration() {
    let mut dev = configured(
        Part::Ina228,
        &[
            rd(0x02, &[0x01, 0x06]),
            rd(0x00, &[0x00, 0x00]),
            rd(0x01, &[0xFB, 0x68]),
        ],
    );
    assert_eq!(
        dev.health(),
        Err(Error::ConfigurationLost {
            register: 0x01,
            expected: 0xFB6A,
            found: 0xFB68
        })
    );
    dev.release().done();
}

/// `health` of a driver that `configure` has not completed gives `Error::NotConfigured` and uses
/// no bus transfer.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_before_configure_is_refused() {
    let mut dev = driver(Part::Ina237, &[]);
    assert_eq!(dev.health(), Err(Error::NotConfigured));
    dev.release().done();
}

/// `health` does not wait: it takes no delay.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_makes_only_reads_of_the_configuration_registers() {
    let mut dev = configured(
        Part::Ina237,
        &[
            rd(0x02, &[0x01, 0x9A]),
            rd(0x00, &[0x00, 0x00]),
            rd(0x01, &[0xFB, 0x6A]),
        ],
    );
    // The mock fails the test on any transfer that is not in the list, so a write would fail.
    dev.health().expect("the configuration is unchanged");
    dev.release().done();
}

/// The SHUNT_CAL of the worked examples of the data sheets: INA226 2560 for 1 mA and 2 mOhm,
/// INA228 4050 for 19.0735 uA and 16.2 mOhm, INA237 and INA238 4050 for 305.1758 uA and
/// 16.2 mOhm.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn shunt_cal_matches_the_worked_examples_of_the_data_sheets() {
    assert_eq!(Part::Ina226.shunt_cal(1e-3, 2e-3), Some(2560));
    assert_eq!(Part::Ina228.shunt_cal(19.0735e-6, 16.2e-3), Some(4050));
    assert_eq!(Part::Ina237.shunt_cal(305.1758e-6, 16.2e-3), Some(4050));
    assert_eq!(Part::Ina238.shunt_cal(305.1758e-6, 16.2e-3), Some(4050));
}

/// The minimum current LSB is the maximum current divided by 2^15, and by 2^19 for the INA228.
/// The data sheets give 457.7 uA for 15 A (INA226), 19.0735 uA and 305.1758 uA for 10 A.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn minimum_current_lsb_matches_the_data_sheets() {
    assert!((Part::Ina226.min_current_lsb(15.0) - 457.7e-6).abs() < 0.1e-6);
    assert!((Part::Ina228.min_current_lsb(10.0) - 19.0735e-6).abs() < 1e-9);
    assert!((Part::Ina237.min_current_lsb(10.0) - 305.1758e-6).abs() < 1e-9);
    assert!((Part::Ina238.min_current_lsb(10.0) - 305.1758e-6).abs() < 1e-9);
}

/// The current LSB rounds up to 1, 2 or 5 times a power of ten. A value that is already round is
/// unchanged, and 10 A on an INA237 gives 500 uA (the C++ test expects 0.3 mA to 0.6 mA).
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn current_lsb_rounds_up_to_one_two_or_five_times_a_power_of_ten() {
    let cases = [
        (1e-3, 1e-3),
        (2e-3, 2e-3),
        (5e-3, 5e-3),
        (9.15e-4, 1e-3),
        (1.1e-3, 2e-3),
        (2.1e-3, 5e-3),
        (5.1e-3, 1e-2),
        (3.0517578125e-4, 5e-4),
        (7.0, 10.0),
    ];
    for (min, round) in cases {
        let got = round_current_lsb(min).expect("a positive finite input has a result");
        assert!(
            (got - round).abs() <= round * 1e-12,
            "{min} gave {got}, not {round}"
        );
    }
    let c = calibration(Part::Ina237, 0.001, 10.0);
    assert!(c.current_lsb_a() > 0.0003 && c.current_lsb_a() < 0.0006);
}

/// The calibration of the C++ vector (5 A, 2 mOhm) on an INA237 is 328 (0x148), inside the
/// 15-bit register.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn calibration_of_five_amperes_and_two_milliohms_fits_the_register() {
    let c = calibration(Part::Ina237, 0.002, 5.0);
    assert_eq!(c.shunt_cal(), 328);
    assert!(c.shunt_cal() > 0 && c.shunt_cal() < 0x8000);
    assert_eq!(c.part(), Part::Ina237);
}

/// A shunt resistance that is zero, negative, NaN or infinite gives no calibration, for each part.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn calibration_refuses_an_invalid_shunt_resistance() {
    for part in PARTS {
        for shunt in [
            0.0,
            -0.001,
            f32::NAN,
            f32::INFINITY,
            f32::NEG_INFINITY,
            -0.0,
        ] {
            assert_eq!(
                Calibration::new(part, shunt, 10.0),
                Err(CalibrationError::ShuntResistance),
                "{part:?} {shunt}"
            );
        }
    }
}

/// A maximum current that is zero, negative, NaN or infinite gives no calibration.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn calibration_refuses_an_invalid_maximum_current() {
    for part in PARTS {
        for current in [0.0, -1.0, f32::NAN, f32::INFINITY] {
            assert_eq!(
                Calibration::new(part, 0.001, current),
                Err(CalibrationError::MaximumCurrent),
                "{part:?} {current}"
            );
        }
    }
}

/// A SHUNT_CAL that is above 15 bits, or below 1, gives no calibration: a 1 Ohm shunt with
/// 10 A is too large for the INA237, and a shunt of 1 nOhm is too small.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn calibration_refuses_a_shunt_cal_that_does_not_fit_the_register() {
    for part in [Part::Ina228, Part::Ina237, Part::Ina238] {
        assert_eq!(
            Calibration::new(part, 1.0, 10.0),
            Err(CalibrationError::ShuntCalOutOfRange),
            "{part:?} large"
        );
        assert_eq!(
            Calibration::new(part, 1e-9, 10.0),
            Err(CalibrationError::ShuntCalOutOfRange),
            "{part:?} small"
        );
    }
    // The INA226 divides by the shunt, so the limits swap.
    assert_eq!(
        Calibration::new(Part::Ina226, 1e-9, 10.0),
        Err(CalibrationError::ShuntCalOutOfRange)
    );
    assert_eq!(
        Calibration::new(Part::Ina226, 1e9, 10.0),
        Err(CalibrationError::ShuntCalOutOfRange)
    );
}

// The converted values of a raw sample, in the order: shunt voltage, bus voltage, current, power.
fn converted(c: &Calibration, raw: &RawSample) -> (f32, f32, f32, f32) {
    (
        c.shunt_voltage_volts(raw),
        c.bus_voltage_volts(raw),
        c.current_amps(raw),
        c.power_watts(raw),
    )
}

/// The INA237 decode of the C++ vector: shunt 1000 counts is 5 mV, bus 0x4000 is 51.2 V,
/// the die temperature 0x0C80 is 25 degrees Celsius, current and power scale with the LSB.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_converts_an_ina237_reading() {
    let c = calibration(Part::Ina237, 0.001, 10.0);
    let raw = RawSample {
        shunt: 1000,
        bus: 0x4000,
        current: 4096,
        power: 65_536,
        temperature: Format::I12Hi16.extract(0x0C80),
    };
    let (shunt, bus, current, power) = converted(&c, &raw);
    assert!(close(shunt, 0.005, 1e-7));
    assert!(close(bus, 51.2, 1e-4));
    assert!(close(current, 4096.0 * 5e-4, 1e-4), "{current}");
    assert!(close(power, 65_536.0 * 0.2 * 5e-4, 1e-3), "{power}");
    assert_eq!(c.die_temperature_celsius(&raw), Some(25.0));
    assert_eq!(
        c.power_sample(&raw),
        Power {
            voltage_volts: bus,
            current_amps: current
        }
    );
}

/// A negative shunt voltage and current (reverse flow) decode as negative, while the bus voltage
/// stays positive and the power is zero.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_keeps_the_sign_of_a_reverse_current() {
    let c = calibration(Part::Ina237, 0.001, 10.0);
    let raw = RawSample {
        shunt: Format::I16.extract(0xF000),
        bus: Format::U16.extract(0x3E80),
        current: Format::I16.extract(0x8000),
        power: 0,
        temperature: 0,
    };
    let (shunt, bus, current, power) = converted(&c, &raw);
    assert!(close(shunt, -0.02048, 1e-7));
    assert!(bus > 0.0);
    assert!(close(current, -16.384, 1e-3), "{current}");
    assert_eq!(power, 0.0);
}

/// The maximum raw values of an INA237 decode to the full-scale values: 163.84 mV (less one
/// count) on the shunt, and a bus voltage above 200 V as the C++ boundary test expects for 0xFFFF.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_converts_the_maximum_raw_values() {
    let c = calibration(Part::Ina237, 0.001, 10.0);
    let raw = RawSample {
        shunt: 0x7FFF,
        bus: 0xFFFF,
        current: 0x7FFF,
        power: 0x7F_FFFF,
        temperature: 0x7FF,
    };
    let (shunt, bus, current, power) = converted(&c, &raw);
    assert!(close(shunt, 0.163_835, 1e-6));
    assert!(bus > 200.0);
    assert!(current > 0.0 && power > 0.0);
    assert!(
        c.die_temperature_celsius(&raw)
            .expect("the INA237 has a temperature")
            > 0.0
    );
}

/// The INA226 example of the data sheet (section 6.5.1): shunt 8000 counts is 20 mV, bus 9584
/// counts is 11.98 V, current 10000 counts at 1 mA is 10 A, and power 4792 counts at 25 mW is
/// 119.8 W. The INA226 has no temperature.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_converts_the_ina226_data_sheet_example() {
    let c = fixed(Part::Ina226, 1e-3, 2560);
    let raw = RawSample {
        shunt: 8000,
        bus: 9584,
        current: 10_000,
        power: 4792,
        temperature: 0,
    };
    let (shunt, bus, current, power) = converted(&c, &raw);
    assert!(close(shunt, 0.020, 1e-6));
    assert!(close(bus, 11.98, 1e-3));
    assert!(close(current, 10.0, 1e-4));
    assert!(close(power, 119.8, 1e-2), "{power}");
    assert_eq!(c.die_temperature_celsius(&raw), None);
}

/// The INA228 uses 20-bit values in bits 23 to 4: 0x100000 on the bus is 65536 counts of
/// 195.3125 uV (12.8 V), 0xFFFFF0 on the shunt is -1 count of 312.5 nV, the temperature 3200
/// counts of 7.8125 mdegC is 25 degrees, and the power scales with 3.2 times the LSB.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_converts_an_ina228_reading() {
    let c = fixed(Part::Ina228, 20e-6, 262);
    let part = Part::Ina228;
    let raw = RawSample {
        shunt: part.shunt_field().format.extract(0xFF_FFF0),
        bus: part.bus_field().format.extract(0x10_0000),
        current: part.current_field().format.extract(0x80_0000),
        power: part.power_field().format.extract(1_000_000),
        temperature: part
            .temperature_field()
            .expect("the INA228 has a temperature")
            .format
            .extract(3200),
    };
    let (shunt, bus, current, power) = converted(&c, &raw);
    assert!(close(shunt, -312.5e-9, 1e-12));
    assert!(close(bus, 12.8, 1e-4));
    assert!(close(current, -524_288.0 * 20e-6, 1e-3), "{current}");
    assert!(close(power, 1_000_000.0 * 3.2 * 20e-6, 1e-2), "{power}");
    assert_eq!(c.die_temperature_celsius(&raw), Some(25.0));
}

/// The INA238 decode equals the INA237 decode for the same raw values.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_of_an_ina238_equals_that_of_an_ina237() {
    let raw = RawSample {
        shunt: -1234,
        bus: 0x2345,
        current: -321,
        power: 0x1234,
        temperature: -40,
    };
    let a = calibration(Part::Ina237, 0.002, 5.0);
    let b = calibration(Part::Ina238, 0.002, 5.0);
    assert_eq!(converted(&a, &raw), converted(&b, &raw));
    assert_eq!(
        a.die_temperature_celsius(&raw),
        b.die_temperature_celsius(&raw)
    );
}

/// The extraction of each format gives the sign, the position and the width that the data sheets
/// state, at the limits of each field.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn extract_gives_the_value_of_each_format() {
    assert_eq!(Format::I16.extract(0x8000), -32_768);
    assert_eq!(Format::I16.extract(0x7FFF), 32_767);
    assert_eq!(Format::U16.extract(0xFFFF), 65_535);
    assert_eq!(Format::U15.extract(0xFFFF), 32_767);
    assert_eq!(Format::I12Hi16.extract(0x8000), -2048);
    assert_eq!(Format::I12Hi16.extract(0x7FF0), 2047);
    assert_eq!(Format::I12Hi16.extract(0x0C80), 200);
    assert_eq!(Format::I20Hi24.extract(0x80_0000), -524_288);
    assert_eq!(Format::I20Hi24.extract(0x7F_FFF0), 524_287);
    assert_eq!(Format::I20Hi24.extract(0xFF_FFF0), -1);
    assert_eq!(Format::U20Hi24.extract(0xFF_FFF0), 1_048_575);
    assert_eq!(Format::U24.extract(0xFF_FFFF), 16_777_215);
    assert_eq!(Format::I16.width(), Width::Bytes2);
    assert_eq!(Format::I20Hi24.width(), Width::Bytes3);
}

/// `read_raw` reads the shunt, bus, current, power and temperature registers of an INA237 in this
/// order, between two reads of the status register, with 16-bit reads and a 24-bit read for the
/// power. `read` gives the bus voltage in volts and the current in amperes in the shared type.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn read_gets_the_ina237_registers_in_order() {
    let part = Part::Ina237;
    let regs = [
        ready(part),
        rd(0x04, &[0x03, 0xE8]),
        rd(0x05, &[0x40, 0x00]),
        rd(0x07, &[0x10, 0x00]),
        rd(0x08, &[0x01, 0x00, 0x00]),
        rd(0x06, &[0x0C, 0x80]),
        idle(part),
    ];
    let mut dev = configured(part, &regs);
    let raw = dev
        .read_raw()
        .expect("the read succeeds")
        .expect("a new conversion is ready");
    let c = *dev.calibration();
    assert!(close(c.shunt_voltage_volts(&raw), 0.005, 1e-7));
    assert!(close(c.power_watts(&raw), 65_536.0 * 0.2 * 5e-4, 1e-3));
    assert_eq!(c.die_temperature_celsius(&raw), Some(25.0));
    dev.release().done();
    let mut dev = configured(part, &regs);
    let sample = dev
        .read()
        .expect("the read succeeds")
        .expect("a new conversion is ready");
    assert!(close(sample.voltage_volts, 51.2, 1e-4));
    assert!(close(sample.current_amps, 4096.0 * 5e-4, 1e-4));
    dev.release().done();
}

/// The INA226 read uses its own registers (shunt 0x01, bus 0x02, power 0x03, current 0x04), the
/// Mask/Enable register for the flag, and no temperature register.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn read_gets_the_ina226_registers_without_a_temperature() {
    let part = Part::Ina226;
    let regs = [
        ready(part),
        rd(0x01, &[0x1F, 0x40]),
        rd(0x02, &[0x25, 0x70]),
        rd(0x04, &[0x27, 0x10]),
        rd(0x03, &[0x12, 0xB8]),
        idle(part),
    ];
    let mut txs = id_txs(part);
    txs.extend(setup_txs(part));
    txs.extend(regs);
    let mut dev = Ina2xx::new(
        I2cMock::new(&txs),
        ADDR,
        // The calibration of `setup_txs` with the LSB of the data sheet example.
        Calibration {
            shunt_cal: 0x2800,
            ..fixed(part, 1e-3, 2560)
        },
    );
    dev.configure(&mut NoDelay).expect("the bring-up succeeds");
    let raw = dev
        .read_raw()
        .expect("the read succeeds")
        .expect("a new conversion is ready");
    let c = *dev.calibration();
    assert!(close(c.shunt_voltage_volts(&raw), 0.020, 1e-6));
    assert!(close(c.current_amps(&raw), 10.0, 1e-4));
    assert_eq!(c.die_temperature_celsius(&raw), None);
    dev.release().done();
}

/// The INA228 read uses 3-byte reads for the shunt, bus, current and power registers, and a
/// 2-byte read for the temperature.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn read_gets_the_ina228_registers_with_three_bytes() {
    let part = Part::Ina228;
    let mut dev = configured(
        part,
        &[
            ready(part),
            rd(0x04, &[0x00, 0x00, 0x00]),
            rd(0x05, &[0x10, 0x00, 0x00]),
            rd(0x07, &[0x00, 0x00, 0x00]),
            rd(0x08, &[0x00, 0x00, 0x00]),
            rd(0x06, &[0x0C, 0x80]),
            idle(part),
        ],
    );
    let raw = dev
        .read_raw()
        .expect("the read succeeds")
        .expect("a new conversion is ready");
    let c = *dev.calibration();
    assert!(close(c.bus_voltage_volts(&raw), 12.8, 1e-4));
    assert_eq!(c.die_temperature_celsius(&raw), Some(25.0));
    dev.release().done();
}

/// A bus error during a read is returned as `Error::Bus` and stops the read.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn read_returns_a_bus_error() {
    let part = Part::Ina237;
    let mut dev = configured(
        part,
        &[
            ready(part),
            rd(0x04, &[0x00, 0x00]),
            rd(0x05, &[0x00, 0x00]).with_error(ErrorKind::Other),
        ],
    );
    assert_eq!(dev.read(), Err(Error::Bus(ErrorKind::Other)));
    dev.release().done();
}

/// A read before `configure` gives `Error::NotConfigured` and uses no bus transfer, because the
/// calibration register of the part can be zero and the current would then read zero.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn read_before_configure_is_refused() {
    for part in PARTS {
        let mut dev = driver(part, &[]);
        assert_eq!(dev.read(), Err(Error::NotConfigured), "{part:?}");
        assert_eq!(dev.read_raw(), Err(Error::NotConfigured), "{part:?}");
        dev.release().done();
    }
}

/// A read before the part reports a new conversion gives `Ok(None)`, with one read of the status
/// register and no read of a result register.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_without_a_new_conversion_gives_none() {
    for part in PARTS {
        let mut dev = configured(part, &[idle(part), idle(part)]);
        assert_eq!(dev.read(), Ok(None), "{part:?}");
        assert_eq!(dev.read_raw(), Ok(None), "{part:?}");
        dev.release().done();
    }
}

/// Each part has its own flag: CVRF (bit 3) of Mask/Enable on the INA226, CNVRF (bit 1) of
/// DIAG_ALRT on the others. A set bit of another flag is not a new conversion.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_checks_the_conversion_ready_bit_of_the_part() {
    let mut dev = configured(Part::Ina226, &[rd(0x06, &[0x00, 0x02])]);
    assert_eq!(dev.read(), Ok(None));
    dev.release().done();
    let mut dev = configured(Part::Ina238, &[rd(0x0B, &[0x00, 0x08])]);
    assert_eq!(dev.read(), Ok(None));
    dev.release().done();
    assert_eq!(Part::Ina226.spec().ready_mask, 0x0008);
    assert_eq!(Part::Ina228.spec().ready_mask, 0x0002);
    assert_eq!(Part::Ina237.spec().ready_mask, 0x0002);
    assert_eq!(Part::Ina238.spec().ready_mask, 0x0002);
}

// The registers of an INA237 sample, with the flag reads around them.
fn ina237_pass(after: I2cTx) -> Vec<I2cTx> {
    vec![
        rd(0x04, &[0x03, 0xE8]),
        rd(0x05, &[0x40, 0x00]),
        rd(0x07, &[0x10, 0x00]),
        rd(0x08, &[0x01, 0x00, 0x00]),
        rd(0x06, &[0x0C, 0x80]),
        after,
    ]
}

/// A conversion that completes while the five registers are read sets the flag again. The read
/// then reads the registers again, so that all values come from one conversion.
/// @relation(SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn read_repeats_when_a_conversion_completes_during_the_transfers() {
    let part = Part::Ina237;
    let mut txs = vec![ready(part)];
    txs.extend(ina237_pass(ready(part)));
    txs.extend(ina237_pass(idle(part)));
    let mut dev = configured(part, &txs);
    let raw = dev
        .read_raw()
        .expect("the second pass succeeds")
        .expect("a new conversion is ready");
    assert_eq!(raw.shunt, 1000);
    dev.release().done();
}

/// A flag that is set after each of three passes gives `Error::UnstableRead`.
/// @relation(SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn read_gives_up_after_three_passes() {
    let part = Part::Ina237;
    let mut txs = vec![ready(part)];
    for _ in 0..3 {
        txs.extend(ina237_pass(ready(part)));
    }
    let mut dev = configured(part, &txs);
    assert_eq!(dev.read_raw(), Err(Error::UnstableRead));
    dev.release().done();
}

/// The math overflow flag of the part gives `Error::MathOverflow`, because the current and the
/// power can then be wrong.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn read_refuses_a_sample_with_the_math_overflow_flag() {
    let part = Part::Ina237;
    let mut txs = vec![ready(part)];
    txs.extend(ina237_pass(rd(0x0B, &[0x02, 0x00])));
    let mut dev = configured(part, &txs);
    assert_eq!(dev.read_raw(), Err(Error::MathOverflow));
    dev.release().done();
}

/// A raw sample outside the range of the configuration gives the quantity that is outside. The
/// configuration is 10 A and 1 mOhm on an INA237: a bus voltage of 85 V is 27200 counts, a current
/// of 10 A is 20000 counts of 0.5 mA, and the power limit is 85 V times 10 A.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn check_range_refuses_a_value_outside_the_range() {
    let c = calibration(Part::Ina237, 0.001, 10.0);
    let good = RawSample {
        shunt: 0,
        bus: 27_200,
        current: -20_000,
        power: 85 * 10 * 10_000,
        temperature: 1_000,
    };
    assert_eq!(c.check_range(&good), Ok(()));
    let cases = [
        (
            RawSample {
                bus: 27_201,
                ..good
            },
            Quantity::BusVoltage,
        ),
        (RawSample { bus: -1, ..good }, Quantity::BusVoltage),
        (
            RawSample {
                current: 20_002,
                ..good
            },
            Quantity::Current,
        ),
        (
            RawSample {
                current: i32::MIN,
                ..good
            },
            Quantity::Current,
        ),
        (RawSample { power: -1, ..good }, Quantity::Power),
        (
            RawSample {
                power: good.power + 2,
                ..good
            },
            Quantity::Power,
        ),
        (
            RawSample {
                temperature: 1_001,
                ..good
            },
            Quantity::DieTemperature,
        ),
        (
            RawSample {
                temperature: -321,
                ..good
            },
            Quantity::DieTemperature,
        ),
    ];
    for (raw, quantity) in cases {
        assert_eq!(c.check_range(&raw), Err(quantity), "{raw:?}");
    }
}

/// The INA226 has a bus range of 36 V and no temperature, so any temperature value passes.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn check_range_uses_the_bus_range_of_the_ina226() {
    let c = calibration(Part::Ina226, 0.001, 10.0);
    let raw = RawSample {
        bus: 28_800,
        temperature: 99_999,
        ..RawSample::default()
    };
    assert_eq!(c.check_range(&raw), Ok(()));
    let raw = RawSample { bus: 28_801, ..raw };
    assert_eq!(c.check_range(&raw), Err(Quantity::BusVoltage));
}

/// `read` gives `Error::OutOfRange` for a bus voltage above the input range of the part.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn read_refuses_a_sample_that_is_out_of_range() {
    let part = Part::Ina237;
    let mut dev = configured(
        part,
        &[
            ready(part),
            rd(0x04, &[0x00, 0x00]),
            rd(0x05, &[0xFF, 0xFF]),
            rd(0x07, &[0x00, 0x00]),
            rd(0x08, &[0x00, 0x00, 0x00]),
            rd(0x06, &[0x0C, 0x80]),
            idle(part),
        ],
    );
    assert_eq!(dev.read(), Err(Error::OutOfRange(Quantity::BusVoltage)));
    dev.release().done();
}

/// The conversion functions give a finite value for each raw value that is inside the range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn values_inside_the_range_convert_to_finite_numbers() {
    for part in PARTS {
        let c = calibration(part, 0.001, 10.0);
        let raw = RawSample {
            shunt: 0,
            bus: part.spec().bus_max_counts as i32,
            current: c.current_max_counts,
            power: c.power_max_counts,
            temperature: 0,
        };
        assert_eq!(c.check_range(&raw), Ok(()), "{part:?}");
        let (shunt, bus, current, power) = converted(&c, &raw);
        assert!(
            shunt.is_finite() && bus.is_finite() && current.is_finite() && power.is_finite(),
            "{part:?}"
        );
    }
}

/// The driver uses the address that the caller gives (0x41 here, for A0 on VS).
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn driver_uses_the_address_that_the_caller_gives() {
    let expected = [I2cTx::write_read(0x41, vec![0x3E], vec![0x54, 0x49])];
    let mut dev = Ina2xx::new(
        I2cMock::new(&expected),
        0x41,
        calibration(Part::Ina237, 0.001, 10.0),
    );
    assert_eq!(dev.address(), 0x41);
    assert_eq!(dev.part(), Part::Ina237);
    dev.probe().expect("the part answers at 0x41");
    dev.release().done();
}

/// The INA237 has no device ID register, so it accepts no device ID value, and the other parts
/// accept their own die ID only.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn device_id_match_is_specific_to_each_part() {
    assert!(!Part::Ina237.matches_device_id(0x2371));
    assert_eq!(Part::Ina237.device_id_register(), None);
    assert!(Part::Ina226.matches_device_id(0x2260));
    assert!(!Part::Ina226.matches_device_id(0x2280));
    assert!(Part::Ina228.matches_device_id(0x2281));
    assert!(!Part::Ina228.matches_device_id(0x2381));
    assert!(Part::Ina238.matches_device_id(0x2381));
    assert!(!Part::Ina238.matches_device_id(0x2281));
}

/// `read_identity` returns the manufacturer ID and, for a part that has the register, the device
/// ID, so that the caller can log the identity of a refused device.
/// @relation(SPH-LIB-DEV-028, scope=function, role=Verifies)
#[test]
fn read_identity_returns_both_words_where_the_part_has_them() {
    let mut dev = driver(
        Part::Ina238,
        &[rd(0x3E, &[0x54, 0x49]), rd(0x3F, &[0x23, 0x81])],
    );
    assert_eq!(
        dev.read_identity().expect("the identity reads"),
        Identity {
            manufacturer: 0x5449,
            device: Some(0x2381)
        }
    );
    dev.release().done();
    let mut dev = driver(Part::Ina237, &[rd(0x3E, &[0x54, 0x49])]);
    assert_eq!(
        dev.read_identity().expect("the identity reads").device,
        None
    );
    dev.release().done();
}

/// One pass of the five INA237 registers with the given raw bus, shunt and current counts, and an
/// idle flag after it.
fn ina237_pass_with(bus: u16, shunt: i16, current: i16) -> Vec<I2cTx> {
    vec![
        rd(0x04, &shunt.to_be_bytes()),
        rd(0x05, &bus.to_be_bytes()),
        rd(0x07, &current.to_be_bytes()),
        rd(0x08, &[0x00, 0x00, 0x00]),
        rd(0x06, &[0x0C, 0x80]),
        idle(Part::Ina237),
    ]
}

/// The highest count of the bus voltage register gives the voltage bit, and a shunt voltage or a
/// current at a limit of its signed format gives the current bit (INA237: 16 bits).
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn read_refuses_a_count_at_a_clipping_limit_and_names_the_channel() {
    let part = Part::Ina237;
    let cases: [(u16, i16, i16, u8); 6] = [
        (0x7FFF, 0, 0, 0b01),
        (0x4000, i16::MAX, 0, 0b10),
        (0x4000, i16::MIN, 0, 0b10),
        (0x4000, 0, i16::MAX, 0b10),
        (0x4000, 0, i16::MIN, 0b10),
        (0x7FFF, i16::MIN, i16::MIN, 0b11),
    ];
    for (bus, shunt, current, channels) in cases {
        let mut after = vec![ready(part)];
        after.extend(ina237_pass_with(bus, shunt, current));
        let mut dev = configured(part, &after);
        assert_eq!(
            dev.read(),
            Err(Error::Saturated { channels }),
            "bus {bus:04X} shunt {shunt} current {current}"
        );
        dev.release().done();
    }
}

/// A bus voltage of zero is a true measurement, not a saturation: the VBUS pin measures only
/// positive voltages, and 0 V is the reading of a rail that is off.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_bus_voltage_of_zero_is_a_measurement() {
    let part = Part::Ina237;
    let mut after = vec![ready(part)];
    after.extend(ina237_pass_with(0x0000, 0, 0));
    let mut dev = configured(part, &after);
    let sample = dev
        .read()
        .expect("the read succeeds")
        .expect("a new conversion is ready");
    assert_eq!(sample.voltage_volts, 0.0);
    dev.release().done();
}

/// The saturation limits of the INA228 are those of its 20-bit formats, and those of the INA226
/// are those of its 16-bit formats.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_limits_follow_the_format_of_the_part() {
    let wide = calibration(Part::Ina228, 0.001, 10.0);
    let raw = |bus, shunt, current| RawSample {
        shunt,
        bus,
        current,
        power: 0,
        temperature: 0,
    };
    assert_eq!(wide.saturated_channels(&raw(0x7_FFFF, 0, 0)), 0b01);
    assert_eq!(wide.saturated_channels(&raw(0x7FFF, 0, 0)), 0);
    assert_eq!(wide.saturated_channels(&raw(0, -524_288, 0)), 0b10);
    assert_eq!(wide.saturated_channels(&raw(0, 0, 524_287)), 0b10);
    assert_eq!(wide.saturated_channels(&raw(0, i32::from(i16::MIN), 0)), 0);
    let narrow = calibration(Part::Ina226, 0.001, 10.0);
    assert_eq!(narrow.saturated_channels(&raw(0x7FFF, 0, 0)), 0b01);
    assert_eq!(
        narrow.saturated_channels(&raw(0, 0, i32::from(i16::MAX))),
        0b10
    );
}

/// A quantity outside its range on a channel that is not saturated wins over a saturation of the
/// other channel.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_range_fault_wins_over_a_saturated_channel() {
    let part = Part::Ina237;
    // 0x7000 counts of 3.125 mV is 89.6 V, above the 85 V input range.
    let mut after = vec![ready(part)];
    after.extend(ina237_pass_with(0x7000, i16::MAX, 0));
    let mut dev = configured(part, &after);
    assert_eq!(dev.read(), Err(Error::OutOfRange(Quantity::BusVoltage)));
    dev.release().done();
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::WrongManufacturer { found: 0 },
        Error::WrongDevice { found: 0 },
        Error::ResetTimeout,
        Error::ReadBack {
            register: 0,
            wrote: 0,
            read: 1,
        },
        Error::ConfigurationLost {
            register: 0,
            expected: 0,
            found: 1,
        },
        Error::NotConfigured,
        Error::OutOfRange(Quantity::Current),
        Error::MathOverflow,
        Error::UnstableRead,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::WrongManufacturer { .. }
            | Error::WrongDevice { .. }
            | Error::ResetTimeout
            | Error::ReadBack { .. }
            | Error::ConfigurationLost { .. }
            | Error::NotConfigured
            | Error::OutOfRange(_)
            | Error::MathOverflow
            | Error::UnstableRead => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// `configure` writes only registers that each data sheet documents as R/W, with the reserved bits
/// at zero: the calibration register (bit 15), CONFIG (bits 3 to 0, and bits 14 and 5 on the
/// INA237 and INA238), ADC_CONFIG and DIAG_ALRT (bits 11 to 8).
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn configure_writes_only_the_writable_registers_with_their_reserved_bits() {
    use crate::test_bus::RecordingI2c;
    for part in PARTS {
        // (register, reserved mask) for each writable register of the part.
        let writable: Vec<(u8, u16)> = match part {
            Part::Ina226 => vec![(0x00, 0x3000), (0x05, 0x8000)],
            Part::Ina228 => vec![
                (0x00, 0x000F),
                (0x01, 0x0000),
                (0x02, 0x8000),
                (0x0B, 0x0F00),
            ],
            Part::Ina237 | Part::Ina238 => {
                vec![
                    (0x00, 0x402F),
                    (0x01, 0x0000),
                    (0x02, 0x8000),
                    (0x0B, 0x0F00),
                ]
            }
        };
        let mut txs = id_txs(part);
        txs.extend(setup_txs(part));
        let mut dev = Ina2xx::new(
            RecordingI2c::new(I2cMock::new(&txs)),
            ADDR,
            calibration(part, 0.001, 10.0),
        );
        dev.configure(&mut NoDelay).expect("the bring-up succeeds");
        let mut bus = dev.release();
        for write in &bus.writes {
            let [register, hi, lo] = write.as_slice() else {
                panic!("{part:?}: a write of {write:02X?} is not one 16-bit register");
            };
            let value = u16::from_be_bytes([*hi, *lo]);
            let Some((_, reserved)) = writable.iter().find(|(r, _)| r == register) else {
                panic!("{part:?}: write of {value:04X} to register {register:02X}, not writable");
            };
            assert_eq!(
                value & reserved,
                0,
                "{part:?}: register {register:02X} = {value:04X}"
            );
        }
        bus.inner.done();
    }
}
