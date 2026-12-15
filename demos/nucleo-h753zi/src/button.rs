// @relation(DEMO-NUCLEO-H7-005, DEMO-NUCLEO-H7-006, BOARD-NUCLEO-H7-008, SPH-PORT-056, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `button` of the NUCLEO-H753ZI demonstration: it owns GPIOC and the interrupt line of the
//! user button B1 on PC13. Each edge of the line starts the debounce time again. When the line has
//! had no edge for that time, the task reads PC13, writes a new level into the b1 cell, posts
//! it to the blink task, and reports each press through the console task. B1 drives PC13 high while
//! it is pressed; a pull-down holds the pin low while it is released.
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
    include!(concat!(env!("OUT_DIR"), "/start_button.rs"));

    use super::bits::BUTTON_BIT;
    use embedded_io::Write;
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_task::{Received, Start, Sys, Task, Timer};
    use hs_sophron_task_rt::Region;

    /// The pin of B1 on GPIOC.
    const B1: u32 = 13;
    const IDR: u32 = 0x10;
    /// The time with no edge after which the contacts of B1 are stable. It is shorter than the
    /// 0.1 s limit of DEMO-NUCLEO-H7-005.
    const DEBOUNCE_US: u64 = 20_000;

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
        let mut cells = handles.cells;
        let mut console = RemoteWriter::new(sys, ids::CONSOLE);
        let mut level = level_of(&mut port);
        cells.b1_writer.publish(&level);
        sys.post(ids::BLINK, BUTTON_BIT);
        let _ = console.write_all(b"button: B1 on PC13 shows on LD3\n");
        sys.unmask_irq(ids::IRQ_40);
        // HA-ALLOW(HA-BOUNDED-LOOP): the task serves the button for as long as the system runs.
        loop {
            let Received::Notified(bits) = sys.recv(ids::IRQ_40_BIT | timer.bit(), false) else {
                continue;
            };
            if bits & ids::IRQ_40_BIT != 0 {
                timer.arm(sys.now_us().saturating_add(DEBOUNCE_US));
                sys.unmask_irq(ids::IRQ_40);
                continue;
            }
            let stable = level_of(&mut port);
            if stable == level {
                continue;
            }
            level = stable;
            cells.b1_writer.publish(&level);
            sys.post(ids::BLINK, BUTTON_BIT);
            if level == 1 {
                let _ = console.write_all(b"button: B1 pressed\n");
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
