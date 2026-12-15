// @relation(SPH-HOST-001, SPH-HOST-003, SPH-HOST-004, SPH-HOST-005, SPH-HOST-006, SPH-HOST-007, SPH-HOST-009, SPH-HOST-013, SPH-PORT-013, SPH-KRN-002, SPH-KRN-052, SPH-KRN-053, SPH-HOST-002, SPH-STK-043, SPH-HOST-012, scope=file, role=Verifies)
// SPDX-FileCopyrightText: 2026 Helsing GmbH
// SPDX-License-Identifier: Apache-2.0
//! Tests of the host port with real threads, signals and time.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects,
    missing_docs,
    reason = "test code panics to report a failure (H-PANICS-SIGNAL-BUGS)"
)]

use hs_sophron_host::{HostSys, RunEnd, System};
use hs_sophron_kernel::HaltReason;
use hs_sophron_table::{Band, IrqEntry, TableHeader, TaskEntry, encode};
use hs_sophron_task::{DeviceId, FaultKind, Start, Sys, TaskIndex, Timer};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// The host tests share process-wide statics, so they run one at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// Takes the lock of the host tests. A test that failed holds no state that the next test reads,
/// so a poisoned lock does not fail the next test, and each failure reports its own cause.
fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

const FAULT_BIT: u32 = 1 << 31;
const IRQ_BIT: u32 = 1 << 1;

/// The budget of each safety task that must not overrun. The host port charges host time, so a
/// loaded host stretches a short activation; the budget is ten times the longest activation that a
/// test expects.
const SAFETY_BUDGET_US: u32 = 50_000;

fn entry(band: Band, priority: u8, budget_us: u32) -> TaskEntry {
    TaskEntry {
        name: [0; 16],
        band,
        priority,
        first_region: 0,
        region_count: 0,
        restart_times: 3,
        restart_window_s: 0,
        budget_us,
        stack_bytes: 64 * 1024,
        send_mask: 0,
        post_mask: 0,
        period_us: u32::max(1_000_000, budget_us),
        period_budget_us: u32::max(1_000_000, budget_us),
        grants: 0,
    }
}

fn table(tasks: &[TaskEntry], irqs: &[IrqEntry]) -> Vec<u8> {
    let header = TableHeader {
        task_count: 0,
        irq_count: 0,
        region_count: 0,
        region_limit: 0,
        mpu_flags: 0,
        supervisor: 0,
        fault_bits: FAULT_BIT,
        debug_image: false,
        core: 0,
        task_capacity: hs_sophron_task::TASK_CAPACITY,
        interrupt_capacity: hs_sophron_task::INTERRUPT_CAPACITY,
    };
    let mut buffer = vec![0u8; 4096];
    let len = encode(&header, tasks, irqs, &[], &mut buffer).expect("table encodes");
    buffer.truncate(len);
    buffer
}

/// A supervisor that restarts each faulted QM task, and counts the restarts.
static RESTARTS: AtomicU64 = AtomicU64::new(0);

fn restarting_supervisor(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(FAULT_BIT, false);
        let record = sys.faults();
        for (index, fault) in record.faults.iter().enumerate() {
            if fault.is_some() {
                sys.restart(TaskIndex(u8::try_from(index).unwrap()));
                RESTARTS.fetch_add(1, Ordering::SeqCst);
            }
        }
    }
}

fn idle(sys: &HostSys, _start: Start) {
    loop {
        sys.recv(0, false);
    }
}

static TICKS: AtomicU64 = AtomicU64::new(0);
static MAX_LATE_US: AtomicU64 = AtomicU64::new(0);

/// A safety task with a 1 ms period that records how late each activation starts.
fn periodic(sys: &HostSys, _start: Start) {
    // The timer handle, as the start code creates it, on bit 0 (SPH-PORT-013).
    let mut timer = Timer::from_start_code(sys.clone(), 1);
    let mut deadline = sys.now_us();
    loop {
        deadline += 1_000;
        timer.arm(deadline);
        sys.recv(timer.bit(), false);
        let late = sys.now_us().saturating_sub(deadline);
        MAX_LATE_US.fetch_max(late, Ordering::SeqCst);
        TICKS.fetch_add(1, Ordering::SeqCst);
    }
}

static SPIN_HIGH: AtomicU64 = AtomicU64::new(0);
static SPIN_LOW: AtomicU64 = AtomicU64::new(0);

fn spin_high(_sys: &HostSys, _start: Start) {
    loop {
        SPIN_HIGH.fetch_add(1, Ordering::Relaxed);
    }
}

