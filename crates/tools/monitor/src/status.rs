// @relation(SPH-DBG-060, scope=file)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! The status block and its record (SPH-DBG-060).
//!
//! The block has a C layout of 32-bit words, so that a task can read each field with one word read
//! through a read-only region. A counter wraps at its limit.

use hs_sophron_kernel::{Event, EventKind, Outcome, Snapshot};
use hs_sophron_task::{FaultKind, FaultRecord, MAX_TASKS, TaskIndex};

/// The first word of a status block that the shim core wrote: `NMON`.
pub const MAGIC: u32 = u32::from_le_bytes(*b"NMON");
/// The number of fault kinds that the block counts.
pub const FAULT_KINDS: usize = 6;
/// The number of interrupts that the block counts.
pub const IRQ_SLOTS: usize = 32;

/// The state of a task, from the wait state of the kernel core.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum State {
    /// No record has named the task.
    Unknown = 0,
    /// The task can run.
    Ready = 1,
    /// The task waits in a receive.
    Receiving = 2,
    /// The task waits for a receiver to take its request, or for its reply.
    Sending = 3,
    /// The task faulted and waits for a restart.
    Stopped = 4,
    /// The task reached its period budget and waits for its next period (SPH-KRN-053).
    Throttled = 5,
}

impl State {
    /// Gives the state of a word of the block, or `None` for a word that is not a state.
    #[allow(
        clippy::manual_find,
        reason = "HA-NO-HIDDEN-DECISION: `find` would take a closure that decides"
    )]
    pub fn from_word(word: u32) -> Option<State> {
        let states = [
            State::Unknown,
            State::Ready,
            State::Receiving,
            State::Sending,
            State::Stopped,
            State::Throttled,
        ];
        for state in states {
            if state as u32 == word {
                return Some(state);
            }
        }
        None
    }
}

/// The status of one task.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct TaskStatus {
    /// The state, as a [`State`] word.
    pub state: u32,
    /// The number of times that the task started to run after another task or the idle context.
    pub activations: u32,
    /// The processor time of the task in microseconds, low word.
    pub run_us_low: u32,
    /// The processor time of the task in microseconds, high word.
    pub run_us_high: u32,
    /// The number of restarts.
    pub restarts: u32,
    /// The number of faults of each kind, in the order of [`fault_index`].
    pub faults: [u32; FAULT_KINDS],
    /// The kind of the last fault as its [`fault_index`] plus one, or zero for no fault.
    pub last_fault: u32,
    /// The number of times that the kernel core throttled the task (SPH-KRN-053).
    pub throttles: u32,
}

impl TaskStatus {
    const ZERO: TaskStatus = TaskStatus {
        state: State::Unknown as u32,
        activations: 0,
        run_us_low: 0,
        run_us_high: 0,
        restarts: 0,
        faults: [0; FAULT_KINDS],
        last_fault: 0,
        throttles: 0,
    };

    /// The processor time of the task in microseconds.
    pub fn run_us(&self) -> u64 {
        u64::from(self.run_us_high) << 32 | u64::from(self.run_us_low)
    }

    fn add_run(&mut self, microseconds: u64) {
        let total = self.run_us().wrapping_add(microseconds);
        self.run_us_low = u32::try_from(total & 0xFFFF_FFFF).unwrap_or(0);
        self.run_us_high = u32::try_from(total >> 32).unwrap_or(0);
    }
}

/// The status block.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(C)]
pub struct Status {
    /// [`MAGIC`] after the first record.
    pub magic: u32,
    /// The number of records since boot.
    pub sequence: u32,
    /// The time of the last event in microseconds, low word.
    pub time_us_low: u32,
    /// The time of the last event in microseconds, high word.
    pub time_us_high: u32,
    /// The index of the task that runs, or `u32::MAX` for the idle context.
    pub running: u32,
    /// The status of each task slot.
    pub tasks: [TaskStatus; MAX_TASKS],
    /// The number of each interrupt, as pairs of the interrupt number and the count, in the order
    /// of their first event. A pair with a count of zero is free.
    pub irqs: [[u32; 2]; IRQ_SLOTS],
    /// The fault record of the last event, as the [`fault_index`] plus one of each task, or zero.
    pub stopped: [u32; MAX_TASKS],
}

