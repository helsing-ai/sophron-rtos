// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use crate::test_bus::{check_register_writes, Writable};
use embedded_hal_mock::eh1::spi::{Mock as SpiMock, Transaction as SpiTx};
use std::collections::BTreeMap;
use std::vec::Vec;

fn close(a: f32, b: f32, eps: f32) -> bool {
    (a - b).abs() <= eps
}

/// A model of the part on the bus. It holds the user bank 0 registers and the indirect registers
/// with their reset values, applies each write, answers each read, and records each write.
struct Part {
    regs: [u8; 128],
    iregs: BTreeMap<u16, u8>,
    ireg_address: u16,
    /// The (register, value) of each user bank 0 write, in bus order. An indirect access is in
    /// `ireg_writes`, not here.
    writes: Vec<(u8, u8)>,
    /// The (address, value) of each indirect register write.
    ireg_writes: Vec<(u16, u8)>,
    /// A register that ignores each write.
    stuck: Option<u8>,
    /// An indirect register that ignores each write.
    stuck_ireg: Option<u16>,
    /// The soft reset never reports its end.
    reset_hangs: bool,
    /// IREG_DONE never sets.
    ireg_hangs: bool,
    /// The FIFO counts that the reads of FIFO_COUNT give, in order; the last one repeats.
    counts: Vec<u16>,
    /// The bytes that a read of FIFO_DATA gives.
    fifo: Vec<u8>,
    /// The number of reads of FIFO_DATA.
    fifo_reads: usize,
}

impl Part {
    fn new() -> Self {
        let mut regs = [0u8; 128];
        regs[usize::from(REG_WHO_AM_I)] = WHO_AM_I_VALUE;
        regs[usize::from(REG_MISC2)] = MISC2_IREG_DONE;
        regs[usize::from(REG_INT1_CONFIG0)] = 0x80;
        regs[usize::from(REG_INT1_CONFIG2)] = 0x04;
        regs[usize::from(REG_ACCEL_CONFIG0)] = 0x06;
        regs[usize::from(REG_GYRO_CONFIG0)] = 0x06;
        regs[usize::from(REG_FIFO_CONFIG2)] = 0x20;
        let iregs = BTreeMap::from([
            (IREG_SMC_CONTROL_0, 0x60),
            (IREG_GYRO_SRC_CTRL, 0x1B),
            (IREG_ACCEL_SRC_CTRL, 0x14),
        ]);
        Self {
            regs,
            iregs,
            ireg_address: 0,
            writes: Vec::new(),
            ireg_writes: Vec::new(),
            stuck: None,
            stuck_ireg: None,
            reset_hangs: false,
            ireg_hangs: false,
            counts: vec![0],
            fifo: Vec::new(),
            fifo_reads: 0,
        }
    }

    fn write(&mut self, bytes: &[u8]) {
        let [register, data @ ..] = bytes else {
            panic!("an empty write");
        };
        if *register == REG_IREG_ADDR_15_8 {
            let [high, low, rest @ ..] = data else {
                panic!("an indirect access without its address");
            };
            self.ireg_address = u16::from_be_bytes([*high, *low]);
            if let [value] = rest {
                self.write_ireg(*value);
            }
            return;
        }
        let [value] = data else {
            panic!("a burst write to register {register:#04x}");
        };
        self.writes.push((*register, *value));
        if self.stuck == Some(*register) {
            return;
        }
        if *register == REG_MISC2 && value & MISC2_SOFT_RESET != 0 {
            let reset = Part::new();
            self.regs = reset.regs;
            self.iregs = reset.iregs;
            if !self.reset_hangs {
                self.regs[usize::from(REG_INT1_STATUS0)] = INT1_STATUS0_RESET_DONE;
            }
            return;
        }
        // The flush bit clears by itself.
        let stored = if *register == REG_FIFO_CONFIG2 {
            value & !FIFO_CONFIG2_FLUSH
        } else {
            *value
        };
        self.regs[usize::from(*register)] = stored;
    }

    fn write_ireg(&mut self, value: u8) {
        self.ireg_writes.push((self.ireg_address, value));
        if self.stuck_ireg != Some(self.ireg_address) {
            self.iregs.insert(self.ireg_address, value);
        }
    }

