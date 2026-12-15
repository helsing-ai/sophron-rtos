// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::test_bus::{check_register_writes, Writable};
use embedded_hal_mock::eh1::spi::{Mock as SpiMock, Transaction as SpiTx};
use std::vec::Vec;

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// A packet with the pressure and temperature counts, each 20 bits little-endian.
fn packet(press: i32, temp: i32) -> [u8; FIFO_BYTES_PER_PACKET] {
    let p = press.to_le_bytes();
    let t = temp.to_le_bytes();
    [p[0], p[1], p[2] & 0x0F, t[0], t[1], t[2] & 0x0F]
}

/// The pressure count of `pascals`.
fn press_counts(pascals: f32) -> i32 {
    ((pascals / 1000.0 - 70.0) * 131_072.0 / 40.0).round() as i32
}

/// The temperature count of `celsius`.
fn temp_counts(celsius: f32) -> i32 {
    ((celsius - 25.0) * 262_144.0 / 65.0).round() as i32
}

/// A model of the part on the bus. It holds the registers, answers each command-framed access,
/// gives FIFO packets, and records each write.
struct Part {
    regs: [u8; 256],
    /// The packets in the FIFO.
    fifo: Vec<[u8; FIFO_BYTES_PER_PACKET]>,
    /// The packet that the part adds at each start of a measurement and at each read of an empty
    /// FIFO in continuous mode.
    next: [u8; FIFO_BYTES_PER_PACKET],
    writes: Vec<(u8, u8)>,
    /// Each frame end byte, counted.
    frame_ends: usize,
    /// The number of reads of DEVICE_ID; the first gives a wrong value.
    id_reads: usize,
    /// MODE_SYNC_STATUS never sets.
    sync_hangs: bool,
    /// A register that ignores each write.
    stuck: Option<u8>,
    /// The values of the OTP at 0xF8, 0xF9 and 0xFA.
    otp: [u8; 3],
}

impl Part {
    fn new(version: u8) -> Self {
        let mut regs = [0u8; 256];
        regs[usize::from(REG_DEVICE_ID)] = DEVICE_ID_VALUE;
        regs[usize::from(REG_VERSION)] = version;
        regs[usize::from(REG_OTP_STATUS2)] = 0xF0;
        regs[usize::from(REG_FIFO_FILL)] = 0x40;
        regs[usize::from(REG_TRIM1_MSB)] = 0xC0;
        regs[usize::from(REG_TRIM2_LSB)] = 0x80;
        regs[usize::from(REG_TRIM2_MSB)] = 0x8A;
        regs[usize::from(REG_OTP_CFG1)] = 0x00;
        Self {
            regs,
            fifo: Vec::new(),
            next: packet(press_counts(101_325.0), temp_counts(25.0)),
            writes: Vec::new(),
            frame_ends: 0,
            id_reads: 0,
            sync_hangs: false,
            stuck: None,
            otp: [0x15, 0x05, 0x2A],
        }
    }

    fn write(&mut self, reg: u8, value: u8) {
        self.writes.push((reg, value));
        if self.stuck == Some(reg) {
            return;
        }
        if reg == REG_FIFO_FILL && value & FIFO_FLUSH != 0 {
            self.fifo.clear();
            return;
        }
        if reg == REG_MODE_SELECT && value == MODE_OP4_CONTINUOUS_ACTIVE {
            self.fifo.push(self.next);
        }
        if reg == REG_OTP_CMD && value == OTP_CMD_READ {
            let address = self.regs[usize::from(REG_OTP_ADDR)];
            let index = usize::from(address.wrapping_sub(OTP_ADDR_OFFSET));
            self.regs[usize::from(REG_OTP_RD_DATA)] = self.otp[index];
        }
        self.regs[usize::from(reg)] = value;
    }

    /// The next packet of the FIFO; an empty FIFO gives zeros (section 7.2).
    fn pop_packet(&mut self) -> [u8; FIFO_BYTES_PER_PACKET] {
        if self.fifo.is_empty() {
            return [0; FIFO_BYTES_PER_PACKET];
        }
        self.fifo.remove(0)
    }

