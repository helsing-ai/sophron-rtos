// @relation(SPH-LIB-DEV-049, SPH-LIB-DEV-064, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-060, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};

/// A model of the part: a register file with the auto-increment of IF_INC, a software reset that
/// clears itself after `reset_reads` reads of CTRL3_C, the output registers from `accel`, `gyro`
/// and `temperature`, and the self-test, which adds `self_test_accel` and `self_test_gyro` to the
/// outputs while CTRL5_C enables it.
struct Part {
    registers: [u8; 128],
    pointer: u8,
    writes: Vec<(u8, u8)>,
    reset_reads: u32,
    status: u8,
    accel: [i16; 3],
    gyro: [i16; 3],
    temperature: i16,
    self_test_accel: [i16; 3],
    self_test_gyro: [i16; 3],
    stuck: Option<(u8, u8)>,
    failing: bool,
    reads: usize,
}

impl Part {
    fn new() -> Part {
        let mut part = Part {
            registers: [0; 128],
            pointer: 0,
            writes: Vec::new(),
            reset_reads: 1,
            status: STATUS_XLDA | STATUS_GDA,
            accel: [0, 0, 2049],
            gyro: [0; 3],
            temperature: 0,
            self_test_accel: [0; 3],
            self_test_gyro: [0; 3],
            stuck: None,
            failing: false,
            reads: 0,
        };
        part.power_on();
        part
    }

    /// The reset values of DS13012 table 19 that the driver depends on.
    fn power_on(&mut self) {
        self.registers = [0; 128];
        self.registers[usize::from(REG_WHO_AM_I)] = WHO_AM_I_VALUE;
        self.registers[usize::from(REG_CTRL3_C)] = CTRL3_C_IF_INC;
        self.registers[usize::from(REG_CTRL9_XL)] = CTRL9_XL_RESET;
    }

    fn output(&self, register: u8) -> u8 {
        let ctrl5 = self.registers[usize::from(REG_CTRL5_C)];
        let mut accel = self.accel;
        let mut gyro = self.gyro;
        if ctrl5 & CTRL5_C_ST_XL_POSITIVE != 0 {
            for (value, offset) in accel.iter_mut().zip(self.self_test_accel) {
                *value = value.saturating_add(offset);
            }
        }
        if ctrl5 & CTRL5_C_ST_G_POSITIVE != 0 {
            for (value, offset) in gyro.iter_mut().zip(self.self_test_gyro) {
                *value = value.saturating_add(offset);
            }
        }
        let words = [
            self.temperature,
            gyro[0],
            gyro[1],
            gyro[2],
            accel[0],
            accel[1],
            accel[2],
        ];
        let offset = usize::from(register - REG_OUT_TEMP_L);
        words[offset / 2].to_le_bytes()[offset % 2]
    }

    fn read(&mut self, register: u8) -> u8 {
        if register == REG_STATUS {
            return self.status;
        }
        if (REG_OUT_TEMP_L..REG_OUT_TEMP_L + 14).contains(&register) {
            return self.output(register);
        }
        let value = self.registers[usize::from(register)];
        if register == REG_CTRL3_C && value & CTRL3_C_SW_RESET != 0 {
            self.reset_reads = self.reset_reads.saturating_sub(1);
            if self.reset_reads == 0 {
                self.power_on();
                return self.registers[usize::from(register)];
            }
        }
        value
    }

    fn write(&mut self, register: u8, value: u8) {
        self.writes.push((register, value));
        let kept = match self.stuck {
            Some((stuck, held)) if stuck == register => held,
            _ => value,
        };
        self.registers[usize::from(register)] = kept;
    }
}

impl ErrorType for Part {
    type Error = ErrorKind;
}

impl I2c for Part {
    fn transaction(
        &mut self,
        address: u8,
        operations: &mut [Operation<'_>],
    ) -> Result<(), ErrorKind> {
        assert_eq!(address, ADDRESS);
        if self.failing {
            return Err(ErrorKind::Other);
        }
        for operation in operations {
            match operation {
                Operation::Write(bytes) => self.write_from_pointer(bytes),
                Operation::Read(buffer) => self.read_from_pointer(buffer),
            }
        }
        Ok(())
    }
}

impl Part {
    /// A write: the first byte sets the register pointer, and each other byte goes to the register
    /// at the pointer, which then moves on.
    fn write_from_pointer(&mut self, bytes: &[u8]) {
        let (register, values) = bytes.split_first().expect("a register address");
        self.pointer = *register;
        for value in values {
            self.write(self.pointer, *value);
            self.pointer += 1;
        }
    }