    /// Serve one write operation: the address of a read, or a register write.
    fn serve_write(&mut self, bytes: &[u8]) -> Option<u8> {
        let first = bytes[0];
        if first & READ != 0 {
            return Some(first & !READ);
        }
        self.write(bytes);
        None
    }

    fn read(&mut self, register: u8, out: &mut [u8]) {
        if register == REG_FIFO_COUNT_0 {
            let count = if self.counts.len() > 1 {
                self.counts.remove(0)
            } else {
                self.counts[0]
            };
            out.copy_from_slice(&count.to_le_bytes());
            return;
        }
        if register == REG_FIFO_DATA {
            self.fifo_reads += 1;
            out.copy_from_slice(&self.fifo[..out.len()]);
            return;
        }
        assert_eq!(out.len(), 1, "a burst read of register {register:#04x}");
        out[0] = match register {
            REG_IREG_DATA => self.iregs.get(&self.ireg_address).copied().unwrap_or(0),
            REG_MISC2 if self.ireg_hangs => 0,
            REG_INT1_STATUS0 => {
                let value = self.regs[usize::from(register)];
                self.regs[usize::from(register)] = 0;
                value
            }
            _ => self.regs[usize::from(register)],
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
                read_register = self.serve_write(bytes).or(read_register);
            }
            if let Operation::Read(out) = operation {
                let register = read_register.expect("a read follows its address");
                self.read(register, out);
            }
        }
        Ok(())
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

/// Configure the model with `watermark`, and give the driver.
fn configured(part: Part, watermark: u16) -> Icm45686<Part> {
    let mut imu = Icm45686::new(part);
    imu.configure_fifo(&mut TotalDelay::default(), watermark)
        .expect("the model configures");
    imu
}

/// Configures the model with `watermark` and gives the user bank 0 writes.
fn writes_with(watermark: u16) -> Vec<(u8, u8)> {
    configured(Part::new(), watermark).release().writes
}

fn position(writes: &[(u8, u8)], write: (u8, u8)) -> usize {
    writes
        .iter()
        .position(|found| *found == write)
        .unwrap_or_else(|| panic!("no write {write:02x?} in {writes:02x?}"))
}

/// A packet with the accel, gyro and timestamp header, the counts of each axis, a temperature
/// byte and a timestamp.
fn packet(accel: [i16; 3], gyro: [i16; 3], dt_us: u16) -> [u8; FIFO_PACKET_LEN] {
    let mut p = [0u8; FIFO_PACKET_LEN];
    p[0] = HEADER_ACCEL_GYRO_TMST;
    for axis in 0..3 {
        p[1 + 2 * axis..3 + 2 * axis].copy_from_slice(&accel[axis].to_le_bytes());
        p[7 + 2 * axis..9 + 2 * axis].copy_from_slice(&gyro[axis].to_le_bytes());
    }
    p[13] = 0x10;
    p[14..16].copy_from_slice(&dt_us.to_le_bytes());
    p
}

/// The driver reads identity through the abstract SpiDevice: one CS-framed transaction of
/// address-write then data-read.
/// @relation(SPH-LIB-DEV-010, scope=function, role=Verifies)
#[test]
fn who_am_i_over_spidevice() {
    let expected = [
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![REG_WHO_AM_I | READ]),
        SpiTx::read_vec(vec![WHO_AM_I_VALUE]),
        SpiTx::transaction_end(),
    ];
    let mut imu = Icm45686::new(SpiMock::new(&expected));
    assert_eq!(imu.who_am_i().unwrap(), WHO_AM_I_VALUE);
    imu.release().done();
}

/// `configure_fifo` refuses a part with another WHO_AM_I before its first write.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_another_part_before_a_write() {
    let mut part = Part::new();
    part.regs[usize::from(REG_WHO_AM_I)] = 0x47;
    let mut imu = Icm45686::new(part);
    assert_eq!(
        imu.configure_fifo(&mut TotalDelay::default(), 0),
        Err(Error::Identity(0x47))
    );
    let part = imu.release();
    assert!(part.writes.is_empty() && part.ireg_writes.is_empty());
}

