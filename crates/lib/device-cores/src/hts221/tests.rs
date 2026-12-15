// @relation(SPH-LIB-DEV-053, SPH-LIB-DEV-064, SPH-LIB-DEV-054, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};

/// The calibration of the example of DocID026333 section 8: T0_OUT = 300 at 10 °C, T1_OUT = 500 at
/// 20 °C, H0_T0_OUT = 0x4000 at 20 %rH, H1_T0_OUT = 0x6000 at 40 %rH.
const EXAMPLE_CALIBRATION: [u8; CALIBRATION_BYTES] = [
    40, 80, 80, 160, 0, 0, 0x00, 0x40, 0, 0, 0x00, 0x60, 0x2C, 0x01, 0xF4, 0x01,
];

/// A model of the part: a register file in which the sub-address bit 7 turns on the address
/// increment, the calibration registers, a reboot that clears itself after `boot_reads` reads of
/// CTRL_REG2, and the outputs from `humidity` and `temperature`.
struct Part {
    registers: [u8; 128],
    pointer: u8,
    increment: bool,
    writes: Vec<(u8, u8)>,
    boot_reads: u32,
    status: u8,
    humidity: i16,
    temperature: i16,
    stuck: Option<(u8, u8)>,
    failing: bool,
    reads: usize,
}

impl Part {
    fn new() -> Part {
        let mut part = Part {
            registers: [0; 128],
            pointer: 0,
            increment: false,
            writes: Vec::new(),
            boot_reads: 1,
            status: STATUS_H_DA | STATUS_T_DA,
            humidity: 0x5000,
            temperature: 400,
            stuck: None,
            failing: false,
            reads: 0,
        };
        part.power_on();
        part
    }

    /// The reset values of DocID026333 table 15, and the calibration that the part loads at boot.
    fn power_on(&mut self) {
        self.registers = [0; 128];
        self.registers[usize::from(REG_WHO_AM_I)] = WHO_AM_I_VALUE;
        self.registers[usize::from(REG_AV_CONF)] = 0x1B;
        let start = usize::from(REG_CALIBRATION);
        self.registers[start..start + CALIBRATION_BYTES].copy_from_slice(&EXAMPLE_CALIBRATION);
    }

    fn read(&mut self, register: u8) -> u8 {
        if register == REG_STATUS {
            return self.status;
        }
        if (REG_HUMIDITY_OUT_L..REG_HUMIDITY_OUT_L + 4).contains(&register) {
            let words = [self.humidity, self.temperature];
            let offset = usize::from(register - REG_HUMIDITY_OUT_L);
            return words[offset / 2].to_le_bytes()[offset % 2];
        }
        let value = self.registers[usize::from(register)];
        if register == REG_CTRL_REG2 && value & CTRL_REG2_BOOT != 0 {
            self.boot_reads = self.boot_reads.saturating_sub(1);
            if self.boot_reads == 0 {
                self.registers[usize::from(register)] &= !CTRL_REG2_BOOT;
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

    /// A write: the first byte is the sub-address, and each other byte goes to the register at the
    /// pointer, which moves on only when bit 7 of the sub-address is set.
    fn write_from_pointer(&mut self, bytes: &[u8]) {
        let (sub, values) = bytes.split_first().expect("a sub-address");
        self.pointer = sub & 0x7F;
        self.increment = sub & SUB_INCREMENT != 0;
        for value in values {
            self.write(self.pointer, *value);
            self.advance();
        }
    }

    /// A read from the register at the pointer, which moves on only with the address increment.
    fn read_from_pointer(&mut self, buffer: &mut [u8]) {
        self.reads += 1;
        for byte in buffer.iter_mut() {
            *byte = self.read(self.pointer);
            self.advance();
        }
    }

    fn advance(&mut self) {
        if self.increment {
            self.pointer += 1;
        }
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

fn configured() -> Hts221<Part> {
    let mut hygrometer = Hts221::new(Part::new(), ADDRESS);
    hygrometer
        .configure(&mut Counting::default())
        .expect("configure succeeds");
    hygrometer
}

/// `probe` gives the identity byte of the part and does not judge it.
/// @relation(SPH-LIB-DEV-031, SPH-LIB-DEV-053, scope=function, role=Verifies)
#[test]
fn probe_gives_the_identity_byte() {
    let mut part = Part::new();
    part.registers[usize::from(REG_WHO_AM_I)] = 0xBD;
    let mut hygrometer = Hts221::new(part, ADDRESS);
    assert_eq!(hygrometer.probe(), Ok(0xBD));
}

/// `configure` refuses a part with another identity, and writes nothing to it.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_another_part() {
    let mut part = Part::new();
    part.registers[usize::from(REG_WHO_AM_I)] = 0xB3;
    let mut hygrometer = Hts221::new(part, ADDRESS);
    let result = hygrometer.configure(&mut Counting::default());
    assert_eq!(result, Err(Error::WrongIdentity { found: 0xB3 }));
    assert!(hygrometer.release().writes.is_empty());
}

/// `configure` reboots the memory of the part, then writes data-ready on its pin and the active
/// mode at 1 Hz with BDU.
/// @relation(SPH-LIB-DEV-053, SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn configure_reboots_the_part_and_writes_the_configuration() {
    let part = configured().release();
    assert_eq!(part.writes[0], (REG_CTRL_REG2, CTRL_REG2_BOOT));
    let value = |register: u8| part.registers[usize::from(register)];
    assert_eq!(
        value(REG_CTRL_REG3),
        0x04,
        "DRDY_EN, push-pull, active high"
    );
    assert_eq!(value(REG_CTRL_REG1), 0x85, "PD, BDU, 1 Hz");
    assert_eq!(
        value(REG_AV_CONF),
        0x1B,
        "the averaging stays at its reset value"
    );
}

/// The reboot poll ends after a bounded number of reads when BOOT never clears.
/// @relation(SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn a_reboot_that_never_ends_is_refused_within_its_bound() {
    let mut part = Part::new();
    part.boot_reads = u32::MAX;
    let mut hygrometer = Hts221::new(part, ADDRESS);
    let mut delay = Counting::default();
    assert_eq!(hygrometer.configure(&mut delay), Err(Error::BootTimeout));
    assert!(delay.ns <= u64::from(BOOT_POLLS) * 1_000_000);
    let identity_read = 1;
    assert_eq!(
        hygrometer.release().reads,
        identity_read + BOOT_POLLS as usize
    );
}

/// A register that does not take its value is refused after the configuration, and names it.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_take_its_value_is_refused() {
    let mut part = Part::new();
    part.stuck = Some((REG_CTRL_REG1, 0x00));
    let mut hygrometer = Hts221::new(part, ADDRESS);
    let result = hygrometer.configure(&mut Counting::default());
    assert_eq!(
        result,
        Err(Error::ReadBack {
            register: REG_CTRL_REG1,
            expected: 0x85,
            found: 0x00
        })
    );
}

/// `configure` reads the calibration of the part with the address increment, and refuses a
/// calibration whose two output counts are equal.
/// @relation(SPH-LIB-DEV-054, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn configure_refuses_a_calibration_with_equal_points() {
    for (low, high) in [(6, 10), (12, 14)] {
        let mut part = Part::new();
        let start = usize::from(REG_CALIBRATION);
        part.registers[start + low] = 0x12;
        part.registers[start + low + 1] = 0x34;
        part.registers[start + high] = 0x12;
        part.registers[start + high + 1] = 0x34;
        let mut hygrometer = Hts221::new(part, ADDRESS);
        assert_eq!(
            hygrometer.configure(&mut Counting::default()),
            Err(Error::InvalidCalibration),
            "points at {low} and {high}"
        );
    }
}

