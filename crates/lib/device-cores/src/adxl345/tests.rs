// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
use super::*;
use embedded_hal::spi::{ErrorKind, ErrorType};
use embedded_hal_mock::eh1::delay::NoopDelay;
use embedded_hal_mock::eh1::spi::{Mock as SpiMock, Transaction as SpiTx};

fn read_tx(cmd: u8, data: Vec<u8>) -> Vec<SpiTx<u8>> {
    vec![
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![cmd]),
        SpiTx::read_vec(data),
        SpiTx::transaction_end(),
    ]
}

fn write_tx(reg: u8, value: u8) -> Vec<SpiTx<u8>> {
    vec![
        SpiTx::transaction_start(),
        SpiTx::write_vec(vec![reg, value]),
        SpiTx::transaction_end(),
    ]
}

fn write_config_tx() -> Vec<SpiTx<u8>> {
    write_config_with_int_tx(0x00, 0x00)
}

/// The configuration writes, with the values of INT_MAP and INT_ENABLE.
fn write_config_with_int_tx(map: u8, enable: u8) -> Vec<SpiTx<u8>> {
    [
        write_tx(0x2D, 0x08),
        write_tx(0x31, 0x0B),
        write_tx(0x2C, 0x0E),
        write_tx(0x2F, map),
        write_tx(0x2E, enable),
    ]
    .concat()
}

fn readback_tx() -> Vec<SpiTx<u8>> {
    readback_with_int_tx(0x00, 0x00)
}

/// The read-backs of the configuration, with the values of INT_MAP and INT_ENABLE.
fn readback_with_int_tx(map: u8, enable: u8) -> Vec<SpiTx<u8>> {
    [
        read_tx(0xAD, vec![0x08]),
        read_tx(0xB1, vec![0x0B]),
        read_tx(0xAC, vec![0x0E]),
        read_tx(0xAF, vec![map]),
        read_tx(0xAE, vec![enable]),
    ]
    .concat()
}

/// The writes and the read-backs that follow a correct DEVID.
fn config_tx() -> Vec<SpiTx<u8>> {
    [write_config_tx(), readback_tx()].concat()
}

fn configure_tx() -> Vec<SpiTx<u8>> {
    [read_tx(0x80, vec![0xE5]), config_tx()].concat()
}

fn ready_tx() -> Vec<SpiTx<u8>> {
    read_tx(0xB0, vec![0x80])
}

/// The probe reads DEVID with the read bit set and returns the value.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn probe_reads_devid_with_read_bit() {
    let mut spi = SpiMock::new(&read_tx(0x80, vec![0xE5]));
    let mut dev = Adxl345::new(spi.clone());
    assert_eq!(dev.probe().expect("probe"), DEVICE_ID_VALUE);
    spi.done();
}

/// The configure sequence checks DEVID, writes POWER_CTL, DATA_FORMAT and BW_RATE in order with
/// the firmware values, and reads each back.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn configure_writes_registers_in_firmware_order() {
    let mut spi = SpiMock::new(&configure_tx());
    let mut dev = Adxl345::new(spi.clone());
    dev.configure(&mut NoopDelay::new()).expect("configure");
    spi.done();
}

/// The sample read is one burst with command byte 0x32 | 0xC0, and the result is decoded.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn read_sample_uses_multi_byte_framing() {
    let tx = [ready_tx(), read_tx(0xF2, vec![1, 0, 2, 0, 3, 0])].concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    let s = dev.read_sample().expect("read").expect("a new sample");
    assert_eq!(s.acceleration_m_s2[0], SCALE_MPS2_PER_COUNT);
    assert_eq!(s.acceleration_m_s2[1], 2.0 * SCALE_MPS2_PER_COUNT);
    assert_eq!(s.acceleration_m_s2[2], 3.0 * SCALE_MPS2_PER_COUNT);
    spi.done();
}

/// Decode of the known vector (-42, 130, 192) matches the C++ driver test within 0.0001.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn decode_known_vector_with_negative_axis() {
    let raw = [
        (-42i16).to_le_bytes()[0],
        (-42i16).to_le_bytes()[1],
        130,
        0,
        192,
        0,
    ];
    let s = decode(&raw);
    assert!((s.acceleration_m_s2[0] - (-42.0 * 0.038246)).abs() < 0.0001);
    assert!((s.acceleration_m_s2[1] - 130.0 * 0.038246).abs() < 0.0001);
    assert!((s.acceleration_m_s2[2] - 192.0 * 0.038246).abs() < 0.0001);
    assert!(s.acceleration_m_s2[0] < 0.0);
}