    fn read(&mut self, reg: u8, out: &mut [u8]) {
        if reg == REG_FIFO_BASE {
            for chunk in out.chunks_exact_mut(FIFO_BYTES_PER_PACKET) {
                let next = self.pop_packet();
                chunk.copy_from_slice(&next);
            }
            return;
        }
        assert_eq!(out.len(), 1, "a burst read of register {reg:#04x}");
        out[0] = match reg {
            REG_DEVICE_ID => {
                self.id_reads += 1;
                if self.id_reads == 1 {
                    0x00
                } else {
                    DEVICE_ID_VALUE
                }
            }
            REG_DEVICE_STATUS => u8::from(!self.sync_hangs),
            REG_FIFO_FILL => self.fifo.len() as u8,
            REG_OTP_STATUS => 0,
            _ => self.regs[usize::from(reg)],
        };
    }
}

impl embedded_hal::spi::ErrorType for Part {
    type Error = core::convert::Infallible;
}

impl SpiDevice for Part {
    fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), Self::Error> {
        let mut read_register = None;
        for operation in operations {
            if let Operation::Write(bytes) = operation {
                read_register = self.serve_write(bytes);
            }
            if let Operation::Read(out) = operation {
                self.read(read_register.expect("a read follows its command"), out);
            }
        }
        Ok(())
    }
}

impl Part {
    /// Serve one write operation: a read command gives its register, a write command writes, and
    /// the frame end is counted.
    fn serve_write(&mut self, bytes: &[u8]) -> Option<u8> {
        if let [CMD_READ, reg] = *bytes {
            return Some(reg);
        }
        if let [CMD_WRITE, reg, value] = *bytes {
            self.write(reg, value);
            return None;
        }
        assert_eq!(bytes, [FRAME_END], "an unknown frame");
        self.frame_ends += 1;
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

fn configured(part: Part) -> Icp201xx<Part> {
    let mut baro = Icp201xx::new(part);
    baro.configure(&mut TotalDelay::default())
        .expect("the model configures");
    baro
}

/// convert() decodes a known FIFO packet to about 101 kPa and 46 °C into the shared
/// [`Barometer`] type.
/// @relation(SPH-LIB-DEV-013, SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn convert_baseline() {
    let raw = [0xCD, 0x8C, 0x01, 0xD4, 0x4A, 0x01];
    let s = convert(&raw);
    assert!(close(s.pressure_pascals, 101_000.0, 200.0));
    assert!(close(s.sensor_temperature_celsius, 46.0, 0.2));
}

/// convert() sign-extends negative 20-bit fields.
/// @relation(SPH-LIB-DEV-013, scope=function, role=Verifies)
#[test]
fn convert_negative_offset() {
    let raw = [0xFF, 0xFF, 0x0F, 0xFF, 0xFF, 0x0F];
    assert_eq!(packet_counts(&raw), [-1, -1]);
    let s = convert(&raw);
    assert!(close(s.pressure_pascals, 70_000.0, 1.0));
    assert!(close(s.sensor_temperature_celsius, 25.0, 0.001));
}

/// The driver reads through the command-framed protocol: a `[0x3C, reg]` write then a data read,
/// each access followed by the frame end.
/// @relation(SPH-LIB-DEV-013, scope=function, role=Verifies)
#[test]
fn read_uses_command_framing_and_frame_end() {
    let expected = [
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![CMD_READ, REG_DEVICE_ID]),
        SpiTx::read_vec(vec![DEVICE_ID_VALUE]),
        SpiTx::transaction_end(),
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![FRAME_END]),
        SpiTx::transaction_end(),
    ];
    let mut baro = Icp201xx::new(SpiMock::new(&expected));
    assert_eq!(baro.read_reg(REG_DEVICE_ID).unwrap(), DEVICE_ID_VALUE);
    baro.release().done();
}

/// `configure` refuses a part with another DEVICE_ID before its first write, and takes the second
/// read of DEVICE_ID.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_another_part_before_a_write() {
    let mut baro = Icp201xx::new(Part::new(VERSION_B2));
    assert_eq!(
        baro.probe(),
        Ok(DEVICE_ID_VALUE),
        "the second read gives the identity"
    );
    let mut baro = Icp201xx::new(IdentityOf(Part::new(VERSION_B2), 0x64));
    assert_eq!(
        baro.configure(&mut TotalDelay::default()),
        Err(Error::Identity(0x64))
    );
    assert!(baro.release().0.writes.is_empty());
}

