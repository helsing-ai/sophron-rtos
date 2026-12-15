// @relation(DEMO-QEMU-003, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `plant` (DEMO-QEMU-003): the clock and the airspeed plant of the closed loop. At 100 Hz, the rate of the
//! model, it sends the sensed airspeed to the controller task and integrates a point-mass
//! model with the thrust of the reply. At set times it asks the controller task to run one of its C
//! defects, and shows that the loop continues after the restart of the controller.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

#[cfg(target_os = "none")]
#[path = "protocol.rs"]
mod protocol;

#[cfg(target_os = "none")]
mod image {
    #[allow(dead_code, reason = "the declarations of the whole system")]
    mod declarations {
        include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
    }
    use declarations::*;
    include!(concat!(env!("OUT_DIR"), "/start_plant.rs"));

    use crate::protocol::{
        CODE_DONE, OP_DEFECT_ENDLESS_LOOP, OP_DEFECT_WILD_WRITE, OP_STEP, STEP_INPUTS,
        STEP_OUTPUTS, decode, encode,
    };
    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{SendOutcome, Start, Sys, Task, Timer};

    /// The step rate of the model, 100 Hz.
    const RATE_HZ: u64 = 100;
    /// The first defect, after 6 s.
    const WILD_WRITE_STEP: u64 = 6 * RATE_HZ;
    /// The second defect, after 10 s.
    const ENDLESS_LOOP_STEP: u64 = 10 * RATE_HZ;
    /// The end of the run, after 14 s.
    const LAST_STEP: u64 = 14 * RATE_HZ;

    /// The point-mass plant of a light electric aircraft: 2.5 kg, a thrust of 15 N at a fraction
    /// of 1, and the drag 0.5 rho V^2 S Cd at 100 m with S Cd = 0.02 m^2.
    const MASS_KG: f64 = 2.5;
    const HEIGHT_M: f64 = 100.0;
    const MAX_THRUST_N: f64 = 15.0;
    const DRAG_N_PER_M2_S2: f64 = 0.5 * 1.214 * 0.02;
    const START_AIRSPEED_M_S: f64 = 15.0;
    const AIRSPEED_COMMAND_M_S: f64 = 18.0;

    pub struct Plant;