/// The conversion is the linear interpolation of the example of DocID026333 section 8: 15.0 °C and
/// 30.0 %rH.
/// @relation(SPH-LIB-DEV-054, SPH-LIB-DEV-040, SPH-LIB-DEV-053, scope=function, role=Verifies)
#[test]
fn the_conversion_is_the_interpolation_of_the_data_sheet_example() {
    let mut hygrometer = configured();
    let sample = hygrometer.read_sample().expect("a read").expect("a sample");
    assert!((sample.sensor_temperature_celsius - 15.0).abs() < 1e-4);
    assert!((sample.humidity_pct - 30.0).abs() < 1e-4);
}

/// The ten-bit temperature points take their two high bits from register 0x35.
/// @relation(SPH-LIB-DEV-054, scope=function, role=Verifies)
#[test]
fn the_temperature_points_take_their_high_bits_from_register_0x35() {
    let mut bytes = EXAMPLE_CALIBRATION;
    bytes[5] = 0b0000_1001;
    let calibration = calibration_of(&bytes).expect("distinct points");
    assert_eq!(calibration.t0_degc_x8, 0x100 | 80);
    assert_eq!(calibration.t1_degc_x8, 0x200 | 160);
}

/// A humidity outside 0 to 100 %rH is clipped, as section 7.8 states, and is not a refusal.
/// @relation(SPH-LIB-DEV-054, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_humidity_outside_0_to_100_is_clipped() {
    let mut hygrometer = configured();
    hygrometer.i2c.humidity = 0x2000;
    let low = hygrometer.read_sample().expect("a read").expect("a sample");
    assert_eq!(low.humidity_pct, 0.0);
    // With 20 %rH at 0x4000 and 40 %rH at 0x4100, 100 %rH is 0x4400.
    let mut part = Part::new();
    part.registers[usize::from(REG_CALIBRATION) + 11] = 0x41;
    part.humidity = 0x4500;
    let mut steep = Hts221::new(part, ADDRESS);
    steep
        .configure(&mut Counting::default())
        .expect("configure succeeds");
    let high = steep.read_sample().expect("a read").expect("a sample");
    assert_eq!(high.humidity_pct, 100.0);
}