    /// A read from the register at the pointer, which moves on after each byte.
    fn read_from_pointer(&mut self, buffer: &mut [u8]) {
        self.reads += 1;
        for byte in buffer.iter_mut() {
            *byte = self.read(self.pointer);
            self.pointer += 1;
        }
    }
}

/// A delay that adds up the time that the driver asks for.
#[derive(Default)]
struct Counting {
    ns: u64,
}

impl DelayNs for Counting {
    fn delay_ns(&mut self, ns: u32) {
        self.ns += u64::from(ns);
    }
}

fn configured() -> Ism330dhcx<Part> {
    let mut imu = Ism330dhcx::new(Part::new(), ADDRESS);
    imu.configure(&mut Counting::default())
        .expect("configure succeeds");
    imu
}

fn close(a: f32, b: f32, epsilon: f32) -> bool {
    (a - b).abs() <= epsilon
}

/// `probe` gives the identity byte of the part and does not judge it.
/// @relation(SPH-LIB-DEV-031, SPH-LIB-DEV-049, scope=function, role=Verifies)
#[test]
fn probe_gives_the_identity_byte() {
    let mut part = Part::new();
    part.registers[usize::from(REG_WHO_AM_I)] = 0x6A;
    let mut imu = Ism330dhcx::new(part, ADDRESS);
    assert_eq!(imu.probe(), Ok(0x6A));
}

/// `configure` refuses a part with another identity, and writes nothing to it.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_another_part() {
    let mut part = Part::new();
    part.registers[usize::from(REG_WHO_AM_I)] = 0x6C;
    let mut imu = Ism330dhcx::new(part, ADDRESS);
    let result = imu.configure(&mut Counting::default());
    assert_eq!(result, Err(Error::WrongIdentity { found: 0x6C }));
    assert!(imu.release().writes.is_empty());
}

/// `configure` resets the part, then writes the configuration of the driver: 104 Hz and ±16 g for
/// the accelerometer, 104 Hz and ±2000 dps for the gyroscope, BDU with the address increment,
/// DEVICE_CONF, and both data-ready signals on INT1 as pulses.
/// @relation(SPH-LIB-DEV-049, SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn configure_resets_the_part_and_writes_the_configuration() {
    let part = configured().release();
    assert_eq!(
        part.writes[0],
        (REG_CTRL3_C, CTRL3_C_IF_INC | CTRL3_C_SW_RESET)
    );
    let value = |register: u8| part.registers[usize::from(register)];
    assert_eq!(value(REG_CTRL1_XL), 0x44, "104 Hz, ±16 g, no LPF2");
    assert_eq!(value(REG_CTRL2_G), 0x4C, "104 Hz, ±2000 dps");
    assert_eq!(value(REG_CTRL3_C), 0x44, "BDU and IF_INC");
    assert_eq!(value(REG_CTRL9_XL), 0xE2, "DEVICE_CONF, DEN bits at reset");
    assert_eq!(value(REG_COUNTER_BDR_REG1), 0x80, "pulsed data-ready");
    assert_eq!(
        value(REG_INT1_CTRL),
        0x03,
        "both data-ready signals on INT1"
    );
}

/// The reset poll ends after a bounded number of reads when SW_RESET never clears, with the error
/// of the timeout, and its waits stay within the documented bound.
/// @relation(SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn a_reset_that_never_ends_is_refused_within_its_bound() {
    let mut part = Part::new();
    part.reset_reads = u32::MAX;
    let mut imu = Ism330dhcx::new(part, ADDRESS);
    let mut delay = Counting::default();
    assert_eq!(imu.configure(&mut delay), Err(Error::ResetTimeout));
    assert!(delay.ns <= u64::from(RESET_POLLS) * 1_000_000);
    let identity_read = 1;
    assert_eq!(imu.release().reads, identity_read + RESET_POLLS as usize);
}

/// A register that does not take its value is refused after the configuration, and names the
/// register.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_take_its_value_is_refused() {
    let mut part = Part::new();
    part.stuck = Some((REG_CTRL2_G, 0x00));
    let mut imu = Ism330dhcx::new(part, ADDRESS);
    let result = imu.configure(&mut Counting::default());
    assert_eq!(
        result,
        Err(Error::ReadBack {
            register: REG_CTRL2_G,
            expected: 0x4C,
            found: 0x00
        })
    );
}

