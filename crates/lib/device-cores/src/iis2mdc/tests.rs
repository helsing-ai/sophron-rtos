// @relation(SPH-LIB-DEV-050, SPH-LIB-DEV-064, SPH-LIB-DEV-051, SPH-LIB-DEV-014, SPH-LIB-DEV-031, SPH-LIB-DEV-032, SPH-LIB-DEV-033, SPH-LIB-DEV-034, SPH-LIB-DEV-035, SPH-LIB-DEV-036, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-055, SPH-LIB-DEV-058, SPH-LIB-DEV-059, SPH-LIB-DEV-061, SPH-LIB-DEV-062, SPH-LIB-DEV-063, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::i2c::{ErrorKind, ErrorType, Operation};

/// A model of the part: a register file in which the sub-address bit 7 turns on the address
/// increment, a soft reset that clears itself after `reset_reads` reads of CFG_REG_A, the field from
/// `field`, and the self-test, which adds `self_test` to the field while CFG_REG_C enables it.
struct Part {
    registers: [u8; 128],
    pointer: u8,
    increment: bool,
    writes: Vec<(u8, u8)>,
    reset_reads: u32,
    status: u8,
    field: [i16; 3],
    self_test: [i16; 3],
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
            reset_reads: 1,
            status: STATUS_ZYXDA,
            field: [0; 3],
            self_test: [0; 3],
            stuck: None,
            failing: false,
            reads: 0,
        };
        part.power_on();
        part
    }

    /// The reset values of DocID030986 table 22 that the driver depends on.
    fn power_on(&mut self) {
        self.registers = [0; 128];
        self.registers[usize::from(REG_WHO_AM_I)] = WHO_AM_I_VALUE;
        self.registers[usize::from(REG_CFG_REG_A)] = CFG_REG_A_RESET;
    }

    fn output(&self, register: u8) -> u8 {
        let mut field = self.field;
        if self.registers[usize::from(REG_CFG_REG_C)] & CFG_REG_C_SELF_TEST != 0 {
            for (value, offset) in field.iter_mut().zip(self.self_test) {
                *value = value.saturating_add(offset);
            }
        }
        let offset = usize::from(register - REG_OUTX_L);
        field[offset / 2].to_le_bytes()[offset % 2]
    }

    fn read(&mut self, register: u8) -> u8 {
        if register == REG_STATUS {
            return self.status;
        }
        if (REG_OUTX_L..REG_OUTX_L + 6).contains(&register) {
            return self.output(register);
        }
        let value = self.registers[usize::from(register)];
        if register == REG_CFG_REG_A && value & CFG_REG_A_SOFT_RST != 0 {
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

fn configured() -> Iis2mdc<Part> {
    let mut mag = Iis2mdc::new(Part::new(), ADDRESS);
    mag.configure(&mut Counting::default())
        .expect("configure succeeds");
    mag
}

/// `probe` gives the identity byte of the part and does not judge it.
/// @relation(SPH-LIB-DEV-031, SPH-LIB-DEV-050, scope=function, role=Verifies)
#[test]
fn probe_gives_the_identity_byte() {
    let mut part = Part::new();
    part.registers[usize::from(REG_WHO_AM_I)] = 0x41;
    let mut mag = Iis2mdc::new(part, ADDRESS);
    assert_eq!(mag.probe(), Ok(0x41));
}

/// `configure` refuses a part with another identity, and writes nothing to it.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_another_part() {
    let mut part = Part::new();
    part.registers[usize::from(REG_WHO_AM_I)] = 0x3D;
    let mut mag = Iis2mdc::new(part, ADDRESS);
    let result = mag.configure(&mut Counting::default());
    assert_eq!(result, Err(Error::WrongIdentity { found: 0x3D }));
    assert!(mag.release().writes.is_empty());
}

/// `configure` resets the part, then writes the temperature compensation, 100 Hz in continuous
/// high-resolution mode, the offset cancellation of the part at each output, BDU, and data-ready on
/// its pin.
/// @relation(SPH-LIB-DEV-050, SPH-LIB-DEV-051, SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn configure_resets_the_part_and_writes_the_configuration() {
    let part = configured().release();
    assert_eq!(
        part.writes[0],
        (REG_CFG_REG_A, CFG_REG_A_RESET | CFG_REG_A_SOFT_RST)
    );
    let value = |register: u8| part.registers[usize::from(register)];
    assert_eq!(
        value(REG_CFG_REG_A),
        0x8C,
        "COMP_TEMP_EN, 100 Hz, continuous"
    );
    assert_eq!(
        value(REG_CFG_REG_B),
        0x02,
        "OFF_CANC: set and reset at each output"
    );
    assert_eq!(value(REG_CFG_REG_C), 0x11, "BDU and DRDY_on_PIN");
}