/// A soft reset that never reports its end gives an error, and the driver writes no
/// configuration after it.
/// @relation(SPH-LIB-DEV-010, scope=function, role=Verifies)
#[test]
fn a_reset_that_does_not_end_is_an_error() {
    let mut part = Part::new();
    part.reset_hangs = true;
    let mut imu = Icm45686::new(part);
    assert_eq!(
        imu.configure_fifo(&mut TotalDelay::default(), 0),
        Err(Error::ResetIncomplete)
    );
    assert_eq!(imu.release().writes, vec![(REG_MISC2, MISC2_SOFT_RESET)]);
}

/// An indirect read whose IREG_DONE never sets gives an error, and the driver writes nothing to
/// the indirect register.
/// @relation(SPH-LIB-DEV-010, scope=function, role=Verifies)
#[test]
fn an_indirect_read_that_does_not_end_is_an_error() {
    let mut part = Part::new();
    part.ireg_hangs = true;
    let mut imu = Icm45686::new(part);
    assert_eq!(
        imu.configure_fifo(&mut TotalDelay::default(), 0),
        Err(Error::IregNotReady)
    );
    assert!(imu.release().ireg_writes.is_empty());
}

/// A user bank 0 register that does not take its write fails the read-back.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn a_register_that_does_not_take_its_write_fails_the_read_back() {
    let mut part = Part::new();
    part.stuck = Some(REG_INT1_CONFIG2);
    let mut imu = Icm45686::new(part);
    assert_eq!(
        imu.configure_fifo(&mut TotalDelay::default(), 0),
        Err(Error::ReadBack {
            register: u16::from(REG_INT1_CONFIG2),
            expected: INT1_PUSH_PULL_PULSE_HIGH,
            actual: 0x04,
        })
    );
}

/// An indirect register that does not take its write fails the read-back, with its 16-bit
/// address.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn an_indirect_register_that_does_not_take_its_write_fails_the_read_back() {
    let mut part = Part::new();
    part.stuck_ireg = Some(IREG_GYRO_SRC_CTRL);
    let mut imu = Icm45686::new(part);
    assert_eq!(
        imu.configure_fifo(&mut TotalDelay::default(), 0),
        Err(Error::ReadBack {
            register: IREG_GYRO_SRC_CTRL,
            expected: 0x5B,
            actual: 0x1B,
        })
    );
}

/// `health` is an error before `configure_fifo`, passes after it, and reports a register that the
/// part lost, for example after a reset. It writes nothing and does not wait.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reports_a_lost_configuration_with_no_write() {
    let mut imu = Icm45686::new(Part::new());
    assert_eq!(imu.health(), Err(Error::NotConfigured));
    let imu = configured(Part::new(), 16);
    let mut part = imu.release();
    let writes = part.writes.len();
    part.regs[usize::from(REG_PWR_MGMT0)] = 0x00;
    let mut imu = Icm45686 {
        spi: part,
        configured: Some(16),
    };
    assert_eq!(
        imu.health(),
        Err(Error::ConfigurationLost {
            register: REG_PWR_MGMT0,
            expected: PWR_MGMT0_LOW_NOISE,
            actual: 0x00,
        })
    );
    imu.spi.regs[usize::from(REG_PWR_MGMT0)] = PWR_MGMT0_LOW_NOISE;
    assert_eq!(imu.health(), Ok(()));
    let part = imu.release();
    assert_eq!(part.writes.len(), writes, "health writes nothing");
    assert!(part.ireg_writes.len() == 3 && part.counts == vec![0]);
}