/// Decode reads each axis as little-endian, in the order X, Y, Z.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn decode_is_little_endian_in_xyz_order() {
    let s = decode(&[0x00, 0x01, 0x01, 0x00, 0x00, 0x00]);
    assert_eq!(s.acceleration_m_s2[0], 256.0 * SCALE_MPS2_PER_COUNT);
    assert_eq!(s.acceleration_m_s2[1], SCALE_MPS2_PER_COUNT);
    assert_eq!(s.acceleration_m_s2[2], 0.0);
}

/// Decode of the extremes gives the exact count times the scale, with the correct sign.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn decode_handles_extreme_counts() {
    let s = decode(&[0xFF, 0x7F, 0x00, 0x80, 0xFF, 0xFF]);
    assert_eq!(s.acceleration_m_s2[0], 32767.0 * SCALE_MPS2_PER_COUNT);
    assert_eq!(s.acceleration_m_s2[1], -32768.0 * SCALE_MPS2_PER_COUNT);
    assert_eq!(s.acceleration_m_s2[2], -SCALE_MPS2_PER_COUNT);
}

/// Bring-up reads DEVID, then configures, and waits once for power-up.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn bring_up_configures_after_correct_devid() {
    let tx = [read_tx(0x80, vec![0xE5]), config_tx()].concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    dev.bring_up(&mut NoopDelay::new()).expect("bring up");
    spi.done();
}

/// Bring-up retries a wrong DEVID and succeeds when a later try is correct.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn bring_up_retries_wrong_devid_then_succeeds() {
    let tx = [
        read_tx(0x80, vec![0x00]),
        read_tx(0x80, vec![0xFF]),
        read_tx(0x80, vec![0xE5]),
        config_tx(),
    ]
    .concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    dev.bring_up(&mut NoopDelay::new()).expect("bring up");
    spi.done();
}

/// Bring-up stops after the bound and refuses a device with another DEVID, with no write.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn bring_up_refuses_wrong_device_after_bounded_tries() {
    let tx: Vec<SpiTx<u8>> = (0..DEVICE_ID_TRIES)
        .flat_map(|_| read_tx(0x80, vec![0x12]))
        .collect();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    let err = dev
        .bring_up(&mut NoopDelay::new())
        .expect_err("must refuse");
    assert_eq!(err, Error::WrongDevice(0x12));
    spi.done();
}

/// Each wait of bring-up comes from the caller's delay: power-up, then one wait per retry.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn bring_up_waits_through_the_caller_delay() {
    struct Count(u64);
    impl DelayNs for Count {
        fn delay_ns(&mut self, ns: u32) {
            self.0 += u64::from(ns);
        }
    }
    let tx: Vec<SpiTx<u8>> = (0..DEVICE_ID_TRIES)
        .flat_map(|_| read_tx(0x80, vec![0x00]))
        .collect();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    let mut delay = Count(0);
    let _ = dev.bring_up(&mut delay);
    let expected_ms = u64::from(POWER_UP_DELAY_MS)
        + u64::from(DEVICE_ID_TRIES - 1) * u64::from(DEVICE_ID_RETRY_DELAY_MS);
    assert_eq!(delay.0, expected_ms * 1_000_000);
    spi.done();
}

/// A `SpiDevice` that fails every transaction and counts the attempts.
struct Failing {
    calls: u32,
}

impl ErrorType for Failing {
    type Error = ErrorKind;
}

impl SpiDevice for Failing {
    fn transaction(&mut self, _ops: &mut [Operation<'_, u8>]) -> Result<(), ErrorKind> {
        self.calls += 1;
        Err(ErrorKind::Other)
    }
}

/// A bus error during the DEVID read ends bring-up at once and is not read as a value.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn bring_up_reports_bus_error_without_retry() {
    let mut dev = Adxl345::new(Failing { calls: 0 });
    let err = dev.bring_up(&mut NoopDelay::new()).expect_err("bus error");
    assert_eq!(err, Error::Bus(ErrorKind::Other));
    assert_eq!(dev.release().calls, 1);
}