/// `health` passes on a configured part, finds a part that lost its configuration, needs a
/// configuration first, and writes nothing and waits for nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_that_lost_its_configuration() {
    let mut fresh = Ism330dhcx::new(Part::new(), ADDRESS);
    assert_eq!(fresh.health(), Err(Error::NotConfigured));
    let mut imu = configured();
    let writes = imu.i2c.writes.len();
    assert_eq!(imu.health(), Ok(()));
    assert_eq!(imu.i2c.writes.len(), writes, "health writes nothing");
    imu.i2c.power_on();
    assert_eq!(
        imu.health(),
        Err(Error::ConfigurationLost {
            register: REG_CTRL3_C,
            expected: 0x44,
            found: CTRL3_C_IF_INC
        })
    );
}

/// A read gives no sample until the part reports a new accelerometer and a new gyroscope sample.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_gives_a_sample_only_when_both_sensors_have_new_data() {
    let mut imu = configured();
    for status in [0, STATUS_XLDA, STATUS_GDA, STATUS_TDA] {
        imu.i2c.status = status;
        assert_eq!(imu.read_sample(), Ok(None), "status {status:#04x}");
    }
    imu.i2c.status = STATUS_XLDA | STATUS_GDA;
    assert!(imu.read_sample().expect("a sample").is_some());
}

/// A read before `configure`, or after a `configure` that failed, gives `NotConfigured` and makes no
/// bus access.
/// @relation(SPH-LIB-DEV-064, scope=function, role=Verifies)
#[test]
fn a_read_before_a_configuration_is_refused() {
    let mut fresh = Ism330dhcx::new(Part::new(), ADDRESS);
    assert_eq!(fresh.read_sample(), Err(Error::NotConfigured));
    assert_eq!(fresh.release().reads, 0, "no bus access");
    let mut imu = configured();
    imu.i2c.registers[usize::from(REG_WHO_AM_I)] = 0x6C;
    let result = imu.configure(&mut Counting::default());
    assert_eq!(result, Err(Error::WrongIdentity { found: 0x6C }));
    let reads = imu.i2c.reads;
    assert_eq!(imu.read_sample(), Err(Error::NotConfigured));
    assert_eq!(imu.i2c.reads, reads, "no bus access");
}

/// A sample comes from one burst read of OUT_TEMP_L to OUTZ_H_A, in the axes X, Y, Z of the part,
/// in metres per second squared and radians per second, with the die temperature beside it.
/// @relation(SPH-LIB-DEV-035, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-049, scope=function, role=Verifies)
#[test]
fn a_sample_is_one_burst_in_si_units_on_the_axes_of_the_part() {
    let mut imu = configured();
    imu.i2c.accel = [2049, -2049, 0];
    imu.i2c.gyro = [1000, 0, -1000];
    imu.i2c.temperature = 256;
    let reads = imu.i2c.reads;
    let sample = imu.read_sample().expect("a read").expect("a sample");
    assert_eq!(imu.i2c.reads - reads, 2, "the status, then one burst");
    let g = 2049.0 * 0.488e-3 * 9.806_65;
    assert!(close(sample.acceleration_m_s2[0], g, 1e-3));
    assert!(close(sample.acceleration_m_s2[1], -g, 1e-3));
    assert_eq!(sample.acceleration_m_s2[2], 0.0);
    let rate = 1000.0 * 0.070 * core::f32::consts::PI / 180.0;
    assert!(close(sample.rotation_rad_s[0], rate, 1e-4));
    assert!(close(sample.rotation_rad_s[2], -rate, 1e-4));
    assert_eq!(imu.temperature_celsius(), Some(26.0));
}

/// A count at a limit of its 16-bit format is a saturation, with its own error that names each
/// saturated channel: the accelerometer axes are bits 0 to 2, the gyroscope axes bits 3 to 5.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_saturated_count_is_its_own_error_and_names_its_channels() {
    let mut imu = configured();
    imu.i2c.accel = [i16::MAX, 0, i16::MIN];
    imu.i2c.gyro = [0, i16::MIN, 0];
    assert_eq!(
        imu.read_sample(),
        Err(Error::Saturated {
            channels: 0b01_0101
        })
    );
    imu.i2c.accel = [i16::MAX - 1, 0, i16::MIN + 1];
    imu.i2c.gyro = [0; 3];
    assert!(imu.read_sample().expect("in range").is_some());
}