/// The registers that the data sheet documents as writable, with the reserved bits that the
/// driver writes and their reset values (DS-000577, sections 17.17 to 17.84).
const WRITABLE: [Writable; 17] = [
    Writable::fixed(REG_PWR_MGMT0, 0xF0, 0x00),
    Writable::free(REG_INT1_CONFIG0),
    Writable::fixed(REG_INT1_CONFIG2, 0xF8, 0x00),
    Writable::fixed(REG_ACCEL_CONFIG0, 0x80, 0x00),
    Writable::free(REG_GYRO_CONFIG0),
    // FIFO_DEPTH: 000111 (2 KB) is the recommended value; the others are reserved but 011111.
    Writable::fixed(REG_FIFO_CONFIG0, 0x3F, 0x07),
    Writable::free(REG_FIFO_CONFIG1_0),
    Writable::free(REG_FIFO_CONFIG1_1),
    Writable::fixed(REG_FIFO_CONFIG2, 0x77, 0x20),
    Writable::fixed(REG_FIFO_CONFIG3, 0xC0, 0x00),
    Writable::fixed(REG_FIFO_CONFIG4, 0xC0, 0x00),
    Writable::fixed(REG_TMST_WOM_CONFIG, 0x80, 0x00),
    Writable::fixed(REG_PWR_MGMT_AUX1, 0xFC, 0x00),
    Writable::free(REG_IREG_ADDR_15_8),
    Writable::free(0x7D),
    Writable::free(REG_IREG_DATA),
    Writable::fixed(REG_MISC2, 0xFC, 0x00),
];

/// Each write of the bring-up is to a writable register, with each reserved bit at its reset
/// value. Each indirect write keeps each bit outside its own field as the part held it.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_reserved_bits_kept() {
    for watermark in [0, 16] {
        let part = configured(Part::new(), watermark).release();
        check_register_writes(&part.writes, &WRITABLE);
        assert_eq!(
            part.ireg_writes,
            vec![
                (IREG_SMC_CONTROL_0, 0x60 | SMC_TMST_EN),
                (IREG_GYRO_SRC_CTRL, (0x1B & !GYRO_SRC_CTRL_MASK) | 0x40),
                (IREG_ACCEL_SRC_CTRL, (0x14 & !ACCEL_SRC_CTRL_MASK) | 0x02),
            ]
        );
    }
}

/// The driver turns the AUX1 path off with a 0 in its enable bits, not on.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn the_aux1_path_is_off() {
    let writes = writes_with(0);
    assert!(writes.contains(&(REG_PWR_MGMT_AUX1, 0x00)));
    assert!(!writes.contains(&(REG_PWR_MGMT_AUX1, 0x03)));
}

/// The sensors come on with the last configuration write, so that each field that must not change
/// while a sensor is on changes while both are off.
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn the_sensors_come_on_after_each_other_write() {
    let writes = writes_with(16);
    let on = position(&writes, (REG_PWR_MGMT0, PWR_MGMT0_LOW_NOISE));
    assert_eq!(on, writes.len() - 1);
    let part = configured(Part::new(), 16).release();
    assert_eq!(part.ireg_writes.len(), 3);
}

/// INT1 is push-pull, a pulse and active high, and the driver writes INT1_CONFIG2 while each INT1
/// source is off.
/// @relation(SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn int1_is_a_push_pull_active_high_pulse() {
    let writes = writes_with(0);
    let off = position(&writes, (REG_INT1_CONFIG0, INT1_SOURCES_OFF));
    let pin = position(&writes, (REG_INT1_CONFIG2, 0x01));
    let source = position(&writes, (REG_INT1_CONFIG0, INT1_EN_DRDY));
    assert!(off < pin && pin < source);
}

/// A watermark sets the threshold, low byte first, while the FIFO is in bypass mode, and routes
/// the count at or above it to INT1 in place of data-ready.
/// @relation(SPH-LIB-DEV-011, scope=function, role=Verifies)
#[test]
fn a_watermark_routes_the_fifo_threshold_to_int1() {
    let writes = writes_with(0x0110);
    let bypass = position(&writes, (REG_FIFO_CONFIG0, FIFO_CONFIG0_BYPASS));
    let compare = position(&writes, (REG_FIFO_CONFIG2, FIFO_CONFIG2_VALUE));
    let low = position(&writes, (REG_FIFO_CONFIG1_0, 0x10));
    let high = position(&writes, (REG_FIFO_CONFIG1_1, 0x01));
    let stream = position(&writes, (REG_FIFO_CONFIG0, FIFO_CONFIG0_STREAM));
    assert!(
        bypass < compare && compare < stream,
        "the comparison changes in bypass mode"
    );
    assert!(
        low < high,
        "the low byte comes first; the high byte applies the threshold"
    );
    let source = position(&writes, (REG_INT1_CONFIG0, INT1_EN_FIFO_THS));
    assert!(source > stream);
    assert!(!writes.contains(&(REG_INT1_CONFIG0, INT1_EN_DRDY)));
}

