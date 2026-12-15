// @relation(SPH-LIB-DEV-047, scope=file, role=Verifies)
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

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

// The trim registers 0x5D to 0x71 of the reference vector: x1 = 3, y1 = -2, z4 = -20, x2 = 26,
// y2 = 25, z2 = 763, z1 = 24747, xyz1 = 6570, z3 = 100, xy2 = -3, xy1 = 29. The values are in the
// range of a real part. The reserved bytes are zero.
const TRIM: [u8; TRIM_LEN] = [
    0x03, 0xFE, 0x00, 0x00, 0x00, 0xEC, 0xFF, 0x1A, 0x19, 0x00, 0x00, 0xFB, 0x02, 0xAB, 0x60, 0xAA,
    0x19, 0x64, 0x00, 0xFD, 0x1D,
];

// The data registers 0x42 to 0x4A of the reference vector: X = 200, Y = -150, Z = -400,
// RHALL = 6400, data ready set, status clear.
const DATA: [u8; DATA_LEN] = [0x40, 0x06, 0x50, 0xFB, 0xE0, 0xFC, 0x01, 0x64, 0x00];

// The output of the floating-point compensation of the Bosch BMM150 SensorAPI v2.0.0 (commit
// 0dce061 of github.com/boschsensortec/BMM150_SensorAPI, `compensate_x`, `compensate_y` and
// `compensate_z` in bmm150.c, built with BMM150_USE_FLOATING_POINT) for TRIM and DATA, in
// microteslas. The fixed-point build of the same code gives 74, -55 and -139.
const REFERENCE_MICROTESLA: [f32; 3] = [74.374_275, -55.361_855, -139.013_4];

fn write(reg: u8, val: u8) -> I2cTx {
    I2cTx::write(ADDRESS, vec![reg, val])
}

fn read(reg: u8, val: &[u8]) -> I2cTx {
    I2cTx::write_read(ADDRESS, vec![reg], val.to_vec())
}

fn wake() -> Vec<I2cTx> {
    vec![write(0x4B, 0x00), write(0x4B, 0x01)]
}

fn trim_twice(first: [u8; TRIM_LEN], second: [u8; TRIM_LEN]) -> Vec<I2cTx> {
    vec![read(0x5D, &first), read(0x5D, &second)]
}

fn configuration_writes() -> Vec<I2cTx> {
    vec![write(0x51, 0x17), write(0x52, 0x52), write(0x4C, 0x28)]
}

fn configuration_reads(power_and_mode: [u8; 2], repetitions: [u8; 2]) -> Vec<I2cTx> {
    vec![read(0x4B, &power_and_mode), read(0x51, &repetitions)]
}

fn configure_ok() -> Vec<I2cTx> {
    let mut tx = wake();
    tx.push(read(0x40, &[0x32]));
    tx.extend(trim_twice(TRIM, TRIM));
    tx.extend(configuration_writes());
    tx.extend(configuration_reads([0x01, 0x28], [0x17, 0x52]));
    tx
}

fn configured(extra: &[I2cTx]) -> Bmm150<I2cMock> {
    let mut tx = configure_ok();
    tx.extend_from_slice(extra);
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    dev.configure(&mut RecordingDelay::default())
        .expect("the part configures");
    dev
}

fn trim() -> Trim {
    Trim::from_registers(&TRIM).expect("the reference trim is valid")
}

/// `probe` reads the chip identity register and gives its raw value.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn probe_gives_the_raw_chip_identity() {
    let mut dev = Bmm150::new(I2cMock::new(&[read(0x40, &[0x32])]), ADDRESS);
    assert_eq!(dev.probe().expect("bus ok"), CHIP_ID_VALUE);
    dev.release().done();
}

/// In suspend mode the part reads 0x00 in the identity register, and `probe` gives that value.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn probe_gives_zero_for_a_part_in_suspend_mode() {
    let mut dev = Bmm150::new(I2cMock::new(&[read(0x40, &[0x00])]), ADDRESS);
    assert_eq!(dev.probe().expect("bus ok"), 0x00);
    dev.release().done();
}

/// `configure` puts the part in suspend mode, then in sleep mode, and reads the identity only
/// after the start-up time. Each wait comes from the caller.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn configure_wakes_the_part_before_it_reads_the_identity() {
    let mut dev = Bmm150::new(I2cMock::new(&configure_ok()), ADDRESS);
    let mut delay = RecordingDelay::default();
    dev.configure(&mut delay).expect("the part configures");
    assert_eq!(delay.waits_ns, vec![1_000_000, 3_000_000]);
    dev.release().done();
}