/// A temperature outside the operating range of -40 °C to +120 °C is refused, with the error of
/// the range.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-053, scope=function, role=Verifies)
#[test]
fn a_temperature_outside_the_operating_range_is_refused() {
    let mut hygrometer = configured();
    // 20 counts for each degree: -40 °C is -700 counts and +120 °C is 2500 counts.
    hygrometer.i2c.temperature = -700;
    assert!(hygrometer.read_sample().expect("-40 °C").is_some());
    hygrometer.i2c.temperature = 2500;
    assert!(hygrometer.read_sample().expect("120 °C").is_some());
    hygrometer.i2c.temperature = -701;
    assert_eq!(hygrometer.read_sample(), Err(Error::OutOfRange));
    hygrometer.i2c.temperature = 2501;
    assert_eq!(hygrometer.read_sample(), Err(Error::OutOfRange));
}

/// A count at a limit of its format is a saturation, with its own error: the humidity is bit 0 and
/// the temperature bit 1.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_saturated_count_is_its_own_error_and_names_its_channels() {
    let mut hygrometer = configured();
    hygrometer.i2c.humidity = i16::MAX;
    assert_eq!(
        hygrometer.read_sample(),
        Err(Error::Saturated { channels: 0b01 })
    );
    hygrometer.i2c.humidity = 0x5000;
    hygrometer.i2c.temperature = i16::MIN;
    assert_eq!(
        hygrometer.read_sample(),
        Err(Error::Saturated { channels: 0b10 })
    );
}

/// A read gives no sample until the part reports a new humidity and a new temperature, and reads
/// both outputs in one burst with the address increment.
/// @relation(SPH-LIB-DEV-034, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn a_read_gives_a_sample_only_when_both_values_are_new() {
    let mut hygrometer = configured();
    for status in [0, STATUS_H_DA, STATUS_T_DA] {
        hygrometer.i2c.status = status;
        assert_eq!(hygrometer.read_sample(), Ok(None), "status {status:#04x}");
    }
    hygrometer.i2c.status = STATUS_H_DA | STATUS_T_DA;
    let reads = hygrometer.i2c.reads;
    assert!(hygrometer.read_sample().expect("a sample").is_some());
    assert_eq!(
        hygrometer.i2c.reads - reads,
        2,
        "the status, then one burst"
    );
}

/// A read before `configure`, or after a `configure` that failed, gives `NotConfigured` and makes no
/// bus access.
/// @relation(SPH-LIB-DEV-064, scope=function, role=Verifies)
#[test]
fn a_read_before_a_configuration_is_refused() {
    let mut fresh = Hts221::new(Part::new(), ADDRESS);
    assert_eq!(fresh.read_sample(), Err(Error::NotConfigured));
    assert_eq!(fresh.release().reads, 0, "no bus access");
    let mut hygrometer = configured();
    hygrometer.i2c.registers[usize::from(REG_WHO_AM_I)] = 0xBD;
    let result = hygrometer.configure(&mut Counting::default());
    assert_eq!(result, Err(Error::WrongIdentity { found: 0xBD }));
    let reads = hygrometer.i2c.reads;
    assert_eq!(hygrometer.read_sample(), Err(Error::NotConfigured));
    assert_eq!(hygrometer.i2c.reads, reads, "no bus access");
}

/// `health` finds a part that lost its configuration or its calibration, and writes nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_lost_configuration_or_calibration() {
    let mut fresh = Hts221::new(Part::new(), ADDRESS);
    assert_eq!(fresh.health(), Err(Error::NotConfigured));
    let mut hygrometer = configured();
    let writes = hygrometer.i2c.writes.len();
    assert_eq!(hygrometer.health(), Ok(()));
    assert_eq!(hygrometer.i2c.writes.len(), writes, "health writes nothing");
    hygrometer.i2c.registers[usize::from(REG_CALIBRATION) + 12] = 0;
    assert_eq!(hygrometer.health(), Err(Error::CalibrationLost));
    hygrometer.i2c.power_on();
    assert_eq!(
        hygrometer.health(),
        Err(Error::ConfigurationLost {
            register: REG_CTRL_REG3,
            expected: 0x04,
            found: 0x00
        })
    );
}

/// The driver writes only the registers that it lists, with each reserved bit at zero, and no
/// reserved register and no calibration register.
/// @relation(SPH-LIB-DEV-063, SPH-LIB-DEV-058, scope=function, role=Verifies)
#[test]
fn the_driver_writes_only_the_permitted_registers() {
    let part = configured().release();
    for (register, value) in &part.writes {
        let entry = WRITTEN_REGISTERS
            .iter()
            .find(|entry| entry.0 == *register)
            .unwrap_or_else(|| panic!("a write of register {register:#04x}"));
        assert_eq!(value & entry.1, 0, "a reserved bit of {register:#04x}");
    }
}

/// A bus error is an error of its own, and never a value.
/// @relation(SPH-LIB-DEV-053, scope=function, role=Verifies)
#[test]
fn a_bus_error_is_an_error() {
    let mut hygrometer = configured();
    hygrometer.i2c.failing = true;
    assert_eq!(hygrometer.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    assert_eq!(hygrometer.health(), Err(Error::Bus(ErrorKind::Other)));
}
