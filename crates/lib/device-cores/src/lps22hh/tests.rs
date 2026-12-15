// @relation(SPH-LIB-DEV-052, SPH-LIB-DEV-064, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-040, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::{ErrorKind, ErrorType, NoAcknowledgeSource, Operation};

/// A model of the part: a register file with the address increment of IF_ADD_INC, a software reset
/// that clears itself after `reset_reads` reads of CTRL_REG2, the outputs from `pressure` and
/// `temperature`, and a record of the address of the last output byte that a read gave.
struct Part {
    registers: [u8; 128],
    pointer: u8,
    writes: Vec<(u8, u8)>,
    reset_reads: u32,
    status: u8,
    pressure: i32,
    temperature: i16,
    last_output: Option<u8>,
    stuck: Option<(u8, u8)>,
    failing: bool,
    reads: usize,
    /// The part refuses the data byte of the write of SWRESET with a NACK, after or without
    /// taking the reset.
    reset_nack: Option<ResetNack>,
}

/// How the part answers the write of SWRESET.
#[derive(Clone, Copy)]
enum ResetNack {
    /// The part takes the reset at once and refuses the acknowledge of the byte, as a part can
    /// after a warm reset.
    AfterReset,
    /// The part refuses the byte and does not reset.
    WithoutReset,
}

impl Part {
    fn new() -> Part {
        let mut part = Part {
            registers: [0; 128],
            pointer: 0,
            writes: Vec::new(),
            reset_reads: 1,
            status: STATUS_P_DA | STATUS_T_DA,
            pressure: 101_325 * 4096 / 100,
            temperature: 2500,
            last_output: None,
            stuck: None,
            failing: false,
            reads: 0,
            reset_nack: None,
        };
        part.power_on();
        part
    }

    /// The reset values of DocID030890 table 17 that the driver depends on.
    fn power_on(&mut self) {
        self.registers = [0; 128];
        self.registers[usize::from(REG_WHO_AM_I)] = WHO_AM_I_VALUE;
        self.registers[usize::from(REG_CTRL_REG2)] = CTRL_REG2_IF_ADD_INC;
    }

    fn output(&self, register: u8) -> u8 {
        let pressure = self.pressure.to_le_bytes();
        let temperature = self.temperature.to_le_bytes();
        let block = [
            pressure[0],
            pressure[1],
            pressure[2],
            temperature[0],
            temperature[1],
        ];
        block[usize::from(register - REG_PRESS_OUT_XL)]
    }