/// A bus error during the burst read is returned, not decoded as zero.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn read_sample_returns_bus_error() {
    let mut dev = Adxl345::new(Failing { calls: 0 });
    assert_eq!(dev.read_sample(), Err(Error::Bus(ErrorKind::Other)));
}

/// A bus error in a configuration write is returned and the later writes do not happen.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn configure_stops_at_first_bus_error() {
    let mut dev = Adxl345::new(Failing { calls: 0 });
    assert_eq!(
        dev.configure(&mut NoopDelay::new()),
        Err(Error::Bus(ErrorKind::Other))
    );
    assert_eq!(dev.release().calls, 1);
}

/// A bus error during the probe is returned.
/// @relation(SPH-LIB-DEV-029, scope=function, role=Verifies)
#[test]
fn probe_returns_bus_error() {
    let mut dev = Adxl345::new(Failing { calls: 0 });
    assert_eq!(dev.probe(), Err(Error::Bus(ErrorKind::Other)));
}

/// `configure` refuses a part with another DEVID and writes nothing.
/// @relation(SPH-LIB-DEV-031, scope=function, role=Verifies)
#[test]
fn configure_refuses_wrong_device_without_writing() {
    let mut spi = SpiMock::new(&read_tx(0x80, vec![0x12]));
    let mut dev = Adxl345::new(spi.clone());
    let err = dev
        .configure(&mut NoopDelay::new())
        .expect_err("must refuse");
    assert_eq!(err, Error::WrongDevice(0x12));
    spi.done();
}

/// `configure` refuses a register that does not read back, and names the register.
/// @relation(SPH-LIB-DEV-032, scope=function, role=Verifies)
#[test]
fn configure_refuses_register_that_does_not_read_back() {
    let tx = [
        read_tx(0x80, vec![0xE5]),
        write_config_tx(),
        read_tx(0xAD, vec![0x08]),
        read_tx(0xB1, vec![0x00]),
    ]
    .concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    let err = dev
        .configure(&mut NoopDelay::new())
        .expect_err("must refuse");
    assert_eq!(
        err,
        Error::Readback {
            register: 0x31,
            expected: 0x0B,
            actual: 0x00
        }
    );
    spi.done();
}

/// `health` reads the three registers, writes nothing, and passes when they hold the values that
/// `configure` wrote.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_passes_when_configuration_holds() {
    let tx = [configure_tx(), readback_tx()].concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    dev.configure(&mut NoopDelay::new()).expect("configure");
    dev.health().expect("health");
    spi.done();
}

/// `health` finds a register that changed, for example after a reset of the part.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_reports_a_changed_register() {
    let tx = [configure_tx(), read_tx(0xAD, vec![0x00])].concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    dev.configure(&mut NoopDelay::new()).expect("configure");
    assert_eq!(
        dev.health(),
        Err(Error::ConfigurationLost {
            register: 0x2D,
            expected: 0x08,
            actual: 0x00
        })
    );
    spi.done();
}

/// `health` before `configure` reports an error and does no bus traffic.
/// @relation(SPH-LIB-DEV-033, scope=function, role=Verifies)
#[test]
fn health_before_configure_is_refused() {
    let mut dev = Adxl345::new(Failing { calls: 0 });
    assert_eq!(dev.health(), Err(Error::NotConfigured));
    assert_eq!(dev.release().calls, 0);
}

/// A read with DATA_READY clear gives `None` and does not read the data registers.
/// @relation(SPH-LIB-DEV-034, scope=function, role=Verifies)
#[test]
fn read_sample_gives_none_when_data_ready_is_clear() {
    let mut spi = SpiMock::new(&read_tx(0xB0, vec![0x7F]));
    let mut dev = Adxl345::new(spi.clone());
    assert_eq!(dev.read_sample(), Ok(None));
    spi.done();
}

/// A sample with a count above the range of the configuration is refused.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn read_sample_refuses_count_above_range() {
    let high = (COUNT_MAX + 1).to_le_bytes();
    let tx = [
        ready_tx(),
        read_tx(0xF2, vec![0, 0, high[0], high[1], 0, 0]),
    ]
    .concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    assert_eq!(dev.read_sample(), Err(Error::OutOfRange));
    spi.done();
}