/// A device that gives a fixed DEVICE_ID and serves each other access with the model.
struct IdentityOf(Part, u8);

impl embedded_hal::spi::ErrorType for IdentityOf {
    type Error = core::convert::Infallible;
}

impl SpiDevice for IdentityOf {
    fn transaction(&mut self, operations: &mut [Operation<'_, u8>]) -> Result<(), Self::Error> {
        let reads_id = operations
            .iter()
            .any(|op| matches!(op, Operation::Write([CMD_READ, REG_DEVICE_ID])));
        self.0.transaction(operations)?;
        for op in operations.iter_mut() {
            if let (true, Operation::Read(out)) = (reads_id, op) {
                out.fill(self.1);
            }
        }
        Ok(())
    }
}

/// A register that does not take its write fails the read-back.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_take_its_write_fails_the_read_back() {
    let mut part = Part::new(VERSION_B2);
    part.stuck = Some(REG_INTERRUPT_MASK);
    let mut baro = Icp201xx::new(part);
    assert_eq!(
        baro.configure(&mut TotalDelay::default()),
        Err(Error::ReadBack {
            register: REG_INTERRUPT_MASK,
            expected: INTERRUPT_MASK_ALL,
            actual: 0x00,
        })
    );
}

/// A TRIM register that does not take the OTP trim fails the read-back of the boot sequence.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_trim_register_that_does_not_take_its_write_fails_the_read_back() {
    let mut part = Part::new(0x00);
    part.stuck = Some(REG_TRIM2_MSB);
    let mut baro = Icp201xx::new(part);
    assert_eq!(
        baro.configure(&mut TotalDelay::default()),
        Err(Error::ReadBack {
            register: REG_TRIM2_MSB,
            expected: 0xDA,
            actual: 0x8A,
        })
    );
}

/// A mode that never synchronises is an error, and the driver does not write MODE_SELECT.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_mode_that_does_not_synchronise_is_an_error() {
    let mut part = Part::new(VERSION_B2);
    part.sync_hangs = true;
    let mut baro = Icp201xx::new(part);
    assert_eq!(
        baro.configure(&mut TotalDelay::default()),
        Err(Error::ModeSyncTimeout)
    );
    assert!(baro.release().writes.is_empty());
}

/// `health` is an error before `configure`, passes after it, and reports a part that a reset put
/// back into standby. It writes nothing.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reports_a_reset_part_with_no_write() {
    let mut baro = Icp201xx::new(Part::new(VERSION_B2));
    assert_eq!(baro.health(), Err(Error::NotConfigured));
    let mut baro = configured(Part::new(VERSION_B2));
    assert_eq!(baro.health(), Ok(()));
    let writes = baro.spi.writes.len();
    baro.spi.regs[usize::from(REG_MODE_SELECT)] = 0;
    assert_eq!(
        baro.health(),
        Err(Error::ConfigurationLost {
            register: REG_MODE_SELECT,
            expected: MODE_OP4_CONTINUOUS_ACTIVE,
            actual: 0,
        })
    );
    assert_eq!(baro.release().writes.len(), writes, "health writes nothing");
}

/// `configure` discards the first sample of the measurement, so the first read finds an empty
/// FIFO; the next packets give their mean once.
/// @relation(SPH-LIB-DEV-034, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn a_read_gives_each_sample_once() {
    let mut baro = configured(Part::new(VERSION_B2));
    assert_eq!(baro.read_fifo(), Ok(None));
    baro.spi
        .fifo
        .push(packet(press_counts(100_000.0), temp_counts(20.0)));
    baro.spi
        .fifo
        .push(packet(press_counts(100_200.0), temp_counts(22.0)));
    let s = baro.read_fifo().expect("a read").expect("a sample");
    assert!(close(s.pressure_pascals, 100_100.0, 1.0));
    assert!(close(s.sensor_temperature_celsius, 21.0, 0.01));
    assert_eq!(baro.read_fifo(), Ok(None));
}