fn spin_low(_sys: &HostSys, _start: Start) {
    loop {
        SPIN_LOW.fetch_add(1, Ordering::Relaxed);
    }
}

/// @relation(SPH-HOST-001, SPH-HOST-003, SPH-STK-012, scope=function, role=Verifies)
#[test]
fn spinning_qm_task_does_not_stop_a_periodic_safety_task() {
    let _serial = serial();
    TICKS.store(0, Ordering::SeqCst);
    MAX_LATE_US.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Safety, 1, SAFETY_BUDGET_US),
            entry(Band::Qm, 2, 10_000_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, periodic, spin_high]);
    let report = system.run_for(Duration::from_millis(300));
    assert_eq!(report.end, RunEnd::TimeLimit);
    let ticks = TICKS.load(Ordering::SeqCst);
    assert!(ticks >= 100, "the safety task ran {ticks} times in 300 ms");
    assert!(
        SPIN_HIGH.load(Ordering::Relaxed) > 0,
        "the QM task ran between ticks"
    );
    eprintln!(
        "periodic safety task: {ticks} activations, worst lateness {} us",
        MAX_LATE_US.load(Ordering::SeqCst)
    );
}

/// @relation(SPH-HOST-001, SPH-KRN-010, scope=function, role=Verifies)
#[test]
fn lower_priority_task_never_runs_beside_a_spinning_one() {
    let _serial = serial();
    SPIN_HIGH.store(0, Ordering::SeqCst);
    SPIN_LOW.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Qm, 1, 10_000_000),
            entry(Band::Qm, 2, 10_000_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, spin_high, spin_low]);
    let report = system.run_for(Duration::from_millis(150));
    assert_eq!(report.end, RunEnd::TimeLimit);
    assert!(SPIN_HIGH.load(Ordering::Relaxed) > 0);
    assert_eq!(
        SPIN_LOW.load(Ordering::Relaxed),
        0,
        "one virtual processor, strict priority"
    );
}

/// @relation(SPH-KRN-052, SPH-KRN-053, scope=function, role=Verifies)
#[test]
fn spinning_task_at_its_period_budget_gives_way_without_a_fault() {
    let _serial = serial();
    SPIN_HIGH.store(0, Ordering::SeqCst);
    SPIN_LOW.store(0, Ordering::SeqCst);
    let mut throttled = entry(Band::Qm, 1, 20_000);
    throttled.period_us = 20_000;
    throttled.period_budget_us = 20_000 / 4;
    throttled.budget_us = 20_000 / 4;
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            throttled,
            entry(Band::Qm, 2, 10_000_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, spin_high, spin_low]).with_trace();
    let report = system.run_for(Duration::from_millis(200));
    assert_eq!(
        report.end,
        RunEnd::TimeLimit,
        "no task faulted and no safe state"
    );
    assert!(
        SPIN_HIGH.load(Ordering::Relaxed) > 0,
        "task 1 runs in its period; the first steps: {:?}",
        &report.trace[..report.trace.len().min(16)]
    );
    assert!(
        SPIN_LOW.load(Ordering::Relaxed) > 0,
        "the lower priority task runs while task 1 waits for its next period"
    );
    let faults = report
        .trace
        .iter()
        .filter(|record| matches!(record.kind, hs_sophron_host::TraceKind::Fault { .. }))
        .count();
    assert_eq!(faults, 0, "the period budget is not a fault");
}

/// @relation(SPH-HOST-003, SPH-HOST-005, SPH-STK-020, SPH-STK-021, scope=function, role=Verifies)
#[test]
fn qm_overrun_is_restarted_by_the_supervisor() {
    let _serial = serial();
    RESTARTS.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Qm, 1, 2_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![restarting_supervisor, spin_high]);
    let report = system.run_until(CONDITION_LIMIT, || RESTARTS.load(Ordering::SeqCst) >= 5);
    let restarts = RESTARTS.load(Ordering::SeqCst);
    assert_eq!(
        report.end,
        RunEnd::Stopped,
        "each 2 ms overrun is restarted; {restarts} restarts"
    );
}

fn panicking(_sys: &HostSys, _start: Start) {
    panic!("deliberate task panic");
}

/// Silences the report of the deliberate panics, which the restart loop repeats many times.
fn quiet_panics() {
    std::panic::set_hook(Box::new(|info| {
        let deliberate = info
            .payload()
            .downcast_ref::<&str>()
            .is_some_and(|message| *message == "deliberate task panic");
        if !deliberate {
            eprintln!("{info}");
        }
    }));
}

