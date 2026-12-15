// @relation(DEMO-NUCLEO-L4-001, DEMO-NUCLEO-L4-002, BOARD-NUCLEO-L4-003, SPH-CHIP-L4-024, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `console` of the NUCLEO-L433RC-P demonstration: it owns USART2, the virtual COM port of the
//! ST-LINK, and serves writes to the other tasks (SPH-PORT-031). The base address of USART2 comes
//! from the board declaration, through the generated start code; the chip layer gives the pins and
//! the kernel clock.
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
    include!(concat!(env!("OUT_DIR"), "/start_console.rs"));

    use embedded_io::{ErrorType, Write};
    use hs_sophron_task::{Start, Sys, Task, Timer};
    use hs_sophron_task_rt::Region;

    /// The kernel clock of USART2: PCLK1 at 80 MHz (SPH-CHIP-L4-024).
    const KERNEL_CLOCK: u32 = hs_sophron_chip_stm32l4::USART_KERNEL_HZ;
    const BAUD: u32 = 115_200;
    // The registers of the USART (RM0394, section 39.8).
    const CR1: u32 = 0x00;
    const CR1_UE: u32 = 1;
    const CR1_TE: u32 = 1 << 3;
    const BRR: u32 = 0x0C;
    const ISR: u32 = 0x1C;
    const ISR_TXE: u32 = 1 << 7;
    const TDR: u32 = 0x28;

    /// The transmitter of USART2. A line feed goes out as a carriage return and a line feed, so
    /// that a terminal starts each line at its first column.
    struct Usart(Region);

    impl Usart {
        fn start(mut region: Region) -> Usart {
            region.write(CR1, 0);
            region.write(BRR, (KERNEL_CLOCK + BAUD / 2) / BAUD);
            region.write(CR1, CR1_UE | CR1_TE);
            Usart(region)
        }

        fn send(&mut self, byte: u8) {
            // HA-ALLOW(HA-BOUNDED-LOOP): the transmitter empties within one character time.
            while self.0.read(ISR) & ISR_TXE == 0 {}
            self.0.write(TDR, u32::from(byte));
        }

        /// Sends one byte of text; a line feed goes out after a carriage return.
        fn put(&mut self, byte: u8) {
            if byte == b'\n' {
                self.send(b'\r');
            }
            self.send(byte);
        }
    }

    impl ErrorType for Usart {
        type Error = core::convert::Infallible;
    }

    impl Write for Usart {
        fn write(&mut self, bytes: &[u8]) -> Result<usize, Self::Error> {
            for &byte in bytes {
                self.put(byte);
            }
            Ok(bytes.len())
        }

        fn flush(&mut self) -> Result<(), Self::Error> {
            Ok(())
        }
    }

    pub struct Console;

    impl Task for Console {
        type Handles = hs_sophron_task_rt::TaskHandles<ConsoleHandles, ConsolePeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            _timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ConsoleHandles, ConsolePeripherals>,
        ) {
            let mut usart = Usart::start(handles.peripherals.usart2);
            let _ = usart.write_all(b"\nconsole: Sophron on the NUCLEO-L433RC-P\n");
            hs_sophron_io::serve_writes(sys, &mut usart)
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