/// The index of a fault kind in [`TaskStatus::faults`].
pub fn fault_index(kind: FaultKind) -> usize {
    let kinds = [
        FaultKind::MemoryAccess,
        FaultKind::IllegalInstruction,
        FaultKind::Panic,
        FaultKind::BudgetOverrun,
        FaultKind::SyscallViolation,
        FaultKind::Reported,
    ];
    let mut index = 0;
    for known in kinds {
        if known == kind {
            return index;
        }
        index += 1;
    }
    index
}

/// The word of a fault in the block: the fault index plus one, or zero for no fault.
fn fault_word(fault: Option<FaultKind>) -> u32 {
    let Some(kind) = fault else {
        return 0;
    };
    let Ok(index) = u32::try_from(fault_index(kind)) else {
        return 0;
    };
    index.wrapping_add(1)
}

const IDLE: u32 = u32::MAX;

/// The state word of task `task`. A stopped task is in no other mask; a throttled task keeps its
/// wait state, and the throttle comes first.
fn state_of(snapshot: &Snapshot, task: TaskIndex) -> u32 {
    let bit = task.bit();
    let stopped = snapshot
        .faults
        .faults
        .get(task.as_usize())
        .copied()
        .flatten()
        .is_some();
    let states = [
        (stopped, State::Stopped),
        (snapshot.throttled & bit != 0, State::Throttled),
        (snapshot.runnable & bit != 0, State::Ready),
        (snapshot.receiving & bit != 0, State::Receiving),
        (snapshot.sending & bit != 0, State::Sending),
    ];
    for (holds, state) in states {
        if holds {
            return state as u32;
        }
    }
    State::Unknown as u32
}

impl Status {
    /// A block with no record.
    pub const EMPTY: Status = Status {
        magic: 0,
        sequence: 0,
        time_us_low: 0,
        time_us_high: 0,
        running: IDLE,
        tasks: [TaskStatus::ZERO; MAX_TASKS],
        irqs: [[0; 2]; IRQ_SLOTS],
        stopped: [0; MAX_TASKS],
    };

    /// Gives the block as its words, in the order of the fields.
    pub fn to_words(&self) -> [u32; crate::access::STATUS_WORDS] {
        let mut words = [0u32; crate::access::STATUS_WORDS];
        let mut writer = Words {
            words: &mut words,
            next: 0,
        };
        writer.put(&[
            self.magic,
            self.sequence,
            self.time_us_low,
            self.time_us_high,
            self.running,
        ]);
        for task in &self.tasks {
            writer.put(&[
                task.state,
                task.activations,
                task.run_us_low,
                task.run_us_high,
                task.restarts,
            ]);
            writer.put(&task.faults);
            writer.put(&[task.last_fault, task.throttles]);
        }
        for pair in &self.irqs {
            writer.put(pair);
        }
        writer.put(&self.stopped);
        words
    }

    /// Gives the block of its words, in the order of the fields.
    pub fn from_words(words: &[u32; crate::access::STATUS_WORDS]) -> Status {
        let mut reader = Reader { words, next: 0 };
        let mut status = Status::EMPTY;
        status.magic = reader.take();
        status.sequence = reader.take();
        status.time_us_low = reader.take();
        status.time_us_high = reader.take();
        status.running = reader.take();
        for task in &mut status.tasks {
            task.state = reader.take();
            task.activations = reader.take();
            task.run_us_low = reader.take();
            task.run_us_high = reader.take();
            task.restarts = reader.take();
            for count in &mut task.faults {
                *count = reader.take();
            }
            task.last_fault = reader.take();
            task.throttles = reader.take();
        }
        for pair in &mut status.irqs {
            for word in pair.iter_mut() {
                *word = reader.take();
            }
        }
        for word in &mut status.stopped {
            *word = reader.take();
        }
        status
    }

    /// The time of the last event in microseconds.
    pub fn time_us(&self) -> u64 {
        u64::from(self.time_us_high) << 32 | u64::from(self.time_us_low)
    }