/// A sample with a count below the range of the configuration is refused, and the range limits
/// are accepted.
/// @relation(SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn range_check_accepts_limits_and_refuses_beyond() {
    let pack = |x: i16| {
        let b = x.to_le_bytes();
        [b[0], b[1], 0, 0, 0, 0]
    };
    assert!(counts_in_range(&pack(COUNT_MIN)));
    assert!(counts_in_range(&pack(COUNT_MAX)));
    assert!(!counts_in_range(&pack(COUNT_MIN - 1)));
    assert!(!counts_in_range(&pack(i16::MIN)));
}

/// A count at a limit of the 13-bit format, -4096 or 4095, gives the saturation error with the bit
/// of that axis, and one count inside each limit is a measurement.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn read_sample_refuses_a_count_at_a_format_limit_and_names_it() {
    for axis in 0..3 {
        for limit in [COUNT_MIN, COUNT_MAX] {
            let mut data = vec![0u8; 6];
            data[axis * 2..axis * 2 + 2].copy_from_slice(&limit.to_le_bytes());
            let tx = [ready_tx(), read_tx(0xF2, data)].concat();
            let mut spi = SpiMock::new(&tx);
            let mut dev = Adxl345::new(spi.clone());
            assert_eq!(
                dev.read_sample(),
                Err(Error::Saturated {
                    channels: 1 << axis
                }),
                "axis {axis} at {limit}"
            );
            spi.done();
        }
    }
    let pack = |x: i16, y: i16| {
        let (bx, by) = (x.to_le_bytes(), y.to_le_bytes());
        [bx[0], bx[1], by[0], by[1], 0, 0]
    };
    assert_eq!(saturated_axes(&pack(COUNT_MIN + 1, COUNT_MAX - 1)), 0);
    assert_eq!(saturated_axes(&pack(COUNT_MIN, COUNT_MAX)), 0b011);
}

/// A count outside the format is a fault, not a saturation, also when another axis is saturated.
/// @relation(SPH-LIB-DEV-062, SPH-LIB-DEV-036, scope=function, role=Verifies)
#[test]
fn a_count_outside_the_format_wins_over_a_saturated_axis() {
    let (max, beyond) = (COUNT_MAX.to_le_bytes(), (COUNT_MAX + 1).to_le_bytes());
    let tx = [
        ready_tx(),
        read_tx(0xF2, vec![max[0], max[1], beyond[0], beyond[1], 0, 0]),
    ]
    .concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    assert_eq!(dev.read_sample(), Err(Error::OutOfRange));
    spi.done();
}

/// The saturation error differs from each other error of the driver.
/// @relation(SPH-LIB-DEV-062, scope=function, role=Verifies)
#[test]
fn the_saturation_error_differs_from_each_other_error() {
    let saturated: Error<ErrorKind> = Error::Saturated { channels: 1 };
    for other in [
        Error::Bus(ErrorKind::Other),
        Error::WrongDevice(0),
        Error::Readback {
            register: 0,
            expected: 0,
            actual: 1,
        },
        Error::ConfigurationLost {
            register: 0,
            expected: 0,
            actual: 1,
        },
        Error::NotConfigured,
        Error::OutOfRange,
        Error::NotReady,
        Error::SelfTestFailed,
    ] {
        // An exhaustive match: a new variant fails to compile until this test names it.
        match other {
            Error::Bus(_)
            | Error::WrongDevice(_)
            | Error::Readback { .. }
            | Error::ConfigurationLost { .. }
            | Error::NotConfigured
            | Error::OutOfRange
            | Error::NotReady
            | Error::SelfTestFailed => assert_ne!(saturated, other),
            Error::Saturated { .. } => panic!("the list holds no saturation"),
        }
    }
}

/// One sample of the self-test: DATA_READY at the first status read, then the data.
fn sample_tx(x: i16, y: i16, z: i16) -> Vec<SpiTx<u8>> {
    let mut data = Vec::new();
    for count in [x, y, z] {
        data.extend_from_slice(&count.to_le_bytes());
    }
    [ready_tx(), read_tx(0xF2, data)].concat()
}

