// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::test_bus::{check_register_writes, Writable};
use embedded_hal::i2c::{ErrorType, Operation};
use embedded_hal_mock::eh1::i2c::{Mock as I2cMock, Transaction as I2cTx};
use std::vec::Vec;

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// The counts of `microtesla` on the X or Y axis, rounded.
fn xy_counts(microtesla: f32) -> i32 {
    (microtesla / XY_SCALE).round() as i32
}

/// A data block with the field counts, the temperature count and the sensortime.
fn block(mag: [i32; 3], temp: i32, time: u32) -> [u8; DATA_BYTES] {
    let mut data = [0u8; DATA_BYTES];
    for (i, value) in mag.iter().chain([temp].iter()).enumerate() {
        let bytes = value.to_le_bytes();
        data[3 * i..3 * i + 3].copy_from_slice(&bytes[..3]);
    }
    data[12..15].copy_from_slice(&time.to_le_bytes()[..3]);
    data
}

/// The temperature count of `celsius` with a zero compensation.
fn temp_counts(celsius: f32) -> i32 {
    ((celsius + TEMP_OFFSET) / TEMP_SCALE).round() as i32
}

/// A model of the part on the bus. It holds the registers, answers each read after two dummy
/// bytes, runs each PMU command at once, takes a forced sample with the self-test field, and
/// records each register write.
struct Part {
    address: u8,
    regs: [u8; 128],
    /// The data block of each new sample; the part takes the next one at each change to normal
    /// mode or forced conversion.
    data: [u8; DATA_BYTES],
    /// The field that the self-test adds on X and on Y, in counts.
    self_test_counts: i32,
    writes: Vec<(u8, u8)>,
    /// The PMU never reports the end of a command.
    pmu_hangs: bool,
    /// A register that ignores each write.
    stuck: Option<u8>,
    otp_status: u8,
}

impl Part {
    fn new() -> Self {
        let mut part = Self {
            address: ADDR_MIN,
            regs: [0; 128],
            data: block(
                [xy_counts(20.0), xy_counts(-10.0), 1000],
                temp_counts(25.0),
                1,
            ),
            self_test_counts: xy_counts(200.0),
            writes: Vec::new(),
            pmu_hangs: false,
            stuck: None,
            otp_status: OTP_STATUS_CMD_DONE,
        };
        part.reset();
        part
    }

    fn reset(&mut self) {
        self.regs = [0; 128];
        self.regs[usize::from(REG_CHIP_ID)] = CHIP_ID_VALUE;
        self.regs[usize::from(REG_PMU_CMD_AGGR_SET)] = 0x14;
        self.regs[usize::from(REG_PMU_CMD_AXIS_EN)] = 0x07;
    }

    fn pmu(&mut self, cmd: u8) {
        if self.pmu_hangs {
            self.regs[usize::from(REG_PMU_CMD_STATUS_0)] = PMU_STATUS_BUSY;
            return;
        }
        let normal = if cmd == PMU_NORMAL || cmd == PMU_UPD_OAE {
            self.regs[usize::from(REG_PMU_CMD_STATUS_0)] & PMU_STATUS_NORMAL
        } else {
            0
        };
        let normal = if cmd == PMU_NORMAL {
            PMU_STATUS_NORMAL
        } else {
            normal
        };
        self.regs[usize::from(REG_PMU_CMD_STATUS_0)] =
            ((cmd & PMU_STATUS_COMMAND_MASK) << PMU_STATUS_COMMAND_SHIFT) | normal;
        if cmd == PMU_NORMAL || cmd == PMU_FORCED {
            self.new_sample();
        }
    }

    /// Take a new sample: the next sensortime, and the self-test field on X or Y.
    fn new_sample(&mut self) {
        let mut raw = decode(&self.data);
        let time = sensortime(&self.data) + 1;
        let st = self.regs[usize::from(REG_TMR_SELFTEST_USER)];
        let base = decode(&block([xy_counts(20.0), xy_counts(-10.0), 1000], 0, 0));
        raw.mag = base.mag;
        if st == SELF_TEST_POSITIVE_X {
            raw.mag[0] += self.self_test_counts;
        }
        if st == SELF_TEST_POSITIVE_Y {
            raw.mag[1] += self.self_test_counts;
        }
        self.data = block(raw.mag, raw.temp, time);
    }