/// `configure` refuses a part that does not read 0x32, and writes no configuration to it.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_wrong_identity() {
    let mut tx = wake();
    tx.push(read(0x40, &[0x00]));
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("wrong part"),
        Error::WrongIdentity
    );
    dev.release().done();
}

/// `configure` refuses a trim whose two reads differ, because the trim has no checksum.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn configure_refuses_two_trim_reads_that_differ() {
    let mut other = TRIM;
    other[0] ^= 0x01;
    let mut tx = wake();
    tx.push(read(0x40, &[0x32]));
    tx.extend(trim_twice(TRIM, other));
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("trim differs"),
        Error::TrimMismatch
    );
    dev.release().done();
}

/// `configure` refuses a trim with a zero divisor of the compensation.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_trim_with_a_zero_divisor() {
    let mut zero_xyz1 = TRIM;
    zero_xyz1[15] = 0x00;
    zero_xyz1[16] = 0x00;
    let mut tx = wake();
    tx.push(read(0x40, &[0x32]));
    tx.extend(trim_twice(zero_xyz1, zero_xyz1));
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("invalid trim"),
        Error::InvalidTrim
    );
    dev.release().done();
}

/// `configure` refuses a configuration register that does not read back.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_register_that_does_not_read_back() {
    let mut tx = wake();
    tx.push(read(0x40, &[0x32]));
    tx.extend(trim_twice(TRIM, TRIM));
    tx.extend(configuration_writes());
    // OP_MODE still holds the sleep mode of its reset value.
    tx.extend(configuration_reads([0x01, 0x06], [0x17, 0x52]));
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("no read-back"),
        Error::ReadBackMismatch
    );
    dev.release().done();
}

/// A bus error in the wake-up write reaches the caller, and no other access follows.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn configure_returns_the_bus_error_of_the_wake_up() {
    let mut dev = Bmm150::new(
        I2cMock::new(&[write(0x4B, 0x00).with_error(ErrorKind::Other)]),
        ADDRESS,
    );
    assert_eq!(
        dev.configure(&mut RecordingDelay::default())
            .expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// The trim registers give the values of the layout that the Bosch SensorAPI reads.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn trim_gives_the_values_of_the_bosch_layout() {
    let t = trim();
    assert_eq!((t.x1, t.y1, t.x2, t.y2), (3, -2, 26, 25));
    assert_eq!((t.z1, t.z2, t.z3, t.z4), (24747, 763, 100, -20));
    assert_eq!((t.xy1, t.xy2, t.xyz1), (29, -3, 6570));
}

/// Bit 7 of register 0x6D is not part of xyz1.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn trim_ignores_bit_7_of_the_xyz1_msb() {
    let mut bytes = TRIM;
    bytes[16] |= 0x80;
    assert_eq!(Trim::from_registers(&bytes).expect("valid").xyz1, 6570);
}

/// A trim with xyz1, z1 or z2 at zero is not valid.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn trim_refuses_each_zero_divisor() {
    for (lsb, msb) in [(15, 16), (13, 14), (11, 12)] {
        let mut bytes = TRIM;
        bytes[lsb] = 0x00;
        bytes[msb] = 0x00;
        assert_eq!(Trim::from_registers(&bytes), None);
    }
}

/// The data registers unpack into 13-bit X and Y, 15-bit Z and 14-bit RHALL, with their sign.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn unpack_extends_the_sign_of_each_axis() {
    let raw = unpack(&DATA);
    assert_eq!((raw.x, raw.y, raw.z, raw.rhall), (200, -150, -400, 6400));
    let ends = unpack(&[0xF8, 0x7F, 0x00, 0x80, 0xFE, 0x7F, 0xFC, 0xFF, 0x00]);
    assert_eq!(
        (ends.x, ends.y, ends.z, ends.rhall),
        (4095, -4096, 16383, 16383)
    );
}

/// The compensation gives the output of the Bosch reference code for the reference vector.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn decode_matches_the_bosch_reference_vector() {
    let sample = decode(&DATA, &trim()).expect("valid sample");
    for (got, want) in sample
        .magnetic_field_microtesla
        .iter()
        .zip(REFERENCE_MICROTESLA)
    {
        assert!(close(*got, want, 1.0e-3), "got {got}, want {want}");
    }
}