/// The transactions of a self-test with the averages `off` and `on`, which ends with the restore
/// of DATA_FORMAT, the read-back and the four discarded samples.
fn self_test_tx(off: [i16; 3], on: [i16; 3]) -> Vec<SpiTx<u8>> {
    let mut tx = Vec::new();
    for _ in 0..10 {
        tx.extend(sample_tx(off[0], off[1], off[2]));
    }
    tx.extend(write_tx(0x31, 0x8B));
    for _ in 0..4 {
        tx.extend(sample_tx(0, 0, 0));
    }
    for _ in 0..10 {
        tx.extend(sample_tx(on[0], on[1], on[2]));
    }
    tx.extend(write_tx(0x31, 0x0B));
    tx.extend(readback_tx());
    for _ in 0..4 {
        tx.extend(sample_tx(0, 0, 0));
    }
    tx
}

/// `self_test` passes when the change of each axis is inside table 12, and restores DATA_FORMAT.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_passes_inside_the_limits_and_restores_the_configuration() {
    let tx = [
        configure_tx(),
        self_test_tx([10, -20, 250], [60, -560, 325]),
    ]
    .concat();
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    dev.configure(&mut NoopDelay::new()).expect("configure");
    dev.self_test(&mut NoopDelay::new())
        .expect("self-test passes");
    spi.done();
}

/// `self_test` fails when the change of one axis is one count outside its limit, on each side,
/// and restores DATA_FORMAT.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_fails_outside_the_limits_and_restores_the_configuration() {
    for on in [[49, -100, 100], [100, -541, 100], [100, -100, 876]] {
        let tx = [configure_tx(), self_test_tx([0, 0, 0], on)].concat();
        let mut spi = SpiMock::new(&tx);
        let mut dev = Adxl345::new(spi.clone());
        dev.configure(&mut NoopDelay::new()).expect("configure");
        assert_eq!(
            dev.self_test(&mut NoopDelay::new()),
            Err(Error::SelfTestFailed),
            "change {on:?}"
        );
        spi.done();
    }
}

/// The self-test limits include their end values.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_limits_include_the_end_values() {
    assert!(self_test_passes([0, 0, 0], [50, -540, 75]));
    assert!(self_test_passes([0, 0, 0], [540, -50, 875]));
    assert!(!self_test_passes([0, 0, 0], [541, -50, 875]));
    assert!(!self_test_passes([0, 0, 0], [50, -49, 875]));
    assert!(!self_test_passes([0, 0, 0], [50, -50, 74]));
}

/// `self_test` gives `NotReady` when DATA_READY does not come in five status reads, with a wait of
/// 1 ms before each, and restores DATA_FORMAT.
/// @relation(SPH-LIB-DEV-059, SPH-LIB-DEV-014, scope=function, role=Verifies)
#[test]
fn self_test_gives_not_ready_after_the_bounded_status_reads() {
    struct Count(u64);
    impl DelayNs for Count {
        fn delay_ns(&mut self, ns: u32) {
            self.0 += u64::from(ns);
        }
    }
    let mut tx = configure_tx();
    for _ in 0..5 {
        tx.extend(read_tx(0xB0, vec![0x00]));
    }
    tx.extend(write_tx(0x31, 0x0B));
    tx.extend(readback_tx());
    tx.extend(read_tx(0xB0, vec![0x00]));
    for _ in 0..4 {
        tx.extend(read_tx(0xB0, vec![0x00]));
    }
    let mut spi = SpiMock::new(&tx);
    let mut dev = Adxl345::new(spi.clone());
    dev.configure(&mut NoopDelay::new()).expect("configure");
    let mut delay = Count(0);
    assert_eq!(dev.self_test(&mut delay), Err(Error::NotReady));
    assert_eq!(delay.0, 10 * 1_000_000);
    spi.done();
}

/// `self_test` before `configure` gives `NotConfigured`, with no bus traffic.
/// @relation(SPH-LIB-DEV-059, scope=function, role=Verifies)
#[test]
fn self_test_before_configure_is_refused() {
    let mut dev = Adxl345::new(Failing { calls: 0 });
    assert_eq!(
        dev.self_test(&mut NoopDelay::new()),
        Err(Error::NotConfigured)
    );
    assert_eq!(dev.release().calls, 0);
}