/// Without a watermark, INT1 reports each new sample.
/// @relation(SPH-LIB-DEV-011, scope=function, role=Verifies)
#[test]
fn no_watermark_keeps_data_ready_on_int1() {
    let writes = writes_with(0);
    assert!(writes.contains(&(REG_INT1_CONFIG0, INT1_EN_DRDY)));
    assert!(!writes.contains(&(REG_INT1_CONFIG0, INT1_EN_FIFO_THS)));
    assert!(writes.contains(&(REG_FIFO_CONFIG1_1, 0x00)));
}

/// `configure_fifo` waits at most the 12.15 ms of the module documentation, and `configure` adds
/// the 70 ms of the start-up of the gyro.
/// @relation(SPH-LIB-DEV-037, scope=function, role=Verifies)
#[test]
fn the_waits_are_inside_the_documented_worst_case() {
    let mut imu = Icm45686::new(Part::new());
    let mut delay = TotalDelay::default();
    imu.configure_fifo(&mut delay, 0)
        .expect("the model configures");
    assert!(
        delay.ns <= 12_150_000,
        "configure_fifo waited {} ns",
        delay.ns
    );
    let mut imu = Icm45686::new(Part::new());
    let mut delay = TotalDelay::default();
    imu.configure(&mut delay).expect("the model configures");
    assert!(delay.ns <= 82_150_000, "configure waited {} ns", delay.ns);
    assert!(delay.ns >= 70_000_000, "configure waits the gyro start-up");
}

/// The count comes from the second of two reads, and a read takes one packet less than the count,
/// in one transfer.
/// @relation(SPH-LIB-DEV-034, SPH-LIB-DEV-035, scope=function, role=Verifies)
#[test]
fn a_read_takes_the_complete_packets_of_the_second_count() {
    let mut part = Part::new();
    part.counts = vec![9, 3];
    part.fifo = [packet([1, 2, 3], [4, 5, 6], 625); 4].concat();
    let mut imu = Icm45686::new(part);
    let mut out = [0u8; 4 * FIFO_PACKET_LEN];
    assert_eq!(imu.read_fifo(&mut out), Ok(2));
    let part = imu.release();
    assert_eq!(part.fifo_reads, 1);
    let first: &[u8; FIFO_PACKET_LEN] = out[..FIFO_PACKET_LEN].try_into().unwrap();
    assert_eq!(parse_fifo_packet(first).map(|p| p.dt_us), Ok(625));
}

/// An empty FIFO, and a FIFO with one packet, give no packet and no data read: the read finds no
/// new sample, which is not an error.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_fifo_with_no_complete_packet_gives_none() {
    for count in [0, 1] {
        let mut part = Part::new();
        part.counts = vec![count];
        let mut imu = Icm45686::new(part);
        let mut out = [0u8; 2 * FIFO_PACKET_LEN];
        assert_eq!(imu.read_fifo(&mut out), Ok(0));
        assert_eq!(imu.release().fifo_reads, 0);
    }
}

/// A read takes no more packets than fit in the buffer.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn a_read_takes_no_more_packets_than_fit() {
    let mut part = Part::new();
    part.counts = vec![100];
    part.fifo = vec![0; 3 * FIFO_PACKET_LEN];
    let mut imu = Icm45686::new(part);
    let mut out = [0u8; 3 * FIFO_PACKET_LEN + 5];
    assert_eq!(imu.read_fifo(&mut out), Ok(3));
}

/// A valid packet decodes into the shared [`Imu`] type in its units: 1024 accel counts are 1 g and
/// 8.192 gyro counts are 1 dps. The timestamp is the raw field.
/// @relation(SPH-LIB-DEV-010, SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn a_packet_decodes_into_the_shared_imu_type_in_si_units() {
    let p = packet([0, 0, 1024], [8192, 0, -8192], 625);
    let pkt = parse_fifo_packet(&p).expect("a valid packet");
    assert!(close(pkt.imu.acceleration_m_s2[2], G_TO_M_S2, 1e-4));
    assert!(close(pkt.imu.acceleration_m_s2[0], 0.0, 1e-6));
    assert!(close(pkt.imu.rotation_rad_s[0], 1000.0 * DEG_TO_RAD, 1e-4));
    assert!(close(pkt.imu.rotation_rad_s[2], -1000.0 * DEG_TO_RAD, 1e-4));
    assert_eq!(pkt.dt_us, 625);
}