    /// Records one event that the shim core gave the kernel core, its outcome, and the snapshot of
    /// the kernel core after the event.
    pub fn record(&mut self, event: &Event, outcome: &Outcome, snapshot: &Snapshot) {
        let first = self.magic != MAGIC;
        if first {
            *self = Status::EMPTY;
            self.magic = MAGIC;
        }
        self.charge(event.time_us, first);
        if let EventKind::Interrupt { irq } = event.kind {
            self.count_irq(irq);
        }
        self.note_states(snapshot);
        self.note_faults(&snapshot.faults);
        self.note_outcome(outcome);
        self.sequence = self.sequence.wrapping_add(1);
    }

    /// Gives the time since the last event to the task that ran.
    fn charge(&mut self, time_us: u64, first: bool) {
        let elapsed = time_us.saturating_sub(self.time_us());
        if !first {
            if let Some(task) = self.task_mut(self.running) {
                task.add_run(elapsed);
            }
        }
        self.time_us_low = u32::try_from(time_us & 0xFFFF_FFFF).unwrap_or(0);
        self.time_us_high = u32::try_from(time_us >> 32).unwrap_or(0);
    }

    /// Copies the wait state of each task from the snapshot, and counts each new throttle.
    fn note_states(&mut self, snapshot: &Snapshot) {
        for (index, task) in self.tasks.iter_mut().enumerate() {
            let Ok(slot) = u8::try_from(index) else {
                continue;
            };
            let state = state_of(snapshot, TaskIndex(slot));
            let throttled = state == State::Throttled as u32;
            if throttled && task.state != state {
                task.throttles = task.throttles.wrapping_add(1);
            }
            task.state = state;
        }
    }

    /// Counts each fault that the record shows for a task whose last record showed none.
    fn note_faults(&mut self, faults: &FaultRecord) {
        for (index, fault) in faults.faults.iter().enumerate() {
            let word = fault_word(*fault);
            let Some(previous) = self.stopped.get_mut(index) else {
                continue;
            };
            let new = *previous == 0 && word != 0;
            *previous = word;
            let Some(task) = self.tasks.get_mut(index) else {
                continue;
            };
            let Some(kind) = fault else {
                continue;
            };
            if !new {
                continue;
            }
            task.last_fault = word;
            if let Some(count) = task.faults.get_mut(fault_index(*kind)) {
                *count = count.wrapping_add(1);
            }
        }
    }

    fn note_outcome(&mut self, outcome: &Outcome) {
        for index in 0..MAX_TASKS {
            let Ok(slot) = u8::try_from(index) else {
                continue;
            };
            let reset = outcome.reset & TaskIndex(slot).bit() != 0;
            let Some(task) = self.tasks.get_mut(index) else {
                continue;
            };
            if reset {
                task.restarts = task.restarts.wrapping_add(1);
            }
        }
        let mut next = IDLE;
        if let Some(task) = outcome.run {
            next = u32::from(task.0);
        }
        if next != self.running {
            if let Some(task) = self.task_mut(next) {
                task.activations = task.activations.wrapping_add(1);
            }
        }
        self.running = next;
    }

    fn count_irq(&mut self, irq: u8) {
        let number = u32::from(irq);
        for pair in &mut self.irqs {
            let [slot, count] = pair;
            let free = *count == 0;
            if free || *slot == number {
                *slot = number;
                *count = count.wrapping_add(1).max(1);
                return;
            }
        }
    }

    fn task_mut(&mut self, index: u32) -> Option<&mut TaskStatus> {
        let Ok(index) = usize::try_from(index) else {
            return None;
        };
        self.tasks.get_mut(index)
    }
}

/// Writes words in order into an array.
struct Words<'words> {
    words: &'words mut [u32],
    next: usize,
}

impl Words<'_> {
    fn put(&mut self, values: &[u32]) {
        for value in values {
            if let Some(slot) = self.words.get_mut(self.next) {
                *slot = *value;
            }
            self.next = self.next.saturating_add(1);
        }
    }
}

/// Reads words in order from an array; a word after the end reads as zero.
struct Reader<'words> {
    words: &'words [u32],
    next: usize,
}

impl Reader<'_> {
    fn take(&mut self) -> u32 {
        let word = self.words.get(self.next).copied().unwrap_or(0);
        self.next = self.next.saturating_add(1);
        word
    }
}

#[cfg(test)]
mod tests;