/// With a DATA_READY pin, `configure` maps DATA_READY to that pin, enables it, keeps INT_INVERT
/// clear so that the pin is active high, and reads each register back.
/// @relation(SPH-LIB-DEV-055, scope=function, role=Verifies)
#[test]
fn configure_puts_data_ready_on_the_chosen_pin_active_high() {
    for (pin, map) in [(DataReadyPin::Int1, 0x00), (DataReadyPin::Int2, 0x80)] {
        let tx = [
            read_tx(0x80, vec![0xE5]),
            write_config_with_int_tx(map, 0x80),
            readback_with_int_tx(map, 0x80),
        ]
        .concat();
        let mut spi = SpiMock::new(&tx);
        let mut dev = Adxl345::with_data_ready(spi.clone(), pin);
        dev.configure(&mut NoopDelay::new()).expect("configure");
        spi.done();
    }
    assert_eq!(DATA_FORMAT_FULL_RES_16G & 0x20, 0, "INT_INVERT is clear");
}

/// `configure`, with and without a DATA_READY pin, and `self_test` write only registers that the
/// data sheet documents as R/W, with the fixed bits at zero (table 16, pages 16 and 17).
/// @relation(SPH-LIB-DEV-063, scope=function, role=Verifies)
#[test]
fn each_write_is_to_a_writable_register_with_its_fixed_bits() {
    use crate::test_bus::{check_register_writes, RecordingSpi, Writable};
    let writable = [
        Writable::fixed(0x2C, 0xE0, 0x00),
        Writable::fixed(0x2D, 0xC0, 0x00),
        Writable::free(0x2E),
        Writable::free(0x2F),
        Writable::fixed(0x31, 0x10, 0x00),
    ];
    let tx = [
        read_tx(0x80, vec![0xE5]),
        write_config_with_int_tx(0x80, 0x80),
        readback_with_int_tx(0x80, 0x80),
    ]
    .concat();
    let mut dev =
        Adxl345::with_data_ready(RecordingSpi::new(SpiMock::new(&tx)), DataReadyPin::Int2);
    dev.configure(&mut NoopDelay::new()).expect("configure");
    let mut bus = dev.release();
    check_register_writes(&bus.register_writes(READ_BIT), &writable);
    bus.inner.done();

    let tx = [configure_tx(), self_test_tx([0, 0, 0], [100, -100, 100])].concat();
    let mut dev = Adxl345::new(RecordingSpi::new(SpiMock::new(&tx)));
    dev.configure(&mut NoopDelay::new()).expect("configure");
    dev.self_test(&mut NoopDelay::new())
        .expect("self-test passes");
    let mut bus = dev.release();
    check_register_writes(&bus.register_writes(READ_BIT), &writable);
    bus.inner.done();
}

/// The decode gives the shared accelerometer type, in metres per second squared.
/// @relation(SPH-LIB-DEV-040, scope=function, role=Verifies)
#[test]
fn decode_gives_shared_accelerometer_in_metres_per_second_squared() {
    let s: Accelerometer = decode(&[0x00, 0x01, 0x00, 0x00, 0x00, 0x00]);
    assert_eq!(s.acceleration_m_s2[0], 256.0 * SCALE_MPS2_PER_COUNT);
}

/// `configure` and `self_test` write none of OFSX, OFSY and OFSZ (0x1E to 0x20), the user offset
/// registers of the part, and the decode is the count times the scale of the data sheet, with no
/// offset.
/// @relation(SPH-LIB-DEV-058, scope=function, role=Verifies)
#[test]
fn no_user_offset_register_is_written_and_no_offset_is_applied() {
    use crate::test_bus::RecordingSpi;
    let tx = [configure_tx(), self_test_tx([0, 0, 0], [100, -100, 100])].concat();
    let mut dev = Adxl345::new(RecordingSpi::new(SpiMock::new(&tx)));
    dev.configure(&mut NoopDelay::new()).expect("configure");
    dev.self_test(&mut NoopDelay::new())
        .expect("self-test passes");
    let mut bus = dev.release();
    let writes = bus.register_writes(READ_BIT);
    assert!(!writes.is_empty());
    assert!(writes.iter().all(|(reg, _)| !(0x1E..=0x20).contains(reg)));
    bus.inner.done();
    let s = decode(&[0x10, 0x00, 0xF0, 0xFF, 0x00, 0x00]);
    assert_eq!(s.acceleration_m_s2[0], 16.0 * SCALE_MPS2_PER_COUNT);
    assert_eq!(s.acceleration_m_s2[1], -16.0 * SCALE_MPS2_PER_COUNT);
    assert_eq!(s.acceleration_m_s2[2], 0.0);
}