/// The overflow code of each axis gives an error and never a value.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn decode_refuses_the_overflow_code_of_each_axis() {
    // -4096 on X, -4096 on Y and -16384 on Z.
    for (offset, bytes) in [(0, [0x00, 0x80]), (2, [0x00, 0x80]), (4, [0x00, 0x80])] {
        let mut data = DATA;
        data[offset..offset + 2].copy_from_slice(&bytes);
        assert_eq!(decode(&data, &trim()), Err(DecodeError::Overflow));
    }
}

/// The overflow flag of the status register gives an error and never a value.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn decode_refuses_the_overflow_flag() {
    let mut data = DATA;
    data[8] = STATUS_OVERFLOW;
    assert_eq!(decode(&data, &trim()), Err(DecodeError::Overflow));
}

/// A hall resistance of zero gives an error, because the compensation divides by it.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn decode_refuses_a_zero_hall_resistance() {
    let mut data = DATA;
    data[6] = DATA_READY;
    data[7] = 0x00;
    assert_eq!(decode(&data, &trim()), Err(DecodeError::HallResistanceZero));
}

/// A compensated field outside the range of the part gives an error. For X = 4095 the Bosch
/// reference code gives 1493.6 microteslas, above the range of 1300 microteslas.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn decode_refuses_a_field_outside_the_range_of_the_part() {
    let mut data = DATA;
    data[0] = 0xF8;
    data[1] = 0x7F;
    assert_eq!(decode(&data, &trim()), Err(DecodeError::OutOfRange));
}

/// The range check accepts the ends of the range, and refuses a larger or a non-finite value.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn check_field_refuses_values_outside_the_range_or_not_finite() {
    assert_eq!(check_field([1300.0, -1300.0, 2500.0]), Ok(()));
    assert_eq!(
        check_field([1300.5, 0.0, 0.0]),
        Err(DecodeError::OutOfRange)
    );
    assert_eq!(
        check_field([0.0, 0.0, -2500.5]),
        Err(DecodeError::OutOfRange)
    );
    assert_eq!(
        check_field([f32::NAN, 0.0, 0.0]),
        Err(DecodeError::NotFinite)
    );
    assert_eq!(
        check_field([0.0, f32::INFINITY, 0.0]),
        Err(DecodeError::NotFinite)
    );
}

/// `read` takes the data and the status in one burst, and gives the compensated sample.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn read_gives_the_compensated_sample_from_one_burst() {
    let mut dev = configured(&[read(0x42, &DATA)]);
    let sample = dev.read().expect("bus ok").expect("new sample");
    assert!(close(
        sample.magnetic_field_microtesla[0],
        REFERENCE_MICROTESLA[0],
        1.0e-3
    ));
    dev.release().done();
}

/// `read` gives `None` when the data ready bit is clear.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn read_gives_none_when_no_sample_is_ready() {
    let mut data = DATA;
    data[6] &= !DATA_READY;
    let mut dev = configured(&[read(0x42, &data)]);
    assert_eq!(dev.read().expect("bus ok"), None);
    dev.release().done();
}

/// `read` gives an overflow error for an overflowed sample.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn read_returns_overflow_for_an_overflowed_sample() {
    let mut data = DATA;
    data[8] = STATUS_OVERFLOW;
    let mut dev = configured(&[read(0x42, &data)]);
    assert_eq!(dev.read().expect_err("overflow"), Error::Overflow);
    dev.release().done();
}

/// A bus error in the data read is an error and never a zero sample.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn read_returns_the_bus_error() {
    let mut dev = configured(&[read(0x42, &DATA).with_error(ErrorKind::Other)]);
    assert_eq!(
        dev.read().expect_err("bus fails"),
        Error::Bus(ErrorKind::Other)
    );
    dev.release().done();
}

/// `read` before `configure` gives an error and reads nothing, because it has no trim.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn read_refuses_before_configure() {
    let mut dev = Bmm150::new(I2cMock::new(&[]), ADDRESS);
    assert_eq!(dev.read().expect_err("no trim"), Error::NotConfigured);
    dev.release().done();
}

/// `health` before `configure` gives an error and reads nothing.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn health_refuses_before_configure() {
    let mut dev = Bmm150::new(I2cMock::new(&[]), ADDRESS);
    assert_eq!(
        dev.health().expect_err("not configured"),
        Error::NotConfigured
    );
    dev.release().done();
}