    fn write(&mut self, bytes: &[u8]) {
        let [register, value] = *bytes else {
            panic!("a write of {} bytes", bytes.len());
        };
        self.writes.push((register, value));
        if self.stuck == Some(register) {
            return;
        }
        if register == REG_CMD && value == CMD_SOFTRESET {
            self.reset();
            return;
        }
        self.regs[usize::from(register)] = value;
        if register == REG_PMU_CMD {
            self.pmu(value);
        }
        // Each OTP word of the model is zero, so the compensation is the scale and the fixed
        // corrections of the SensorAPI only.
        if register == REG_OTP_CMD && value & OTP_CMD_DIR_READ != 0 {
            self.regs[usize::from(REG_OTP_STATUS)] = self.otp_status;
        }
    }

    fn read(&mut self, register: u8, out: &mut [u8]) {
        let (dummy, data) = out.split_at_mut(DUMMY_BYTES);
        dummy.fill(0xA5);
        if register == REG_MAG_X_XLSB {
            data.copy_from_slice(&self.data[..data.len()]);
            return;
        }
        for (offset, byte) in data.iter_mut().enumerate() {
            *byte = self.regs[usize::from(register) + offset];
        }
    }
}

impl ErrorType for Part {
    type Error = core::convert::Infallible;
}

impl I2c for Part {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        assert_eq!(address, self.address, "the address of the part");
        let mut register = None;
        for operation in operations {
            if let Operation::Write(bytes) = operation {
                register = self.serve_write(bytes);
            }
            if let Operation::Read(out) = operation {
                self.read(register.expect("a read follows its register"), out);
            }
        }
        Ok(())
    }
}

impl Part {
    /// A write of one byte is the register of a read; a longer write is a register write.
    fn serve_write(&mut self, bytes: &[u8]) -> Option<u8> {
        if let [register] = *bytes {
            return Some(register);
        }
        self.write(bytes);
        None
    }
}

/// A delay that adds up each wait, in nanoseconds.
#[derive(Default)]
struct TotalDelay {
    ns: u64,
}

impl DelayNs for TotalDelay {
    fn delay_ns(&mut self, ns: u32) {
        self.ns += u64::from(ns);
    }
}

fn configured(part: Part) -> Bmm350<Part> {
    let mut mag = Bmm350::new(part);
    mag.configure(&mut TotalDelay::default())
        .expect("the model configures");
    mag
}

/// A register read drops the two leading dummy bytes the BMM350 returns.
/// @relation(SPH-LIB-DEV-012, scope=function, role=Verifies)
#[test]
fn read_drops_two_dummy_bytes() {
    let expected = [I2cTx::write_read(
        ADDR_MIN,
        vec![REG_CHIP_ID],
        vec![0xAA, 0xBB, CHIP_ID_VALUE],
    )];
    let mut mag = Bmm350::new(I2cMock::new(&expected));
    assert_eq!(mag.read_reg(REG_CHIP_ID).unwrap(), CHIP_ID_VALUE);
    mag.release().done();
}

/// `probe` finds the part at the second address and keeps that address.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn probe_finds_the_address_of_the_part() {
    let expected = [
        I2cTx::write_read(ADDR_MIN, vec![REG_CHIP_ID], vec![0, 0, 0x00]),
        I2cTx::write_read(ADDR_MIN + 1, vec![REG_CHIP_ID], vec![0, 0, CHIP_ID_VALUE]),
    ];
    let mut mag = Bmm350::new(I2cMock::new(&expected));
    assert_eq!(mag.probe(), Ok(CHIP_ID_VALUE));
    assert_eq!(mag.address(), ADDR_MIN + 1);
    mag.release().done();
}

/// `configure` refuses a part with another CHIP_ID before its first write.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_another_part_before_a_write() {
    let mut part = Part::new();
    part.regs[usize::from(REG_CHIP_ID)] = 0x32;
    let mut mag = Bmm350::new(part);
    assert_eq!(
        mag.configure(&mut TotalDelay::default()),
        Err(Error::Identity(0x32))
    );
    assert!(mag.release().writes.is_empty());
}

