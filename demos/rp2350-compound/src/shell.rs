// @relation(DEMO-RP2350-008, SPH-LIB-CMD-001, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `shell` of the compound demonstration, on core 1 (DEMO-RP2350-008): it reads the bytes of
//! the host from the `host_in` ring, echoes them, edits and parses each line, and answers `help` and
//! `stats` itself. It turns each other command into a fixed command record for the server on core 0
//! (SPH-LIB-CMD-001), in the same output ring as its text, and rings core 0. The reply of the server
//! reaches the host as a line of the log of core 0. The parsing of input from
//! outside the device runs here, on the core that owns no hardware. The `raw` command sends a record
//! with a code and an argument of the operator, so that the bench recipe can show a refusal.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

#[cfg(target_os = "none")]
#[path = "chunk.rs"]
mod chunk;
#[cfg(target_os = "none")]
#[path = "text.rs"]
mod text;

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
    include!(concat!(env!("OUT_DIR"), "/start_shell.rs"));

    use super::chunk::unpack;
    use super::text::{KIND_COMMAND, Line};
    use hs_sophron_cell::{RingRead, RingReader, RingWriter};
    use hs_sophron_command::{
        CODE_PING, CODE_RESTART, CODE_TASK_STATE, CODE_UPTIME, CommandRecord,
    };
    use hs_sophron_port::Plain;
    use hs_sophron_task::{Start, Sys, Task, Timer};
    use hs_sophron_task_rt::Region;

    /// DOORBELL_OUT_SET, and the bits of core 0: bit 0 for text, bit 1 for a command.
    const DOORBELL_OUT_SET: u32 = 0x00;
    const TEXT_BELL: u32 = 1;
    const COMMAND_BELL: u32 = 2;
    /// The longest line of the host.
    const INPUT_BYTES: usize = 48;

    /// The state of the shell.
    struct ShellState {
        out: RingWriter<'static, [u32; 5], 5, 32>,
        bell: Region,
        input: [u8; INPUT_BYTES],
        length: usize,
        sequence: u32,
        lines: u32,
    }

    /// Gives the next word of `text` from `start`, and the index after it.
    fn word(text: &[u8], start: usize) -> (&[u8], usize) {
        let rest = text.get(start..).unwrap_or(&[]);
        let skipped = rest.iter().take_while(|byte| **byte == b' ').count();
        let from = start.saturating_add(skipped);
        let tail = text.get(from..).unwrap_or(&[]);
        let length = tail.iter().take_while(|byte| **byte != b' ').count();
        (
            tail.get(..length).unwrap_or(&[]),
            from.saturating_add(length),
        )
    }

    /// Gives the decimal value of `digits`, or `None` for a word that is not a number.
    fn number(digits: &[u8]) -> Option<u32> {
        if digits.is_empty() {
            return None;
        }
        let mut value: u32 = 0;
        for digit in digits {
            let add = u32::from(digit.checked_sub(b'0').filter(|value| *value <= 9)?);
            value = value.checked_mul(10)?.checked_add(add)?;
        }
        Some(value)
    }

    impl ShellState {
        fn say(&mut self, text: &[u8]) {
            Line::new(text).send(&mut self.out);
            self.bell.write(DOORBELL_OUT_SET, TEXT_BELL);
        }

        /// Echoes the bytes of the host and edits the line; a carriage return ends it.
        fn take<S: Sys>(&mut self, sys: &S, timer: &mut Timer<S>, bytes: &[u8]) {
            for byte in bytes {
                self.take_byte(sys, timer, *byte);
            }
            self.bell.write(DOORBELL_OUT_SET, TEXT_BELL);
        }

        /// Takes one byte of the host: a carriage return or a line feed ends the line, a backspace
        /// or a delete erases the last byte, and another byte is echoed and added while the line
        /// has room.
        fn take_byte<S: Sys>(&mut self, sys: &S, timer: &mut Timer<S>, byte: u8) {
            if byte == b'\r' || byte == b'\n' {
                self.say(b"");
                self.line(sys, timer);
                self.length = 0;
                return;
            }
            let erase = byte == 0x08 || byte == 0x7f;
            if erase && self.length > 0 {
                self.length = self.length.saturating_sub(1);
                Line::new(b"\x08 \x08").send_raw(&mut self.out);
                return;
            }
            let Some(slot) = self.input.get_mut(self.length) else {
                return;
            };
            *slot = byte;
            self.length = self.length.saturating_add(1);
            Line::new(&[byte]).send_raw(&mut self.out);
        }

        /// Parses one line, and answers it or sends its command.
        fn line<S: Sys>(&mut self, sys: &S, timer: &mut Timer<S>) {
            self.lines = self.lines.wrapping_add(1);
            // The panic system call faults the task, as a panic of the task does.
            #[cfg(feature = "shell-fault")]
            if self.lines.is_multiple_of(10) {
                hs_sophron_task_rt::abort();
            }
            let input = self.input;
            let text = input.get(..self.length).unwrap_or(&[]);
            let (name, after) = word(text, 0);
            let (first, after) = word(text, after);
            let (second, _) = word(text, after);
            if name.is_empty() {
                return;
            }
            if name == b"help" {
                self.say(b"commands: help stats ping uptime state <task> restart <task> raw <code> <argument>");
                return;
            }
            if name == b"stats" {
                let mut line = Line::new(b"core1: lines ");
                line.decimal(self.lines);
                line.text(b", commands sent ");
                line.decimal(self.sequence);
                line.send(&mut self.out);
                return;
            }
            let command = if name == b"ping" {
                Some((CODE_PING, Some(0)))
            } else if name == b"uptime" {
                Some((CODE_UPTIME, Some(0)))
            } else if name == b"state" {
                Some((CODE_TASK_STATE, number(first)))
            } else if name == b"restart" {
                Some((CODE_RESTART, number(first)))
            } else if name == b"raw" {
                number(first).map(|code| (code, number(second)))
            } else {
                None
            };
            let Some((code, Some(argument))) = command else {
                self.say(b"core1: unknown command or argument; type help");
                return;
            };
            self.send(sys, timer, code, argument);
        }

        /// Sends a command record to core 0. The reply of the server comes back as a line of the log
        /// of core 0.
        fn send<S: Sys>(&mut self, _sys: &S, _timer: &mut Timer<S>, code: u32, argument: u32) {
            self.sequence = self.sequence.wrapping_add(1);
            let [a, b, c, d] = CommandRecord::new(self.sequence, code, argument).to_words();
            self.out.push(&[KIND_COMMAND, a, b, c, d]);
            self.bell.write(DOORBELL_OUT_SET, COMMAND_BELL);
        }
    }

    /// Gives each new chunk of the `host_in` ring, within a bound, to the shell.
    fn take_ring<S: Sys>(
        shell: &mut ShellState,
        sys: &S,
        timer: &mut Timer<S>,
        host_in: &mut RingReader<'static, [u32; 4], 4, 16>,
    ) {
        for _ in 0..16 {
            let RingRead::Value(words) = host_in.read() else {
                return;
            };
            let (bytes, count) = unpack(&words);
            shell.take(sys, timer, bytes.get(..count).unwrap_or(&[]));
        }
    }

    pub struct Shell;

    impl Task for Shell {
        type Handles = hs_sophron_task_rt::TaskHandles<ShellHandles, ShellPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            _start: Start,
            mut timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ShellHandles, ShellPeripherals>,
        ) {
            let cells = handles.cells;
            let mut host_in = cells.host_in_reader;
            let mut shell = ShellState {
                out: cells.core1_out_writer,
                bell: handles.peripherals.bell_to_core0,
                input: [0; INPUT_BYTES],
                length: 0,
                sequence: 0,
                lines: 0,
            };
            shell.say(b"core1: shell ready; type help");
            // HA-ALLOW(HA-BOUNDED-LOOP): the shell serves for as long as the system runs.
            loop {
                sys.unmask_irq(core1::ids::IRQ_64);
                let _ = sys.recv(core1::ids::IRQ_64_BIT, false);
                take_ring(&mut shell, sys, &mut timer, &mut host_in);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