/// `health` reads the configuration registers only, and passes when they are unchanged.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn health_passes_when_the_configuration_is_unchanged() {
    let mut dev = configured(&configuration_reads([0x01, 0x28], [0x17, 0x52]));
    dev.health().expect("healthy");
    dev.release().done();
}

/// `health` finds a part that went back to suspend mode, for example after a brown-out.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_in_suspend_mode() {
    let mut dev = configured(&configuration_reads([0x00, 0x00], [0x00, 0x00]));
    assert_eq!(dev.health().expect_err("lost"), Error::ConfigurationLost);
    dev.release().done();
}

/// `health` finds a repetition register that changed.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn health_finds_a_changed_repetition_register() {
    let mut dev = configured(&configuration_reads([0x01, 0x28], [0x17, 0x00]));
    assert_eq!(dev.health().expect_err("lost"), Error::ConfigurationLost);
    dev.release().done();
}

fn self_test_start() -> Vec<I2cTx> {
    let mut tx = wake();
    tx.push(read(0x40, &[0x32]));
    tx.push(write(0x4C, 0x07));
    tx
}

/// The self-test wakes the part, checks its identity, sets the self-test bit in sleep mode, and
/// passes when the part clears the bit and sets the result bit of each axis.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn self_test_passes_when_each_axis_reports_success() {
    let mut tx = self_test_start();
    tx.push(read(0x4C, &[0x06]));
    tx.push(read(0x42, &[0x01, 0x00, 0x01, 0x00, 0x01]));
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    let mut delay = RecordingDelay::default();
    dev.self_test(&mut delay).expect("self-test passes");
    assert_eq!(delay.waits_ns, vec![1_000_000, 3_000_000, 2_000_000]);
    dev.release().done();
}

/// The self-test fails when the result bit of one axis is clear.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn self_test_fails_when_one_axis_reports_failure() {
    for failed in [0, 2, 4] {
        let mut results = [0x01, 0x00, 0x01, 0x00, 0x01];
        results[failed] = 0x00;
        let mut tx = self_test_start();
        tx.push(read(0x4C, &[0x06]));
        tx.push(read(0x42, &results));
        let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
        assert_eq!(
            dev.self_test(&mut RecordingDelay::default())
                .expect_err("axis fails"),
            Error::SelfTestFailed
        );
        dev.release().done();
    }
}

/// The self-test reads the mode register again while the self-test bit stays set.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn self_test_waits_until_the_part_clears_the_self_test_bit() {
    let mut tx = self_test_start();
    tx.extend([
        read(0x4C, &[0x07]),
        read(0x4C, &[0x07]),
        read(0x4C, &[0x06]),
    ]);
    tx.push(read(0x42, &[0x01, 0x00, 0x01, 0x00, 0x01]));
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    let mut delay = RecordingDelay::default();
    dev.self_test(&mut delay).expect("self-test passes");
    assert_eq!(
        delay.waits_ns,
        vec![1_000_000, 3_000_000, 2_000_000, 1_000_000, 1_000_000]
    );
    dev.release().done();
}

/// A self-test bit that never clears gives an error after 10 reads, and the test does not loop.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn self_test_gives_not_ready_when_the_bit_never_clears() {
    let mut tx = self_test_start();
    tx.extend((0..10).map(|_| read(0x4C, &[0x07])));
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("never clears"),
        Error::NotReady
    );
    dev.release().done();
}

/// The self-test refuses another part, and does not start the test in it.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn self_test_refuses_a_wrong_identity() {
    let mut tx = wake();
    tx.push(read(0x40, &[0x00]));
    let mut dev = Bmm150::new(I2cMock::new(&tx), ADDRESS);
    assert_eq!(
        dev.self_test(&mut RecordingDelay::default())
            .expect_err("wrong part"),
        Error::WrongIdentity
    );
    dev.release().done();
}

/// The self-test resets the registers of the part, so the driver needs `configure` again.
/// @relation(SPH-LIB-DEV-047, scope=function, role=Verifies)
#[test]
fn self_test_leaves_the_driver_not_configured() {
    let mut tx = self_test_start();
    tx.push(read(0x4C, &[0x06]));
    tx.push(read(0x42, &[0x01, 0x00, 0x01, 0x00, 0x01]));
    let mut dev = configured(&tx);
    dev.self_test(&mut RecordingDelay::default())
        .expect("self-test passes");
    assert_eq!(dev.read().expect_err("no trim"), Error::NotConfigured);
    dev.release().done();
}