/// A register that does not take its write fails the read-back.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_take_its_write_fails_the_read_back() {
    let mut part = Part::new();
    part.stuck = Some(REG_PMU_CMD_AGGR_SET);
    let mut mag = Bmm350::new(part);
    assert_eq!(
        mag.configure(&mut TotalDelay::default()),
        Err(Error::ReadBack {
            register: REG_PMU_CMD_AGGR_SET,
            expected: AGGR_100HZ_AVG4,
            actual: 0x14,
        })
    );
}

/// A PMU command that never ends is an error, not a configuration that goes on.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_pmu_command_that_does_not_end_is_an_error() {
    let mut part = Part::new();
    part.pmu_hangs = true;
    let mut mag = Bmm350::new(part);
    assert_eq!(
        mag.configure(&mut TotalDelay::default()),
        Err(Error::PmuTimeout(PMU_BR))
    );
}

/// An OTP read that reports an error, or that does not end, is an error.
/// @relation(SPH-LIB-DEV-012, scope=function, role=Verifies)
#[test]
fn an_otp_read_that_fails_is_an_error() {
    for status in [0x20, 0x00] {
        let mut part = Part::new();
        part.otp_status = status;
        let mut mag = Bmm350::new(part);
        assert_eq!(
            mag.configure(&mut TotalDelay::default()),
            Err(Error::Otp(status))
        );
    }
}

/// `health` is an error before `configure`, passes after it, and reports a part that a reset put
/// back into its reset configuration. It writes nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reports_a_reset_part_with_no_write() {
    let mut mag = Bmm350::new(Part::new());
    assert_eq!(mag.health(), Err(Error::NotConfigured));
    let mut mag = configured(Part::new());
    assert_eq!(mag.health(), Ok(()));
    let writes = mag.i2c.writes.len();
    mag.i2c.reset();
    assert_eq!(
        mag.health(),
        Err(Error::ConfigurationLost {
            register: REG_PMU_CMD_AGGR_SET,
            expected: AGGR_100HZ_AVG4,
            actual: 0x14,
        })
    );
    mag.i2c.regs[usize::from(REG_PMU_CMD_AGGR_SET)] = AGGR_100HZ_AVG4;
    assert_eq!(
        mag.health(),
        Err(Error::ConfigurationLost {
            register: REG_PMU_CMD_STATUS_0,
            expected: PMU_STATUS_NORMAL,
            actual: 0,
        })
    );
    assert_eq!(mag.release().writes.len(), writes, "health writes nothing");
}

/// A read gives a sample once, and `None` until the part makes the next one.
/// @relation(SPH-LIB-DEV-034, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn a_read_gives_each_sample_once() {
    let mut mag = configured(Part::new());
    assert_eq!(mag.read(), Ok(None), "configure took the newest sample");
    mag.i2c.new_sample();
    let sample = mag.read().expect("a read").expect("a new sample");
    assert!(close(sample.magnetic_field_microtesla[0], 20.0, 0.01));
    // An OTP of zero still gives the Y sensitivity correction of 1 %.
    assert!(close(
        sample.magnetic_field_microtesla[1],
        -10.0 * (1.0 + SENS_CORR_Y),
        0.01
    ));
    assert_eq!(mag.read(), Ok(None));
}

/// A read before `configure` is an error.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_before_configure_is_an_error() {
    let mut mag = Bmm350::new(Part::new());
    assert_eq!(mag.read(), Err(Error::NotConfigured));
}

