// @relation(DEMO-RP2350-008, SPH-MC-012, SPH-LIB-CMD-002, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Task `server` of the compound demonstration, on core 0 (DEMO-RP2350-008): it wakes on its source
//! of the doorbell, reads each command record of core 1 from the output ring of the shell without
//! blocking, and acts on it only when the check of SPH-LIB-CMD-002 accepts it. It writes the reply of
//! each record, and a record for each second, into the log of core 0, which core 1 formats as text.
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
    include!(concat!(env!("OUT_DIR"), "/start_server.rs"));

    use embedded_io::Write;
    use hs_sophron_cell::{RingRead, RingReader, RingWriter};
    use hs_sophron_command::{
        Command, CommandRecord, Limits, RESULT_DONE, ReplyRecord, check, refused,
    };
    use hs_sophron_io::RemoteWriter;
    use hs_sophron_port::Plain;
    use hs_sophron_task::{SendOutcome, Start, Sys, Task, TaskIndex, Timer};

    /// The kinds of a log record of core 0: word 0 of the record. A reply holds the sequence, the
    /// result and the two values of the reply in its other words, the result and the first value
    /// packed in one word.
    const LOG_TICK: u32 = 1;
    const LOG_COMMAND: u32 = 2;
    const LOG_REFUSED: u32 = 3;
    const LOG_REPLY: u32 = 4;
    /// The kind of a record of the output ring of the shell that holds a command record.
    const KIND_COMMAND: u32 = 2;
    /// The time between two tick records.
    const TICK_US: u64 = 1_000_000;
    /// The bound of the reads of one wake: two for each slot of the output ring of the shell, which
    /// holds the text of the shell as well as its commands, so that one wake reaches each command.
    const READS_PER_WAKE: usize = 64;
    /// The operation of a restart request to the supervisor.
    const OP_RESTART: u16 = 1;

    /// The state of the server between two wakes.
    struct ServerState {
        commands: RingReader<'static, [u32; 5], 5, 32>,
        log: RingWriter<'static, [u32; 4], 4, 16>,
        done: u32,
        refusals: u32,
    }

    /// The tasks of core 0 that a command may restart: each QM task but the server itself.
    fn limits() -> Limits {
        let server = ids::SERVER.bit();
        Limits {
            task_count: ids::TASK_COUNT,
            restartable: !ids::SAFETY_TASKS & !server & ((1 << ids::TASK_COUNT) - 1),
        }
    }

    /// Carries out an accepted command, and gives its reply.
    fn act<S: Sys>(sys: &S, record: &CommandRecord, command: Command) -> ReplyRecord {
        let mut reply = ReplyRecord {
            sequence: record.sequence,
            result: RESULT_DONE,
            first: 0,
            second: 0,
        };
        if let Command::Uptime = command {
            let now = sys.now_us();
            reply.first = u32::try_from(now & u64::from(u32::MAX)).unwrap_or(0);
            reply.second = u32::try_from(now >> 32).unwrap_or(0);
        }
        if let Command::TaskState(task) = command {
            let status = sys.task_state(TaskIndex(task));
            reply.first = u32::from(status.stopped);
            reply.second = u32::from(status.generation);
        }
        if let Command::Restart(task) = command {
            let outcome = sys.send(ids::SUPERVISOR, OP_RESTART, &[task], &mut []);
            let accepted = outcome == SendOutcome::Replied { code: 0, len: 0 };
            reply.result = if accepted { RESULT_DONE } else { 4 };
        }
        reply
    }

    impl ServerState {
        /// Checks one command record, acts on it when it is accepted, logs it, and gives the reply.
        fn answer<S: Sys>(
            &mut self,
            sys: &S,
            record: &CommandRecord,
            limits: &Limits,
        ) -> ReplyRecord {
            let checked = check(record, limits);
            let Ok(command) = checked else {
                self.refusals = self.refusals.saturating_add(1);
                let refusal = checked.err().map(|refusal| refused(record, refusal));
                let reply = refusal.unwrap_or_default();
                self.log
                    .push(&[LOG_REFUSED, record.code, reply.result, self.refusals]);
                return reply;
            };
            self.done = self.done.saturating_add(1);
            self.log
                .push(&[LOG_COMMAND, record.code, record.argument, self.done]);
            act(sys, record, command)
        }

        /// Takes one record of the ring: it answers a command record and logs the reply, and passes
        /// over another record. Gives `false` when the ring holds no new record.
        fn serve_one<S: Sys>(&mut self, sys: &S, limits: &Limits) -> bool {
            let read = self.commands.read();
            if let RingRead::Retry = read {
                return true;
            }
            let RingRead::Value([kind, a, b, c, d]) = read else {
                return false;
            };
            if kind != KIND_COMMAND {
                return true;
            }
            let record = CommandRecord::from_words(&[a, b, c, d]);
            let reply = self.answer(sys, &record, limits);
            self.log.push(&[
                LOG_REPLY,
                reply.sequence,
                (reply.result << 24) | (reply.first & 0x00ff_ffff),
                reply.second,
            ]);
            true
        }
    }

    /// Reads each new command record, within a bound, checks it, acts on an accepted one, and
    /// replies.
    fn serve<S: Sys>(server: &mut ServerState, sys: &S) {
        let limits = limits();
        for _ in 0..READS_PER_WAKE {
            if !server.serve_one(sys, &limits) {
                return;
            }
        }
    }

    pub struct Server;

    impl Task for Server {
        type Handles = hs_sophron_task_rt::TaskHandles<ServerHandles, ServerPeripherals>;

        fn run<S: Sys>(
            sys: &S,
            start: Start,
            timer: Timer<S>,
            handles: hs_sophron_task_rt::TaskHandles<ServerHandles, ServerPeripherals>,
        ) {
            run_server(sys, start, timer, handles)
        }
    }

    /// The body of [`Server`].
    fn run_server<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        handles: hs_sophron_task_rt::TaskHandles<ServerHandles, ServerPeripherals>,
    ) {
        let cells = handles.cells;
        let mut server = ServerState {
            commands: cells.core1_out_reader,
            log: cells.log_writer,
            done: 0,
            refusals: 0,
        };
        let mut console = RemoteWriter::new(sys, ids::CONSOLE);
        let _ = console.write_all(b"server: waits for the commands of core 1\n");
        let mut next = sys.now_us().saturating_add(TICK_US);
        timer.arm(next);
        // HA-ALLOW(HA-BOUNDED-LOOP): the server serves for as long as the system runs.
        loop {
            sys.unmask_irq(ids::IRQ_65);
            let _ = sys.recv(ids::IRQ_65_BIT | timer.bit(), false);
            let before = server.done.saturating_add(server.refusals);
            serve(&mut server, sys);
            if server.done.saturating_add(server.refusals) != before {
                let _ = console.write_all(b"server: served a command\n");
            }
            let now = sys.now_us();
            if now >= next {
                let seconds = u32::try_from(now / TICK_US).unwrap_or(u32::MAX);
                server
                    .log
                    .push(&[LOG_TICK, seconds, server.done, server.refusals]);
                // A late wake gives one record, not one for each second that it missed.
                next = now.saturating_add(TICK_US);
                timer.arm(next);
            }
        }
    }
}

/// On the host the image only shows that the package builds.
#[cfg(not(target_os = "none"))]
fn main() {}
