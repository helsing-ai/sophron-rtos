// @relation(SPH-STK-055, SPH-SUP-030, SPH-SUP-031, SPH-SUP-032, SPH-SUP-033, SPH-SUP-034, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The Sophron health task: the health reports of the tasks, the policy of each task, and the
//! health record.
//!
//! A task with a health policy reports with an empty request to the health task. The operation
//! code of the request is the health word: 0 is pass, and each other value is a failure code that
//! the task defines (SPH-SUP-031). The kernel gives the identity of the sender, so a task reports
//! only its own health (SPH-SUP-030).
//!
//! [`decide`] is the decision as a pure function (SPH-SUP-034). [`run`] is the task: it replies to
//! each report at once, publishes the [`HealthRecord`] in one cell (SPH-SUP-033), and reports a
//! fault of a task with the policy `fault` that reports a failure (SPH-SUP-032).
#![cfg_attr(not(test), no_std)]
#![forbid(unsafe_code)]
#![deny(
    clippy::arithmetic_side_effects,
    clippy::indexing_slicing,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_possible_wrap,
    clippy::cast_sign_loss,
    clippy::float_arithmetic,
    clippy::integer_division,
    clippy::large_stack_arrays,
    clippy::mem_forget,
    clippy::string_slice
)]

use hs_sophron_cell::CellWriter;
use hs_sophron_port::Plain;
use hs_sophron_task::{Incoming, MAX_TASKS, Received, Sys, TaskId, TaskIndex, TaskMask};

/// The health word of a pass (SPH-SUP-031).
pub const PASS: u16 = 0;

/// The result code of a reply to a report that the health task took.
pub const CODE_DONE: u16 = 0;
/// The result code of a reply to a task that has no health policy. The record does not change.
pub const CODE_NO_POLICY: u16 = 1;
/// The result code of a reply to a request with a payload. A report is an empty request, and the
/// record does not change.
pub const CODE_BAD_REQUEST: u16 = 2;

/// The number of 32-bit words of one [`Entry`] in the record cell.
pub const ENTRY_WORDS: usize = 5;
/// The number of 32-bit words of the [`HealthRecord`], one [`Entry`] for each task index of the task
/// capacity: the `words` of its cell in the manifest (SPH-KRN-087).
pub const RECORD_WORDS: usize = ENTRY_WORDS * MAX_TASKS;

/// Tells whether a health word is a pass (SPH-SUP-031). Each other value is a failure.
pub const fn is_pass(word: u16) -> bool {
    word == PASS
}

/// The health policy of a task (SPH-SUP-032).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Policy {
    /// A failure is a fault of the task (SPH-KRN-080).
    Fault,
    /// A failure is only recorded.
    Record,
}

/// The health policy of each task index, as the build tool gives it (SPH-BLD-050).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Policies {
    /// Bit `n` set: task `n` has the policy `fault`.
    pub fault: TaskMask,
    /// Bit `n` set: task `n` has the policy `record`.
    pub record: TaskMask,
}

impl Policies {
    /// Gives the policies of the generated declarations `HEALTH_FAULT_TASKS` and
    /// `HEALTH_RECORD_TASKS` (SPH-BLD-050).
    pub const fn from_declarations(fault: TaskMask, record: TaskMask) -> Policies {
        Policies { fault, record }
    }

    /// Gives the policy of a task, or `None` for a task with no policy. The build tool gives no
    /// task both policies; a task in both masks has the policy `fault`.
    pub fn of(&self, task: TaskIndex) -> Option<Policy> {
        let bit = task.bit();
        if self.fault & bit != 0 {
            return Some(Policy::Fault);
        }
        if self.record & bit != 0 {
            return Some(Policy::Record);
        }
        None
    }
}