/// @relation(SPH-HOST-005, SPH-HOST-006, SPH-STK-022, scope=function, role=Verifies)
#[test]
fn safety_task_panic_ends_the_run_in_the_safe_state() {
    let _serial = serial();
    quiet_panics();
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Safety, 1, SAFETY_BUDGET_US),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, panicking]);
    let report = system.run_for(Duration::from_secs(5));
    assert_eq!(
        report.end,
        RunEnd::SafeState(HaltReason::SafetyFault {
            task: TaskIndex(1),
            kind: FaultKind::Panic
        })
    );
}

/// @relation(SPH-HOST-005, SPH-STK-021, scope=function, role=Verifies)
#[test]
fn qm_task_panic_is_restarted() {
    let _serial = serial();
    quiet_panics();
    RESTARTS.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Qm, 1, 5_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![restarting_supervisor, panicking]);
    let report = system.run_until(CONDITION_LIMIT, || RESTARTS.load(Ordering::SeqCst) >= 1);
    assert_eq!(
        report.end,
        RunEnd::Stopped,
        "the supervisor restarted the task that panicked"
    );
}

static IRQS_SEEN: AtomicU64 = AtomicU64::new(0);

fn irq_owner(sys: &HostSys, _start: Start) {
    loop {
        sys.unmask_irq(7);
        sys.recv(IRQ_BIT, false);
        IRQS_SEEN.fetch_add(1, Ordering::SeqCst);
        sys.log("irq", 7);
    }
}

/// @relation(SPH-HOST-007, SPH-KRN-030, SPH-PORT-005, scope=function, role=Verifies)
#[test]
fn injected_interrupt_wakes_its_owner() {
    let _serial = serial();
    IRQS_SEEN.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Safety, 1, SAFETY_BUDGET_US),
        ],
        &[IrqEntry {
            irq: 7,
            owner: 1,
            bits: IRQ_BIT,
        }],
    );
    let system = System::new(&bytes, vec![idle, irq_owner]);
    let handle = system.handle();
    let injector = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(20));
        let known = handle.raise_irq(7);
        let unknown = handle.raise_irq(8);
        (known, unknown)
    });
    let report = system.run_for(Duration::from_millis(100));
    let (known, unknown) = injector.join().unwrap();
    assert!(known);
    assert!(!unknown);
    assert_eq!(IRQS_SEEN.load(Ordering::SeqCst), 1);
    assert!(
        report
            .logs
            .iter()
            .any(|record| record.label == "irq" && record.task == 1)
    );
}

static SPINS: AtomicU64 = AtomicU64::new(0);

fn counting_spin(_sys: &HostSys, _start: Start) {
    loop {
        SPINS.fetch_add(1, Ordering::SeqCst);
    }
}

/// @relation(SPH-HOST-009, scope=function, role=Verifies)
#[test]
fn stop_from_another_thread_ends_the_run() {
    let _serial = serial();
    SPINS.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Qm, 1, 1_000_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, counting_spin]);
    let handle = system.handle();
    let (started_sender, started) = std::sync::mpsc::channel();
    let stopper = std::thread::spawn(move || {
        while SPINS.load(Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
        handle.stop();
        started_sender.send(()).unwrap();
        handle
    });
    let report = system.run_for(Duration::from_secs(60));
    started.recv().unwrap();
    let handle = stopper.join().unwrap();
    assert_eq!(report.end, RunEnd::Stopped);
    assert!(handle.ended());
    let after_stop = SPINS.load(Ordering::SeqCst);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        SPINS.load(Ordering::SeqCst),
        after_stop,
        "no task code runs after the stop"
    );
}

/// The limit of each run that must end on its condition. The run ends long before it, so the
/// limit only bounds a run whose condition does not hold.
const CONDITION_LIMIT: Duration = Duration::from_secs(60);

/// @relation(SPH-HOST-013, scope=function, role=Verifies)
#[test]
fn a_run_ends_when_its_condition_holds() {
    let _serial = serial();
    SPINS.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Qm, 1, 1_000_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, counting_spin]);
    let handle = system.handle();
    let started = std::time::Instant::now();
    let report = system.run_until(CONDITION_LIMIT, || SPINS.load(Ordering::SeqCst) > 0);
    assert_eq!(
        report.end,
        RunEnd::Stopped,
        "the condition is a stop request"
    );
    assert!(handle.ended());
    assert!(
        started.elapsed() < CONDITION_LIMIT / 2,
        "the run ends on its condition, not at its limit: {:?}",
        started.elapsed()
    );
    let after_end = SPINS.load(Ordering::SeqCst);
    assert!(after_end > 0);
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(
        SPINS.load(Ordering::SeqCst),
        after_end,
        "no task code runs after the end"
    );
}