/// With zero coefficients the compensation is the scale only: counts map to µT by the XY and Z
/// scale factors, on the axes X, Y and Z of the part, with their sign. The driver adds no offset of
/// its own: the only correction is the factory trim of the OTP.
/// @relation(SPH-LIB-DEV-012, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-058, scope=function, role=Verifies)
#[test]
fn compensate_identity_is_scale_only() {
    let raw = RawField {
        mag: [5000, -3000, 4000],
        temp: 0,
    };
    let s = compensate(&raw, &MagComp::default()).field;
    assert!(close(
        s.magnetic_field_microtesla[0],
        5000.0 * XY_SCALE,
        1e-3
    ));
    assert!(close(
        s.magnetic_field_microtesla[1],
        -3000.0 * XY_SCALE,
        1e-3
    ));
    assert!(close(
        s.magnetic_field_microtesla[2],
        4000.0 * Z_SCALE,
        1e-3
    ));
    assert!(close(s.magnetic_field_microtesla[0], 35.35, 0.5));
}

/// Non-zero sensitivity and offset apply as `(1 + sensit) * scaled + offset` on the X axis.
/// @relation(SPH-LIB-DEV-012, scope=function, role=Verifies)
#[test]
fn compensate_applies_sensitivity_and_offset() {
    let c = MagComp {
        sensit: [0.5, 0.0, 0.0],
        offset: [3.0, 0.0, 0.0],
        ..MagComp::default()
    };
    let raw = RawField {
        mag: [5000, 0, 0],
        temp: 1234,
    };
    let s = compensate(&raw, &c).field;
    let scaled = 5000.0 * XY_SCALE;
    assert!(close(
        s.magnetic_field_microtesla[0],
        1.5 * scaled + 3.0,
        1e-3
    ));
}

/// The temperature is the scaled count minus 25.49, as in the Bosch SensorAPI v1.10.0, also for a
/// count of zero and a negative count.
/// @relation(SPH-LIB-DEV-012, scope=function, role=Verifies)
#[test]
fn the_temperature_offset_applies_to_each_count() {
    let at = |temp| {
        compensate(&RawField { mag: [0; 3], temp }, &MagComp::default()).die_temperature_celsius
    };
    assert!(close(at(0), -25.49, 1e-4));
    assert!(close(at(temp_counts(25.0)), 25.0, 0.01));
    assert!(close(at(-1000), -1000.0 * TEMP_SCALE - 25.49, 1e-4));
}

/// The OTP words give the coefficients by the bit layout of the Bosch SensorAPI.
/// @relation(SPH-LIB-DEV-012, scope=function, role=Verifies)
#[test]
fn the_otp_words_give_the_coefficients() {
    let mut otp = [0u16; 32];
    otp[0x0E] = 0x1FFF; // offset X = -1 (0xFFF), offset Y high nibble 1
    otp[0x0F] = 0x0302; // offset Y low byte 2, offset Z high nibble 3
    otp[0x10] = 0x8004; // offset Z low byte 4, sensit X = -128
    otp[0x0D] = 0x020A; // offset temp 10 / 5, sensit temp 2 / 512
    otp[0x18] = 0x0200; // t0 = 1 + 23
    let c = coefficients(&otp);
    assert_eq!(c.offset, [-1.0, 258.0, 772.0]);
    assert_eq!(c.offset_temp, 2.0);
    assert_eq!(c.sensit_temp, 2.0 / 512.0);
    assert_eq!(c.sensit[0], -0.5);
    assert_eq!(c.sensit[1], SENS_CORR_Y);
    assert_eq!(c.tcs[2], -TCS_CORR_Z);
    assert_eq!(c.t0, 24.0);
}

/// decode() sign-extends each 24-bit little-endian channel.
/// @relation(SPH-LIB-DEV-012, scope=function, role=Verifies)
#[test]
fn decode_sign_extends() {
    let data = block([1, -1, 0], -5, 7);
    let r = decode(&data);
    assert_eq!(r.mag, [1, -1, 0]);
    assert_eq!(r.temp, -5);
    assert_eq!(sensortime(&data), 7);
}

/// A register that is not a 21-bit value is out of range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_value_outside_the_21_bit_format_is_out_of_range() {
    let comp = MagComp::default();
    let data = block([COUNT_MAX + 1, 0, 0], temp_counts(25.0), 1);
    assert_eq!(check_sample::<()>(&data, &comp), Err(Error::OutOfRange));
    let data = block([0, 0, 0], COUNT_MIN - 1, 1);
    assert_eq!(check_sample::<()>(&data, &comp), Err(Error::OutOfRange));
}

