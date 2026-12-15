// @relation(DEMO-U5-IOT-007, SPH-CHIP-U5-026, BOARD-U5-IOT-008, BOARD-U5-IOT-009, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `sensors` of the B-U585I-IOT02A demonstration, a safety task (DEMO-U5-IOT-007). It owns I2C2
//! and the data-ready lines of the IMU, the magnetometer and the barometer. It runs I2C2 at 400 kHz,
//! configures the ISM330DHCX, the IIS2MDC, the LPS22HH and the HTS221, and runs the self-test of the
//! IMU and of the magnetometer. It then reads each part with a data-ready line on an edge of the
//! line, or when the line gave no edge for two sample periods, and the HTS221 on its timer. It writes
//! the latest sample and the counts of each part to the `readings` cell, and reports its health to
//! the health task one time each second.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

/// The image; it exists for the target only.
#[cfg(target_os = "none")]
mod image {
    #[allow(
        dead_code,
        reason = "the declarations of the whole system; each task uses part"
    )]
    mod declarations {
        include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
    }
    use declarations::*;
    include!(concat!(env!("OUT_DIR"), "/start_sensors.rs"));

    use core::cell::RefCell;
    use hs_sophron_demo_b_u585i_iot02a::health::{Failure, Part, Report};
    use hs_sophron_demo_b_u585i_iot02a::outcome::{ErrorKind, Outcome, outcome_of};
    use hs_sophron_demo_b_u585i_iot02a::pace::Pace;
    use hs_sophron_demo_b_u585i_iot02a::samples::Readings;
    use hs_sophron_demo_b_u585i_iot02a::shared::SharedI2c;
    use hs_sophron_device_cores::health::Health;
    use hs_sophron_device_cores::sensor::Sensor;
    use hs_sophron_device_cores::{hts221, iis2mdc, ism330dhcx, lps22hh};
    use hs_sophron_safe_io::delay::TimerDelay;
    use hs_sophron_stm32_i2c::{I2cBus, Timing};
    use hs_sophron_task::{Received, Start, Sys, Task, Timer};

    /// The bus of the task: the driver on the handle of I2C2.
    type Bus = I2cBus<hs_sophron_task_rt::Region>;
    /// A handle of the bus for one driver.
    type Handle<'bus> = SharedI2c<'bus, Bus>;

    /// 400 kHz from the kernel clock of 16 MHz (SPH-CHIP-U5-026): RM0456 table 664.
    const FAST_MODE: Timing = Timing {
        prescaler: 1,
        scl_delay: 3,
        sda_delay: 2,
        scl_high: 3,
        scl_low: 9,
    };

    /// The period of the loop: the hygrometer and the quiet lines are checked each period.
    const PERIOD_US: u64 = 10_000;
    /// The sample periods of the parts with a data-ready line, from the data rates of their
    /// drivers: 104 Hz, 100 Hz and 25 Hz.
    const IMU_PERIOD_US: u64 = 9_616;
    const FIELD_PERIOD_US: u64 = 10_000;
    const PRESSURE_PERIOD_US: u64 = 40_000;
    /// A quarter of the sample period of the HTS221 at 1 Hz. The HTS221 has no line, so its pace
    /// reads it each two of these periods: two reads in each sample period, so no sample is lost.
    const HUMIDITY_PERIOD_US: u64 = 250_000;
    /// The time between two health reports.
    const HEALTH_US: u64 = 1_000_000;

    /// The four drivers of the bus.
    struct Parts<'bus> {
        imu: ism330dhcx::Ism330dhcx<Handle<'bus>>,
        field: iis2mdc::Iis2mdc<Handle<'bus>>,
        pressure: lps22hh::Lps22hh<Handle<'bus>>,
        humidity: hts221::Hts221<Handle<'bus>>,
    }

    /// When each part is read.
    struct Paces {
        imu: Pace,
        field: Pace,
        pressure: Pace,
        humidity: Pace,
    }

    /// What the reads give: the readings that the task publishes, and the first failure of the
    /// period of the health report.
    #[derive(Default)]
    struct Results {
        readings: Readings,
        report: Report,
    }

    pub struct Sensors;

    impl Task for Sensors {
        type Handles = hs_sophron_task_rt::TaskHandles<SensorsHandles, SensorsPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<SensorsHandles, SensorsPeripherals>,
        ) {
            run_sensors(sys, start, timer, handles)
        }
    }

    /// The body of [`Sensors`].
    fn run_sensors<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        handles: hs_sophron_task_rt::TaskHandles<SensorsHandles, SensorsPeripherals>,
    ) {
        let mut cells = handles.cells;
        let devices = handles.peripherals;
        // FAST_MODE fits I2C_TIMINGR, so the bus starts.
        let Some(bus) = I2cBus::start(devices.i2c2, FAST_MODE) else {
            hs_sophron_task_rt::abort()
        };
        let bus = RefCell::new(bus);
        let mut parts = Parts {
            imu: ism330dhcx::Ism330dhcx::new(SharedI2c::new(&bus), devices.imu.address()),
            field: iis2mdc::Iis2mdc::new(SharedI2c::new(&bus), devices.magnetometer.address()),
            pressure: lps22hh::Lps22hh::new(SharedI2c::new(&bus), devices.barometer.address()),
            humidity: hts221::Hts221::new(SharedI2c::new(&bus), devices.hygrometer.address()),
        };
        let mut results = Results::default();
        start_parts(
            &mut parts,
            &mut TimerDelay::new(&mut timer),
            &mut results.report,
        );
        let _ = sys.send(ids::HEALTH, results.report.take(), &[], &mut []);
        let now = sys.now_us();
        let mut paces = Paces {
            imu: Pace::new(IMU_PERIOD_US, now),
            field: Pace::new(FIELD_PERIOD_US, now),
            pressure: Pace::new(PRESSURE_PERIOD_US, now),
            humidity: Pace::new(HUMIDITY_PERIOD_US, now),
        };
        cells.readings_writer.publish(&results.readings);
        let lines = ids::IRQ_22_BIT | ids::IRQ_21_BIT | ids::IRQ_13_BIT;
        for irq in [ids::IRQ_22, ids::IRQ_21, ids::IRQ_13] {
            sys.unmask_irq(irq);
        }
        let mut deadline = now.saturating_add(PERIOD_US);
        let mut health_at = now.saturating_add(HEALTH_US);
        timer.arm(deadline);
        // HA-ALLOW(HA-BOUNDED-LOOP): the task reads the sensors for as long as the system runs.
        loop {
            let Received::Notified(bits) = sys.recv(lines | timer.bit(), false) else {
                continue;
            };
            let now = sys.now_us();
            read_parts(&mut parts, &mut paces, bits, now, &mut results);
            unmask_lines(sys, bits);
            cells.readings_writer.publish(&results.readings);
            if bits & timer.bit() != 0 {
                deadline = deadline.saturating_add(PERIOD_US);
                timer.arm(deadline);
            }
            if now >= health_at {
                check_health(&mut parts, &mut results.report);
                let _ = sys.send(ids::HEALTH, results.report.take(), &[], &mut []);
                health_at = health_at.saturating_add(HEALTH_US);
            }
        }
    }

    /// Configures each part and runs the self-tests of the IMU and of the magnetometer; each failure
    /// goes to the report.
    fn start_parts<D: embedded_hal::delay::DelayNs>(
        parts: &mut Parts<'_>,
        delay: &mut D,
        report: &mut Report,
    ) {
        if parts.imu.configure(delay).is_err() {
            report.record(Part::Imu, Failure::Configuration);
        } else if parts.imu.self_test(delay).is_err() {
            report.record(Part::Imu, Failure::SelfTest);
        }
        if parts.field.configure(delay).is_err() {
            report.record(Part::Magnetometer, Failure::Configuration);
        } else if parts.field.self_test(delay).is_err() {
            report.record(Part::Magnetometer, Failure::SelfTest);
        }
        if parts.pressure.configure(delay).is_err() {
            report.record(Part::Barometer, Failure::Configuration);
        }
        if parts.humidity.configure(delay).is_err() {
            report.record(Part::Hygrometer, Failure::Configuration);
        }
    }

    /// Unmasks the interrupt of each line that gave an edge, after its part was read.
    fn unmask_lines<S: Sys>(sys: &S, bits: u32) {
        for (bit, irq) in [
            (ids::IRQ_22_BIT, ids::IRQ_22),
            (ids::IRQ_21_BIT, ids::IRQ_21),
            (ids::IRQ_13_BIT, ids::IRQ_13),
        ] {
            if bits & bit != 0 {
                sys.unmask_irq(irq);
            }
        }
    }

    /// Adds one to a count.
    fn count(counts: &mut [u32; 4], part: Part) {
        let index = usize::from(part as u8).saturating_sub(1);
        if let Some(slot) = counts.get_mut(index) {
            *slot = slot.saturating_add(1);
        }
    }

    /// Applies the outcome of a read of `part` to the results, with `store` for a sample.
    fn apply<T>(
        outcome: Outcome<T>,
        part: Part,
        results: &mut Results,
        store: impl FnOnce(&mut Readings, T),
    ) {
        match outcome {
            Outcome::Sample(sample) => {
                store(&mut results.readings, sample);
                count(&mut results.readings.samples, part);
            }
            Outcome::Empty => {}
            Outcome::Saturated => count(&mut results.readings.saturations, part),
            Outcome::Failed(failure) => results.report.record(part, failure),
        }
    }

    /// Reads each part that is due.
    fn read_parts(
        parts: &mut Parts<'_>,
        paces: &mut Paces,
        bits: u32,
        now: u64,
        results: &mut Results,
    ) {
        if paces.imu.due(bits & ids::IRQ_22_BIT != 0, now) {
            let outcome = outcome_of(parts.imu.read_sample(), imu_kind);
            apply(outcome, Part::Imu, results, |r, s| {
                r.acceleration_m_s2 = s.acceleration_m_s2;
                r.rotation_rad_s = s.rotation_rad_s;
            });
        }
        if paces.field.due(bits & ids::IRQ_21_BIT != 0, now) {
            let outcome = outcome_of(parts.field.read_sample(), field_kind);
            apply(outcome, Part::Magnetometer, results, |r, s| {
                r.magnetic_field_microtesla = s.magnetic_field_microtesla;
            });
        }
        if paces.pressure.due(bits & ids::IRQ_13_BIT != 0, now) {
            let outcome = outcome_of(parts.pressure.read_sample(), pressure_kind);
            apply(outcome, Part::Barometer, results, |r, s| {
                r.pressure_pascals = s.pressure_pascals;
                r.barometer_celsius = s.sensor_temperature_celsius;
            });
        }
        if paces.humidity.due(false, now) {
            let outcome = outcome_of(parts.humidity.read_sample(), humidity_kind);
            apply(outcome, Part::Hygrometer, results, |r, s| {
                r.humidity_pct = s.humidity_pct;
                r.hygrometer_celsius = s.sensor_temperature_celsius;
            });
        }
    }

    /// Runs the health check of each driver.
    fn check_health(parts: &mut Parts<'_>, report: &mut Report) {
        if parts.imu.health().is_err() {
            report.record(Part::Imu, Failure::Health);
        }
        if parts.field.health().is_err() {
            report.record(Part::Magnetometer, Failure::Health);
        }
        if parts.pressure.health().is_err() {
            report.record(Part::Barometer, Failure::Health);
        }
        if parts.humidity.health().is_err() {
            report.record(Part::Hygrometer, Failure::Health);
        }
    }

    fn imu_kind<E>(error: &ism330dhcx::Error<E>) -> ErrorKind {
        match error {
            ism330dhcx::Error::Saturated { .. } => ErrorKind::Saturated,
            ism330dhcx::Error::OutOfRange => ErrorKind::OutOfRange,
            ism330dhcx::Error::Bus(_) => ErrorKind::Bus,
            _ => ErrorKind::Other,
        }
    }

    fn field_kind<E>(error: &iis2mdc::Error<E>) -> ErrorKind {
        match error {
            iis2mdc::Error::Saturated { .. } => ErrorKind::Saturated,
            iis2mdc::Error::Bus(_) => ErrorKind::Bus,
            _ => ErrorKind::Other,
        }
    }

    fn pressure_kind<E>(error: &lps22hh::Error<E>) -> ErrorKind {
        match error {
            lps22hh::Error::Saturated { .. } => ErrorKind::Saturated,
            lps22hh::Error::OutOfRange => ErrorKind::OutOfRange,
            lps22hh::Error::Bus(_) => ErrorKind::Bus,
            _ => ErrorKind::Other,
        }
    }

    fn humidity_kind<E>(error: &hts221::Error<E>) -> ErrorKind {
        match error {
            hts221::Error::Saturated { .. } => ErrorKind::Saturated,
            hts221::Error::OutOfRange => ErrorKind::OutOfRange,
            hts221::Error::Bus(_) => ErrorKind::Bus,
            _ => ErrorKind::Other,
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