/// @relation(SPH-HOST-013, scope=function, role=Verifies)
#[test]
fn a_run_whose_condition_does_not_hold_ends_at_its_limit() {
    let _serial = serial();
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Qm, 1, 1_000_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, idle]);
    let limit = Duration::from_millis(100);
    let started = std::time::Instant::now();
    let report = system.run_until(limit, || false);
    assert_eq!(report.end, RunEnd::TimeLimit);
    assert!(
        started.elapsed() >= limit,
        "the run lasts its limit: {:?}",
        started.elapsed()
    );
}

/// @relation(SPH-HOST-013, SPH-HOST-006, scope=function, role=Verifies)
#[test]
fn a_safe_state_ends_a_run_before_its_condition_holds() {
    let _serial = serial();
    quiet_panics();
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Safety, 1, SAFETY_BUDGET_US),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, panicking]);
    let started = std::time::Instant::now();
    let report = system.run_until(CONDITION_LIMIT, || false);
    assert_eq!(
        report.end,
        RunEnd::SafeState(HaltReason::SafetyFault {
            task: TaskIndex(1),
            kind: FaultKind::Panic
        })
    );
    assert!(
        started.elapsed() < CONDITION_LIMIT / 2,
        "the safe state ends the run: {:?}",
        started.elapsed()
    );
}

static DELAYS: AtomicU64 = AtomicU64::new(0);
static SHORTEST_DELAY_US: AtomicU64 = AtomicU64::new(u64::MAX);

/// A safety task that waits 5 ms in each iteration with the blocking delay, and records the
/// shortest delay.
fn delaying(sys: &HostSys, _start: Start) {
    // The timer handle, as the start code creates it, on bit 0 (SPH-PORT-013).
    let mut timer = Timer::from_start_code(sys.clone(), 1);
    loop {
        let start = sys.now_us();
        timer.delay_us(5_000);
        let waited = sys.now_us().saturating_sub(start);
        SHORTEST_DELAY_US.fetch_min(waited, Ordering::SeqCst);
        DELAYS.fetch_add(1, Ordering::SeqCst);
    }
}

/// Counts the delays of task 1 in which the kernel selected the lower-priority task 2 at least once.
/// Each delay arms the timer, waits, and disarms the timer (SPH-PORT-013), so the trace splits into
/// delays at each `SetTimer` call of task 1, and a delay that has not disarmed is not finished. The
/// kernel decision is the evidence: whether the host then runs the thread of task 2 is scheduling
/// jitter of the host.
fn delays_that_select_the_low_task(trace: &[hs_sophron_host::TraceRecord]) -> (u64, u64) {
    let delaying_task = TaskIndex(1);
    let low_task = TaskIndex(2);
    let mut finished = 0;
    let mut selected = 0;
    let mut low_ran = false;
    for record in trace {
        let hs_sophron_host::TraceKind::Step {
            event: hs_sophron_kernel::EventKind::Syscall { task, call },
            run,
        } = record.kind
        else {
            continue;
        };
        if task != delaying_task {
            continue;
        }
        if let hs_sophron_task::Syscall::SetTimer { .. } = call {
            low_ran = false;
        }
        if let hs_sophron_task::Syscall::Recv { .. } = call {
            low_ran |= run == Some(low_task);
        }
        if let hs_sophron_task::Syscall::ClearTimer = call {
            finished += 1;
            selected += u64::from(low_ran);
        }
    }
    (finished, selected)
}

/// @relation(SPH-PORT-013, SPH-STK-030, scope=function, role=Verifies)
#[test]
fn blocking_delay_lets_a_lower_priority_task_run() {
    let _serial = serial();
    DELAYS.store(0, Ordering::SeqCst);
    SHORTEST_DELAY_US.store(u64::MAX, Ordering::SeqCst);
    SPIN_LOW.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Safety, 1, SAFETY_BUDGET_US),
            entry(Band::Qm, 2, 10_000_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, delaying, spin_low]).with_trace();
    let report = system.run_for(Duration::from_millis(200));
    assert_eq!(
        report.end,
        RunEnd::TimeLimit,
        "the delay is not charged as busy time"
    );
    let delays = DELAYS.load(Ordering::SeqCst);
    assert!(delays >= 10, "{delays} delays of 5 ms in 200 ms");
    assert!(
        SHORTEST_DELAY_US.load(Ordering::SeqCst) >= 5_000,
        "each delay lasts at least the requested time"
    );
    let (finished, selected) = delays_that_select_the_low_task(&report.trace);
    assert!(finished >= 10, "{finished} finished delays in the trace");
    assert_eq!(
        selected, finished,
        "the kernel runs the lower-priority task during each finished delay"
    );
    assert!(
        SPIN_LOW.load(Ordering::SeqCst) > 0,
        "the lower-priority task executes"
    );
}