/// The axes keep the order X, Y, Z of the part and their sign.
/// @relation(SPH-LIB-DEV-041, scope=function, role=Verifies)
#[test]
fn the_axes_keep_their_order_and_sign() {
    let p = packet([100, -200, 300], [-400, 500, -600], 0);
    let imu = parse_fifo_packet(&p).expect("a valid packet").imu;
    let accel = imu
        .acceleration_m_s2
        .map(|a| a * ACCEL_LSB_PER_G / G_TO_M_S2);
    let gyro = imu
        .rotation_rad_s
        .map(|g| g * GYRO_LSB_PER_DPS / DEG_TO_RAD);
    for (value, count) in accel.iter().zip([100.0, -200.0, 300.0]) {
        assert!(close(*value, count, 1e-2));
    }
    for (value, count) in gyro.iter().zip([-400.0, 500.0, -600.0]) {
        assert!(close(*value, count, 1e-2));
    }
}

/// A packet whose header is not the accel, gyro and timestamp header is refused; the two rate
/// change flags are free.
/// @relation(SPH-LIB-DEV-010, scope=function, role=Verifies)
#[test]
fn a_packet_with_another_header_is_refused() {
    let mut p = packet([0; 3], [0; 3], 0);
    for header in [0x00, 0xFF, 0x60, 0x78, 0xE8] {
        p[0] = header;
        assert_eq!(
            parse_fifo_packet(&p),
            Err(PacketError::InvalidHeader(header))
        );
    }
    p[0] = 0x6B;
    assert!(parse_fifo_packet(&p).is_ok());
}

/// The invalid code -32768 on an axis is outside the valid range, not a measurement.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn the_invalid_code_is_out_of_range() {
    let p = packet([0; 3], [i16::MIN, i16::MIN, i16::MIN], 0);
    assert_eq!(parse_fifo_packet(&p), Err(PacketError::OutOfRange));
    let p = packet([0, -32767, 0], [0; 3], 0);
    assert_eq!(parse_fifo_packet(&p), Err(PacketError::OutOfRange));
}

/// A count at an end of the valid range is refused with the mask of each saturated axis, and an
/// axis out of range wins over a saturated one.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn a_saturated_axis_is_refused_with_its_channel() {
    for axis in 0..6 {
        for limit in [COUNT_VALID_MIN, COUNT_MAX] {
            let mut counts = [10i16; 6];
            counts[axis] = limit;
            let [ax, ay, az, gx, gy, gz] = counts;
            let p = packet([ax, ay, az], [gx, gy, gz], 0);
            assert_eq!(
                parse_fifo_packet(&p),
                Err(PacketError::Saturated {
                    channels: 1 << axis
                })
            );
        }
    }
    let p = packet([COUNT_MAX, 0, COUNT_VALID_MIN], [0, COUNT_MAX, 0], 0);
    assert_eq!(
        parse_fifo_packet(&p),
        Err(PacketError::Saturated {
            channels: 0b01_0101
        })
    );
    let p = packet([COUNT_MAX, 0, 0], [i16::MIN, 0, 0], 0);
    assert_eq!(parse_fifo_packet(&p), Err(PacketError::OutOfRange));
    let p = packet([COUNT_MAX - 1, COUNT_VALID_MIN + 1, 0], [0; 3], 0);
    assert!(parse_fifo_packet(&p).is_ok());
}

/// The saturation error differs from each other error of a packet.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated = PacketError::Saturated { channels: 1 };
    for other in [PacketError::InvalidHeader(0), PacketError::OutOfRange] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            PacketError::InvalidHeader(_) | PacketError::OutOfRange => {
                assert_ne!(saturated, other)
            }
            PacketError::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}
