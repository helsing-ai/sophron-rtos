// @relation(DEMO-QEMU-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `uart` of the QEMU scenario system (DEMO-QEMU-006): it owns UART0, and in each round it
//! writes one byte with the transmit interrupt enabled. The model of the emulator sends the byte at
//! once and raises the interrupt, which wakes `waiter`.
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
    include!(concat!(env!("OUT_DIR"), "/start_uart.rs"));
    include!("common.rs");

    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The registers of the CMSDK UART: data, control, interrupt status and the baud divisor.
    const DATA: u32 = 0x00;
    const CTRL: u32 = 0x08;
    const INTSTATUS: u32 = 0x0c;
    const BAUDDIV: u32 = 0x10;
    /// CTRL: transmit enable and transmit interrupt enable.
    const TRANSMIT: u32 = 0b101;
    /// INTSTATUS: the transmit interrupt, cleared by a write of one.
    const TRANSMIT_INTERRUPT: u32 = 0b1;

    pub struct Uart;

    impl Task for Uart {
        type Handles = hs_sophron_task_rt::TaskHandles<UartHandles, UartPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<UartHandles, UartPeripherals>,
        ) {
            use_fpu();
            let mut uart = handles.peripherals.uart0;
            uart.write(BAUDDIV, 16);
            uart.write(CTRL, TRANSMIT);
            // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive.
            loop {
                let _ = wait_for_round(sys, &mut timer, 0);
                echo(sys);
                uart.write(DATA, u32::from(b'.'));
                uart.write(INTSTATUS, TRANSMIT_INTERRUPT);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
