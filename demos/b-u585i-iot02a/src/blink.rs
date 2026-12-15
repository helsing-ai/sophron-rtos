// @relation(DEMO-U5-IOT-001, BOARD-U5-IOT-005, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `blink` of the B-U585I-IOT02A demonstration, a safety task: it owns GPIOE and toggles the
//! blue LED LD2 on PE13 each 250 ms, and writes the count of its periods to the `blinks` cell, which
//! the console task prints (DEMO-U5-IOT-001). A safety task cannot send to the QM console task, so the
//! cell carries the count. LD2 is on when PE13 is high. The task holds no other address of the board.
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
    include!(concat!(env!("OUT_DIR"), "/start_blink.rs"));

    use hs_sophron_task::{Received, Start, Sys, Task, Timer};
    use hs_sophron_task_rt::Region;

    /// The pin of LD2 on GPIOE.
    const LD2: u32 = 13;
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
        let mut cells = handles.cells;
        let mut port = handles.peripherals.gpioe;
        start_led(&mut port, LD2);
        let mut halves: u32 = 0;
        cells.blinks_writer.publish(&0);
        let mut deadline = sys.now_us().saturating_add(HALF_PERIOD_US);
        port.write(BSRR, level_word(LD2, true));
        timer.arm(deadline);
        // HA-ALLOW(HA-BOUNDED-LOOP): the task blinks for as long as the system runs.
        loop {
            let Received::Notified(bits) = sys.recv(timer.bit(), false) else {
                continue;
            };
            if bits & timer.bit() == 0 {
                continue;
            }
            halves = halves.wrapping_add(1);
            port.write(BSRR, level_word(LD2, halves.is_multiple_of(2)));
            deadline = deadline.saturating_add(HALF_PERIOD_US);
            timer.arm(deadline);
            if halves.is_multiple_of(2) {
                cells.blinks_writer.publish(&(halves / 2));
            }
        }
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
