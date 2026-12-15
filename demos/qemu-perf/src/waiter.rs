// @relation(DEMO-QEMU-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `waiter` of the QEMU scenario system (DEMO-QEMU-006): it owns the transmit interrupt of
//! UART0, the last interrupt record. In each round it unmasks the interrupt and waits for it, so the
//! write of `uart` wakes it.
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
    include!(concat!(env!("OUT_DIR"), "/start_waiter.rs"));
    include!("common.rs");

    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The notification bit of the transmit interrupt of UART0 in the manifest.
    const TRANSMIT_BIT: u32 = 1 << 1;

    /// The transmit interrupt of UART0: line 1 on the MPS2 machines (hard-float images) and line
    /// 33 on mps3-an524 (soft-float images).
    #[cfg(target_abi = "eabihf")]
    const TRANSMIT_IRQ: u8 = 1;
    #[cfg(not(target_abi = "eabihf"))]
    const TRANSMIT_IRQ: u8 = 33;

    pub struct Waiter;

    impl Task for Waiter {
        type Handles = hs_sophron_task_rt::TaskHandles<WaiterHandles, WaiterPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            _handles: hs_sophron_task_rt::TaskHandles<WaiterHandles, WaiterPeripherals>,
        ) {
            use_fpu();
            // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive.
            loop {
                let _ = wait_for_round(sys, &mut timer, 0);
                sys.unmask_irq(TRANSMIT_IRQ);
                echo(sys);
                let _ = sys.recv(TRANSMIT_BIT, false);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
