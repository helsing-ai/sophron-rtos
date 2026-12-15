// @relation(DEMO-QEMU-003, SPH-AC-042, SPH-AC-045, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `controller`: a Rust shell around the C++ model `airspeed_ctrl` (DEMO-QEMU-003). The shell owns
//! the system calls; the model only computes (SPH-AC-045). Each step request from the
//! plant task runs one model step.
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
    include!(concat!(env!("OUT_DIR"), "/start_controller.rs"));

    use crate::protocol::{
        CODE_DONE, OP_DEFECT_ENDLESS_LOOP, OP_DEFECT_WILD_WRITE, OP_STEP, STEP_INPUTS,
        STEP_OUTPUTS, decode, encode,
    };
    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{Received, Start, Sys, Task, Timer};

    /// The C interface of `integration/model_task.h`.
    #[repr(C)]
    struct ModelInput {
        v_tas_cmd_m_s: f64,
        v_tas_m_s: f64,
        h_agl_m: f64,
        mass_kg: f64,
    }

    #[repr(C)]
    struct ModelOutput {
        thrust_frac: f64,
        v_err_m_s: f64,
        integrator_n: f64,
    }

    unsafe extern "C" {
        fn model_initialize();
        fn model_step(input: *const ModelInput, output: *mut ModelOutput);
        fn model_defect_wild_write();
        fn model_defect_endless_loop();
    }

    /// The reply code of a request that the task does not know.
    const CODE_UNKNOWN: u16 = 1;

    /// Runs one model step on the inputs of a step request, writes the outputs into `reply`, and
    /// gives the reply code.
    fn step(payload: &[u8], reply: &mut [u8; STEP_OUTPUTS * 8]) -> u16 {
        let Some([v_tas_cmd_m_s, v_tas_m_s, h_agl_m, mass_kg]) = decode::<STEP_INPUTS>(payload)
        else {
            return CODE_UNKNOWN;
        };
        let input = ModelInput {
            v_tas_cmd_m_s,
            v_tas_m_s,
            h_agl_m,
            mass_kg,
        };
        let mut output = ModelOutput {
            thrust_frac: 0.0,
            v_err_m_s: 0.0,
            integrator_n: 0.0,
        };
        // SAFETY: both pointers name live values of the layout that the C header declares.
        unsafe { model_step(&input, &mut output) };
        encode(
            [output.thrust_frac, output.v_err_m_s, output.integrator_n],
            reply,
        );
        CODE_DONE
    }

    pub struct Controller;

    impl Task for Controller {
        type Handles = hs_sophron_task_rt::TaskHandles<ControllerHandles, ControllerPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ControllerHandles, ControllerPeripherals>,
        ) {
            run_controller(sys, start, timer, handles)
        }
    }

    /// The body of [`Controller`].
    fn run_controller<S: Sys>(
        sys: &S,
        start: Start,
        _timer: Timer<S>,
        _handles: hs_sophron_task_rt::TaskHandles<ControllerHandles, ControllerPeripherals>,
    ) {
        // SAFETY: the model storage is in the zeroed data of this task, and only this task uses it.
        unsafe { model_initialize() };
        let mut console = RemoteWriter::new(sys, ids::CONSOLE);
        let line: &[u8] = match start {
            Start::Boot => b"controller: model airspeed_ctrl initialised at boot\n",
            Start::Restart => b"controller: model airspeed_ctrl initialised at restart\n",
        };
        let _ = console.write_all(line);
        loop {
            let Received::Request(request) = sys.recv(0, true) else {
                continue;
            };
            let payload = request.payload.as_slice().unwrap_or(&[]);
            let mut reply = [0u8; STEP_OUTPUTS * 8];
            let code = if request.op == OP_STEP {
                step(payload, &mut reply)
            } else {
                CODE_UNKNOWN
            };
            if request.op == OP_DEFECT_WILD_WRITE {
                let _ = console.write_all(b"controller: C code writes through a wild pointer\n");
                // SAFETY: none; the write is the defect under test, and the MPU refuses it.
                unsafe { model_defect_wild_write() };
            }
            if request.op == OP_DEFECT_ENDLESS_LOOP {
                let _ = console.write_all(b"controller: C code enters an endless loop\n");
                // SAFETY: none; the loop is the defect under test, and the budget ends it.
                unsafe { model_defect_endless_loop() };
            }
            let _ = sys.reply(request.sender, code, &reply);
        }
    }
}

#[cfg(not(target_os = "none"))]
fn main() {}