    fn read(&mut self, register: u8) -> u8 {
        if register == REG_STATUS {
            return self.status;
        }
        if (REG_PRESS_OUT_XL..=REG_TEMP_OUT_H).contains(&register) {
            self.last_output = Some(register);
            return self.output(register);
        }
        let value = self.registers[usize::from(register)];
        if register == REG_CTRL_REG2 && value & CTRL_REG2_SWRESET != 0 {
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

    /// Tells whether the part refuses the write of `value` to CTRL_REG2, which it does for a byte
    /// that holds SWRESET when `reset_nack` is set; it takes the reset first for
    /// [`ResetNack::AfterReset`].
    fn refuses_reset(&mut self, value: u8) -> bool {
        let Some(nack) = self.reset_nack else {
            return false;
        };
        if value & CTRL_REG2_SWRESET == 0 {
            return false;
        }
        self.writes.push((REG_CTRL_REG2, value));
        if let ResetNack::AfterReset = nack {
            self.power_on();
        }
        true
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
        if let [Operation::Write([REG_CTRL_REG2, value])] = operations {
            if self.refuses_reset(*value) {
                return Err(ErrorKind::NoAcknowledge(NoAcknowledgeSource::Data));
            }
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

fn configured() -> Lps22hh<Part> {
    let mut baro = Lps22hh::new(Part::new(), ADDRESS);
    baro.configure(&mut Counting::default())
        .expect("configure succeeds");
    baro
}

/// `probe` gives the identity byte of the part and does not judge it.
/// @relation(SPH-LIB-DEV-031, SPH-LIB-DEV-052, scope=function, role=Verifies)
#[test]
fn probe_gives_the_identity_byte() {
    let mut part = Part::new();
    part.registers[usize::from(REG_WHO_AM_I)] = 0xB4;
    let mut baro = Lps22hh::new(part, ADDRESS);
    assert_eq!(baro.probe(), Ok(0xB4));
}

/// `configure` refuses a part with another identity, such as the ILPS22QS, and writes nothing.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_another_part() {
    let mut part = Part::new();
    part.registers[usize::from(REG_WHO_AM_I)] = 0xB4;
    let mut baro = Lps22hh::new(part, ADDRESS);
    let result = baro.configure(&mut Counting::default());
    assert_eq!(result, Err(Error::WrongIdentity { found: 0xB4 }));
    assert!(baro.release().writes.is_empty());
}

/// `configure` resets the part, then writes I3C off, 25 Hz with BDU and no optional filter, the
/// low-noise mode with the address increment, and data-ready on its pin.
/// @relation(SPH-LIB-DEV-052, SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn configure_resets_the_part_and_writes_the_configuration() {
    let part = configured().release();
    assert_eq!(
        part.writes[0],
        (REG_CTRL_REG2, CTRL_REG2_IF_ADD_INC | CTRL_REG2_SWRESET)
    );
    let value = |register: u8| part.registers[usize::from(register)];
    assert_eq!(value(REG_IF_CTRL), 0x02, "I3C_DISABLE");
    assert_eq!(value(REG_CTRL_REG1), 0x32, "25 Hz, BDU, no LPFP");
    assert_eq!(value(REG_CTRL_REG2), 0x12, "IF_ADD_INC, LOW_NOISE_EN");
    assert_eq!(value(REG_CTRL_REG3), 0x04, "DRDY on INT_DRDY");
}

/// The low-noise mode is written while the output data rate is zero, as section 9.7 states.
/// @relation(SPH-LIB-DEV-052, scope=function, role=Verifies)
#[test]
fn the_low_noise_mode_is_written_in_power_down() {
    let part = configured().release();
    let low_noise = part
        .writes
        .iter()
        .position(|write| write.0 == REG_CTRL_REG2 && write.1 & CTRL_REG2_LOW_NOISE_EN != 0)
        .expect("a write of LOW_NOISE_EN");
    let odr = part
        .writes
        .iter()
        .position(|write| write.0 == REG_CTRL_REG1 && write.1 & CTRL_REG1_ODR_MASK != 0)
        .expect("a write of the data rate");
    assert!(low_noise < odr);
}

/// A part that takes the reset and refuses the acknowledge of the byte that holds SWRESET is
/// configured: the driver takes the refused acknowledge as the reset, and the poll and the read-back
/// show the state of the part.
/// @relation(SPH-LIB-DEV-052, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_reset_byte_that_the_part_refuses_after_the_reset_is_a_reset() {
    let mut part = Part::new();
    part.registers[usize::from(REG_CTRL_REG1)] = 0x32;
    part.registers[usize::from(REG_CTRL_REG3)] = 0x04;
    part.reset_nack = Some(ResetNack::AfterReset);
    let mut baro = Lps22hh::new(part, ADDRESS);
    assert_eq!(baro.configure(&mut Counting::default()), Ok(()));
    assert_eq!(baro.health(), Ok(()));
}

/// A part that refuses the byte that holds SWRESET without the reset fails the read-back of the
/// configuration, so a refused acknowledge never hides a part in another state.
/// @relation(SPH-LIB-DEV-052, SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_reset_byte_that_the_part_refuses_without_the_reset_is_not_hidden() {
    let mut part = Part::new();
    part.reset_nack = Some(ResetNack::WithoutReset);
    part.stuck = Some((REG_CTRL_REG2, CTRL_REG2_IF_ADD_INC | CTRL_REG2_SWRESET));
    let mut baro = Lps22hh::new(part, ADDRESS);
    assert_ne!(baro.configure(&mut Counting::default()), Ok(()));
}

/// Each other bus error of the reset write is an error of the configuration.
/// @relation(SPH-LIB-DEV-052, scope=function, role=Verifies)
#[test]
fn another_bus_error_of_the_reset_write_is_an_error() {
    let mut part = Part::new();
    part.failing = true;
    let mut baro = Lps22hh::new(part, ADDRESS);
    assert_eq!(
        baro.configure(&mut Counting::default()),
        Err(Error::Bus(ErrorKind::Other))
    );
}

/// The reset poll ends after a bounded number of reads when SWRESET never clears.
/// @relation(SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn a_reset_that_never_ends_is_refused_within_its_bound() {
    let mut part = Part::new();
    part.reset_reads = u32::MAX;
    let mut baro = Lps22hh::new(part, ADDRESS);
    let mut delay = Counting::default();
    assert_eq!(baro.configure(&mut delay), Err(Error::ResetTimeout));
    assert!(delay.ns <= u64::from(RESET_POLLS) * 1_000_000);
    let identity_read = 1;
    assert_eq!(baro.release().reads, identity_read + RESET_POLLS as usize);
}

