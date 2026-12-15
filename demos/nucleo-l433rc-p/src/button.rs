// @relation(DEMO-NUCLEO-L4-001, BOARD-NUCLEO-L4-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `button` of the NUCLEO-L433RC-P demonstration: it owns GPIOC and polls the user button B1 on
//! PC13 once in each period of the manifest, because the chip layer gives no line of EXTI to a task.
//! When three reads in a row agree on a new level, the task takes it, and it reports each press
//! through the console task. B1 drives PC13 high while it is pressed.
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
    include!(concat!(env!("OUT_DIR"), "/start_button.rs"));

    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{Start, Sys, Task, Timer};
    use hs_sophron_task_rt::Region;

    /// The pin of B1 on GPIOC.
    const B1: u32 = 13;
    /// The poll period: the period of the task in the manifest.
    const POLL_US: u64 = 10_000;
    /// The reads in a row that must agree before the task takes a new level: 30 ms, which is longer
    /// than the bounce of the contacts and shorter than a press.
    const STABLE_READS: u8 = 3;
    // The registers of a GPIO port (RM0394, section 8.5).
    const MODER: u32 = 0x00;
    const PUPDR: u32 = 0x0C;
    const IDR: u32 = 0x10;
    const PULL_DOWN: u32 = 0b10;

    /// Makes PC13 an input with the pull-down: after a reset the pin is analog, and an analog pin
    /// reads 0 (RM0394, section 8.4.12). The pull-down holds the pin low while B1 is released.
    fn start_input(port: &mut Region) {
        let pull = port.read(PUPDR) & !(0b11 << (2 * B1));
        port.write(PUPDR, pull | (PULL_DOWN << (2 * B1)));
        let mode = port.read(MODER) & !(0b11 << (2 * B1));
        port.write(MODER, mode);
    }

    /// Gives 1 while B1 is pressed and 0 while it is released.
    fn level_of(port: &mut Region) -> u32 {
        (port.read(IDR) >> B1) & 1
    }

    pub struct Button;

    impl Task for Button {
        type Handles = hs_sophron_task_rt::TaskHandles<ButtonHandles, ButtonPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ButtonHandles, ButtonPeripherals>,
        ) {
            run_button(sys, start, timer, handles)
        }
    }

    /// The body of [`Button`].
    fn run_button<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        handles: hs_sophron_task_rt::TaskHandles<ButtonHandles, ButtonPeripherals>,
    ) {
        let mut port = handles.peripherals.gpioc;
        start_input(&mut port);
        let mut console = RemoteWriter::new(sys, ids::CONSOLE);
        let _ = console.write_all(b"button: polls B1 on PC13\n");
        let mut level = level_of(&mut port);
        let mut agreeing: u8 = 0;
        let mut deadline = sys.now_us();
        // HA-ALLOW(HA-BOUNDED-LOOP): the task serves the button for as long as the system runs.
        loop {
            deadline = deadline.saturating_add(POLL_US);
            timer.arm(deadline);
            let _ = sys.recv(timer.bit(), false);
            let read = level_of(&mut port);
            if read == level {
                agreeing = 0;
                continue;
            }
            agreeing = agreeing.saturating_add(1);
            if agreeing < STABLE_READS {
                continue;
            }
            level = read;
            agreeing = 0;
            if level == 1 {
                let _ = console.write_all(b"button: B1 pressed\n");
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
