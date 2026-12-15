// @relation(DEMO-NUCLEO-H7-001, DEMO-NUCLEO-H7-005, BOARD-NUCLEO-H7-004, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `blink` of the NUCLEO-H753ZI demonstration: it owns GPIOB and toggles the green LED LD1 on
//! PB0 each 500 ms, and reports each tenth period through the console task. It also drives the red
//! LED LD3 on PB14 to the level of the user button B1 in the b1 cell, each time that the button
//! task posts a change. Each LED is on when its pin is high. The task holds no other address of the
//! board.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

#[cfg(target_os = "none")]
#[path = "bits.rs"]
mod bits;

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
    include!(concat!(env!("OUT_DIR"), "/start_blink.rs"));

    use super::bits::BUTTON_BIT;
    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{Received, Start, Sys, Task, Timer};
    use hs_sophron_task_rt::Region;

    /// The pin of LD1 on GPIOB.
    const LD1: u32 = 0;
    /// The pin of LD3 on GPIOB.
    const LD3: u32 = 14;
    const HALF_PERIOD_US: u64 = 250_000;
    const MODER: u32 = 0x00;
    const BSRR: u32 = 0x18;
    const MODE_OUTPUT: u32 = 0b01;

    /// Gives the GPIOx_BSRR word that sets `pin` high when `high` is true, and low otherwise.
    fn level_word(pin: u32, high: bool) -> u32 {
        if high { 1 << pin } else { 1 << (16 + pin) }
    }

    pub struct Blink;

    impl Task for Blink {
        type Handles = hs_sophron_task_rt::TaskHandles<BlinkHandles, BlinkPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<BlinkHandles, BlinkPeripherals>,
        ) {
            run_blink(sys, start, timer, handles)
        }
    }

    /// The body of [`Blink`].
    fn run_blink<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        handles: hs_sophron_task_rt::TaskHandles<BlinkHandles, BlinkPeripherals>,
    ) {
        let mut port = handles.peripherals.gpiob;
        let cells = handles.cells;
        start_led(&mut port, LD1);
        start_led(&mut port, LD3);
        let mut console = RemoteWriter::new(sys, ids::CONSOLE);
        let _ = console.write_all(b"blink: LD1 on PB0\n");
        let mut halves: u32 = 0;
        let mut deadline = sys.now_us().saturating_add(HALF_PERIOD_US);
        port.write(BSRR, level_word(LD1, true));
        show_b1(&mut port, &cells);
        timer.arm(deadline);
        // HA-ALLOW(HA-BOUNDED-LOOP): the task blinks for as long as the system runs.
        loop {
            let Received::Notified(bits) = sys.recv(timer.bit() | BUTTON_BIT, false) else {
                continue;
            };
            if bits & BUTTON_BIT != 0 {
                show_b1(&mut port, &cells);
            }
            if bits & timer.bit() == 0 {
                continue;
            }
            halves = halves.wrapping_add(1);
            port.write(BSRR, level_word(LD1, halves.is_multiple_of(2)));
            deadline = deadline.saturating_add(HALF_PERIOD_US);
            timer.arm(deadline);
            if halves.is_multiple_of(20) {
                let _ = console.write_all(b"blink: ten periods\n");
            }
        }
    }

    /// Drives LD3 to the level of B1 in the b1 cell. A cell that the button task has not written
    /// yet gives a released button.
    fn show_b1(port: &mut Region, cells: &BlinkHandles) {
        let pressed = cells.b1_reader.read().is_some_and(|(level, _)| level == 1);
        port.write(BSRR, level_word(LD3, pressed));
    }

    /// Makes `pin` an output at the low level, so that its LED is off.
    fn start_led(port: &mut Region, pin: u32) {
        port.write(BSRR, level_word(pin, false));
        let mode = port.read(MODER) & !(0b11 << (2 * pin));
        port.write(MODER, mode | (MODE_OUTPUT << (2 * pin)));
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