/// A read before `configure` is an error, and a reserved FIFO level is an error.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_refuses_a_reserved_level() {
    let mut baro = Icp201xx::new(Part::new(VERSION_B2));
    assert_eq!(baro.read_fifo(), Err(Error::NotConfigured));
    let mut baro = configured(Part::new(VERSION_B2));
    baro.spi.fifo = vec![packet(0, 0); 17];
    assert_eq!(baro.read_fifo(), Err(Error::FifoLevel(17)));
}

/// A pressure outside 30 kPa to 110 kPa, or a temperature outside -40 °C to 85 °C, is out of range.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_value_outside_the_range_of_the_part_is_out_of_range() {
    let t = temp_counts(25.0);
    for pascals in [29_900.0, 110_100.0] {
        let raw = packet(press_counts(pascals), t);
        assert_eq!(check_packet::<()>(&raw), Err(Error::OutOfRange));
    }
    for celsius in [-40.5, 85.5] {
        let raw = packet(press_counts(100_000.0), temp_counts(celsius));
        assert_eq!(check_packet::<()>(&raw), Err(Error::OutOfRange));
    }
    let raw = packet(press_counts(30_100.0), temp_counts(84.0));
    assert!(check_packet::<()>(&raw).is_ok());
}

/// A count at a limit of the 20-bit format is refused with its channel, and a channel out of
/// range wins over a saturated channel.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_saturated_channel_is_refused_with_its_channel() {
    // The temperature limits are outside the range of the part, so a saturated temperature with an
    // in-range pressure is a saturation; a saturated pressure is outside the range too.
    for limit in [COUNT_MIN, COUNT_MAX] {
        let raw = packet(press_counts(100_000.0), limit);
        assert_eq!(
            check_packet::<()>(&raw),
            Err(Error::Saturated { channels: 0b10 })
        );
        let raw = packet(limit, temp_counts(25.0));
        assert_eq!(
            check_packet::<()>(&raw),
            Err(Error::Saturated { channels: 0b01 })
        );
    }
    let raw = packet(COUNT_MAX, COUNT_MIN);
    assert_eq!(
        check_packet::<()>(&raw),
        Err(Error::Saturated { channels: 0b11 })
    );
    let raw = packet(press_counts(120_000.0), COUNT_MAX);
    assert_eq!(check_packet::<()>(&raw), Err(Error::OutOfRange));
}