/// A compensated field above 2000 µT, or a temperature outside -40 °C to 85 °C, is out of range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_value_outside_the_range_of_the_part_is_out_of_range() {
    let comp = MagComp::default();
    let data = block([xy_counts(2001.0), 0, 0], temp_counts(25.0), 1);
    assert_eq!(check_sample::<()>(&data, &comp), Err(Error::OutOfRange));
    let data = block([xy_counts(1999.0), 0, 0], temp_counts(25.0), 1);
    assert!(check_sample::<()>(&data, &comp).is_ok());
    for celsius in [-41.0, 86.0] {
        let data = block([0; 3], temp_counts(celsius), 1);
        assert_eq!(check_sample::<()>(&data, &comp), Err(Error::OutOfRange));
    }
}

/// A count at a limit of the 21-bit format is refused with the mask of each such channel, and a
/// format fault wins over a saturation.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_saturated_channel_is_refused_with_its_channel() {
    let comp = MagComp::default();
    for channel in 0..4 {
        for limit in [COUNT_MIN, COUNT_MAX] {
            let mut counts = [0, 0, 0, temp_counts(25.0)];
            counts[channel] = limit;
            let [x, y, z, t] = counts;
            assert_eq!(
                check_sample::<()>(&block([x, y, z], t, 1), &comp),
                Err(Error::Saturated {
                    channels: 1 << channel
                })
            );
        }
    }
    let data = block([COUNT_MAX, 0, COUNT_MIN], temp_counts(25.0), 1);
    assert_eq!(
        check_sample::<()>(&data, &comp),
        Err(Error::Saturated { channels: 0b0101 })
    );
    let data = block([COUNT_MAX, COUNT_MAX + 1, 0], temp_counts(25.0), 1);
    assert_eq!(check_sample::<()>(&data, &comp), Err(Error::OutOfRange));
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<()> = Error::Saturated { channels: 1 };
    let others: [Error<()>; 9] = [
        Error::Bus(()),
        Error::Identity(0),
        Error::Otp(0),
        Error::PmuTimeout(0),
        Error::ReadBack {
            register: 0,
            expected: 0,
            actual: 0,
        },
        Error::ConfigurationLost {
            register: 0,
            expected: 0,
            actual: 0,
        },
        Error::NotConfigured,
        Error::OutOfRange,
        Error::SelfTestFailed,
    ];
    for other in others {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::Identity(_)
            | Error::Otp(_)
            | Error::PmuTimeout(_)
            | Error::ReadBack { .. }
            | Error::ConfigurationLost { .. }
            | Error::NotConfigured
            | Error::OutOfRange
            | Error::SelfTestFailed => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// The registers that the data sheet documents as writable, with the reserved bits that the
/// driver writes (section 8).
const WRITABLE: [Writable; 7] = [
    Writable::fixed(REG_PMU_CMD_AGGR_SET, 0xC0, 0x00),
    Writable::fixed(REG_PMU_CMD_AXIS_EN, 0xF8, 0x00),
    Writable::fixed(REG_PMU_CMD, 0xF0, 0x00),
    Writable::fixed(REG_INT_CTRL, 0x70, 0x00),
    Writable::free(REG_OTP_CMD),
    // st_n (bit 1) and st_p (bit 2) must never be set together.
    Writable::fixed(REG_TMR_SELFTEST_USER, 0xE2, 0x00),
    Writable::free(REG_CMD),
];

/// Each write of `configure` and of `self_test`, with and without the data-ready pin, is to a
/// writable register with its reserved bits at 0.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_reserved_bits_clear() {
    for with_pin in [false, true] {
        let part = Part::new();
        let mut mag = if with_pin {
            Bmm350::with_data_ready(part)
        } else {
            Bmm350::new(part)
        };
        let mut delay = TotalDelay::default();
        mag.configure(&mut delay).expect("the model configures");
        mag.self_test(&mut delay).expect("the self-test passes");
        let writes = mag.release().writes;
        check_register_writes(&writes, &WRITABLE);
        let otp_off = writes
            .iter()
            .position(|w| *w == (REG_OTP_CMD, OTP_CMD_PWR_OFF))
            .expect("the OTP goes off");
        let axes = writes
            .iter()
            .position(|w| *w == (REG_PMU_CMD_AXIS_EN, AXIS_EN_XYZ))
            .expect("the axes are written");
        let normal = writes
            .iter()
            .position(|w| *w == (REG_PMU_CMD, PMU_NORMAL))
            .expect("normal mode");
        assert!(
            otp_off < axes && axes < normal,
            "the axes change in suspend mode"
        );
    }
}