/// A gyroscope count above the full scale of ±2000 dps is outside the range of the part, with the
/// error of the range and not that of a saturation.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-049, scope=function, role=Verifies)
#[test]
fn a_rate_above_the_full_scale_is_outside_the_range() {
    let mut imu = configured();
    imu.i2c.gyro = [GYRO_RANGE_COUNTS, -GYRO_RANGE_COUNTS, 0];
    assert!(imu.read_sample().expect("at the full scale").is_some());
    imu.i2c.gyro = [GYRO_RANGE_COUNTS + 1, 0, 0];
    assert_eq!(imu.read_sample(), Err(Error::OutOfRange));
}

/// The self-test passes for an output change inside the limits of DS13012 table 2, and leaves the
/// configuration that `configure` wrote.
/// @relation(SPH-LIB-DEV-059, SPH-LIB-DEV-060, scope=function, role=Verifies)
#[test]
fn the_self_test_passes_inside_the_limits_and_restores_the_configuration() {
    let mut imu = configured();
    imu.i2c.self_test_accel = [8197, 8197, 8197];
    imu.i2c.self_test_gyro = [5714, -5714, 5714];
    let mut delay = Counting::default();
    assert_eq!(imu.self_test(&mut delay), Ok(()));
    assert!(delay.ns <= SELF_TEST_MAX_MS * 1_000_000);
    assert_eq!(imu.health(), Ok(()));
    assert_eq!(imu.i2c.registers[usize::from(REG_CTRL5_C)], 0);
}

/// The self-test refuses an output change below or above the limits, and names each failing
/// channel with the bits of a saturation.
/// @relation(SPH-LIB-DEV-059, SPH-LIB-DEV-060, scope=function, role=Verifies)
#[test]
fn the_self_test_refuses_a_change_outside_the_limits() {
    let mut imu = configured();
    // At ±4 g, 0.122 mg for each count: 300 counts is 36.6 mg, below 40 mg; 14 000 counts is
    // 1708 mg, above 1700 mg. At ±2000 dps, 70 mdps for each count: 2000 counts is 140 dps,
    // below 150 dps.
    imu.i2c.self_test_accel = [300, 8197, 14_000];
    imu.i2c.self_test_gyro = [5714, 2000, 5714];
    assert_eq!(
        imu.self_test(&mut Counting::default()),
        Err(Error::SelfTest {
            channels: 0b01_0101
        })
    );
    assert_eq!(imu.health(), Ok(()), "the configuration is back");
}

/// The driver writes only the registers that it lists, each documented as writable, with each bit
/// that DS13012 fixes at its value, and writes no user offset register (SPH-LIB-DEV-058).
/// @relation(SPH-LIB-DEV-063, SPH-LIB-DEV-058, scope=function, role=Verifies)
#[test]
fn the_driver_writes_only_the_permitted_registers() {
    let mut imu = configured();
    imu.i2c.self_test_accel = [8197; 3];
    imu.i2c.self_test_gyro = [5714; 3];
    imu.self_test(&mut Counting::default()).expect("self-test");
    let part = imu.release();
    for (register, value) in &part.writes {
        let entry = WRITTEN_REGISTERS
            .iter()
            .find(|entry| entry.0 == *register)
            .unwrap_or_else(|| panic!("a write of register {register:#04x}"));
        assert_eq!(value & entry.1, 0, "a fixed bit of {register:#04x}");
    }
    for user_offset in [0x73, 0x74, 0x75] {
        assert!(part.writes.iter().all(|write| write.0 != user_offset));
    }
}

/// A bus error is an error of its own, and never a value.
/// @relation(SPH-LIB-DEV-049, scope=function, role=Verifies)
#[test]
fn a_bus_error_is_an_error() {
    let mut imu = configured();
    imu.i2c.failing = true;
    assert_eq!(imu.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    assert_eq!(imu.health(), Err(Error::Bus(ErrorKind::Other)));
}

/// The temperature is 0 counts at 25 °C, with 256 counts for each degree.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn the_temperature_is_25_degrees_at_zero_counts() {
    assert_eq!(temperature_of(0), 25.0);
    assert_eq!(temperature_of(-256), 24.0);
    assert_eq!(temperature_of(2560), 35.0);
}