/// A register that does not take its value is refused after the configuration, and names it.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_take_its_value_is_refused() {
    let mut part = Part::new();
    part.stuck = Some((REG_CTRL_REG3, 0x00));
    let mut baro = Lps22hh::new(part, ADDRESS);
    let result = baro.configure(&mut Counting::default());
    assert_eq!(
        result,
        Err(Error::ReadBack {
            register: REG_CTRL_REG3,
            expected: 0x04,
            found: 0x00
        })
    );
}

/// `health` passes on a configured part, finds a part that lost its configuration, and writes
/// nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_that_lost_its_configuration() {
    let mut fresh = Lps22hh::new(Part::new(), ADDRESS);
    assert_eq!(fresh.health(), Err(Error::NotConfigured));
    let mut baro = configured();
    let writes = baro.i2c.writes.len();
    assert_eq!(baro.health(), Ok(()));
    assert_eq!(baro.i2c.writes.len(), writes, "health writes nothing");
    baro.i2c.power_on();
    assert_eq!(
        baro.health(),
        Err(Error::ConfigurationLost {
            register: REG_IF_CTRL,
            expected: 0x02,
            found: 0x00
        })
    );
}

/// A read before `configure`, or after a `configure` that failed, gives `NotConfigured` and makes no
/// bus access.
/// @relation(SPH-LIB-DEV-064, scope=function, role=Verifies)
#[test]
fn a_read_before_a_configuration_is_refused() {
    let mut fresh = Lps22hh::new(Part::new(), ADDRESS);
    assert_eq!(fresh.read_sample(), Err(Error::NotConfigured));
    assert_eq!(fresh.release().reads, 0, "no bus access");
    let mut baro = configured();
    baro.i2c.registers[usize::from(REG_WHO_AM_I)] = 0xB4;
    let result = baro.configure(&mut Counting::default());
    assert_eq!(result, Err(Error::WrongIdentity { found: 0xB4 }));
    let reads = baro.i2c.reads;
    assert_eq!(baro.read_sample(), Err(Error::NotConfigured));
    assert_eq!(baro.i2c.reads, reads, "no bus access");
}

/// A read gives no sample until the part reports a new pressure and a new temperature.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_gives_a_sample_only_when_both_values_are_new() {
    let mut baro = configured();
    for status in [0, STATUS_P_DA, STATUS_T_DA] {
        baro.i2c.status = status;
        assert_eq!(baro.read_sample(), Ok(None), "status {status:#04x}");
    }
    baro.i2c.status = STATUS_P_DA | STATUS_T_DA;
    assert!(baro.read_sample().expect("a sample").is_some());
}