/// With the data-ready pin, INT_CTRL puts data-ready on the pin, push-pull, active high and
/// pulsed. Without it, INT_CTRL keeps its reset value.
/// @relation(SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn data_ready_is_a_push_pull_active_high_pulse() {
    let mag = configured(Part::new());
    assert!(mag.release().writes.contains(&(REG_INT_CTRL, 0x00)));
    let mut mag = Bmm350::with_data_ready(Part::new());
    mag.configure(&mut TotalDelay::default())
        .expect("the model configures");
    let int_ctrl = mag.i2c.regs[usize::from(REG_INT_CTRL)];
    assert_eq!(int_ctrl, 0x8E);
    assert_eq!(int_ctrl & 0x01, 0, "pulsed");
    assert_eq!(mag.health(), Ok(()));
}

/// The self-test passes with a change of 130 µT or more on X and on Y, fails below it, and leaves
/// the part in normal mode with the configuration of `configure`, also after a failure.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn the_self_test_checks_x_and_y_and_restores_the_configuration() {
    let mut mag = configured(Part::new());
    assert_eq!(mag.self_test(&mut TotalDelay::default()), Ok(()));
    assert_eq!(mag.health(), Ok(()));
    assert_eq!(mag.i2c.regs[usize::from(REG_TMR_SELFTEST_USER)], 0);

    let mut part = Part::new();
    part.self_test_counts = xy_counts(120.0);
    let mut mag = configured(part);
    assert_eq!(
        mag.self_test(&mut TotalDelay::default()),
        Err(Error::SelfTestFailed)
    );
    assert_eq!(mag.health(), Ok(()));
    assert_eq!(
        mag.read(),
        Ok(None),
        "the self-test sample is not a new sample"
    );
}

/// The self-test is an error before `configure`.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn the_self_test_needs_a_configured_part() {
    let mut mag = Bmm350::new(Part::new());
    assert_eq!(
        mag.self_test(&mut TotalDelay::default()),
        Err(Error::NotConfigured)
    );
}

/// The judgement of the self-test uses the change of X in the X sample and of Y in the Y sample.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn the_self_test_limit_is_130_microtesla() {
    let off = RawField {
        mag: [100, -100, 0],
        temp: 0,
    };
    let on = |dx: f32, dy: f32| {
        (
            RawField {
                mag: [100 + xy_counts(dx), -100, 0],
                temp: 0,
            },
            RawField {
                mag: [100, -100 + xy_counts(dy), 0],
                temp: 0,
            },
        )
    };
    let (x, y) = on(131.0, 131.0);
    assert!(self_test_passes(&off, &x, &y));
    let (x, y) = on(129.0, 131.0);
    assert!(!self_test_passes(&off, &x, &y));
    let (x, y) = on(131.0, 129.0);
    assert!(!self_test_passes(&off, &x, &y));
}

/// The waits of `configure` and `self_test` stay inside the worst case of the module
/// documentation.
/// @relation(SPH-LIB-DEV-014, SPH-LIB-DEV-037, scope=function, role=Verifies)
#[test]
fn the_waits_are_inside_the_documented_worst_case() {
    let mut mag = Bmm350::new(Part::new());
    let mut delay = TotalDelay::default();
    mag.configure(&mut delay).expect("the model configures");
    assert!(delay.ns <= 220_000_000, "configure waited {} ns", delay.ns);
    let mut delay = TotalDelay::default();
    mag.self_test(&mut delay).expect("the self-test passes");
    assert!(delay.ns <= 117_000_000, "self_test waited {} ns", delay.ns);
}