static LATE_PARKS: AtomicU64 = AtomicU64::new(0);

/// A QM task whose thread takes the park signal late, as when the host does not run the thread:
/// it holds the signal blocked for 100 ms at a time.
fn late_to_park(_sys: &HostSys, _start: Start) {
    loop {
        // SAFETY: a zeroed sigset_t is a valid input to sigemptyset; each call gets a valid set.
        unsafe {
            let mut set: libc::sigset_t = std::mem::zeroed();
            libc::sigemptyset(&raw mut set);
            libc::sigaddset(&raw mut set, libc::SIGUSR1);
            libc::pthread_sigmask(libc::SIG_BLOCK, &raw const set, std::ptr::null_mut());
            std::thread::sleep(Duration::from_millis(100));
            libc::pthread_sigmask(libc::SIG_UNBLOCK, &raw const set, std::ptr::null_mut());
        }
        LATE_PARKS.fetch_add(1, Ordering::SeqCst);
    }
}

/// The time that the port waits to stop a task thread goes to that task, not to the task that the
/// next outcome selects (SPH-HOST-004).
/// @relation(SPH-HOST-004, SPH-HOST-003, scope=function, role=Verifies)
#[test]
fn a_late_park_is_charged_to_the_task_that_ran() {
    let _serial = serial();
    TICKS.store(0, Ordering::SeqCst);
    LATE_PARKS.store(0, Ordering::SeqCst);
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Safety, 1, SAFETY_BUDGET_US),
            entry(Band::Qm, 2, 10_000_000),
        ],
        &[],
    );
    let system = System::new(&bytes, vec![idle, periodic, late_to_park]);
    let report = system.run_for(Duration::from_millis(400));
    assert_eq!(
        report.end,
        RunEnd::TimeLimit,
        "the safety task is not charged the wait for the QM thread"
    );
    assert!(
        LATE_PARKS.load(Ordering::SeqCst) >= 1,
        "the QM task held off the park"
    );
    assert!(TICKS.load(Ordering::SeqCst) >= 1, "the safety task ran");
}

/// The words of the device ID of the host tests.
const HOST_ID: [u32; 4] = [0x4E45_4D01, 0x0000_0002, 0, 0];

/// Logs the length of the device ID, 0 for none, and the low word of the ID, then waits.
fn id_reader(sys: &HostSys, _start: Start) {
    let id = sys.device_id();
    let bits = id.map_or(0, |id| i64::from(id.bits()));
    let low = id.map_or(0, |id| i64::from(id.words()[0]));
    sys.log("id bits", bits);
    sys.log("id low", low);
    loop {
        sys.recv(1, false);
    }
}

fn logged(report: &hs_sophron_host::RunReport, label: &str) -> Vec<i64> {
    report
        .logs
        .iter()
        .filter(|record| record.label == label)
        .map(|record| record.value)
        .collect()
}

/// @relation(SPH-HOST-012, SPH-KRN-083, SPH-KRN-084, scope=function, role=Verifies)
#[test]
fn each_task_reads_the_device_id_that_the_system_states() {
    let _serial = serial();
    let bytes = table(
        &[
            entry(Band::Safety, 0, SAFETY_BUDGET_US),
            entry(Band::Qm, 1, SAFETY_BUDGET_US),
        ],
        &[],
    );
    let id = DeviceId::new(HOST_ID, 34).expect("a 34-bit ID");
    let system = System::new(&bytes, vec![id_reader, id_reader]).with_device_id(id);
    let report = system.run_for(Duration::from_millis(50));
    assert_eq!(logged(&report, "id bits"), [34, 34]);
    assert_eq!(logged(&report, "id low"), [0x4E45_4D01, 0x4E45_4D01]);
}

/// @relation(SPH-HOST-012, SPH-KRN-083, scope=function, role=Verifies)
#[test]
fn a_system_that_states_no_device_id_gives_none() {
    let _serial = serial();
    let bytes = table(&[entry(Band::Safety, 0, SAFETY_BUDGET_US)], &[]);
    let system = System::new(&bytes, vec![id_reader]);
    let report = system.run_for(Duration::from_millis(50));
    assert_eq!(logged(&report, "id bits"), [0]);
}