/// One saturated packet refuses the whole read with its channels.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_saturated_packet_refuses_the_read() {
    let mut baro = configured(Part::new(VERSION_B2));
    baro.spi
        .fifo
        .push(packet(press_counts(100_000.0), temp_counts(25.0)));
    baro.spi
        .fifo
        .push(packet(press_counts(100_000.0), COUNT_MAX));
    assert_eq!(baro.read_fifo(), Err(Error::Saturated { channels: 0b10 }));
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<()> = Error::Saturated { channels: 1 };
    let others: [Error<()>; 10] = [
        Error::Bus(()),
        Error::Identity(0),
        Error::ModeSyncTimeout,
        Error::OtpTimeout,
        Error::NotReady,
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
        Error::FifoLevel(0),
        Error::OutOfRange,
    ];
    for other in others {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::Identity(_)
            | Error::ModeSyncTimeout
            | Error::OtpTimeout
            | Error::NotReady
            | Error::ReadBack { .. }
            | Error::ConfigurationLost { .. }
            | Error::NotConfigured
            | Error::FifoLevel(_)
            | Error::OutOfRange => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// The registers that the data sheet documents as writable (section 13), except MODE_SELECT,
/// whose values the test checks one by one. The TRIM registers are written only by the boot
/// sequence of a part of version A, with their other bits as read.
const WRITABLE: [Writable; 18] = [
    Writable::free(REG_TRIM1_MSB),
    Writable::free(REG_TRIM2_LSB),
    Writable::free(REG_TRIM2_MSB),
    Writable::fixed(REG_OTP_CFG1, 0xFC, 0x00),
    Writable::free(REG_OTP_MR_LSB),
    Writable::free(REG_OTP_MR_MSB),
    Writable::free(REG_OTP_MRA_LSB),
    Writable::free(REG_OTP_MRA_MSB),
    Writable::free(REG_OTP_MRB_LSB),
    Writable::free(REG_OTP_MRB_MSB),
    Writable::free(REG_OTP_ADDR),
    Writable::fixed(REG_OTP_CMD, 0x80, 0x00),
    Writable::fixed(REG_OTP_DEBUG2, 0x7F, 0x00),
    Writable::free(REG_MASTER_LOCK),
    Writable::fixed(REG_OTP_STATUS2, 0xFE, 0xF0),
    // Bit 7 is reserved with "program to 1".
    Writable::fixed(REG_INTERRUPT_MASK, 0x80, 0x80),
    Writable::free(REG_FIFO_CONFIG),
    Writable::fixed(REG_FIFO_FILL, 0x7F, 0x00),
];

/// Each write of `configure`, for a part of version A and of version B, is to a writable register
/// with its fixed bits at their values, and the TRIM registers keep their other bits.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_reserved_bits_kept() {
    let part = configured(Part::new(VERSION_B2)).release();
    let mode_writes: Vec<(u8, u8)> = part
        .writes
        .iter()
        .copied()
        .filter(|(reg, _)| *reg != REG_MODE_SELECT)
        .collect();
    check_register_writes(&mode_writes, &WRITABLE);
    assert!(!part.writes.iter().any(|(reg, _)| *reg == REG_TRIM1_MSB));

    let part = configured(Part::new(0x00)).release();
    let mode_writes: Vec<(u8, u8)> = part
        .writes
        .iter()
        .copied()
        .filter(|(reg, _)| *reg != REG_MODE_SELECT)
        .collect();
    check_register_writes(&mode_writes, &WRITABLE);
    for (reg, value) in &part.writes {
        if *reg == REG_MODE_SELECT {
            assert!(
                [MODE_STANDBY, MODE_POWER, MODE_OP4_CONTINUOUS_ACTIVE].contains(value),
                "MODE_SELECT = {value:#04x}"
            );
        }
    }
    assert!(part.writes.contains(&(REG_TRIM1_MSB, 0xC0 | 0x15)));
    assert!(part.writes.contains(&(REG_TRIM2_MSB, 0x8A | 0x50)));
    assert!(part.writes.contains(&(REG_TRIM2_LSB, 0x80 | 0x2A)));
    assert_eq!(part.regs[usize::from(REG_OTP_STATUS2)], 0xF1);
    assert_eq!(part.regs[usize::from(REG_OTP_CFG1)], 0x00);
}

/// The driver flushes the FIFO only in standby: the data sheet forbids a change of FIFO_FLUSH
/// during a measurement.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn the_fifo_is_flushed_only_in_standby() {
    let part = configured(Part::new(0x00)).release();
    let mut mode = 0u8;
    for (reg, value) in part.writes {
        if reg == REG_MODE_SELECT {
            mode = value;
        }
        if reg == REG_FIFO_FILL {
            assert_eq!(mode & 0x08, 0, "FIFO_FILL written in continuous mode");
        }
    }
}

/// The boot sequence runs only once after a power-on: a part with BOOT_UP_STATUS set gets no OTP
/// access.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn the_boot_sequence_runs_once() {
    let mut part = Part::new(0x00);
    part.regs[usize::from(REG_OTP_STATUS2)] = 0xF1;
    let part = configured(part).release();
    assert!(!part.writes.iter().any(|(reg, _)| *reg == REG_MASTER_LOCK));
}

/// The waits of `configure` stay inside the worst case of the module documentation.
/// @relation(SPH-LIB-DEV-014, SPH-LIB-DEV-037, scope=function, role=Verifies)
#[test]
fn the_waits_are_inside_the_documented_worst_case() {
    let mut baro = Icp201xx::new(Part::new(0x00));
    let mut delay = TotalDelay::default();
    baro.configure(&mut delay).expect("the model configures");
    assert!(delay.ns <= 362_000_000, "configure waited {} ns", delay.ns);
    assert!(baro.release().frame_ends > 0);
}