/// A sample reads PRESS_OUT_H last, so that BDU holds the bytes of one sample (DocID030890 §9.6,
/// note 1), and gives pascals and degrees Celsius.
/// @relation(SPH-LIB-DEV-035, SPH-LIB-DEV-040, SPH-LIB-DEV-052, scope=function, role=Verifies)
#[test]
fn a_sample_reads_press_out_h_last_and_is_in_si_units() {
    let mut baro = configured();
    baro.i2c.pressure = 4096 * 1000;
    baro.i2c.temperature = -1234;
    let sample = baro.read_sample().expect("a read").expect("a sample");
    assert_eq!(baro.i2c.last_output, Some(REG_PRESS_OUT_H));
    assert_eq!(sample.pressure_pascals, 100_000.0);
    assert_eq!(sample.sensor_temperature_celsius, -12.34);
}

/// A pressure or a temperature outside the operating range of the part is refused, with the error
/// of the range.
/// @relation(SPH-LIB-DEV-036, SPH-LIB-DEV-052, scope=function, role=Verifies)
#[test]
fn a_value_outside_the_operating_range_is_refused() {
    let mut baro = configured();
    baro.i2c.pressure = 4096 * 260;
    assert!(baro.read_sample().expect("the lowest pressure").is_some());
    baro.i2c.pressure = 4096 * 1260;
    assert!(baro.read_sample().expect("the highest pressure").is_some());
    baro.i2c.pressure = 4096 * 260 - 1;
    assert_eq!(baro.read_sample(), Err(Error::OutOfRange));
    baro.i2c.pressure = 4096 * 1260 + 1;
    assert_eq!(baro.read_sample(), Err(Error::OutOfRange));
    baro.i2c.pressure = 4096 * 1000;
    baro.i2c.temperature = 8501;
    assert_eq!(baro.read_sample(), Err(Error::OutOfRange));
    baro.i2c.temperature = -4001;
    assert_eq!(baro.read_sample(), Err(Error::OutOfRange));
}

/// A count at a limit of its format is a saturation, with its own error: the pressure is bit 0 and
/// the temperature bit 1.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_saturated_count_is_its_own_error_and_names_its_channels() {
    let mut baro = configured();
    baro.i2c.pressure = 0x7F_FFFF;
    baro.i2c.temperature = i16::MIN;
    assert_eq!(baro.read_sample(), Err(Error::Saturated { channels: 0b11 }));
    baro.i2c.pressure = -0x80_0000;
    baro.i2c.temperature = 2500;
    assert_eq!(baro.read_sample(), Err(Error::Saturated { channels: 0b01 }));
}

/// The driver writes only the registers that it lists, with each bit that DocID030890 shows at
/// zero, and enables no filter of its own choice beyond the part (SPH-LIB-DEV-058).
/// @relation(SPH-LIB-DEV-063, SPH-LIB-DEV-058, scope=function, role=Verifies)
#[test]
fn the_driver_writes_only_the_permitted_registers() {
    let part = configured().release();
    for (register, value) in &part.writes {
        let entry = WRITTEN_REGISTERS
            .iter()
            .find(|entry| entry.0 == *register)
            .unwrap_or_else(|| panic!("a write of register {register:#04x}"));
        assert_eq!(value & entry.1, 0, "a fixed bit of {register:#04x}");
    }
    for reference in [0x15, 0x16, 0x18, 0x19] {
        assert!(part.writes.iter().all(|write| write.0 != reference));
    }
}

/// A bus error is an error of its own, and never a value.
/// @relation(SPH-LIB-DEV-052, scope=function, role=Verifies)
#[test]
fn a_bus_error_is_an_error() {
    let mut baro = configured();
    baro.i2c.failing = true;
    assert_eq!(baro.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    assert_eq!(baro.health(), Err(Error::Bus(ErrorKind::Other)));
}