/// The health of one task in the record (SPH-SUP-033).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Entry {
    /// The last health word that the task reported.
    pub word: u16,
    /// The generation of the task at its last report.
    pub generation: u16,
    /// The time of the last report in microseconds.
    pub time_us: u64,
    /// The number of failures that the task reported, in each of its generations. It stops at
    /// `u32::MAX`.
    pub failures: u32,
    /// True after the first report of the task.
    pub reported: bool,
}

impl Entry {
    /// The entry of a task that has not reported.
    pub const NONE: Entry = Entry {
        word: PASS,
        generation: 0,
        time_us: 0,
        failures: 0,
        reported: false,
    };

    /// Gives the words of the entry.
    fn to_words(self) -> [u32; ENTRY_WORDS] {
        let [w0, w1] = self.word.to_le_bytes();
        let [g0, g1] = self.generation.to_le_bytes();
        let [t0, t1] = self.time_us.to_words();
        [
            u32::from_le_bytes([w0, w1, g0, g1]),
            t0,
            t1,
            self.failures,
            u32::from(self.reported),
        ]
    }

    /// Gives the entry of its words. Each pattern of words gives an entry.
    fn from_words(words: [u32; ENTRY_WORDS]) -> Entry {
        let [identity, t0, t1, failures, reported] = words;
        let [w0, w1, g0, g1] = identity.to_le_bytes();
        Entry {
            word: u16::from_le_bytes([w0, w1]),
            generation: u16::from_le_bytes([g0, g1]),
            time_us: u64::from_words(&[t0, t1]),
            failures,
            reported: reported != 0,
        }
    }
}

/// The health record: one [`Entry`] for each task index (SPH-SUP-033). The health task publishes
/// it in one cell. A task with no policy keeps [`Entry::NONE`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HealthRecord {
    /// The entry of each task index.
    pub entries: [Entry; MAX_TASKS],
}

impl HealthRecord {
    /// The record before the first report.
    pub const EMPTY: HealthRecord = HealthRecord {
        entries: [Entry::NONE; MAX_TASKS],
    };

    /// Gives the entry of a task, or [`Entry::NONE`] for an index outside the task table.
    pub fn entry(&self, task: TaskIndex) -> Entry {
        let Some(entry) = self.entries.get(task.as_usize()) else {
            return Entry::NONE;
        };
        *entry
    }

    /// Gives the record with `entry` for `task`. An index outside the task table changes nothing.
    fn with_entry(&self, task: TaskIndex, entry: Entry) -> HealthRecord {
        let mut next = *self;
        if let Some(slot) = next.entries.get_mut(task.as_usize()) {
            *slot = entry;
        }
        next
    }
}

/// The record is plain: entry `n` is in words `5n` to `5n + 4`. Word 0 of an entry holds the
/// health word in its low half and the generation in its high half; words 1 and 2 hold the time,
/// low word first; word 3 the failures; word 4 is 1 after the first report.
impl Plain<RECORD_WORDS> for HealthRecord {
    fn to_words(&self) -> [u32; RECORD_WORDS] {
        let mut words = [0u32; RECORD_WORDS];
        for (entry, chunk) in self.entries.iter().zip(words.chunks_exact_mut(ENTRY_WORDS)) {
            for (slot, word) in chunk.iter_mut().zip(entry.to_words()) {
                *slot = word;
            }
        }
        words
    }

    fn from_words(words: &[u32; RECORD_WORDS]) -> Self {
        let mut record = HealthRecord::EMPTY;
        for (entry, chunk) in record
            .entries
            .iter_mut()
            .zip(words.chunks_exact(ENTRY_WORDS))
        {
            let mut fields = [0u32; ENTRY_WORDS];
            for (field, word) in fields.iter_mut().zip(chunk) {
                *field = *word;
            }
            *entry = Entry::from_words(fields);
        }
        record
    }
}

/// The verdict on one report.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// The task reported a pass.
    Passed,
    /// The task, with the policy `record`, reported a failure: the record holds it, and nothing
    /// more follows.
    Recorded,
    /// The task, with the policy `fault`, reported a failure: a fault of the task (SPH-SUP-032).
    Fault,
    /// The task has no health policy. The record does not change.
    Unlisted,
}