    impl Task for Plant {
        type Handles = hs_sophron_task_rt::TaskHandles<PlantHandles, PlantPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<PlantHandles, PlantPeripherals>,
        ) {
            run_plant(sys, start, timer, handles)
        }
    }

    /// The body of [`Plant`].
    fn run_plant<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        _handles: hs_sophron_task_rt::TaskHandles<PlantHandles, PlantPeripherals>,
    ) {
        let mut console = RemoteWriter::new(sys, ids::CONSOLE);
        let mut airspeed = START_AIRSPEED_M_S;
        let first_us = sys.now_us();
        let mut step: u64 = 0;
        while step <= LAST_STEP {
            timer.arm(first_us + step * 1_000_000 / RATE_HZ);
            let _ = sys.recv(timer.bit(), false);
            if step == WILD_WRITE_STEP {
                defect(sys, &mut console, OP_DEFECT_WILD_WRITE);
            }
            if step == ENDLESS_LOOP_STEP {
                defect(sys, &mut console, OP_DEFECT_ENDLESS_LOOP);
            }
            let mut request = [0u8; STEP_INPUTS * 8];
            encode(
                [AIRSPEED_COMMAND_M_S, airspeed, HEIGHT_M, MASS_KG],
                &mut request,
            );
            let mut reply = [0u8; STEP_OUTPUTS * 8];
            let outcome = sys.send(ids::CONTROLLER, OP_STEP, &request, &mut reply);
            let SendOutcome::Replied {
                code: CODE_DONE,
                len,
            } = outcome
            else {
                let _ = console.write_all(b"plant: the controller did not reply to a step\n");
                step += 1;
                continue;
            };
            let Some([thrust_frac, v_err, integrator]) = decode::<STEP_OUTPUTS>(&reply[..len])
            else {
                step += 1;
                continue;
            };
            let thrust_n = thrust_frac * MAX_THRUST_N;
            let drag_n = DRAG_N_PER_M2_S2 * airspeed * airspeed;
            airspeed += (thrust_n - drag_n) / MASS_KG / RATE_HZ as f64;
            if step.is_multiple_of(RATE_HZ) {
                report(
                    &mut console,
                    step / RATE_HZ,
                    airspeed,
                    [thrust_frac, v_err, integrator],
                );
            }
            step += 1;
        }
        let _ = console.write_all(b"plant: done\n");
        loop {
            let _ = sys.recv(0, false);
        }
    }

    /// Asks the controller task to run a C defect. The send ends when the kernel faults the
    /// controller task.
    fn defect<S: Sys>(sys: &S, console: &mut RemoteWriter<'_, S>, op: u16) {
        let outcome = sys.send(ids::CONTROLLER, op, &[], &mut []);
        let line: &[u8] = match outcome {
            SendOutcome::ReceiverFailed => b"plant: the controller faulted; the loop continues\n",
            SendOutcome::Replied { .. } => b"plant: the controller replied to a defect\n",
        };
        let _ = console.write_all(line);
    }

    /// Writes one line of the loop state, with values in thousandths. `outputs` is the reply of
    /// the controller: the thrust fraction, the airspeed error and the integrator.
    fn report<S: Sys>(
        console: &mut RemoteWriter<'_, S>,
        second: u64,
        airspeed: f64,
        outputs: [f64; STEP_OUTPUTS],
    ) {
        let [thrust_frac, v_err, integrator] = outputs;
        let mut line = Line::new();
        line.text(b"plant: t=");
        line.milli((second * 1000) as f64 / 1000.0);
        line.text(b" s V=");
        line.milli(airspeed);
        line.text(b" m/s thrust=");
        line.milli(thrust_frac);
        line.text(b" V_err=");
        line.milli(v_err);
        line.text(b" I=");
        line.milli(integrator);
        line.text(b"\n");
        let _ = console.write_all(line.bytes());
    }

    /// A line of text in a fixed buffer, without the formatting machinery of `core`.
    struct Line {
        buffer: [u8; 120],
        len: usize,
    }

    impl Line {
        fn new() -> Line {
            Line {
                buffer: [0; 120],
                len: 0,
            }
        }

        /// Appends `text`, or the part of it that fits.
        fn text(&mut self, text: &[u8]) {
            let count = text.len().min(self.buffer.len() - self.len);
            self.buffer[self.len..self.len + count].copy_from_slice(&text[..count]);
            self.len += count;
        }

        /// Writes a value with three decimals.
        fn milli(&mut self, value: f64) {
            let negative = value < 0.0;
            let magnitude = if negative { -value } else { value };
            let thousandths = (magnitude * 1000.0 + 0.5) as u64;
            if negative {
                self.text(b"-");
            }
            self.integer(thousandths / 1000);
            self.text(b".");
            let fraction = thousandths % 1000;
            self.text(&[
                b'0' + (fraction / 100) as u8,
                b'0' + (fraction / 10 % 10) as u8,
                b'0' + (fraction % 10) as u8,
            ]);
        }

        fn integer(&mut self, value: u64) {
            let mut digits = [0u8; 20];
            let mut count = 0;
            let mut rest = value;
            // Zero has one digit.
            while count == 0 || rest > 0 {
                digits[count] = b'0' + (rest % 10) as u8;
                count += 1;
                rest /= 10;
            }
            while count > 0 {
                count -= 1;
                self.text(&digits[count..count + 1]);
            }
        }

        fn bytes(&self) -> &[u8] {
            &self.buffer[..self.len]
        }
    }
}

#[cfg(not(target_os = "none"))]
fn main() {}
