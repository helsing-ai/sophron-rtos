// @relation(DEMO-RP2350-008, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `logfmt` of the compound demonstration, on core 1 (DEMO-RP2350-008): it reads the binary log
//! records of core 0 and formats each as a line of text into the `log_out` ring, which the usb task
//! on core 0 gives to the host. The formatting of text is work that needs no peripheral, so it runs on
//! core 1. A record of an unknown kind is written as such, not trusted.
#![cfg_attr(target_os = "none", no_std)]
#![cfg_attr(target_os = "none", no_main)]
#![allow(missing_docs, reason = "Baseline profile demonstration task")]

#[cfg(target_os = "none")]
#[path = "chunk.rs"]
#[allow(dead_code, reason = "the task packs chunks and unpacks none")]
mod chunk;
#[cfg(target_os = "none")]
#[path = "text.rs"]
#[allow(dead_code, reason = "the task writes text and no command record")]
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
    include!(concat!(env!("OUT_DIR"), "/start_logfmt.rs"));

    use super::text::{ChunkRing, Line};
    use hs_sophron_cell::{RingRead, RingReader};
    use hs_sophron_task::{Start, Sys, Task, Timer};

    /// The time between two reads of the log ring: the log of core 0 has no doorbell of its own.
    const PERIOD_US: u64 = 100_000;

    /// Formats one log record of core 0.
    fn format(record: &[u32; 4]) -> Line {
        let [kind, a, b, c] = *record;
        if kind == 1 {
            let mut line = Line::new(b"core0: up ");
            line.decimal(a);
            line.text(b" s, commands ");
            line.decimal(b);
            line.text(b", refused ");
            line.decimal(c);
            return line;
        }
        if kind == 2 {
            let mut line = Line::new(b"core0: command ");
            line.decimal(a);
            line.text(b" argument ");
            line.decimal(b);
            line.text(b" done, total ");
            line.decimal(c);
            return line;
        }
        if kind == 3 {
            let mut line = Line::new(b"core0: command ");
            line.decimal(a);
            line.text(b" refused, reason ");
            line.decimal(b);
            line.text(b", refusals ");
            line.decimal(c);
            return line;
        }
        if kind == 4 {
            let result = b >> 24;
            let mut line = if result == 0 {
                Line::new(b"core0: done, values ")
            } else {
                let mut refused = Line::new(b"core0: refused, reason ");
                refused.decimal(result);
                refused.text(b", values ");
                refused
            };
            line.decimal(b & 0x00ff_ffff);
            line.text(b" ");
            line.decimal(c);
            line.text(b" (command ");
            line.decimal(a);
            line.text(b")");
            return line;
        }
        let mut line = Line::new(b"core0: unknown record ");
        line.decimal(kind);
        line
    }

    /// Formats each new record of the log, within a bound, into the text ring.
    fn format_records<R: ChunkRing>(log: &mut RingReader<'static, [u32; 4], 4, 16>, out: &mut R) {
        for _ in 0..16 {
            let RingRead::Value(record) = log.read() else {
                return;
            };
            format(&record).send(out);
        }
    }

    pub struct Logfmt;

    impl Task for Logfmt {
        type Handles = hs_sophron_task_rt::TaskHandles<LogfmtHandles, LogfmtPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<LogfmtHandles, LogfmtPeripherals>,
        ) {
            run_logfmt(sys, start, timer, handles)
        }
    }

    /// The body of [`Logfmt`].
    fn run_logfmt<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        handles: hs_sophron_task_rt::TaskHandles<LogfmtHandles, LogfmtPeripherals>,
    ) {
        let cells = handles.cells;
        let mut log = cells.log_reader;
        let mut out = cells.log_out_writer;
        let mut reported_lost = 0;
        let mut next = sys.now_us();
        // HA-ALLOW(HA-BOUNDED-LOOP): the task formats for as long as the system runs.
        loop {
            format_records(&mut log, &mut out);
            if log.lost() != reported_lost {
                reported_lost = log.lost();
                let mut line = Line::new(b"core1: log records lost ");
                line.decimal(u32::try_from(reported_lost).unwrap_or(u32::MAX));
                line.send(&mut out);
            }
            next = next.saturating_add(PERIOD_US);
            timer.arm(next);
            let _ = sys.recv(timer.bit(), false);
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