/// The reset poll ends after a bounded number of reads when SOFT_RST never clears.
/// @relation(SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn a_reset_that_never_ends_is_refused_within_its_bound() {
    let mut part = Part::new();
    part.reset_reads = u32::MAX;
    let mut mag = Iis2mdc::new(part, ADDRESS);
    let mut delay = Counting::default();
    assert_eq!(mag.configure(&mut delay), Err(Error::ResetTimeout));
    assert!(delay.ns <= u64::from(RESET_POLLS) * 1_000_000);
    let identity_read = 1;
    assert_eq!(mag.release().reads, identity_read + RESET_POLLS as usize);
}

/// A register that does not take its value is refused after the configuration, and names the
/// register.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_take_its_value_is_refused() {
    let mut part = Part::new();
    part.stuck = Some((REG_CFG_REG_C, 0x00));
    let mut mag = Iis2mdc::new(part, ADDRESS);
    let result = mag.configure(&mut Counting::default());
    assert_eq!(
        result,
        Err(Error::ReadBack {
            register: REG_CFG_REG_C,
            expected: 0x11,
            found: 0x00
        })
    );
}

/// `health` passes on a configured part, finds a part that lost its configuration, and writes
/// nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_finds_a_part_that_lost_its_configuration() {
    let mut fresh = Iis2mdc::new(Part::new(), ADDRESS);
    assert_eq!(fresh.health(), Err(Error::NotConfigured));
    let mut mag = configured();
    let writes = mag.i2c.writes.len();
    assert_eq!(mag.health(), Ok(()));
    assert_eq!(mag.i2c.writes.len(), writes, "health writes nothing");
    mag.i2c.power_on();
    assert_eq!(
        mag.health(),
        Err(Error::ConfigurationLost {
            register: REG_CFG_REG_C,
            expected: 0x11,
            found: 0x00
        })
    );
}

/// A read gives no sample until the part reports a new set of the three axes.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_gives_a_sample_only_when_the_part_has_a_new_set() {
    let mut mag = configured();
    mag.i2c.status = 0x07;
    assert_eq!(mag.read_sample(), Ok(None), "single axes only");
    mag.i2c.status = STATUS_ZYXDA;
    assert!(mag.read_sample().expect("a sample").is_some());
}

/// A read before `configure`, or after a `configure` that failed, gives `NotConfigured` and makes no
/// bus access.
/// @relation(SPH-LIB-DEV-064, scope=function, role=Verifies)
#[test]
fn a_read_before_a_configuration_is_refused() {
    let mut fresh = Iis2mdc::new(Part::new(), ADDRESS);
    assert_eq!(fresh.read_sample(), Err(Error::NotConfigured));
    assert_eq!(fresh.release().reads, 0, "no bus access");
    let mut mag = configured();
    mag.i2c.registers[usize::from(REG_WHO_AM_I)] = 0x3D;
    let result = mag.configure(&mut Counting::default());
    assert_eq!(result, Err(Error::WrongIdentity { found: 0x3D }));
    let reads = mag.i2c.reads;
    assert_eq!(mag.read_sample(), Err(Error::NotConfigured));
    assert_eq!(mag.i2c.reads, reads, "no bus access");
}

