// @relation(DEMO-QEMU-006, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
// The client tasks of the QEMU scenario system (DEMO-QEMU-006). The file of each client task in
// `clients/` includes its start code and this file in its `image` module; the name of the binary is
// the task name. In each round a client sends a request of 128 bytes to `server`. `poked` and
// `poker` also post and wait for notifications, and in the fault round `blocks`, `filler07`,
// `filler08` and `filler09` each commit one kind of task fault.

#[allow(
    dead_code,
    reason = "the declarations of the whole system; each task uses part"
)]
mod declarations {
    include!(concat!(env!("OUT_DIR"), "/declarations.rs"));
}
use declarations::*;
include!("common.rs");

use core::marker::PhantomData;
use hs_sophron_task::{Start, Sys, Task, Timer};

/// The task name: the name of the binary.
const NAME: &str = env!("CARGO_BIN_NAME");

/// A client task. The handles of each task have their own type, so the type parameters name
/// them.
pub struct Client<H, P>(PhantomData<(H, P)>);

impl<H, P> Task for Client<H, P> {
    type Handles = hs_sophron_task_rt::TaskHandles<H, P>;

    fn run<S: Sys>(
        sys: &S,
        _start: Start,
        mut timer: Timer<S>,
        _handles: hs_sophron_task_rt::TaskHandles<H, P>,
    ) {
        use_fpu();
        // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive.
        loop {
            let round = wait_for_round(sys, &mut timer, 0);
            one_round(sys, round);
        }
    }
}

/// The work of one round: the fault of the fault round, the request, and the notifications.
fn one_round<S: Sys>(sys: &S, round: u64) {
    if round == FAULT_ROUND {
        commit_fault(sys);
    }
    echo(sys);
    if NAME == "poked" {
        let _ = sys.recv(SUPERVISOR_BIT, false);
        let _ = sys.recv(POKER_BIT, false);
    }
    if NAME == "poker" {
        sys.post(ids::POKED, POKER_BIT);
    }
}

/// Commits the task fault of this task in the fault round, when it has one.
fn commit_fault<S: Sys>(sys: &S) {
    if NAME == "blocks" {
        // SAFETY: none; the permanently undefined instruction is the fault of the scenario.
        unsafe { core::arch::asm!("udf #0", options(noreturn)) }
    }
    if NAME == "filler07" {
        hs_sophron_task_rt::abort();
    }
    if NAME == "filler08" {
        // HA-ALLOW(HA-BOUNDED-LOOP): the loop runs past the budget; the kernel faults the task.
        loop {
            core::hint::spin_loop();
        }
    }
    if NAME == "filler09" {
        // The manifest gives `filler09` no post to `server`, so the kernel faults the call.
        sys.post(ids::SERVER, 1);
    }
}