/// Gives the record after a report of `word` by `sender` at `now_us`: the last word, its time, the
/// generation of the sender, and one more failure for a failure (SPH-SUP-033).
pub fn record_report(
    record: &HealthRecord,
    sender: TaskId,
    word: u16,
    now_us: u64,
) -> HealthRecord {
    let before = record.entry(sender.index);
    let mut failures = before.failures;
    if !is_pass(word) {
        failures = failures.saturating_add(1);
    }
    let entry = Entry {
        word,
        generation: sender.generation,
        time_us: now_us,
        failures,
        reported: true,
    };
    record.with_entry(sender.index, entry)
}

/// Gives the verdict on a report of `word` by a task with `policy` (SPH-SUP-032).
pub fn verdict_of(policy: Policy, word: u16) -> Verdict {
    if is_pass(word) {
        return Verdict::Passed;
    }
    if policy == Policy::Fault {
        return Verdict::Fault;
    }
    Verdict::Recorded
}

/// Applies one report of `word` by `sender` at `now_us` (SPH-SUP-032, SPH-SUP-033, SPH-SUP-034).
/// The function makes no system call: the task and its generation come from `sender`, which the
/// kernel gives.
pub fn decide(
    policies: &Policies,
    record: &HealthRecord,
    sender: TaskId,
    word: u16,
    now_us: u64,
) -> (HealthRecord, Verdict) {
    let Some(policy) = policies.of(sender.index) else {
        return (*record, Verdict::Unlisted);
    };
    let next = record_report(record, sender, word, now_us);
    (next, verdict_of(policy, word))
}

/// Gives the result code of the reply to a report with `verdict`.
fn code_of(verdict: Verdict) -> u16 {
    if verdict == Verdict::Unlisted {
        return CODE_NO_POLICY;
    }
    CODE_DONE
}

/// Applies one request: replies at once (SPH-SUP-030), and gives the record after it with the
/// verdict. A request with a payload is not a report, and gets no verdict.
fn take_report<S: Sys>(
    sys: &S,
    policies: &Policies,
    record: &HealthRecord,
    request: &Incoming,
) -> (HealthRecord, Option<Verdict>) {
    if request.payload.len != 0 {
        let _ = sys.reply(request.sender, CODE_BAD_REQUEST, &[]);
        return (*record, None);
    }
    let now_us = sys.now_us();
    let (next, verdict) = decide(policies, record, request.sender, request.op, now_us);
    let _ = sys.reply(request.sender, code_of(verdict), &[]);
    (next, Some(verdict))
}

/// Runs the health task (SPH-SUP-030). It publishes the empty record, then takes each report,
/// replies to it, and publishes the record after it (SPH-SUP-033). For a failure of a task with the
/// policy `fault`, it then reports a fault of that task (SPH-SUP-032). The record is published
/// before the fault report, because the fault of a safety task commands the safe state and the
/// health task then runs no more. The health task needs the fault report grant when a task has the
/// policy `fault` (SPH-BLD-050).
pub fn run<S: Sys>(
    sys: &S,
    policies: &Policies,
    writer: &mut CellWriter<'_, HealthRecord, RECORD_WORDS>,
) -> ! {
    let mut record = HealthRecord::EMPTY;
    writer.publish(&record);
    // HA-ALLOW(HA-BOUNDED-LOOP): each iteration waits in a receive for a report.
    loop {
        let received = sys.recv(0, true);
        let Received::Request(request) = received else {
            continue;
        };
        let (next, verdict) = take_report(sys, policies, &record, &request);
        record = next;
        writer.publish(&record);
        if verdict == Some(Verdict::Fault) {
            sys.report_fault(request.sender.index);
        }
    }
}

#[cfg(kani)]
mod proofs;