/// A sample comes from one burst read with the address increment, in microteslas on the axes of
/// the part: without the increment bit the part would give OUTX_L six times.
/// @relation(SPH-LIB-DEV-035, SPH-LIB-DEV-040, SPH-LIB-DEV-041, SPH-LIB-DEV-050, scope=function, role=Verifies)
#[test]
fn a_sample_is_one_burst_in_microteslas_on_the_axes_of_the_part() {
    let mut mag = configured();
    mag.i2c.field = [100, -200, 300];
    let reads = mag.i2c.reads;
    let sample = mag.read_sample().expect("a read").expect("a sample");
    assert_eq!(mag.i2c.reads - reads, 2, "the status, then one burst");
    for (value, expected) in sample
        .magnetic_field_microtesla
        .iter()
        .zip([15.0, -30.0, 45.0])
    {
        assert!((value - expected).abs() < 1e-4, "{value} µT");
    }
}

/// A count at a limit of its 16-bit format is a saturation, with its own error that names each
/// saturated axis.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_saturated_count_is_its_own_error_and_names_its_axes() {
    let mut mag = configured();
    mag.i2c.field = [i16::MIN, 0, i16::MAX];
    assert_eq!(mag.read_sample(), Err(Error::Saturated { channels: 0b101 }));
    mag.i2c.field = [i16::MIN + 1, 0, i16::MAX - 1];
    assert!(mag.read_sample().expect("in range").is_some());
}

/// The self-test passes for an output change inside 15 to 500 mgauss on each axis, and leaves the
/// configuration that `configure` wrote.
/// @relation(SPH-LIB-DEV-059, SPH-LIB-DEV-061, scope=function, role=Verifies)
#[test]
fn the_self_test_passes_inside_the_limits_and_restores_the_configuration() {
    let mut mag = configured();
    mag.i2c.self_test = [100, -100, 300];
    let mut delay = Counting::default();
    assert_eq!(mag.self_test(&mut delay), Ok(()));
    assert!(delay.ns <= SELF_TEST_MAX_MS * 1_000_000);
    assert_eq!(mag.health(), Ok(()));
}

/// The self-test refuses a change below or above the limits, and names each failing axis. At
/// 1.5 mgauss for each count, 9 counts are 13.5 mgauss and 334 counts are 501 mgauss.
/// @relation(SPH-LIB-DEV-059, SPH-LIB-DEV-061, scope=function, role=Verifies)
#[test]
fn the_self_test_refuses_a_change_outside_the_limits() {
    let mut mag = configured();
    mag.i2c.self_test = [9, 100, 334];
    assert_eq!(
        mag.self_test(&mut Counting::default()),
        Err(Error::SelfTest { channels: 0b101 })
    );
    assert_eq!(mag.health(), Ok(()), "the configuration is back");
}

/// The driver writes only the registers that it lists, with each bit that DocID030986 fixes at its
/// value, and writes no user offset register (SPH-LIB-DEV-058). The offset cancellation of the part
/// is a function of the part, which the driver may enable.
/// @relation(SPH-LIB-DEV-063, SPH-LIB-DEV-058, scope=function, role=Verifies)
#[test]
fn the_driver_writes_only_the_permitted_registers() {
    let mut mag = configured();
    mag.i2c.self_test = [100; 3];
    mag.self_test(&mut Counting::default()).expect("self-test");
    let part = mag.release();
    for (register, value) in &part.writes {
        let entry = WRITTEN_REGISTERS
            .iter()
            .find(|entry| entry.0 == *register)
            .unwrap_or_else(|| panic!("a write of register {register:#04x}"));
        assert_eq!(value & entry.1, 0, "a fixed bit of {register:#04x}");
    }
    for offset in 0x45..=0x4A {
        assert!(part.writes.iter().all(|write| write.0 != offset));
    }
}

/// A bus error is an error of its own, and never a value.
/// @relation(SPH-LIB-DEV-050, scope=function, role=Verifies)
#[test]
fn a_bus_error_is_an_error() {
    let mut mag = configured();
    mag.i2c.failing = true;
    assert_eq!(mag.read_sample(), Err(Error::Bus(ErrorKind::Other)));
    assert_eq!(mag.health(), Err(Error::Bus(ErrorKind::Other)));
}
